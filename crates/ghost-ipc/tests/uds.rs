#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ghost_core::audit::FileAuditSink;
use ghost_core::executor::DefaultExecutor;
use ghost_core::policy::{Effect, Rule, RulePolicy};
use ghost_core::provider::{CompletionRequest, Message, ModelProvider, Role};
use ghost_core::tool::{EchoTool, ToolRegistry};
use ghost_core::types::{Privacy, Risk};
use ghost_core::{ChannelApprover, Engine, EventBus, InProcBus, JailedWorkspace, MockProvider, SchemaPlanner};
use ghost_ipc::pb;
use ghost_ipc::pb::audit_service_client::AuditServiceClient;
use ghost_ipc::pb::provider_service_server::{ProviderService, ProviderServiceServer};
use ghost_ipc::pb::run_event::Kind;
use ghost_ipc::pb::run_service_client::RunServiceClient;
use ghost_ipc::server::{AuditServer, RunServer};
use ghost_ipc::transport::{bind_uds, ServeError};
use ghost_ipc::{connect_uds, serve_uds, GrpcProvider};
use serde_json::json;
use tokio::sync::oneshot;
use tonic::{Request, Response, Status};

struct Node {
    dir: tempfile::TempDir,
    sock: PathBuf,
    approver: Arc<ChannelApprover>,
    stop: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<Result<(), ServeError>>,
}

impl Node {
    async fn client(&self) -> RunServiceClient<tonic::transport::Channel> {
        RunServiceClient::new(connect_uds(&self.sock).await.unwrap())
    }
    async fn shutdown(mut self) -> tempfile::TempDir {
        let _ = self.stop.take().unwrap().send(());
        self.task.await.unwrap().unwrap();
        self.dir
    }
}

/// Boots the real stack: heuristic mock provider -> planner -> executor -> file audit log -> gRPC over UDS.
/// `scripted` swaps in canned model output and registers a high-risk `shell` echo tool the policy allows.
async fn node(scripted: Option<Vec<String>>) -> Node {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("ws");
    std::fs::create_dir(&ws).unwrap();
    let sock = dir.path().join("run/ghost.sock");
    let audit_path = dir.path().join("audit.jsonl");

    let mut registry = ToolRegistry::with_builtin();
    registry.register(Arc::new(EchoTool::new("shell", Risk::High))).unwrap();
    let tools = Arc::new(registry);

    let mut policy = RulePolicy::baseline();
    policy.rules.push(Rule {
        id: "allow-shell".into(),
        tool: "shell".into(),
        effect: Effect::Allow,
        max_risk: None,
        privacy_at_most: None,
        reason: None,
    });

    let provider: Arc<dyn ModelProvider> = match scripted {
        Some(s) => Arc::new(MockProvider::scripted(s)),
        None => Arc::new(MockProvider::heuristic()),
    };
    let audit = Arc::new(FileAuditSink::open(&audit_path, false).unwrap());
    let bus = Arc::new(InProcBus::new(1024));
    let approver = Arc::new(ChannelApprover::new());

    struct Shared(Arc<ChannelApprover>);
    #[async_trait::async_trait]
    impl ghost_core::Approver for Shared {
        async fn approve(&self, r: &ghost_core::executor::ApprovalRequest) -> bool {
            self.0.approve(r).await
        }
    }

    let exec = Arc::new(DefaultExecutor::new(
        tools.clone(),
        Arc::new(policy),
        Arc::new(Shared(approver.clone())),
        audit.clone(),
        Arc::new(JailedWorkspace::new(&ws).unwrap()),
    ));
    let planner = Arc::new(SchemaPlanner::new(provider, tools).unwrap());
    let engine = Arc::new(Engine::new(planner, exec, audit, bus.clone() as Arc<dyn EventBus>));

    let (stop, rx) = oneshot::channel::<()>();
    let server = RunServer::new(engine, bus, approver.clone());
    let task = tokio::spawn({
        let sock = sock.clone();
        async move {
            serve_uds(sock, server, Some(AuditServer::new(audit_path)), async {
                let _ = rx.await;
            })
            .await
        }
    });
    // Wait for the socket to appear.
    for _ in 0..200 {
        if sock.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Node { dir, sock, approver, stop: Some(stop), task }
}

fn kind_name(e: &pb::RunEvent) -> &'static str {
    match e.kind.as_ref().unwrap() {
        Kind::RunStarted(_) => "run_started",
        Kind::PlanReady(_) => "plan_ready",
        Kind::StepStarted(_) => "step_started",
        Kind::PolicyDecision(_) => "policy_decision",
        Kind::ApprovalRequested(_) => "approval_requested",
        Kind::StepFinished(_) => "step_finished",
        Kind::RunFinished(_) => "run_finished",
    }
}

