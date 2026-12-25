//! Steps 7 and 8 of the tick: upkeep of the Store, and when to wake next.

use super::due::this_copy;
use super::waits::tries_here;
use super::{Pass, words};
use crate::Gate;
use core_base::register::Refusal;
use core_rows::scope::Moment;
use core_secret::LendRecord;
use core_secret::custody::TABLE_LEND;
use core_rows::store::View;

/// The Setting `store.feed_retention_ms` in force: how long an idle cursor holds the feed (ST-8).
pub(super) fn feed_retention_ms(gate: &Gate) -> Result<u64, Refusal> {
    let key = crate::tables::keys::FEED_RETENTION_MS;
    let ms = crate::tables::value_at_vault(&gate.store.snapshot(), &gate.tables.keys, &key).and_then(|v| v.as_int());
    ms.and_then(|ms| u64::try_from(ms).ok()).ok_or_else(|| Refusal::new(words::SETTING_UNREADABLE, format!("{key} is not read as a whole number of milliseconds")))
}

/// Need C-3: the reader's cursor was moved longer ago than the feed is kept, so this tick's upkeep prunes past it
/// (an idle cursor holds the feed no longer) and its next read is told of a gap. A reader that has nothing to tell
/// in the page it read moves its cursor then too, at most once in each retention, so no gap is told with nothing
/// in it. A retention that cannot be read prunes nothing: nothing is idle.
pub(super) fn idle_past_retention(gate: &Gate, reader: &[u8], now: Moment) -> bool {
    gate.store.cursor(reader).zip(feed_retention_ms(gate).ok()).is_some_and(|(cursor, ms)| now.0.saturating_sub(cursor.at.0) > ms)
}

/// Step 7. `prune_feed` with the Setting `store.feed_retention_ms` in force (ST-8: an idle
/// cursor holds the feed back no longer than that), and `compact_past_image` with the Setting
/// `store.compaction_threshold_bytes` in force at this machine as its floor (the log must also pass the last
/// image's bytes, so an old vault does not write its whole image again every 64 MB of log). Neither is a commit of rows, so
/// neither writes a receipt; a prune moves no commit number. A retention that cannot be read
/// prunes nothing: a longer retention loses no reader's place; a threshold that cannot be read
/// compacts nothing (a compaction loses no row, so waiting costs only room). The short numbers owed are given first,
/// with what is left of the budget.
pub(super) fn store_upkeep(gate: &mut Gate, pass: &mut Pass<'_>) {
    super::model_ids::give(gate, pass);
    super::markers::latch_stale_vector_markers(gate);
    // Before the prune: no reader then holds the feed of the last standing access records that left.
    super::standing_access::pass_the_last_page(gate, pass);
    // Nor of the last lines that named a row of the Gate's own receipts.
    super::peer_receipt_lines::pass_the_last_page(gate, pass);
    match feed_retention_ms(gate) {
        Ok(ms) => {
            if let Err(r) = crate::commit::prune_feed(gate, pass.times.recording, ms) {
                pass.refuse(r);
            }
        }
        Err(r) => pass.refuse(r),
    }
    // After the prune: the image written behind the last of them then holds no feed of them.
    super::standing_access::compact_behind_the_last(gate, pass);
    super::peer_receipt_lines::compact_behind_the_last(gate, pass);
    match super::number_in_force(gate, &crate::tables::keys::COMPACTION_THRESHOLD_BYTES, crate::tables::COMPACTION_THRESHOLD_DEFAULT_BYTES) {
        Ok(bytes) => {
            if let Err(r) = crate::commit::compact_past_image(gate, bytes) {
                pass.refuse(r);
            }
        }
        Err(r) => pass.refuse(r),
    }
}

