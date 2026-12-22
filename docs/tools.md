# Tools

Every tool declares a name, a JSON Schema for its arguments, a risk level, and a sandbox tier.
Policy decisions use the risk level; the tier says where the code runs.

| Tool | Risk | Tier | Default policy | What it does |
|---|---|---|---|---|
| `workspace.read` | low | jail | allow | Read a file under the workspace |
| `workspace.write` | low | jail | allow | Write a file under the workspace |
| `workspace.list` | low | jail | allow | List a directory under the workspace |
| `calc` | low | pure | allow | Evaluate an arithmetic expression; no I/O |
| `wasm.run` | medium | wasm | require approval | Call a WASM component by module name |
| `shell` | high | native | denied (disabled) | Run an allowlisted program under Landlock and seccomp |
| `http.fetch` | medium | gateway | not registered | Domain-allowlisted HTTP GET; tracked in #352 |

`ghost tools` prints this table for your install, including the verdict your policy would give.

## Workspace tools

Paths are relative to the workspace directory and resolved through a jail: absolute paths, `..`
components, and symlinks that resolve outside (dangling ones too) are rejected. The check is
lexical plus a symlink walk, so it has a small window between check and open; see
[security.md](security.md#layers). Property tests and a fuzz target cover the jail.

## calc

Floating-point arithmetic with `+ - * / %`, parentheses and unary minus. It's a hand-written
recursive-descent parser with bounded input and a nesting limit of 64; nothing is `eval`ed.

## shell

Off by default. Enabling it takes three separate steps, and approval is still required per call:

```toml
# ghost.toml
[shell]
enabled = true
allow = ["/usr/bin/wc", "/usr/bin/sort"]   # absolute paths only
write_paths = ["/var/lib/ghost/workspace/out"]
```

```json
{ "id": "allow-shell", "tool": "shell", "effect": "allow", "max_risk": "high" }
```

The `allow` effect on a high-risk tool is downgraded to `require_approval`, so the rule above
results in a prompt for every call. The model picks a program by file name; the core maps it to
the absolute path from `allow`. A name that isn't in the list is an error.

Each call runs through `ghost-sandbox-exec` with no network, no process creation beyond the one
`exec`, and write access only to `write_paths`.

## wasm.run

Modules are `*.wasm` components in `<home>/wasm/`; the file stem is the module name. A component
exports `run: func(input: string) -> result<string, string>` and imports nothing. Build one with any
toolchain that targets the component model; `crates/ghost-sandbox/wit/ghost-tool.wit` is the contract.
Limits default to 500 million fuel units, a 5 s deadline, 64 MiB of memory, and 1 MiB each for input and output.

## Adding a tool

Implement the `Tool` trait, register it in `ToolRegistry`, and add a policy rule for it. A tool
without a matching rule is denied. Anything that touches the host belongs behind the native sandbox
or in WASM, not in the core process.
