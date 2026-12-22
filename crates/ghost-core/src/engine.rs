//! Plan, then execute. This is the entry point the CLI and the IPC server call.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::audit::{AuditEvent, AuditSink};
use crate::bus::{EventBus, RunEmitter};
use crate::error::PlanError;
use crate::executor::{Executor, RunRequest};
use crate::planner::{PlanRequest, Planner};
use crate::types::{now_unix_ms, Budget, EventKind, Privacy, RunResult, RunStatus};

#[derive(Debug, Clone)]
pub struct RunOptions {
    pub goal: String,
    pub seed: Option<u64>,
    pub budget: Budget,
    pub privacy: Privacy,
}

impl RunOptions {
    #[must_use]
    pub fn new(goal: impl Into<String>) -> Self {
        Self { goal: goal.into(), seed: None, budget: Budget::default(), privacy: Privacy::Public }
    }
}

pub struct Engine {
    planner: Arc<dyn Planner>,
    executor: Arc<dyn Executor>,
    audit: Arc<dyn AuditSink>,
    bus: Arc<dyn EventBus>,
    counter: AtomicU64,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine").finish_non_exhaustive()
    }
}

impl Engine {
    #[must_use]
    pub fn new(
        planner: Arc<dyn Planner>,
        executor: Arc<dyn Executor>,
        audit: Arc<dyn AuditSink>,
        bus: Arc<dyn EventBus>,
    ) -> Self {
        Self { planner, executor, audit, bus, counter: AtomicU64::new(0) }
    }

    /// Seeded runs get a deterministic id (same seed and goal, same id), which is what replays need.
    #[must_use]
    pub fn new_run_id(&self, opts: &RunOptions) -> String {
        let mut h = Sha256::new();
        h.update(b"ghost-run-v1\0");
        match opts.seed {
            Some(s) => h.update(s.to_be_bytes()),
            None => {
                h.update(now_unix_ms().to_be_bytes());
                h.update(self.counter.fetch_add(1, Ordering::Relaxed).to_be_bytes());
            }
        }
        h.update(opts.goal.as_bytes());
        format!("run_{}", &hex::encode(h.finalize())[..16])
    }

    pub async fn run(&self, opts: RunOptions) -> RunResult {
        let run_id = self.new_run_id(&opts);
        self.run_with_id(run_id, opts).await
    }

    /// Runs with an id from [`Engine::new_run_id`]. Lets a caller subscribe to the bus for
    /// that id before the first event is published.
    pub async fn run_with_id(&self, run_id: String, opts: RunOptions) -> RunResult {
        let events = Arc::new(RunEmitter::new(&run_id, Arc::clone(&self.bus)));

        if let Err(e) = self
            .audit
            .append(AuditEvent::RunStarted { run_id: run_id.clone(), goal: opts.goal.clone(), seed: opts.seed })
            .await
        {
            let status = RunStatus::Failed { step: String::new(), error: format!("audit: {e}") };
            events.emit(EventKind::RunFinished { status: status.clone() }).await;
            return RunResult { run_id, status, steps: Vec::new() };
        }
        events.emit(EventKind::RunStarted { goal: opts.goal.clone() }).await;

        let planned = self
            .planner
            .plan(&PlanRequest { goal: opts.goal.clone(), budget: opts.budget, seed: opts.seed, privacy: opts.privacy })
            .await;

        let out = match planned {
            Ok(out) => out,
            Err(e) => {
                let status = match &e {
                    PlanError::Aborted { reason, .. } => RunStatus::Aborted { reason: *reason },
                    other => RunStatus::PlanFailed { error: other.to_string() },
                };
                let label = if matches!(status, RunStatus::Aborted { .. }) { "aborted" } else { "plan_failed" };
                if let Err(ae) =
                    self.audit.append(AuditEvent::RunFinished { run_id: run_id.clone(), status: label.into() }).await
                {
                    tracing::error!(run_id = %run_id, error = %ae, "audit append failed for run_finished");
                }
                events.emit(EventKind::RunFinished { status: status.clone() }).await;
                return RunResult { run_id, status, steps: Vec::new() };
            }
        };

        let created = AuditEvent::PlanCreated {
            run_id: run_id.clone(),
            plan_id: out.plan_id.clone(),
            steps: out.plan.steps.len(),
            attempts: out.attempts,
        };
        if let Err(e) = self.audit.append(created).await {
            let status = RunStatus::Failed { step: String::new(), error: format!("audit: {e}") };
            events.emit(EventKind::RunFinished { status: status.clone() }).await;
            return RunResult { run_id, status, steps: Vec::new() };
        }
        events
            .emit(EventKind::PlanReady {
                plan_id: out.plan_id.clone(),
                steps: out.plan.steps.len(),
                attempts: out.attempts,
            })
            .await;

        self.executor
            .run(RunRequest { run_id, plan: out.plan, budget: opts.budget, privacy: opts.privacy, events })
            .await
    }
}
