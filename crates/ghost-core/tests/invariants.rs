use ghost_core::{AuditLog, Decision, PlanLimits, PlannerEngine, Policy, PolicyEngine, Risk, WorkspaceManager};
use proptest::prelude::*;

proptest! {
    #[test]
    fn jailed_paths_reject_parent_traversal(segment in "[a-z]{1,12}") {
        let root = std::env::temp_dir().join(format!("ghost-core-{segment}"));
        let workspace = WorkspaceManager::new(&root).unwrap();
        let outcome = workspace.write(format!("../{segment}"), b"no");
        prop_assert!(outcome.is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
fn high_risk_requires_approval() { assert!(matches!(Policy::default().authorize("a", "wasm.run", Risk::High, false), Decision::RequireApproval { .. })); }
#[test]
fn planner_retries_once() { let planner = PlannerEngine::new(PlanLimits::default()); let plan = planner.validate_with_one_retry("{", |_| Ok(r#"{"steps":[{"id":"1","tool":"calc","arguments":{}}],"partial":false,"stop_reason":null}"#.into())).unwrap(); assert_eq!(plan.steps.len(), 1); }
#[test]
fn audit_chain_is_valid() { let mut log = AuditLog::default(); log.append(1, "run.started", serde_json::json!({})); assert!(AuditLog::verify(log.entries()).is_ok()); }
