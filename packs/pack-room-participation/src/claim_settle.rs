// PORTED FROM crates/oneiron/src/workspace_roster/rooms/replica/claim_merge.rs @ fc850abbb26
// (with the settling of a turn's answers of `replica/shared.rs`, same commit)
//! How claims and answers of one reply slot meet when two machines wrote them: nothing is written at the meeting;
//! both rows stay, and every reader settles the same way from the same rows. An answer seals its claim; else the
//! higher generation holds the line, and of two equal the lower row id. Of two posted answers the one of the agent
//! that held the line holds the slot, then the lower fence number, then the earlier, then the lower turn id.

use std::collections::BTreeSet;

/// The most claim rows, or answers, of one slot settled in one call; more is refused, naming this ceiling.
pub const SLOT_ROWS_CEILING: usize = 1 << 16;

/// One claim row of a slot, as the caller read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimRow<R, A> {
    pub row: R,
    /// `None`: the holder's name was erased on this machine; such a claim seals nothing and names no holder (FIX 4870).
    pub holder: Option<A>,
    /// A takeover writes the next generation.
    pub generation: u64,
}

/// One posted answer of a slot, as the caller read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostedAnswer<T, A> {
    pub turn: T,
    /// `None`: a speaker erased on this machine answers as no one (FIX 4870).
    pub speaker: Option<A>,
    pub fence: u64,
    pub at: u64,
}

/// What a slot settles to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettledSlot<'a, R, T, A> {
    pub claim: Option<&'a ClaimRow<R, A>>,
    pub answer: Option<&'a PostedAnswer<T, A>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleRefusal {
    /// More rows than [`SLOT_ROWS_CEILING`].
    SlotRowsCeiling,
}

/// The claim that holds the line among `claims`, where `answerers` spoke the slot's posted answers. An answer seals
/// its claim against a takeover no answer followed, in either order (REVIEW-9956 round 2): of the claims whose named
/// holder answered, the lower generation, then the lower row. Else a takeover stands over the claim it replaced
/// (ROOM-CLAIM-TAKEOVER = A): the higher generation, then the lower row.
pub fn claim_that_holds<'a, R: Ord, A: Ord>(
    claims: &'a [ClaimRow<R, A>],
    answerers: &BTreeSet<A>,
) -> Result<Option<&'a ClaimRow<R, A>>, SettleRefusal> {
    if claims.len() > SLOT_ROWS_CEILING {
        return Err(SettleRefusal::SlotRowsCeiling);
    }
    let sealed = claims
        .iter()
        .filter(|claim| {
            claim
                .holder
                .as_ref()
                .is_some_and(|holder| answerers.contains(holder))
        })
        .min_by(|a, b| (a.generation, &a.row).cmp(&(b.generation, &b.row)));
    Ok(sealed.or_else(|| {
        claims.iter().min_by(|a, b| {
            (std::cmp::Reverse(a.generation), &a.row)
                .cmp(&(std::cmp::Reverse(b.generation), &b.row))
        })
    }))
}

/// The answer that holds the slot (FIX 1794): the one whose speaker holds the line, then the lower fence number,
/// then the earlier, then the lower turn. A losing answer keeps its turn, which was spoken; it loses the slot alone.
pub fn answer_that_holds<'a, T: Ord, A: Ord>(
    answers: &'a [PostedAnswer<T, A>],
    line_holder: Option<&A>,
) -> Result<Option<&'a PostedAnswer<T, A>>, SettleRefusal> {
    if answers.len() > SLOT_ROWS_CEILING {
        return Err(SettleRefusal::SlotRowsCeiling);
    }
    let not_the_holders = |answer: &PostedAnswer<T, A>| {
        line_holder.is_some() && answer.speaker.as_ref() != line_holder
    };
    Ok(answers.iter().min_by(|a, b| {
        (not_the_holders(a), a.fence, a.at, &a.turn).cmp(&(
            not_the_holders(b),
            b.fence,
            b.at,
            &b.turn,
        ))
    }))
}

