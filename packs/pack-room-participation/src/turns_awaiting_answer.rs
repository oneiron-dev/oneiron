// PORTED FROM crates/oneiron/src/workspace_roster/rooms/speaking.rs @ fc850abbb26
//! Who holds the next answer in a room, as `room.who` tells it (FIX 15646): among the room's newest turns, each one
//! with no answer that someone holds the line of, and each one with no answer and no claim that names the reader.
//! A told holder lets no one speak: the claim rows and the hook stay the authority.

/// Who a turn's claim names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimHolder<A> {
    Holder(A),
    /// The holder's name was erased here. The turn stays claimed, so `turns_awaiting_answer` omits it.
    /// Only an unclaimed turn can appear with `holder: None`.
    NamesNoOne,
}

/// One of the room's newest turns, as the caller read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentTurn<T, A> {
    pub turn: T,
    /// An answer holds its slot.
    pub answered: bool,
    /// The claim that holds its line now (`claim_settle::claim_that_holds`), if any.
    pub claim: Option<ClaimHolder<A>>,
    /// Whether its stamped names hold the reader.
    pub names_reader: bool,
}

/// One turn that waits for its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AwaitedAnswer<T, A> {
    pub turn: T,
    /// The holder of its line; `None` while the turn names the reader and nobody claimed it.
    pub holder: Option<A>,
}

/// The turns among `newest_first` that wait for an answer, newest first, reading at most `turns_max` of them (the
/// Setting `room.who.turns_max`; `usize::MAX` where it is not set). An answered turn is passed over; a
/// claimed one is listed with its holder, except a claim that names no one, which holds the turn and lists no row;
/// an unclaimed one is listed only when it names the reader. Which of them the reader may read is the view's.
pub fn turns_awaiting_answer<T: Clone, A: Clone>(
    newest_first: &[RecentTurn<T, A>],
    turns_max: usize,
) -> Vec<AwaitedAnswer<T, A>> {
    newest_first
        .iter()
        .take(turns_max)
        .filter(|recent| !recent.answered)
        .filter_map(|recent| match &recent.claim {
            Some(ClaimHolder::NamesNoOne) => None,
            Some(ClaimHolder::Holder(holder)) => Some(AwaitedAnswer {
                turn: recent.turn.clone(),
                holder: Some(holder.clone()),
            }),
            None => recent.names_reader.then(|| AwaitedAnswer {
                turn: recent.turn.clone(),
                holder: None,
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recent(
        turn: u8,
        answered: bool,
        claim: Option<ClaimHolder<char>>,
        names_reader: bool,
    ) -> RecentTurn<u8, char> {
        RecentTurn {
            turn,
            answered,
            claim,
            names_reader,
        }
    }

    #[test]
    fn only_the_newest_turns_max_turns_are_read_and_every_one_where_no_number_is_set() {
        let turns: Vec<_> = (0..=255u8)
            .rev()
            .map(|turn| recent(turn, false, None, true))
            .collect();
        assert_eq!(
            turns_awaiting_answer(&turns, 2)
                .iter()
                .map(|awaited| awaited.turn)
                .collect::<Vec<_>>(),
            [255, 254]
        );
        assert_eq!(turns_awaiting_answer(&turns, 0), Vec::new());
        assert_eq!(turns_awaiting_answer(&turns, usize::MAX).len(), 256);
        let many = vec![recent(1, false, None, true); 5_000];
        assert_eq!(turns_awaiting_answer(&many, usize::MAX).len(), 5_000);
        assert_eq!(turns_awaiting_answer(&many, 4_500).len(), 4_500);
    }
}
