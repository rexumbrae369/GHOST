//! Plan execution: budget check, policy, approval, audit, dispatch, in that order.
//! An audit failure stops the run before the tool is called.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::audit::{AuditEvent, AuditSink};
use crate::budget::BudgetTracker;
use crate::bus::{EventBus, RunEmitter};
use crate::error::ToolError;
use crate::policy::{AuthRequest, PolicyEngine};
use crate::redact::redact_value;
use crate::tool::{ToolContext, ToolRegistry};
use crate::types::{AbortReason, Budget, Decision, EventKind, Plan, Privacy, RunResult, RunStatus, StepResult};
use crate::workspace::WorkspaceManager;

#[derive(Debug, Clone, PartialEq)]
pub struct ApprovalRequest {
    pub run_id: String,
    pub step_id: String,
    pub tool: String,
    /// Arguments with sensitive keys redacted.
    pub args: Value,
    pub rule: String,
    pub reason: String,
}

#[async_trait]
pub trait Approver: Send + Sync {
    async fn approve(&self, req: &ApprovalRequest) -> bool;
}

/// Answers every approval the same way. Mock for tests.
#[derive(Debug, Clone, Copy)]
pub struct AutoApprover(pub bool);

#[async_trait]
impl Approver for AutoApprover {
    async fn approve(&self, _req: &ApprovalRequest) -> bool {
        self.0
    }
}

type PendingKey = (String, String);

/// Holds approvals until something calls [`ChannelApprover::resolve`]: the CLI prompt,
/// `ghost approve <run> <step>`, or an admin API call.
#[derive(Default)]
pub struct ChannelApprover {
    pending: Mutex<HashMap<PendingKey, (ApprovalRequest, oneshot::Sender<bool>)>>,
}

impl std::fmt::Debug for ChannelApprover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChannelApprover").finish_non_exhaustive()
    }
}

struct PendingGuard<'a> {
    owner: &'a ChannelApprover,
    key: PendingKey,
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut g) = self.owner.pending.lock() {
            g.remove(&self.key);
        }
    }
}

impl ChannelApprover {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn pending(&self) -> Vec<ApprovalRequest> {
        let mut v: Vec<_> =
            self.pending.lock().map(|g| g.values().map(|(r, _)| r.clone()).collect()).unwrap_or_default();
        v.sort_by(|a, b| (&a.run_id, &a.step_id).cmp(&(&b.run_id, &b.step_id)));
        v
    }

    /// Returns false when nothing is waiting on that step.
    pub fn resolve(&self, run_id: &str, step_id: &str, approved: bool) -> bool {
        let entry = self.pending.lock().ok().and_then(|mut g| g.remove(&(run_id.to_owned(), step_id.to_owned())));
        entry.is_some_and(|(_, tx)| tx.send(approved).is_ok())
    }
}

#[async_trait]
impl Approver for ChannelApprover {
    async fn approve(&self, req: &ApprovalRequest) -> bool {
        let key = (req.run_id.clone(), req.step_id.clone());
        let (tx, rx) = oneshot::channel();
        match self.pending.lock() {
            Ok(mut g) => {
                g.insert(key.clone(), (req.clone(), tx));
            }
            Err(_) => return false,
        }
        let _guard = PendingGuard { owner: self, key };
        rx.await.unwrap_or(false)
    }
}

#[derive(Debug)]
pub struct RunRequest {
    pub run_id: String,
    pub plan: Plan,
    pub budget: Budget,
    pub privacy: Privacy,
    pub events: Arc<RunEmitter>,
}

#[async_trait]
pub trait Executor: Send + Sync {
    async fn run(&self, req: RunRequest) -> RunResult;
}

pub struct DefaultExecutor {
    pub tools: Arc<ToolRegistry>,
    pub policy: Arc<dyn PolicyEngine>,
    pub approver: Arc<dyn Approver>,
    pub audit: Arc<dyn AuditSink>,
    pub workspace: Arc<dyn WorkspaceManager>,
    /// Hard cap per tool call, on top of the run's remaining wall clock.
    pub tool_timeout: Duration,
}

