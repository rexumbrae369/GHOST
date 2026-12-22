#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ghost_core::types::{Event, EventKind};
use ghost_core::{EventBus, InProcBus, RunStatus};
use ghost_observability::{serve_metrics, spawn_recorder, subscriber_with_writer, Metrics};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Clone, Default)]
struct Buf(Arc<Mutex<Vec<u8>>>);

impl Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Buf {
    type Writer = Buf;
    fn make_writer(&'a self) -> Buf {
        self.clone()
    }
}

fn logs(f: impl FnOnce()) -> Vec<serde_json::Value> {
    let buf = Buf::default();
    let sub = subscriber_with_writer(buf.clone(), "debug");
    tracing::subscriber::with_default(sub, f);
    let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    text.lines().map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not JSON: {l:?}: {e}"))).collect()
}

#[test]
fn log_lines_are_json_with_an_envelope() {
    let out = logs(|| {
        let _s = tracing::info_span!("run").entered();
        tracing::info!(run_id = "run_1", steps = 3u64, "plan ready");
    });
    assert_eq!(out.len(), 1);
    let l = &out[0];
    assert_eq!(l["level"], "info");
    assert_eq!(l["message"], "plan ready");
    assert_eq!(l["run_id"], "run_1");
    assert_eq!(l["steps"], 3);
    assert_eq!(l["spans"][0], "run");
    assert!(l["ts_unix_ms"].as_u64().unwrap() > 1_700_000_000_000);
}

#[test]
fn sensitive_keys_and_token_shaped_values_never_reach_the_output() {
    let out = logs(|| {
        tracing::warn!(
            authorization = "Bearer ZZsecretZZ12345",
            api_key = "ZZkey",
            env = "PATH=/usr/bin AWS_SECRET=ZZaws",
            note = "retrying with Bearer ZZinline123456 after 429",
            leaked = "sk-ZZabcdefghijklmnop1234",
            path = "/tmp/a.txt",
            "provider call failed"
        );
    });
    let raw = serde_json::to_string(&out).unwrap();
    assert!(!raw.contains("ZZ"), "secret survived: {raw}");
    assert_eq!(out[0]["path"], "/tmp/a.txt");
    assert_eq!(out[0]["authorization"], "[redacted]");
    assert!(out[0]["note"].as_str().unwrap().contains("after 429"));
}

#[test]
fn fields_cannot_overwrite_the_envelope() {
    let out = logs(|| tracing::info!(level = "fake", ts_unix_ms = 1u64, target = "evil", "x"));
    assert_eq!(out[0]["level"], "info");
    assert!(out[0]["ts_unix_ms"].as_u64().unwrap() > 1_000_000);
}

fn ev(run: &str, seq: u64, ts: u64, kind: EventKind) -> Event {
    Event { run_id: run.into(), seq, ts_unix_ms: ts, kind }
}

async fn http_get(addr: SocketAddr, path: &str) -> String {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nhost: x\r\n\r\n").as_bytes()).await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    out
}

#[tokio::test]
async fn recorder_turns_bus_events_into_metrics_served_over_http() {
    let bus = InProcBus::new(256);
    let m = Metrics::new().unwrap();
    let rec = spawn_recorder(&bus, m.clone());

    bus.publish(ev("r1", 0, 1_000, EventKind::RunStarted { goal: "g".into() })).await;
    bus.publish(ev("r1", 1, 1_010, EventKind::StepStarted { step_id: "s1".into(), tool: "workspace.write".into() }))
        .await;
    bus.publish(ev(
        "r1",
        2,
        1_011,
        EventKind::PolicyDecision {
            step_id: "s1".into(),
            decision: "allow".into(),
            rule: "allow-workspace-low".into(),
        },
    ))
    .await;
    bus.publish(ev("r1", 3, 1_020, EventKind::StepFinished { step_id: "s1".into(), ok: true })).await;
    bus.publish(ev("r1", 4, 1_500, EventKind::RunFinished { status: RunStatus::Succeeded })).await;

    bus.publish(ev("r2", 0, 2_000, EventKind::RunStarted { goal: "g".into() })).await;
    bus.publish(ev("r2", 1, 2_001, EventKind::StepStarted { step_id: "s1".into(), tool: "shell".into() })).await;
    bus.publish(ev(
        "r2",
        2,
        2_002,
        EventKind::PolicyDecision { step_id: "s1".into(), decision: "deny".into(), rule: "default-deny".into() },
    ))
    .await;
    bus.publish(ev(
        "r2",
        3,
        2_003,
        EventKind::RunFinished {
            status: RunStatus::Denied { step: "s1".into(), rule: "default-deny".into(), reason: "x".into() },
        },
    ))
    .await;

    // The recorder is a separate task; wait for it to catch up.
    for _ in 0..200 {
        if m.runs_total.with_label_values(&["denied"]).get() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    let (addr, server) = serve_metrics("127.0.0.1:0".parse().unwrap(), m.clone()).await.unwrap();
    let body = http_get(addr, "/metrics").await;
    assert!(body.starts_with("HTTP/1.1 200 OK"), "{body}");
    for want in [
        r#"ghost_runs_total{status="succeeded"} 1"#,
        r#"ghost_runs_total{status="denied"} 1"#,
        r#"ghost_tool_calls_total{outcome="ok",tool="workspace.write"} 1"#,
        r#"ghost_policy_denials_total{rule="default-deny"} 1"#,
        r#"ghost_sandbox_escapes_total{kind="fs"} 0"#,
        "ghost_run_duration_seconds_count 2",
    ] {
        assert!(body.contains(want), "missing {want:?} in:\n{body}");
    }
    assert!(http_get(addr, "/healthz").await.contains("\r\n\r\nok\n"));
    assert!(http_get(addr, "/nope").await.starts_with("HTTP/1.1 404"));

    m.record_sandbox_escape("net");
    assert!(m.render().contains(r#"ghost_sandbox_escapes_total{kind="net"} 1"#));

    server.abort();
    rec.abort();
}
