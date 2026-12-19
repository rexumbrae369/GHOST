# ADR 0002: Landlock plus seccomp over gVisor

Status: accepted, 2025-11-06.

Native tools receive Landlock filesystem rules, a seccomp allowlist, rlimits, and `no_new_privs`. The launcher fails when the requested Linux controls are unavailable.

We rejected gVisor because it adds a separate runtime and operational boundary for short-lived local tool calls. It also changes syscall behavior in ways that obscure tool failures. Landlock is narrower: it cannot replace container isolation for untrusted workloads. Kubernetes remains the outer tenancy boundary; the native sandbox constrains a tool inside its assigned workspace.
