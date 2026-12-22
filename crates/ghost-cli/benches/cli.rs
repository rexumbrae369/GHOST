#![allow(missing_docs, clippy::unwrap_used)]

//! Whole-process cost of the CLI: spawn, parse config, run a plan on the mock provider, exit.
//! This is what a script that calls `ghost run` in a loop pays per call.

use std::process::{Command, Stdio};

use criterion::{criterion_group, criterion_main, Criterion};

fn ghost(home: &std::path::Path, args: &[&str]) -> std::process::ExitStatus {
    Command::new(env!("CARGO_BIN_EXE_ghost"))
        .env("GHOST_HOME", home)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
}

fn cli(c: &mut Criterion) {
    let home = tempfile::tempdir().unwrap();
    assert!(ghost(home.path(), &["init"]).success());
    let mut g = c.benchmark_group("process");
    g.sample_size(30);
    g.bench_function("ghost --version", |b| b.iter(|| assert!(ghost(home.path(), &["--version"]).success())));
    g.bench_function("ghost run, mock provider, one workspace.write", |b| {
        b.iter(|| assert!(ghost(home.path(), &["run", "create hello.txt with hello", "--provider", "mock"]).success()))
    });
    g.finish();
}

criterion_group!(benches, cli);
criterion_main!(benches);
