//! GHOST data plane.
//!
//! Rust owns state and safety: planning, policy, the jailed workspace, the audit chain,
//! the event bus and the executor. Provider I/O lives in the Go control plane.

pub mod audit;
pub mod budget;
pub mod bus;
pub mod calc;
pub mod engine;
pub mod error;
pub mod executor;
pub mod planner;
pub mod policy;
pub mod provider;
pub mod redact;
pub mod tool;
pub mod types;
pub mod workspace;

pub use audit::{AuditEvent, AuditRecord, AuditSink, FileAuditSink, MemoryAuditSink};
pub use bus::{EventBus, InProcBus, NullBus, RunEmitter, Subscription};
pub use engine::{Engine, RunOptions};
pub use executor::{Approver, AutoApprover, ChannelApprover, DefaultExecutor, Executor};
pub use planner::{Planner, SchemaPlanner};
pub use policy::{PolicyEngine, RulePolicy};
pub use provider::{MockProvider, ModelProvider};
pub use tool::{Tool, ToolRegistry};
pub use types::{Budget, Decision, Plan, Privacy, Risk, RunResult, RunStatus, SandboxTier, Step};
pub use workspace::{JailedWorkspace, MemoryWorkspace, WorkspaceManager};
