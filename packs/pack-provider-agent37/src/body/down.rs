//! `compute.rent.down`: deletes an instance. Agent37 has no request here that only stops one, and no volumes of their own.

use super::{Entry, answer, refused, say, unreadable};
use crate::forms::About;
use crate::{ports, wire, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use forms_compute::kit::label;
use forms_compute::names::words as said;
use forms_compute::rent::{BoxPhase, Down, DownAction, RentState, ResourceKind};

impl Entry<'_> {
    pub(super) fn down(&self, ask: Down) -> Result<Answer, Refusal> {
        let (bound, tag) = self.bound(&ask.ctx)?;
        let resource = ask.resource.clone();
        if (ask.action, resource.kind) != (DownAction::DeleteBox, ResourceKind::Box) {
            return refused(said::UNSUPPORTED);
        }
        if !wire::plain(&resource.id) {
            return Err(unreadable("the id"));
        }
        if resource.owner_tag != tag || resource.incarnation != resource.id {
            return refused(words::NOT_ITS_OWN);
        }
        let far = self.get(bound.with_login(wire::instance(&resource.id)))?;
        if far.status == 404 {
            // Agent37 keeps no record of when it went.
            let (at, billed_ms) = (self.cx.at, None);
            return say(&RentState::Gone { at, billed_ms });
        }
        let one = wire::instance_seen(&far).ok_or_else(|| unreadable("the instance"))?;
        if one.seen.id != resource.id || !one.is_of(&tag, &label::key_label(&resource.create_key)) {
            return refused(words::NOT_ITS_OWN);
        }
        // This end is on its way: a repeat of the ask is the same end.
        let sent = self.request(&ask.op_id);
        let on_its_way = sent.is_some_and(|(_, row)| row.told.is_none());
        if on_its_way || one.seen.phase == BoxPhase::Deleting {
            return say(&RentState::Stopping { resource });
        }
        if self.cx.at > ask.not_after {
            return refused(words::TOO_LATE);
        }
        let request = bound.with_login(wire::delete(&resource.id));
        let batch = self.send(ports::END, request, ask.op_id, About::End(ask.op_id))?;
        answer(&RentState::Stopping { resource }, batch)
    }
}
