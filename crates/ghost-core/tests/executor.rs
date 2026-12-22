#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{audit_types, fixture, plan, run_request, step, write_step};
use ghost_core::audit::{AuditEvent, AuditSink};
use ghost_core::error::AuditError;
use ghost_core::executor::{ChannelApprover, Executor};
use ghost_core::policy::{DenyAll, Effect, Rule, RulePolicy};
use ghost_core::types::{AbortReason, Budget, RunStatus};
use ghost_core::AutoApprover;
use serde_json::json;

fn allow_shell() -> RulePolicy {
    let mut p = RulePolicy::baseline();
    p.rules.push(Rule {
        id: "allow-shell".into(),
        tool: "shell".into(),
        effect: Effect::Allow,
        max_risk: None,
        privacy_at_most: None,
        reason: None,
    });
    p
}

#[tokio::test]
async fn allowed_step_runs_and_the_audit_chain_is_valid() {
    let fx = fixture(RulePolicy::baseline(), AutoApprover(false));
    let res =
        fx.exec.run(run_request(&fx, plan(vec![write_step("s1", "hello.txt", "hello")]), Budget::default())).await;

    assert_eq!(res.status, RunStatus::Succeeded);
    assert_eq!(fx.ws.snapshot().get("hello.txt").map(Vec::as_slice), Some(b"hello".as_slice()));
    assert_eq!(audit_types(&fx.audit), ["policy_decision", "tool_call", "tool_result", "run_finished"]);
    assert_eq!(fx.audit.verify().unwrap().records, 4);
}

#[tokio::test]
async fn denied_step_never_reaches_the_tool_or_the_tool_call_audit() {
    let fx = fixture(RulePolicy::baseline(), AutoApprover(true));
    let res =
        fx.exec.run(run_request(&fx, plan(vec![step("s1", "shell", json!({ "cmd": "id" }))]), Budget::default())).await;

    match res.status {
        RunStatus::Denied { rule, .. } => assert_eq!(rule, "default-deny"),
        other => panic!("expected Denied, got {other:?}"),
    }
    assert!(res.steps.is_empty());
    assert!(!audit_types(&fx.audit).contains(&"tool_call".to_owned()));
}

#[tokio::test]
async fn deny_all_blocks_everything() {
    let fx = fixture(DenyAll, AutoApprover(true));
    let res = fx.exec.run(run_request(&fx, plan(vec![write_step("s1", "a.txt", "x")]), Budget::default())).await;
    assert!(matches!(res.status, RunStatus::Denied { .. }));
    assert!(fx.ws.snapshot().is_empty());
}

#[tokio::test]
async fn high_risk_needs_approval_even_when_a_rule_allows_it() {
    let fx = fixture(allow_shell(), AutoApprover(false));
    let res = fx.exec.run(run_request(&fx, plan(vec![step("s1", "shell", json!({}))]), Budget::default())).await;
    assert_eq!(res.status, RunStatus::Rejected { step: "s1".into() });
    assert_eq!(audit_types(&fx.audit), ["policy_decision", "approval_resolved", "run_finished"]);

    let fx = fixture(allow_shell(), AutoApprover(true));
    let res = fx.exec.run(run_request(&fx, plan(vec![step("s1", "shell", json!({}))]), Budget::default())).await;
    assert_eq!(res.status, RunStatus::Succeeded);
}

