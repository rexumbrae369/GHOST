//! `RunService` and `AuditService` implementations over the core engine.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use ghost_core::audit::verify_file;
use ghost_core::error::AuditError;
use ghost_core::types::{EventKind, RunStatus};
use ghost_core::{ChannelApprover, Engine, EventBus};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::Stream;
use tonic::{Request, Response, Status};

use crate::convert::{event_to_pb, run_options_from_pb, status_to_pb};
use crate::pb;

pub const MAX_GOAL_BYTES: usize = 4096;

type EventStream = Pin<Box<dyn Stream<Item = Result<pb::RunEvent, Status>> + Send>>;

pub struct RunServer {
    engine: Arc<Engine>,
    bus: Arc<dyn EventBus>,
    approver: Arc<ChannelApprover>,
}

impl std::fmt::Debug for RunServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunServer").finish_non_exhaustive()
    }
}

impl RunServer {
    /// `bus` must be the bus the engine publishes to. `approver` must be the one the executor waits on.
    #[must_use]
    pub fn new(engine: Arc<Engine>, bus: Arc<dyn EventBus>, approver: Arc<ChannelApprover>) -> Self {
        Self { engine, bus, approver }
    }
}

#[tonic::async_trait]
impl pb::run_service_server::RunService for RunServer {
    type RunStream = EventStream;

    /// Starts a run and streams its events. If the client disconnects the run keeps going:
    /// it's already been audited, and half-finished runs are worse than finished ones.
    async fn run(&self, request: Request<pb::RunRequest>) -> Result<Response<Self::RunStream>, Status> {
        let req = request.into_inner();
        if req.goal.trim().is_empty() {
            return Err(Status::invalid_argument("goal is empty"));
        }
        if req.goal.len() > MAX_GOAL_BYTES {
            return Err(Status::invalid_argument(format!("goal is longer than {MAX_GOAL_BYTES} bytes")));
        }
        let opts = run_options_from_pb(&req);
        let run_id = self.engine.new_run_id(&opts);

        // Subscribe before the run starts so the first event can't be missed.
        let mut sub = self.bus.subscribe();
        let engine = Arc::clone(&self.engine);
        let id = run_id.clone();
        let mut handle = tokio::spawn(async move { engine.run_with_id(id, opts).await });

        let (tx, rx) = mpsc::channel::<Result<pb::RunEvent, Status>>(64);
        tokio::spawn(async move {
            let mut last_seq = 0u64;
            let mut result = None;
            while result.is_none() {
                tokio::select! {
                    ev = sub.next() => match ev {
                        Some(ev) if ev.run_id == run_id => {
                            last_seq = ev.seq;
                            let fin = matches!(ev.kind, EventKind::RunFinished { .. });
                            if tx.send(Ok(event_to_pb(&ev))).await.is_err() || fin {
                                return;
                            }
                        }
                        Some(_) => {}
                        None => return,
                    },
                    res = &mut handle => result = Some(res),
                }
            }
            // The run is over, so everything it published is already queued. Drain it.
            while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_millis(5), sub.next()).await {
                if ev.run_id != run_id {
                    continue;
                }
                last_seq = ev.seq;
                let fin = matches!(ev.kind, EventKind::RunFinished { .. });
                if tx.send(Ok(event_to_pb(&ev))).await.is_err() || fin {
                    return;
                }
            }
            // A slow subscriber can lose events to broadcast lag. The result still has the outcome.
            let status = match result {
                Some(Ok(r)) => r.status,
                _ => RunStatus::Failed { step: String::new(), error: "run task failed".into() },
            };
            let (status, detail) = status_to_pb(&status);
            let _ = tx
                .send(Ok(pb::RunEvent {
                    run_id,
                    seq: last_seq + 1,
                    ts_unix_ms: ghost_core::types::now_unix_ms(),
                    kind: Some(pb::run_event::Kind::RunFinished(pb::RunFinished { status, detail })),
                }))
                .await;
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn approve(&self, request: Request<pb::ApproveRequest>) -> Result<Response<pb::ApproveResponse>, Status> {
        let r = request.into_inner();
        if r.run_id.is_empty() || r.step_id.is_empty() {
            return Err(Status::invalid_argument("run_id and step_id are required"));
        }
        let resolved = self.approver.resolve(&r.run_id, &r.step_id, r.approved);
        Ok(Response::new(pb::ApproveResponse { resolved }))
    }

    async fn pending_approvals(
        &self,
        _request: Request<pb::PendingApprovalsRequest>,
    ) -> Result<Response<pb::PendingApprovalsResponse>, Status> {
        let pending = self
            .approver
            .pending()
            .into_iter()
            .map(|p| pb::PendingApproval {
                run_id: p.run_id,
                step_id: p.step_id,
                tool: p.tool,
                args_json: p.args.to_string(),
                rule: p.rule,
                reason: p.reason,
            })
            .collect();
        Ok(Response::new(pb::PendingApprovalsResponse { pending }))
    }
}

#[derive(Debug, Clone)]
pub struct AuditServer {
    path: PathBuf,
}

impl AuditServer {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

#[tonic::async_trait]
impl pb::audit_service_server::AuditService for AuditServer {
    async fn verify(
        &self,
        _request: Request<pb::VerifyAuditRequest>,
    ) -> Result<Response<pb::VerifyAuditResponse>, Status> {
        let path = self.path.clone();
        let out = tokio::task::spawn_blocking(move || verify_file(path))
            .await
            .map_err(|e| Status::internal(e.to_string()))?;
        let resp = match out {
            Ok(rep) => {
                pb::VerifyAuditResponse { valid: true, records: rep.records, head: rep.head, ..Default::default() }
            }
            Err(AuditError::Tampered { seq, reason }) => {
                pb::VerifyAuditResponse { valid: false, first_bad_seq: seq, reason, ..Default::default() }
            }
            Err(e) => pb::VerifyAuditResponse { valid: false, reason: e.to_string(), ..Default::default() },
        };
        Ok(Response::new(resp))
    }
}
