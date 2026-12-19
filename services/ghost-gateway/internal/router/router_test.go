package router

import "testing"
func TestSecretNeverLeavesNode(t *testing.T) { r := New([]Provider{{Name:"cloud", Healthy:true, EstimatedCostMicros:1}, {Name:"ollama", Local:true, Healthy:true, EstimatedCostMicros:2}}); got, err := r.Route(Request{Privacy:Secret, CostCeilingMicros:10}); if err != nil || got.Provider.Name != "ollama" { t.Fatalf("got %#v, %v", got, err) } }
func TestCloudNeedsOptIn(t *testing.T) { r := New([]Provider{{Name:"cloud", Healthy:true, EstimatedCostMicros:1}}); _, err := r.Route(Request{Privacy:Public, CostCeilingMicros:10}); if err == nil { t.Fatal("expected deny") } }
