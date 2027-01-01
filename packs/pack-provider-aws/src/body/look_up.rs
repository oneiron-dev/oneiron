//! `compute.rent.look_up`: what became of the instance of a key, found by the tag of its create, or of a volume by its own id.
//! What a list does not show is absent only on proof.

use super::account::Kept;
use super::{Entry, box_ref, cannot, effect_of, evidence, say, unreadable};
use crate::wire::{self, Instance};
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
            Some(held)
                if held.create_key != ask.create_key || self.create_of(held, &tag).is_none() =>
            {
                let none = evidence(held.id.as_bytes());
                (cannot(said::UNKNOWN_RESOURCE), none, false)
            }
            Some(held) if held.kind != ResourceKind::Box => self.volume_of(&bound, held)?,
            _ => self.instance_of(&bound, &tag, &ask)?,
        };
        say(&LookupReply {
            v: V1,
            state,
            as_of: self.cx.at,
            whole,
            evidence,
        })
    }

    /// A volume by its own id: what became of its instance says nothing of it.
    fn volume_of(&self, bound: &Kept, held: &ResourceRef) -> Result<Found, Refusal> {
        if held.kind != ResourceKind::Volume || !wire::is_id(&held.id, "vol-") {
            let none = evidence(held.id.as_bytes());
            return Ok((cannot(said::UNKNOWN_RESOURCE), none, false));
        }
        let far = self.get(bound.with_login(wire::volume(&bound.row.region, &held.id)))?;
        let proof = evidence(&far.body);
        if wire::is_gone(&far) {
            let (at, billed_ms) = (self.cx.at, None);
            return Ok((RentState::Gone { at, billed_ms }, proof, true));
        }
        let listed = wire::volumes_seen(&far).ok_or_else(|| unreadable("the volume"))?;
        let state = match listed.items.as_slice() {
            [one] if wire::is_it(one, held) => RentState::Stopped {
                resource: held.clone(),
                since: one.created_at.unwrap_or(Moment(0)),
            },
            [_] => cannot(words::NOT_ITS_OWN),
            _ => cannot(said::IN_DOUBT),
        };
        Ok((state, proof, listed.next.is_none()))
    }

    fn instance_of(&self, bound: &Kept, tag: &str, ask: &LookUp) -> Result<Found, Refusal> {
        let name = label::key_label(&ask.create_key);
        let listed = self.instances(bound, wire::instances_of(&bound.row.region, &name))?;
        let whole = listed.next.is_none();
        let row = self.request(&ask.create_key).map(|(_, row)| row);
        let not_ours = |one| wire::not_ours(one, &bound.row.owner_id, tag, &name);
        let state = match (listed.items.as_slice(), row.as_ref().and_then(effect_of)) {
            ([], _) if !whole => cannot(said::PARTIAL_READING),
            ([], _) => return self.absent(bound, ask, listed.proof),
            ([one], effect) => match (not_ours(one), effect) {
                // Nothing is known of the create by an instance that is not its own, nor by two.
                (Some(word), _) => cannot(word),
                (None, None) => cannot(said::UNKNOWN_RESOURCE),
                (None, Some(effect)) => {
                    let resource = box_ref(&one.seen.id, tag, &ask.create_key, effect);
                    match &ask.resource {
                        Some(held) if *held != resource => cannot(words::NOT_ITS_OWN),
                        _ => self.state_of(one, resource),
                    }
                }
            },
            _ => cannot(words::NOT_ITS_OWN),
        };
        Ok((state, listed.proof, whole))
    }

    /// What became of a create that a whole list does not show. An instance whose id is known is asked for by it. That the
    /// list shows nothing proves nothing, however long ago the create left.
    fn absent(&self, bound: &Kept, ask: &LookUp, proof: Id) -> Result<Found, Refusal> {
        let Some((_, row)) = self.request(&ask.create_key) else {
            return Ok((cannot(said::IN_DOUBT), proof, true));
        };
        let held = ask.resource.as_ref().map(|held| &held.id);
        let known = row.made.as_ref().map(|made| &made.id).or(held);
        if let Some(id) = known.filter(|id| wire::is_id(id, "i-")) {
            let far = self.get(bound.with_login(wire::instance(&bound.row.region, id)))?;
            let state = match wire::is_gone(&far) {
                true => self.not_found(&row),
                // It stands, and not under its tags any more.
                false => cannot(said::IN_DOUBT),
            };
            return Ok((state, evidence(&far.body), true));
        }
        let state = match row.told {
            Some(UpOutcome::DefinitelyUnsent) => RentState::NeverCreated,
            // It may not have left yet.
            None if self.cx.at < row.not_after => RentState::Requested,
            _ => cannot(said::IN_DOUBT),
        };
        Ok((state, proof, true))
    }

    pub(super) fn state_of(&self, one: &Instance, resource: ResourceRef) -> RentState {
        let (at, billed_ms) = (self.cx.at, None);
        match one.seen.phase {
            _ if one.taken => RentState::TakenAway { resource, at },
            // EC2 shows no moment of its end as a field.
            _ if one.ended => RentState::Gone { at, billed_ms },
            BoxPhase::Starting => RentState::Starting { resource },
            BoxPhase::Running => RentState::Up {
                resource,
                address: one.address.clone(),
                started_at: one.seen.created_at.unwrap_or(Moment(0)),
            },
            BoxPhase::Stopped => RentState::Stopped {
                resource,
                since: at,
            },
            BoxPhase::Deleting => RentState::Stopping { resource },
            BoxPhase::Unknown => cannot(said::IN_DOUBT),
        }
    }
}
