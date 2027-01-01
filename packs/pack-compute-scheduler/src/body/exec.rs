//! One command in a box, by the one the box is for. It is sent once under its own id; its end is told, and its output
//! stays with the provider until it is read.

use super::{Cut, Entry, Settings, not_found, refuse};
use crate::forms::kit::whole;
use crate::forms::rent::{ExecAsk, ExecRead, ExecSeen, ExecState, RentState};
use crate::forms::seen::{ExecReadArgs, LeaseExecArgs};
use crate::forms::stored::{self, Kept};
use crate::forms::{ExecRow, Revision, V1, read_whole};
use crate::names::{op, words};
use crate::{leak, offer, purposes};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Batch;

/// The longest command: its words, and the bytes of all of them.
const WORDS_MAX: usize = 256;
const BYTES_MAX: usize = 64 << 10;

/// The id a command is known by at its provider and in its row: one id of a caller in two leases is two commands.
pub fn exec_id(lease: &Id, callers: &Id) -> Id {
    Id::of(purposes::EXEC, &[&lease.to_stored(), &callers.to_stored()])
}

impl Entry<'_> {
    pub(super) fn run_command(&self) -> Result<Answer, Refusal> {
        Settings(self.cx).must_be_enabled()?;
        let a: LeaseExecArgs = self.args()?;
        let bad = |why: &str| refuse(words::BAD_FORM, why);
        let length: usize = a.command.iter().map(String::len).sum();
        if a.command.is_empty() || a.command.len() > WORDS_MAX || length > BYTES_MAX {
            return Err(bad("the command is empty or too long"));
        }
        if !a.cwd.is_empty() && whole::guest_path(&a.cwd).is_none() {
            return Err(bad("the command starts at no path of the guest"));
        }
        let most = Settings(self.cx).exec_timeout_max_ms();
        if a.timeout_ms == 0 || a.timeout_ms > most {
            return Err(bad(
                "the command has no time, or more than the Owner allows",
            ));
        }
        // A command does not depend on what another one did since: only the lease itself is compared.
        let (lease, mut it) = self.his_lease(&a.lease, None)?;
        if a.lease_rev.row != stored::lease_state(&lease.lease) {
            return Err(super::stale("the lease"));
        }
        let id = exec_id(&lease.lease, &a.exec_id);
        let seen = |run: &ExecRow| ExecSeen {
            v: V1,
            exec_id: a.exec_id,
            state: run.state,
            exit: run.exit,
            took_ms: run.took_ms,
            from: 0,
            out: Vec::new(),
            out_len: run.out_len,
        };
        // One id is one command: it is never run again.
        if let Some((_, run)) = self.find::<ExecRow>(&stored::exec(&lease.lease, &id), Cut::Inside)
        {
            return Ok(super::answer(&seen(&run), Batch::new()));
        }
        let now = self.cx.at;
        let busy = |why: &str| refuse(words::BUSY, why);
        let state = it.state.as_mut().ok_or_else(|| not_found("lease"))?;
        let runs = matches!(
            state.state,
            RentState::Starting { .. } | RentState::Up { .. }
        );
        if !runs || state.done || state.ending.is_some() || it.permit.cancel.is_some() {
            return Err(busy("the box does not run, or is being ended"));
        }
        let resource = it.made.resource.clone();
        let resource = resource.ok_or_else(|| busy("nothing is known of the box yet"))?;
        let policy = self.policy_of(&it.made);
        let policy = policy.ok_or_else(|| not_found("policy"))?;
        let until = Moment(now.0.saturating_add(a.timeout_ms));
        if until > leak::latest_end(it.made.stop_by, &policy) {
            let why = "the command could run longer than its box";
            return Err(refuse(words::DEADLINE, why));
        }
        let (provider, place) = (&it.made.provider, it.made.key.place);
        let account = self.account_of(provider, &it.made.account);
        let (_, account) = account.ok_or_else(|| not_found("account"))?;
        let lease_row = self.view.get(&lease.row_key());
        let lease_row = lease_row.ok_or_else(|| not_found("lease"))?;
        let ask = ExecAsk {
            v: V1,
            ctx: offer::ctx(&place, &account),
            resource,
            lease_rev: Revision {
                row: lease.row_key(),
                version: lease_row.version(),
            },
            op_id: id,
            command: a.command.clone(),
            cwd: a.cwd.clone(),
            timeout_ms: a.timeout_ms,
        };
        let said = self.ask_provider(op::EXEC, provider, &place, &ask)?;
        let taken = read_whole::<ExecSeen>(&said).filter(|seen| seen.exec_id == id);
        let taken = taken.ok_or_else(|| bad("the provider's answer does not read"))?;
        if taken.state == ExecState::Refused {
            let why = "the provider does not run it";
            return Err(refuse(words::DENIED_BY_PROVIDER, why));
        }
        let run = ExecRow {
            lease: lease.lease,
            exec_id: id,
            asked_by: self.cx.actor.id,
            asked_at: now,
            until,
            state: ExecState::Asked,
            exit: None,
            took_ms: None,
            out_len: 0,
        };
        if let Some(state) = &mut it.state {
            state.last_used = now;
        }
        let batch = run.over(place, None).and(it.writes());
        Ok(super::answer(&seen(&run), batch))
    }

    /// A stretch of a command's output, from the provider. Reading uses no box.
    pub(super) fn read_command(&self) -> Result<Answer, Refusal> {
        let a: ExecReadArgs = self.args()?;
        let (lease, it) = self.his_lease(&a.lease, None)?;
        let id = exec_id(&lease.lease, &a.exec_id);
        let run = self.find::<ExecRow>(&stored::exec(&lease.lease, &id), Cut::Inside);
        run.ok_or_else(|| not_found("command"))?;
        let resource = it.made.resource.clone();
        let resource = resource.ok_or_else(|| not_found("box"))?;
        let provider = &it.made.provider;
        let account = self.account_of(provider, &it.made.account);
        let (_, account) = account.ok_or_else(|| not_found("account"))?;
        let ask = ExecRead {
            v: V1,
            ctx: offer::ctx(&it.made.key.place, &account),
            resource,
            exec_id: id,
            from: a.from,
            len: a.len.min(Settings(self.cx).exec_out_max()),
        };
        let said = self.ask_provider(op::EXEC_READ, provider, &it.made.key.place, &ask)?;
        let seen = read_whole::<ExecSeen>(&said).filter(|seen| {
            seen.exec_id == id && u64::try_from(seen.out.len()).is_ok_and(|len| len <= ask.len)
        });
        let seen = seen.ok_or_else(|| {
            let why = "the provider's answer does not read";
            refuse(words::BAD_FORM, why)
        })?;
        let seen = ExecSeen {
            exec_id: a.exec_id,
            ..seen
        };
        Ok(super::answer(&seen, Batch::new()))
    }
}
