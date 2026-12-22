#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(feature = "wasm")]

//! WASM tool tests. Components are written as WAT so the tests need no toolchain beyond cargo.
//! They share one shape: `run: func(input: string) -> result<string, string>` with no imports.

use std::sync::Arc;
use std::time::Duration;

use ghost_core::tool::{Tool, ToolContext};
use ghost_core::{MemoryWorkspace, Risk, SandboxTier};
use ghost_sandbox::tools::WasmRun;
use ghost_sandbox::wasm::{WasmError, WasmHost, WasmLimits};
use serde_json::json;

/// Component with an optional import block and a core `run` body.
/// `body` has `$ptr` and `$len` (the input string) in scope and must return the address of a
/// 12-byte result record: u8 discriminant at +0, then ptr and len at +4 and +8.
fn component(imports: &str, extra_core: &str, body: &str) -> String {
    format!(
        r#"(component
  {imports}
  (core module $m
    (memory (export "memory") 1)
    (global $bump (mut i32) (i32.const 1024))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32)
      (local $p i32)
      (local.set $p (global.get $bump))
      (global.set $bump (i32.add (global.get $bump) (local.get 3)))
      (local.get $p))
    {extra_core}
    (func (export "run") (param $ptr i32) (param $len i32) (result i32)
      {body}))
  (core instance $i (instantiate $m))
  (func (export "run") (param "input" string) (result (result string (error string)))
    (canon lift (core func $i "run") (memory (core memory $i "memory")) (realloc (core func $i "realloc")))))"#
    )
}

const ECHO: &str = "(i32.store8 (i32.const 0) (i32.const 0)) (i32.store (i32.const 4) (local.get $ptr)) (i32.store (i32.const 8) (local.get $len)) (i32.const 0)";
const FAIL: &str = "(i32.store8 (i32.const 0) (i32.const 1)) (i32.store (i32.const 4) (local.get $ptr)) (i32.store (i32.const 8) (local.get $len)) (i32.const 0)";
const SPIN: &str = "(loop $l (br $l)) (i32.const 0)";
const TRAP: &str = "unreachable";
const HOG: &str =
    "(loop $l (if (i32.eq (memory.grow (i32.const 16)) (i32.const -1)) (then unreachable)) (br $l)) (i32.const 0)";

fn host(l: WasmLimits) -> Arc<WasmHost> {
    WasmHost::new(l).unwrap()
}

fn run_with(limits: WasmLimits, wat: &str, input: &str) -> Result<String, WasmError> {
    let h = host(limits);
    let m = h.compile(wat.as_bytes())?;
    h.run(&m, input)
}

fn run(wat: &str, input: &str) -> Result<String, WasmError> {
    run_with(WasmLimits::default(), wat, input)
}

#[test]
fn echo_component_round_trips_strings() {
    assert_eq!(run(&component("", "", ECHO), "hello").unwrap(), "hello");
    assert_eq!(run(&component("", "", ECHO), "héllo wörld ✓").unwrap(), "héllo wörld ✓");
    assert_eq!(run(&component("", "", ECHO), "").unwrap(), "");
}

#[test]
fn tool_errors_come_back_as_tool_errors() {
    match run(&component("", "", FAIL), "bad input") {
        Err(WasmError::Tool(m)) => assert_eq!(m, "bad input"),
        other => panic!("{other:?}"),
    }
}

// ---------- no fs, no net: the world has no imports ----------

#[test]
fn a_component_that_imports_wasi_filesystem_does_not_instantiate() {
    let wat = component(
        r#"(import "wasi:filesystem/types@0.2.0" (instance (export "open-at" (func (param "path" string) (result string)))))"#,
        "",
        ECHO,
    );
    match run(&wat, "x") {
        Err(WasmError::ForbiddenImport(m)) => assert!(m.contains("wasi:filesystem"), "{m}"),
        other => panic!("expected ForbiddenImport, got {other:?}"),
    }
}

#[test]
fn a_component_that_imports_wasi_sockets_does_not_instantiate() {
    let wat = component(
        r#"(import "wasi:sockets/tcp@0.2.0" (instance (export "connect" (func (param "addr" string) (result string)))))"#,
        "",
        ECHO,
    );
    assert!(matches!(run(&wat, "x"), Err(WasmError::ForbiddenImport(m)) if m.contains("wasi:sockets")));
}

