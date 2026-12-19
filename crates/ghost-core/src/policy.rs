use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Risk { Low, Medium, High }

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub enum Decision { Allow { rule_id: String }, RequireApproval { rule_id: String }, Deny { rule_id: String, reason: String } }

pub trait PolicyEngine: Send + Sync {
    fn authorize(&self, workspace: &str, tool: &str, risk: Risk, approved: bool) -> Decision;
}

#[derive(Clone, Debug)]
pub struct Policy { pub cloud_opt_in: bool, pub shell_enabled: bool }

impl Default for Policy { fn default() -> Self { Self { cloud_opt_in: false, shell_enabled: false } } }

impl PolicyEngine for Policy {
    fn authorize(&self, _workspace: &str, tool: &str, risk: Risk, approved: bool) -> Decision {
        if tool == "shell" && !self.shell_enabled { return Decision::Deny { rule_id: "tool.shell.disabled".into(), reason: "shell is disabled for this workspace".into() }; }
        if risk == Risk::High && !approved { return Decision::RequireApproval { rule_id: "risk.high.approval".into() }; }
        Decision::Allow { rule_id: if self.cloud_opt_in { "default.allow" } else { "local-first.allow" }.into() }
    }
}
