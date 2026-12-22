//! Budget tracking for the planner and executor.

use std::time::Duration;
use tokio::time::Instant;

use crate::types::{AbortReason, Budget};

#[derive(Debug)]
pub struct BudgetTracker {
    budget: Budget,
    started: Instant,
    tokens: u64,
    tool_calls: u32,
}

impl BudgetTracker {
    #[must_use]
    pub fn new(budget: Budget) -> Self {
        Self { budget, started: Instant::now(), tokens: 0, tool_calls: 0 }
    }

    pub fn add_tokens(&mut self, n: u32) {
        self.tokens = self.tokens.saturating_add(u64::from(n));
    }

    pub fn add_tool_call(&mut self) {
        self.tool_calls = self.tool_calls.saturating_add(1);
    }

    #[must_use]
    pub fn tokens_used(&self) -> u64 {
        self.tokens
    }

    #[must_use]
    pub fn remaining_tokens(&self) -> u32 {
        let left = u64::from(self.budget.max_tokens).saturating_sub(self.tokens);
        u32::try_from(left).unwrap_or(u32::MAX)
    }

    #[must_use]
    pub fn remaining_wall(&self) -> Duration {
        Duration::from_millis(self.budget.max_wall_ms).saturating_sub(self.started.elapsed())
    }

    /// Checks the ceilings that apply before spending more tokens or time.
    pub fn check_model(&self) -> Result<(), AbortReason> {
        if self.tokens >= u64::from(self.budget.max_tokens) {
            return Err(AbortReason::Tokens);
        }
        if self.remaining_wall().is_zero() {
            return Err(AbortReason::WallClock);
        }
        Ok(())
    }

    /// Checks the ceilings that apply before dispatching another tool call.
    pub fn check_tool(&self) -> Result<(), AbortReason> {
        if self.remaining_wall().is_zero() {
            return Err(AbortReason::WallClock);
        }
        if self.tool_calls >= self.budget.max_tool_calls {
            return Err(AbortReason::ToolCalls);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_ceiling_trips_at_the_limit() {
        let mut t = BudgetTracker::new(Budget { max_tokens: 10, max_wall_ms: 1000, max_tool_calls: 2 });
        assert!(t.check_model().is_ok());
        t.add_tokens(10);
        assert_eq!(t.check_model(), Err(AbortReason::Tokens));
        assert_eq!(t.remaining_tokens(), 0);
    }

    #[test]
    fn tool_call_ceiling_trips_after_n_calls() {
        let mut t = BudgetTracker::new(Budget { max_tokens: 10, max_wall_ms: 1000, max_tool_calls: 2 });
        t.add_tool_call();
        assert!(t.check_tool().is_ok());
        t.add_tool_call();
        assert_eq!(t.check_tool(), Err(AbortReason::ToolCalls));
    }

    #[tokio::test(start_paused = true)]
    async fn wall_clock_ceiling_uses_the_paused_clock() {
        let t = BudgetTracker::new(Budget { max_tokens: 10, max_wall_ms: 500, max_tool_calls: 2 });
        assert!(t.check_tool().is_ok());
        tokio::time::advance(Duration::from_millis(501)).await;
        assert_eq!(t.check_tool(), Err(AbortReason::WallClock));
        assert_eq!(t.check_model(), Err(AbortReason::WallClock));
    }
}
