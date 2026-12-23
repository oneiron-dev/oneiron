// PORTED FROM crates/oneiron/src/pipeline/retrieval_policy.rs @ fc850abbb26
// lines 1 to 135, with the state check of crates/oneiron-verb-wire/src/store/retrieval_telemetry/state.rs
// (lines 132 to 150).
//! The choice of the next read: a bounded machine with a seeded rule that works with learning off, and the
//! set of moves a learned choice may pick from. A learned pick cannot buy steps, pass over a weak reply's
//! abstention or widen a filter the caller set: it only ever picks among the moves the seeded rule allows.

/// How many steps the choice of the next read may take at each effort, from light to max. Nothing takes one yet: it
/// waits for the body to ask this rule between two rounds of a plan.
pub const POLICY_STEPS: [usize; 5] = [1, 2, 3, 5, 12];

/// A move of the loop of reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NextRead {
    Expand,
    WidenTime,
    Stop,
    Abstain,
}

/// Who chose the move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChosenBy {
    /// The seeded rule.
    Seed,
    /// The learned fit (the Setting `recall.policy.fit`), at the tier the spine names.
    Learned(u8),
}

/// What the rule reads of the reads so far. Every number is a measure of the reply as it stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReadState {
    pub result_count: u8,
    pub top_score_norm: f32,
    pub score_gap_ratio: f32,
    /// How many index reads agree on the top rows.
    pub signal_agreement: u8,
    pub budget_remaining: u8,
    /// The question asks for reasoning over several rows.
    pub complex_reasoning: bool,
}

/// What the caller's input lets the loop do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllowedReads {
    pub expand: bool,
    pub widen_time: bool,
}

/// A state with a measure that is not a number: no move is chosen over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateNotFinite;

/// The reply is enough: rows, a strong top, and either two reads agreeing or a clear lead.
pub fn reply_is_enough(state: &ReadState) -> bool {
    state.result_count > 0 && state.top_score_norm >= 0.5 && (state.signal_agreement >= 2 || state.score_gap_ratio >= 0.15)
}

/// The seeded rule: stop when the reply is enough; abstain when no step is left; expand when allowed and
/// the question needs reasoning or time may not widen; else widen time when allowed; else abstain.
pub fn seeded_next_read(state: &ReadState, allowed: AllowedReads) -> NextRead {
    if reply_is_enough(state) {
        NextRead::Stop
    } else if state.budget_remaining == 0 {
        NextRead::Abstain
    } else if allowed.expand && (state.complex_reasoning || !allowed.widen_time) {
        NextRead::Expand
    } else if allowed.widen_time {
        NextRead::WidenTime
    } else {
        NextRead::Abstain
    }
}

/// The moves a learned choice may pick from, in this order: abstain always; stop only when the reply is
/// enough; expand and widen only when the caller allows them.
pub fn learned_choices(state: &ReadState, allowed: AllowedReads) -> Vec<NextRead> {
    let mut moves = vec![NextRead::Abstain];
    if reply_is_enough(state) {
        moves.push(NextRead::Stop);
    }
    if allowed.expand {
        moves.push(NextRead::Expand);
    }
    if allowed.widen_time {
        moves.push(NextRead::WidenTime);
    }
    moves
}

