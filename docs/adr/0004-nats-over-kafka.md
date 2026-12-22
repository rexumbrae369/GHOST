# ADR-0004: NATS JetStream over Kafka for multi-node events

Status: accepted; implementation tracked in #344

## Context

Single-node installs use an in-process broadcast bus. A multi-node deployment needs events from the
core to reach gateways and metrics collectors on other pods, with replay for a consumer that
reconnects. Event volume is modest: a few events per plan step, with bursts when many runs start.
The people operating this are mostly platform teams running it next to other services.

## Decision

Put NATS JetStream behind the `EventBus` trait for multi-node installs. The trait already has two
implementations (`InProcBus`, `NullBus`); a JetStream implementation adds subjects of the form
`ghost.<tenant>.<run_id>`, so a gateway subscribes only to the runs it is serving, and uses a
durable consumer for replay.

Nothing in the executor changes: it publishes to a trait object. Until the adapter lands, running
more than one core replica gives each its own bus, and the Helm chart refuses that configuration
without an explicit acknowledgment.

## Alternatives rejected

**Kafka.** Right choice at 100 times our volume or with long retention requirements. For us it
means a broker cluster (or a managed service) to run, partition planning for something with a
handful of consumers, and a heavier client in both languages. Per-run subjects are cheap in NATS;
per-run topics aren't in Kafka.

**Redis streams.** Simple to deploy, but its consumer-group semantics and persistence trade-offs
would be one more thing to explain, and most clusters we target don't run Redis already.

**Postgres LISTEN/NOTIFY.** Attractive once Postgres is there (ADR-0005), but notifications are
fire-and-forget with an 8 KB payload limit, and there's no replay.

## Consequences

One more component in the HA topology. Ordering is per run, not global, which is all the audit
log needs.
