// PORTED FROM crates/oneiron/src/merge_queue/survivors.rs @ fc850abbb26
//! The survivors of a quarantined batch: decided once, for a person or for the queue's own step.
//! Rules over values: no row, no view, no clock and no Setting inside.

use crate::forms::BatchState;
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeSet;

/// Who asks for a quarantined batch's survivors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurvivorCaller {
    /// A person's call.
    Person,
    /// The queue's own step.
    Step,
}

/// Why a survivor formation wrote no disposition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurvivorRefusal {
    /// The source is not quarantined.
    NotQuarantined,
    /// A landing or a roll-back in flight is settled first.
    NeedsRecovery,
    /// The head or green moved past the source's base: its survivors need a newly reviewed proposal; nothing rebases.
    NeedsNewBase,
}

/// The one disposition of a quarantined batch's survivors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurvivorLink {
    /// They were queued again in this batch.
    Batch(Id),
    /// Every member was quarantined: there is no survivor.
    Empty,
}

/// What one survivor formation answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurvivorFormation {
    /// The source's one disposition, and the survivors in the source's order. `written` is false when an earlier
    /// call kept it.
    Decided { link: SurvivorLink, survivors: Vec<Id>, written: bool },
    /// No disposition was written.
    Refused(SurvivorRefusal),
}

/// What a formation reads of its source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuarantinedSource {
    pub state: BatchState,
    /// The head the source was staged on.
    pub base: Id,
    /// For a later batch of a split request: the green commit its request's members were pinned to. Green moves on
    /// as the batches before it settle, and its members stay pinned there. `None` for a batch that follows none.
    pub pinned_green: Option<Id>,
    pub proposals: Vec<Id>,
    /// The green commit each proposal was reviewed on, in the order of `proposals`.
    pub reviewed_green: Vec<Id>,
    pub quarantined: Vec<Id>,
    pub disposition: Option<SurvivorLink>,
    /// A landing or a roll-back of the repository has started and is not settled.
    pub effect_in_flight: bool,
}

