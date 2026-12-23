//! Signed once-yes approvals (`checkin.once_yes`): cryptographically bind one answerer's
//! single-use approval to one exact held act, consumed at most once in the fold on every machine.

use crate::AskId;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_grant::Reach;
use core_people::PersonId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The kind of signed act by which an answerer approves ONE single held act (`ApproveOnce`).
pub const ACT_ONCE_YES: Name = Name::new("checkin.once_yes");

/// Every kind of signed act whose rule Check-in keeps.
pub const ACT_KINDS: &[Name] = &[ACT_ONCE_YES];

/// Fingerprint purpose for canonical once-yes target operation commitments.
pub const PURPOSE_ONCE_TARGET: Purpose = Purpose::new("checkin.once_target");

/// Signed once-yes payload: binds one answerer's single-use approval to one exact held act.
///
/// Never widens into a standing Grant; the fold on every machine consumes it at most once for
/// the exact matching bound target act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnceYes {
    /// The Check-in ask id settled once.
    pub ask: AskId,
    /// The frozen held act id on the deciding machine.
    pub held_act: Id,
    /// The Gate's canonical effect digest of the held act.
    pub effect: Id,
    /// The single requester authorized to execute this one act.
    pub requester: PersonId,
    /// The verb name of the approved write.
    pub verb: Name,
    /// The exact Grant power required by the approved write (or `setting.key.<K>` for a legacy
    /// `owner_open` ask), evaluated deterministically in every machine's fold without depending
    /// on local pack catalogues.
    pub power: Name,
    /// The vault-level risky `owner_open` Setting key when this is an opening approval,
    /// or `None` for a direct exact-act-power or ordinary Check-in once-yes.
    pub opening_key: Option<Name>,
    /// Normalized reach (`Reach::Vault` or `Reach::At(place)`).
    pub reach: Reach,
    /// Canonical cryptographic commitment to the exact target operation and operands.
    pub target_digest: Id,
    /// True only for a verified sole-Owner caller-program own-proof confirmation.
    pub program: bool,
}

/// One counted signed once-yes in the authority log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountedOnceYes {
    /// The signed act id of this `checkin.once_yes` act (`ActId.0`).
    pub act: Id,
    /// The verified person whose key signed this `checkin.once_yes`.
    pub approver: PersonId,
    /// True when the approver proved live owner-grade Owner standing at `checkin.once_yes`'s
    /// parents.
    pub approver_is_owner: bool,
    /// True when the approver also proved Owner risky step-up (`more_than_a_sign_in`, active
    /// `sudo_mark`, `sign_in_changes_risky_settings`, or `in_the_rooting`) at `checkin.once_yes`'s
    /// parents.
    pub approver_step_up: bool,
    /// The signed payload.
    pub yes: OnceYes,
    /// If consumed by a counted target act in the fold, that target act's `ActId.0`.
    pub spent_by: Option<Id>,
}

/// Folded state of signed once-yes approvals in the authority log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnceYesPart {
    by_act: BTreeMap<Id, CountedOnceYes>,
    by_ask: BTreeMap<AskId, Id>,
    by_held: BTreeMap<Id, Id>,
}

impl OnceYesPart {
    /// Records one verified `checkin.once_yes` act. Each act, ask, and held act may be approved
    /// once at most.
    pub fn record(
        &mut self,
        act: Id,
        approver: PersonId,
        approver_is_owner: bool,
        approver_step_up: bool,
        yes: OnceYes,
    ) -> Result<(), Refusal> {
        if self.by_act.contains_key(&act)
            || self.by_ask.contains_key(&yes.ask)
            || self.by_held.contains_key(&yes.held_act)
        {
            return Err(Refusal::new(
                crate::words::ALREADY_SETTLED,
                "this ask or held act already has a counted once-yes",
            ));
        }
        let ask = yes.ask;
        let held = yes.held_act;
        self.by_act.insert(
            act,
            CountedOnceYes {
                act,
                approver,
                approver_is_owner,
                approver_step_up,
                yes,
                spent_by: None,
            },
        );
        self.by_ask.insert(ask, act);
        self.by_held.insert(held, act);
        Ok(())
    }

