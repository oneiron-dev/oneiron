//! `compute.rent.exec` and `.exec_read`: one command in a box, sent once; its output is read by a read.

use super::account::Bound;
use super::look_up::box_is;
use super::{Entry, answer, unreadable};
use crate::forms::About;
use crate::wire::{self, Made};
use crate::{ports, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;
use forms_compute::V1;
use forms_compute::kit::{moment, whole};
use forms_compute::names::words as said;
use forms_compute::rent::{ExecAsk, ExecRead, ExecSeen, ExecState, ResourceRef};

/// A command ends with its box at the latest.
const TIMEOUT_MS_MAX: u64 = 86_400_000;
/// The longest stretch of output one answer holds.
const OUT_MAX: u64 = 256 * 1_024;

impl Entry<'_> {
    pub(super) fn exec(&self, ask: ExecAsk) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        let whole = ask.command.first().is_some_and(|name| !name.is_empty())
            && (1..=TIMEOUT_MS_MAX).contains(&ask.timeout_ms)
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
        if let Some((_, row)) = self.request(&ask.op_id) {
            if row.about.account() != ask.ctx.account {
                let why = "the command of this id left under another account";
                return Err(Refusal::new(words::WRONG_ACCOUNT, why));
            }
            return answer(&asked, Batch::new());
        }
        if !self.is_ours(&bound)? {
            let why = "the control app in the workspace is not the one this pack carries";
            return Err(Refusal::new(words::WRONG_CONTROL_APP, why));
        }
        self.stands(&bound, &ask.resource)?;
        let request = wire::exec(
            &ask.resource.create_key,
            &ask.op_id,
            &ask.command,
            &ask.cwd,
            moment::seconds_up(ask.timeout_ms),
        );
        let about = About::Exec {
            ctx: ask.ctx,
            exec_id: ask.op_id,
            lease: ask.lease_rev.row,
        };
        let batch = self.send(ports::EXEC, bound.with_login(request), ask.op_id, about)?;
        answer(&asked, batch)
    }

    pub(super) fn exec_read(&self, ask: ExecRead) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        self.app_of(&bound)?;
        self.stands(&bound, &ask.resource)?;
        let len = ask.len.min(OUT_MAX);
        let request = wire::exec_read(&ask.resource.create_key, &ask.exec_id, ask.from, len);
        let far = self.read(&bound, request)?;
        let seen = match far.status {
            // The app does not know the command: it may still arrive.
            404 => Some(ExecSeen {
                v: V1,
                exec_id: ask.exec_id,
                state: ExecState::CannotTell,
                exit: None,
                took_ms: None,
                from: ask.from,
                out: Vec::new(),
                out_len: 0,
            }),
            _ => wire::exec_seen(&far, ask.exec_id, ask.from)
                .filter(|seen| seen.out.len() as u64 <= len),
        };
        let seen = seen.ok_or_else(|| unreadable("the command's state"))?;
        answer(&seen, Batch::new())
    }

    /// The box is this vault's own and still stands: no command and no read goes into another one.
    fn stands(&self, bound: &Bound, resource: &ResourceRef) -> Result<(), Refusal> {
        let far = self.read(bound, wire::sandbox(&resource.create_key))?;
        match wire::made(&far) {
            Some(Made::Box(one)) if !box_is(&one, resource, bound) => {
                let why = "the box is not this vault's own";
                Err(Refusal::new(words::NOT_ITS_OWN, why))
            }
            Some(Made::Box(one)) if one.phase.is_some() => Ok(()),
            _ => Err(Refusal::new(said::NOT_FOUND, "no such box stands")),
        }
    }
}
