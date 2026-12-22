# Walkthrough

A tour of one run, a denied run, a tampered log and a server, using the mock provider so nothing
needs a model or a network. Every output below came from a real run of `ghost 0.4.2`; run ids and
paths will differ on your machine unless you pass `--seed`.

You need a `ghost` binary: `cargo install --path crates/ghost-cli`, or `cargo build` and use
`target/debug/ghost`. Add `ghost-sandbox-exec` and `ghost-sandbox-probe` next to it (a plain
`cargo build --workspace` puts all three in `target/debug`).

## Set up a home directory

```console
$ export GHOST_HOME=/tmp/ghost-demo/.ghost
$ ghost init
wrote    /tmp/ghost-demo/.ghost/ghost.toml
wrote    /tmp/ghost-demo/.ghost/policy.json
ready    /tmp/ghost-demo/.ghost
```

`init` writes the default config and the baseline policy. It's optional; without them `ghost`
uses the same defaults. Existing files are left alone unless you pass `--force`.

## Run a goal

```console
$ ghost run "create hello.txt with hello" --provider mock --seed 7
run     run_ff55df06a2cc83bc  create hello.txt with hello
plan    plan_c62a9a7d6b87  1 step(s), 1 attempt(s)
step    s1  workspace.write
        policy allow (allow-workspace-low)
        ok
result  succeeded
output  s1  {"bytes":5,"path":"hello.txt"}
```

The planner produced a one-step plan and validated it on the first attempt. The policy engine
matched `allow-workspace-low`, the tool ran, and `hello.txt` is in `$GHOST_HOME/workspace/`. With
`--seed 7` the run id is the same on every machine, which makes the examples below repeatable.

## Read the record

```console
$ ghost trace run_ff55
run run_ff55df06a2cc83bc  (audit chain verified)
  #0    +0ms      run_started       goal="create hello.txt with hello" seed=7
  #1    +2ms      plan_created      plan_c62a9a7d6b87 steps=1 attempts=1
  #2    +3ms      policy_decision   s1 workspace.write -> allow (allow-workspace-low)
  #3    +3ms      tool_call         s1 workspace.write {"contents":"hello","path":"hello.txt"}
  #4    +4ms      tool_result       s1 ok=true bytes=30 sha256=5163addc2f42…
  #5    +5ms      run_finished      succeeded
```

`trace` verifies the hash chain before it prints anything and takes any unambiguous prefix of a
run id. The `tool_call` record is written before the tool runs; if that write fails, the tool
doesn't run.

## Deny a tool

Add a rule at the top of `policy.json`:

```json
{ "id": "no-writes", "tool": "workspace.write", "effect": "deny", "max_risk": "high", "reason": "read-only trial" }
```

```console
$ ghost run "create b.txt with b" --provider mock --seed 4
run     run_b5e3f79d2673d3a5  create b.txt with b
plan    plan_f9ebb85c175c  1 step(s), 1 attempt(s)
step    s1  workspace.write
        policy deny (no-writes)
result  denied at s1 by no-writes: read-only trial
$ echo $?
1
```

The first matching rule wins, and the denial names the rule and the reason. Exit status 1 means
the thing you asked for didn't happen; 2 means the command line or config was wrong.

## Tamper with the log

Change one word in the third record and verify:

```console
$ sed -i '3s/workspace\.write/workspace.read/' $GHOST_HOME/audit.jsonl
$ ghost audit verify
TAMPERED or unreadable: audit log tampered at seq 2: record hash does not match contents
$ ghost trace run_
ghost: /tmp/ghost-demo/.ghost/audit.jsonl: audit log tampered at seq 2: record hash does not match contents
```

`audit verify` exits 1 and `trace` refuses to print a log it can't vouch for. Restore the file and
it verifies again:

```console
$ ghost audit verify
ok: 10 records, head <64 hex characters>
```

The head hash is what you'd record elsewhere to detect truncation.

## Check the sandbox on this machine

```console
$ ghost doctor
ok   landlock                     ABI 7
ok   landlock net rules           ABI 4+ (Linux 6.7+) is needed for connect-port allowlists
ok   ghost-sandbox-exec           /usr/local/bin/ghost-sandbox-exec
ok   fs read outside allowlist    blocked (errno 13)
ok   fs write outside allowlist   blocked (errno 13)
ok   net connect                  blocked (errno 1)
ok   fork                         blocked (errno 1)
ok   ptrace                       blocked (errno 1)
ok   threads still work           works
```

Each probe runs inside the same profile a native tool gets and tries one thing it shouldn't be
able to do. On a kernel without Landlock the first lines say so and `doctor` exits 1.

## Serve and connect

```console
$ ghost serve --metrics-addr 127.0.0.1:9464 &
$ ghost run "calc 6*7" --provider mock --connect $GHOST_HOME/run/ghost.sock
run     run_d4ebe3f1bf56a67d  calc 6*7
plan    plan_61e2bc22c5c8  1 step(s), 1 attempt(s)
step    s1  calc
        policy allow (allow-calc)
        ok
result  succeeded
$ ghost approvals --connect $GHOST_HOME/run/ghost.sock
no approvals pending
$ curl -s 127.0.0.1:9464/metrics | grep -E '^ghost_(runs|tool_calls)_total'
ghost_runs_total{status="succeeded"} 1
ghost_tool_calls_total{outcome="ok",tool="calc"} 1
```

The server logs JSON to stderr, runs the escape probes once after it starts listening, and stops
cleanly on SIGINT or SIGTERM. A step that needs a human shows up in `ghost approvals`; resolve it
with `ghost approve <run-id> <step-id>` or `--reject`.

## Next

- [architecture.md](architecture.md) for how the pieces fit.
- [tools.md](tools.md) to enable `shell` or add a WASM tool.
- [operations.md](operations.md) to deploy it.
