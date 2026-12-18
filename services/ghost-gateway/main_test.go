package main

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

type fakeCore struct{}

func (fakeCore) Plan(context.Context, string) (json.RawMessage, error) {
	return json.RawMessage(`{"goal":"demo","steps":[]}`), nil
}

func (fakeCore) Run(context.Context, string) (json.RawMessage, error) {
	return json.RawMessage(`{"run_id":"run-test","status":"completed","events":[{"kind":"tool.completed"}]}`), nil
}

func TestHealthAndPlan(t *testing.T) {
	handler := newGateway(fakeCore{}).routes()
	for _, test := range []struct {
		path string
		body string
		want int
	}{
		{path: "/health", want: http.StatusOK},
		{path: "/plan", body: `{"goal":"do thing"}`, want: http.StatusOK},
		{path: "/plan", body: `{"goal":""}`, want: http.StatusBadRequest},
		{path: "/plan", body: `{"goal":"x","extra":true}`, want: http.StatusBadRequest},
	} {
		request := httptest.NewRequest(http.MethodGet, test.path, nil)
		if test.body != "" {
			request = httptest.NewRequest(http.MethodPost, test.path, strings.NewReader(test.body))
			request.Header.Set("Content-Type", "application/json")
		}
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, request)
		if response.Code != test.want {
			t.Errorf("%s returned %d, want %d", test.path, response.Code, test.want)
		}
	}
}

func TestRunLookupAndSSE(t *testing.T) {
	handler := newGateway(fakeCore{}).routes()
	response := httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodPost, "/runs", strings.NewReader(`{"goal":"do thing"}`)))
	if response.Code != http.StatusOK {
		t.Fatalf("POST /runs returned %d", response.Code)
	}
	response = httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/runs/run-test/events", nil))
	if response.Code != http.StatusOK || !strings.Contains(response.Body.String(), "event: done") {
		t.Fatalf("unexpected SSE response: %d %q", response.Code, response.Body.String())
	}
	response = httptest.NewRecorder()
	handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/runs/missing", nil))
	if response.Code != http.StatusNotFound {
		t.Fatalf("missing run returned %d", response.Code)
	}
}
