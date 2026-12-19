// Package router keeps provider selection explicit, auditable, and local-first.
package router

import (
	"fmt"
	"sync"
	"time"
)

type Privacy string
const ( Public Privacy = "public"; Sensitive Privacy = "sensitive"; Secret Privacy = "secret" )

type Provider struct { Name string; Local bool; EstimatedCostMicros int64; Healthy bool }
type Request struct { Workspace string; Privacy Privacy; CostCeilingMicros int64; LatencySLO time.Duration; ExplicitCloudOptIn bool }
type Decision struct { Provider Provider; PolicyID string; RuleID string; Reason string }
type Error struct { Reason string }
func (e Error) Error() string { return e.Reason }

// Router's state is bounded to provider health. No request content is retained.
type Router struct { mu sync.RWMutex; providers []Provider }
func New(providers []Provider) *Router { return &Router{providers: append([]Provider(nil), providers...)} }
func (r *Router) SetHealthy(name string, healthy bool) { r.mu.Lock(); defer r.mu.Unlock(); for i := range r.providers { if r.providers[i].Name == name { r.providers[i].Healthy = healthy } } }
func (r *Router) Route(request Request) (Decision, error) {
	r.mu.RLock(); defer r.mu.RUnlock()
	for _, provider := range r.providers {
		if !provider.Healthy || provider.EstimatedCostMicros > request.CostCeilingMicros { continue }
		if request.Privacy == Secret && !provider.Local { continue }
		if !provider.Local && !request.ExplicitCloudOptIn { continue }
		reason := "local-first provider met cost ceiling"
		if !provider.Local { reason = "cloud provider explicitly allowed and met cost ceiling" }
		return Decision{Provider: provider, PolicyID: "router.local-first", RuleID: "provider.eligible", Reason: reason}, nil
	}
	return Decision{}, Error{Reason: fmt.Sprintf("no provider satisfies privacy=%s and cost ceiling", request.Privacy)}
}
