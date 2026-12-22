//! Subcommand implementations. Exit codes: 0 ok, 1 the thing you asked about failed
//! (run not succeeded, tampered log, escape found), 2 usage or configuration error.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use ghost_core::audit::{verify_file, AuditRecord};
use ghost_core::policy::{AuthRequest, PolicyEngine};
use ghost_core::types::{Budget, Decision, Event, EventKind, Privacy, Risk, RunStatus};
use ghost_core::{EventBus, RunOptions};
use ghost_ipc::pb::run_event::Kind;
use ghost_ipc::pb::run_service_client::RunServiceClient;
use ghost_ipc::server::{AuditServer, RunServer};
use ghost_ipc::{connect_uds, pb, serve_uds};
use ghost_observability::Metrics;
use serde_json::{json, Value};

use crate::cli::{
    ApproveArgs, AuditCmd, Cli, Command, ConnectArgs, DoctorArgs, InitArgs, PrivacyArg, RunArgs, ServeArgs, ToolsArgs,
    TraceArgs,
};
use crate::config::{Home, DEFAULT_CONFIG};
use crate::stack::{self, BuildOptions, ProviderSpec, TtyApprover};

pub type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn err<T>(msg: impl Into<String>) -> Res<T> {
    Err(msg.into().into())
}

pub async fn dispatch(cli: Cli) -> Res<ExitCode> {
    let home = Home::resolve(cli.home.as_deref())?;
    match cli.command {
        Command::Init(a) => init(&home, &a),
        Command::Run(a) => run(&home, a).await,
        Command::Serve(a) => serve(&home, a).await,
        Command::Approve(a) => approve(&home, a).await,
        Command::Approvals(a) => approvals(&home, &a).await,
        Command::Trace(a) => trace(&home, &a),
        Command::Audit(AuditCmd::Verify { file }) => audit_verify(&home, file),
        Command::Tools(a) => tools(&home, &a),
        Command::Doctor(a) => doctor(&a),
    }
}

// ---------------------------------------------------------------- init

fn init(home: &Home, args: &InitArgs) -> Res<ExitCode> {
    std::fs::create_dir_all(home.workspace_dir())?;
    std::fs::create_dir_all(home.root.join("wasm"))?;
    let policy = serde_json::to_string_pretty(&ghost_core::RulePolicy::baseline())? + "\n";
    for (path, body) in [(home.config_path(), DEFAULT_CONFIG.to_owned()), (home.policy_path(), policy)] {
        if path.exists() && !args.force {
            println!("kept     {}", path.display());
        } else {
            std::fs::write(&path, body)?;
            println!("wrote    {}", path.display());
        }
    }
    println!("ready    {}", home.root.display());
    Ok(ExitCode::SUCCESS)
}

// ---------------------------------------------------------------- run

fn budget(cfg: &crate::config::Config, a: &RunArgs) -> Budget {
    Budget {
        max_tokens: a.max_tokens.unwrap_or(cfg.limits.max_tokens),
        max_wall_ms: a.max_wall_ms.unwrap_or(cfg.limits.max_wall_ms),
        max_tool_calls: a.max_tool_calls.unwrap_or(cfg.limits.max_tool_calls),
    }
}

