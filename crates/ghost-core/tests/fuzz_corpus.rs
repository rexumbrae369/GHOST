#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Replays the fuzz seed inputs (fuzz/seeds; the fuzzer's own working corpus in fuzz/corpus is gitignored) through the same code the fuzz targets exercise, so the seeds
//! run in plain `cargo test` too. Fuzzing itself needs nightly: `cargo +nightly fuzz run <target>`.

use std::path::Path;
use std::sync::Arc;

use ghost_core::audit::{verify_records, AuditRecord};
use ghost_core::planner::SchemaPlanner;
use ghost_core::policy::{AuthRequest, PolicyEngine, RulePolicy};
use ghost_core::types::{Decision, Privacy, Risk};
use ghost_core::workspace::normalize_rel;
use ghost_core::{MockProvider, ToolRegistry};

fn seeds(target: &str) -> Vec<(String, Vec<u8>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fuzz/seeds").join(target);
    let mut out: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| {
            let p = e.unwrap().path();
            (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap())
        })
        .collect();
    out.sort();
    assert!(!out.is_empty(), "no seeds for {target}");
    out
}

#[test]
fn planner_json_seeds() {
    let p = SchemaPlanner::new(Arc::new(MockProvider::heuristic()), Arc::new(ToolRegistry::with_builtin())).unwrap();
    for (name, data) in seeds("planner_json") {
        let ok = std::str::from_utf8(&data).ok().and_then(|t| p.validate_text(t).ok());
        let expect_ok = name == "valid.json" || name == "fenced.txt";
        assert_eq!(ok.is_some(), expect_ok, "{name}");
        if let Some(plan) = ok {
            assert_eq!(plan.steps.len(), 1);
        }
    }
}

#[test]
fn policy_json_seeds() {
    for (name, data) in seeds("policy_json") {
        let Some(policy) = std::str::from_utf8(&data).ok().and_then(|t| RulePolicy::from_json(t).ok()) else {
            assert!(matches!(name.as_str(), "unknown_field.json" | "bad_effect.json"), "{name} should parse");
            continue;
        };
        for tool in ["workspace.read", "shell", "wasm.run", ""] {
            for risk in [Risk::Low, Risk::Medium, Risk::High] {
                let args = serde_json::Value::Null;
                let d = policy.authorize(&AuthRequest { tool, risk, privacy: Privacy::Public, args: &args });
                if risk == Risk::High {
                    assert!(!matches!(d, Decision::Allow { .. }), "{name}/{tool}");
                }
            }
        }
    }
}

#[test]
fn calc_seeds_never_panic_and_only_return_finite() {
    for (_, data) in seeds("calc_expr") {
        if let Some(v) = std::str::from_utf8(&data).ok().and_then(|s| ghost_core::calc::eval(s).ok()) {
            assert!(v.is_finite());
        }
    }
}

#[test]
fn workspace_path_seeds_never_normalize_to_traversal() {
    for (name, data) in seeds("workspace_path") {
        let Ok(s) = std::str::from_utf8(&data) else { continue };
        if let Ok(parts) = normalize_rel(s) {
            assert!(parts.iter().all(|p| p != ".." && p != "." && !p.is_empty()), "{name}: {parts:?}");
        }
    }
}

#[test]
fn audit_file_seeds() {
    for (name, data) in seeds("audit_file") {
        let text = std::str::from_utf8(&data).unwrap();
        let parsed: Result<Vec<AuditRecord>, _> = text.lines().map(serde_json::from_str).collect();
        match (name.as_str(), parsed) {
            ("valid_chain.jsonl", Ok(r)) => assert_eq!(verify_records(&r).unwrap().records, 2),
            ("tampered.jsonl", Ok(r)) => assert!(verify_records(&r).is_err()),
            ("garbage.jsonl", Err(_)) => {}
            (n, other) => panic!("{n}: unexpected {other:?}"),
        }
    }
}
