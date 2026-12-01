//! Three markers of work owed whose carriers are a port or a holder outside the Store (step 2,
//! 4.4: "a marker, not a callback"): a lend's clean-up (Secret), a stop asked of a running try's
//! holder (Run), a notice of a refused firing (Schedule). Each is drained as far as this build's
//! ports allow; what no port can do stays, and `NOTES-J2.md` says which.

use super::due::run_here;
use super::{CoreCommit, Pass, land, words};
use crate::Gate;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_run::{TryId, TryState};
use core_schedule::{DueKey, DueRow};
use core_secret::LendRecord;
use core_secret::custody::{KIND_LEND, TABLE_LEND, WORK_LEND_CLEANUP, cleanup_seen_by};
use core_rows::store::{Batch, Draft, Expected, Marker, RowKey, View};

/// One marker cleared, with a batch, in one commit of its own.
fn clear_with(gate: &mut Gate, pass: &mut Pass<'_>, marker: &Marker, batch: Batch) {
    let c = CoreCommit::new(gate, marker.work.clone(), &marker.key).batch(batch).clear(marker.clone());
    match land(gate, c, pass.times) {
        Ok(done) => {
            pass.landed(done);
            pass.drained(1);
        }
        Err(r) => pass.refuse(r),
    }
}

// ---------------------------------------------------------------------------------------------
// secret.lend_cleanup
// ---------------------------------------------------------------------------------------------

/// `secret.lend_cleanup` (step 3, 1.2: "tried again until it is seen done"). A marker whose lend
/// needs no clean-up (no row here, not ended, seen done already) is cleared. A clean-up owed is
/// seen done through the host's sandbox port (Secret's `cleanup_seen_by`): once the sandbox says
/// so, the lend's row is recorded as cleaned up and its marker goes in the same commit; until
/// then, and on a machine whose host filled no sandbox, the marker stays and the next tick asks
/// again.
pub(super) fn lend_cleanups(gate: &mut Gate, pass: &mut Pass<'_>) {
    for marker in gate.store.markers(&WORK_LEND_CLEANUP) {
        let Some(id) = Id::from_stored(&marker.key) else {
            pass.refuse(Refusal::new(words::MARKER_UNREADABLE, "a lend's clean-up marker names no lend"));
            continue;
        };
        let key = RowKey::by_id(TABLE_LEND, id);
        let owed = gate.store.snapshot().get(&key).and_then(|row| Some((row.place, row.version(), row.read::<LendRecord>().filter(LendRecord::cleanup_owed)?)));
        // The budget is taken before the sandbox is asked: a sandbox that says "done" is asked once, and its answer
        // is recorded in the same pass.
        if !pass.take() {
            return;
        }
        let batch = match owed {
            None => Batch::new(),
            Some((place, version, lend)) => match gate.ports.with_sandbox(|sandbox| cleanup_seen_by(sandbox, &lend)) {
                Ok(cleaned) => Batch::new().expect(key.clone(), Expected::Version(version)).put(Draft::of(key, KIND_LEND, place, &cleaned)),
                Err(_) => continue,
            },
        };
        clear_with(gate, pass, &marker, batch);
    }
}

// ---------------------------------------------------------------------------------------------
// secret.retire_keys
// ---------------------------------------------------------------------------------------------

/// `secret.retire_keys` (Secret's destroy-after-commit, card T27): the commit of an erase, a
/// take-back or a rotation owes the retire of the keys its record no longer needs. Secret's
/// `resume_retires` retires them for the committed record of each marker (every key of a record
/// that reads erased or taken back, every key but the newest of one that reads kept: the old key
/// of a rotation; 0 when the step after the commit did it already), and each such marker is
/// cleared. A marker whose record is not here stays.
pub(super) fn keys_to_retire(gate: &mut Gate, pass: &mut Pass<'_>) {
    let markers = gate.store.markers(&core_secret::custody::WORK_RETIRE_KEYS);
    if markers.is_empty() {
        return;
    }
    let snapshot = gate.store.snapshot();
    let mut records = Vec::new();
    for marker in &markers {
        let Some(id) = Id::from_stored(&marker.key) else {
            pass.refuse(Refusal::new(words::MARKER_UNREADABLE, "a retire marker names no secret"));
            continue;
        };
        if let Some(r) = snapshot.get(&RowKey::by_id(core_secret::custody::TABLE_CUSTODY, id)).and_then(|r| r.read::<core_secret::CustodyRecord>()) {
            records.push((marker.clone(), r));
        }
    }
    let list: Vec<core_secret::CustodyRecord> = records.iter().map(|(_, r)| r.clone()).collect();
    let done = match core_secret::custody::resume_retires(&mut gate.keystore, &list) {
        Ok(done) => done,
        Err(r) => return pass.refuse(r),
    };
    for (marker, record) in records {
        if !done.iter().any(|k| k.secret == record.id) || !pass.take() {
            continue;
        }
        clear_with(gate, pass, &marker, Batch::new());
    }
}