/// One slot settled: the claim that holds, given who answered, then the answer of its holder.
pub fn settle_slot<'a, R: Ord, T: Ord, A: Ord + Clone>(
    claims: &'a [ClaimRow<R, A>],
    answers: &'a [PostedAnswer<T, A>],
) -> Result<SettledSlot<'a, R, T, A>, SettleRefusal> {
    if answers.len() > SLOT_ROWS_CEILING {
        return Err(SettleRefusal::SlotRowsCeiling);
    }
    let answerers: BTreeSet<A> = answers
        .iter()
        .filter_map(|answer| answer.speaker.clone())
        .collect();
    let claim = claim_that_holds(claims, &answerers)?;
    let answer = answer_that_holds(answers, claim.and_then(|claim| claim.holder.as_ref()))?;
    Ok(SettledSlot { claim, answer })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn claim(row: u8, holder: Option<char>, generation: u64) -> ClaimRow<u8, char> {
        ClaimRow {
            row,
            holder,
            generation,
        }
    }

    fn answer(turn: u8, speaker: Option<char>, fence: u64, at: u64) -> PostedAnswer<u8, char> {
        PostedAnswer {
            turn,
            speaker,
            fence,
            at,
        }
    }

    #[test]
    fn of_two_live_claims_the_higher_generation_holds_and_of_two_equal_the_lower_row() {
        let claims = [
            claim(5, Some('a'), 1),
            claim(3, Some('b'), 2),
            claim(2, Some('c'), 2),
        ];
        assert_eq!(
            claim_that_holds(&claims, &BTreeSet::new()),
            Ok(Some(&claims[2]))
        );
        assert_eq!(
            claim_that_holds::<u8, char>(&[], &BTreeSet::new()),
            Ok(None)
        );
    }

    #[test]
    fn an_answer_seals_its_claim_against_a_takeover_no_answer_followed() {
        // REVIEW-9956 round 2.
        let claims = [claim(1, Some('a'), 1), claim(2, Some('b'), 2)];
        assert_eq!(
            claim_that_holds(&claims, &BTreeSet::from(['a'])),
            Ok(Some(&claims[0]))
        );
        let both = [claim(4, Some('a'), 3), claim(2, Some('b'), 2)];
        assert_eq!(
            claim_that_holds(&both, &BTreeSet::from(['a', 'b'])),
            Ok(Some(&both[1])),
            "the lower generation"
        );
    }

    #[test]
    fn an_erased_holder_seals_nothing_and_an_erased_speaker_answers_as_no_one() {
        // FIX 4870.
        let claims = [claim(1, None, 1), claim(2, Some('b'), 1)];
        let answers = [answer(10, None, 1, 1), answer(11, Some('b'), 2, 2)];
        let settled = settle_slot(&claims, &answers).expect("under the ceiling");
        assert_eq!(settled.claim, Some(&claims[1]));
        assert_eq!(
            settled.answer,
            Some(&answers[1]),
            "the holder's answer stands over an earlier one by no one"
        );
        let only_erased = [claim(1, None, 3)];
        let settled = settle_slot(&only_erased, &answers).expect("under the ceiling");
        assert_eq!(settled.claim.map(|claim| claim.holder), Some(None));
        assert_eq!(
            settled.answer,
            Some(&answers[0]),
            "no holder: the lower fence"
        );
    }

    #[test]
    fn the_holders_answer_holds_the_slot_then_the_lower_fence_then_the_earlier() {
        // FIX 1794.
        let answers = [
            answer(1, Some('a'), 2, 5),
            answer(2, Some('b'), 3, 9),
            answer(3, Some('a'), 2, 4),
            answer(4, Some('a'), 1, 9),
        ];
        assert_eq!(
            answer_that_holds(&answers, Some(&'b')),
            Ok(Some(&answers[1]))
        );
        assert_eq!(
            answer_that_holds(&answers, Some(&'a')),
            Ok(Some(&answers[3]))
        );
        assert_eq!(
            answer_that_holds(&answers[..3], None),
            Ok(Some(&answers[2]))
        );
        let over = vec![answer(1, None, 0, 0); SLOT_ROWS_CEILING + 1];
        assert_eq!(
            answer_that_holds(&over, None),
            Err(SettleRefusal::SlotRowsCeiling)
        );
    }

    proptest! {
        #[test]
        fn every_machine_settles_the_same_rows_the_same_way_in_any_order(
            rows in proptest::collection::btree_map(0u8..64, (proptest::option::of(0u8..4), 0u64..4), 0..8),
            spoken in proptest::collection::btree_map(64u8..128, (proptest::option::of(0u8..4), 0u64..4, 0u64..4), 0..6),
            turn_by in 0usize..8,
        ) {
            let claims: Vec<_> = rows.into_iter().map(|(row, (holder, generation))| ClaimRow { row, holder, generation }).collect();
            let answers: Vec<_> = spoken.into_iter().map(|(turn, (speaker, fence, at))| PostedAnswer { turn, speaker, fence, at }).collect();
            let mut claims_turned = claims.clone();
            claims_turned.rotate_left(turn_by.min(claims.len()));
            claims_turned.reverse();
            let mut answers_turned = answers.clone();
            answers_turned.rotate_left(turn_by.min(answers.len()));
            answers_turned.reverse();
            let one = settle_slot(&claims, &answers).expect("under the ceiling");
            let two = settle_slot(&claims_turned, &answers_turned).expect("under the ceiling");
            prop_assert_eq!(one.claim, two.claim);
            prop_assert_eq!(one.answer, two.answer);
        }
    }
}
