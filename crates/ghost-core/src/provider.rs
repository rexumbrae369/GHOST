//! Model provider abstraction. Real providers live in the Go control plane and are reached
//! over gRPC (see `ghost-ipc`); the mock here is deterministic and offline.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::ProviderError;
use crate::types::Privacy;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

impl Message {
    #[must_use]
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        Self { role, content: content.into() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompletionRequest {
    pub messages: Vec<Message>,
    pub seed: Option<u64>,
    pub max_tokens: u32,
    pub privacy: Privacy,
    /// JSON Schema the output should satisfy, for providers with a JSON mode.
    pub response_schema: Option<Value>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
}

impl Usage {
    #[must_use]
    pub fn total(&self) -> u32 {
        self.prompt_tokens.saturating_add(self.completion_tokens)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Completion {
    pub text: String,
    pub usage: Usage,
    pub provider: String,
    pub model: String,
}

#[async_trait]
pub trait ModelProvider: Send + Sync {
    fn name(&self) -> &str;
    async fn complete(&self, req: &CompletionRequest) -> Result<Completion, ProviderError>;
}

enum Mode {
    Heuristic,
    Scripted(Mutex<VecDeque<String>>),
}

/// Offline provider. `heuristic()` turns a handful of goal phrasings into plans;
/// `scripted()` replays canned responses, which is what the retry tests use.
pub struct MockProvider {
    mode: Mode,
    latency: Duration,
    requests: Mutex<Vec<CompletionRequest>>,
}

impl std::fmt::Debug for MockProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MockProvider").finish_non_exhaustive()
    }
}

impl MockProvider {
    #[must_use]
    pub fn heuristic() -> Self {
        Self { mode: Mode::Heuristic, latency: Duration::ZERO, requests: Mutex::default() }
    }

    #[must_use]
    pub fn scripted<I, S>(responses: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            mode: Mode::Scripted(Mutex::new(responses.into_iter().map(Into::into).collect())),
            latency: Duration::ZERO,
            requests: Mutex::default(),
        }
    }

    #[must_use]
    pub fn with_latency(mut self, d: Duration) -> Self {
        self.latency = d;
        self
    }

    /// Every request the provider has seen, oldest first.
    #[must_use]
    pub fn requests(&self) -> Vec<CompletionRequest> {
        self.requests.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

fn words(s: &str) -> u32 {
    u32::try_from(s.split_whitespace().count()).unwrap_or(u32::MAX)
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &s[prefix.len()..])
}

fn plan_for(goal: &str) -> Option<Value> {
    let g = goal.trim();
    let step = if let Some(rest) = strip_prefix_ci(g, "create ") {
        let (path, contents) = rest.split_once(" with ")?;
        json!({ "id": "s1", "tool": "workspace.write", "args": { "path": path.trim(), "contents": contents } })
    } else if let Some(path) = strip_prefix_ci(g, "read ") {
        json!({ "id": "s1", "tool": "workspace.read", "args": { "path": path.trim() } })
    } else if g.eq_ignore_ascii_case("list") {
        json!({ "id": "s1", "tool": "workspace.list", "args": { "path": "." } })
    } else if let Some(path) = strip_prefix_ci(g, "list ") {
        json!({ "id": "s1", "tool": "workspace.list", "args": { "path": path.trim() } })
    } else {
        let expr = ["calc ", "compute ", "calculate "].iter().find_map(|p| strip_prefix_ci(g, p))?;
        json!({ "id": "s1", "tool": "calc", "args": { "expr": expr.trim() } })
    };
    let goal: String = g.chars().take(512).collect();
    Some(json!({ "goal": goal, "steps": [step] }))
}

#[async_trait]
impl ModelProvider for MockProvider {
    fn name(&self) -> &str {
        "mock"
    }

    async fn complete(&self, req: &CompletionRequest) -> Result<Completion, ProviderError> {
        if !self.latency.is_zero() {
            tokio::time::sleep(self.latency).await;
        }
        if let Ok(mut g) = self.requests.lock() {
            g.push(req.clone());
        }
        let text = match &self.mode {
            Mode::Scripted(q) => q.lock().ok().and_then(|mut q| q.pop_front()).ok_or_else(|| {
                ProviderError::Unavailable { provider: "mock".into(), message: "script exhausted".into() }
            })?,
            Mode::Heuristic => {
                let goal = req
                    .messages
                    .iter()
                    .rev()
                    .flat_map(|m| m.content.lines())
                    .find_map(|l| l.strip_prefix("Goal: "))
                    .unwrap_or_default();
                plan_for(goal).map_or_else(|| "I can't plan that goal.".to_owned(), |v| v.to_string())
            }
        };
        let prompt_tokens: u32 = req.messages.iter().map(|m| words(&m.content)).sum();
        Ok(Completion {
            usage: Usage { prompt_tokens, completion_tokens: words(&text) },
            text,
            provider: "mock".into(),
            model: "mock-1".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(goal: &str) -> CompletionRequest {
        CompletionRequest {
            messages: vec![Message::new(Role::User, format!("Goal: {goal}"))],
            seed: Some(7),
            max_tokens: 256,
            privacy: Privacy::Public,
            response_schema: None,
        }
    }

    #[tokio::test]
    async fn heuristic_plans_create_with() {
        let out = MockProvider::heuristic().complete(&req("create hello.txt with hello")).await.unwrap();
        let v: Value = serde_json::from_str(&out.text).unwrap();
        assert_eq!(v["steps"][0]["tool"], "workspace.write");
        assert_eq!(v["steps"][0]["args"]["contents"], "hello");
    }

    #[tokio::test]
    async fn heuristic_gives_up_on_unknown_goals() {
        let out = MockProvider::heuristic().complete(&req("reticulate splines")).await.unwrap();
        assert!(serde_json::from_str::<Value>(&out.text).is_err());
    }

    #[tokio::test]
    async fn script_runs_out() {
        let p = MockProvider::scripted(["one"]);
        assert_eq!(p.complete(&req("x")).await.unwrap().text, "one");
        assert!(p.complete(&req("x")).await.is_err());
    }
}
