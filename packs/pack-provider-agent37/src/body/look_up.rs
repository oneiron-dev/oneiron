//! `compute.rent.look_up`: what became of the instance of a key, found by its labels among all of them. What a list does not
//! show is absent only on proof.

use super::account::Kept;
use super::{Entry, box_ref, cannot, effect_of, evidence, say, unreadable};
use crate::forms::RequestRow;
use crate::{wire, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use forms_compute::V1;
use forms_compute::kit::label;
use forms_compute::names::words as said;
use forms_compute::rent::{
    BoxObs, BoxPhase, LookUp, LookupReply, RentState, ResourceKind, ResourceRef, UpOutcome,
};

impl Entry<'_> {
    pub(super) fn look_up(&self, ask: LookUp) -> Result<Answer, Refusal> {
        let (bound, tag) = self.bound(&ask.ctx)?;
        let name = label::key_label(&ask.create_key);
        let far = self.get(bound.with_login(wire::instances()))?;
        let listed = wire::instances_seen(&far).ok_or_else(|| unreadable("the instances"))?;
        let row = self.request(&ask.create_key).map(|(_, row)| row);
        let (held, effect) = (ask.resource.as_ref(), row.as_ref().and_then(effect_of));
        let made = row.as_ref().and_then(|row| row.made.as_deref());
        let strange = held.is_some_and(|held| {
            let of_it = held.kind == ResourceKind::Box && held.create_key == ask.create_key;
            !of_it || self.create_of(held, &tag).is_none()
        });
        let of_it = |one: &&wire::Instance| one.claims(&name) || made == Some(&one.seen.id);
        let found: Vec<_> = listed.items.iter().filter(of_it).collect();
        let mut proof = evidence(&far.body);
        let state = match (found.as_slice(), effect) {
            // Nothing but an instance stands here, and only what this create made is asked about.
            _ if strange => cannot(said::UNKNOWN_RESOURCE),
            ([one], Some(effect)) if one.is_of(&tag, &name, made) => {
                let resource = box_ref(&one.seen.id, &tag, &ask.create_key, effect);
                match held {
                    Some(held) if *held != resource => cannot(words::NOT_ITS_OWN),
                    _ => self.state_of(&one.seen, resource),
                }
            }
            ([one], None) if one.is_of(&tag, &name, None) => cannot(said::UNKNOWN_RESOURCE),
            ([], _) if !listed.whole => cannot(said::PARTIAL_READING),
            ([], _) => {
                let id = made.or(held.map(|held| held.id.as_str()));
                let (state, word) = self.absent(&bound, id, row.as_ref())?;
                proof = word.unwrap_or(proof);
                state
            }
            // Nothing is known of the create by an instance that is not its own, nor by two.
            _ => cannot(words::NOT_ITS_OWN),
        };
        say(&LookupReply {
            v: V1,
            state,
            as_of: self.cx.at,
            whole: listed.whole,
            evidence: proof,
        })
    }

    /// What became of a create that a whole list does not show. An instance whose id is known is asked for by it, and gone
    /// when Agent37 says so of that id. That the list shows nothing proves nothing, however long ago the create left.
    fn absent(
        &self,
        bound: &Kept,
        id: Option<&str>,
        row: Option<&RequestRow>,
    ) -> Result<(RentState, Option<Id>), Refusal> {
        if let Some(id) = id.filter(|id| wire::plain(id)) {
            let far = self.get(bound.with_login(wire::instance(id)))?;
            // Agent37 says neither why nor since when.
            let (at, billed_ms) = (self.cx.at, None);
            let state = match far.status {
                404 => RentState::Gone { at, billed_ms },
                _ => cannot(said::IN_DOUBT),
            };
            return Ok((state, Some(evidence(&far.body))));
        }
        let state = match row.map(|row| (row.told, row.not_after)) {
            Some((Some(UpOutcome::DefinitelyUnsent), _)) => RentState::NeverCreated,
            // It may not have left yet.
            Some((None, until)) if self.cx.at < until => RentState::Requested,
            _ => cannot(said::IN_DOUBT),
        };
        Ok((state, None))
    }

    fn state_of(&self, one: &BoxObs, resource: ResourceRef) -> RentState {
        match one.phase {
            BoxPhase::Starting => RentState::Starting { resource },
            // It is reached through Agent37's own second host: it has no address of its own.
            BoxPhase::Running => RentState::Up {
                resource,
                address: String::new(),
                started_at: one.created_at.unwrap_or(Moment(0)),
            },
            BoxPhase::Stopped => RentState::Stopped {
                resource,
                since: self.cx.at,
            },
            BoxPhase::Deleting => RentState::Stopping { resource },
            BoxPhase::Unknown => cannot(said::IN_DOUBT),
        }
    }
}