#[test]
fn a_component_that_imports_a_custom_host_function_does_not_instantiate() {
    let wat = component(r#"(import "read-file" (func (param "path" string) (result string)))"#, "", ECHO);
    assert!(matches!(run(&wat, "x"), Err(WasmError::ForbiddenImport(_))));
}

/// An import whose type has no items can't carry a capability, so wasmtime links it without
/// asking the host for anything. This pins that behavior: if it ever changes, revisit the tests above.
#[test]
fn an_empty_instance_import_is_inert() {
    let wat = component(r#"(import "wasi:sockets/tcp@0.2.0" (instance))"#, "", ECHO);
    assert_eq!(run(&wat, "x").unwrap(), "x");
}

#[test]
fn the_same_component_without_imports_runs() {
    // Control for the three tests above: the only difference is the import.
    assert!(run(&component("", "", ECHO), "x").is_ok());
}

// ---------- resource limits ----------

#[test]
fn infinite_loop_runs_out_of_fuel() {
    let limits = WasmLimits { fuel: 1_000_000, deadline: Duration::from_secs(30), ..WasmLimits::default() };
    assert!(matches!(run_with(limits, &component("", "", SPIN), ""), Err(WasmError::OutOfFuel)));
}

#[test]
fn infinite_loop_hits_the_wall_clock_deadline_when_fuel_is_plentiful() {
    let limits = WasmLimits { fuel: u64::MAX / 2, deadline: Duration::from_millis(200), ..WasmLimits::default() };
    let t = std::time::Instant::now();
    let r = run_with(limits, &component("", "", SPIN), "");
    assert!(matches!(r, Err(WasmError::Deadline(_))), "{r:?}");
    assert!(t.elapsed() < Duration::from_secs(5), "took {:?}", t.elapsed());
}

#[test]
fn memory_growth_past_the_limit_is_denied() {
    let limits = WasmLimits { memory_bytes: 4 << 20, ..WasmLimits::default() };
    let r = run_with(limits, &component("", "", HOG), "");
    assert!(matches!(r, Err(WasmError::Memory)), "{r:?}");
}

#[test]
fn traps_are_reported_not_propagated_as_panics() {
    assert!(matches!(run(&component("", "", TRAP), ""), Err(WasmError::Trap(_))));
}

#[test]
fn oversized_input_is_refused_before_the_guest_sees_it() {
    let limits = WasmLimits { max_input_bytes: 8, ..WasmLimits::default() };
    assert!(matches!(
        run_with(limits, &component("", "", ECHO), "123456789"),
        Err(WasmError::InputTooLarge { size: 9, limit: 8 })
    ));
}

#[test]
fn oversized_output_is_refused() {
    let limits = WasmLimits { max_output_bytes: 4, ..WasmLimits::default() };
    assert!(matches!(
        run_with(limits, &component("", "", ECHO), "12345"),
        Err(WasmError::OutputTooLarge { size: 5, limit: 4 })
    ));
}

#[test]
fn a_component_with_the_wrong_export_shape_is_rejected() {
    let wat = r#"(component
      (core module $m (func (export "run") (result i32) (i32.const 0)))
      (core instance $i (instantiate $m))
      (func (export "run") (result u32) (canon lift (core func $i "run"))))"#;
    assert!(matches!(run(wat, "x"), Err(WasmError::BadExport(_))));
}

#[test]
fn each_call_gets_fresh_state() {
    // The echo module bumps its allocator on every call. If state leaked between calls the
    // bump pointer would walk past the single page after enough calls.
    let h = host(WasmLimits::default());
    let m = h.compile(component("", "", ECHO).as_bytes()).unwrap();
    for i in 0..2000 {
        assert_eq!(h.run(&m, &format!("call {i}")).unwrap(), format!("call {i}"));
    }
}

// ---------- as a Tool ----------

fn ctx() -> ToolContext {
    ToolContext { run_id: "r".into(), workspace: Arc::new(MemoryWorkspace::new()) }
}

#[tokio::test(flavor = "multi_thread")]
async fn wasm_run_tool_metadata_and_execution() {
    let mut t = WasmRun::new(host(WasmLimits::default()));
    t.register("echo", component("", "", ECHO).as_bytes()).unwrap();
    assert_eq!((t.name(), t.risk(), t.sandbox_tier()), ("wasm.run", Risk::Medium, SandboxTier::Wasm));

    let out = t.execute(&ctx(), json!({ "module": "echo", "input": "ping" })).await.unwrap();
    assert_eq!(out["output"], "ping");

    // The model picks a registered module by name. It can't supply code, and unknown names fail.
    assert!(t.execute(&ctx(), json!({ "module": "nope", "input": "" })).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn wasm_run_tool_maps_deadline_to_timeout() {
    let h = host(WasmLimits { fuel: u64::MAX / 2, deadline: Duration::from_millis(100), ..WasmLimits::default() });
    let mut t = WasmRun::new(h);
    t.register("spin", component("", "", SPIN).as_bytes()).unwrap();
    let err = t.execute(&ctx(), json!({ "module": "spin", "input": "" })).await.unwrap_err();
    assert!(matches!(err, ghost_core::error::ToolError::Timeout), "{err:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn wasm_run_tool_refuses_to_register_a_component_that_wont_compile() {
    let mut t = WasmRun::new(host(WasmLimits::default()));
    assert!(t.register("junk", b"not wasm").is_err());
}
