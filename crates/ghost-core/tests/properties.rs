#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::OnceLock;

use ghost_core::audit::{verify_records, AuditEvent, AuditSink, MemoryAuditSink};
use ghost_core::calc;
use ghost_core::planner::extract_json;
use ghost_core::policy::{AuthRequest, Effect, PolicyEngine, Rule, RulePolicy};
use ghost_core::redact::redact_value;
use ghost_core::types::{Decision, Privacy, Risk};
use ghost_core::workspace::{normalize_rel, JailedWorkspace};
use proptest::prelude::*;
use serde_json::{json, Value};

// ---------- jail invariants ----------

struct JailFixture {
    _dir: tempfile::TempDir,
    ws: JailedWorkspace,
}

fn jail() -> &'static JailFixture {
    static J: OnceLock<JailFixture> = OnceLock::new();
    J.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(root.join("sub/deep")).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("secret"), "s").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&outside, root.join("evil")).unwrap();
            symlink(outside.join("secret"), root.join("evilfile")).unwrap();
            symlink(outside.join("missing"), root.join("dangling")).unwrap();
            symlink(root.join("sub"), root.join("inner")).unwrap();
            symlink("../outside", root.join("sub/up")).unwrap();
        }
        let ws = JailedWorkspace::new(&root).unwrap();
        JailFixture { _dir: dir, ws }
    })
}

fn path_strategy() -> impl Strategy<Value = String> {
    // Components that matter: traversal, dots, seeded symlinks, plain names, separators.
    let comp = prop_oneof![
        Just("..".to_owned()),
        Just(".".to_owned()),
        Just("evil".to_owned()),
        Just("evilfile".to_owned()),
        Just("dangling".to_owned()),
        Just("inner".to_owned()),
        Just("up".to_owned()),
        Just("sub".to_owned()),
        Just("deep".to_owned()),
        Just("secret".to_owned()),
        Just(String::new()),
        "[a-z]{1,4}",
    ];
    (any::<bool>(), proptest::collection::vec(comp, 0..8))
        .prop_map(|(abs, comps)| format!("{}{}", if abs { "/" } else { "" }, comps.join("/")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn accepted_relative_paths_never_contain_traversal(s in "\\PC{0,64}|[./\\\\a-z]{0,24}") {
        if let Ok(comps) = normalize_rel(&s) {
            for c in comps {
                prop_assert!(!c.is_empty() && c != "." && c != "..");
                prop_assert!(!c.contains('/') && !c.contains('\\') && !c.contains('\0'));
            }
        }
    }

    #[test]
    fn resolved_paths_never_leave_the_root(s in path_strategy()) {
        let j = jail();
        if let Ok(comps) = normalize_rel(&s) {
            if let Ok(p) = j.ws.resolve(&comps) {
                prop_assert!(p.starts_with(j.ws.root()), "{s:?} resolved to {p:?}");
            }
        }
    }
}

// ---------- policy ----------

fn risk() -> impl Strategy<Value = Risk> {
    prop_oneof![Just(Risk::Low), Just(Risk::Medium), Just(Risk::High)]
}

fn privacy() -> impl Strategy<Value = Privacy> {
    prop_oneof![Just(Privacy::Public), Just(Privacy::Sensitive), Just(Privacy::Secret)]
}

fn effect() -> impl Strategy<Value = Effect> {
    prop_oneof![Just(Effect::Allow), Just(Effect::RequireApproval), Just(Effect::Deny)]
}

fn tool_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("calc".to_owned()),
        Just("shell".to_owned()),
        Just("workspace.read".to_owned()),
        Just("workspace.write".to_owned()),
        Just("http.fetch".to_owned()),
        "[a-z]{1,6}(\\.[a-z]{1,6})?",
    ]
}

