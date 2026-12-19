# ADR 0004: NATS JetStream over Kafka

Status: accepted, 2025-11-11.

Production events use NATS JetStream. Development uses an in-process bus with matching event shapes.

We rejected Kafka because GHOST's run events need durable fan-out and replay without making a multi-broker log cluster mandatory for a small deployment. JetStream gives the required acknowledgement and retention model with a lower operating floor. The trade-off is that teams already standardized on Kafka need a bridge rather than a native transport. Audit logs remain the authoritative tamper-evident record.