impl Gate {
    /// True when work is owed that the next `tick` does at once: a marker whose drain needs no
    /// port, no other machine and no person (the tables to build again, an act held aside, a
    /// held act whose ask has settled, index entries, a purge, a notice, a stop, an erase's
    /// confirmations to fold). Every `call` may owe such work, and `TickReport::next_wake` was
    /// computed before it: a host ticks again when this says so, and otherwise at `next_wake`.
    /// Work that waits (a vector with no embedder, a clean-up no port can see, a send waiting for
    /// an answer) is not counted, so a host that follows this never ticks in a loop. Nor are the short numbers owed:
    /// they are upkeep, given at the tick that comes after a call or an arrival anyway (`TickReport::more` says when
    /// some are left).
    // TRIAL[gate-j2-18]: the design says `tick` is the host's clock and gives no way for a host to learn that a call owed work at once; `next_wake` names due rows only, so a held act answered between two ticks would wait for the next due row (a rung's wait: a day); built: this function, which a host calls after each call.
    pub fn owes_work(&self) -> bool {
        use core_rows::store::View as _;
        let view = self.store.snapshot();
        // VA4, the tick's own first question: a vault that serves no more runs no step, so it owes none at once
        // (a host that follows this would otherwise tick in a loop over a marker that never drains).
        if core_vault::end::read_end(&view).and_then(|end| core_vault::end::serves(end.as_ref())).is_err() {
            return false;
        }
        let at_once = [
            core_pack::catalogue::WORK_REBUILD_VERB_TABLE,
            core_vault::log::WORK_RETRY_HELD,
            core_memory::index::WORK_INDEX_OWED,
            core_replica::WORK_INDEX_ARRIVAL,
            core_replica::copies::WORK_INDEX_OWED,
            core_replica::copies::WORK_MADE_CURRENT,
            core_memory::words::WORK_ERASE_PURGE,
            core_checkin::WORK_NOTICE,
            core_run::WORK_ASK_STOP,
            core_schedule::WORK_NOTICE_FIRING_REFUSED,
        ];
        if at_once.iter().any(|w| view.owes(w)) {
            return true;
        }
        if super::markers::has_runnable_vector_work(self, &view) {
            return true;
        }
        let settled = view.markers(&core_checkin::WORK_SETTLED).into_iter().any(|m| {
            core_base::fingerprint::Id::from_stored(&m.key)
                .and_then(|id| core_checkin::read_ask(&view, core_checkin::AskId(id)).ok())
                .is_some_and(|(ask, _)| !ask.state.is_waiting())
        });
        if settled {
            return true;
        }
        let sweep_unarmed = view.markers(&core_memory::words::WORK_ERASE_SWEEP).into_iter().any(|m| {
            let key = core_schedule::DueKey::new(super::erase::JOB_ERASE_SWEEP, Some(super::due::subject_of(&m.key)));
            view.get(&key.row_key()).is_none()
        });
        sweep_unarmed || super::erase::confirmations_to_fold(self)
    }
}

/// Step 8. When the budget ran out: now. Otherwise the earliest moment after now at which this
/// tick would have something to do: Schedule's `next_wake` (a job that wakes a stopped vault),
/// and, for a host that keeps running, the next due row this machine may claim, the next lease
/// of its tries to run out, the next lend cutoff and the next end of a Grant.
// TRIAL[gate-g7-tick-15]: Schedule's `next_wake` names only the rows that wake a stopped vault; a host that sleeps until it would miss a rung's wait, so the earliest of the other due times is added.
pub(super) fn next_wake(gate: &mut Gate, pass: &mut Pass<'_>) {
    let now = pass.now();
    // Work a later step owes an earlier one (a firing's ask settled, a notice owed) waits for the
    // next tick: that tick is now.
    if pass.report.more || gate.owes_work() {
        pass.report.next_wake = Some(now);
        return;
    }
    let view = gate.store.snapshot();
    let copy = this_copy(gate);
    let jobs = super::due::jobs_here(gate, pass.core_jobs);
    let mut later: Vec<Moment> = Vec::new();
    later.extend(core_schedule::next_wake(&view, &copy));
    // Every row, whatever its window: `due` at the end of time reads each row's own due time.
    later.extend(
        core_schedule::due(&view, Moment(u64::MAX), &copy)
            .into_iter()
            .filter(|item| jobs.contains(&item.key.job))
            .map(|item| item.due_at)
            .find(|at| *at > now),
    );
    later.extend(tries_here(gate).into_iter().filter(|tr| tr.state().is_open()).filter_map(|tr| tr.lease_end()));
    let me = core_machine::MachineId(gate.machine);
    let home = super::due::run_home(gate, &view);
    let others_wait = super::take_over_wait_ms(gate)
        .unwrap_or(core_run::TAKE_OVER_WAIT_MS_DEFAULT as u64);
    let take_over_wait = core_run::take_over_wait(home, others_wait);
    for (work, _, pw) in core_run::pack_work_queued(&view) {
        let Some(run) = core_run::read_work(&view, work) else {
            continue;
        };
        if run.outcome().is_some() || gate.verbs.get(&pw.kind).is_none() {
            continue;
        }
        if let Some(exec) = run.executor() {
            if exec.machine == me {
                later.extend(pw.not_before);
                let peer_grace = home != core_run::Home::ThisMachine
                    && run.named().len() > 1
                    && exec.lease_end <= now;
                if peer_grace {
                    later.push(Moment(exec.lease_end.0.saturating_add(others_wait)));
                }
            } else if copy.joined && run.kind().may_be_taken_again && run.named().contains(&me) {
                later.push(Moment(exec.lease_end.0.saturating_add(take_over_wait)));
            }
        }
    }
    later.extend(
        view.scan(&TABLE_LEND, &[])
            .into_iter()
            .filter_map(|(_, row)| row.read::<LendRecord>())
            .filter(|lend| lend.state == core_secret::LendState::Open)
            .map(|lend| lend.until),
    );
    later.extend(
        gate.folded
            .grant
            .all()
            .filter(|(_, s)| *s == core_grant::GrantState::Standing)
            .filter_map(|(g, _)| g.kind.ends()),
    );
    if gate.folded.machine.is_in(&me)
        && let Some(temp) = gate.folded.machine.temporary_use(&me)
    {
        later.push(temp.cutoff);
    }
    pass.report.next_wake = later.into_iter().filter(|at| *at > now).min();
}
