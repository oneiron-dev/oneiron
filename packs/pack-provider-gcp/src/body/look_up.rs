//! `compute.rent.look_up`: what became of the machine of a key. What a listing does not show is absent only on proof.

use super::account::Kept;
use super::{Entry, cannot, machine_ref, say};
use crate::forms::{About, RequestRow};
use crate::wire::{self, Machine};
use crate::words;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use forms_compute::V1;
use forms_compute::kit::{label, moment};
use forms_compute::names::words as said;
use forms_compute::rent::{BoxPhase, LookUp, LookupReply, RentState, ResourceRef, UpOutcome};

/// A create leaves well within this time of its act.
const LEAVES_WITHIN_MS: u64 = 60_000;
/// By then Google's list of operations shows one it took.
const LISTED_WITHIN_MS: u64 = 600_000;

impl Entry<'_> {
    pub(super) fn look_up(&self, ask: LookUp) -> Result<Answer, Refusal> {
        let (bound, tag) = self.bound(&ask.ctx)?;
        let name = label::key_label(&ask.create_key);
        let called = format!("name = \"{name}\"");
        let (listed, mut proof) =
            self.listing(&bound, ("instances", wire::machine), &called, "")?;
        let mut whole = listed.complete();
        let row = self.request(&ask.create_key).map(|(_, row)| row);
        let effect = row.as_ref().and_then(effect_of);
        let state = match listed.items.as_slice() {
            [one] if one.seen.vault_tag == tag && one.seen.lease_tag == name => match effect {
                Some(effect) => {
                    let (id, number) = (&one.seen.id, &one.seen.incarnation);
                    let key = &ask.create_key;
                    self.state_of(one, machine_ref(id, number, &tag, key, effect))
                }
                None => cannot(said::UNKNOWN_RESOURCE),
            },
            [] if !whole => cannot(said::PARTIAL_READING),
            [] => {
                let state;
                (state, proof, whole) = self.absent(&bound, &tag, &ask.create_key, row.as_ref())?;
                state
            }
            _ => RentState::Refused {
                word: words::NOT_ITS_OWN,
            },
        };
        say(&LookupReply {
            v: V1,
            state,
            as_of: self.cx.at,
            whole,
            evidence: proof,
        })
    }

    /// What became of a create whose machine is not there: by what Google keeps of the request itself.
    fn absent(
        &self,
        bound: &Kept,
        tag: &str,
        create_key: &Id,
        row: Option<&RequestRow>,
    ) -> Result<(RentState, Id, bool), Refusal> {
        let request = format!("clientOperationId = \"{}\"", wire::request_id(create_key));
        let (listed, proof) = self.listing(bound, ("operations", wire::operation), &request, "")?;
        let whole = listed.complete();
        let Some(made) = listed.items.first() else {
            let told = row.and_then(|row| row.told);
            let state = match (told, row) {
                _ if !whole => cannot(said::PARTIAL_READING),
                (Some(UpOutcome::DefinitelyUnsent), _) => RentState::NeverCreated,
                // It may not have left yet.
                (None, Some(row)) if self.within(row, LEAVES_WITHIN_MS) => RentState::Requested,
                // It left, was answered, and is never sent again: one that Google took would be in this list by now.
                (Some(UpOutcome::NotConfirmed), Some(row))
                    if !self.within(row, LISTED_WITHIN_MS) =>
                {
                    RentState::NeverCreated
                }
                _ => cannot(said::IN_DOUBT),
            };
            return Ok((state, proof, whole));
        };
        let effect = row.and_then(effect_of);
        let machine = made.about.as_ref().zip(made.target.as_ref());
        let state = match (made.failed.clone(), machine.zip(effect)) {
            (Some(word), _) => RentState::Refused { word },
            _ if !made.done => RentState::Requested,
            (None, Some(((id, number), effect))) => {
                let gone = machine_ref(id, number, tag, create_key, effect);
                let (state, proof) = self.gone(bound, &gone)?;
                let whole = state != cannot(said::PARTIAL_READING);
                return Ok((state, proof, whole));
            }
            _ => cannot(said::UNKNOWN_RESOURCE),
        };
        Ok((state, proof, true))
    }

    fn within(&self, row: &RequestRow, ms: u64) -> bool {
        moment::after(row.asked_at, ms).is_some_and(|then| self.cx.at < then)
    }

    fn state_of(&self, one: &Machine, resource: ResourceRef) -> RentState {
        let first = one.started.unwrap_or(Moment(0));
        match one.seen.phase {
            BoxPhase::Starting => RentState::Starting { resource },
            BoxPhase::Running => RentState::Up {
                resource,
                address: one.address.clone(),
                started_at: first,
            },
            BoxPhase::Stopped => RentState::Stopped {
                resource,
                since: one.stopped.unwrap_or(first),
            },
            BoxPhase::Deleting => RentState::Stopping { resource },
            BoxPhase::Unknown => cannot(said::IN_DOUBT),
        }
    }
}

/// The effect a create was paid under.
fn effect_of(row: &RequestRow) -> Option<&Id> {
    match &row.about {
        About::Create(create) => Some(&create.effect),
        _ => None,
    }
}
