# Sandbox layer unsupported

`ghost doctor` shows a layer as unavailable, or a native tool fails with exit status 125 and a
message beginning `Landlock isn't enforced` or `NetPolicy::ConnectPorts needs Landlock ABI 4`.

## Check

```sh
uname -r
ghost doctor
cat /sys/kernel/security/lsm
```

`landlock` must appear in the LSM list. Filesystem rules need Linux 5.13 or later; network rules
need 6.7 or later (Landlock ABI 4).

## Fix

- **Kernel too old:** upgrade the node image. This is the fix; there's no setting that downgrades the
  sandbox.
- **Landlock built but not enabled:** add `landlock` to the `lsm=` kernel parameter and reboot.
- **Container runtime blocks the syscalls:** the default seccomp profile of your runtime must allow
  `landlock_create_ruleset`, `landlock_add_rule`, `landlock_restrict_self`, `seccomp` and `prctl`. Check
  the runtime's version notes. On Kubernetes, keep `seccompProfile: RuntimeDefault` unless you ship
  your own profile that allows these.

## Interim

Leave the `shell` tool disabled (the default). Workspace tools, `calc` and WASM tools don't depend
on Landlock or the seccomp helper.