fn rule() -> impl Strategy<Value = Rule> {
    (
        "[a-z]{1,8}",
        prop_oneof![tool_name(), Just("workspace.*".to_owned()), Just("*.read".to_owned())],
        effect(),
        proptest::option::of(risk()),
        proptest::option::of(privacy()),
    )
        .prop_map(|(id, tool, effect, max_risk, privacy_at_most)| Rule {
            id,
            tool,
            effect,
            max_risk,
            privacy_at_most,
            reason: None,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn authorize_is_deterministic(rules in proptest::collection::vec(rule(), 0..8), tool in tool_name(), r in risk(), p in privacy()) {
        let policy = RulePolicy::new(rules);
        let args = json!({});
        let req = AuthRequest { tool: &tool, risk: r, privacy: p, args: &args };
        prop_assert_eq!(policy.authorize(&req), policy.authorize(&req));
    }

    #[test]
    fn no_rules_means_deny(tool in tool_name(), r in risk(), p in privacy()) {
        let args = json!({});
        let d = RulePolicy::default().authorize(&AuthRequest { tool: &tool, risk: r, privacy: p, args: &args });
        let denied_by_default = matches!(d, Decision::Deny { ref rule, .. } if rule == "default-deny");
        prop_assert!(denied_by_default);
    }

    #[test]
    fn high_risk_is_never_plain_allowed(rules in proptest::collection::vec(rule(), 0..8), tool in tool_name(), p in privacy()) {
        let args = json!({});
        let d = RulePolicy::new(rules).authorize(&AuthRequest { tool: &tool, risk: Risk::High, privacy: p, args: &args });
        let plain_allow = matches!(d, Decision::Allow { .. });
        prop_assert!(!plain_allow);
    }

    #[test]
    fn policy_json_roundtrips(rules in proptest::collection::vec(rule(), 0..6)) {
        let p = RulePolicy::new(rules);
        let s = serde_json::to_string(&p).unwrap();
        prop_assert_eq!(RulePolicy::from_json(&s).unwrap(), p);
    }
}

// ---------- parsers never panic ----------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(5000))]

    #[test]
    fn calc_never_panics_and_only_returns_finite(s in "[0-9a-z+\\-*/%(). \\t]{0,80}|\\PC{0,40}") {
        if let Ok(v) = calc::eval(&s) {
            prop_assert!(v.is_finite());
        }
    }

    #[test]
    fn extract_json_never_panics(s in "\\PC{0,200}|[`{}\\[\\]\",:a-z0-9 \\n]{0,120}") {
        let _ = extract_json(&s);
    }
}

// ---------- redaction ----------

proptest! {
    #[test]
    fn marked_secrets_never_survive_redaction(marker in "ZZ[0-9a-f]{12}", key in prop_oneof![
        Just("password"), Just("token"), Just("Authorization"), Just("x-api-key"), Just("db_password"), Just("env")
    ]) {
        let v = json!({ "a": { key: marker.clone() }, "b": [ { "c": { key: [marker.clone()] } } ], "ok": "fine" });
        let out = serde_json::to_string(&redact_value(&v)).unwrap();
        prop_assert!(!out.contains(&marker));
        prop_assert!(out.contains("fine"));
    }
}

// ---------- audit chain ----------

fn event(n: u8) -> AuditEvent {
    match n % 4 {
        0 => AuditEvent::RunStarted { run_id: format!("r{n}"), goal: format!("goal {n}"), seed: Some(u64::from(n)) },
        1 => AuditEvent::ToolCall {
            run_id: "r".into(),
            step_id: "s1".into(),
            tool: "calc".into(),
            args: json!({ "n": n }),
        },
        2 => AuditEvent::ApprovalResolved { run_id: "r".into(), step_id: "s1".into(), approved: n & 1 == 0 },
        _ => AuditEvent::RunFinished { run_id: "r".into(), status: "succeeded".into() },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn any_single_edit_breaks_the_chain(count in 2usize..20, target in any::<prop::sample::Index>(), mode in 0u8..4) {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let sink = MemoryAuditSink::with_fixed_clock(1);
        for i in 0..count {
            rt.block_on(sink.append(event(u8::try_from(i).unwrap()))).unwrap();
        }
        let mut records = sink.records();
        prop_assert!(verify_records(&records).is_ok());

        let idx = target.index(count);
        match mode {
            0 => records[idx].event["tampered"] = Value::Bool(true),
            1 => records[idx].ts_unix_ms += 1,
            // Dropping the newest record leaves a valid prefix; that case is covered by
            // `tail_truncation_needs_an_external_anchor` below.
            2 => { records.remove(idx.min(count - 2)); }
            _ => { let other = (idx + 1) % count; records.swap(idx, other); }
        }
        prop_assert!(verify_records(&records).is_err());
    }
}

/// Known limit, stated in `audit.rs`: the chain proves history wasn't edited, not that the
/// newest records weren't cut off. `head()` anchored outside the node closes that gap.
#[tokio::test]
async fn tail_truncation_needs_an_external_anchor() {
    let sink = MemoryAuditSink::with_fixed_clock(1);
    for i in 0..5 {
        sink.append(event(i)).await.unwrap();
    }
    let full = verify_records(&sink.records()).unwrap();
    let cut = sink.records()[..3].to_vec();
    let truncated = verify_records(&cut).unwrap();
    assert_eq!(truncated.records, 3);
    assert_ne!(truncated.head, full.head, "comparing against an anchored head is what catches this");
}
