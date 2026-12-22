#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

//! Sandbox benchmarks: compiling the seccomp filter, and one WASM call end to end.
//! The filter size printed at startup is what vendors/zig-seccomp is compared against.

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use ghost_sandbox::native::{build_filters, NativeProfile, NetPolicy};
use ghost_sandbox::wasm::{WasmHost, WasmLimits};

const ECHO: &str = r#"(component
  (core module $m
    (memory (export "memory") 1)
    (global $bump (mut i32) (i32.const 1024))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      (local $p i32) (local.set $p (global.get $bump))
      (global.set $bump (i32.add (global.get $bump) (local.get 3))) (local.get $p))
    (func (export "run") (param $ptr i32) (param $len i32) (result i32)
      (i32.store8 (i32.const 0) (i32.const 0)) (i32.store (i32.const 4) (local.get $ptr))
      (i32.store (i32.const 8) (local.get $len)) (i32.const 0)))
  (core instance $i (instantiate $m))
  (func (export "run") (param "input" string) (result (result string (error string)))
    (canon lift (core func $i "run") (memory (core memory $i "memory")) (realloc (core func $i "realloc")))))"#;

fn bench_filters(c: &mut Criterion) {
    for (name, net, fork) in [("no net, no fork", NetPolicy::None, false), ("net + fork", NetPolicy::Any, true)] {
        let p = NativeProfile { net, allow_fork: fork, ..NativeProfile::default() };
        let (main, extra) = build_filters(&p).unwrap();
        eprintln!(
            "seccomp filter [{name}]: {} BPF instructions ({} bytes), extra filter: {:?}",
            main.len(),
            main.len() * 8,
            extra.map(|f| f.len())
        );
    }
    let p = NativeProfile::default();
    c.bench_function("seccomp/build_filters (default profile)", |b| b.iter(|| black_box(build_filters(&p).unwrap())));
}

fn bench_wasm(c: &mut Criterion) {
    let host = WasmHost::new(WasmLimits::default()).unwrap();
    let m = host.compile(ECHO.as_bytes()).unwrap();
    c.bench_function("wasm/echo call (fresh store per call)", |b| b.iter(|| black_box(host.run(&m, "hello").unwrap())));
}

criterion_group!(benches, bench_filters, bench_wasm);
criterion_main!(benches);
