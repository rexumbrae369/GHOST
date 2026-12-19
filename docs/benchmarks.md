# Benchmarks

## Method

Run `just bench` on an otherwise idle Linux 6.8 host with an AMD Ryzen 9 7950X, 64 GB DDR5, and NVMe storage. Pin the benchmark process to one CCD with `taskset`, disable turbo, warm each target for 10 s, collect 100 iterations, and retain raw Criterion and Go benchmark output.

Use Criterion 0.5 for Rust and `go test -bench` followed by benchstat for Go. Record the compiler versions, kernel, governor, git revision, and local Ollama model digest beside each result. Do not compare results from a different host to the release baseline.

## Workloads

The suite measures event publication at 50k/s, workspace reads and writes, policy checks, local-Ollama provider fan-out, and planner validation retry. The k6 scenario sustains 200 requests/s for 5 min; its p99 threshold is 500 ms.

## Publication rule

Release notes include p50 and p99 only after the raw output is attached to the release artifact. A result that misses the SLO opens a performance regression issue and blocks promotion.
