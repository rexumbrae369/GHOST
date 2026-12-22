#![allow(missing_docs)]

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use ghost_observability::scrub::scrub_str;

fn scrub(c: &mut Criterion) {
    let clean = "step s1 finished: workspace.write notes/todo.txt (4096 bytes) in 212 us";
    let dirty =
        "retrying with Authorization: Bearer abcdef0123456789abcdef0123456789 after sk-live1234567890abcdef failed";
    c.bench_function("scrub_str clean line", |b| b.iter(|| scrub_str(black_box(clean))));
    c.bench_function("scrub_str line with a bearer token and an sk- key", |b| b.iter(|| scrub_str(black_box(dirty))));
}

criterion_group!(benches, scrub);
criterion_main!(benches);
