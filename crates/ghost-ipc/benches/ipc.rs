#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

//! gRPC-over-UDS round trip: the cost of one unary call between the Go and Rust halves.

use std::sync::Arc;

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use ghost_core::audit::MemoryAuditSink;
use ghost_core::executor::DefaultExecutor;
use ghost_core::policy::RulePolicy;
use ghost_core::tool::ToolRegistry;
use ghost_core::{
    AutoApprover, ChannelApprover, Engine, EventBus, InProcBus, MemoryWorkspace, MockProvider, SchemaPlanner,
};
use ghost_ipc::pb::run_service_client::RunServiceClient;
use ghost_ipc::pb::{self};
use ghost_ipc::server::RunServer;
use ghost_ipc::{connect_uds, serve_uds};

fn bench_ipc(c: &mut Criterion) {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("ghost.sock");

    let tools = Arc::new(ToolRegistry::with_builtin());
    let audit = Arc::new(MemoryAuditSink::new());
    let bus = Arc::new(InProcBus::new(1024));
    let exec = Arc::new(DefaultExecutor::new(
        tools.clone(),
        Arc::new(RulePolicy::baseline()),
        Arc::new(AutoApprover(false)),
        audit.clone(),
        Arc::new(MemoryWorkspace::new()),
    ));
    let planner = Arc::new(SchemaPlanner::new(Arc::new(MockProvider::heuristic()), tools).unwrap());
    let engine = Arc::new(Engine::new(planner, exec, audit, bus.clone() as Arc<dyn EventBus>));
    let server = RunServer::new(engine, bus, Arc::new(ChannelApprover::new()));

    rt.spawn({
        let sock = sock.clone();
        async move { serve_uds(sock, server, None, std::future::pending()).await }
    });
    let mut client = rt.block_on(async {
        for _ in 0..200 {
            if sock.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        RunServiceClient::new(connect_uds(&sock).await.unwrap())
    });

    let mut g = c.benchmark_group("ipc");
    g.bench_function("unary Approve round trip (UDS)", |b| {
        b.iter(|| {
            rt.block_on(async {
                black_box(
                    client
                        .approve(pb::ApproveRequest { run_id: "r".into(), step_id: "s".into(), approved: true })
                        .await
                        .unwrap(),
                )
            })
        });
    });
    g.bench_function("Run calc 1+1, stream to completion (UDS)", |b| {
        b.iter(|| {
            rt.block_on(async {
                let mut s = client
                    .run(pb::RunRequest {
                        goal: "calc 1+1".into(),
                        seed: Some(1),
                        privacy: pb::Privacy::Public.into(),
                        ..Default::default()
                    })
                    .await
                    .unwrap()
                    .into_inner();
                let mut n = 0;
                while s.message().await.unwrap().is_some() {
                    n += 1;
                }
                black_box(n)
            })
        });
    });
    g.finish();
}

criterion_group!(benches, bench_ipc);
criterion_main!(benches);