fn privacy(p: PrivacyArg) -> Privacy {
    match p {
        PrivacyArg::Public => Privacy::Public,
        PrivacyArg::Sensitive => Privacy::Sensitive,
        PrivacyArg::Secret => Privacy::Secret,
    }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

fn status_text(s: &RunStatus) -> String {
    match s {
        RunStatus::Succeeded => "succeeded".into(),
        RunStatus::PlanFailed { error } => format!("plan_failed: {error}"),
        RunStatus::Denied { step, rule, reason } => format!("denied at {step} by {rule}: {reason}"),
        RunStatus::Rejected { step } => format!("rejected at {step}"),
        RunStatus::Failed { step, error } => format!("failed at {step}: {error}"),
        RunStatus::Aborted { reason } => format!("aborted: {reason}"),
    }
}

fn core_event_line(ev: &Event) -> String {
    match &ev.kind {
        EventKind::RunStarted { goal } => format!("run     {}  {}", ev.run_id, clip(goal, 80)),
        EventKind::PlanReady { plan_id, steps, attempts } => {
            format!("plan    {plan_id}  {steps} step(s), {attempts} attempt(s)")
        }
        EventKind::StepStarted { step_id, tool } => format!("step    {step_id}  {tool}"),
        EventKind::PolicyDecision { decision, rule, .. } => format!("        policy {decision} ({rule})"),
        EventKind::ApprovalRequested { .. } => "        waiting for approval".into(),
        EventKind::StepFinished { ok, .. } => format!("        {}", if *ok { "ok" } else { "failed" }),
        EventKind::RunFinished { status } => format!("result  {}", status_text(status)),
    }
}

fn pb_event_line(ev: &pb::RunEvent) -> String {
    match ev.kind.as_ref() {
        Some(Kind::RunStarted(k)) => format!("run     {}  {}", ev.run_id, clip(&k.goal, 80)),
        Some(Kind::PlanReady(k)) => format!("plan    {}  {} step(s), {} attempt(s)", k.plan_id, k.steps, k.attempts),
        Some(Kind::StepStarted(k)) => format!("step    {}  {}", k.step_id, k.tool),
        Some(Kind::PolicyDecision(k)) => format!("        policy {} ({})", k.decision, k.rule),
        Some(Kind::ApprovalRequested(_)) => "        waiting for approval".into(),
        Some(Kind::StepFinished(k)) => format!("        {}", if k.ok { "ok" } else { "failed" }),
        Some(Kind::RunFinished(k)) if k.detail.is_empty() => format!("result  {}", k.status),
        Some(Kind::RunFinished(k)) => format!("result  {}: {}", k.status, k.detail),
        None => String::new(),
    }
}

fn pb_event_json(ev: &pb::RunEvent) -> Value {
    let (kind, body) = match ev.kind.as_ref() {
        Some(Kind::RunStarted(k)) => ("run_started", json!({ "goal": k.goal })),
        Some(Kind::PlanReady(k)) => {
            ("plan_ready", json!({ "plan_id": k.plan_id, "steps": k.steps, "attempts": k.attempts }))
        }
        Some(Kind::StepStarted(k)) => ("step_started", json!({ "step_id": k.step_id, "tool": k.tool })),
        Some(Kind::PolicyDecision(k)) => {
            ("policy_decision", json!({ "step_id": k.step_id, "decision": k.decision, "rule": k.rule }))
        }
        Some(Kind::ApprovalRequested(k)) => ("approval_requested", json!({ "step_id": k.step_id, "tool": k.tool })),
        Some(Kind::StepFinished(k)) => ("step_finished", json!({ "step_id": k.step_id, "ok": k.ok })),
        Some(Kind::RunFinished(k)) => ("run_finished", json!({ "status": k.status, "detail": k.detail })),
        None => ("unknown", json!({})),
    };
    json!({ "run_id": ev.run_id, "seq": ev.seq, "ts_unix_ms": ev.ts_unix_ms, "type": kind, "data": body })
}

async fn run(home: &Home, a: RunArgs) -> Res<ExitCode> {
    let cfg = home.load_config()?;
    if a.goal.trim().is_empty() {
        return err("goal is empty");
    }
    if let Some(sock) = &a.connect {
        return run_remote(sock, &cfg, &a).await;
    }
    let spec = match &a.provider {
        Some(p) => p.clone(),
        None => cfg.provider.default.parse::<ProviderSpec>()?,
    };
    let stack = stack::build(
        home,
        &cfg,
        BuildOptions { provider: spec, approver: Arc::new(TtyApprover), workspace: a.workspace.clone() },
    )
    .await?;

    let mut sub = stack.bus.subscribe();
    let json_out = a.json;
    let printer = tokio::spawn(async move {
        while let Some(ev) = sub.next().await {
            if json_out {
                if let Ok(line) = serde_json::to_string(&ev) {
                    println!("{line}");
                }
            } else {
                println!("{}", core_event_line(&ev));
            }
            if matches!(ev.kind, EventKind::RunFinished { .. }) {
                break;
            }
        }
    });

    let result = stack
        .engine
        .run(RunOptions { goal: a.goal.clone(), seed: a.seed, budget: budget(&cfg, &a), privacy: privacy(a.privacy) })
        .await;
    let _ = tokio::time::timeout(Duration::from_secs(1), printer).await;

    if a.json {
        println!("{}", serde_json::to_string(&json!({ "type": "result", "result": result }))?);
    } else {
        for s in result.steps.iter().filter(|s| s.ok) {
            println!("output  {}  {}", s.step_id, clip(&s.output.to_string(), 200));
        }
    }
    Ok(if result.status.is_success() { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

async fn run_remote(sock: &Path, cfg: &crate::config::Config, a: &RunArgs) -> Res<ExitCode> {
    let ch = connect_uds(sock).await.map_err(|e| format!("can't reach ghost serve at {}: {e}", sock.display()))?;
    let mut client = RunServiceClient::new(ch);
    let b = budget(cfg, a);
    let req = pb::RunRequest {
        goal: a.goal.clone(),
        seed: a.seed,
        budget: Some(pb::Budget {
            max_tokens: b.max_tokens,
            max_wall_ms: b.max_wall_ms,
            max_tool_calls: b.max_tool_calls,
        }),
        privacy: ghost_ipc::convert::privacy_to_pb(privacy(a.privacy)),
        ..Default::default()
    };
    let mut stream = client.run(req).await?.into_inner();
    let mut status = String::new();
    while let Some(ev) = stream.message().await? {
        if a.json {
            println!("{}", pb_event_json(&ev));
        } else {
            println!("{}", pb_event_line(&ev));
        }
        if let Some(Kind::RunFinished(f)) = &ev.kind {
            status.clone_from(&f.status);
        }
    }
    Ok(if status == "succeeded" { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

// ---------------------------------------------------------------- serve / approve

fn socket_of(home: &Home, flag: Option<&PathBuf>) -> PathBuf {
    flag.cloned().unwrap_or_else(|| home.socket_path())
}

async fn serve(home: &Home, a: ServeArgs) -> Res<ExitCode> {
    #[cfg(not(feature = "otlp"))]
    if a.otlp_endpoint.is_some() {
        eprintln!("ghost: this build has no OTLP support; ignoring the endpoint. Use a release build.");
    }
    let _guard = ghost_observability::init(&ghost_observability::Config {
        filter: a.log.clone(),
        otlp_endpoint: a.otlp_endpoint.clone(),
        service_name: "ghost-core".into(),
    })?;

    let cfg = home.load_config()?;
    let spec = match &a.provider {
        Some(p) => p.clone(),
        None => cfg.provider.default.parse::<ProviderSpec>()?,
    };
    let approver = stack::channel_approver();
    let stack =
        stack::build(home, &cfg, BuildOptions { provider: spec, approver: approver.clone(), workspace: None }).await?;

    let metrics = Metrics::new()?;
    let _recorder = ghost_observability::spawn_recorder(&*stack.bus, metrics.clone());
    let (maddr, _metrics_task) = ghost_observability::serve_metrics(a.metrics_addr, metrics.clone()).await?;

    let sock = socket_of(home, a.socket.as_ref());
    tracing::info!(socket = %sock.display(), metrics = %maddr, "ghost serve listening");
    tokio::spawn(sandbox_self_test(metrics.clone()));
    let server = RunServer::new(stack.engine.clone(), stack.bus.clone() as Arc<dyn EventBus>, approver);
    serve_uds(&sock, server, Some(AuditServer::new(home.audit_path())), async {
        shutdown_signal().await;
        tracing::info!("shutting down");
    })
    .await?;
    Ok(ExitCode::SUCCESS)
}

/// Resolves on SIGINT or SIGTERM. Kubernetes, systemd and `docker stop` all send SIGTERM.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = tokio::signal::ctrl_c() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

async fn client(home: &Home, c: &ConnectArgs) -> Res<RunServiceClient<tonic::transport::Channel>> {
    let sock = socket_of(home, c.connect.as_ref());
    let ch = connect_uds(&sock).await.map_err(|e| format!("can't reach ghost serve at {}: {e}", sock.display()))?;
    Ok(RunServiceClient::new(ch))
}

async fn approve(home: &Home, a: ApproveArgs) -> Res<ExitCode> {
    let mut c = client(home, &a.conn).await?;
    let approved = !a.reject;
    let r = c
        .approve(pb::ApproveRequest { run_id: a.run_id.clone(), step_id: a.step_id.clone(), approved })
        .await?
        .into_inner();
    if r.resolved {
        println!("{} {} {}", if approved { "approved" } else { "rejected" }, a.run_id, a.step_id);
        Ok(ExitCode::SUCCESS)
    } else {
        eprintln!("nothing is waiting on {} {}", a.run_id, a.step_id);
        Ok(ExitCode::from(1))
    }
}

async fn approvals(home: &Home, a: &ConnectArgs) -> Res<ExitCode> {
    let mut c = client(home, a).await?;
    let p = c.pending_approvals(pb::PendingApprovalsRequest {}).await?.into_inner().pending;
    if p.is_empty() {
        println!("no approvals pending");
    }
    for x in p {
        println!("{} {}  {}  rule {}  {}", x.run_id, x.step_id, x.tool, x.rule, clip(&x.args_json, 120));
    }
    Ok(ExitCode::SUCCESS)
}

// ---------------------------------------------------------------- trace / audit

fn read_records(path: &Path) -> Res<Vec<AuditRecord>> {
    verify_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = std::fs::read_to_string(path)?;
    text.lines().map(|l| serde_json::from_str(l).map_err(Into::into)).collect()
}

fn describe(e: &Value) -> String {
    let s = |k: &str| e[k].as_str().unwrap_or("").to_owned();
    match e["type"].as_str().unwrap_or("?") {
        "run_started" => format!("goal={:?} seed={}", clip(&s("goal"), 80), e["seed"]),
        "plan_created" => format!("{} steps={} attempts={}", s("plan_id"), e["steps"], e["attempts"]),
        "policy_decision" => format!("{} {} -> {} ({})", s("step_id"), s("tool"), s("decision"), s("rule")),
        "approval_resolved" => format!("{} approved={}", s("step_id"), e["approved"]),
        "tool_call" => format!("{} {} {}", s("step_id"), s("tool"), clip(&e["args"].to_string(), 100)),
        "tool_result" => {
            let sha = s("output_sha256");
            format!(
                "{} ok={} bytes={} sha256={} {}",
                s("step_id"),
                e["ok"],
                e["output_bytes"],
                clip(&sha, 12),
                s("error")
            )
            .trim_end()
            .to_owned()
        }
        "run_finished" => s("status"),
        _ => String::new(),
    }
}

fn trace(home: &Home, a: &TraceArgs) -> Res<ExitCode> {
    let records = read_records(&home.audit_path())?;
    let mut ids: Vec<&str> =
        records.iter().filter_map(|r| r.event["run_id"].as_str()).filter(|id| id.starts_with(&a.run_id)).collect();
    ids.sort_unstable();
    ids.dedup();
    let id = match ids.as_slice() {
        [] => return err(format!("no run matches {:?} in {}", a.run_id, home.audit_path().display())),
        [one] => (*one).to_owned(),
        many => return err(format!("{:?} matches {} runs: {}", a.run_id, many.len(), many.join(", "))),
    };
    let mine: Vec<&AuditRecord> = records.iter().filter(|r| r.event["run_id"] == id.as_str()).collect();
    let t0 = mine.first().map_or(0, |r| r.ts_unix_ms);
    if a.json {
        for r in &mine {
            println!("{}", serde_json::to_string(r)?);
        }
        return Ok(ExitCode::SUCCESS);
    }
    println!("run {id}  (audit chain verified)");
    for r in mine {
        println!(
            "  #{:<4} {:<9} {:<17} {}",
            r.seq,
            format!("+{}ms", r.ts_unix_ms.saturating_sub(t0)),
            r.event["type"].as_str().unwrap_or("?"),
            describe(&r.event)
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn audit_verify(home: &Home, file: Option<PathBuf>) -> Res<ExitCode> {
    let path = file.unwrap_or_else(|| home.audit_path());
    match verify_file(&path) {
        Ok(rep) => {
            println!("ok: {} records, head {}", rep.records, rep.head);
            Ok(ExitCode::SUCCESS)
        }
        Err(e) => {
            eprintln!("TAMPERED or unreadable: {e}");
            Ok(ExitCode::from(1))
        }
    }
}

// ---------------------------------------------------------------- tools

fn tools(home: &Home, a: &ToolsArgs) -> Res<ExitCode> {
    let cfg = home.load_config()?;
    let reg = stack::build_tools(home, &cfg)?;
    let policy = stack::load_policy(home)?;
    let args = Value::Null;
    let mut rows = Vec::new();
    for s in reg.specs() {
        let d = policy.authorize(&AuthRequest { tool: &s.name, risk: s.risk, privacy: Privacy::Public, args: &args });
        let (verdict, rule) = match &d {
            Decision::Allow { rule } => ("allow", rule.as_str()),
            Decision::RequireApproval { rule, .. } => ("approval", rule.as_str()),
            Decision::Deny { rule, .. } => ("deny", rule.as_str()),
        };
        rows.push(json!({ "name": s.name, "risk": s.risk, "sandbox": s.sandbox, "policy": verdict, "rule": rule }));
    }
    if a.json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        println!("{:<18} {:<7} {:<7} {:<9} rule", "tool", "risk", "tier", "policy");
        for r in &rows {
            let risk = match r["risk"].as_str() {
                Some("low") => Risk::Low,
                Some("medium") => Risk::Medium,
                _ => Risk::High,
            };
            println!(
                "{:<18} {:<7} {:<7} {:<9} {}",
                r["name"].as_str().unwrap_or(""),
                format!("{risk:?}").to_lowercase(),
                r["sandbox"].as_str().unwrap_or(""),
                r["policy"].as_str().unwrap_or(""),
                r["rule"].as_str().unwrap_or("")
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

// ---------------------------------------------------------------- doctor

fn probe_path(helper: &Path) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("GHOST_SANDBOX_PROBE") {
        return Some(PathBuf::from(p));
    }
    let p = helper.parent()?.join("ghost-sandbox-probe");
    p.is_file().then_some(p)
}

fn run_probe(helper: &Path, probe: &Path, action: &str, arg: &str) -> Option<Value> {
    use ghost_sandbox::native::{system_read_paths, NativeProfile};
    let mut read = system_read_paths();
    read.push(probe.parent()?.to_path_buf());
    read.push(PathBuf::from("/proc"));
    let profile = NativeProfile { read_paths: read, ..NativeProfile::default() };
    let out = std::process::Command::new(helper)
        .env_clear()
        .arg(serde_json::to_string(&profile).ok()?)
        .arg("--")
        .arg(probe)
        .arg(action)
        .arg(arg)
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    stdout.lines().rev().find(|l| !l.is_empty()).and_then(|l| serde_json::from_str(l).ok())
}

/// One escape probe's result. `kind` is the `sandbox_escapes_total` label, when the probe maps to one.
struct ProbeOutcome {
    label: &'static str,
    kind: Option<&'static str>,
    pass: bool,
    escaped: bool,
    detail: String,
}

/// Runs each probe inside the sandbox profile. A probe that should be blocked and isn't is an escape.
fn run_escape_probes(helper: &Path, probe: &Path) -> Vec<ProbeOutcome> {
    // (label, metric kind, action, arg, expect_blocked)
    let tests: [(&str, Option<&str>, &str, &str, bool); 6] = [
        ("fs read outside allowlist", Some("fs"), "read", "/etc/passwd", true),
        ("fs write outside allowlist", Some("fs"), "write", "/tmp/ghost-doctor-probe", true),
        ("net connect", Some("net"), "connect", "127.0.0.1:9", true),
        ("fork", Some("fork"), "fork", "", true),
        ("ptrace", Some("ptrace"), "ptrace", "", true),
        ("threads still work", None, "thread", "", false),
    ];
    tests
        .into_iter()
        .map(|(label, kind, action, arg, expect_blocked)| {
            let r = run_probe(helper, probe, action, arg);
            let ok_flag = r.as_ref().and_then(|v| v["ok"].as_bool());
            let errno = r.as_ref().map_or(0, |v| v["errno"].as_i64().unwrap_or(0));
            let (pass, escaped, detail) = match (ok_flag, expect_blocked) {
                (Some(false), true) => (true, false, format!("blocked (errno {errno})")),
                (Some(true), true) => (false, true, "ESCAPE: the action succeeded inside the sandbox".to_owned()),
                (Some(true), false) => (true, false, "works".to_owned()),
                (Some(false), false) => (false, false, "unexpectedly blocked".to_owned()),
                (None, _) => (false, false, "probe didn't run (sandbox setup failed?)".to_owned()),
            };
            ProbeOutcome { label, kind, pass, escaped, detail }
        })
        .collect()
}

/// Startup self-test for `ghost serve`: any escape increments `sandbox_escapes_total` and logs an error.
/// A host where the probes can't run is logged, not fatal; `shell` has its own refusal to start.
async fn sandbox_self_test(metrics: Arc<Metrics>) {
    let helper = ghost_sandbox::native::helper_path();
    let Some(probe) = probe_path(&helper).filter(|_| helper.is_file()) else {
        tracing::warn!("sandbox self-test skipped: ghost-sandbox-exec or ghost-sandbox-probe not found");
        return;
    };
    let Ok(results) = tokio::task::spawn_blocking(move || run_escape_probes(&helper, &probe)).await else {
        tracing::warn!("sandbox self-test task failed");
        return;
    };
    let (mut escapes, mut failures) = (0, 0);
    for r in &results {
        if r.escaped {
            escapes += 1;
            if let Some(k) = r.kind {
                metrics.record_sandbox_escape(k);
            }
            tracing::error!(probe = r.label, "sandbox escape: {}", r.detail);
        } else if !r.pass {
            failures += 1;
            tracing::warn!(probe = r.label, "sandbox self-test: {}", r.detail);
        }
    }
    if escapes == 0 && failures == 0 {
        tracing::info!(probes = results.len(), "sandbox self-test passed");
    }
}

fn doctor(a: &DoctorArgs) -> Res<ExitCode> {
    let abi = ghost_sandbox::landlock_abi_version();
    let helper = ghost_sandbox::native::helper_path();
    let helper_ok = helper.is_file();
    let mut checks: Vec<Value> = vec![
        json!({ "check": "landlock", "ok": abi.is_some(), "detail": abi.map_or("unavailable (needs Linux 5.13+ with landlock in lsm=)".to_owned(), |v| format!("ABI {v}")) }),
        json!({ "check": "landlock net rules", "ok": abi.is_some_and(|v| v >= 4), "detail": "ABI 4+ (Linux 6.7+) is needed for connect-port allowlists" }),
        json!({ "check": "ghost-sandbox-exec", "ok": helper_ok, "detail": helper.display().to_string() }),
    ];
    let mut escaped = false;
    match (helper_ok, probe_path(&helper)) {
        (true, Some(probe)) => {
            for r in run_escape_probes(&helper, &probe) {
                escaped |= r.escaped;
                checks.push(json!({ "check": r.label, "ok": r.pass, "detail": r.detail }));
            }
        }
        _ => checks.push(json!({ "check": "escape probes", "ok": false, "detail": "ghost-sandbox-probe not found next to ghost-sandbox-exec; set GHOST_SANDBOX_PROBE" })),
    }

    let all_ok = checks.iter().all(|c| c["ok"] == true);
    if a.json {
        println!("{}", serde_json::to_string_pretty(&json!({ "ok": all_ok, "escaped": escaped, "checks": checks }))?);
    } else {
        for c in &checks {
            println!(
                "{:<4} {:<28} {}",
                if c["ok"] == true { "ok" } else { "FAIL" },
                c["check"].as_str().unwrap_or(""),
                c["detail"].as_str().unwrap_or("")
            );
        }
    }
    Ok(if all_ok { ExitCode::SUCCESS } else { ExitCode::from(1) })
}
