# Sandbox escape detected

`ghost_sandbox_escapes_total` increased, the logs show `sandbox escape`, or a probe in `ghost doctor`
reports `ESCAPE`. `ghost serve` runs the probes once at startup, so an increase means the host's
sandbox was broken when the service last started.

## First 10 minutes

1. Stop the service. A sandbox that has been breached once can't vouch for later calls.
2. Preserve state: copy `audit.jsonl`, the workspace and the process list. Don't clean up yet.
3. The probes are the service's own self-test, not a tool call, so there's no run to trace. Check
   what changed on the host since the last good start: kernel, container runtime, `lsm=` settings.

## Work out which layer failed

| Kind | Probe | Layer to suspect |
|---|---|---|
| `fs` | Read or write outside the allowlist | Landlock ruleset, or a kernel without Landlock |
| `net` | `connect` to a closed local port | Landlock net rules or the seccomp socket filter |
| `fork` | `fork` | The seccomp allowlist |
| `ptrace` | `ptrace` | The seccomp allowlist |

Re-run `ghost doctor` on the same host. A probe that reports `ESCAPE` there is reproducible; send
the output and kernel version through SECURITY.md.

## Recover

Fix the layer first (kernel update, narrower `write_paths`, remove a tool from `allow`), run
`ghost doctor` until every probe is blocked, then restore service. Rotate any credential that was
readable by the service user.
