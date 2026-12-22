# Providers and routing

A provider turns a prompt into text. GHOST doesn't care whether that text comes from a model on
your laptop or a hosted API, but it does care where your data goes on the way. The router makes
that decision per call and records why.

## What exists today

| Piece | Where | Status |
|---|---|---|
| `ModelProvider` trait | `ghost-core` | Implemented |
| `MockProvider` (heuristic and scripted) | `ghost-core` | Implemented; what `--provider mock` uses |
| `GrpcProvider` client | `ghost-ipc` | Implemented, tested over a Unix socket |
| `ProviderService` contract | `proto/ghost/v1/provider.proto` | Implemented |
| Router, Ollama and OpenAI-compatible adapters | `services/ghost-providers` (Go) | Not in this checkout; tracked in #231 |

`ghost run --provider grpc:/path/to/providers.sock` talks to anything that serves
`ProviderService`, so you can write an adapter in any language today.

## Privacy levels

Every run has one. The default on the wire is `secret`.

| Level | Meaning | Where it may go |
|---|---|---|
| `public` | Nothing in the prompt is private | Any allowed provider |
| `sensitive` | Private, but you accept a provider you contract with | Local, or cloud providers the workspace opted into |
| `secret` | Doesn't leave this node | Local providers only |

## Routing rules

The router applies these in order and attaches the rule id, the privacy level, the estimated cost
and the provider it chose to the response as a `RoutingDecision`, which the core writes to the
audit log.

1. Drop providers the privacy level forbids. If none remain, return `PERMISSION_DENIED`.
2. Prefer local providers.
3. Drop paid providers whose estimated cost would push the run past its cost ceiling.
4. Order the rest by the configured chain and try them, skipping any whose circuit breaker is open.
5. A provider that exceeds its latency SLO counts a failure toward its breaker.

Cloud providers are off until a workspace names them. An API key in the environment doesn't turn one on.

## Circuit breakers

Each provider has a breaker. It opens after consecutive failures, stays open for a cooldown, then
lets one probe call through (half-open). The gateway exports breaker state next to `provider_latency_seconds`.

## Writing an adapter

Implement `ProviderService.Complete`. Map your errors to gRPC codes as in [ipc.md](ipc.md#provider-errors).
Return a `RoutingDecision` if you route; leave it empty if you don't. Run it as the same user as the
core, since the socket checks peer uid.
