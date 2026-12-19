# Tools

| Tool | Owner | Risk | Sandbox tier |
| --- | --- | --- | --- |
| `workspace.read`, `workspace.write`, `workspace.list` | Rust | low | jailed workspace |
| `calc` | Rust | low | no I/O |
| `http.fetch` | Go | medium | domain allowlist |
| `shell` | Rust | high | disabled until approved |
| `wasm.run` | Rust | medium | wasmtime + WIT |

Every call has a JSON schema and an audit event. High-risk calls require an interactive approval or `ghost approve <run> <step>` before dispatch.
