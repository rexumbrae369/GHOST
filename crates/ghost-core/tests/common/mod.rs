#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ghost_core::audit::MemoryAuditSink;
use ghost_core::bus::InProcBus;
use ghost_core::executor::{Approver, DefaultExecutor};
use ghost_core::policy::PolicyEngine;
use ghost_core::tool::{EchoTool, ToolRegistry};
use ghost_core::types::{Budget, Privacy, Risk};
use ghost_core::workspace::MemoryWorkspace;
use ghost_core::{Plan, RunEmitter, Step};
use serde_json::{json, Value};

pub struct Fixture {
    pub exec: Arc<DefaultExecutor>,
    pub audit: Arc<MemoryAuditSink>,
    pub ws: Arc<MemoryWorkspace>,
    pub bus: Arc<InProcBus>,
}

pub fn registry() -> Arc<ToolRegistry> {
    let mut r = ToolRegistry::with_builtin();
    r.register(Arc::new(EchoTool::new("shell", Risk::High))).unwrap();
    r.register(Arc::new(EchoTool::new("test.echo", Risk::Low))).unwrap();
    r.register(Arc::new(ghost_core::tool::SlowTool { delay: std::time::Duration::from_secs(10) })).unwrap();
    Arc::new(r)
}

pub fn fixture(policy: impl PolicyEngine + 'static, approver: impl Approver + 'static) -> Fixture {
    let audit = Arc::new(MemoryAuditSink::new());
    let ws = Arc::new(MemoryWorkspace::new());
    let bus = Arc::new(InProcBus::new(256));
    let exec =
        Arc::new(DefaultExecutor::new(registry(), Arc::new(policy), Arc::new(approver), audit.clone(), ws.clone()));
    Fixture { exec, audit, ws, bus }
}

pub fn step(id: &str, tool: &str, args: Value) -> Step {
    Step { id: id.into(), tool: tool.into(), args, rationale: None }
}

pub fn plan(steps: Vec<Step>) -> Plan {
    Plan { goal: "test goal".into(), steps }
}

pub fn write_step(id: &str, path: &str, contents: &str) -> Step {
    step(id, "workspace.write", json!({ "path": path, "contents": contents }))
}

pub fn run_request(fx: &Fixture, plan: Plan, budget: Budget) -> ghost_core::executor::RunRequest {
    ghost_core::executor::RunRequest {
        run_id: "run_test".into(),
        plan,
        budget,
        privacy: Privacy::Public,
        events: Arc::new(RunEmitter::new("run_test", fx.bus.clone())),
    }
}

pub fn audit_types(audit: &MemoryAuditSink) -> Vec<String> {
    audit.records().iter().map(|r| r.event["type"].as_str().unwrap_or("?").to_owned()).collect()
}
