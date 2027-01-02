//! `compute.rent.look_up`: what became of the machine of a key. What a listing does not show is absent only on proof.

use super::account::Kept;
use super::{Entry, cannot, evidence, machine_ref, say, unreadable};
use crate::forms::{About, RequestRow};
use crate::wire::{self, Machine};
use crate::words;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use forms_compute::V1;
use forms_compute::kit::label;
use forms_compute::names::words as said;
use forms_compute::rent::{
    BoxPhase, LookUp, LookupReply, RentState, ResourceKind, ResourceRef, UpOutcome,
};

/// A state, the digest of the answer that shows it, and whether that answer was whole.
type Found = (RentState, Id, bool);

impl Entry<'_> {
    pub(super) fn look_up(&self, ask: LookUp) -> Result<Answer, Refusal> {
        let (bound, tag) = self.bound(&ask.ctx)?;
        let (state, evidence, whole) = match &ask.resource {
            Some(held) if held.kind != ResourceKind::Box => self.disk_of(&bound, &tag, held)?,
            _ => self.machine_of(&bound, &tag, &ask)?,
        };
        let reply = LookupReply {
            v: V1,
            state,
            as_of: self.cx.at,
            whole,
            evidence,
        };
        say(&reply)
    }

    /// A disk by its own place and number: what became of its machine says nothing of it.
    fn disk_of(&self, bound: &Kept, tag: &str, held: &ResourceRef) -> Result<Found, Refusal> {
        let place = wire::read_place_id(&held.id).filter(|_| held.kind == ResourceKind::Volume);
        let Some((zone, name)) = place.filter(|_| self.made_here(held)) else {
            let none = evidence(held.id.as_bytes());
            return Ok((cannot(said::UNKNOWN_RESOURCE), none, false));
        };
        let far = self.get(bound.with_login(wire::one(&bound.row.project, zone, "disks", name)))?;
        let (at, billed_ms) = (self.cx.at, None);
        let state = match wire::seen(&far, wire::disk) {
            _ if far.status == 404 => RentState::Gone { at, billed_ms },
            None => return Err(unreadable("the disk")),
            Some(disk) if held.owner_tag == tag && wire::is_it(&far, held) => RentState::Stopped {
                resource: held.clone(),
                since: disk.last_used_at.or(disk.created_at).unwrap_or(Moment(0)),
            },
            Some(_) => cannot(words::NOT_ITS_OWN),
        };
        Ok((state, evidence(&far.body), true))
    }

    fn machine_of(&self, bound: &Kept, tag: &str, ask: &LookUp) -> Result<Found, Refusal> {
        let name = label::key_label(&ask.create_key);
        let called = format!("name = \"{name}\"");
        let (listed, proof) = self.listing(bound, ("instances", wire::machine), &called, "")?;
        let whole = listed.complete();
        let row = self.request(&ask.create_key).map(|(_, row)| row);
        let effect = row.as_ref().and_then(effect_of);
        let state = match listed.items.as_slice() {
            [machine] if (&*machine.seen.vault_tag, &machine.seen.lease_tag) == (tag, &name) => {
                match effect {
                    Some(effect) => {
                        let (one, key) = (&machine.seen, &ask.create_key);
                        let found = machine_ref(&one.id, &one.incarnation, tag, key, effect);
                        match &ask.resource {
                            // Another number under the same name is another machine.
                            Some(held) if *held != found => cannot(words::NOT_ITS_OWN),
                            _ => self.state_of(machine, found),
                        }
                    }
                    None => cannot(said::UNKNOWN_RESOURCE),
                }
            }
            [] if !whole => cannot(said::PARTIAL_READING),
            [] => return self.absent(bound, tag, &ask.create_key, row.as_ref()),
            // Nothing is known of the create by a machine that is not its own, nor by two.
            _ => cannot(words::NOT_ITS_OWN),
        };
        Ok((state, proof, whole))
    }

    /// What became of a create whose machine is not there, by what Google keeps of the request itself. That it shows nothing
    /// proves nothing, however long ago the create left.
    fn absent(
        &self,
        bound: &Kept,
        tag: &str,
        create_key: &Id,
        row: Option<&RequestRow>,
    ) -> Result<Found, Refusal> {
        let request = format!("clientOperationId = \"{}\"", wire::request_id(create_key));
        let (listed, proof) = self.listing(bound, ("operations", wire::operation), &request, "")?;
        let whole = listed.complete();
        let [made] = listed.items.as_slice() else {
            let none = listed.items.is_empty();
            let state = match row.map(|row| (row.told, row.not_after)) {
                _ if !whole => cannot(said::PARTIAL_READING),
                Some((Some(UpOutcome::DefinitelyUnsent), _)) if none => RentState::NeverCreated,
                // It may not have left yet.
                Some((None, until)) if none && self.cx.at < until => RentState::Requested,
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

    fn state_of(&self, one: &Machine, resource: ResourceRef) -> RentState {
        let first = one.started.unwrap_or(Moment(0));
        let (address, since) = (one.address.clone(), one.stopped.unwrap_or(first));
        let up = |resource| RentState::Up {
            resource,
            address,
            started_at: first,
        };
        match one.seen.phase {
            BoxPhase::Starting => RentState::Starting { resource },
            BoxPhase::Running => up(resource),
            BoxPhase::Stopped => RentState::Stopped { resource, since },
            BoxPhase::Deleting => RentState::Stopping { resource },
            BoxPhase::Unknown => cannot(said::IN_DOUBT),
        }
    }
}

/// The effect a create was paid under.
pub(super) fn effect_of(row: &RequestRow) -> Option<&Id> {
    match &row.about {
        About::Create(create) => Some(&create.effect),
        _ => None,
    }
}