    pub fn get(&self, act: &Id) -> Option<&CountedOnceYes> {
        self.by_act.get(act)
    }

    pub fn for_ask(&self, ask: &AskId) -> Option<&CountedOnceYes> {
        self.by_ask.get(ask).and_then(|act| self.by_act.get(act))
    }

    pub fn for_held(&self, held: &Id) -> Option<&CountedOnceYes> {
        self.by_held.get(held).and_then(|act| self.by_act.get(act))
    }

    pub fn all(&self) -> impl Iterator<Item = &CountedOnceYes> {
        self.by_act.values()
    }

    /// Finds the smallest-id unspent counted once-yes satisfying `predicate`.
    pub fn find_unspent(&self, predicate: impl Fn(&CountedOnceYes) -> bool) -> Option<Id> {
        self.by_act
            .values()
            .find(|entry| entry.spent_by.is_none() && predicate(entry))
            .map(|entry| entry.act)
    }

    /// Consumes `once_act` for `by_target_act` at most once. Returns `false` if unknown or already
    /// spent.
    pub fn spend(&mut self, once_act: Id, by_target_act: Id) -> bool {
        let Some(entry) = self.by_act.get_mut(&once_act) else {
            return false;
        };
        if entry.spent_by.is_some() {
            return false;
        }
        entry.spent_by = Some(by_target_act);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tid(label: &str) -> Id {
        Id::of(PURPOSE_ONCE_TARGET, &[label.as_bytes()])
    }

    fn sample(tag: &str) -> OnceYes {
        OnceYes {
            ask: AskId(tid(&format!("ask-{tag}"))),
            held_act: tid(&format!("held-{tag}")),
            effect: tid(&format!("eff-{tag}")),
            requester: PersonId(tid("agent")),
            verb: Name::new("scope.add_to_room"),
            power: Name::new("setting.key.scope.owner_open.add_to_room"),
            opening_key: Some(Name::new("scope.owner_open.add_to_room")),
            reach: Reach::Vault,
            target_digest: tid(&format!("target-{tag}")),
            program: false,
        }
    }

    #[test]
    fn once_yes_part_records_once_per_ask_and_held_act_and_spends_at_most_once() {
        let mut part = OnceYesPart::default();
        let owner = PersonId(tid("owner"));
        let y1 = sample("one");
        let a1 = tid("act-1");
        part.record(a1, owner, true, true, y1.clone()).unwrap();

        // Duplicate act, ask, or held act is refused.
        assert_eq!(
            part.record(a1, owner, true, true, sample("other"))
                .unwrap_err()
                .word,
            crate::words::ALREADY_SETTLED
        );
        let mut same_ask = sample("two");
        same_ask.ask = y1.ask;
        assert_eq!(
            part.record(tid("act-2"), owner, true, true, same_ask)
                .unwrap_err()
                .word,
            crate::words::ALREADY_SETTLED
        );
        let mut same_held = sample("three");
        same_held.held_act = y1.held_act;
        assert_eq!(
            part.record(tid("act-3"), owner, true, true, same_held)
                .unwrap_err()
                .word,
            crate::words::ALREADY_SETTLED
        );

        // Single-use consumption.
        assert_eq!(part.find_unspent(|e| e.yes == y1), Some(a1));
        assert!(part.spend(a1, tid("target-act-1")));
        assert!(!part.spend(a1, tid("target-act-2")));
        assert_eq!(part.find_unspent(|e| e.yes == y1), None);
        assert_eq!(
            part.for_ask(&y1.ask).and_then(|e| e.spent_by),
            Some(tid("target-act-1"))
        );
    }
}
