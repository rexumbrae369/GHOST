//! Prometheus metrics for the data plane, fed by a subscriber on the event bus.
//!
//! Names match docs/operations.md: `runs_total`, `tool_calls_total`, `policy_denials_total`,
//! `sandbox_escapes_total`. `provider_latency_seconds` is recorded by the Go gateway, which
//! owns the provider calls.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use ghost_core::types::EventKind;
use ghost_core::{EventBus, RunStatus};
use prometheus::{Encoder, Histogram, HistogramOpts, IntCounter, IntCounterVec, Opts, Registry, TextEncoder};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub struct Metrics {
    registry: Registry,
    pub runs_total: IntCounterVec,
    pub tool_calls_total: IntCounterVec,
    pub policy_denials_total: IntCounterVec,
    pub sandbox_escapes_total: IntCounterVec,
    pub run_duration_seconds: Histogram,
    pub events_lagged_total: IntCounter,
}

impl std::fmt::Debug for Metrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Metrics").finish_non_exhaustive()
    }
}

fn status_label(s: &RunStatus) -> &'static str {
    match s {
        RunStatus::Succeeded => "succeeded",
        RunStatus::PlanFailed { .. } => "plan_failed",
        RunStatus::Denied { .. } => "denied",
        RunStatus::Rejected { .. } => "rejected",
        RunStatus::Failed { .. } => "failed",
        RunStatus::Aborted { .. } => "aborted",
    }
}

impl Metrics {
    pub fn new() -> Result<Arc<Self>, prometheus::Error> {
        let registry = Registry::new_custom(Some("ghost".into()), None)?;
        let runs_total = IntCounterVec::new(Opts::new("runs_total", "Runs finished, by final status."), &["status"])?;
        let tool_calls_total = IntCounterVec::new(
            Opts::new("tool_calls_total", "Tool calls finished, by tool and outcome."),
            &["tool", "outcome"],
        )?;
        let policy_denials_total =
            IntCounterVec::new(Opts::new("policy_denials_total", "Policy denials, by rule id."), &["rule"])?;
        let sandbox_escapes_total = IntCounterVec::new(
            Opts::new("sandbox_escapes_total", "Sandbox self-test failures. Anything above 0 pages."),
            &["kind"],
        )?;
        let run_duration_seconds = Histogram::with_opts(
            HistogramOpts::new("run_duration_seconds", "Wall-clock time from run start to finish.")
                .buckets(vec![0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0]),
        )?;
        let events_lagged_total =
            IntCounter::with_opts(Opts::new("events_lagged_total", "Bus events the metrics subscriber missed."))?;

        registry.register(Box::new(runs_total.clone()))?;
        registry.register(Box::new(tool_calls_total.clone()))?;
        registry.register(Box::new(policy_denials_total.clone()))?;
        registry.register(Box::new(sandbox_escapes_total.clone()))?;
        registry.register(Box::new(run_duration_seconds.clone()))?;
        registry.register(Box::new(events_lagged_total.clone()))?;

        // Touch the label sets that must exist at 0 so alert rules don't see "no data".
        for k in ["fs", "net", "fork", "ptrace"] {
            sandbox_escapes_total.with_label_values(&[k]).inc_by(0);
        }
        Ok(Arc::new(Self {
            registry,
            runs_total,
            tool_calls_total,
            policy_denials_total,
            sandbox_escapes_total,
            run_duration_seconds,
            events_lagged_total,
        }))
    }

    /// Text exposition format.
    #[must_use]
    pub fn render(&self) -> String {
        let mut buf = Vec::new();
        if TextEncoder::new().encode(&self.registry.gather(), &mut buf).is_err() {
            return String::new();
        }
        String::from_utf8(buf).unwrap_or_default()
    }

    /// Called by `ghost doctor` when an escape probe succeeds. Should never fire.
    pub fn record_sandbox_escape(&self, kind: &str) {
        self.sandbox_escapes_total.with_label_values(&[kind]).inc();
    }
}

/// Subscribes to the bus and keeps the counters current until the bus is dropped.
pub fn spawn_recorder(bus: &dyn EventBus, metrics: Arc<Metrics>) -> JoinHandle<()> {
    let mut sub = bus.subscribe();
    tokio::spawn(async move {
        // (run, step) -> tool, and run -> start time, both dropped on run_finished.
        let mut tools: HashMap<(String, String), String> = HashMap::new();
        let mut started: HashMap<String, u64> = HashMap::new();
        let mut lagged_seen = 0;
        while let Some(ev) = sub.next().await {
            if sub.lagged() > lagged_seen {
                metrics.events_lagged_total.inc_by(sub.lagged() - lagged_seen);
                lagged_seen = sub.lagged();
            }
            match ev.kind {
                EventKind::RunStarted { .. } => {
                    started.insert(ev.run_id, ev.ts_unix_ms);
                }
                EventKind::StepStarted { step_id, tool } => {
                    tools.insert((ev.run_id, step_id), tool);
                }
                EventKind::PolicyDecision { decision, rule, .. } if decision == "deny" => {
                    metrics.policy_denials_total.with_label_values(&[rule.as_str()]).inc();
                }
                EventKind::StepFinished { step_id, ok } => {
                    let tool = tools.remove(&(ev.run_id.clone(), step_id)).unwrap_or_else(|| "unknown".into());
                    metrics.tool_calls_total.with_label_values(&[tool.as_str(), if ok { "ok" } else { "error" }]).inc();
                }
                EventKind::RunFinished { status } => {
                    metrics.runs_total.with_label_values(&[status_label(&status)]).inc();
                    if let Some(t0) = started.remove(&ev.run_id) {
                        #[allow(clippy::cast_precision_loss)]
                        metrics.run_duration_seconds.observe(ev.ts_unix_ms.saturating_sub(t0) as f64 / 1000.0);
                    }
                    tools.retain(|(r, _), _| r != &ev.run_id);
                }
                _ => {}
            }
        }
    })
}

/// Minimal HTTP/1.1 endpoint: `GET /metrics` and `GET /healthz`. Binds first, so the returned
/// address is real even for port 0.
pub async fn serve_metrics(addr: SocketAddr, metrics: Arc<Metrics>) -> std::io::Result<(SocketAddr, JoinHandle<()>)> {
    let listener = TcpListener::bind(addr).await?;
    let local = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { continue };
            let m = Arc::clone(&metrics);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 2048];
                let n = tokio::time::timeout(std::time::Duration::from_secs(2), sock.read(&mut buf)).await;
                let Ok(Ok(n)) = n else { return };
                let req = String::from_utf8_lossy(&buf[..n]);
                let line = req.lines().next().unwrap_or_default();
                let (status, ctype, body) = if line.starts_with("GET /metrics ") || line == "GET /metrics" {
                    ("200 OK", "text/plain; version=0.0.4", m.render())
                } else if line.starts_with("GET /healthz") {
                    ("200 OK", "text/plain", "ok\n".to_owned())
                } else {
                    ("404 Not Found", "text/plain", "not found\n".to_owned())
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: {ctype}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    Ok((local, handle))
}