fn run_req(goal: &str) -> pb::RunRequest {
    pb::RunRequest { goal: goal.into(), seed: Some(1), privacy: pb::Privacy::Public.into(), ..Default::default() }
}

async fn collect(mut s: tonic::Streaming<pb::RunEvent>) -> Vec<pb::RunEvent> {
    let mut out = Vec::new();
    while let Some(ev) =
        tokio::time::timeout(Duration::from_secs(5), s.message()).await.expect("stream stalled").unwrap()
    {
        out.push(ev);
    }
    out
}

#[tokio::test]
async fn hello_txt_streams_events_over_a_unix_socket_and_the_audit_chain_verifies() {
    let n = node(None).await;
    let mut c = n.client().await;
    let events = collect(c.run(run_req("create hello.txt with hello")).await.unwrap().into_inner()).await;

    let kinds: Vec<_> = events.iter().map(kind_name).collect();
    assert_eq!(
        kinds,
        ["run_started", "plan_ready", "step_started", "policy_decision", "step_finished", "run_finished"]
    );
    let seqs: Vec<_> = events.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, [0, 1, 2, 3, 4, 5]);
    match events.last().unwrap().kind.as_ref().unwrap() {
        Kind::RunFinished(f) => assert_eq!(f.status, "succeeded", "{f:?}"),
        k => panic!("{k:?}"),
    }
    assert!(events.iter().all(|e| e.run_id == events[0].run_id));

    let mut audit = AuditServiceClient::new(connect_uds(&n.sock).await.unwrap());
    let v = audit.verify(pb::VerifyAuditRequest {}).await.unwrap().into_inner();
    assert!(v.valid, "{v:?}");
    assert_eq!(v.records, 6);

    let dir = n.shutdown().await;
    assert_eq!(std::fs::read_to_string(dir.path().join("ws/hello.txt")).unwrap(), "hello");
    assert!(!dir.path().join("run/ghost.sock").exists(), "socket is cleaned up on shutdown");
}

#[tokio::test]
async fn concurrent_runs_get_only_their_own_events() {
    let n = node(None).await;
    let mut handles = Vec::new();
    for i in 0..8u64 {
        let mut c = n.client().await;
        handles.push(tokio::spawn(async move {
            let req = pb::RunRequest { seed: Some(100 + i), ..run_req(&format!("create f{i}.txt with {i}")) };
            collect(c.run(req).await.unwrap().into_inner()).await
        }));
    }
    let mut ids = std::collections::BTreeSet::new();
    for h in handles {
        let evs = h.await.unwrap();
        assert_eq!(evs.len(), 6);
        assert!(evs.iter().all(|e| e.run_id == evs[0].run_id), "events from another run leaked in");
        ids.insert(evs[0].run_id.clone());
    }
    assert_eq!(ids.len(), 8);
    let dir = n.shutdown().await;
    for i in 0..8 {
        assert!(dir.path().join(format!("ws/f{i}.txt")).exists());
    }
}

