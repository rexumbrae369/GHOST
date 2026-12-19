# Providers

The router evaluates provider health, privacy class, latency target, and cost ceiling for every call. Local providers are considered first. Cloud routing requires a workspace opt-in. `secret` data is node-bound.

Supported adapters are Ollama, OpenAI-compatible HTTP APIs, and the deterministic mock provider used by tests. HTTP fetches have a 5 s timeout and a 1 MiB response ceiling. Provider circuit breakers open after repeated transport failures and emit the selected rule into the audit stream.
