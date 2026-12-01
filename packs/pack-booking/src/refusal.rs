// PORTED FROM crates/oneiron-verb-wire/src/booking/constraint.rs (BookingError) @ fc850abbb26
//! The one refusal of the pure rules: whose input was wrong picks the variant, the text says which rule.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookingRefusal {
    /// The event type (the owner's row) breaks a rule, or the reads handed in do not fit it.
    InvalidConfig(String),
    /// The visitor's request breaks a rule: its window, its zone or its constraint.
    InvalidConstraint(String),
    /// The parse model's answer is not a constraint.
    ConstraintParse(String),
    /// A session's tally of turns or model calls is spent.
    SessionCapExhausted,
    /// What a visitor would be shown cannot be made: a selection, an address or a zone is wrong.
    Surface(String),
}

impl fmt::Display for BookingRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(detail) => write!(f, "booking invalid config: {detail}"),
            Self::InvalidConstraint(detail) => write!(f, "booking invalid constraint: {detail}"),
            Self::ConstraintParse(detail) => write!(f, "booking constraint parse failed: {detail}"),
            Self::SessionCapExhausted => f.write_str("booking session cap exhausted"),
            Self::Surface(detail) => write!(f, "booking surface assembly failed: {detail}"),
        }
    }
}

impl std::error::Error for BookingRefusal {}