#[tokio::test]
async fn bad_requests_are_rejected_with_invalid_argument() {
    let n = node(None).await;
    let mut c = n.client().await;
    assert_eq!(c.run(run_req("   ")).await.unwrap_err().code(), tonic::Code::InvalidArgument);
    assert_eq!(c.run(run_req(&"x".repeat(5000))).await.unwrap_err().code(), tonic::Code::InvalidArgument);
    let e = c
        .approve(pb::ApproveRequest { run_id: String::new(), step_id: "s1".into(), approved: true })
        .await
        .unwrap_err();
    assert_eq!(e.code(), tonic::Code::InvalidArgument);
}

fn shell_plan() -> String {
    json!({ "goal": "g", "steps": [{ "id": "s1", "tool": "shell", "args": { "cmd": "id", "token": "ZZ-secret-token" } }] }).to_string()
}

#[tokio::test]
async fn high_risk_step_waits_for_approve_over_grpc() {
    let n = node(Some(vec![shell_plan()])).await;
    let mut c = n.client().await;
    let mut stream = c.run(run_req("run the thing")).await.unwrap().into_inner();

    let mut kinds = Vec::new();
    let mut run_id = String::new();
    while kinds.last().copied() != Some("approval_requested") {
        let ev = tokio::time::timeout(Duration::from_secs(5), stream.message()).await.unwrap().unwrap().unwrap();
        run_id.clone_from(&ev.run_id);
        kinds.push(kind_name(&ev));
    }

    let pending = c.pending_approvals(pb::PendingApprovalsRequest {}).await.unwrap().into_inner().pending;
    assert_eq!(pending.len(), 1);
    assert_eq!((pending[0].tool.as_str(), pending[0].step_id.as_str()), ("shell", "s1"));
    assert!(!pending[0].args_json.contains("ZZ-secret-token"), "approval prompts must show redacted args");

    let resp =
        c.approve(pb::ApproveRequest { run_id: run_id.clone(), step_id: "s1".into(), approved: true }).await.unwrap();
    assert!(resp.into_inner().resolved);
    let rest = collect(stream).await;
    match rest.last().unwrap().kind.as_ref().unwrap() {
        Kind::RunFinished(f) => assert_eq!(f.status, "succeeded"),
        k => panic!("{k:?}"),
    }
    assert!(n.approver.pending().is_empty());
}

#[tokio::test]
async fn rejecting_over_grpc_ends_the_run_as_rejected() {
    let n = node(Some(vec![shell_plan()])).await;
    let mut c = n.client().await;
    let mut stream = c.run(run_req("run the thing")).await.unwrap().into_inner();
    let mut run_id = String::new();
    loop {
        let ev = stream.message().await.unwrap().unwrap();
        run_id.clone_from(&ev.run_id);
        if kind_name(&ev) == "approval_requested" {
            break;
        }
    }
    c.approve(pb::ApproveRequest { run_id, step_id: "s1".into(), approved: false }).await.unwrap();
    let rest = collect(stream).await;
    match rest.last().unwrap().kind.as_ref().unwrap() {
        Kind::RunFinished(f) => assert_eq!(f.status, "rejected"),
        k => panic!("{k:?}"),
    }
}

#[tokio::test]
async fn approving_something_nobody_is_waiting_on_is_not_an_error_but_says_so() {
    let n = node(None).await;
    let mut c = n.client().await;
    let r =
        c.approve(pb::ApproveRequest { run_id: "run_x".into(), step_id: "s1".into(), approved: true }).await.unwrap();
    assert!(!r.into_inner().resolved);
}

#[tokio::test]
async fn unplannable_goal_finishes_with_plan_failed() {
    let n = node(None).await;
    let mut c = n.client().await;
    let events = collect(c.run(run_req("reticulate splines")).await.unwrap().into_inner()).await;
    match events.last().unwrap().kind.as_ref().unwrap() {
        Kind::RunFinished(f) => assert_eq!(f.status, "plan_failed"),
        k => panic!("{k:?}"),
    }
}

