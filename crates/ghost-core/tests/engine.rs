#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use ghost_core::audit::{verify_file, FileAuditSink};
use ghost_core::error::AuditError;
use ghost_core::executor::DefaultExecutor;
use ghost_core::planner::SchemaPlanner;
use ghost_core::tool::ToolRegistry;
use ghost_core::types::EventKind;
use ghost_core::{
    AutoApprover, Engine, EventBus, InProcBus, JailedWorkspace, MockProvider, RulePolicy, RunOptions, RunStatus,
};

struct Stack {
    engine: Engine,
    bus: Arc<InProcBus>,
    dir: tempfile::TempDir,
}

fn stack() -> Stack {
    let dir = tempfile::tempdir().unwrap();
    let ws_root = dir.path().join("ws");
    std::fs::create_dir(&ws_root).unwrap();
    let tools = Arc::new(ToolRegistry::with_builtin());
    let audit = Arc::new(FileAuditSink::open(dir.path().join("audit.jsonl"), false).unwrap());
    let bus = Arc::new(InProcBus::new(256));
    let planner = Arc::new(SchemaPlanner::new(Arc::new(MockProvider::heuristic()), tools.clone()).unwrap());
    let exec = Arc::new(DefaultExecutor::new(
        tools,
        Arc::new(RulePolicy::baseline()),
        Arc::new(AutoApprover(false)),
        audit.clone(),
        Arc::new(JailedWorkspace::new(&ws_root).unwrap()),
    ));
    Stack { engine: Engine::new(planner, exec, audit, bus.clone()), bus, dir }
}

#[tokio::test]
async fn hello_txt_end_to_end() {
    let s = stack();
    let mut sub = s.bus.subscribe();
    let res = s.engine.run(RunOptions { seed: Some(1), ..RunOptions::new("create hello.txt with hello") }).await;

    assert_eq!(res.status, RunStatus::Succeeded, "{res:?}");
    assert_eq!(std::fs::read_to_string(s.dir.path().join("ws/hello.txt")).unwrap(), "hello");

    let report = verify_file(s.dir.path().join("audit.jsonl")).unwrap();
    // run_started, plan_created, policy_decision, tool_call, tool_result, run_finished
    assert_eq!(report.records, 6);

    let mut kinds = Vec::new();
    while kinds.last().map(String::as_str) != Some("run_finished") {
        let ev = tokio::time::timeout(Duration::from_secs(1), sub.next()).await.unwrap().unwrap();
        kinds.push(serde_json::to_value(&ev.kind).unwrap()["type"].as_str().unwrap().to_owned());
        if let EventKind::RunFinished { status } = &ev.kind {
            assert!(status.is_success());
        }
    }
    assert_eq!(
        kinds,
        ["run_started", "plan_ready", "step_started", "policy_decision", "step_finished", "run_finished"]
    );
}

#[tokio::test]
async fn unplannable_goal_fails_closed_and_touches_nothing() {
    let s = stack();
    let res = s.engine.run(RunOptions::new("reticulate splines")).await;
    assert!(matches!(res.status, RunStatus::PlanFailed { .. }), "{res:?}");
    assert!(std::fs::read_dir(s.dir.path().join("ws")).unwrap().next().is_none());
    assert!(verify_file(s.dir.path().join("audit.jsonl")).is_ok());
}

#[tokio::test]
async fn seeded_runs_get_stable_ids_and_unseeded_runs_do_not() {
    let s = stack();
    let a = s.engine.run(RunOptions { seed: Some(9), ..RunOptions::new("calc 1+1") }).await;
    let b = s.engine.run(RunOptions { seed: Some(9), ..RunOptions::new("calc 1+1") }).await;
    assert_eq!(a.run_id, b.run_id);
    let c = s.engine.run(RunOptions::new("calc 1+1")).await;
    let d = s.engine.run(RunOptions::new("calc 1+1")).await;
    assert_ne!(c.run_id, d.run_id);
}

#[tokio::test]
async fn calc_runs_without_a_workspace() {
    let s = stack();
    let res = s.engine.run(RunOptions::new("calc (2 + 3) * 4")).await;
    assert_eq!(res.steps[0].output["result"], 20.0);
}

#[tokio::test]
async fn path_escape_attempt_is_an_error_not_a_write() {
    let s = stack();
    let res = s.engine.run(RunOptions::new("create ../escaped.txt with pwned")).await;
    assert!(matches!(res.status, RunStatus::Failed { .. }), "{res:?}");
    assert!(!s.dir.path().join("escaped.txt").exists());
}

#[tokio::test]
async fn editing_the_audit_file_is_detected_and_reopen_fails_closed() {
    let s = stack();
    s.engine.run(RunOptions::new("create a.txt with one")).await;
    s.engine.run(RunOptions::new("create b.txt with two")).await;
    let path = s.dir.path().join("audit.jsonl");
    assert!(verify_file(&path).is_ok());

    // Flip one byte inside the second record's goal text.
    let original = std::fs::read_to_string(&path).unwrap();
    let tampered = original.replacen("one", "ONE", 1);
    assert_ne!(original, tampered);
    std::fs::write(&path, &tampered).unwrap();

    match verify_file(&path) {
        Err(AuditError::Tampered { seq, .. }) => assert!(seq <= 1, "first affected record is early: {seq}"),
        other => panic!("expected tamper error, got {other:?}"),
    }
    assert!(FileAuditSink::open(&path, false).is_err(), "must refuse to append to a tampered log");
}

#[tokio::test]
async fn deleting_a_middle_record_is_detected() {
    let s = stack();
    s.engine.run(RunOptions::new("create a.txt with one")).await;
    let path = s.dir.path().join("audit.jsonl");
    let lines: Vec<String> = std::fs::read_to_string(&path).unwrap().lines().map(str::to_owned).collect();
    let mut cut = lines.clone();
    cut.remove(2);
    std::fs::write(&path, cut.join("\n") + "\n").unwrap();
    assert!(matches!(verify_file(&path), Err(AuditError::Tampered { seq: 3, .. })));
}

#[tokio::test]
async fn reopening_a_clean_log_continues_the_chain() {
    let s = stack();
    s.engine.run(RunOptions::new("calc 1+1")).await;
    let path = s.dir.path().join("audit.jsonl");
    let before = verify_file(&path).unwrap();
    let sink = FileAuditSink::open(&path, false).unwrap();
    assert_eq!(sink.head(), before.head);
    ghost_core::AuditSink::append(
        &sink,
        ghost_core::AuditEvent::RunFinished { run_id: "x".into(), status: "ok".into() },
    )
    .await
    .unwrap();
    assert_eq!(verify_file(&path).unwrap().records, before.records + 1);
}
