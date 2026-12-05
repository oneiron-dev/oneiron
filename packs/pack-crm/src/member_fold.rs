// PORTED FROM crates/oneiron/src/campaign/enrollment/reconcile.rs @ fc850abbb26
//! One effective membership for each person and campaign (FIX 9663, 9664, 10221), folded from the admitted live
//! heads of `crm.member` on that person, and the rule that reconciles one intake (a saved query's change or an
//! enrolment by hand) against it.
//!
//! A campaign keeps no list of people (CRM-I1). The fold keeps what the membership holds: the state where the
//! person's own pause, suppression or exit governs, each channel with its basis and the sender that stays, and the
//! isolation of the oldest head. Only a new channel appends, and a head isolated otherwise adds no channel, so one
//! source's scope never widens another's. Which heads are admitted (an approved or automatic claim, not a pending
//! one) is the spine's read; the fold is handed those alone.

use std::collections::BTreeSet;

use core_pack_api::base::Id;

/// A membership's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberState {
    Enrolled,
    /// Wakes at or after `until`, or at a new trigger when `new_trigger` is `Some(true)`.
    Paused { until: Option<u64>, new_trigger: Option<bool> },
    /// Left; a later entry is a new epoch, never a resurrection.
    Exited,
    /// Held out by a stop: holds against every intake.
    Suppressed,
}

impl MemberState {
    /// The fold's order across heads: the person's own suppression and pause dominate, and an exit yields to a
    /// membership another source holds.
    pub const fn fold_rank(self) -> u8 {
        match self {
            MemberState::Exited => 0,
            MemberState::Enrolled => 1,
            MemberState::Paused { .. } => 2,
            MemberState::Suppressed => 3,
        }
    }
}

/// One channel of a membership, with its basis for contact and the sender that stays with the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberChannel {
    pub channel: String,
    pub basis_evidence: Id,
    pub sender_ref: Id,
}

/// Where a membership a saved query made came from: the query and the epoch of its `savedquery.change` (an opaque
/// id, one for each entry; never ordered or counted). The old form's evidence hash and numbered epoch are gone with
/// saved-query's published change form. // NAMES[saved-query]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberDerivation {
    pub source_query: Id,
    pub epoch: Id,
}

/// The value of a `crm.member` claim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberValue {
    pub campaign: Id,
    pub state: MemberState,
    pub channels: Vec<MemberChannel>,
    /// `None` for a membership made by hand.
    pub derivation: Option<MemberDerivation>,
}

/// One admitted live head as the spine read it. `isolation` is whatever says who may read the claim (its place
/// and scope): heads compare it for equality only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberHead<S> {
    pub key: Id,
    pub value: MemberValue,
    pub isolation: S,
    /// When the head's state began.
    pub since: u64,
}

/// The person's effective membership in one campaign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectiveMember<S> {
    /// Every head folded, in key order: a replacement supersedes each of them in the batch that lands it.
    pub heads: Vec<Id>,
    /// The oldest head's value, its state folded across every head, the channels of every head isolated as the
    /// oldest one appended in key order, and the newest derivation any head carries.
    pub value: MemberValue,
    /// The oldest head's isolation, which a replacement keeps.
    pub isolation: S,
    /// When the folded state began: the start of the head carrying it.
    pub since: u64,
}

/// Most heads one fold takes: a ceiling that keeps the process alive, no policy.
pub const HEADS_CEILING: usize = 4_096;

/// A channel token as stored: trimmed, ASCII lower case.
pub fn normalize_token(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

/// The admitted heads folded into one membership; `None` when there is none. Heads are taken in key order
/// whatever order they arrive in, so the same rows give the same membership. `Err` names the ceiling.
pub fn fold_member_heads<S: Eq>(mut heads: Vec<MemberHead<S>>) -> Result<Option<EffectiveMember<S>>, &'static str> {
    if heads.len() > HEADS_CEILING {
        return Err("crm.member heads are over the ceiling of 4096 for one person and campaign");
    }
    heads.sort_by(|a, b| a.key.cmp(&b.key));
    let mut rows = heads.into_iter();
    let Some(first) = rows.next() else { return Ok(None) };
    let mut effective =
        EffectiveMember { heads: vec![first.key], value: first.value, isolation: first.isolation, since: first.since };
    let mut held = held_channels(&effective.value.channels);
    for other in rows {
        effective.heads.push(other.key);
        if other.value.state.fold_rank() > effective.value.state.fold_rank() {
            effective.value.state = other.value.state;
            effective.since = other.since;
        }
        if other.value.derivation.is_some() {
            effective.value.derivation = other.value.derivation;
        }
        if other.isolation == effective.isolation {
            merge_channels(&mut effective.value.channels, &mut held, &other.value.channels);
        }
    }
    Ok(Some(effective))
}

