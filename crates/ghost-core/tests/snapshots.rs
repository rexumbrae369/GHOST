#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ghost_core::audit::{AuditEvent, AuditSink, MemoryAuditSink};
use ghost_core::planner::SchemaPlanner;
use ghost_core::tool::ToolRegistry;
use ghost_core::MockProvider;

/// The plan schema is a wire contract with every provider's JSON mode. Changing it is a breaking change.
#[test]
fn plan_schema_is_stable() {
    let p = SchemaPlanner::new(Arc::new(MockProvider::heuristic()), Arc::new(ToolRegistry::with_builtin())).unwrap();
    insta::assert_json_snapshot!("plan_schema", p.plan_schema());
}

#[test]
fn builtin_tool_specs_are_stable() {
    insta::assert_json_snapshot!("builtin_tool_specs", ToolRegistry::with_builtin().specs());
}

/// Hash chain format: if this changes, every existing audit log stops verifying.
#[tokio::test]
async fn audit_record_format_is_stable() {
    let sink = MemoryAuditSink::with_fixed_clock(1_700_000_000_000);
    sink.append(AuditEvent::RunStarted {
        run_id: "run_1".into(),
        goal: "create hello.txt with hello".into(),
        seed: Some(1),
    })
    .await
    .unwrap();
    sink.append(AuditEvent::ToolCall {
        run_id: "run_1".into(),
        step_id: "s1".into(),
        tool: "workspace.write".into(),
        args: serde_json::json!({ "path": "hello.txt", "contents": "hello" }),
    })
    .await
    .unwrap();
    insta::assert_json_snapshot!("audit_records", sink.records());
}
