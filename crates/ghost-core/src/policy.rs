//! Deny-by-default policy engine. First matching rule wins; no match means deny.
//! High-risk tools can never be plain-allowed: a matching allow rule is downgraded to approval.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::types::{Decision, Privacy, Risk};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Allow,
    RequireApproval,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    /// Exact tool name, or a `prefix.*` pattern.
    pub tool: String,
    pub effect: Effect,
    /// Rule applies only to tools at or below this risk.
    #[serde(default)]
    pub max_risk: Option<Risk>,
    /// Rule applies only to runs at or below this privacy level.
    #[serde(default)]
    pub privacy_at_most: Option<Privacy>,
    #[serde(default)]
    pub reason: Option<String>,
}

impl Rule {
    fn matches(&self, req: &AuthRequest<'_>) -> bool {
        let tool_ok = match self.tool.strip_suffix(".*") {
            Some(prefix) => req.tool.strip_prefix(prefix).is_some_and(|r| r.starts_with('.')),
            None => self.tool == req.tool,
        };
        tool_ok && self.max_risk.is_none_or(|m| req.risk <= m) && self.privacy_at_most.is_none_or(|p| req.privacy <= p)
    }
}

#[derive(Debug, Clone)]
pub struct AuthRequest<'a> {
    pub tool: &'a str,
    pub risk: Risk,
    pub privacy: Privacy,
    pub args: &'a Value,
}

pub trait PolicyEngine: Send + Sync {
    fn authorize(&self, req: &AuthRequest<'_>) -> Decision;
}

pub const DEFAULT_DENY_RULE: &str = "default-deny";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulePolicy {
    pub rules: Vec<Rule>,
}

impl RulePolicy {
    #[must_use]
    pub fn new(rules: Vec<Rule>) -> Self {
        Self { rules }
    }

    /// What `ghost run` ships with: workspace and calc are allowed, WASM needs approval,
    /// everything else (shell, http.fetch, unknown tools) is denied until configured.
    #[must_use]
    pub fn baseline() -> Self {
        let r = |id: &str, tool: &str, effect, max_risk| Rule {
            id: id.into(),
            tool: tool.into(),
            effect,
            max_risk,
            privacy_at_most: None,
            reason: None,
        };
        Self::new(vec![
            r("allow-workspace-low", "workspace.*", Effect::Allow, Some(Risk::Low)),
            r("allow-calc", "calc", Effect::Allow, Some(Risk::Low)),
            r("approve-wasm", "wasm.run", Effect::RequireApproval, Some(Risk::Medium)),
        ])
    }

    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(s)
    }
}

impl PolicyEngine for RulePolicy {
    fn authorize(&self, req: &AuthRequest<'_>) -> Decision {
        let Some(rule) = self.rules.iter().find(|r| r.matches(req)) else {
            return Decision::Deny { rule: DEFAULT_DENY_RULE.into(), reason: format!("no rule allows {}", req.tool) };
        };
        let reason = rule.reason.clone().unwrap_or_else(|| format!("matched rule {}", rule.id));
        match rule.effect {
            Effect::Deny => Decision::Deny { rule: rule.id.clone(), reason },
            Effect::RequireApproval => Decision::RequireApproval { rule: rule.id.clone(), reason },
            Effect::Allow if req.risk == Risk::High => Decision::RequireApproval {
                rule: rule.id.clone(),
                reason: "high-risk tools always need human approval".into(),
            },
            Effect::Allow => Decision::Allow { rule: rule.id.clone() },
        }
    }
}

/// Denies everything. The mock you want when a test shouldn't reach a tool.
#[derive(Debug, Default, Clone, Copy)]
pub struct DenyAll;

impl PolicyEngine for DenyAll {
    fn authorize(&self, req: &AuthRequest<'_>) -> Decision {
        Decision::Deny { rule: DEFAULT_DENY_RULE.into(), reason: format!("{} is denied by DenyAll", req.tool) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn req<'a>(tool: &'a str, risk: Risk, args: &'a Value) -> AuthRequest<'a> {
        AuthRequest { tool, risk, privacy: Privacy::Public, args }
    }

    #[test]
    fn baseline_allows_workspace_and_denies_shell() {
        let p = RulePolicy::baseline();
        let a = json!({});
        assert!(matches!(p.authorize(&req("workspace.write", Risk::Low, &a)), Decision::Allow { .. }));
        assert!(matches!(p.authorize(&req("shell", Risk::High, &a)), Decision::Deny { .. }));
        assert!(matches!(p.authorize(&req("workspacex.read", Risk::Low, &a)), Decision::Deny { .. }));
    }

    #[test]
    fn allow_rule_cannot_waive_approval_for_high_risk() {
        let p = RulePolicy::new(vec![Rule {
            id: "allow-shell".into(),
            tool: "shell".into(),
            effect: Effect::Allow,
            max_risk: None,
            privacy_at_most: None,
            reason: None,
        }]);
        let a = json!({});
        assert!(matches!(p.authorize(&req("shell", Risk::High, &a)), Decision::RequireApproval { .. }));
    }

    #[test]
    fn risk_ceiling_on_a_rule_is_enforced() {
        let p = RulePolicy::baseline();
        let a = json!({});
        // A workspace tool that claims medium risk doesn't match the low-risk rule.
        assert!(matches!(p.authorize(&req("workspace.read", Risk::Medium, &a)), Decision::Deny { .. }));
    }
}