/// A saved query's change: the person entered or left its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryTransition {
    Entered,
    Exited,
}

/// Where an intake comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntakeSource {
    Query { query_ref: Id, transition: QueryTransition, detected_at: u64 },
    Manual,
}

/// What a reconciliation lets the intake do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reconciled {
    /// The intake's own state lands.
    Applied,
    /// The intake's provenance and new channels land; the membership's own state holds.
    RecordedOnly,
    /// As `RecordedOnly`, for a pause whose wake falls due at this moment.
    DeferredUntil(u64),
}

/// One reconciled membership value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reconciliation {
    /// The value the replacement head carries.
    pub value: MemberValue,
    pub outcome: Reconciled,
    /// When a kept state began; `None` when the intake's own state landed.
    pub kept_since: Option<u64>,
    /// A foreign query's exit that landed only as a record: its derivation, kept beside the state-owning one
    /// (FIX 9664).
    pub recorded_exit: Option<MemberDerivation>,
}

/// Reconciles one intake against the effective membership, at the moment `now`.
///
/// With no membership the intake lands as it is. Otherwise the membership's value is the base: the intake's new
/// channels append; a query's derivation replaces the head's, except a foreign exit's that lands only as a record.
/// The state: a suppression holds against every intake; an intake by hand keeps any state but enrolled (FIX
/// 10221); a query's exit applies only to a membership that query derived and that is enrolled or exited; a
/// query's entry re-enters an exited membership and refreshes an enrolled one; on a pause it lands only once the
/// wake is met (its date has come, or it waits on a new trigger and this change was detected after the pause). An
/// unmet dated wake defers to its date; a wake on a trigger alone waits for a real later trigger.
pub fn reconcile_intake<S>(
    effective: Option<&EffectiveMember<S>>,
    incoming: &MemberValue,
    source: IntakeSource,
    now: u64,
) -> Reconciliation {
    let Some(effective) = effective else {
        return Reconciliation { value: incoming.clone(), outcome: Reconciled::Applied, kept_since: None, recorded_exit: None };
    };
    let mut value = effective.value.clone();
    let mut held = held_channels(&value.channels);
    merge_channels(&mut value.channels, &mut held, &incoming.channels);
    let derived_here = |query_ref: Id| value_derived_by(&effective.value, query_ref);
    let outcome = match (source, effective.value.state) {
        (_, MemberState::Suppressed) => Reconciled::RecordedOnly,
        (IntakeSource::Manual, MemberState::Enrolled) => Reconciled::Applied,
        (IntakeSource::Manual, _) => Reconciled::RecordedOnly,
        (
            IntakeSource::Query { query_ref, transition: QueryTransition::Exited, .. },
            MemberState::Enrolled | MemberState::Exited,
        ) if derived_here(query_ref) => Reconciled::Applied,
        (IntakeSource::Query { transition: QueryTransition::Exited, .. }, _) => Reconciled::RecordedOnly,
        (IntakeSource::Query { detected_at, .. }, MemberState::Paused { until, new_trigger }) => {
            let due = until.is_some_and(|at| now >= at);
            let triggered = new_trigger == Some(true) && detected_at > effective.since;
            match until {
                _ if due || triggered => Reconciled::Applied,
                Some(at) => Reconciled::DeferredUntil(at),
                None => Reconciled::RecordedOnly,
            }
        }
        (IntakeSource::Query { .. }, _) => Reconciled::Applied,
    };
    // A foreign exit that only records never takes the derivation: the owning query's later exit must still close
    // the membership, and the exiting query's next exit must not.
    let mut recorded_exit = None;
    if let IntakeSource::Query { query_ref, transition, .. } = source {
        if transition == QueryTransition::Exited && outcome == Reconciled::RecordedOnly && !derived_here(query_ref) {
            recorded_exit.clone_from(&incoming.derivation);
        } else {
            value.derivation.clone_from(&incoming.derivation);
        }
    }
    let kept_since = if outcome == Reconciled::Applied {
        value.state = incoming.state;
        None
    } else {
        Some(effective.since)
    };
    Reconciliation { value, outcome, kept_since, recorded_exit }
}

/// Whether `query_ref` derived the state-owning head of a membership.
pub fn value_derived_by(value: &MemberValue, query_ref: Id) -> bool {
    value.derivation.as_ref().is_some_and(|derivation| derivation.source_query == query_ref)
}

