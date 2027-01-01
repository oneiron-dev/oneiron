//! `compute.rent.look_up`: what became of the box of a key. A box that no listing shows is gone, or was never made,
//! only on proof.

use super::account::Bound;
use super::{Entry, answer, unreadable};
use crate::forms::{About, RequestRow};
use crate::wire::{self, BoxSeen, Boxes};
use crate::{guard, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;
use forms_compute::V1;
use forms_compute::kit::{label, moment};
use forms_compute::names::words as said;
use forms_compute::rent::{
    BoxPhase, LookUp, LookupReply, RentState, ResourceKind, ResourceRef, UpOutcome,
};

/// A create leaves well within this time of its act.
pub(super) const LEAVES_WITHIN_MS: u64 = 60_000;

/// How far Daytona's clock may run before this one.
const SKEW_MS: u64 = 5_000;

impl Entry<'_> {
    pub(super) fn look_up(&self, ask: LookUp) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        // What another organization lists says nothing of this one's boxes.
        self.key_of(&bound)?;
        let name = label::key_label(&ask.create_key);
        let far = self.read(&bound, wire::boxes())?;
        let listed = wire::boxes_seen(&far).ok_or_else(|| unreadable("Daytona's boxes"))?;
        let row = self.request(&ask.create_key).map(|(_, row)| row);
        let elsewhere = (row.as_ref()).is_some_and(|row| row.about.account() != ask.ctx.account);
        let named: Vec<&BoxSeen> = listed
            .boxes
            .iter()
            .filter(|one| one.lease_tag == name)
            .collect();
        let state = match named.as_slice() {
            [one] if one.vault_tag == bound.tag => match &row {
                Some(row) => self.state_of(one, row),
                // Our labels, and no create of this vault's rows: nobody takes it up.
                None => RentState::CannotTell {
                    word: said::UNKNOWN_RESOURCE,
                },
            },
            [] if !listed.whole => RentState::CannotTell {
                word: said::PARTIAL_READING,
            },
            // The create of this key left under another account: this one's listing says nothing of it.
            [] if elsewhere => RentState::CannotTell {
                word: said::UNKNOWN_RESOURCE,
            },
            [] => self.not_listed(&ask, row.as_ref()),
            // Under another vault's tag, or more than one: it may be ours and may bill.
            _ => RentState::CannotTell {
                word: words::NOT_ITS_OWN,
            },
        };
        let reply = LookupReply {
            v: V1,
            state,
            as_of: self.cx.at,
            whole: listed.whole,
            evidence: wire::evidence(&far.body),
        };
        answer(&reply, Batch::new())
    }

    /// Every box of the organization, as one listing shows them.
    pub(super) fn listing(&self, bound: &Bound) -> Result<Boxes, Refusal> {
        let far = self.read(bound, wire::boxes())?;
        wire::boxes_seen(&far).ok_or_else(|| unreadable("Daytona's boxes"))
    }

    /// A whole listing has no box of the key. A box that is known to have stood is gone. Of a create that nobody can
    /// confirm the listing alone proves nothing: the box may have come and gone.
    fn not_listed(&self, ask: &LookUp, row: Option<&RequestRow>) -> RentState {
        let gone = RentState::Gone {
            at: self.cx.at,
            billed_ms: None,
        };
        let Some(row) = row else {
            // No create of this key ever left this vault.
            return RentState::NeverCreated;
        };
        match row.told {
            Some(UpOutcome::DefinitelyUnsent | UpOutcome::RejectedFinal) => RentState::NeverCreated,
            _ if row.sandbox.is_some() || ask.resource.is_some() => gone,
            None if self.is_new(row) => RentState::Requested,
            _ => RentState::CannotTell {
                word: said::NOT_CONFIRMED,
            },
        }
    }

    /// A create that was asked for just now, and may not have left yet.
    fn is_new(&self, row: &RequestRow) -> bool {
        let old = moment::after(row.asked_at, LEAVES_WITHIN_MS);
        old.is_some_and(|old| self.cx.at < old)
    }

    fn state_of(&self, one: &BoxSeen, row: &RequestRow) -> RentState {
        let Some(effect) = row.about.effect() else {
            return RentState::CannotTell {
                word: said::UNKNOWN_RESOURCE,
            };
        };
        if !as_offered(one, &row.about) {
            return RentState::CannotTell {
                word: words::NOT_AS_OFFERED,
            };
        }
        let resource = resource(one, row.about.create_key(), effect);
        // Daytona says when a box was made and last touched, and not since when it is stopped.
        let since = one.touched.or(one.created).unwrap_or(row.asked_at);
        match one.phase {
            BoxPhase::Starting => RentState::Starting { resource },
            BoxPhase::Running => RentState::Up {
                resource,
                address: format!("{}@{}", one.id, wire::PROXY),
                started_at: one.created.unwrap_or(row.asked_at),
            },
            // It is not gone: its disk still bills.
            BoxPhase::Stopped => RentState::Stopped { resource, since },
            BoxPhase::Deleting => RentState::Stopping { resource },
            BoxPhase::Unknown => RentState::CannotTell {
                word: said::IN_DOUBT,
            },
        }
    }
}

/// Whether the box is the one that was priced: it ends as it was asked to, has the size and was made in time, and is
/// shown to nobody. What it does not say is not taken for yes.
pub(super) fn as_offered(one: &BoxSeen, about: &About) -> bool {
    let About::Create {
        size, accept_by, ..
    } = about
    else {
        return false;
    };
    let stop = guard::stop_minutes(&guard::TERMINATION);
    let made_in_time = |at| moment::between(*accept_by, at).is_none_or(|late| late <= SKEW_MS);
    one.stop_minutes.is_some()
        && one.stop_minutes == stop
        && one.delete_minutes == Some(0)
        && one.public == Some(false)
        && one.size == Some(*size)
        && one.created.is_some_and(made_in_time)
}

/// Daytona gives no id twice, so the id is the incarnation too.
pub(super) fn resource(one: &BoxSeen, create_key: Id, original_effect: Id) -> ResourceRef {
    ResourceRef {
        kind: ResourceKind::Box,
        id: one.id.clone(),
        incarnation: one.id.clone(),
        owner_tag: one.vault_tag.clone(),
        create_key,
        original_effect,
    }
}
