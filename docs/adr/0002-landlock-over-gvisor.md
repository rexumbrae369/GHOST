# ADR-0002: Landlock and seccomp over gVisor for native tools

Status: accepted, 2026-12-19

## Context

Native tools (today, `shell`) run code the model chose. We need file and network confinement per
call, with startup cost low enough that a plan of 10 steps doesn't spend seconds on isolation. The
confinement must work without root and inside an unprivileged container.

## Decision

A small helper, `ghost-sandbox-exec`, applies `no_new_privs`, rlimits, a Landlock ruleset
(filesystem, plus TCP connect and bind rules on ABI 4 and later) and a seccomp allowlist, then
`exec`s the tool. All of it is unprivileged and per process. Building the seccomp filter takes about
16 µs on the test VM, so the isolation cost per call is dominated by `exec` itself.

If a required layer is missing, the helper exits with status 125 and the tool doesn't run. `ghost
doctor` runs the escape probes against the host kernel so an operator learns that before the first
plan.

## Alternatives rejected

**gVisor (runsc).** A stronger boundary, because the tool talks to a user-space kernel instead of
the host's. It also needs a separate runtime (`runsc`) provided by the node, so it can't be
shipped inside our own container image, and it adds startup and syscall overhead to every step.
For a tool allowlist of a few audited programs, the syscall surface we expose is small enough to
reason about directly.

**Firecracker or another microVM per call.** Strongest isolation, wrong cost profile: a boot on the order
of 100 ms per call and a hypervisor dependency.

**Namespaces and cgroups by hand.** Needs `CAP_SYS_ADMIN` or user namespaces, which many
hardened clusters disable.

## Consequences

The boundary is the host kernel, so a kernel bug is a sandbox escape. Network rules need Linux 6.7
(Landlock ABI 4); on older kernels a profile that asks for a port allowlist is refused rather than
downgraded. Anything needing a stronger boundary should be a WASM tool (ADR-0003), where the host
surface is empty.
