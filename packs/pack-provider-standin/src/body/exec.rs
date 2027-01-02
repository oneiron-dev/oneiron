//! `compute.rent.exec` and `.exec_read`: one command in a box, sent once; its output is read by a read.

use super::{Entry, answer, unreadable};
use crate::forms::About;
use crate::{ports, wire, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;
use forms_compute::V1;
use forms_compute::kit::whole;
use forms_compute::rent::{ExecAsk, ExecRead, ExecSeen, ExecState, ResourceRef};

/// The longest path a command starts in, and the longest id of a box.
const TEXT_MAX: usize = 255;

impl Entry<'_> {
    pub(super) fn exec(&self, ask: ExecAsk) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        ours(&bound.tag, &ask.resource)?;
        let whole = !ask.command.is_empty()
            && ask.timeout_ms > 0
            && (ask.cwd.is_empty() || whole::guest_path(&ask.cwd).is_some());
        if !whole {
            return Err(unreadable("the command"));
        }
        let asked = ExecSeen {
            v: V1,
            exec_id: ask.op_id,
            state: ExecState::Asked,
            exit: None,
            took_ms: None,
            from: 0,
            out: Vec::new(),
            out_len: 0,
        };
        // One id is one command: it is never sent again, whatever became of it.
        if self.request(&ask.op_id).is_some() {
            return answer(&asked, Batch::new());
        }
        let request = bound.with_login(wire::exec(&ask));
        let about = About::Exec {
            ctx: ask.ctx,
            exec_id: ask.op_id,
            lease: ask.lease_rev.row,
        };
        let batch = self.send(ports::EXEC, request, ask.op_id, about)?;
        answer(&asked, batch)
    }

    pub(super) fn exec_read(&self, ask: ExecRead) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        ours(&bound.tag, &ask.resource)?;
        let request = wire::exec_read(&ask.resource.id, &ask.exec_id);
        let far = self.get(bound.with_login(request))?;
        let seen = wire::exec_seen(&far, ask.exec_id, ask.from, ask.len);
        answer(
            &seen.ok_or_else(|| unreadable("the command's state"))?,
            Batch::new(),
        )
    }
}

fn ours(tag: &str, resource: &ResourceRef) -> Result<(), Refusal> {
    whole::resource_id(&resource.id, TEXT_MAX).ok_or_else(|| unreadable("the id"))?;
    if resource.owner_tag == tag {
        return Ok(());
    }
    let why = "the box carries another vault's tag";
    Err(Refusal::new(words::NOT_ITS_OWN, why))
}
