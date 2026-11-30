//! A measured length of time (the design's chapter 9, "The five kinds of time" and "The measurement row"): how long
//! something took, read from one steady clock by the host that ran it and handed in as a value. A length is never
//! worked out by subtracting two stamps: two stamps may come from two clocks, or from one clock that was set
//! between them. So this type has no constructor from two moments and no arithmetic.

use serde::{Deserialize, Serialize};

/// Why a length of time was not measured: the six reasons of the measurement row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NotMeasured {
    /// The thing came in from outside the vault.
    Imported,
    /// It is from before lengths were kept.
    FromBeforeThisWasKept,
    /// The far side ran it and did not say how long it took.
    TheFarSideDidNotSay,
    /// This host has no steady clock to measure it with.
    NotSupportedHere,
    /// It was cut short before its end was reached.
    CutShort,
    /// A restart fell between its start and its end, so no one clock saw both.
    SpannedARestart,
}

/// A measured length of time, or why there is none. No zero and no default stands in for "not measured".
// CHOICE[measured-unit]: whole microseconds: a step of the core takes less than a millisecond, which is the unit of a `Moment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Measured {
    /// Whole microseconds on the steady clock of the machine that measured.
    Micros(u64),
    NotMeasured(NotMeasured),
}

impl Measured {
    /// The length in microseconds; `None` when it was not measured.
    pub fn micros(&self) -> Option<u64> {
        match self {
            Measured::Micros(micros) => Some(*micros),
            Measured::NotMeasured(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::{decode, encode};

    #[test]
    fn a_measured_length_and_each_reason_for_none_read_back_from_the_stored_form_as_written() {
        let reasons = [
            NotMeasured::Imported,
            NotMeasured::FromBeforeThisWasKept,
            NotMeasured::TheFarSideDidNotSay,
            NotMeasured::NotSupportedHere,
            NotMeasured::CutShort,
            NotMeasured::SpannedARestart,
        ];
        let mut written = std::collections::BTreeSet::new();
        for value in reasons.map(Measured::NotMeasured).into_iter().chain([Measured::Micros(0), Measured::Micros(3_000)]) {
            let stored = encode(&value).expect("a measured length has a stored form");
            assert_eq!(decode::<Measured>(&stored), Ok(value));
            assert!(written.insert(stored), "two values share one stored form");
        }
        // A length of nothing was measured; "not measured" is not a length of nothing.
        assert_eq!(Measured::Micros(0).micros(), Some(0));
        assert_eq!(Measured::NotMeasured(NotMeasured::CutShort).micros(), None);
    }
}
