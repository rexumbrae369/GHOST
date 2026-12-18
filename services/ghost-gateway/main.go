package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"net/http"
	"os"
	"os/exec"
	"strings"
	"sync"
	"time"
)

type Core interface {
	Plan(context.Context, string) (json.RawMessage, error)
	Run(context.Context, string) (json.RawMessage, error)
}

type ExecCore struct {
	binary string
}

func (c ExecCore) invoke(ctx context.Context, command, goal string) (json.RawMessage, error) {
	cmd := exec.CommandContext(ctx, c.binary, command, goal, "--provider", "mock")
	output, err := cmd.Output()
	if err != nil {
		var exitErr *exec.ExitError
		if errors.As(err, &exitErr) {
			return nil, fmt.Errorf("core rejected request: %s", strings.TrimSpace(string(exitErr.Stderr)))
		}
		return nil, fmt.Errorf("invoke core: %w", err)
	}
	if !json.Valid(output) {
		return nil, errors.New("core returned invalid JSON")
	}
	return json.RawMessage(output), nil
}

func (c ExecCore) Plan(ctx context.Context, goal string) (json.RawMessage, error) {
	return c.invoke(ctx, "plan", goal)
}

func (c ExecCore) Run(ctx context.Context, goal string) (json.RawMessage, error) {
	return c.invoke(ctx, "run", goal)
}

type runResult struct {
	RunID   string            `json:"run_id"`
	Status  string            `json:"status"`
	Events  []json.RawMessage `json:"events"`
	Created time.Time         `json:"created_at"`
}

type gateway struct {
	core   Core
	mu     sync.RWMutex
	runs   map[string]runResult
	plans  uint64
	starts uint64
}

func newGateway(core Core) *gateway {
	return &gateway{core: core, runs: make(map[string]runResult)}
}

func (g *gateway) routes() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /health", func(w http.ResponseWriter, _ *http.Request) {
		writeJSON(w, http.StatusOK, map[string]string{"status": "ok"})
	})
	mux.HandleFunc("GET /providers", func(w http.ResponseWriter, _ *http.Request) {
		writeJSON(w, http.StatusOK, []string{"mock"})
	})
	mux.HandleFunc("GET /tools", func(w http.ResponseWriter, _ *http.Request) {
		writeJSON(w, http.StatusOK, []string{"workspace.read", "workspace.write", "workspace.list", "calc"})
	})
	mux.HandleFunc("GET /metrics", g.metrics)
	mux.HandleFunc("POST /plan", g.plan)
	mux.HandleFunc("POST /runs", g.startRun)
	mux.HandleFunc("GET /runs/{id}", g.getRun)
	mux.HandleFunc("GET /runs/{id}/events", g.events)
	return mux
}

func (g *gateway) plan(w http.ResponseWriter, r *http.Request) {
	goal, ok := readGoal(w, r)
	if !ok {
		return
	}
	output, err := g.core.Plan(r.Context(), goal)
	if err != nil {
		http.Error(w, err.Error(), http.StatusUnprocessableEntity)
		return
	}
	g.mu.Lock()
	g.plans++
	g.mu.Unlock()
	writeRawJSON(w, http.StatusOK, output)
}

func (g *gateway) startRun(w http.ResponseWriter, r *http.Request) {
	goal, ok := readGoal(w, r)
	if !ok {
		return
	}
	output, err := g.core.Run(r.Context(), goal)
	if err != nil {
		http.Error(w, err.Error(), http.StatusUnprocessableEntity)
		return
	}
	var result runResult
	if err := json.Unmarshal(output, &result); err != nil || result.RunID == "" {
		http.Error(w, "core returned an invalid run result", http.StatusBadGateway)
		return
	}
	result.Created = time.Now().UTC()
	g.mu.Lock()
	g.starts++
	g.runs[result.RunID] = result
	g.mu.Unlock()
	writeJSON(w, http.StatusOK, result)
}

func (g *gateway) getRun(w http.ResponseWriter, r *http.Request) {
	g.mu.RLock()
	result, exists := g.runs[r.PathValue("id")]
	g.mu.RUnlock()
	if !exists {
		http.NotFound(w, r)
		return
	}
	writeJSON(w, http.StatusOK, result)
}

func (g *gateway) events(w http.ResponseWriter, r *http.Request) {
	g.mu.RLock()
	result, exists := g.runs[r.PathValue("id")]
	g.mu.RUnlock()
	if !exists {
		http.NotFound(w, r)
		return
	}
	w.Header().Set("Content-Type", "text/event-stream")
	w.Header().Set("Cache-Control", "no-cache")
	for _, event := range result.Events {
		_, _ = fmt.Fprintf(w, "data: %s\n\n", event)
	}
	_, _ = fmt.Fprintf(w, "event: done\ndata: {\"run_id\":%q,\"status\":%q}\n\n", result.RunID, result.Status)
	if flusher, ok := w.(http.Flusher); ok {
		flusher.Flush()
	}
}

func (g *gateway) metrics(w http.ResponseWriter, _ *http.Request) {
	g.mu.RLock()
	plans, starts := g.plans, g.starts
	g.mu.RUnlock()
	w.Header().Set("Content-Type", "text/plain; version=0.0.4")
	_, _ = fmt.Fprintf(w, "# TYPE ghost_plans_total counter\nghost_plans_total %d\n# TYPE ghost_runs_total counter\nghost_runs_total %d\n", plans, starts)
}

func readGoal(w http.ResponseWriter, r *http.Request) (string, bool) {
	r.Body = http.MaxBytesReader(w, r.Body, 1<<20)
	decoder := json.NewDecoder(r.Body)
	decoder.DisallowUnknownFields()
	var request struct {
		Goal string `json:"goal"`
	}
	if err := decoder.Decode(&request); err != nil {
		http.Error(w, "request must be JSON with a goal", http.StatusBadRequest)
		return "", false
	}
	var trailing any
	if err := decoder.Decode(&trailing); err != io.EOF {
		http.Error(w, "request must contain one JSON object", http.StatusBadRequest)
		return "", false
	}
	if strings.TrimSpace(request.Goal) == "" {
		http.Error(w, "goal must not be empty", http.StatusBadRequest)
		return "", false
	}
	return request.Goal, true
}

func writeJSON(w http.ResponseWriter, status int, value any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(value)
}

func writeRawJSON(w http.ResponseWriter, status int, value json.RawMessage) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_, _ = w.Write(value)
}

func main() {
	core := os.Getenv("GHOST_CORE_BIN")
	if core == "" {
		core = "ghost"
	}
	address := os.Getenv("GHOST_ADDR")
	if address == "" {
		address = "127.0.0.1:8080"
	}
	server := &http.Server{
		Addr:              address,
		Handler:           newGateway(ExecCore{binary: core}).routes(),
		ReadHeaderTimeout: 5 * time.Second,
	}
	log.Printf("GHOST gateway listening on http://%s", address)
	log.Fatal(server.ListenAndServe())
}