fn held_channels(channels: &[MemberChannel]) -> BTreeSet<String> {
    channels.iter().map(|row| normalize_token(&row.channel)).collect()
}

/// Appends each row of `incoming` whose normalized channel is not held. A held row keeps its basis and its sender:
/// a dead sender is replaced only by the explicit restart route.
fn merge_channels(into: &mut Vec<MemberChannel>, held: &mut BTreeSet<String>, incoming: &[MemberChannel]) {
    for row in incoming {
        let channel = normalize_token(&row.channel);
        if held.insert(channel.clone()) {
            into.push(MemberChannel { channel, basis_evidence: row.basis_evidence, sender_ref: row.sender_ref });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("crm.test");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    fn channel(name: &str, sender: u8) -> MemberChannel {
        MemberChannel { channel: name.into(), basis_evidence: id(200), sender_ref: id(sender) }
    }

    fn derivation(query: u8, epoch: u8) -> MemberDerivation {
        MemberDerivation { source_query: id(query), epoch: id(epoch.wrapping_add(128)) }
    }

    fn value(state: MemberState, channels: Vec<MemberChannel>, derivation: Option<MemberDerivation>) -> MemberValue {
        MemberValue { campaign: id(50), state, channels, derivation }
    }

    fn head(key: u8, state: MemberState, since: u64) -> MemberHead<u8> {
        MemberHead { key: id(key), value: value(state, vec![channel("email", 1)], None), isolation: 0, since }
    }

    fn effective(state: MemberState, derivation: Option<MemberDerivation>, since: u64) -> EffectiveMember<u8> {
        EffectiveMember { heads: vec![id(1)], value: value(state, vec![channel("email", 1)], derivation), isolation: 0, since }
    }

    fn query(q: u8, transition: QueryTransition, detected_at: u64) -> IntakeSource {
        IntakeSource::Query { query_ref: id(q), transition, detected_at }
    }

    fn state() -> impl Strategy<Value = MemberState> {
        prop_oneof![
            Just(MemberState::Enrolled),
            Just(MemberState::Exited),
            Just(MemberState::Suppressed),
            (proptest::option::of(0u64..100), proptest::option::of(any::<bool>()))
                .prop_map(|(until, new_trigger)| MemberState::Paused { until, new_trigger }),
        ]
    }

    #[test]
    fn fix_9663_one_suppressed_head_and_one_enrolled_read_as_suppressed() {
        let folded = fold_member_heads(vec![head(2, MemberState::Enrolled, 5), head(1, MemberState::Suppressed, 9)])
            .unwrap()
            .unwrap();
        assert_eq!(folded.value.state, MemberState::Suppressed);
        assert_eq!(folded.since, 9);
        assert_eq!(folded.heads.len(), 2);
        assert_eq!(fold_member_heads::<u8>(vec![]), Ok(None));
    }

    #[test]
    fn a_head_isolated_otherwise_adds_no_channel_and_a_held_channel_keeps_its_sender() {
        let mut other = head(2, MemberState::Enrolled, 1);
        other.value.channels = vec![channel(" EMAIL ", 9), channel("slack", 9)];
        let mut foreign = head(3, MemberState::Enrolled, 1);
        foreign.isolation = 7;
        foreign.value.channels = vec![channel("line", 9)];
        let folded = fold_member_heads(vec![head(1, MemberState::Enrolled, 1), other, foreign]).unwrap().unwrap();
        assert_eq!(folded.value.channels, vec![channel("email", 1), channel("slack", 9)]);
    }

    #[test]
    fn fix_10221_a_manual_intake_keeps_every_state_but_enrolled() {
        let incoming = value(MemberState::Enrolled, vec![channel("slack", 3)], None);
        for held in [MemberState::Exited, MemberState::Suppressed, MemberState::Paused { until: Some(5), new_trigger: None }] {
            let r = reconcile_intake(Some(&effective(held, None, 4)), &incoming, IntakeSource::Manual, 10);
            assert_eq!((r.outcome, r.value.state, r.kept_since), (Reconciled::RecordedOnly, held, Some(4)));
            assert_eq!(r.value.channels.len(), 2, "a new channel still appends");
        }
        let r = reconcile_intake(Some(&effective(MemberState::Enrolled, None, 4)), &incoming, IntakeSource::Manual, 10);
        assert_eq!(r.outcome, Reconciled::Applied);
    }

    #[test]
    fn fix_9664_a_foreign_exit_is_recorded_and_the_owning_query_exit_applies() {
        let owned = effective(MemberState::Enrolled, Some(derivation(7, 1)), 4);
        let foreign_exit = value(MemberState::Exited, vec![], Some(derivation(8, 3)));
        let r = reconcile_intake(Some(&owned), &foreign_exit, query(8, QueryTransition::Exited, 9), 10);
        assert_eq!((r.outcome, r.value.state), (Reconciled::RecordedOnly, MemberState::Enrolled));
        assert_eq!(r.value.derivation, Some(derivation(7, 1)));
        assert_eq!(r.recorded_exit, Some(derivation(8, 3)));
        let own_exit = value(MemberState::Exited, vec![], Some(derivation(7, 2)));
        let r = reconcile_intake(Some(&owned), &own_exit, query(7, QueryTransition::Exited, 9), 10);
        assert_eq!((r.outcome, r.value.state, r.recorded_exit), (Reconciled::Applied, MemberState::Exited, None));
        assert_eq!(r.value.derivation, Some(derivation(7, 2)));
        // An exit never ends a pause, even the owning query's.
        let paused = effective(MemberState::Paused { until: None, new_trigger: None }, Some(derivation(7, 1)), 4);
        let r = reconcile_intake(Some(&paused), &own_exit, query(7, QueryTransition::Exited, 9), 10);
        assert_eq!(r.outcome, Reconciled::RecordedOnly);
    }

    #[test]
    fn an_entry_on_a_pause_waits_for_its_wake() {
        let entry = value(MemberState::Enrolled, vec![], Some(derivation(7, 2)));
        let dated = effective(MemberState::Paused { until: Some(20), new_trigger: None }, None, 4);
        let r = reconcile_intake(Some(&dated), &entry, query(7, QueryTransition::Entered, 9), 10);
        assert_eq!(r.outcome, Reconciled::DeferredUntil(20));
        let r = reconcile_intake(Some(&dated), &entry, query(7, QueryTransition::Entered, 9), 20);
        assert_eq!((r.outcome, r.value.state), (Reconciled::Applied, MemberState::Enrolled));
        let trigger = effective(MemberState::Paused { until: None, new_trigger: Some(true) }, None, 4);
        let r = reconcile_intake(Some(&trigger), &entry, query(7, QueryTransition::Entered, 4), 10);
        assert_eq!(r.outcome, Reconciled::RecordedOnly, "a change detected at the pause is no later trigger");
        let r = reconcile_intake(Some(&trigger), &entry, query(7, QueryTransition::Entered, 5), 10);
        assert_eq!(r.outcome, Reconciled::Applied);
        let exited = effective(MemberState::Exited, Some(derivation(7, 1)), 4);
        let r = reconcile_intake(Some(&exited), &entry, query(7, QueryTransition::Entered, 5), 10);
        assert_eq!((r.outcome, r.value.derivation), (Reconciled::Applied, Some(derivation(7, 2))));
        let none = reconcile_intake::<u8>(None, &entry, query(7, QueryTransition::Entered, 5), 10);
        assert_eq!((none.outcome, none.value), (Reconciled::Applied, entry));
    }

    proptest! {
        #[test]
        fn the_fold_takes_the_highest_rank_whatever_the_order_heads_arrive_in(
            states in proptest::collection::vec(state(), 1..8), rotate in 0usize..8,
        ) {
            let heads: Vec<_> = states.iter().enumerate().map(|(n, s)| head(n as u8, *s, n as u64)).collect();
            let mut turned = heads.clone();
            turned.rotate_left(rotate % heads.len());
            let a = fold_member_heads(heads).unwrap().unwrap();
            let b = fold_member_heads(turned).unwrap().unwrap();
            prop_assert_eq!(&a, &b);
            let top = states.iter().map(|s| s.fold_rank()).max().unwrap();
            prop_assert_eq!(a.value.state.fold_rank(), top);
        }

        #[test]
        fn a_suppression_holds_against_every_intake(incoming in state(), exit in any::<bool>(), manual in any::<bool>()) {
            let held = effective(MemberState::Suppressed, Some(derivation(7, 1)), 4);
            let transition = if exit { QueryTransition::Exited } else { QueryTransition::Entered };
            let source = if manual { IntakeSource::Manual } else { query(7, transition, 9) };
            let r = reconcile_intake(Some(&held), &value(incoming, vec![], None), source, 100);
            prop_assert_eq!(r.value.state, MemberState::Suppressed);
            prop_assert_eq!(r.outcome, Reconciled::RecordedOnly);
        }
    }
}
