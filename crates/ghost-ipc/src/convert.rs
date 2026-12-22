//! Conversions between core types and protobuf messages.

use ghost_core::types::{Budget, Event, EventKind, Privacy, RunStatus};
use ghost_core::RunOptions;

use crate::pb;
use crate::pb::run_event::Kind;

#[must_use]
pub fn privacy_from_pb(p: i32) -> Privacy {
    match pb::Privacy::try_from(p) {
        Ok(pb::Privacy::Public) => Privacy::Public,
        Ok(pb::Privacy::Sensitive) => Privacy::Sensitive,
        // Unspecified and unknown values fail toward the most restrictive level.
        Ok(pb::Privacy::Secret | pb::Privacy::Unspecified) | Err(_) => Privacy::Secret,
    }
}

#[must_use]
pub fn privacy_to_pb(p: Privacy) -> i32 {
    match p {
        Privacy::Public => pb::Privacy::Public,
        Privacy::Sensitive => pb::Privacy::Sensitive,
        Privacy::Secret => pb::Privacy::Secret,
    }
    .into()
}

#[must_use]
pub fn budget_from_pb(b: Option<&pb::Budget>) -> Budget {
    let d = Budget::default();
    match b {
        None => d,
        // Zero means "not set", so a client can override one ceiling without restating the rest.
        Some(b) => Budget {
            max_tokens: if b.max_tokens == 0 { d.max_tokens } else { b.max_tokens },
            max_wall_ms: if b.max_wall_ms == 0 { d.max_wall_ms } else { b.max_wall_ms },
            max_tool_calls: if b.max_tool_calls == 0 { d.max_tool_calls } else { b.max_tool_calls },
        },
    }
}

#[must_use]
pub fn run_options_from_pb(r: &pb::RunRequest) -> RunOptions {
    RunOptions {
        goal: r.goal.clone(),
        seed: r.seed,
        budget: budget_from_pb(r.budget.as_ref()),
        // An unset privacy field is treated as Secret, not Public.
        privacy: privacy_from_pb(r.privacy),
    }
}

/// `(status label, detail)` for the wire.
#[must_use]
pub fn status_to_pb(s: &RunStatus) -> (String, String) {
    match s {
        RunStatus::Succeeded => ("succeeded".into(), String::new()),
        RunStatus::PlanFailed { error } => ("plan_failed".into(), error.clone()),
        RunStatus::Denied { step, rule, reason } => ("denied".into(), format!("step {step}: rule {rule}: {reason}")),
        RunStatus::Rejected { step } => ("rejected".into(), format!("step {step}")),
        RunStatus::Failed { step, error } => ("failed".into(), format!("step {step}: {error}")),
        RunStatus::Aborted { reason } => ("aborted".into(), reason.to_string()),
    }
}

#[must_use]
pub fn event_to_pb(e: &Event) -> pb::RunEvent {
    let kind = match &e.kind {
        EventKind::RunStarted { goal } => Kind::RunStarted(pb::RunStarted { goal: goal.clone() }),
        EventKind::PlanReady { plan_id, steps, attempts } => Kind::PlanReady(pb::PlanReady {
            plan_id: plan_id.clone(),
            steps: u32::try_from(*steps).unwrap_or(u32::MAX),
            attempts: u32::from(*attempts),
        }),
        EventKind::StepStarted { step_id, tool } => {
            Kind::StepStarted(pb::StepStarted { step_id: step_id.clone(), tool: tool.clone() })
        }
        EventKind::PolicyDecision { step_id, decision, rule } => Kind::PolicyDecision(pb::PolicyDecision {
            step_id: step_id.clone(),
            decision: decision.clone(),
            rule: rule.clone(),
        }),
        EventKind::ApprovalRequested { step_id, tool } => {
            Kind::ApprovalRequested(pb::ApprovalRequested { step_id: step_id.clone(), tool: tool.clone() })
        }
        EventKind::StepFinished { step_id, ok } => {
            Kind::StepFinished(pb::StepFinished { step_id: step_id.clone(), ok: *ok })
        }
        EventKind::RunFinished { status } => {
            let (status, detail) = status_to_pb(status);
            Kind::RunFinished(pb::RunFinished { status, detail })
        }
    };
    pb::RunEvent { run_id: e.run_id.clone(), seq: e.seq, ts_unix_ms: e.ts_unix_ms, kind: Some(kind) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_privacy_fails_closed() {
        assert_eq!(privacy_from_pb(0), Privacy::Secret);
        assert_eq!(privacy_from_pb(99), Privacy::Secret);
        assert_eq!(privacy_from_pb(1), Privacy::Public);
    }

    #[test]
    fn partial_budget_keeps_defaults_for_zero_fields() {
        let b = budget_from_pb(Some(&pb::Budget { max_tokens: 100, max_wall_ms: 0, max_tool_calls: 0 }));
        assert_eq!(b.max_tokens, 100);
        assert_eq!(b.max_wall_ms, Budget::default().max_wall_ms);
    }
}
