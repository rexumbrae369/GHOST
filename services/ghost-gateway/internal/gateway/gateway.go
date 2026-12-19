package gateway

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"time"

	"github.com/ghost-tools/ghost/services/ghost-gateway/internal/router"
)

type Completion struct { Text string `json:"text"`; Model string `json:"model"` }
type Provider interface { Complete(context.Context, string) (Completion, error) }
type RunRequest struct { Prompt string `json:"prompt"`; Provider string `json:"provider"`; Privacy router.Privacy `json:"privacy"`; CostCeilingMicros int64 `json:"cost_ceiling_micros"`; CloudOptIn bool `json:"cloud_opt_in"` }
type Gateway struct { provider Provider; router *router.Router; now func() time.Time }
func New(provider Provider, r *router.Router) *Gateway { return &Gateway{provider: provider, router: r, now: time.Now} }
func (g *Gateway) Handler() http.Handler { mux := http.NewServeMux(); mux.HandleFunc("GET /healthz", g.health); mux.HandleFunc("POST /v1/runs", g.run); return mux }
func (g *Gateway) health(w http.ResponseWriter, _ *http.Request) { writeJSON(w, http.StatusOK, map[string]any{"status":"ok", "protocol_version":1}) }
func (g *Gateway) run(w http.ResponseWriter, request *http.Request) {
	defer request.Body.Close(); var input RunRequest
	if err := json.NewDecoder(http.MaxBytesReader(w, request.Body, 1<<20)).Decode(&input); err != nil || input.Prompt == "" { http.Error(w, "prompt is required", http.StatusBadRequest); return }
	privacy := input.Privacy; if privacy == "" { privacy = router.Sensitive }; if input.CostCeilingMicros <= 0 { input.CostCeilingMicros = 100_000 }
	decision, err := g.router.Route(router.Request{Workspace:"default", Privacy:privacy, CostCeilingMicros:input.CostCeilingMicros, ExplicitCloudOptIn:input.CloudOptIn, LatencySLO:800*time.Millisecond})
	if err != nil { http.Error(w, err.Error(), http.StatusForbidden); return }
	w.Header().Set("Content-Type", "text/event-stream"); w.Header().Set("Cache-Control", "no-cache"); w.Header().Set("X-Accel-Buffering", "no")
	flusher, ok := w.(http.Flusher); if !ok { http.Error(w, "streaming unsupported", http.StatusInternalServerError); return }
	emit(w, "route", decision); flusher.Flush()
	completion, err := g.provider.Complete(request.Context(), input.Prompt); if err != nil { emit(w, "error", map[string]string{"message":err.Error()}); flusher.Flush(); return }
	emit(w, "complete", map[string]any{"run_id":fmt.Sprintf("run-%d", g.now().UnixNano()), "provider":decision.Provider.Name, "completion":completion}); flusher.Flush()
}
func emit(w http.ResponseWriter, event string, body any) { bytes, _ := json.Marshal(body); _, _ = fmt.Fprintf(w, "event: %s\ndata: %s\n\n", event, bytes) }
func writeJSON(w http.ResponseWriter, status int, body any) { w.Header().Set("Content-Type", "application/json"); w.WriteHeader(status); _ = json.NewEncoder(w).Encode(body) }
