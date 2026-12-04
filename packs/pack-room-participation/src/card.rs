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

/// The votes of one epoch as counts, for and against: how many, never who.
pub fn tally(ballots: impl IntoIterator<Item = Ballot>) -> (u32, u32) {
    ballots.into_iter().fold((0, 0), |(yes, no), ballot| match ballot {
        Ballot::For => (yes + 1, no),
        Ballot::Against => (yes, no + 1),
    })
}

/// What a card offers: one sentence on one line, trimmed; `None` for an empty line or one with a line break.
pub fn one_line(offers: &str) -> Option<&str> {
    let offers = offers.trim();
    (!offers.is_empty() && !offers.contains(['\n', '\r'])).then_some(offers)
}

/// What a vote does to an open room-wide card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoteMove {
    /// The card's age was due before the vote: it reads "aged out" and takes no ballot.
    AgesOut,
    /// The same ballot again: nothing changes and nothing is engaged.
    Unchanged,
    /// A new or changed ballot, at this revision: it engages the card.
    Cast { revision: u32 },
}

/// The move of a vote at `now_ms` on a card whose age is due at `due_ms`, where the voter holds `held` (its
/// ballot and that ballot's revision). A changed ballot is stamped one past the one it replaces.
pub fn vote_move(due_ms: Option<u64>, now_ms: u64, held: Option<(Ballot, u32)>, ballot: Ballot) -> VoteMove {
    match held {
        _ if due_ms.is_some_and(|due| due <= now_ms) => VoteMove::AgesOut,
        Some((same, _)) if same == ballot => VoteMove::Unchanged,
        held => VoteMove::Cast { revision: held.map_or(0, |(_, revision)| revision).saturating_add(1) },
    }
}
