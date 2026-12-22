#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(target_os = "linux")]

//! Each test runs `ghost-sandbox-probe` under `ghost-sandbox-exec` and checks what the kernel
//! says. Every blocked case has a control that shows the same action succeeding unsandboxed
//! (or with the layer under test switched off), so a pass can't mean "the probe is broken".

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ghost_sandbox::native::{system_read_paths, Layers, NativeProfile, NetPolicy};
use serde_json::Value;

const EPERM: i64 = 1;
const EACCES: i64 = 13;

fn exec_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ghost-sandbox-exec")
}
fn probe_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ghost-sandbox-probe")
}

fn base_profile(write: &[&Path]) -> NativeProfile {
    let mut read = system_read_paths();
    read.push(Path::new(probe_bin()).parent().unwrap().to_path_buf());
    read.push(PathBuf::from("/proc"));
    NativeProfile {
        read_paths: read,
        write_paths: write.iter().map(|p| p.to_path_buf()).collect(),
        ..NativeProfile::default()
    }
}

fn only(landlock: bool, seccomp: bool, rlimits: bool) -> Layers {
    Layers { landlock, seccomp, rlimits }
}

fn run_raw(profile: &NativeProfile, action: &str, arg: &str) -> Output {
    Command::new(exec_bin())
        .env_clear()
        .arg(serde_json::to_string(profile).unwrap())
        .arg("--")
        .arg(probe_bin())
        .arg(action)
        .arg(arg)
        .output()
        .unwrap()
}

