use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Plan { pub steps: Vec<PlanStep>, pub partial: bool, pub stop_reason: Option<String> }

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct PlanStep { pub id: String, pub tool: String, pub arguments: serde_json::Value }

#[derive(Clone, Copy, Debug)]
pub struct PlanLimits { pub max_steps: usize, pub max_tokens: u32, pub max_wall_clock_ms: u64 }
impl Default for PlanLimits { fn default() -> Self { Self { max_steps: 16, max_tokens: 8_192, max_wall_clock_ms: 30_000 } } }

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PlanError { #[error("planner response is not valid JSON: {0}")] Json(String), #[error("plan validation failed: {0}")] Validation(String), #[error("planner retry failed: {0}")] Retry(String) }

pub struct PlannerEngine { limits: PlanLimits }
impl PlannerEngine {
    pub fn new(limits: PlanLimits) -> Self { Self { limits } }
    pub fn validate(&self, candidate: &str) -> Result<Plan, PlanError> {
        let plan: Plan = serde_json::from_str(candidate).map_err(|error| PlanError::Json(error.to_string()))?;
        if plan.steps.is_empty() { return Err(PlanError::Validation("plan contains no steps".into())); }
        if plan.steps.len() > self.limits.max_steps { return Err(PlanError::Validation(format!("plan exceeds {} steps", self.limits.max_steps))); }
        for step in &plan.steps {
            if step.id.is_empty() || step.tool.is_empty() { return Err(PlanError::Validation("step id and tool are required".into())); }
            if !step.arguments.is_object() { return Err(PlanError::Validation("step arguments must be an object".into())); }
        }
        Ok(plan)
    }
    pub fn validate_with_one_retry<F>(&self, candidate: &str, retry: F) -> Result<Plan, PlanError>
    where F: FnOnce(&PlanError) -> Result<String, String> {
        match self.validate(candidate) { Ok(plan) => Ok(plan), Err(error) => retry(&error).map_err(PlanError::Retry).and_then(|revised| self.validate(&revised)) }
    }
}
