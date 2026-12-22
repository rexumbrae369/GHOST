//! Wire types shared by the planner, executor, policy engine and IPC layer.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Risk class of a tool. Ordering matters: `Low < Medium < High`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    Low,
    Medium,
    High,
}

/// Data sensitivity of a run. `Secret` never leaves the node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Privacy {
    Public,
    Sensitive,
    Secret,
}

/// Where a tool executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxTier {
    /// Pure computation, no I/O (`calc`).
    Pure,
    /// Path operations confined to the workspace jail.
    Jail,
    /// Native subprocess under Landlock + seccomp + rlimits.
    Native,
    /// wasmtime component, no imports.
    Wasm,
    /// Executed by the Go control plane (for example `http.fetch`).
    Remote,
}

/// One tool invocation in a plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[schemars(length(min = 1, max = 32), regex(pattern = r"^[a-z][a-z0-9_-]*$"))]
    pub id: String,
    #[schemars(length(min = 1, max = 64))]
    pub tool: String,
    pub args: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 280))]
    pub rationale: Option<String>,
}

/// A validated, ordered list of steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    #[schemars(length(min = 1, max = 512))]
    pub goal: String,
    #[schemars(length(min = 1, max = 32))]
    pub steps: Vec<Step>,
}

/// What the planner and executor are allowed to spend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    pub max_tokens: u32,
    pub max_wall_ms: u64,
    pub max_tool_calls: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Self { max_tokens: 8192, max_wall_ms: 30_000, max_tool_calls: 16 }
    }
}

/// Why a run or a plan stopped early.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AbortReason {
    Tokens,
    WallClock,
    ToolCalls,
}

impl std::fmt::Display for AbortReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Tokens => "token ceiling reached",
            Self::WallClock => "wall-clock ceiling reached",
            Self::ToolCalls => "tool-call ceiling reached",
        })
    }
}

/// Outcome of a policy check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum Decision {
    Allow { rule: String },
    RequireApproval { rule: String, reason: String },
    Deny { rule: String, reason: String },
}

impl Decision {
    #[must_use]
    pub fn rule(&self) -> &str {
        match self {
            Self::Allow { rule } | Self::RequireApproval { rule, .. } | Self::Deny { rule, .. } => rule,
        }
    }

    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Allow { .. } => "allow",
            Self::RequireApproval { .. } => "require_approval",
            Self::Deny { .. } => "deny",
        }
    }
}

/// Final state of a run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RunStatus {
    Succeeded,
    PlanFailed { error: String },
    Denied { step: String, rule: String, reason: String },
    Rejected { step: String },
    Failed { step: String, error: String },
    Aborted { reason: AbortReason },
}

impl RunStatus {
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Succeeded)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepResult {
    pub step_id: String,
    pub tool: String,
    pub ok: bool,
    pub output: Value,
    pub error: Option<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    pub run_id: String,
    pub status: RunStatus,
    pub steps: Vec<StepResult>,
}

/// Event published on the bus while a run progresses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub run_id: String,
    pub seq: u64,
    pub ts_unix_ms: u64,
    #[serde(flatten)]
    pub kind: EventKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    RunStarted { goal: String },
    PlanReady { plan_id: String, steps: usize, attempts: u8 },
    StepStarted { step_id: String, tool: String },
    PolicyDecision { step_id: String, decision: String, rule: String },
    ApprovalRequested { step_id: String, tool: String },
    StepFinished { step_id: String, ok: bool },
    RunFinished { status: RunStatus },
}

#[must_use]
pub fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
