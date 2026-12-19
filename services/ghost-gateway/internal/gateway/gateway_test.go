package gateway

import (
 "context"
 "io"
 "net/http"
 "net/http/httptest"
 "strings"
 "testing"
 "github.com/ghost-tools/ghost/services/ghost-gateway/internal/router"
)
type mockProvider struct{}; func (mockProvider) Complete(context.Context, string) (Completion, error) { return Completion{Text:"hello", Model:"mock"}, nil }
func TestRunStreamsRouteAndCompletion(t *testing.T) { r := router.New([]router.Provider{{Name:"mock", Local:true, Healthy:true, EstimatedCostMicros:0}}); server := httptest.NewServer(New(mockProvider{},r).Handler()); defer server.Close(); response, err := http.Post(server.URL+"/v1/runs", "application/json", strings.NewReader(`{"prompt":"create hello.txt","provider":"mock"}`)); if err != nil { t.Fatal(err) }; defer response.Body.Close(); body, _ := io.ReadAll(response.Body); if response.StatusCode != http.StatusOK || !strings.Contains(string(body), "event: complete") { t.Fatalf("status=%d body=%s", response.StatusCode, body) } }