impl std::fmt::Debug for DefaultExecutor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DefaultExecutor").field("tools", &self.tools).finish_non_exhaustive()
    }
}

impl DefaultExecutor {
    #[must_use]
    pub fn new(
        tools: Arc<ToolRegistry>,
        policy: Arc<dyn PolicyEngine>,
        approver: Arc<dyn Approver>,
        audit: Arc<dyn AuditSink>,
        workspace: Arc<dyn WorkspaceManager>,
    ) -> Self {
        Self { tools, policy, approver, audit, workspace, tool_timeout: Duration::from_secs(30) }
    }
}

type StepFailure = (RunStatus, Option<StepResult>);

#[async_trait]
impl Executor for DefaultExecutor {
    async fn run(&self, req: RunRequest) -> RunResult {
        let RunRequest { run_id, plan, budget, privacy, events } = req;
        let mut tracker = BudgetTracker::new(budget);
        let mut steps = Vec::new();
        let mut status = RunStatus::Succeeded;

        for step in &plan.steps {
            if let Err(reason) = tracker.check_tool() {
                status = RunStatus::Aborted { reason };
                break;
            }
            match self.run_step(&run_id, step, privacy, &events, &mut tracker).await {
                Ok(r) => steps.push(r),
                Err((s, partial)) => {
                    steps.extend(partial);
                    status = s;
                    break;
                }
            }
        }

        let finished = AuditEvent::RunFinished { run_id: run_id.clone(), status: status_label(&status) };
        if let Err(e) = self.audit.append(finished).await {
            tracing::error!(run_id = %run_id, error = %e, "audit append failed for run_finished");
        }
        events.emit(EventKind::RunFinished { status: status.clone() }).await;
        RunResult { run_id, status, steps }
    }
}

fn status_label(s: &RunStatus) -> String {
    match s {
        RunStatus::Succeeded => "succeeded",
        RunStatus::PlanFailed { .. } => "plan_failed",
        RunStatus::Denied { .. } => "denied",
        RunStatus::Rejected { .. } => "rejected",
        RunStatus::Failed { .. } => "failed",
        RunStatus::Aborted { .. } => "aborted",
    }
    .to_owned()
}