/// The next move: the seeded rule's, unless learning is on, a step is left and `learned_pick` (the fit,
/// with any random draw it needs taken by the caller) picks one of `learned_choices`. A pick outside them
/// is not taken. `measures` are the state's other measures, which must be numbers too.
pub fn choose_next_read(
    state: &ReadState,
    measures: &[f32],
    allowed: AllowedReads,
    learning_on: bool,
    learned_pick: impl FnOnce(&[NextRead]) -> Option<(NextRead, u8)>,
) -> Result<(NextRead, ChosenBy), StateNotFinite> {
    if !(state.top_score_norm.is_finite() && state.score_gap_ratio.is_finite() && measures.iter().all(|value| value.is_finite())) {
        return Err(StateNotFinite);
    }
    let seeded = (seeded_next_read(state, allowed), ChosenBy::Seed);
    if !learning_on || state.budget_remaining == 0 {
        return Ok(seeded);
    }
    let choices = learned_choices(state, allowed);
    Ok(match learned_pick(&choices) {
        Some((next, tier)) if choices.contains(&next) => (next, ChosenBy::Learned(tier)),
        _ => seeded,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(top: f32, gap: f32, agreement: u8, budget: u8) -> ReadState {
        ReadState { result_count: 3, top_score_norm: top, score_gap_ratio: gap, signal_agreement: agreement, budget_remaining: budget, complex_reasoning: false }
    }

    const BOTH: AllowedReads = AllowedReads { expand: true, widen_time: true };

    #[test]
    fn the_seeded_rule_stops_abstains_expands_or_widens_in_order() {
        assert_eq!(seeded_next_read(&state(0.6, 0.2, 0, 1), BOTH), NextRead::Stop);
        assert_eq!(seeded_next_read(&state(0.6, 0.1, 2, 1), BOTH), NextRead::Stop);
        assert_eq!(seeded_next_read(&state(0.4, 0.9, 3, 0), BOTH), NextRead::Abstain);
        assert_eq!(seeded_next_read(&state(0.4, 0.9, 3, 2), BOTH), NextRead::WidenTime);
        let reasoning = ReadState { complex_reasoning: true, ..state(0.4, 0.9, 3, 2) };
        assert_eq!(seeded_next_read(&reasoning, BOTH), NextRead::Expand);
        assert_eq!(seeded_next_read(&state(0.4, 0.9, 3, 2), AllowedReads { expand: true, widen_time: false }), NextRead::Expand);
        assert_eq!(seeded_next_read(&state(0.4, 0.9, 3, 2), AllowedReads { expand: false, widen_time: false }), NextRead::Abstain);
        let empty = ReadState { result_count: 0, ..state(0.9, 0.9, 3, 2) };
        assert!(!reply_is_enough(&empty));
    }

    #[test]
    fn a_learned_pick_cannot_buy_a_step_or_leave_the_allowed_moves() {
        let weak = state(0.4, 0.0, 0, 2);
        let only_expand = AllowedReads { expand: true, widen_time: false };
        // A pick of stop over a weak reply, or of a move the caller did not allow, is not taken.
        assert_eq!(choose_next_read(&weak, &[], only_expand, true, |_| Some((NextRead::Stop, 1))), Ok((NextRead::Expand, ChosenBy::Seed)));
        assert_eq!(choose_next_read(&weak, &[], only_expand, true, |_| Some((NextRead::WidenTime, 1))), Ok((NextRead::Expand, ChosenBy::Seed)));
        assert_eq!(choose_next_read(&weak, &[], only_expand, true, |_| Some((NextRead::Abstain, 2))), Ok((NextRead::Abstain, ChosenBy::Learned(2))));
        // No step left: the fit is not asked.
        let spent = state(0.4, 0.0, 0, 0);
        assert_eq!(choose_next_read(&spent, &[], BOTH, true, |_| panic!("asked with no step left")), Ok((NextRead::Abstain, ChosenBy::Seed)));
        assert_eq!(choose_next_read(&weak, &[], BOTH, false, |_| panic!("asked with learning off")), Ok((NextRead::WidenTime, ChosenBy::Seed)));
        assert_eq!(learned_choices(&weak, BOTH), vec![NextRead::Abstain, NextRead::Expand, NextRead::WidenTime]);
    }

    #[test]
    fn a_measure_that_is_not_a_number_chooses_nothing() {
        assert_eq!(choose_next_read(&state(f32::NAN, 0.0, 0, 2), &[], BOTH, false, |_| None), Err(StateNotFinite));
        assert_eq!(choose_next_read(&state(0.1, 0.0, 0, 2), &[f32::INFINITY], BOTH, false, |_| None), Err(StateNotFinite));
    }
}
