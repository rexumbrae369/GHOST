# RFC-0002: WASM tool ABI v2

- Status: in review
- Author: Pruthviraj Sabale
- Created: 2026-12-19
- Discussion: #312
- Supersedes: the v1 ABI in `crates/ghost-sandbox/wit/ghost-tool.wit`

## Summary

Add a typed manifest and a structured error to the WASM tool ABI, keeping the empty-linker rule.
v1 tools keep working unchanged.

## Motivation

v1 is one export: `run: func(input: string) -> result<string, string>`. That's enough to run a tool,
and not enough to describe one. The core has to learn a tool's name, argument schema and risk from
a side channel (the file stem and a sidecar convention that doesn't exist yet), so `ghost tools`
shows `wasm.run` as one opaque tool instead of one entry per module, and the planner can't validate
arguments against a schema before the call. Errors are free-form strings, so the executor can't
tell "bad input" from "tool bug" from "ran out of fuel", which matters for retry decisions.

## Design

```wit
package ghost:tool@2.0.0;

interface types {
  record manifest {
    name: string,
    description: string,
    input-schema: string,   // JSON Schema, as text
    risk: risk,
  }
  enum risk { low, medium, high }
  variant failure {
    invalid-input(string),
    tool-error(string),
  }
}

world tool {
  use types.{manifest, failure};
  export describe: func() -> manifest;
  export run: func(input: string) -> result<string, failure>;
}
```

The host calls `describe` once at load. It registers one tool per module under `wasm.<name>`,
with the schema in the plan validator and the declared risk used by policy. Policy can still raise a
module's risk; nothing can lower it below what the component declares.

Fuel exhaustion, deadline and memory traps stay host-side errors and are never reported through
`failure`: a component can't claim it ran out of fuel, and can't hide that it did.

**Compatibility.** The host detects the world by its exports. A component with only `run` is loaded
as v1 under the single `wasm.run` tool; a component that exports `describe` is v2. Both are supported
for two minor releases after v2 ships.

## Security considerations

`describe` runs untrusted code at load time, so it runs under the same fuel, deadline and memory
limits as `run`, with a smaller budget. The schema string is parsed by the same validator as plan
JSON and is subject to the same size cap. The linker stays empty: v2 adds exports, never imports.
The test that must keep failing if this is broken is
`a_component_that_imports_wasi_filesystem_does_not_instantiate` in `crates/ghost-sandbox/tests/wasm.rs`.

## Alternatives

**A JSON manifest next to the module.** No ABI change, but the manifest can drift from the code, and
a swapped `.wasm` file keeps its old declared risk.

**Custom section in the module.** Keeps the manifest inside the file; the component toolchains
don't expose custom sections consistently.

**Streaming results.** Useful for long outputs; deferred, because one string result keeps the audit
record simple.

## Rollout

Behind the `wasm-abi-v2` cargo feature for one release, then on by default. Roll back by loading the
same modules as v1; `describe` is ignored if the feature is off.

## Open questions

- Should `input-schema` be a record type from WIT instead of JSON text? It's more idiomatic and
  loses JSON Schema features the planner already uses.
- Do we want a `version` field in the manifest so policy can pin a module version?
