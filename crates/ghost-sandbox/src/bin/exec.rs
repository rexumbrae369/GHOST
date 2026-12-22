//! `ghost-sandbox-exec <profile-json> -- <program> [args...]`
//!
//! Applies the sandbox profile to itself, then replaces itself with the program.
//! Exit codes follow `env(1)`: 125 sandbox setup failed, 126 not executable, 127 not found.

use std::os::unix::process::CommandExt;
use std::process::{exit, Command};

use ghost_sandbox::native::{apply, NativeProfile};

fn main() {
    let mut args = std::env::args_os().skip(1);
    let Some(profile_json) = args.next() else {
        eprintln!("usage: ghost-sandbox-exec <profile-json> -- <program> [args...]");
        exit(125);
    };
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--")) {
        eprintln!("ghost-sandbox-exec: expected `--` after the profile");
        exit(125);
    }
    let Some(program) = args.next() else {
        eprintln!("ghost-sandbox-exec: no program given");
        exit(125);
    };
    let rest: Vec<_> = args.collect();

    let profile: NativeProfile = match profile_json.to_str().map(serde_json::from_str) {
        Some(Ok(p)) => p,
        Some(Err(e)) => {
            eprintln!("ghost-sandbox-exec: bad profile: {e}");
            exit(125);
        }
        None => {
            eprintln!("ghost-sandbox-exec: profile is not valid UTF-8");
            exit(125);
        }
    };

    // Build the command before the filter goes on, so the syscalls after it are just execve.
    let mut cmd = Command::new(&program);
    cmd.args(&rest).env_clear().envs(&profile.env);

    if let Err(e) = apply(&profile) {
        eprintln!("ghost-sandbox-exec: {e}");
        exit(125);
    }

    let err = cmd.exec();
    eprintln!("ghost-sandbox-exec: {}: {err}", program.to_string_lossy());
    exit(if err.kind() == std::io::ErrorKind::NotFound { 127 } else { 126 });
}