/// Decides a quarantined batch's survivors once: a survivor has at most one disposition. `survivors_batch` is the
/// id the new batch takes when one is formed; `head` and `green` are the pointers now.
///
/// In order: a source not quarantined (or with no quarantined member) refuses; a kept disposition answers again; an
/// effect in flight refuses; no survivor is `Empty`; a head past the source's base refuses, and so does a survivor
/// reviewed on another green than the pin (the source's own pin for a later batch of a split request, else the
/// green pointer now): nothing rebases; else the survivors, in the source's order, are queued in `survivors_batch`.
/// A person's call and the step's decide alike: the old person's checks of a live checkout have no counterpart here.
pub fn form_survivors(source: &QuarantinedSource, caller: SurvivorCaller, head: Id, green: Id, survivors_batch: Id) -> SurvivorFormation {
    let _ = caller;
    // A quarantine names at least one member; a quarantined batch with none was never diagnosed (the old code
    // answered a corrupted index), and requeuing all of it would stage the red batch again.
    if source.state != BatchState::Quarantined || source.quarantined.is_empty() {
        return SurvivorFormation::Refused(SurvivorRefusal::NotQuarantined);
    }
    let quarantined: BTreeSet<&Id> = source.quarantined.iter().collect();
    let survivors: Vec<Id> = source.proposals.iter().filter(|id| !quarantined.contains(id)).copied().collect();
    if let Some(link) = source.disposition {
        return SurvivorFormation::Decided { link, survivors, written: false };
    }
    if source.effect_in_flight {
        return SurvivorFormation::Refused(SurvivorRefusal::NeedsRecovery);
    }
    if survivors.is_empty() {
        return SurvivorFormation::Decided { link: SurvivorLink::Empty, survivors, written: true };
    }
    let pin = source.pinned_green.unwrap_or(green);
    // A survivor whose reviewed green is not at hand was reviewed on no known commit: it needs a new base too.
    let reviewed_on_the_pin = source.proposals.iter().enumerate().filter(|(_, id)| !quarantined.contains(id)).all(|(index, _)| source.reviewed_green.get(index) == Some(&pin));
    if head != source.base || !reviewed_on_the_pin {
        return SurvivorFormation::Refused(SurvivorRefusal::NeedsNewBase);
    }
    SurvivorFormation::Decided { link: SurvivorLink::Batch(survivors_batch), survivors, written: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Id {
        Id::of(crate::purposes::BATCH, &[&[n]])
    }

    fn source() -> QuarantinedSource {
        QuarantinedSource { state: BatchState::Quarantined, base: id(0), pinned_green: None, proposals: vec![id(3), id(1), id(2)], reviewed_green: vec![id(0), id(0), id(0)], quarantined: vec![id(1)], disposition: None, effect_in_flight: false }
    }

    fn form(source: &QuarantinedSource, head: Id, green: Id) -> SurvivorFormation {
        form_survivors(source, SurvivorCaller::Step, head, green, id(9))
    }

    #[test]
    fn survivors_keep_the_sources_order_and_are_decided_once_fix_4362() {
        let formed = form(&source(), id(0), id(0));
        assert_eq!(
            formed,
            SurvivorFormation::Decided {
                link: SurvivorLink::Batch(id(9)),
                survivors: vec![id(3), id(2)],
                written: true
            }
        );
        assert_eq!(
            form_survivors(&source(), SurvivorCaller::Person, id(0), id(0), id(9)),
            formed,
            "a person's call decides alike"
        );
        // A kept disposition answers again and writes nothing, whatever moved since.
        let kept = QuarantinedSource {
            disposition: Some(SurvivorLink::Batch(id(8))),
            effect_in_flight: true,
            ..source()
        };
        assert_eq!(
            form(&kept, id(5), id(6)),
            SurvivorFormation::Decided {
                link: SurvivorLink::Batch(id(8)),
                survivors: vec![id(3), id(2)],
                written: false
            }
        );
        let all = QuarantinedSource {
            quarantined: vec![id(1), id(2), id(3)],
            ..source()
        };
        assert_eq!(
            form(&all, id(5), id(6)),
            SurvivorFormation::Decided {
                link: SurvivorLink::Empty,
                survivors: Vec::new(),
                written: true
            }
        );
    }

    #[test]
    fn a_formation_refuses_in_the_old_order_and_nothing_rebases_fix_4362() {
        let unsettled = QuarantinedSource { state: BatchState::Staged, effect_in_flight: true, ..source() };
        assert_eq!(form(&unsettled, id(5), id(5)), SurvivorFormation::Refused(SurvivorRefusal::NotQuarantined));
        let undiagnosed = QuarantinedSource { quarantined: Vec::new(), ..source() };
        assert_eq!(form(&undiagnosed, id(0), id(0)), SurvivorFormation::Refused(SurvivorRefusal::NotQuarantined));
        let in_flight = QuarantinedSource { effect_in_flight: true, ..source() };
        assert_eq!(form(&in_flight, id(5), id(5)), SurvivorFormation::Refused(SurvivorRefusal::NeedsRecovery));
        assert_eq!(form(&source(), id(5), id(0)), SurvivorFormation::Refused(SurvivorRefusal::NeedsNewBase));
        assert_eq!(form(&source(), id(0), id(5)), SurvivorFormation::Refused(SurvivorRefusal::NeedsNewBase));
    }

    /// The old rule's second half: every survivor was reviewed on the pin. A first batch is pinned to the green
    /// pointer now; a later batch of a split request keeps its request's pin while green moves on.
    #[test]
    fn a_survivor_reviewed_on_another_green_than_the_pin_needs_a_new_base_and_a_later_batch_of_a_split_request_keeps_its_pin() {
        // A first batch: one survivor was reviewed on another commit than the one green names now.
        let strayed = QuarantinedSource { reviewed_green: vec![id(0), id(0), id(7)], ..source() };
        assert_eq!(form(&strayed, id(0), id(0)), SurvivorFormation::Refused(SurvivorRefusal::NeedsNewBase));
        // The quarantined member's own review does not count: it is no survivor.
        let only_the_bad_one = QuarantinedSource { reviewed_green: vec![id(0), id(7), id(0)], ..source() };
        assert!(matches!(form(&only_the_bad_one, id(0), id(0)), SurvivorFormation::Decided { written: true, .. }));
        // A later batch of a split request: staged on the head its predecessor landed (4), pinned to the request's
        // green (0). Green has moved on to that landed head; the survivors stay pinned and are queued again.
        let later = QuarantinedSource { base: id(4), pinned_green: Some(id(0)), ..source() };
        assert_eq!(form(&later, id(4), id(4)), SurvivorFormation::Decided { link: SurvivorLink::Batch(id(9)), survivors: vec![id(3), id(2)], written: true });
        // The same batch without its pin would be refused: green is no longer the commit its members were reviewed on.
        assert_eq!(form(&QuarantinedSource { pinned_green: None, ..later.clone() }, id(4), id(4)), SurvivorFormation::Refused(SurvivorRefusal::NeedsNewBase));
        // And a head that moved past the later batch's base refuses it, pin or no pin.
        assert_eq!(form(&later, id(5), id(4)), SurvivorFormation::Refused(SurvivorRefusal::NeedsNewBase));
        // A reviewed green that is not at hand is no review on the pin.
        assert_eq!(form(&QuarantinedSource { reviewed_green: vec![id(0)], ..source() }, id(0), id(0)), SurvivorFormation::Refused(SurvivorRefusal::NeedsNewBase));
    }
}
