//! Deterministic planning, authorization, jailed workspaces, and audit records.
//! The crate contains no provider or transport code; those boundaries live elsewhere.

pub mod audit;
pub mod event;
pub mod planner;
pub mod policy;
pub mod traits;
pub mod workspace;

pub use audit::{AuditEntry, AuditLog, AuditVerificationError};
pub use event::{Event, EventBus, InMemoryEventBus};
pub use planner::{Plan, PlanError, PlanLimits, PlanStep, PlannerEngine};
pub use policy::{Decision, Policy, PolicyEngine, Risk};
pub use traits::{Executor, ModelProvider, Tool};
pub use workspace::{WorkspaceError, WorkspaceManager};
