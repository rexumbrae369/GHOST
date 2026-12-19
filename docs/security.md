# Security

## Threat model

GHOST evaluates spoofing, tampering, repudiation, information disclosure, denial of service, and privilege escalation at the CLI, gateway, tool, storage, and provider boundaries. The highest-risk path is a model-produced tool call crossing from text into native execution.

Native tools use a jailed workspace, Landlock filesystem rules, seccomp syscall filtering, rlimits, and `no_new_privs`. The launcher fails closed when Linux controls required by a profile are unavailable. WASM tools use wasmtime and WIT; filesystem and network access are disabled unless a policy grants them.

Audit entries are JSONL records linked by SHA-256. Verification recomputes each hash and predecessor link. Logs redact Authorization headers, tokens, passwords, secrets, and API-key fields before export.

## Disclosure

Send non-public reports to security@ghost.tools. Maintainers acknowledge within 3 business days, publish a fix or status within 90 days, and coordinate a CVE when warranted. See [SECURITY.md](../SECURITY.md) for the reporting policy and PGP fingerprint.

## Pentest checklist

- Attempt workspace traversal, symlink escape, and absolute-path writes.
- Attempt network, fork, ptrace, and mount operations from native tools.
- Attempt WASM filesystem and socket access without grants.
- Edit an audit record and verify chain validation fails.
