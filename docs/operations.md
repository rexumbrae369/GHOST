# Operations

How to run GHOST, what to watch, and what to do when it misbehaves.

## Deployment shapes

| Shape | Where | Notes |
|---|---|---|
| Binary | Laptop or VM | `ghost run` in-process, or `ghost serve` for clients |
| systemd | Linux hosts | `deploy/systemd/ghost-core.service`; see the README next to it |
| Docker Compose | Single host | `docker-compose.yaml`; core only, gateway under a profile |
| Kubernetes | Cluster | Helm chart in `deploy/helm/ghost`, or kustomize in `deploy/k8s` |
| Nomad | Cluster | `deploy/nomad/ghost.nomad.hcl` |
| Terraform | EKS, GKE, AKS | `deploy/terraform/modules/ghost` wraps the Helm release |

Every shape runs one core per state directory. High availability needs shared state (#318) and a
multi-node bus (#344); until then, don't raise `replicaCount` above 1. The chart refuses to render
more than one replica unless `highAvailability.acknowledged=true`.

## Configuration

`$GHOST_HOME` (default `~/.ghost`, `/var/lib/ghost` in the image) holds:

| File | Purpose | Missing means |
|---|---|---|
| `ghost.toml` | Budgets, audit fsync, shell, WASM directory, default provider | Defaults |
| `policy.json` | Ordered rules | The baseline policy (workspace and `calc` allowed) |
| `audit.jsonl` | The audit log | Created on first run |
| `workspace/` | Files tools can touch | Created on first run |
| `wasm/` | `*.wasm` components | No WASM tools |

A config file that exists and doesn't parse is an error, not a fallback to defaults. Unknown keys are
errors too. Exit codes: 0 success, 1 the thing you asked about failed, 2 usage or configuration error.

## Metrics

`ghost serve` exposes `/metrics` (Prometheus text) and `/healthz` on `--metrics-addr`
(`127.0.0.1:9464` by default; the image and chart bind `0.0.0.0`, so restrict access with a
NetworkPolicy).

| Metric | Labels | Use |
|---|---|---|
| `ghost_runs_total` | `status` | Run outcomes: `succeeded`, `plan_failed`, `denied`, `rejected`, `failed`, `aborted` |
| `ghost_tool_calls_total` | `tool`, `outcome` | Which tools run and how they end |
| `ghost_policy_denials_total` | `rule` | Which rule refused a step; `default-deny` means nothing matched |
| `ghost_sandbox_escapes_total` | `kind` (`fs`, `net`, `fork`, `ptrace`) | Escape probes that succeeded; `ghost serve` runs them once at startup. Present at 0 from startup |
| `ghost_run_duration_seconds` | | Histogram of run wall-clock time |
| `ghost_events_lagged_total` | | Events a slow subscriber missed |

Provider latency (`provider_latency_seconds`) is exported by the gateway. A histogram of per-step
tool dispatch time isn't exported yet (#276); the benchmark in [benchmarks.md](benchmarks.md) is the
only dispatch number we have.

## Logs

JSON, one object per line, on stderr. A formatter redacts values under `authorization`, `proxy-authorization`, `cookie`, `set-cookie`,
`token`, `access_token`, `refresh_token`, `secret`, `password`, `passwd`, `api_key`, `apikey`,
`x-api-key`, `private_key` and `env` (and keys ending in `_` or `-` plus one of those), and
scrubs `Bearer`, `Basic` and `sk-` values in message text. Set the filter with `--log`
(`RUST_LOG` syntax). Traces export over OTLP when the binary is built with the `otlp` feature and
`OTEL_EXPORTER_OTLP_ENDPOINT` is set.

## SLOs

| SLO | Target | Window | Source |
|---|---|---|---|
| Planner latency p99 | under 800 ms | 28 days | Model latency plus about 0.13 ms of planner overhead |
| Tool dispatch p99 | under 5 ms | 28 days | Policy, audit and dispatch; currently benchmark-only |
| Gateway availability | 99.95% | 28 days | Successful responses over total, excluding client 4xx |

Gateway availability at 99.95% allows about 20 minutes of error budget per 28 days. The first two
SLOs can't be measured in production until the gateway's provider histogram and #276 land.

### Error budget policy

- Budget over 50% remaining: ship normally.
- Under 50%: changes to the request path need a second reviewer and a rollback plan in the pull request.
- Exhausted: freeze feature releases for the affected component. Only reliability fixes and
  security patches go out until the budget recovers.
- A single incident that burns more than 20% of the budget gets a written postmortem within 5 business days.

## Alerts

Examples using metrics that exist today. Tune thresholds to your traffic.

```yaml
groups:
  - name: ghost
    rules:
      - alert: GhostSandboxEscape
        expr: increase(ghost_sandbox_escapes_total[5m]) > 0
        labels: { severity: page }
        annotations: { runbook: docs/runbooks/sandbox-escape.md }
      - alert: GhostRunsFailing
        expr: sum(rate(ghost_runs_total{status="failed"}[10m])) / sum(rate(ghost_runs_total[10m])) > 0.2
        for: 10m
        labels: { severity: ticket }
      - alert: GhostEventsDropped
        expr: rate(ghost_events_lagged_total[5m]) > 0
        for: 15m
        labels: { severity: ticket }
```

## Releases

`just release vX.Y.Z` checks the tree is clean and that `CHANGELOG.md` has a `## [X.Y.Z]` section,
then creates a signed tag and pushes it. The tag starts `.github/workflows/release.yml`:

1. **verify**: the tag matches the `ghost-cli` version, the changelog section exists (it becomes the
   release notes), and the vendored protos match `proto/`.
2. **build**: `cargo build --release --locked` for linux x86_64 and aarch64 on native runners with
   the pinned toolchain, then a smoke test of the binary and `scripts/package.sh`.
3. **sign and attest**: cosign keyless signatures, an SPDX SBOM, and SLSA level 3 provenance.
4. **images and packages**: a multi-arch image built from the archives' binaries (signed, with SBOM
   and provenance), plus `.deb` and `.rpm` through nfpm.
5. **publish**: a GitHub release with every file above, then the Homebrew tap, then crates.io in
   dependency order. The tap and crates steps skip themselves when their tokens aren't set.

The Go services are built by goreleaser in the same run once `go.work` exists (#231). apt and rpm
*repositories* aren't set up: the packages are release assets until someone decides where to host
a repository (#403). Checking a release is covered in
[security.md](security.md#verifying-a-release). Nothing has been published from this pipeline yet (#402).

Why not cargo-dist: it builds one archive per package, and `ghost` has to ship next to
`ghost-sandbox-exec` and `ghost-sandbox-probe`, which live in a different package. A custom
packaging script keeps all three in one archive.

## Upgrades

Config files are versioned with the binary: a new release that renames a key rejects the old name
with a message, and the changelog says so. The audit record format carries a version prefix in its
hash input (`ghost-audit-v1`); a future format would verify old records under the old rule.

## On-call

The first hour of an incident is in the runbooks:

| Symptom | Runbook |
|---|---|
| `ghost audit verify` fails, or `trace` refuses to print | [audit-chain-broken.md](runbooks/audit-chain-broken.md) |
| Steps stuck waiting | [approvals-stuck.md](runbooks/approvals-stuck.md) |
| `ghost doctor` reports a blocked layer as missing | [sandbox-unsupported.md](runbooks/sandbox-unsupported.md) |
| Runs fail with an audit error | [disk-full.md](runbooks/disk-full.md) |
| `ghost_sandbox_escapes_total` increased or `sandbox escape` in the logs | [sandbox-escape.md](runbooks/sandbox-escape.md) |
