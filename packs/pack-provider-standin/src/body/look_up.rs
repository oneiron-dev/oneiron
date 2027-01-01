//! `compute.rent.look_up`: what became of the box of a key. What a listing does not show is absent only on proof.

use super::{Entry, answer, evidence, unreadable};
use crate::forms::RequestRow;
use crate::wire::{self, BoxSeen};
use crate::words;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Batch;
use forms_compute::V1;
use forms_compute::kit::{label, moment};
use forms_compute::names::words as said;
use forms_compute::rent::{
    BoxPhase, LookUp, LookupReply, RentState, ResourceKind, ResourceRef, UpOutcome,
};

/// A create leaves well within this time of its act.
const LEAVES_WITHIN_MS: u64 = 60_000;

impl Entry<'_> {
    pub(super) fn look_up(&self, ask: LookUp) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        let name = label::key_label(&ask.create_key);
        let far = self.get(bound.with_login(wire::boxes(&name)))?;
        let listed = wire::boxes_seen(&far).ok_or_else(|| unreadable("the service's boxes"))?;
        let row = self.request(&ask.create_key).map(|(_, row)| row);
        let mut proof = evidence(&far.body);
        let state = match listed.boxes.as_slice() {
            [one] if one.vault_tag == bound.tag && one.lease_tag == name => {
                let effect = row.as_ref().and_then(|row| row.about.effect());
                match effect {
                    Some(effect) => state_of(one, resource(one, ask.create_key, effect)),
                    None => RentState::CannotTell {
                        word: said::UNKNOWN_RESOURCE,
                    },
                }
            }
            [] if !listed.whole => RentState::CannotTell {
                word: said::PARTIAL_READING,
            },
            [] => match &row {
                // It may not have left yet: nothing proves anything of it.
                Some(row) if row.told.is_none() && self.is_new(row) => RentState::Requested,
                Some(row) if row.told == Some(UpOutcome::DefinitelyUnsent) => {
                    RentState::NeverCreated
                }
                _ => {
                    let (state, word) = self.gone(&bound, &name)?;
                    proof = word;
                    state
                }
            },
            _ => RentState::Refused {
                word: words::NOT_ITS_OWN,
            },
        };
        let reply = LookupReply {
            v: V1,
            state,
            as_of: listed.as_of,
            whole: listed.whole,
            evidence: proof,
        };
        answer(&reply, Batch::new())
    }
}

impl Entry<'_> {
    /// A create that was asked for just now. The core says nothing of a create under a hold that it cannot tell the end
    /// of: the word on an older one is the service's own.
    fn is_new(&self, row: &RequestRow) -> bool {
        let old = moment::after(row.asked_at, LEAVES_WITHIN_MS);
        old.is_some_and(|old| self.cx.at < old)
    }
}

pub(super) fn resource(
    one: &BoxSeen,
    create_key: core_pack_api::base::fingerprint::Id,
    original_effect: core_pack_api::base::fingerprint::Id,
) -> ResourceRef {
    ResourceRef {
        kind: ResourceKind::Box,
        id: one.id.clone(),
        incarnation: one.incarnation.clone(),
        owner_tag: one.vault_tag.clone(),
        create_key,
        original_effect,
    }
}

fn state_of(one: &BoxSeen, resource: ResourceRef) -> RentState {
    let since = one.since.unwrap_or(Moment(0));
    match one.phase {
        BoxPhase::Starting => RentState::Starting { resource },
        BoxPhase::Running => RentState::Up {
            resource,
            address: one.address.clone(),
            started_at: since,
        },
        BoxPhase::Stopped => RentState::Stopped { resource, since },
        BoxPhase::Deleting => RentState::Stopping { resource },
        BoxPhase::Unknown => RentState::CannotTell {
            word: said::IN_DOUBT,
        },
    }
}
