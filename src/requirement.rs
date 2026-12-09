//! Requirements: the gates in front of menu opens, item visibility and click lanes.
//!
//! Evaluation is side-effect free. Success and deny actions are returned to the caller, which
//! decides whether to run them (click/open) or ignore them (view rendering).

use crate::PlayerRef;
use crate::action::ActionSpec;
use crate::bridge::{EconomyProvider, PermissionProvider, PlaceholderProvider};

/// Numeric comparison operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComparisonOp {
    Greater,
    GreaterOrEqual,
    Equal,
    NotEqual,
    LessOrEqual,
    Less,
}

impl ComparisonOp {
    fn apply(self, left: f64, right: f64) -> bool {
        match self {
            Self::Greater => left > right,
            Self::GreaterOrEqual => left >= right,
            Self::Equal => left == right,
            Self::NotEqual => left != right,
            Self::LessOrEqual => left <= right,
            Self::Less => left < right,
        }
    }
}

/// String comparison operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringOp {
    Equals,
    NotEquals,
    EqualsIgnoreCase,
    NotEqualsIgnoreCase,
    Contains,
    NotContains,
    ContainsIgnoreCase,
    NotContainsIgnoreCase,
}

impl StringOp {
    fn apply(self, left: &str, right: &str) -> bool {
        match self {
            Self::Equals => left == right,
            Self::NotEquals => left != right,
            Self::EqualsIgnoreCase => left.eq_ignore_ascii_case(right),
            Self::NotEqualsIgnoreCase => !left.eq_ignore_ascii_case(right),
            Self::Contains => left.contains(right),
            Self::NotContains => !left.contains(right),
            Self::ContainsIgnoreCase => left.to_lowercase().contains(&right.to_lowercase()),
            Self::NotContainsIgnoreCase => !left.to_lowercase().contains(&right.to_lowercase()),
        }
    }
}

/// One requirement, with placeholders kept raw until evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requirement {
    Permission {
        node: String,
        negated: bool,
    },
    Money {
        amount: String,
        negated: bool,
    },
    Numeric {
        op: ComparisonOp,
        input: String,
        output: String,
    },
    String {
        op: StringOp,
        input: String,
        output: String,
    },
}

/// Evaluation context handed to every requirement.
pub struct EvalContext<'a> {
    pub viewer: &'a PlayerRef,
    pub placeholders: &'a dyn PlaceholderProvider,
    pub permissions: &'a dyn PermissionProvider,
    pub economy: Option<&'a dyn EconomyProvider>,
}

impl EvalContext<'_> {
    pub fn resolve(&self, text: &str) -> String {
        self.placeholders.resolve(self.viewer, text)
    }
}

impl Requirement {
    pub fn evaluate(&self, context: &EvalContext<'_>) -> bool {
        match self {
            Self::Permission { node, negated } => {
                let node = context.resolve(node);
                let has = context.permissions.has(context.viewer, &node);
                if *negated { !has } else { has }
            }
            Self::Money { amount, negated } => {
                let Some(economy) = context.economy else {
                    return false;
                };
                let Some(balance) = economy.balance(context.viewer) else {
                    return false;
                };
                let resolved = context.resolve(amount);
                let Ok(required) = parse_number(&resolved) else {
                    return false;
                };
                let enough = balance >= required;
                if *negated { !enough } else { enough }
            }
            Self::Numeric { op, input, output } => {
                let input = context.resolve(input);
                let output = context.resolve(output);
                let (Ok(left), Ok(right)) = (parse_number(&input), parse_number(&output)) else {
                    return false;
                };
                op.apply(left, right)
            }
            Self::String { op, input, output } => {
                let input = context.resolve(input);
                let output = context.resolve(output);
                op.apply(&input, &output)
            }
        }
    }
}

/// A requirement plus its optional flag and per-entry handlers.
#[derive(Debug, Clone, PartialEq)]
pub struct RequirementEntry {
    pub requirement: Requirement,
    pub optional: bool,
    pub success_actions: Vec<ActionSpec>,
    pub deny_actions: Vec<ActionSpec>,
}

/// An ordered requirement group (upstream `RequirementList`).
#[derive(Debug, Clone, PartialEq)]
pub struct RequirementList {
    pub entries: Vec<RequirementEntry>,
    /// How many requirements must pass. Defaults to the number of non-optional entries.
    pub minimum: usize,
    pub stop_at_success: bool,
    /// Run when the whole list fails.
    pub deny_actions: Vec<ActionSpec>,
}

/// Result of evaluating a list: the verdict plus the handlers that fired along the way.
#[derive(Debug, Clone, PartialEq)]
pub struct RequirementEvaluation {
    pub passed: bool,
    pub actions: Vec<ActionSpec>,
}

impl RequirementList {
    pub fn evaluate(&self, context: &EvalContext<'_>) -> RequirementEvaluation {
        let mut successful = 0;
        let mut actions = Vec::new();
        let mut passed = true;

        for entry in &self.entries {
            if entry.requirement.evaluate(context) {
                successful += 1;
                actions.extend(entry.success_actions.iter().cloned());
                if self.stop_at_success && successful >= self.minimum {
                    break;
                }
            } else {
                actions.extend(entry.deny_actions.iter().cloned());
                if !entry.optional {
                    passed = false;
                    break;
                }
            }
        }

        passed = passed && successful >= self.minimum;
        if !passed {
            actions.extend(self.deny_actions.iter().cloned());
        }

        RequirementEvaluation { passed, actions }
    }
}

fn parse_number(text: &str) -> Result<f64, ()> {
    text.trim().parse::<f64>().map_err(|_| ())
}
