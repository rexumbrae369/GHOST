#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Drives the real `ghost` binary. `cargo build --workspace` must have run first so the sandbox
//! helper binaries exist next to it (`just test` and nextest both do that).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use serde_json::Value;

fn ghost_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ghost")
}

struct Env {
    dir: tempfile::TempDir,
}

impl Env {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().unwrap() }
    }
    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(ghost_bin());
        c.env_clear().env("GHOST_HOME", self.home()).env("HOME", self.dir.path()).args(args);
        c
    }
    fn run(&self, args: &[&str]) -> Output {
        self.cmd(args).stdin(Stdio::null()).output().unwrap()
    }
    fn init(&self) {
        assert!(self.run(&["init"]).status.success());
    }
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn errs(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

#[test]
fn version_has_the_documented_shape() {
    let o = Command::new(ghost_bin()).arg("--version").output().unwrap();
    let s = out(&o);
    let re_ok = s.starts_with("ghost 0.4.2 (") && s.trim_end().ends_with(')');
    assert!(re_ok, "{s:?}");
}

#[test]
fn init_is_idempotent_and_force_rewrites() {
    let e = Env::new();
    let first = e.run(&["init"]);
    assert!(
        out(&first).contains("wrote") && e.home().join("ghost.toml").exists() && e.home().join("policy.json").exists()
    );
    std::fs::write(e.home().join("ghost.toml"), "# mine\n").unwrap();
    let second = e.run(&["init"]);
    assert!(out(&second).contains("kept"));
    assert_eq!(std::fs::read_to_string(e.home().join("ghost.toml")).unwrap(), "# mine\n");
    e.run(&["init", "--force"]);
    assert!(std::fs::read_to_string(e.home().join("ghost.toml")).unwrap().contains("[audit]"));
}

#[test]
fn hello_txt_acceptance_run() {
    let e = Env::new();
    e.init();
    let o = e.run(&["run", "create hello.txt with hello", "--provider", "mock"]);
    assert_eq!(code(&o), 0, "{}\n{}", out(&o), errs(&o));
    assert!(out(&o).contains("result  succeeded"), "{}", out(&o));
    assert_eq!(std::fs::read_to_string(e.home().join("workspace/hello.txt")).unwrap(), "hello");

    let v = e.run(&["audit", "verify"]);
    assert_eq!(code(&v), 0);
    assert!(out(&v).starts_with("ok: 6 records"), "{}", out(&v));
}

#[test]
fn run_works_without_init_using_defaults() {
    let e = Env::new();
    let o = e.run(&["run", "calc (2 + 3) * 4"]);
    assert_eq!(code(&o), 0, "{}{}", out(&o), errs(&o));
    assert!(out(&o).contains(r#""result":20.0"#), "{}", out(&o));
}

#[test]
fn json_mode_is_json_lines_ending_in_a_result() {
    let e = Env::new();
    let o = e.run(&["run", "create a.txt with x", "--json", "--seed", "7"]);
    assert_eq!(code(&o), 0);
    let lines: Vec<Value> = out(&o).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert!(lines.len() >= 6);
    assert_eq!(lines[0]["type"], "run_started");
    let last = lines.last().unwrap();
    assert_eq!(
        (last["type"].as_str(), last["result"]["status"]["status"].as_str()),
        (Some("result"), Some("succeeded"))
    );
}

#[test]
fn failures_exit_1_and_do_not_touch_files() {
    let e = Env::new();
    let plan_failed = e.run(&["run", "reticulate splines"]);
    assert_eq!(code(&plan_failed), 1);
    assert!(out(&plan_failed).contains("plan_failed"));

    let escape = e.run(&["run", "create ../escaped.txt with pwned"]);
    assert_eq!(code(&escape), 1, "{}", out(&escape));
    assert!(!e.home().join("escaped.txt").exists() && !e.dir.path().join("escaped.txt").exists());
}

#[test]
fn a_policy_file_can_deny_and_the_run_says_why() {
    let e = Env::new();
    e.init();
    std::fs::write(
        e.home().join("policy.json"),
        r#"{"rules":[{"id":"no-writes","tool":"workspace.write","effect":"deny","reason":"read-only node"}]}"#,
    )
    .unwrap();
    let o = e.run(&["run", "create a.txt with x"]);
    assert_eq!(code(&o), 1);
    assert!(out(&o).contains("denied at s1 by no-writes: read-only node"), "{}", out(&o));
    assert!(!e.home().join("workspace/a.txt").exists());
}

#[test]
fn seeded_runs_have_stable_ids_across_homes() {
    let id = |seed: &str| {
        let e = Env::new();
        let o = e.run(&["run", "calc 1+1", "--seed", seed, "--json"]);
        let first: Value = serde_json::from_str(out(&o).lines().next().unwrap()).unwrap();
        first["run_id"].as_str().unwrap().to_owned()
    };
    assert_eq!(id("5"), id("5"));
    assert_ne!(id("5"), id("6"));
}

#[test]
fn trace_resolves_prefixes_and_reports_misses_and_ambiguity() {
    let e = Env::new();
    let a = e.run(&["run", "calc 1+1", "--json"]);
    let b = e.run(&["run", "calc 2+2", "--json"]);
    let id = |o: &Output| -> String {
        serde_json::from_str::<Value>(out(o).lines().next().unwrap()).unwrap()["run_id"].as_str().unwrap().to_owned()
    };
    let (ia, ib) = (id(&a), id(&b));

    let t = e.run(&["trace", &ia]);
    assert_eq!(code(&t), 0);
    assert!(out(&t).contains("tool_call") && out(&t).contains("calc"), "{}", out(&t));
    let tj = e.run(&["trace", &ia, "--json"]);
    assert!(out(&tj).lines().all(|l| serde_json::from_str::<Value>(l).is_ok()));

    assert_eq!(code(&e.run(&["trace", "run_nope"])), 2);
    let amb = e.run(&["trace", "run_"]);
    assert_eq!(code(&amb), 2);
    assert!(errs(&amb).contains("matches 2 runs") && errs(&amb).contains(&ib), "{}", errs(&amb));
}

#[test]
fn audit_verify_catches_an_edit_and_trace_refuses_a_tampered_log() {
    let e = Env::new();
    e.run(&["run", "create a.txt with one"]);
    let path = e.home().join("audit.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replacen("create a.txt with one", "create a.txt with ONE", 1)).unwrap();

    let v = e.run(&["audit", "verify"]);
    assert_eq!(code(&v), 1);
    assert!(errs(&v).contains("TAMPERED"), "{}", errs(&v));
    assert_eq!(code(&e.run(&["trace", "run_"])), 2);
    // And the node refuses to append to a log it can't trust.
    let again = e.run(&["run", "calc 1+1"]);
    assert_eq!(code(&again), 2);
    assert!(errs(&again).contains("audit log"), "{}", errs(&again));
}

#[test]
fn tools_lists_what_policy_would_do() {
    let e = Env::new();
    let o = e.run(&["tools", "--json"]);
    let rows: Vec<Value> = serde_json::from_str(&out(&o)).unwrap();
    let by = |n: &str| rows.iter().find(|r| r["name"] == n).unwrap().clone();
    assert_eq!(by("workspace.write")["policy"], "allow");
    assert_eq!(by("calc")["sandbox"], "pure");
    assert!(rows.iter().all(|r| r["name"] != "shell"), "shell is off by default");
}

#[test]
fn bad_config_is_an_error_not_a_silent_default() {
    let e = Env::new();
    e.init();
    std::fs::write(e.home().join("ghost.toml"), "[shell]\nenable = true\n").unwrap();
    let o = e.run(&["run", "calc 1+1"]);
    assert_eq!(code(&o), 2);
    assert!(errs(&o).contains("ghost.toml"), "{}", errs(&o));

    std::fs::write(e.home().join("ghost.toml"), "[shell]\nenabled = true\n").unwrap();
    let o = e.run(&["tools"]);
    assert_eq!(code(&o), 2);
    assert!(errs(&o).contains("shell.allow is empty"), "{}", errs(&o));
}

#[test]
fn doctor_reports_blocked_escapes_on_this_host() {
    let e = Env::new();
    let bin_dir = Path::new(ghost_bin()).parent().unwrap();
    let o = e
        .cmd(&["doctor", "--json"])
        .env("GHOST_SANDBOX_EXEC", bin_dir.join("ghost-sandbox-exec"))
        .env("GHOST_SANDBOX_PROBE", bin_dir.join("ghost-sandbox-probe"))
        .output()
        .unwrap();
    let v: Value = serde_json::from_str(&out(&o)).unwrap_or_else(|e| panic!("{e}: {}", out(&o)));
    assert_eq!(v["escaped"], false, "{v}");
    let checks = v["checks"].as_array().unwrap();
    for name in ["fs read outside allowlist", "net connect", "fork", "ptrace", "threads still work"] {
        let c = checks.iter().find(|c| c["check"] == name).unwrap_or_else(|| panic!("no check {name}: {v}"));
        assert_eq!(c["ok"], true, "{c}");
    }
}

// ---------------------------------------------------------------- serve + connect

struct Server {
    child: Child,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start_server(e: &Env) -> (Server, PathBuf) {
    let sock = e.dir.path().join("s/ghost.sock");
    let child = e
        .cmd(&["serve", "--socket", sock.to_str().unwrap(), "--metrics-addr", "127.0.0.1:0"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let server = Server { child };
    for _ in 0..300 {
        if sock.exists() {
            return (server, sock);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("ghost serve never created its socket");
}

#[test]
fn serve_accepts_remote_runs_and_logs_json_to_stderr() {
    let e = Env::new();
    e.init();
    let (mut srv, sock) = start_server(&e);
    let s = sock.to_str().unwrap();

    let o = e.run(&["run", "create remote.txt with hi", "--connect", s]);
    assert_eq!(code(&o), 0, "{}{}", out(&o), errs(&o));
    assert!(out(&o).contains("result  succeeded"));
    assert_eq!(std::fs::read_to_string(e.home().join("workspace/remote.txt")).unwrap(), "hi");

    let j = e.run(&["run", "calc 6*7", "--connect", s, "--json"]);
    let last: Value = serde_json::from_str(out(&j).lines().last().unwrap()).unwrap();
    assert_eq!(last["data"]["status"], "succeeded");

    assert!(out(&e.run(&["approvals", "--connect", s])).contains("no approvals pending"));
    let none = e.run(&["approve", "run_x", "s1", "--connect", s]);
    assert_eq!(code(&none), 1);
    assert!(errs(&none).contains("nothing is waiting"));

    assert_eq!(code(&e.run(&["audit", "verify"])), 0, "the server's log verifies while it's running");

    let _ = srv.child.kill();
    let mut log = String::new();
    std::io::Read::read_to_string(srv.child.stderr.as_mut().unwrap(), &mut log).unwrap();
    let first: Value = serde_json::from_str(log.lines().next().expect("server logged nothing")).unwrap();
    assert_eq!(first["message"], "ghost serve listening");
}

#[test]
fn connect_to_a_missing_server_is_a_clear_error() {
    let e = Env::new();
    let o = e.run(&["run", "calc 1+1", "--connect", "/nonexistent/ghost.sock"]);
    assert_eq!(code(&o), 2);
    assert!(errs(&o).contains("can't reach ghost serve"), "{}", errs(&o));
}

#[test]
#[cfg(unix)]
fn sigterm_shuts_the_server_down_cleanly() {
    use std::io::Read;
    let e = Env::new();
    let (mut srv, _sock) = start_server(&e);
    let pid = srv.child.id().to_string();
    let st = Command::new("kill").args(["-TERM", &pid]).status().unwrap();
    assert!(st.success());
    let mut status = None;
    for _ in 0..250 {
        if let Some(s) = srv.child.try_wait().unwrap() {
            status = Some(s);
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let status = status.expect("ghost serve ignored SIGTERM");
    assert_eq!(status.code(), Some(0), "a SIGTERM stop is a clean exit, not a signal death");
    let mut log = String::new();
    srv.child.stderr.take().unwrap().read_to_string(&mut log).unwrap();
    assert!(log.contains("shutting down"), "{log}");
}

#[test]
#[cfg(unix)]
fn serve_runs_the_sandbox_self_test_after_it_is_listening() {
    use std::io::Read;
    let e = Env::new();
    let (mut srv, _sock) = start_server(&e);
    std::thread::sleep(Duration::from_millis(1500)); // five probe processes
    let _ = Command::new("kill").args(["-TERM", &srv.child.id().to_string()]).status().unwrap();
    let _ = srv.child.wait();
    let mut log = String::new();
    srv.child.stderr.take().unwrap().read_to_string(&mut log).unwrap();
    assert!(log.contains("sandbox self-test passed"), "{log}");
    assert!(!log.contains("sandbox escape"), "{log}");
}

#[test]
fn a_closed_stdout_pipe_is_not_a_panic() {
    let e = Env::new();
    assert_eq!(code(&e.run(&["init"])), 0);
    let mut child = e.cmd(&["tools"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    drop(child.stdout.take()); // the reader goes away before the first write
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"), "{}", String::from_utf8_lossy(&out.stderr));
}