#[tokio::test]
async fn channel_approver_waits_for_ghost_approve() {
    let approver = Arc::new(ChannelApprover::new());
    let fx = fixture(allow_shell(), ArcApprover(approver.clone()));
    let exec = fx.exec.clone();
    let req = run_request(&fx, plan(vec![step("s1", "shell", json!({ "cmd": "id" }))]), Budget::default());
    let handle = tokio::spawn(async move { exec.run(req).await });

    let pending = loop {
        let p = approver.pending();
        if !p.is_empty() {
            break p;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    assert_eq!((pending[0].run_id.as_str(), pending[0].step_id.as_str()), ("run_test", "s1"));
    assert!(approver.resolve("run_test", "s1", true));
    assert_eq!(handle.await.unwrap().status, RunStatus::Succeeded);
    assert!(approver.pending().is_empty());
    assert!(!approver.resolve("run_test", "s1", true), "second resolve finds nothing");
}

struct ArcApprover(Arc<ChannelApprover>);

#[async_trait::async_trait]
impl ghost_core::Approver for ArcApprover {
    async fn approve(&self, req: &ghost_core::executor::ApprovalRequest) -> bool {
        self.0.approve(req).await
    }
}

#[tokio::test]
async fn tool_call_ceiling_aborts_with_partial_results() {
    let fx = fixture(RulePolicy::baseline(), AutoApprover(false));
    let budget = Budget { max_tool_calls: 1, ..Budget::default() };
    let p = plan(vec![write_step("s1", "a.txt", "1"), write_step("s2", "b.txt", "2")]);
    let res = fx.exec.run(run_request(&fx, p, budget)).await;

    assert_eq!(res.status, RunStatus::Aborted { reason: AbortReason::ToolCalls });
    assert_eq!(res.steps.len(), 1);
    assert!(fx.ws.snapshot().contains_key("a.txt"));
    assert!(!fx.ws.snapshot().contains_key("b.txt"));
}

#[tokio::test(start_paused = true)]
async fn wall_clock_ceiling_cuts_off_a_slow_tool() {
    let mut policy = RulePolicy::baseline();
    policy.rules.push(Rule {
        id: "allow-slow".into(),
        tool: "test.slow".into(),
        effect: Effect::Allow,
        max_risk: None,
        privacy_at_most: None,
        reason: None,
    });
    let fx = fixture(policy, AutoApprover(false));
    let budget = Budget { max_wall_ms: 1000, ..Budget::default() };
    let res = fx.exec.run(run_request(&fx, plan(vec![step("s1", "test.slow", json!({}))]), budget)).await;
    assert_eq!(res.status, RunStatus::Aborted { reason: AbortReason::WallClock });
    assert_eq!(res.steps.len(), 1);
    assert!(!res.steps[0].ok);
}

#[tokio::test]
async fn secrets_in_arguments_are_redacted_before_they_reach_the_audit_log() {
    let mut policy = RulePolicy::baseline();
    policy.rules.push(Rule {
        id: "allow-echo".into(),
        tool: "test.echo".into(),
        effect: Effect::Allow,
        max_risk: None,
        privacy_at_most: None,
        reason: None,
    });
    let fx = fixture(policy, AutoApprover(false));
    let args =
        json!({ "note": "hi", "headers": { "Authorization": "Bearer ZZ-super-secret" }, "api_key": "ZZ-another" });
    let res = fx.exec.run(run_request(&fx, plan(vec![step("s1", "test.echo", args)]), Budget::default())).await;
    assert_eq!(res.status, RunStatus::Succeeded);

    let dump = serde_json::to_string(&fx.audit.records()).unwrap();
    assert!(!dump.contains("ZZ-super-secret") && !dump.contains("ZZ-another"), "{dump}");
    assert!(dump.contains("[redacted]") && dump.contains("\"note\":\"hi\""));
}

struct BrokenAudit;

#[async_trait::async_trait]
impl AuditSink for BrokenAudit {
    async fn append(&self, _e: AuditEvent) -> Result<ghost_core::AuditRecord, AuditError> {
        Err(AuditError::Corrupt("disk full".into()))
    }
}

#[tokio::test]
async fn audit_failure_stops_the_run_before_the_tool_executes() {
    let fx = fixture(RulePolicy::baseline(), AutoApprover(false));
    let exec = ghost_core::DefaultExecutor::new(
        common::registry(),
        Arc::new(RulePolicy::baseline()),
        Arc::new(AutoApprover(false)),
        Arc::new(BrokenAudit),
        fx.ws.clone(),
    );
    let res = exec.run(run_request(&fx, plan(vec![write_step("s1", "a.txt", "x")]), Budget::default())).await;
    assert!(matches!(res.status, RunStatus::Failed { ref error, .. } if error.contains("audit")), "{:?}", res.status);
    assert!(fx.ws.snapshot().is_empty(), "no audit, no action");
}

#[tokio::test]
async fn events_arrive_in_order_with_increasing_seq() {
    let fx = fixture(RulePolicy::baseline(), AutoApprover(false));
    let mut sub = ghost_core::EventBus::subscribe(fx.bus.as_ref());
    let _ = fx.exec.run(run_request(&fx, plan(vec![write_step("s1", "a.txt", "x")]), Budget::default())).await;

    let mut seqs = Vec::new();
    let mut kinds = Vec::new();
    while seqs.len() < 4 {
        let ev = tokio::time::timeout(Duration::from_secs(1), sub.next()).await.unwrap().unwrap();
        seqs.push(ev.seq);
        kinds.push(serde_json::to_value(&ev.kind).unwrap()["type"].as_str().unwrap().to_owned());
    }
    assert_eq!(seqs, [0, 1, 2, 3]);
    assert_eq!(kinds, ["step_started", "policy_decision", "step_finished", "run_finished"]);
}