impl DefaultExecutor {
    async fn run_step(
        &self,
        run_id: &str,
        step: &crate::types::Step,
        privacy: Privacy,
        events: &RunEmitter,
        tracker: &mut BudgetTracker,
    ) -> Result<StepResult, StepFailure> {
        let fail = |error: String| (RunStatus::Failed { step: step.id.clone(), error }, None);

        let tool = self.tools.get(&step.tool).ok_or_else(|| fail(format!("unknown tool {:?}", step.tool)))?;
        self.tools.validate_args(&step.tool, &step.args).map_err(|e| fail(e.join("; ")))?;
        events.emit(EventKind::StepStarted { step_id: step.id.clone(), tool: step.tool.clone() }).await;

        let redacted_args = redact_value(&step.args);
        let decision =
            self.policy.authorize(&AuthRequest { tool: &step.tool, risk: tool.risk(), privacy, args: &step.args });
        self.audit
            .append(AuditEvent::PolicyDecision {
                run_id: run_id.to_owned(),
                step_id: step.id.clone(),
                tool: step.tool.clone(),
                decision: decision.label().to_owned(),
                rule: decision.rule().to_owned(),
            })
            .await
            .map_err(|e| fail(format!("audit: {e}")))?;
        events
            .emit(EventKind::PolicyDecision {
                step_id: step.id.clone(),
                decision: decision.label().to_owned(),
                rule: decision.rule().to_owned(),
            })
            .await;

        match decision {
            Decision::Deny { rule, reason } => {
                return Err((RunStatus::Denied { step: step.id.clone(), rule, reason }, None));
            }
            Decision::RequireApproval { rule, reason } => {
                events.emit(EventKind::ApprovalRequested { step_id: step.id.clone(), tool: step.tool.clone() }).await;
                let areq = ApprovalRequest {
                    run_id: run_id.to_owned(),
                    step_id: step.id.clone(),
                    tool: step.tool.clone(),
                    args: redacted_args.clone(),
                    rule,
                    reason,
                };
                let approved =
                    tokio::time::timeout(tracker.remaining_wall(), self.approver.approve(&areq)).await.unwrap_or(false);
                self.audit
                    .append(AuditEvent::ApprovalResolved {
                        run_id: run_id.to_owned(),
                        step_id: step.id.clone(),
                        approved,
                    })
                    .await
                    .map_err(|e| fail(format!("audit: {e}")))?;
                if !approved {
                    return Err((RunStatus::Rejected { step: step.id.clone() }, None));
                }
            }
            Decision::Allow { .. } => {}
        }

        self.audit
            .append(AuditEvent::ToolCall {
                run_id: run_id.to_owned(),
                step_id: step.id.clone(),
                tool: step.tool.clone(),
                args: redacted_args,
            })
            .await
            .map_err(|e| fail(format!("audit: {e}")))?;

        tracker.add_tool_call();
        let ctx = ToolContext { run_id: run_id.to_owned(), workspace: Arc::clone(&self.workspace) };
        let started = Instant::now();
        let limit = tracker.remaining_wall().min(self.tool_timeout);
        let outcome = match tokio::time::timeout(limit, tool.execute(&ctx, step.args.clone())).await {
            Ok(r) => r,
            Err(_) => Err(ToolError::Timeout),
        };
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        let (ok, output, error) = match outcome {
            Ok(v) => (true, v, None),
            Err(e) => (false, Value::Null, Some(e.to_string())),
        };
        let encoded = serde_json::to_vec(&output).unwrap_or_default();
        self.audit
            .append(AuditEvent::ToolResult {
                run_id: run_id.to_owned(),
                step_id: step.id.clone(),
                ok,
                output_sha256: ok.then(|| hex::encode(Sha256::digest(&encoded))),
                output_bytes: encoded.len(),
                error: error.clone(),
            })
            .await
            .map_err(|e| fail(format!("audit: {e}")))?;
        events.emit(EventKind::StepFinished { step_id: step.id.clone(), ok }).await;

        let result = StepResult { step_id: step.id.clone(), tool: step.tool.clone(), ok, output, error, duration_ms };
        if ok {
            Ok(result)
        } else if matches!(tracker.check_tool(), Err(AbortReason::WallClock)) {
            let status = RunStatus::Aborted { reason: AbortReason::WallClock };
            Err((status, Some(result)))
        } else {
            let msg = result.error.clone().unwrap_or_default();
            Err((RunStatus::Failed { step: step.id.clone(), error: msg }, Some(result)))
        }
    }
}

/// Mock executor: records requests, returns a canned status. For engine tests.
#[derive(Debug, Default)]
pub struct ScriptedExecutor {
    pub seen: Mutex<Vec<String>>,
}

#[async_trait]
impl Executor for ScriptedExecutor {
    async fn run(&self, req: RunRequest) -> RunResult {
        if let Ok(mut g) = self.seen.lock() {
            g.push(req.plan.goal.clone());
        }
        let steps = req
            .plan
            .steps
            .iter()
            .map(|s| StepResult {
                step_id: s.id.clone(),
                tool: s.tool.clone(),
                ok: true,
                output: Value::Null,
                error: None,
                duration_ms: 0,
            })
            .collect();
        RunResult { run_id: req.run_id, status: RunStatus::Succeeded, steps }
    }
}

/// Convenience for callers that don't need the bus.
#[must_use]
pub fn null_emitter(run_id: &str) -> Arc<RunEmitter> {
    Arc::new(RunEmitter::new(run_id, Arc::new(crate::bus::NullBus) as Arc<dyn EventBus>))
}
