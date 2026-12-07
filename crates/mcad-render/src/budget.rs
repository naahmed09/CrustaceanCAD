//! Performance budgets from the plan (P3.9, harness only).
//!
//! A budget is a named limit. [`Budget::check`] reports whether a measured time
//! is within it. Budgets are only enforced on the reference hardware named in the
//! plan. Until that hardware exists, results are recorded and not treated as a gate.

use std::time::Duration;

/// A named time limit.
#[derive(Debug, Clone, PartialEq)]
pub struct Budget {
    /// What is measured, such as "REGEN 1 M entities".
    pub name: &'static str,
    /// The limit.
    pub limit: Duration,
}

/// The outcome of checking one measurement against a budget.
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetResult {
    /// Name of the budget.
    pub name: &'static str,
    /// Measured time.
    pub measured: Duration,
    /// Limit.
    pub limit: Duration,
    /// Whether the measurement was within the limit.
    pub within: bool,
}

impl Budget {
    /// Checks a measurement against this budget.
    #[must_use]
    pub fn check(&self, measured: Duration) -> BudgetResult {
        BudgetResult {
            name: self.name,
            measured,
            limit: self.limit,
            within: measured <= self.limit,
        }
    }
}

/// Budgets from the plan's Phase 3 exit criteria.
#[must_use]
pub fn plan_budgets() -> Vec<Budget> {
    vec![
        Budget {
            name: "open 100 MB drawing, native",
            limit: Duration::from_secs(5),
        },
        Budget {
            name: "open 100 MB drawing, web (note: plan allows 15 s)",
            limit: Duration::from_secs(15),
        },
        Budget {
            name: "REGEN 1 M entities",
            limit: Duration::from_secs(1),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measurements_are_checked_against_the_limit() {
        let b = Budget {
            name: "test",
            limit: Duration::from_millis(100),
        };
        assert!(b.check(Duration::from_millis(99)).within);
        assert!(b.check(Duration::from_millis(100)).within);
        assert!(!b.check(Duration::from_millis(101)).within);
    }

    #[test]
    fn plan_budgets_are_present() {
        assert_eq!(plan_budgets().len(), 3);
    }
}
