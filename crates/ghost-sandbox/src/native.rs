//! Native-tool sandbox: no-new-privs, rlimits, Landlock (fs + net), seccomp allowlist.
//!
//! The restrictions are applied by a short-lived helper (`ghost-sandbox-exec`) that then
//! `exec`s the tool. Applying them in a `pre_exec` hook would run allocator-using code
//! between `fork` and `exec` in a multithreaded parent, which isn't safe.
//!
//! Order inside the helper: no-new-privs, rlimits, Landlock, seccomp, exec. Seccomp goes
//! last because the earlier steps need syscalls the filter doesn't allow.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Command;

use landlock::{
    Access, AccessFs, AccessNet, NetPort, PathBeneath, PathFd, PathFdError, Ruleset, RulesetAttr, RulesetCreatedAttr,
    RulesetStatus, ABI,
};
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter, SeccompRule, TargetArch,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    #[error("landlock: {0}")]
    Landlock(String),
    #[error("seccomp: {0}")]
    Seccomp(String),
    #[error("{call} failed: {source}")]
    Os { call: &'static str, source: std::io::Error },
    #[error("unsupported on this host: {0}")]
    Unsupported(String),
    #[error("invalid profile: {0}")]
    Profile(String),
}

fn os_err(call: &'static str) -> SandboxError {
    SandboxError::Os { call, source: std::io::Error::last_os_error() }
}

/// Outbound/inbound network access for the tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", content = "ports", rename_all = "snake_case")]
pub enum NetPolicy {
    /// No sockets at all. Seccomp refuses `socket(2)`; Landlock refuses TCP connect and bind.
    #[default]
    None,
    /// TCP connect to these ports only (Landlock ABI 4+, kernel 6.7+). Seccomp allows IP sockets.
    ConnectPorts(Vec<u16>),
    /// Unrestricted IP networking. Avoid; exists for operator-approved tools.
    Any,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rlimits {
    pub cpu_secs: Option<u64>,
    pub address_space_bytes: Option<u64>,
    pub open_files: Option<u64>,
    pub file_size_bytes: Option<u64>,
    /// Root bypasses `RLIMIT_NPROC`; the seccomp fork ban is the control that holds.
    pub processes: Option<u64>,
}

impl Default for Rlimits {
    fn default() -> Self {
        Self {
            cpu_secs: Some(10),
            address_space_bytes: Some(1 << 30),
            open_files: Some(64),
            file_size_bytes: Some(16 << 20),
            processes: Some(64),
        }
    }
}

/// Which layers to apply. All on in production. Tests turn single layers off so each one
/// can be shown to hold by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layers {
    pub landlock: bool,
    pub seccomp: bool,
    pub rlimits: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Self { landlock: true, seccomp: true, rlimits: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeProfile {
    /// Readable and executable. Missing paths are skipped (less access, never more).
    pub read_paths: Vec<PathBuf>,
    /// Readable, writable, not executable.
    pub write_paths: Vec<PathBuf>,
    pub net: NetPolicy,
    /// Permit `fork`, `vfork` and process-creating `clone`. Threads are always allowed.
    pub allow_fork: bool,
    pub rlimits: Rlimits,
    pub layers: Layers,
    /// Refuse to run when Landlock isn't enforced. Leave this on.
    pub require_landlock: bool,
    /// The only environment variables the tool sees.
    pub env: BTreeMap<String, String>,
}

impl Default for NativeProfile {
    fn default() -> Self {
        Self {
            read_paths: system_read_paths(),
            write_paths: Vec::new(),
            net: NetPolicy::None,
            allow_fork: false,
            rlimits: Rlimits::default(),
            layers: Layers::default(),
            require_landlock: true,
            env: BTreeMap::new(),
        }
    }
}

/// Enough of the filesystem for dynamically linked programs to start.
#[must_use]
pub fn system_read_paths() -> Vec<PathBuf> {
    ["/usr", "/lib", "/lib64", "/bin", "/sbin", "/etc/ld.so.cache", "/etc/ld.so.conf", "/etc/ld.so.conf.d"]
        .iter()
        .map(PathBuf::from)
        .collect()
}

/// Landlock ABI version the running kernel reports, or `None` when Landlock is unavailable.
#[must_use]
pub fn landlock_abi_version() -> Option<u32> {
    // SAFETY: landlock_create_ruleset(NULL, 0, LANDLOCK_CREATE_RULESET_VERSION) only reads its arguments.
    let v = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, std::ptr::null::<libc::c_void>(), 0usize, 1u32) };
    u32::try_from(v).ok().filter(|v| *v > 0)
}

