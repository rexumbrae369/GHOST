# Operations

## SLOs

| Indicator | Objective | Window |
| --- | ---: | --- |
| Planner latency | p99 under 800 ms | 30 days |
| Tool dispatch | p99 under 5 ms | 30 days |
| Gateway availability | 99.95% | 30 days |

The gateway error budget is 21.6 min per 30-day window. At 50% consumption, freeze non-essential production changes. At 100%, restore budget before feature work resumes.

## Runbooks

### Provider outage

Confirm `provider_latency_seconds` and circuit-breaker state. Keep local routing enabled, remove unhealthy cloud endpoints, and inspect audit events for rejected fallbacks. Roll back adapter configuration if the route decision is wrong.

### Planner leader loss

Confirm the Postgres advisory lock holder, wait for a surviving replica to acquire the shard, and check run resumption. Escalate after 5 min without a leader.

### Disk pressure

Stop new runs before audit writes fail. Preserve the audit volume, increase storage, validate the chain, then drain queued runs.