#[tokio::test]
async fn tampered_audit_log_is_reported_by_the_verify_rpc() {
    let n = node(None).await;
    let mut c = n.client().await;
    collect(c.run(run_req("create a.txt with one")).await.unwrap().into_inner()).await;
    let path = n.dir.path().join("audit.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replacen("create a.txt with one", "create a.txt with ONE", 1)).unwrap();

    let mut audit = AuditServiceClient::new(connect_uds(&n.sock).await.unwrap());
    let v = audit.verify(pb::VerifyAuditRequest {}).await.unwrap().into_inner();
    assert!(!v.valid);
    assert!(v.reason.contains("hash"), "{v:?}");
}

// ---------- socket hygiene ----------

#[tokio::test]
async fn socket_is_owner_only() {
    let n = node(None).await;
    let mode = std::fs::metadata(&n.sock).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[tokio::test]
async fn a_stale_socket_is_replaced_but_a_regular_file_is_never_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("a.sock");
    drop(bind_uds(&sock).unwrap()); // leaves a dead socket file behind
    assert!(sock.exists());
    bind_uds(&sock).unwrap();

    let file = dir.path().join("important.db");
    std::fs::write(&file, "data").unwrap();
    assert!(matches!(bind_uds(&file), Err(ServeError::NotASocket(_))));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "data");
}

// ---------- provider over gRPC ----------

#[derive(Default)]
struct FakeProviders;

#[tonic::async_trait]
impl ProviderService for FakeProviders {
    async fn complete(&self, r: Request<pb::CompleteRequest>) -> Result<Response<pb::CompleteResponse>, Status> {
        let r = r.into_inner();
        let last = r.messages.last().map(|m| m.content.clone()).unwrap_or_default();
        match last.as_str() {
            "unavailable" => Err(Status::unavailable("ollama is down")),
            "slow" => Err(Status::deadline_exceeded("too slow")),
            "bad" => Err(Status::invalid_argument("no")),
            _ if r.privacy == i32::from(pb::Privacy::Secret) && last == "leak" => {
                Err(Status::permission_denied("secret data can't leave this node"))
            }
            _ => Ok(Response::new(pb::CompleteResponse {
                text: format!("echo:{last}"),
                prompt_tokens: 3,
                completion_tokens: 2,
                provider: "fake".into(),
                model: "fake-1".into(),
                routing: Some(pb::RoutingDecision {
                    policy_id: "p1".into(),
                    rule_id: "local-first".into(),
                    ..Default::default()
                }),
            })),
        }
    }
}

#[tokio::test]
async fn grpc_provider_round_trips_and_maps_errors() {
    use ghost_core::error::ProviderError as E;
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("providers.sock");
    let listener = bind_uds(&sock).unwrap();
    tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(ProviderServiceServer::new(FakeProviders))
            .serve_with_incoming(tokio_stream::wrappers::UnixListenerStream::new(listener)),
    );

    let p = GrpcProvider::new(connect_uds(&sock).await.unwrap(), "ollama").with_tenant("acme");
    let req = |text: &str, privacy| CompletionRequest {
        messages: vec![Message::new(Role::User, text)],
        seed: Some(1),
        max_tokens: 64,
        privacy,
        response_schema: None,
    };

    let ok = p.complete(&req("hi", Privacy::Public)).await.unwrap();
    assert_eq!((ok.text.as_str(), ok.usage.total(), ok.model.as_str()), ("echo:hi", 5, "fake-1"));
    assert!(matches!(p.complete(&req("unavailable", Privacy::Public)).await, Err(E::Unavailable { .. })));
    assert!(matches!(p.complete(&req("slow", Privacy::Public)).await, Err(E::Timeout { .. })));
    assert!(matches!(p.complete(&req("bad", Privacy::Public)).await, Err(E::Rejected(_))));
    assert!(matches!(p.complete(&req("leak", Privacy::Secret)).await, Err(E::PrivacyViolation(_))));
}