/// Applies every enabled layer to the current process. Irreversible.
pub fn apply(profile: &NativeProfile) -> Result<(), SandboxError> {
    set_no_new_privs()?;
    if profile.layers.rlimits {
        apply_rlimits(&profile.rlimits)?;
    }
    if profile.layers.landlock {
        apply_landlock(profile)?;
    }
    close_inherited_fds();
    if profile.layers.seccomp {
        apply_seccomp(profile)?;
    }
    Ok(())
}

fn set_no_new_privs() -> Result<(), SandboxError> {
    // SAFETY: prctl with PR_SET_NO_NEW_PRIVS takes plain integers.
    let r = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
    if r == 0 {
        Ok(())
    } else {
        Err(os_err("prctl(PR_SET_NO_NEW_PRIVS)"))
    }
}

fn set_limit(resource: libc::__rlimit_resource_t, value: u64, name: &'static str) -> Result<(), SandboxError> {
    let lim = libc::rlimit { rlim_cur: value, rlim_max: value };
    // SAFETY: `lim` is a valid, initialized rlimit that outlives the call.
    if unsafe { libc::setrlimit(resource, &raw const lim) } == 0 {
        Ok(())
    } else {
        Err(os_err(name))
    }
}

fn apply_rlimits(r: &Rlimits) -> Result<(), SandboxError> {
    set_limit(libc::RLIMIT_CORE, 0, "setrlimit(CORE)")?;
    if let Some(v) = r.cpu_secs {
        set_limit(libc::RLIMIT_CPU, v, "setrlimit(CPU)")?;
    }
    if let Some(v) = r.address_space_bytes {
        set_limit(libc::RLIMIT_AS, v, "setrlimit(AS)")?;
    }
    if let Some(v) = r.open_files {
        set_limit(libc::RLIMIT_NOFILE, v, "setrlimit(NOFILE)")?;
    }
    if let Some(v) = r.file_size_bytes {
        set_limit(libc::RLIMIT_FSIZE, v, "setrlimit(FSIZE)")?;
    }
    if let Some(v) = r.processes {
        set_limit(libc::RLIMIT_NPROC, v, "setrlimit(NPROC)")?;
    }
    Ok(())
}

fn close_inherited_fds() {
    // Best effort: close_range needs Linux 5.9. CLOEXEC covers most of what this would catch.
    // SAFETY: close_range on [3, MAX] only closes descriptors this process owns.
    unsafe {
        libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32);
    }
}

fn ll<E: std::fmt::Display>(e: E) -> SandboxError {
    SandboxError::Landlock(e.to_string())
}

