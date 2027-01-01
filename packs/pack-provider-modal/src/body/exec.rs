//! `compute.rent.exec` and `.exec_read`: one command in a box, sent once; its output is read by a read.

use super::look_up::box_is;
use super::*;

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
        let asked = without_output(ask.op_id, ExecState::Asked, 0);
        // One id is one command: it is never sent again, whatever became of it.
        if let Some((_, row)) = self.request(&ask.op_id) {
            if row.about.account() != ask.ctx.account {
                let why = "the command of this id left under another account";
                return Err(Refusal::new(words::WRONG_ACCOUNT, why));
            }
            return say(&asked);
        }
        if !self.is_ours(&bound)? {
            let why = "the control app in the workspace is not the one this pack carries";
            return Err(Refusal::new(words::WRONG_CONTROL_APP, why));
        }
        self.stands(&bound, &ask.resource)?;
        let (key, timeout_s) = (ask.resource.create_key, moment::seconds_up(ask.timeout_ms));
        let request = wire::exec(&key, &ask.op_id, &ask.command, &ask.cwd, timeout_s);
        let about = About::Exec(ExecRow {
            ctx: ask.ctx,
            exec_id: ask.op_id,
            lease: ask.lease_rev.row,
        });
        let batch = self.send(&bound, ports::EXEC, request, ask.op_id, about)?;
        answer(&asked, batch)
    }

    pub(super) fn exec_read(&self, ask: ExecRead) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        self.is_ours(&bound)?;
        self.stands(&bound, &ask.resource)?;
        let (key, len) = (&ask.resource.create_key, ask.len.min(OUT_MAX));
        let far = self.read(&bound, wire::exec_read(key, &ask.exec_id, ask.from, len))?;
        if far.status == 404 {
            // The app does not know the command: it may still arrive.
            return say(&without_output(
                ask.exec_id,
                ExecState::CannotTell,
                ask.from,
            ));
        }
        let seen = wire::exec_seen(&far, ask.exec_id, ask.from);
        let seen = seen.filter(|seen| seen.out.len() as u64 <= len);
        say(&seen.ok_or_else(|| unreadable("the command's state"))?)
    }

    /// The box is this vault's own and still stands: no command and no read goes into another one.
    fn stands(&self, bound: &Bound, resource: &ResourceRef) -> Result<(), Refusal> {
        let far = self.read(bound, wire::sandbox(&resource.create_key))?;
        match wire::made(&far) {
            Some(Made::Box(one)) if !box_is(&one, resource, bound) => {
                let why = "the box is not this vault's own";
                Err(Refusal::new(words::NOT_ITS_OWN, why))
            }
            Some(Made::Box(one)) if !one.over => Ok(()),
            _ => Err(Refusal::new(said::NOT_FOUND, "no such box stands")),
        }
    }
}

pub(super) fn without_output(exec_id: Id, state: ExecState, from: u64) -> ExecSeen {
    ExecSeen {
        v: V1,
        exec_id,
        state,
        exit: None,
        took_ms: None,
        from,
        out: Vec::new(),
        out_len: 0,
    }
}