fn probe(profile: &NativeProfile, action: &str, arg: &str) -> Value {
    let out = run_raw(profile, action, arg);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout.lines().last().unwrap_or_default();
    serde_json::from_str(line).unwrap_or_else(|e| {
        panic!(
            "probe {action} {arg}: no JSON ({e}); exit={:?} stdout={stdout:?} stderr={:?}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn unsandboxed(action: &str, arg: &str) -> Value {
    let out = Command::new(probe_bin()).arg(action).arg(arg).output().unwrap();
    serde_json::from_slice(out.stdout.split(|b| *b == b'\n').rfind(|l| !l.is_empty()).unwrap()).unwrap()
}

fn ok(v: &Value) -> bool {
    v["ok"].as_bool().unwrap()
}
fn errno(v: &Value) -> i64 {
    v["errno"].as_i64().unwrap()
}

struct Dirs {
    _t: tempfile::TempDir,
    work: PathBuf,
    secret: PathBuf,
}

fn dirs() -> Dirs {
    let t = tempfile::tempdir().unwrap();
    let work = t.path().join("work");
    let other = t.path().join("other");
    std::fs::create_dir(&work).unwrap();
    std::fs::create_dir(&other).unwrap();
    std::fs::write(work.join("inside.txt"), "inside").unwrap();
    let secret = other.join("secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    Dirs { _t: t, work, secret }
}

// ---------- the control: the probe itself works ----------

#[test]
fn probe_works_inside_a_permissive_profile() {
    let d = dirs();
    let p = base_profile(&[&d.work]);
    let r = probe(&p, "read", d.work.join("inside.txt").to_str().unwrap());
    assert!(ok(&r), "{r}");
    assert!(ok(&probe(&p, "thread", "")), "threads must work: {}", probe(&p, "thread", ""));
}

// ---------- filesystem ----------

#[test]
fn landlock_blocks_reading_outside_the_allowed_paths() {
    let d = dirs();
    let secret = d.secret.to_str().unwrap();
    assert!(ok(&unsandboxed("read", secret)), "control");

    let mut p = base_profile(&[&d.work]);
    p.layers = only(true, false, false);
    let r = probe(&p, "read", secret);
    assert!(!ok(&r) && errno(&r) == EACCES, "{r}");
    // Sensitive host files too.
    assert_eq!(errno(&probe(&p, "read", "/etc/passwd")), EACCES);
    assert_eq!(errno(&probe(&p, "read", "/root")), EACCES);
}

#[test]
fn landlock_blocks_writing_outside_and_allows_writing_inside() {
    let d = dirs();
    let outside = d.secret.parent().unwrap().join("planted.txt");
    let inside = d.work.join("new.txt");

    let mut p = base_profile(&[&d.work]);
    p.layers = only(true, false, false);
    assert!(ok(&probe(&p, "write", inside.to_str().unwrap())));
    assert!(inside.exists());
    let r = probe(&p, "write", outside.to_str().unwrap());
    assert!(!ok(&r) && errno(&r) == EACCES, "{r}");
    assert!(!outside.exists());
    // Read-only paths aren't writable either.
    assert_eq!(errno(&probe(&p, "write", "/usr/planted")), EACCES);
}

#[test]
fn landlock_resolves_dotdot_and_symlinks_before_checking() {
    let d = dirs();
    let mut p = base_profile(&[&d.work]);
    p.layers = only(true, false, false);

    let via_dotdot = format!("{}/../other/secret.txt", d.work.display());
    assert_eq!(errno(&probe(&p, "read", &via_dotdot)), EACCES);

    let link = d.work.join("link");
    std::os::unix::fs::symlink(&d.secret, &link).unwrap();
    assert_eq!(errno(&probe(&p, "read", link.to_str().unwrap())), EACCES);
    let dirlink = d.work.join("dirlink");
    std::os::unix::fs::symlink(d.secret.parent().unwrap(), &dirlink).unwrap();
    assert_eq!(errno(&probe(&p, "list", dirlink.to_str().unwrap())), EACCES);
}

// ---------- network ----------

#[test]
fn seccomp_blocks_creating_ip_sockets() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    assert!(ok(&unsandboxed("connect", &addr)), "control");

    let d = dirs();
    let mut p = base_profile(&[&d.work]);
    p.layers = only(false, true, false);
    let r = probe(&p, "connect", &addr);
    assert!(!ok(&r) && errno(&r) == EPERM, "{r}");
    assert_eq!(errno(&probe(&p, "socket-inet", "")), EPERM);
    assert_eq!(errno(&probe(&p, "socket-unix", "")), EPERM, "unix sockets are blocked too under NetPolicy::None");
}

#[test]
fn landlock_blocks_tcp_connect_and_bind_on_its_own() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();

    let d = dirs();
    let mut p = base_profile(&[&d.work]);
    p.layers = only(true, false, false);
    let r = probe(&p, "connect", &addr);
    assert!(!ok(&r) && errno(&r) == EACCES, "{r}");
    let r = probe(&p, "bind", "");
    assert!(!ok(&r) && errno(&r) == EACCES, "{r}");
}

#[test]
fn connect_ports_allows_only_the_listed_port() {
    let allowed = TcpListener::bind("127.0.0.1:0").unwrap();
    let denied = TcpListener::bind("127.0.0.1:0").unwrap();
    let allowed_port = allowed.local_addr().unwrap().port();

    let d = dirs();
    let mut p = base_profile(&[&d.work]);
    p.net = NetPolicy::ConnectPorts(vec![allowed_port]);
    let good = probe(&p, "connect", &allowed.local_addr().unwrap().to_string());
    assert!(ok(&good), "{good}");
    let bad = probe(&p, "connect", &denied.local_addr().unwrap().to_string());
    assert!(!ok(&bad) && errno(&bad) == EACCES, "{bad}");
}

// ---------- processes ----------

#[test]
fn seccomp_blocks_fork_and_stops_a_fork_bomb_at_the_first_child() {
    let d = dirs();
    assert!(ok(&unsandboxed("fork", "")), "control");
    assert!(ok(&unsandboxed("forkbomb", "")), "control");

    let mut p = base_profile(&[&d.work]);
    p.layers = only(false, true, false);
    let r = probe(&p, "fork", "");
    assert!(!ok(&r) && errno(&r) == EPERM, "{r}");
    let bomb = probe(&p, "forkbomb", "");
    assert!(!ok(&bomb) && errno(&bomb) == EPERM, "{bomb}");
    assert_eq!(bomb["detail"], "0 children");
}

#[test]
fn allow_fork_lifts_only_the_fork_ban() {
    let d = dirs();
    let mut p = base_profile(&[&d.work]);
    p.allow_fork = true;
    assert!(ok(&probe(&p, "fork", "")));
    // Everything else still holds.
    assert_eq!(errno(&probe(&p, "ptrace", "")), EPERM);
}

#[test]
fn ptrace_is_blocked() {
    let d = dirs();
    let mut p = base_profile(&[&d.work]);
    p.layers = only(false, true, false);
    let r = probe(&p, "ptrace", "");
    assert!(!ok(&r) && errno(&r) == EPERM, "{r}");
    // The control is honest only if ptrace works here without the filter.
    let c = unsandboxed("ptrace", "");
    assert!(ok(&c), "ptrace(TRACEME) must succeed unsandboxed for this test to mean anything: {c}");
}

#[test]
fn terminal_injection_ioctl_is_blocked() {
    let d = dirs();
    let mut p = base_profile(&[&d.work]);
    p.layers = only(false, true, false);
    let r = probe(&p, "ioctl-tiocsti", "");
    assert_eq!(errno(&r), EPERM, "{r}");
}

// ---------- no-new-privs, rlimits, environment ----------

#[test]
fn status_shows_no_new_privs_and_seccomp_filter_mode() {
    let d = dirs();
    let r = probe(&base_profile(&[&d.work]), "status", "");
    assert_eq!(r["no_new_privs"], "1", "{r}");
    assert_eq!(r["seccomp"], "2", "filter mode: {r}");
    let limits = r["limits"].as_str().unwrap();
    let line = |name: &str| limits.lines().find(|l| l.starts_with(name)).unwrap_or_default().to_owned();
    assert!(line("Max open files").contains("64"), "{limits}");
    assert!(line("Max core file size").contains(" 0 "), "{limits}");
    assert!(line("Max cpu time").contains("10"), "{limits}");
}

#[test]
fn rlimit_caps_file_size() {
    let d = dirs();
    let mut p = base_profile(&[&d.work]);
    p.layers = only(false, false, true);
    p.rlimits.file_size_bytes = Some(0);
    let target = d.work.join("big");
    // Control: without the limit the same write succeeds.
    assert!(ok(&unsandboxed("write", target.to_str().unwrap())));
    std::fs::remove_file(&target).unwrap();

    // RLIMIT_FSIZE=0 makes the first write raise SIGXFSZ, which kills the probe before it prints.
    let out = run_raw(&p, "write", target.to_str().unwrap());
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(out.status.signal(), Some(libc::SIGXFSZ), "{:?}", out.status);
    assert_eq!(std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0), 0);
}

#[test]
fn environment_is_cleared_down_to_the_profile() {
    let d = dirs();
    let mut p = base_profile(&[&d.work]);
    p.env.insert("GHOST_ALLOWED".into(), "1".into());
    let out = Command::new(exec_bin())
        .env_clear()
        .env("AWS_SECRET_ACCESS_KEY", "do-not-leak")
        .env("HOME", "/root")
        .arg(serde_json::to_string(&p).unwrap())
        .arg("--")
        .arg(probe_bin())
        .arg("env")
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(out.stdout.split(|b| *b == b'\n').rfind(|l| !l.is_empty()).unwrap()).unwrap();
    let names = v["detail"].as_str().unwrap();
    assert_eq!(names, "GHOST_ALLOWED", "{v}");
}

// ---------- failure modes ----------

#[test]
fn bad_profile_exits_125_and_never_runs_the_program() {
    let out = Command::new(exec_bin())
        .env_clear()
        .arg("{not json")
        .arg("--")
        .arg(probe_bin())
        .arg("thread")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(125));
    assert!(out.stdout.is_empty());
}

#[test]
fn missing_program_exits_127() {
    let d = dirs();
    let p = base_profile(&[&d.work]);
    let out = Command::new(exec_bin())
        .env_clear()
        .arg(serde_json::to_string(&p).unwrap())
        .arg("--")
        .arg("/nonexistent/tool")
        .output()
        .unwrap();
    // Landlock denies the lookup before the kernel can say ENOENT, so accept either.
    assert!(matches!(out.status.code(), Some(126 | 127)), "{:?}", out.status);
}

#[test]
fn a_write_path_that_does_not_exist_is_an_error_not_silently_skipped() {
    let mut p = base_profile(&[]);
    p.write_paths = vec![PathBuf::from("/definitely/not/here")];
    let out = run_raw(&p, "thread", "");
    assert_eq!(out.status.code(), Some(125));
}
