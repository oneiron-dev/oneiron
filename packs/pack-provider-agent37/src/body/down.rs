//! `compute.rent.down`: deletes an instance. Agent37 has no request here that only stops one, and no volumes of their own.

use super::{Entry, answer, cannot, refused, say, unreadable};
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
        let Some(create) = self.create_of(&resource, &tag) else {
            return refused(words::NOT_ITS_OWN);
        };
        let far = self.get(bound.with_login(wire::instance(&resource.id)))?;
        if far.status == 404 {
            // Agent37 keeps no record of when it went.
            let (at, billed_ms) = (self.cx.at, None);
            return say(&RentState::Gone { at, billed_ms });
        }
        let one = wire::instance_seen(&far).ok_or_else(|| unreadable("the instance"))?;
        let (name, made) = (label::key_label(&resource.create_key), create.made);
        if one.seen.id != resource.id || !one.is_of(&tag, &name, made.as_deref()) {
            return refused(words::NOT_ITS_OWN);
        }
        if one.seen.phase == BoxPhase::Deleting {
            return say(&RentState::Stopping { resource });
        }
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
        let request = bound.with_login(wire::delete(&resource.id));
        let about = (About::End(ask.op_id), ask.not_after);
        let batch = self.send(ports::END, request, ask.op_id, about)?;
        answer(&RentState::Stopping { resource }, batch)
    }
}
