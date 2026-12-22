//! Schema-validated planning. One validation retry, then fail closed.
//!
//! The planner never executes anything and never repairs a plan itself. If the model's
//! output doesn't validate after the retry, the run doesn't start.

use std::collections::HashSet;
use std::sync::Arc;

use async_trait::async_trait;
use jsonschema::Validator;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::budget::BudgetTracker;
use crate::error::PlanError;
use crate::provider::{CompletionRequest, Message, ModelProvider, Role};
use crate::tool::{clip, ToolRegistry};
use crate::types::{Budget, Plan, Privacy};

pub const MAX_PLAN_ATTEMPTS: u8 = 2;
pub const MAX_PLAN_JSON_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone)]
pub struct PlanRequest {
    pub goal: String,
    pub budget: Budget,
    pub seed: Option<u64>,
    pub privacy: Privacy,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlanOutput {
    pub plan_id: String,
    pub plan: Plan,
    pub attempts: u8,
    pub tokens_used: u64,
}

#[async_trait]
pub trait Planner: Send + Sync {
    async fn plan(&self, req: &PlanRequest) -> Result<PlanOutput, PlanError>;
}

/// Pulls a JSON value out of model output. Accepts bare JSON or a single fenced block;
/// anything else is an error.
pub fn extract_json(text: &str) -> Result<Value, String> {
    let t = text.trim();
    let body = match t.strip_prefix("```") {
        Some(inner) => {
            let inner = inner.strip_prefix("json").unwrap_or(inner);
            inner.trim().strip_suffix("```").map(str::trim).ok_or("unterminated code fence")?
        }
        None => t,
    };
    if body.len() > MAX_PLAN_JSON_BYTES {
        return Err(format!("output longer than {MAX_PLAN_JSON_BYTES} bytes"));
    }
    serde_json::from_str(body).map_err(|e| format!("not valid JSON: {e}"))
}

struct Failure {
    errors: Vec<String>,
    /// Longest prefix of steps that validated on their own. Only set when the document
    /// passed the schema and failed on tool lookup, arguments or ids.
    salvage: Option<Plan>,
}

pub struct SchemaPlanner {
    provider: Arc<dyn ModelProvider>,
    tools: Arc<ToolRegistry>,
    validator: Validator,
    schema: Value,
}

impl std::fmt::Debug for SchemaPlanner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SchemaPlanner").field("provider", &self.provider.name()).finish_non_exhaustive()
    }
}

impl SchemaPlanner {
    pub fn new(provider: Arc<dyn ModelProvider>, tools: Arc<ToolRegistry>) -> Result<Self, String> {
        let schema = serde_json::to_value(schemars::schema_for!(Plan)).map_err(|e| e.to_string())?;
        let validator = jsonschema::validator_for(&schema).map_err(|e| e.to_string())?;
        Ok(Self { provider, tools, validator, schema })
    }

    /// The JSON Schema the model is asked to satisfy.
    #[must_use]
    pub fn plan_schema(&self) -> &Value {
        &self.schema
    }

    /// Parses and validates model output. Public so the fuzz target can drive it directly.
    pub fn validate_text(&self, text: &str) -> Result<Plan, Vec<String>> {
        let v = extract_json(text).map_err(|e| vec![e])?;
        self.validate_value(&v).map_err(|f| f.errors)
    }

    fn validate_value(&self, v: &Value) -> Result<Plan, Failure> {
        let schema_errors: Vec<String> =
            self.validator.iter_errors(v).take(8).map(|e| clip(&format!("plan{}: {e}", e.instance_path()))).collect();
        if !schema_errors.is_empty() {
            return Err(Failure { errors: schema_errors, salvage: None });
        }
        let plan: Plan = serde_json::from_value(v.clone())
            .map_err(|e| Failure { errors: vec![clip(&e.to_string())], salvage: None })?;

        let mut errors = Vec::new();
        let mut seen = HashSet::new();
        let mut valid_prefix = 0usize;
        let mut prefix_intact = true;
        for (i, step) in plan.steps.iter().enumerate() {
            let before = errors.len();
            if !seen.insert(step.id.as_str()) {
                errors.push(format!("steps[{i}]: duplicate step id {:?}", step.id));
            }
            if let Err(es) = self.tools.validate_args(&step.tool, &step.args) {
                errors.extend(es.into_iter().map(|e| format!("steps[{i}]: {e}")));
            }
            if errors.len() == before {
                if prefix_intact {
                    valid_prefix = i + 1;
                }
            } else {
                prefix_intact = false;
            }
        }
        if errors.is_empty() {
            return Ok(plan);
        }
        let salvage =
            (valid_prefix > 0).then(|| Plan { goal: plan.goal.clone(), steps: plan.steps[..valid_prefix].to_vec() });
        Err(Failure { errors, salvage })
    }

