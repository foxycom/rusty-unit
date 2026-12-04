//! Shared, std-only distance arithmetic used by the driver tests and SUT monitor.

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

    pub fn evaluate(self, left: i32, right: i32) -> bool {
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

pub fn i32_distances(
    operator: Operator,
    left: i32,
    right: i32,
    negated: bool,
    actual: bool,
) -> Distances {
    if operator.evaluate(left, right) ^ negated != actual {
        // A bool may have been modified through an alias after the comparison.
        // Never report a numeric gradient inconsistent with the actual switch.
        return Distances::boolean(actual);
    }
    let (left, right) = (i64::from(left), i64::from(right));
    let difference = left.abs_diff(right);
    let (mut when_true, mut when_false) = match operator {
        Operator::Eq => (difference, u64::from(left == right)),
        Operator::Ne => (u64::from(left == right), difference),
        Operator::Lt if left < right => (0, difference),
        Operator::Lt => (difference + 1, 0),
        Operator::Le if left <= right => (0, difference + 1),
        Operator::Le => (difference, 0),
        Operator::Gt if left > right => (0, difference),
        Operator::Gt => (difference + 1, 0),
        Operator::Ge if left >= right => (0, difference + 1),
        Operator::Ge => (difference, 0),
    };
    if negated {
        std::mem::swap(&mut when_true, &mut when_false);
    }
    Distances {
        when_true,
        when_false,
        precise: true,
    }
}
