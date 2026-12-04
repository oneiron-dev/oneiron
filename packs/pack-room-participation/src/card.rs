//! The offer card's rules (the design's part 4.3), as values: what a card reads as from its rows, and when its age
//! deadline is due. Nothing of a card's state is stored but the end the pack itself wrote.

use crate::forms::{Ballot, CardEnd, CardState};

/// What a card reads as at its current epoch. Answers meet as a set: a yes stands whatever else was written (the
/// add after it is Scope's act and stands), and a yes that met a no reads "joined, with a no to look at"; old
/// epochs' answers are not handed in. With no yes, a no reads "not now"; with no answer, the end the pack wrote.
pub fn state(ended: Option<CardEnd>, answers: impl IntoIterator<Item = bool>) -> CardState {
    let (mut yes, mut no) = (false, false);
    for answer in answers {
        if answer { yes = true } else { no = true }
    }
    match (yes, no, ended) {
        (true, true, _) => CardState::JoinedWithANo,
        (true, false, _) => CardState::Joined,
        (false, true, _) => CardState::NotNow,
        (false, false, Some(CardEnd::Withdrawn)) => CardState::Withdrawn,
        (false, false, Some(CardEnd::AgedOut)) => CardState::AgedOut,
        (false, false, None) => CardState::Open,
    }
}

/// When the age of a card is due, in milliseconds; `None`: no deadline stands (disarm). Only an open room-wide
/// card ages: at the poster's own fixed deadline, else `idle_after_s` seconds after `engaged_at`, the moment of its
/// post or of the last engagement with it.
pub fn age_due(room_wide: bool, state: CardState, deadline_ms: Option<u64>, engaged_at_ms: u64, idle_after_s: u64) -> Option<u64> {
    (room_wide && state == CardState::Open).then(|| deadline_ms.unwrap_or_else(|| engaged_at_ms.saturating_add(idle_after_s.saturating_mul(1000))))
}

/// The votes of one epoch counted: for and against (an abstention counts in neither).
pub fn tally(ballots: impl IntoIterator<Item = Ballot>) -> (u32, u32) {
    ballots.into_iter().fold((0, 0), |(yes, no), ballot| match ballot {
        Ballot::For => (yes + 1, no),
        Ballot::Against => (yes, no + 1),
        Ballot::Abstain => (yes, no),
    })
}
