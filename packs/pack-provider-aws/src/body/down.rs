//! `compute.rent.down`: terminates an instance, or deletes a volume that was left behind. A Spot instance that is asked for
//! once cannot be stopped, so no stop is offered for any.

use super::account::Kept;
use super::{Entry, answer, refused, say, unreadable};
use crate::forms::About;
use crate::{ports, wire, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::{Answer, RequestFrame};
use forms_compute::kit::label;
use forms_compute::names::words as said;
use forms_compute::rent::{BoxPhase, Down, DownAction, RentState, ResourceKind};

impl Entry<'_> {
    pub(super) fn down(&self, ask: Down) -> Result<Answer, Refusal> {
        let (bound, tag) = self.bound(&ask.ctx)?;
        let resource = ask.resource.clone();
        let (prefix, terminates) = match (ask.action, resource.kind) {
            (DownAction::DeleteBox, ResourceKind::Box) => ("i-", true),
            (DownAction::DeleteVolume, ResourceKind::Volume) => ("vol-", false),
            _ => return refused(said::UNSUPPORTED),
        };
        if !wire::is_id(&resource.id, prefix) {
            return Err(unreadable("the id"));
        }
        if resource.owner_tag != tag || resource.incarnation != resource.id {
            return refused(words::NOT_ITS_OWN);
        }
        let (region, id) = (&bound.row.region, &resource.id);
        let (seen, request) = match terminates {
            true => (self.an_instance(&bound, &ask)?, wire::terminate(region, id)),
            false => (
                self.a_volume(&bound, &ask)?,
                wire::delete_volume(region, id),
            ),
        };
        match seen {
            Seen::Ours => self.end(&bound, &ask, request),
            Seen::Already(state) => say(&state),
            Seen::NotOurs(word) => refused(word),
        }
    }

    fn end(&self, bound: &Kept, ask: &Down, request: RequestFrame) -> Result<Answer, Refusal> {
        let resource = ask.resource.clone();
        // This end is on its way: a repeat of the ask is the same end.
        let sent = self.request(&ask.op_id);
        if sent.is_some_and(|(_, row)| row.told.is_none()) {
            return say(&RentState::Stopping { resource });
        }
        if self.cx.at > ask.not_after {
            return refused(words::TOO_LATE);
        }
        let request = bound.with_login(request);
        let batch = self.send(ports::END, request, ask.op_id, About::End(ask.op_id))?;
        answer(&RentState::Stopping { resource }, batch)
    }

    /// The instance as it stands now, by its id: every part of it compared before it is ended.
    fn an_instance(&self, bound: &Kept, ask: &Down) -> Result<Seen, Refusal> {
        let resource = &ask.resource;
        let far = self.get(bound.with_login(wire::instance(&bound.row.region, &resource.id)))?;
        if wire::is_gone(&far) {
            return Ok(self.gone());
        }
        let listed = wire::instances_seen(&far).ok_or_else(|| unreadable("the instance"))?;
        let [one] = listed.items.as_slice() else {
            return Ok(self.gone());
        };
        let lease = label::key_label(&resource.create_key);
        let (owner_id, tag) = (&bound.row.owner_id, &resource.owner_tag);
        if one.seen.id != resource.id {
            return Err(unreadable("the instance"));
        }
        if let Some(word) = wire::not_ours(one, owner_id, tag, &lease) {
            return Ok(Seen::NotOurs(word));
        }
        Ok(match one.seen.phase {
            BoxPhase::Deleting => Seen::Already(self.state_of(one, resource.clone())),
            _ => Seen::Ours,
        })
    }

    /// The volume as it stands now. One that an instance still holds goes with that instance.
    fn a_volume(&self, bound: &Kept, ask: &Down) -> Result<Seen, Refusal> {
        let resource = &ask.resource;
        let far = self.get(bound.with_login(wire::volume(&bound.row.region, &resource.id)))?;
        if wire::is_gone(&far) {
            return Ok(self.gone());
        }
        let listed = wire::volumes_seen(&far).ok_or_else(|| unreadable("the volume"))?;
        let [one] = listed.items.as_slice() else {
            return Ok(self.gone());
        };
        let lease = label::key_label(&resource.create_key);
        let ours = one.vault_tag == resource.owner_tag && one.lease_tag == lease;
        Ok(match (ours && one.id == resource.id, one.mounted) {
            (false, _) => Seen::NotOurs(words::NOT_ITS_OWN),
            (true, Some(true)) => Seen::NotOurs(said::BUSY),
            _ => Seen::Ours,
        })
    }

    fn gone(&self) -> Seen {
        let (at, billed_ms) = (self.cx.at, None);
        Seen::Already(RentState::Gone { at, billed_ms })
    }
}

/// What stands under the id of an ask.
enum Seen {
    Ours,
    Already(RentState),
    NotOurs(Name),
}
