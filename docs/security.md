# Security

GHOST assumes the model's output is hostile. A plan is data from an untrusted source; the system's
job is to make sure a bad plan can do little damage and leaves a record.

Report vulnerabilities as described in [SECURITY.md](../SECURITY.md).

## What has been reviewed

No third-party audit has been done. What exists is a set of tests that attack each layer from
inside (escape probes, tamper tests, a fuzz target per parser) and run in CI. Run `ghost doctor` to
execute the escape probes against your own kernel.

## Layers

| Layer | Mechanism | What it stops | Test |
|---|---|---|---|
| Plan validation | JSON Schema, one retry, fail closed | Malformed or unknown-tool plans | `ghost-core/tests/planner.rs`, `planner_json` fuzz |
| Policy | Deny-by-default rules; high risk never auto-allows | Tools nobody approved | `properties.rs` (determinism), `policy_json` fuzz |
| Approval | Human decision per high-risk step | Unattended `shell` and `wasm.run` | `executor.rs`, `cli.rs` |
| Filesystem | Landlock rules; jailed workspace for in-process tools | Reads and writes outside the allowlist | `native_escapes.rs`, `workspace_jail.rs`, `workspace_path` fuzz |
| Network | Landlock net ABI 4+ (Linux 6.7+), plus seccomp socket filter | `connect` and `bind` | `native_escapes.rs` |
| Syscalls | seccomp allowlist; `clone3` returns `ENOSYS` | Fork bombs, `ptrace`, namespace games | `native_escapes.rs` |
| Resources | rlimits (CPU, memory, file size, processes) | Runaway tools | `native_escapes.rs` |
| WASM | wasmtime component model, empty linker, fuel, epoch deadline, store limits | Host access of any kind | `wasm.rs` (18 tests) |
| Audit | SHA-256 hash chain, fail-closed on append error | Silent edits and deletions | `properties.rs`, `audit_file` fuzz |
| Logs | Redaction before write | Credentials in logs and the audit log | `ghost-observability/tests`, `properties.rs` |
| Self-test | `ghost serve` runs the escape probes at startup and counts failures | A host whose sandbox silently stopped working | `cli.rs` |
| IPC | 0600 socket, `SO_PEERCRED` same-uid check | Other local users driving the core | `ghost-ipc/tests/uds.rs` |

## Threat model (STRIDE)

Assets: the host filesystem outside the workspace, credentials in the environment, the audit log,
the policy file, model provider keys.