fn apply_landlock(profile: &NativeProfile) -> Result<(), SandboxError> {
    // Per-port rules exist only in Landlock ABI 4+ (kernel 6.7). On anything older the net rules
    // would be dropped silently while seccomp still allows IP sockets, which is open TCP. Refuse.
    if matches!(profile.net, NetPolicy::ConnectPorts(_)) && landlock_abi_version().is_none_or(|v| v < 4) {
        return Err(SandboxError::Unsupported(
            "NetPolicy::ConnectPorts needs Landlock ABI 4 (Linux 6.7+); use NetPolicy::None or upgrade the kernel"
                .into(),
        ));
    }
    let abi = ABI::V6;
    let handle_net = !matches!(profile.net, NetPolicy::Any);

    let mut builder = Ruleset::default().handle_access(AccessFs::from_all(abi)).map_err(ll)?;
    if handle_net {
        builder = builder.handle_access(AccessNet::from_all(abi)).map_err(ll)?;
    }
    let mut rules = builder.create().map_err(ll)?;

    let write_access = AccessFs::from_all(abi) & !AccessFs::Execute;
    for p in &profile.read_paths {
        match PathFd::new(p) {
            Ok(fd) => rules = rules.add_rule(PathBeneath::new(fd, AccessFs::from_read(abi))).map_err(ll)?,
            Err(PathFdError::OpenCall { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(ll(e)),
        }
    }
    for p in &profile.write_paths {
        let fd = PathFd::new(p).map_err(ll)?;
        rules = rules.add_rule(PathBeneath::new(fd, write_access)).map_err(ll)?;
    }
    if let NetPolicy::ConnectPorts(ports) = &profile.net {
        for port in ports {
            rules = rules.add_rule(NetPort::new(*port, AccessNet::ConnectTcp)).map_err(ll)?;
        }
    }

    let status = rules.restrict_self().map_err(ll)?;
    if profile.require_landlock && status.ruleset == RulesetStatus::NotEnforced {
        return Err(SandboxError::Unsupported(
            "Landlock isn't enforced by this kernel (needs 5.13+ with CONFIG_SECURITY_LANDLOCK and lsm=landlock)"
                .into(),
        ));
    }
    Ok(())
}

// Syscalls a dynamically linked program needs to start, do file I/O, allocate, use threads
// and exit. Anything not listed returns EPERM. Ordered roughly by subsystem.
macro_rules! sys {
    ($($n:ident),* $(,)?) => { &[$(libc::$n),*] };
}

const COMMON: &[i64] = sys![
    SYS_read,
    SYS_write,
    SYS_close,
    SYS_readv,
    SYS_writev,
    SYS_pread64,
    SYS_pwrite64,
    SYS_preadv,
    SYS_pwritev,
    SYS_lseek,
    SYS_fstat,
    SYS_newfstatat,
    SYS_statx,
    SYS_statfs,
    SYS_fstatfs,
    SYS_openat,
    SYS_readlinkat,
    SYS_faccessat,
    SYS_faccessat2,
    SYS_getdents64,
    SYS_getcwd,
    SYS_chdir,
    SYS_fchdir,
    SYS_mkdirat,
    SYS_unlinkat,
    SYS_renameat,
    SYS_renameat2,
    SYS_fchmod,
    SYS_fchmodat,
    SYS_ftruncate,
    SYS_fsync,
    SYS_fdatasync,
    SYS_flock,
    SYS_fallocate,
    SYS_utimensat,
    SYS_umask,
    SYS_copy_file_range,
    SYS_sendfile,
    SYS_dup,
    SYS_dup3,
    SYS_fcntl,
    SYS_pipe2,
    SYS_close_range,
    SYS_mmap,
    SYS_munmap,
    SYS_mprotect,
    SYS_mremap,
    SYS_madvise,
    SYS_msync,
    SYS_brk,
    SYS_rt_sigaction,
    SYS_rt_sigprocmask,
    SYS_rt_sigreturn,
    SYS_sigaltstack,
    SYS_tgkill,
    SYS_futex,
    SYS_set_tid_address,
    SYS_set_robust_list,
    SYS_rseq,
    SYS_sched_yield,
    SYS_sched_getaffinity,
    SYS_getcpu,
    SYS_membarrier,
    SYS_prctl,
    // Needed so the second (clone3 -> ENOSYS) filter can be installed after the main one. With
    // no-new-privs set, further filters can only restrict the process, never loosen it.
    SYS_seccomp,
    SYS_clock_gettime,
    SYS_clock_getres,
    SYS_clock_nanosleep,
    SYS_nanosleep,
    SYS_gettimeofday,
    SYS_getpid,
    SYS_getppid,
    SYS_gettid,
    SYS_getuid,
    SYS_geteuid,
    SYS_getgid,
    SYS_getegid,
    SYS_getgroups,
    SYS_getrandom,
    SYS_uname,
    SYS_sysinfo,
    SYS_getrusage,
    SYS_prlimit64,
    SYS_getrlimit,
    SYS_epoll_create1,
    SYS_epoll_ctl,
    SYS_epoll_pwait,
    SYS_eventfd2,
    SYS_ppoll,
    SYS_pselect6,
    SYS_execve,
    SYS_execveat,
    SYS_exit,
    SYS_exit_group,
];

#[cfg(target_arch = "x86_64")]
const LEGACY: &[i64] = sys![
    SYS_open,
    SYS_stat,
    SYS_lstat,
    SYS_access,
    SYS_pipe,
    SYS_dup2,
    SYS_poll,
    SYS_select,
    SYS_unlink,
    SYS_rmdir,
    SYS_mkdir,
    SYS_rename,
    SYS_readlink,
    SYS_getdents,
    SYS_arch_prctl,
    SYS_chmod,
    SYS_epoll_create,
    SYS_epoll_wait,
    SYS_getpgrp,
    SYS_time,
];
#[cfg(not(target_arch = "x86_64"))]
const LEGACY: &[i64] = &[];

const FORK_FAMILY: &[i64] = sys![SYS_clone3, SYS_wait4, SYS_waitid];
#[cfg(target_arch = "x86_64")]
const FORK_LEGACY: &[i64] = sys![SYS_fork, SYS_vfork];
#[cfg(not(target_arch = "x86_64"))]
const FORK_LEGACY: &[i64] = &[];

const NET_CALLS: &[i64] = sys![
    SYS_connect,
    SYS_bind,
    SYS_listen,
    SYS_accept,
    SYS_accept4,
    SYS_getsockname,
    SYS_getpeername,
    SYS_sendto,
    SYS_recvfrom,
    SYS_sendmsg,
    SYS_recvmsg,
    SYS_setsockopt,
    SYS_getsockopt,
    SYS_shutdown,
];

/// ioctl requests that are fine for a tool: terminal size/attrs, nonblocking, close-on-exec.
/// TIOCSTI and friends are not on the list.
const SAFE_IOCTLS: &[u64] = &[0x5401, 0x5413, 0x541B, 0x5421, 0x5450, 0x5451];

fn cond(arg: u8, len: SeccompCmpArgLen, op: SeccompCmpOp, v: u64) -> Result<SeccompCondition, SandboxError> {
    SeccompCondition::new(arg, len, op, v).map_err(|e| SandboxError::Seccomp(e.to_string()))
}

fn rule(conds: Vec<SeccompCondition>) -> Result<SeccompRule, SandboxError> {
    SeccompRule::new(conds).map_err(|e| SandboxError::Seccomp(e.to_string()))
}

fn arch() -> Result<TargetArch, SandboxError> {
    std::env::consts::ARCH
        .try_into()
        .map_err(|_| SandboxError::Unsupported(format!("seccomp: architecture {}", std::env::consts::ARCH)))
}

/// Builds the allowlist filter, plus a small second filter that makes `clone3` return ENOSYS
/// (so glibc falls back to `clone`, which we can inspect) when forking is not allowed.
pub fn build_filters(profile: &NativeProfile) -> Result<(BpfProgram, Option<BpfProgram>), SandboxError> {
    let mut rules: BTreeMap<i64, Vec<SeccompRule>> = BTreeMap::new();
    for nr in COMMON.iter().chain(LEGACY) {
        rules.insert(*nr, Vec::new());
    }

    let safe_ioctls = SAFE_IOCTLS
        .iter()
        .map(|c| rule(vec![cond(1, SeccompCmpArgLen::Dword, SeccompCmpOp::Eq, *c)?]))
        .collect::<Result<Vec<_>, _>>()?;
    rules.insert(libc::SYS_ioctl, safe_ioctls);

    let thread_flag = libc::CLONE_THREAD as u64;
    if profile.allow_fork {
        for nr in FORK_FAMILY.iter().chain(FORK_LEGACY) {
            rules.insert(*nr, Vec::new());
        }
        rules.insert(libc::SYS_clone, Vec::new());
    } else {
        // Threads only: clone must carry CLONE_THREAD. wait4/waitid aren't needed without children.
        rules.insert(
            libc::SYS_clone,
            vec![rule(vec![cond(0, SeccompCmpArgLen::Qword, SeccompCmpOp::MaskedEq(thread_flag), thread_flag)?])?],
        );
    }

    match &profile.net {
        NetPolicy::None => {}
        NetPolicy::ConnectPorts(_) | NetPolicy::Any => {
            let ip_sockets = [libc::AF_INET, libc::AF_INET6]
                .iter()
                .map(|d| rule(vec![cond(0, SeccompCmpArgLen::Dword, SeccompCmpOp::Eq, *d as u64)?]))
                .collect::<Result<Vec<_>, _>>()?;
            rules.insert(libc::SYS_socket, ip_sockets);
            for nr in NET_CALLS {
                rules.insert(*nr, Vec::new());
            }
        }
    }

    let a = arch()?;
    let main: BpfProgram = SeccompFilter::new(rules, SeccompAction::Errno(libc::EPERM as u32), SeccompAction::Allow, a)
        .map_err(|e| SandboxError::Seccomp(e.to_string()))?
        .try_into()
        .map_err(|e: seccompiler::BackendError| SandboxError::Seccomp(e.to_string()))?;

    let enosys = if profile.allow_fork {
        None
    } else {
        let mut r: BTreeMap<i64, Vec<SeccompRule>> = BTreeMap::new();
        r.insert(libc::SYS_clone3, Vec::new());
        let f: BpfProgram = SeccompFilter::new(r, SeccompAction::Allow, SeccompAction::Errno(libc::ENOSYS as u32), a)
            .map_err(|e| SandboxError::Seccomp(e.to_string()))?
            .try_into()
            .map_err(|e: seccompiler::BackendError| SandboxError::Seccomp(e.to_string()))?;
        Some(f)
    };
    Ok((main, enosys))
}

fn apply_seccomp(profile: &NativeProfile) -> Result<(), SandboxError> {
    let (main, enosys) = build_filters(profile)?;
    seccompiler::apply_filter(&main).map_err(|e| SandboxError::Seccomp(e.to_string()))?;
    if let Some(f) = enosys {
        // Applied second, so it's evaluated first and wins ties between errno actions.
        seccompiler::apply_filter(&f).map_err(|e| SandboxError::Seccomp(e.to_string()))?;
    }
    Ok(())
}

/// Locates `ghost-sandbox-exec`: `GHOST_SANDBOX_EXEC`, then next to the running binary, then PATH.
#[must_use]
pub fn helper_path() -> PathBuf {
    if let Some(p) = std::env::var_os("GHOST_SANDBOX_EXEC") {
        return PathBuf::from(p);
    }
    if let Ok(exe) = std::env::current_exe() {
        for dir in [exe.parent(), exe.parent().and_then(std::path::Path::parent)].into_iter().flatten() {
            let cand = dir.join("ghost-sandbox-exec");
            if cand.is_file() {
                return cand;
            }
        }
    }
    PathBuf::from("ghost-sandbox-exec")
}

/// Builds a command that runs `program` under `profile`. Spawn it with `std` or convert it
/// with `tokio::process::Command::from`.
pub fn sandboxed_command<I, S>(
    profile: &NativeProfile,
    program: impl AsRef<OsStr>,
    args: I,
) -> Result<Command, SandboxError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let json = serde_json::to_string(profile).map_err(|e| SandboxError::Profile(e.to_string()))?;
    let mut cmd = Command::new(helper_path());
    cmd.env_clear().arg(json).arg("--").arg(program).args(args);
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_compile_for_every_profile_shape() {
        for net in [NetPolicy::None, NetPolicy::ConnectPorts(vec![443]), NetPolicy::Any] {
            for allow_fork in [false, true] {
                let p = NativeProfile { net: net.clone(), allow_fork, ..NativeProfile::default() };
                let (main, enosys) = build_filters(&p).unwrap();
                assert!(!main.is_empty());
                assert_eq!(enosys.is_some(), !allow_fork);
            }
        }
    }

    #[test]
    fn profile_round_trips_through_json() {
        let p = NativeProfile { net: NetPolicy::ConnectPorts(vec![80, 443]), ..NativeProfile::default() };
        let s = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<NativeProfile>(&s).unwrap(), p);
    }

    #[test]
    fn dangerous_syscalls_are_not_on_the_allowlist() {
        for nr in [
            libc::SYS_ptrace,
            libc::SYS_mount,
            libc::SYS_bpf,
            libc::SYS_kexec_load,
            libc::SYS_init_module,
            libc::SYS_setns,
            libc::SYS_unshare,
            libc::SYS_process_vm_writev,
            libc::SYS_kill,
        ] {
            assert!(!COMMON.contains(&nr) && !LEGACY.contains(&nr), "syscall {nr} must not be allowlisted");
        }
    }
}