    fn initial_messages(&self, req: &PlanRequest) -> Vec<Message> {
        let mut catalog = String::new();
        for s in self.tools.specs() {
            catalog.push_str(&format!(
                "- {} (risk: {:?}, tier: {:?}) args schema: {}\n",
                s.name, s.risk, s.sandbox, s.schema
            ));
        }
        let system = format!(
            "You are the GHOST planner. Reply with one JSON object and nothing else. \
             It must satisfy this JSON Schema:\n{}\n\nAvailable tools:\n{catalog}\
             Use only these tools. Step ids are unique and match ^[a-z][a-z0-9_-]*$.",
            self.schema
        );
        vec![Message::new(Role::System, system), Message::new(Role::User, format!("Goal: {}", req.goal))]
    }
}

fn plan_id(seed: Option<u64>, plan: &Plan) -> String {
    let mut h = Sha256::new();
    h.update(b"ghost-plan-v1\0");
    h.update(seed.unwrap_or(0).to_be_bytes());
    if let Ok(bytes) = serde_json::to_vec(plan) {
        h.update(bytes);
    }
    format!("plan_{}", &hex::encode(h.finalize())[..12])
}

#[async_trait]
impl Planner for SchemaPlanner {
    async fn plan(&self, req: &PlanRequest) -> Result<PlanOutput, PlanError> {
        let mut tracker = BudgetTracker::new(req.budget);
        let mut messages = self.initial_messages(req);
        let mut salvage: Option<Plan> = None;
        let mut last_errors: Vec<String> = Vec::new();

        for attempt in 1..=MAX_PLAN_ATTEMPTS {
            if let Err(reason) = tracker.check_model() {
                return Err(PlanError::Aborted { reason, partial: salvage });
            }
            let creq = CompletionRequest {
                messages: messages.clone(),
                seed: req.seed,
                max_tokens: tracker.remaining_tokens().min(4096),
                privacy: req.privacy,
                response_schema: Some(self.schema.clone()),
            };
            let completion = match tokio::time::timeout(tracker.remaining_wall(), self.provider.complete(&creq)).await {
                Ok(r) => r?,
                Err(_) => {
                    return Err(PlanError::Aborted { reason: crate::types::AbortReason::WallClock, partial: salvage })
                }
            };
            tracker.add_tokens(completion.usage.total());

            let outcome = match extract_json(&completion.text) {
                Ok(v) => self.validate_value(&v),
                Err(e) => Err(Failure { errors: vec![e], salvage: None }),
            };
            match outcome {
                Ok(plan) => {
                    return Ok(PlanOutput {
                        plan_id: plan_id(req.seed, &plan),
                        plan,
                        attempts: attempt,
                        tokens_used: tracker.tokens_used(),
                    });
                }
                Err(f) => {
                    last_errors = f.errors;
                    salvage = f.salvage.or(salvage);
                    if attempt < MAX_PLAN_ATTEMPTS {
                        messages.push(Message::new(Role::Assistant, clip_output(&completion.text)));
                        messages.push(Message::new(
                            Role::User,
                            format!(
                                "Your previous output failed validation:\n- {}\nReturn only the corrected JSON object.",
                                last_errors.join("\n- ")
                            ),
                        ));
                    }
                }
            }
        }
        // The second attempt failed too. If a budget ceiling is also gone, report that
        // (with whatever prefix validated); otherwise fail closed on the validation errors.
        if let Err(reason) = tracker.check_model() {
            if salvage.is_some() {
                return Err(PlanError::Aborted { reason, partial: salvage });
            }
        }
        Err(PlanError::Invalid { errors: last_errors, attempts: MAX_PLAN_ATTEMPTS })
    }
}

fn clip_output(s: &str) -> String {
    const MAX: usize = 4000;
    if s.len() <= MAX {
        s.to_owned()
    } else {
        let mut end = MAX;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s[..end].to_owned()
    }
}

/// Returns the same plan every time. Mock for executor and engine tests.
#[derive(Debug, Clone)]
pub struct FixedPlanner {
    pub plan: Plan,
}

#[async_trait]
impl Planner for FixedPlanner {
    async fn plan(&self, req: &PlanRequest) -> Result<PlanOutput, PlanError> {
        Ok(PlanOutput { plan_id: plan_id(req.seed, &self.plan), plan: self.plan.clone(), attempts: 1, tokens_used: 0 })
    }
}