| | Threat | Mitigation | Residual risk |
|---|---|---|---|
| **S**poofing | A local process impersonates the gateway | Socket mode 0600, peer uid check | Same-uid processes are trusted. Run the core under a dedicated account. |
| **T**ampering | Edit the audit log to hide a call | Hash chain; `ghost audit verify`; `trace` refuses a broken log; open fails closed | Tail truncation. Anchor `head()` externally. |
| **T**ampering | A tool writes to the policy or config | Native tools run with write access to the configured `write_paths` only; config is mounted read-only in the container | A root user on the host can still edit. |
| **R**epudiation | "The model never ran that" | Every call is audited before it runs, with the matching policy rule | The log proves what the core did, not who approved; approvals record the channel only. |
| **I**nformation disclosure | Secrets in tool args or logs | Key-based redaction before audit and logging; `secret` privacy never leaves the node | Secrets in free text under a non-sensitive key aren't detected, except `Bearer`/`Basic` values and `sk-` keys in log lines. |
| **I**nformation disclosure | Tool reads host files | Landlock allowlist; jail | Kernels older than 5.13 have no Landlock; the default profile requires it, so the helper refuses to run and says so. The in-process workspace jail is a lexical check with a window between check and open; Landlock covers that window for native tools, not for `workspace.*`. Don't let other processes write into a live workspace. |
| **D**enial of service | Plan loops or tool hangs | Token, wall-clock and tool-call budgets; per-call timeout; rlimits; WASM fuel | Memory pressure from many concurrent runs; limit at the gateway (#231). |
| **E**levation of privilege | Sandbox escape | no-new-privs, Landlock, seccomp, empty-import WASM | Kernel bugs. Keep the kernel patched. |

## Native sandbox

`ghost-sandbox-exec` runs between the core and the tool. It applies, in order: `PR_SET_NO_NEW_PRIVS`,
rlimits, Landlock (filesystem, and network when the kernel supports it), then seccomp, then `exec`s
the tool. Seccomp goes last because installing it needs a few syscalls the filter later forbids. A
second filter turns `clone3` into `ENOSYS` so libc falls back to `clone`, which the main filter
can then inspect.

If a requested layer isn't available, the helper exits 125 and the tool doesn't run. In particular,
asking for a network allowlist on a kernel without Landlock ABI 4 is an error, not a silent downgrade.

Running as root weakens one layer: root bypasses `RLIMIT_NPROC`. The seccomp fork ban is what holds
the line there, and the tests check it. Run the core as an unprivileged user anyway.

## WASM sandbox

Components are instantiated with an empty linker. A component that imports anything, including
WASI, fails to instantiate. Fuel bounds instructions, an epoch deadline bounds wall-clock time, and
`StoreLimits` bounds memory and table growth. The tool ABI is one export,
`run: func(input: string) -> result<string, string>`; see [RFC-0002](rfc/0002-wasm-tool-abi-v2.md)
for the proposed successor.

## Audit log

Each line is one record. The hash covers `ghost-audit-v1\0 || seq || ts || prev_hash || compact_json(event)`.

What it detects: an edited record, a deleted record in the middle, reordered records, a spliced
record. What it doesn't: removal of the last N records, because the remaining prefix is a valid chain.
`ghost audit verify` prints the head hash (`ok: 6 records, head <sha256>`). Record it somewhere the core can't write if tail truncation matters to you.

## Supply chain

`cargo-deny` gates advisories, licenses, banned crates (OpenSSL is banned; TLS is rustls) and
unknown registries on every PR. `cargo-audit`, `govulncheck`, `gosec`, Trivy and gitleaks run
weekly and when lockfiles change.

A tagged release is built by `.github/workflows/release.yml` from the tagged commit, on the pinned
toolchain, with no build cache. Each release carries:

| Artifact | Proof |
|---|---|
| `ghost-<version>-<target>.tar.gz` for linux x86_64 and aarch64 | cosign keyless signature bundle (`.sigstore.json`) |
| The same archives | SLSA level 3 provenance from `slsa-github-generator` (`ghost-<version>.intoto.jsonl`) |
| The same archives | SPDX SBOM from `Cargo.lock`, attached as a signed attestation (`.sbom.sigstore.json`) |
| `ghcr.io/ghost-tools/ghost:<version>`, linux amd64 and arm64 | cosign signature, SBOM attestation and SLSA container provenance |
| `.deb` and `.rpm` packages | Listed in `SHA256SUMS`; covered by the release's provenance only through the archives they're built from |

The container image is assembled from the same signed binaries as the archives, not rebuilt, so the
bytes match. The archives are deterministic given identical binaries (sorted entries, fixed owner
and mtime, no gzip timestamp); the binaries themselves aren't claimed to be bit-for-bit reproducible.

**No release has been cut yet.** The pipeline has been checked with `actionlint` and its scripts
have local tests, but the signing and provenance steps only run on a real tag, so the commands below
are untested against a real release until the first one ships (#402).

### Verifying a release

You need [`cosign`](https://docs.sigstore.dev/cosign/) and
[`slsa-verifier`](https://github.com/slsa-framework/slsa-verifier). The signing identity is the
release workflow at the tag, issued by GitHub's OIDC provider.

```sh
v=0.4.2
f=ghost-$v-x86_64-unknown-linux-gnu.tar.gz
base=https://github.com/ghost-tools/ghost/releases/download/v$v
curl -fsSLO "$base/$f" -O "$base/$f.sigstore.json" -O "$base/$f.sbom.sigstore.json" -O "$base/ghost-$v.intoto.jsonl"
id="https://github.com/ghost-tools/ghost/.github/workflows/release.yml@refs/tags/v$v"
iss=https://token.actions.githubusercontent.com

# 1. Signature: this exact file was signed by the release workflow at this tag.
cosign verify-blob --bundle "$f.sigstore.json" --certificate-identity "$id" --certificate-oidc-issuer "$iss" "$f"

# 2. Provenance: it was built from this repository at this tag.
slsa-verifier verify-artifact "$f" --provenance-path "ghost-$v.intoto.jsonl" \
  --source-uri github.com/ghost-tools/ghost --source-tag "v$v"

# 3. SBOM attestation, signed by the same workflow.
cosign verify-blob-attestation --bundle "$f.sbom.sigstore.json" --type spdxjson \
  --certificate-identity "$id" --certificate-oidc-issuer "$iss" "$f"

# 4. The container image.
cosign verify "ghcr.io/ghost-tools/ghost:$v" --certificate-identity "$id" --certificate-oidc-issuer "$iss"
```

If a check fails, don't run the file; report it as described in [SECURITY.md](../SECURITY.md).

## Pentest checklist

- [ ] `ghost doctor` reports every probe blocked on the target kernel.
- [ ] Socket is mode 0600 and owned by the service user; a second user can't connect.
- [ ] `policy.json` and `ghost.toml` aren't writable by the service user in production.
- [ ] A plan naming `shell` is refused with the default policy.
- [ ] With `shell` enabled, a call without approval never starts.
- [ ] `ghost audit verify` passes; flip one byte in a record and it fails.
- [ ] Logs from a run with `Authorization: Bearer ...` in a tool argument contain no token.
- [ ] A WASM component importing `wasi:filesystem` fails to instantiate.
- [ ] Metrics endpoint isn't reachable from outside the cluster or host.

## Disclosure

Fixes follow a 90-day window from the report. Details in [SECURITY.md](../SECURITY.md).
