//! Error types. One enum per subsystem, so callers can match on cause.

use crate::types::AbortReason;
use crate::types::Plan;

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    #[error("path escapes the workspace: {0}")]
    Escape(String),
    #[error("invalid path: {0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("file is {size} bytes, limit is {limit}")]
    TooLarge { size: u64, limit: u64 },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("provider {provider} unavailable: {message}")]
    Unavailable { provider: String, message: String },
    #[error("provider {provider} timed out")]
    Timeout { provider: String },
    #[error("provider rejected the request: {0}")]
    Rejected(String),
    #[error("provider refused: privacy level {0} may not leave this node")]
    PrivacyViolation(String),
}

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),
    #[error("workspace: {0}")]
    Workspace(#[from] WorkspaceError),
    #[error("{0}")]
    Failed(String),
    #[error("tool timed out")]
    Timeout,
}

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("plan failed validation after {attempts} attempt(s): {}", errors.join("; "))]
    Invalid { errors: Vec<String>, attempts: u8 },
    #[error("planner aborted: {reason}")]
    Aborted { reason: AbortReason, partial: Option<Plan> },
    #[error(transparent)]
    Provider(#[from] ProviderError),
}

#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("audit log tampered at seq {seq}: {reason}")]
    Tampered { seq: u64, reason: String },
    #[error("audit log corrupt: {0}")]
    Corrupt(String),
    #[error("audit io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("audit serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("audit writer task failed: {0}")]
    Join(String),
}

#[derive(Debug, thiserror::Error)]
pub enum CalcError {
    #[error("expression is empty")]
    Empty,
    #[error("expression longer than {0} bytes")]
    TooLong(usize),
    #[error("unexpected character {0:?}")]
    UnexpectedChar(char),
    #[error("unexpected end of expression")]
    UnexpectedEnd,
    #[error("unexpected token near byte {0}")]
    UnexpectedToken(usize),
    #[error("nesting deeper than {0} levels")]
    TooDeep(usize),
    #[error("result is not a finite number")]
    NotFinite,
}
