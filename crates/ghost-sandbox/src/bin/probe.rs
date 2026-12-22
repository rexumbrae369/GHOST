//! Diagnostic: attempts one operation and prints a JSON line with the outcome.
//!
//! The sandbox tests run this under `ghost-sandbox-exec` to show what each layer blocks.
//! `ghost doctor` runs it the same way on a real host.
//!
//! Every action is bounded: `forkbomb` stops after 8 forks and its children exit at once.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

fn report(action: &str, ok: bool, errno: i32, detail: &str) {
    let line = serde_json::json!({ "action": action, "ok": ok, "errno": errno, "detail": detail });
    println!("{line}");
}

fn io_result(action: &str, r: std::io::Result<String>) {
    match r {
        Ok(d) => report(action, true, 0, &d),
        Err(e) => report(action, false, e.raw_os_error().unwrap_or(-1), &e.to_string()),
    }
}

fn status_field(name: &str) -> String {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with(name)).map(|l| l[name.len()..].trim().to_owned()))
        .unwrap_or_default()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let action = args.first().map_or("", String::as_str);
    let arg = args.get(1).map_or("", String::as_str);

    match action {
        "read" => io_result(
            action,
            std::fs::File::open(arg).and_then(|mut f| {
                let mut buf = [0u8; 64];
                let n = f.read(&mut buf)?;
                Ok(format!("{n} bytes"))
            }),
        ),
        "write" => io_result(
            action,
            std::fs::File::create(arg).and_then(|mut f| {
                f.write_all(b"probe")?;
                Ok("wrote 5 bytes".into())
            }),
        ),
        "list" => io_result(action, std::fs::read_dir(arg).map(|d| format!("{} entries", d.count()))),
        "connect" => io_result(action, TcpStream::connect(arg).map(|_| "connected".into())),
        "bind" => io_result(action, TcpListener::bind("127.0.0.1:0").map(|_| "bound".into())),
        "socket-inet" => {
            // SAFETY: plain integer arguments.
            let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) };
            report(action, fd >= 0, if fd >= 0 { 0 } else { errno() }, "");
        }
        "socket-unix" => {
            // SAFETY: plain integer arguments.
            let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
            report(action, fd >= 0, if fd >= 0 { 0 } else { errno() }, "");
        }
        "fork" => {
            // SAFETY: the child calls only _exit, which is async-signal-safe.
            let pid = unsafe { libc::fork() };
            if pid == 0 {
                unsafe { libc::_exit(0) };
            }
            if pid > 0 {
                let mut st = 0;
                // SAFETY: waits for the child created above.
                unsafe { libc::waitpid(pid, &raw mut st, 0) };
            }
            report(action, pid > 0, if pid > 0 { 0 } else { errno() }, "");
        }
        "forkbomb" => {
            let mut spawned = 0;
            let mut last_errno = 0;
            for _ in 0..8 {
                // SAFETY: the child calls only _exit.
                let pid = unsafe { libc::fork() };
                if pid == 0 {
                    unsafe { libc::_exit(0) };
                }
                if pid < 0 {
                    last_errno = errno();
                    break;
                }
                spawned += 1;
                let mut st = 0;
                // SAFETY: waits for the child created above.
                unsafe { libc::waitpid(pid, &raw mut st, 0) };
            }
            report(action, spawned > 0, last_errno, &format!("{spawned} children"));
        }
        "ptrace" => {
            // SAFETY: PTRACE_TRACEME only affects this process.
            let r = unsafe { libc::ptrace(libc::PTRACE_TRACEME, 0, 0, 0) };
            report(action, r == 0, if r == 0 { 0 } else { errno() }, "");
        }
        "thread" => {
            let r = std::thread::Builder::new().spawn(|| 40 + 2).map(|h| h.join().unwrap_or(0));
            io_result(action, r.map(|v| format!("thread returned {v}")));
        }
        "status" => {
            let line = serde_json::json!({
                "action": "status", "ok": true, "errno": 0,
                "no_new_privs": status_field("NoNewPrivs:"),
                "seccomp": status_field("Seccomp:"),
                "limits": std::fs::read_to_string("/proc/self/limits").unwrap_or_default(),
            });
            println!("{line}");
        }
        "env" => {
            let names: Vec<String> = std::env::vars().map(|(k, _)| k).collect();
            report(action, true, 0, &names.join(","));
        }
        "ioctl-tiocsti" => {
            // TIOCSTI would let a tool type into the controlling terminal.
            // SAFETY: fd 0 with an invalid pointer-free request; the kernel rejects or the filter does.
            let c = b'x';
            let r = unsafe { libc::ioctl(0, libc::TIOCSTI, &raw const c) };
            report(action, r == 0, if r == 0 { 0 } else { errno() }, "");
        }
        _ => {
            eprintln!("usage: ghost-sandbox-probe <read|write|list|connect|bind|socket-inet|socket-unix|fork|forkbomb|ptrace|thread|status|env|ioctl-tiocsti> [arg]");
            std::process::exit(2);
        }
    }
}
