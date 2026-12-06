//! Shared, std-only distance arithmetic used by the core tests and SUT monitor.

/// Raw distances are clamped to this bound so every numeric trace record stays
/// within the `u64` format limits and remains comparable across operand types.
pub const MAX_DISTANCE: u64 = 1 << 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Operator {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Operator {
    pub fn from_code(code: u64) -> Option<Self> {
        Some(match code {
            0 => Self::Eq,
            1 => Self::Ne,
            2 => Self::Lt,
            3 => Self::Le,
            4 => Self::Gt,
            5 => Self::Ge,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::Ne => "ne",
            Self::Lt => "lt",
            Self::Le => "le",
            Self::Gt => "gt",
            Self::Ge => "ge",
        }
    }

    pub fn evaluate(self, left: i128, right: i128) -> bool {
        match self {
            Self::Eq => left == right,
            Self::Ne => left != right,
            Self::Lt => left < right,
            Self::Le => left <= right,
            Self::Gt => left > right,
            Self::Ge => left >= right,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Distances {
    pub when_true: u64,
    pub when_false: u64,
    pub precise: bool,
}

impl Distances {
    pub fn boolean(actual: bool) -> Self {
        Self {
            when_true: u64::from(!actual),
            when_false: u64::from(actual),
            precise: false,
        }
    }
}

/// Exact integer distances for any operand type that converts losslessly to
/// `i128`. Differences beyond `MAX_DISTANCE` are clamped, which preserves the
/// ordering semantics the search relies on without leaving the trace format.
pub fn int_distances(
    operator: Operator,
    left: i128,
    right: i128,
    negated: bool,
    actual: bool,
) -> Distances {
    if operator.evaluate(left, right) ^ negated != actual {
        // A bool may have been modified through an alias after the comparison.
        // Never report a numeric gradient inconsistent with the actual switch.
        return Distances::boolean(actual);
    }
    // Same-sign differences never overflow the u128 bit-pattern subtraction;
    // opposite signs add magnitudes, whose maximum (2^128 - 1) still fits.
    let difference: u128 = if (left < 0) == (right < 0) {
        let (larger, smaller) = if left > right {
            (left, right)
        } else {
            (right, left)
        };
        (larger as u128) - (smaller as u128)
    } else {
        left.unsigned_abs() + right.unsigned_abs()
    };
    let (mut when_true, mut when_false) = match operator {
        Operator::Eq => (difference, u128::from(left == right)),
        Operator::Ne => (u128::from(left == right), difference),
        Operator::Lt if left < right => (0, difference),
        Operator::Lt => (difference.saturating_add(1), 0),
        Operator::Le if left <= right => (0, difference.saturating_add(1)),
        Operator::Le => (difference, 0),
        Operator::Gt if left > right => (0, difference),
        Operator::Gt => (difference.saturating_add(1), 0),
        Operator::Ge if left >= right => (0, difference.saturating_add(1)),
        Operator::Ge => (difference, 0),
    };
    if negated {
        core::mem::swap(&mut when_true, &mut when_false);
    }
    let clamp = |value: u128| value.min(u128::from(MAX_DISTANCE)) as u64;
    Distances {
        when_true: clamp(when_true),
        when_false: clamp(when_false),
        precise: true,
    }
}
