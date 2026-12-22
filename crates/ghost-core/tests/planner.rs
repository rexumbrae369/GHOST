#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ghost_core::error::PlanError;
use ghost_core::planner::{PlanRequest, Planner, SchemaPlanner};
use ghost_core::provider::{MockProvider, Role};
use ghost_core::tool::ToolRegistry;
use ghost_core::types::{AbortReason, Budget, Privacy};
use serde_json::json;

fn planner(provider: Arc<MockProvider>) -> SchemaPlanner {
    SchemaPlanner::new(provider, Arc::new(ToolRegistry::with_builtin())).unwrap()
}

fn req(seed: Option<u64>) -> PlanRequest {
    PlanRequest {
        goal: "create hello.txt with hello".into(),
        budget: Budget::default(),
        seed,
        privacy: Privacy::Public,
    }
}

fn good_plan() -> String {
    json!({ "goal": "g", "steps": [{ "id": "s1", "tool": "workspace.write", "args": { "path": "a.txt", "contents": "x" } }] })
        .to_string()
}

#[tokio::test]
async fn valid_output_needs_one_attempt() {
    let p = Arc::new(MockProvider::scripted([good_plan()]));
    let out = planner(p.clone()).plan(&req(Some(1))).await.unwrap();
    assert_eq!(out.attempts, 1);
    assert_eq!(p.requests().len(), 1);
}

#[tokio::test]
async fn one_retry_with_errors_appended() {
    let p = Arc::new(MockProvider::scripted(["sure, here's a plan!".to_owned(), good_plan()]));
    let out = planner(p.clone()).plan(&req(Some(1))).await.unwrap();
    assert_eq!(out.attempts, 2);

    let second = &p.requests()[1];
    assert_eq!(second.messages.len(), 4, "system, user, bad assistant output, validation feedback");
    assert_eq!(second.messages[2].role, Role::Assistant);
    assert!(second.messages[3].content.contains("failed validation"));
}

#[tokio::test]
async fn fails_closed_after_the_retry() {
    let p = Arc::new(MockProvider::scripted(["{}".to_owned(), "{}".to_owned(), good_plan()]));
    let err = planner(p.clone()).plan(&req(Some(1))).await.unwrap_err();
    match err {
        PlanError::Invalid { attempts, errors } => {
            assert_eq!(attempts, 2);
            assert!(!errors.is_empty());
        }
        other => panic!("expected Invalid, got {other:?}"),
    }
    assert_eq!(p.requests().len(), 2, "no third call");
}

#[tokio::test]
async fn unknown_tool_and_bad_args_are_rejected() {
    let unknown =
        json!({ "goal": "g", "steps": [{ "id": "s1", "tool": "shell", "args": { "cmd": "id" } }] }).to_string();
    let bad_args =
        json!({ "goal": "g", "steps": [{ "id": "s1", "tool": "workspace.write", "args": { "path": "a" } }] })
            .to_string();
    let pl = planner(Arc::new(MockProvider::heuristic()));
    let e1 = pl.validate_text(&unknown).unwrap_err();
    assert!(e1.iter().any(|e| e.contains("unknown tool")), "{e1:?}");
    let e2 = pl.validate_text(&bad_args).unwrap_err();
    assert!(e2.iter().any(|e| e.contains("contents")), "{e2:?}");
}

#[tokio::test]
async fn duplicate_ids_and_extra_fields_are_rejected() {
    let dup = json!({ "goal": "g", "steps": [
        { "id": "s1", "tool": "calc", "args": { "expr": "1+1" } },
        { "id": "s1", "tool": "calc", "args": { "expr": "2+2" } } ] })
    .to_string();
    let extra = json!({ "goal": "g", "extra": 1, "steps": [{ "id": "s1", "tool": "calc", "args": { "expr": "1" } }] })
        .to_string();
    let pl = planner(Arc::new(MockProvider::heuristic()));
    assert!(pl.validate_text(&dup).unwrap_err().iter().any(|e| e.contains("duplicate")));
    assert!(pl.validate_text(&extra).is_err());
}

#[tokio::test]
async fn a_single_code_fence_is_accepted() {
    let fenced = format!("```json\n{}\n```", good_plan());
    assert!(planner(Arc::new(MockProvider::heuristic())).validate_text(&fenced).is_ok());
}

#[tokio::test]
async fn token_ceiling_returns_the_valid_prefix() {
    let two_steps = json!({ "goal": "g", "steps": [
        { "id": "s1", "tool": "calc", "args": { "expr": "1+1" } },
        { "id": "s2", "tool": "shell", "args": {} } ] })
    .to_string();
    let p = Arc::new(MockProvider::scripted([two_steps, good_plan()]));
    let budget = Budget { max_tokens: 40, ..Budget::default() };
    let err = planner(p.clone()).plan(&PlanRequest { budget, ..req(Some(1)) }).await.unwrap_err();
    match err {
        PlanError::Aborted { reason: AbortReason::Tokens, partial: Some(plan) } => {
            assert_eq!(plan.steps.len(), 1);
            assert_eq!(plan.steps[0].id, "s1");
        }
        other => panic!("expected token abort with partial plan, got {other:?}"),
    }
    assert_eq!(p.requests().len(), 1, "no retry once the ceiling is gone");
}

#[tokio::test]
async fn same_seed_same_plan_id() {
    let run = |seed| async move {
        let p = Arc::new(MockProvider::heuristic());
        planner(p).plan(&req(seed)).await.unwrap()
    };
    let a = run(Some(42)).await;
    let b = run(Some(42)).await;
    let c = run(Some(43)).await;
    assert_eq!(a, b);
    assert_ne!(a.plan_id, c.plan_id);
    assert_eq!(a.plan, c.plan, "the seed changes the id, not the heuristic mock's plan");
}

#[tokio::test(start_paused = true)]
async fn slow_provider_hits_the_wall_clock() {
    let p = Arc::new(MockProvider::heuristic().with_latency(std::time::Duration::from_secs(5)));
    let budget = Budget { max_wall_ms: 1000, ..Budget::default() };
    let err = planner(p).plan(&PlanRequest { budget, ..req(None) }).await.unwrap_err();
    assert!(matches!(err, PlanError::Aborted { reason: AbortReason::WallClock, .. }), "{err:?}");
}
