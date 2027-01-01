//! `compute.rent.down`: terminates an instance, or deletes a volume that was left behind. A Spot instance that is asked for
//! once cannot be stopped, so no stop is offered for any.

use super::account::Kept;
use super::{Entry, answer, cannot, refused, say, unreadable};
use crate::forms::{About, RequestRow};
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
        let Some(create) = self.create_of(&resource, &tag) else {
            return refused(words::NOT_ITS_OWN);
        };
        let (region, id) = (&bound.row.region, &resource.id);
        let (seen, request) = match terminates {
            true => (
                self.an_instance(&bound, &ask, &create)?,
                wire::terminate(region, id),
            ),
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
        // This end is on its way, and a repeat of the ask is the same end. Past its time nobody can say whether it left.
        let sent = self.request(&ask.op_id).map(|(_, row)| row);
        if let Some(row) = sent.filter(|row| row.told.is_none()) {
            return say(&match self.cx.at < row.not_after {
                true => RentState::Stopping { resource },
                false => cannot(said::IN_DOUBT),
            });
        }
        if self.cx.at >= ask.not_after {
            return refused(words::TOO_LATE);
        }
        let request = bound.with_login(request);
        let about = (About::End(ask.op_id), ask.not_after);
        let batch = self.send(ports::END, request, ask.op_id, about)?;
        answer(&RentState::Stopping { resource }, batch)
    }

    /// The instance as it stands now, by its id: every part of it compared before it is ended.
    fn an_instance(&self, bound: &Kept, ask: &Down, create: &RequestRow) -> Result<Seen, Refusal> {
        let resource = &ask.resource;
        let far = self.get(bound.with_login(wire::instance(&bound.row.region, &resource.id)))?;
        if wire::is_gone(&far) {
            return Ok(Seen::Already(self.not_found(create)));
        }
        let listed = wire::instances_seen(&far).ok_or_else(|| unreadable("the instance"))?;
        // None, or more than one under one id, says nothing of it.
        let [one] = listed.items.as_slice() else {
            return Ok(Seen::Already(cannot(said::IN_DOUBT)));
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
            let (at, billed_ms) = (self.cx.at, None);
            return Ok(Seen::Already(RentState::Gone { at, billed_ms }));
        }
        let listed = wire::volumes_seen(&far).ok_or_else(|| unreadable("the volume"))?;
        let [one] = listed.items.as_slice() else {
            return Ok(Seen::Already(cannot(said::IN_DOUBT)));
        };
        // A lease's tag does not say that its data may go: the volume's own mark does, or a row that lets it go.
        let may_go = one.scratch || ask.disposal_rev.is_some();
        Ok(match (wire::is_it(one, resource), one.mounted) {
            (false, _) => Seen::NotOurs(words::NOT_ITS_OWN),
            (true, Some(false)) if may_go => Seen::Ours,
            (true, Some(false)) => Seen::NotOurs(said::VOLUME_HELD),
            _ => Seen::NotOurs(said::BUSY),
        })
    }
}

/// What stands under the id of an ask.
enum Seen {
    Ours,
    Already(RentState),
    NotOurs(Name),
}