// ---------------------------------------------------------------------------------------------
// run.ask_stop
// ---------------------------------------------------------------------------------------------

/// `run.ask_stop` (a cancel, a revoke, a stand-down of a running try). The core runs every try it
/// holds to its end inside the entry that starts it: between two entries of the Gate no code of
/// this process runs for any try. So a stop asked of a holder of this process is seen at once: a
/// try still stopping is closed by Run's `stop_confirmed` with its holder; a try already closed
/// (a revoke, a stand-down close it themselves) needs nothing. A try of an earlier process is
/// stopped already (the process ended; `after_restart` and the lease settle it). The marker goes
/// in each case.
// TRIAL[gate-j2-8]: Run asks the holder to stop and the design names no port to a worker; built: the tick stands for every holder of this process, which holds no running code between two entries; a worker outside the core (an organ, a model session) would need that port.
pub(super) fn stops_asked(gate: &mut Gate, pass: &mut Pass<'_>) {
    for marker in gate.store.markers(&core_run::WORK_ASK_STOP) {
        let Some(try_id) = Id::from_stored(&marker.key).map(TryId) else {
            pass.refuse(Refusal::new(words::MARKER_UNREADABLE, "a stop's marker names no try"));
            continue;
        };
        if !pass.take() {
            return;
        }
        let view = gate.store.snapshot();
        let tr = core_run::read_try(&view, try_id);
        let batch = match tr.filter(|t| t.state() == TryState::Stopping) {
            Some(t) => match t.holder().filter(|h| h.boot == gate.boot) {
                Some(holder) => {
                    let here = run_here(gate, pass.now());
                    match core_run::stop_confirmed(&view, &here, t.reference(), &holder) {
                        Ok(batch) => batch,
                        Err(r) => {
                            pass.refuse(r);
                            continue;
                        }
                    }
                }
                None => Batch::new(),
            },
            None => Batch::new(),
        };
        drop(view);
        clear_with(gate, pass, &marker, batch);
    }
}

// ---------------------------------------------------------------------------------------------
// schedule.notice_firing_refused
// ---------------------------------------------------------------------------------------------

/// `schedule.notice_firing_refused` (SC-7, C35: "tell the armer and the lead once"). The notifier
/// port carries Check-in's notice of an ask only, so the notice is the tick's report: one line
/// naming the job, its subject and the armer; the marker goes. The due row keeps its failure and
/// stays until someone disarms it.
// TRIAL[gate-j2-9]: the notifier takes only `core_checkin::Notice`, which names an ask; a refused firing has no notice form; built: one line in `TickReport.refused` (word `gate.firing_refused`) for the host to show.
pub(super) fn refused_firings(gate: &mut Gate, pass: &mut Pass<'_>) {
    for marker in gate.store.markers(&core_schedule::WORK_NOTICE_FIRING_REFUSED) {
        let Some(key) = DueKey::parse(&marker.key) else {
            pass.refuse(Refusal::new(words::MARKER_UNREADABLE, "a refused firing's marker names no due row"));
            continue;
        };
        if !pass.take() {
            return;
        }
        let row = gate.store.snapshot().get(&key.row_key()).and_then(|r| DueRow::from_row(&r));
        let armer = row.and_then(|r| r.armed_by()).map_or_else(|| "the core".to_string(), |a| a.who.to_string());
        pass.refuse(Refusal::new(
            words::FIRING_REFUSED,
            format!("a firing of {} was refused: its armer {armer} no longer holds the power; tell the armer and the project's lead", key.job),
        ));
        clear_with(gate, pass, &marker, Batch::new());
    }
}
