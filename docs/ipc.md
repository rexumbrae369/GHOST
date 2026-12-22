# IPC

The core and its clients talk gRPC over a Unix domain socket. Definitions are in `proto/ghost/v1`.

## Why a socket

A Unix socket has file permissions and peer credentials; TCP loopback has neither. The core creates
the socket with mode 0600 and checks `SO_PEERCRED` in an interceptor on every request: a peer with a
different uid, root included, is refused before the handler runs. [ADR-0010](adr/0010-grpc-over-unix-sockets.md) has the comparison
with the options that were rejected.

## Services

| Service | RPC | Shape | Purpose |
|---|---|---|---|
| `RunService` | `Run` | server stream of `RunEvent` | Plan and execute a goal; events arrive as they happen |
| `RunService` | `Approve` | unary | Approve or reject a step waiting on a human |
| `RunService` | `PendingApprovals` | unary | List steps waiting |
| `AuditService` | `Verify` | unary | Verify the hash chain, return the head hash |
| `ProviderService` | `Complete` | unary | Implemented by the Go router (#231); called by the core's `GrpcProvider` |
| `ToolService` | `ListTools`, `Execute` | unary | Out-of-process tools (the `http.fetch` adapter, #352) |

## Event stream

`RunEvent` is a `oneof` over `RunStarted`, `PlanReady`, `StepStarted`, `PolicyDecision`,
`ApprovalRequested`, `StepFinished` and `RunFinished`, each carrying `run_id` and a per-run `seq`.
The server filters the shared bus by `run_id`, so a client sees only its own run. A subscriber that
falls behind the bus buffer loses events instead of stalling the run: the loss is counted
(`ghost_events_lagged_total`), and the final `RunFinished` still carries the outcome, so a client
that missed intermediate events still learns how the run ended.

## Conversions

Wire defaults are resolved in one place (`ghost-ipc/src/convert.rs`):

- An unset privacy level becomes `secret`, the most restrictive.
- A zero in any budget field means "use the default", not "no budget".

## Provider errors

`GrpcProvider` maps gRPC status codes to `ProviderError`, so the planner can tell a retryable
failure from a final one.

| gRPC code | `ProviderError` | What the planner does |
|---|---|---|
| `DEADLINE_EXCEEDED` | `Timeout` | The run fails; nothing is retried silently |
| `UNAVAILABLE`, `RESOURCE_EXHAUSTED`, `INTERNAL`, `UNKNOWN` | `Unavailable` | The run fails with the provider's message |
| `PERMISSION_DENIED` | `PrivacyViolation` | The router refused the route; the run fails and says why |
| anything else | `Rejected` | The request was bad; a bug on one side |

## Compatibility

Field numbers never change meaning. New fields are added with new numbers; removed ones are
`reserved`. `buf breaking` runs on pull requests against `main`.

## Measured cost

On the 2-vCPU test VM, a unary `Approve` over the socket takes about 128 µs and a complete `Run`
that streams a `calc` plan about 264 µs (criterion medians; see [benchmarks.md](benchmarks.md)).
