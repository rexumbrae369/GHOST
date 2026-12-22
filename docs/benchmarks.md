# Benchmarks

Everything on this page was measured on the machine described below and can be reproduced with the
commands shown. It's a small shared VM, not a tuned benchmark rig. Treat the numbers as a floor for
what a normal laptop will do and a poor guide to what a dedicated server will do.

## Environment

| | |
|---|---|
| CPU | Intel Xeon @ 2.30 GHz, 2 vCPU (virtualized) |
| Memory | 7 GB |
| Kernel | Linux 6.18.44 |
| Toolchain | rustc 1.97.0, release profile (thin LTO, `codegen-units = 1`) |
| Pinning, governor, turbo | Not controllable inside the VM |

The numbers in the spec this project started from assumed a Ryzen 9 7950X. We don't have one in CI,
so no number here claims to come from one. When someone runs this on dedicated hardware, add a
second table with the environment filled in.

## Per-operation latency

`cargo bench -p ghost-core --bench latency`

Each row times individual calls with `Instant`, discards the first 10% as warm-up, sorts the
samples and reads p50 and p99. Three consecutive runs; the table shows the middle value of the
three for each cell, and the spread is in the notes.

| Workload | Samples per run | p50 | p99 |
|---|---:|---:|---:|
| Event bus, 50k events/s offered | 180,000 | 17.5 µs | 74.0 µs |
| Workspace read, 4 KiB | 45,000 | 65.6 µs | 117.9 µs |
| Workspace write, 4 KiB (no fsync) | 18,000 | 190.4 µs | 495.1 µs |
| Policy check, 3 rules | 450,000 | 90 ns | 142 ns |
| Audit append, in memory | 90,000 | 1.43 µs | 3.64 µs |
| Planner, valid on first try | 45,000 | 64.3 µs | 129.1 µs |
| Planner, one validation retry | 45,000 | 73.0 µs | 153.7 µs |

Notes:

- Spread across the three runs: event bus p50 10.8 to 18.0 µs; workspace read p50 57.1 to 75.4 µs;
  planner valid p50 61.2 to 81.0 µs. A 2 vCPU VM with neighbors is noisy; read these as magnitudes.
- Worst single samples are in the milliseconds on every row (scheduler preemption); the `max`
  column printed by the harness is deliberately not in this table.
- Timer overhead (two `Instant::now` calls) is included in every cell, roughly 25 to 40 ns. It
  matters only for the policy row.
- The event bus row paces a producer at 50,000 events per second and measures publish to receipt.
  The producer spins with `yield_now`, so it competes with the consumer for the 2 vCPUs.
- The planner rows use the mock provider, so they measure validation, schema checks and retry
  logic, not model latency. The retry overhead is the difference between the last two rows,
  roughly 9 µs at p50. With a real provider the second model call dominates by several orders of magnitude.
- Provider fan-out against a local Ollama needs the Go router (#231), so there's no row for it.

## Component benchmarks

Criterion medians from the same VM (`cargo bench --workspace`). Criterion reports typical time per
call, not percentiles.

| Benchmark | Median |
|---|---:|
| seccomp filter build | 16 µs |
| WASM echo call (warm) | 17 µs |
| IPC unary `Approve` over a Unix socket | 128 µs |
| IPC complete `Run` streaming a `calc` plan | 264 µs |
| log scrub, clean line | 401 ns |
| log scrub, line with a bearer token and an `sk-` key | 852 ns |

The seccomp filter is 618 BPF instructions (4,944 bytes) with no network or fork rules, and 719
with both; the second filter that maps `clone3` to `ENOSYS` is 10 instructions. These are the
baseline any alternative filter compiler has to beat (#361).

## SLO targets and what these numbers say about them

| SLO | Target | What we can say today |
|---|---|---|
| Planner p99 | under 800 ms | The planner's own overhead is about 0.13 ms; the target is a model-latency budget |
| Tool dispatch p99 | under 5 ms | Policy, audit and workspace operations each sit under 1 ms at p99 on this VM |
| Gateway availability | 99.95% | No gateway in this checkout; not measurable (#231) |

## Methodology

**Warm-up.** The latency harness discards the first 10% of samples per row. Criterion uses its
default 3 s warm-up.

**Iterations.** From 18,000 (workspace writes, bound by file creation) to 450,000 (policy) per run;
the counts are in the table. Criterion chooses its own sample sizes.

**Percentiles.** Computed from the sorted per-call samples, nearest-rank, not from batch means.

**What isn't controlled.** CPU frequency scaling, SMT siblings, other tenants on the host and page
cache state. For a controlled run: pin to isolated cores (`taskset -c 2,3`), set the performance
governor, disable turbo, run three or more times, and report the spread.

**Reproduce.**

```sh
cargo bench -p ghost-core --bench latency
cargo bench --workspace
```

## Load test

The 200 requests-per-second, 5-minute k6 scenario in the project's test plan targets the gateway.
It lives in `tests/load` once the gateway exists (#231); until then there's no load-test result
to report.
