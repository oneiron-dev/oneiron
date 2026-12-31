//! Steps 1 and 2 of the tick: the copy's join, and the markers of work owed (step 2, 4.4: "a
//! marker, not a callback"; step 3, 1.3 ST-3).
//!
//! Each marker is drained by its notion's own function, and its batch is committed with the
//! marker cleared in the SAME commit (`CommitPlan.clear`). The clear names the token that was
//! taken: a marker written again between the read and the commit is no longer the one taken, the
//! Store refuses the whole commit (`store.marker_not_yours`), and the new marker is left for the
//! next tick (ST-3). Two independent index batches over one partition must not be joined
//! (Memory's notes: one `Upkeep` per batch). Vector fills instead share a single graph update
//! and retry separately on conflict.

use super::{CoreCommit, Pass, land, words};
use crate::Gate;
use crate::types::{CallAnswer, CallId, CallReq, HeldId, Origin, Times};
use core_base::fingerprint::Id;
use core_checkin::{AskId, AskRow, AskState, Reply};
mod model_index;

pub(crate) use model_index::{FeedRecency, RunnableVectorLook};
pub(super) use model_index::{has_runnable_vector_work, latch_stale_vector_markers};

use core_base::register::{Name, Refusal};
use core_memory::index::Embedder;
use core_rows::store::{Batch, Expected, Marker, RowKey};
use std::sync::atomic::Ordering;

/// One family of markers and the function that drains it.
// The work names and the lines are read by the tests (every marker of the workspace is named once) and the notes.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct MarkerDrain {
    pub work: Name,
    /// Who writes it, and what draining it means.
    pub what: &'static str,
    pub drain: fn(&mut Gate, &mut Pass<'_>),
}

/// The marker families of step 2, in the order the tick drains them. The order is this module's:
/// the tables first (every later step judges under them), then the fold (an act held aside whose
/// parent arrived may be the Grant a resumed act or a firing needs), then the held acts, then the
/// copy's own index work, then what leaves for people and the far side.
pub(crate) const MARKERS: &[MarkerDrain] = &[
    MarkerDrain {
        work: core_pack::catalogue::WORK_TEST_RUN,
        what: "Pack: a candidate's test run is owed; the body's test entry is run where the body is and its verdict recorded (pack.record_verdict), before the tables are built again",
        drain: super::test_runs::test_runs_owed,
    },
    MarkerDrain {
        work: core_pack::catalogue::WORK_REBUILD_VERB_TABLE,
        what: "Pack: the catalogue changed; the tables and the table of verbs are built again (open::rebuild_tables), once",
        drain: rebuild_verb_table,
    },
    MarkerDrain {
        work: core_vault::log::WORK_RETRY_HELD,
        what: "Vault: an act held aside may now fold; fold::retry_held, the steps' batches joined into one commit",
        drain: retry_held,
    },
    MarkerDrain {
        work: core_checkin::WORK_SETTLED,
        what: "Check-in: an ask settled or ended; call::resume_held on a go, call::drop_held otherwise",
        drain: settled_asks,
    },
    MarkerDrain {
        work: crate::kinds::WORK_INNER_DECIDED,
        what: "Gate: a held inner act is decided and an outer act waits on it; call::run_again runs the outer act's body again, cleared in that act's commit",
        drain: inner_acts_decided,
    },
    MarkerDrain {
        work: crate::kinds::WORK_REDACTION_SWEEP,
        what: "Gate: a redaction landed on a row a held, waiting or measured act names; call::drop_acts_of_rows_gone ends those acts, call::drop_kept_of_rows_read takes the kept answers and notes of the acts that read it, the log is compacted, cleared",
        drain: super::erase::sweep_after_redactions,
    },
    MarkerDrain {
        work: core_memory::index::WORK_VECTOR,
        what: "Memory: vectors owed; index::vector_fill_batch through the embedder port",
        drain: vectors,
    },
    MarkerDrain {
        work: core_memory::index::WORK_INDEX_OWED,
        what: "Memory: index entries owed for a stored row (a restore); index_arrived",
        drain: index_entries,
    },
    MarkerDrain {
        work: core_replica::WORK_INDEX_ARRIVAL,
        what: "Replica: a row arrived; index_arrived",
        drain: index_entries_of_arrival,
    },
    MarkerDrain {
        work: core_replica::copies::WORK_INDEX_OWED,
        what: "Replica: a row came back from an archive; index_arrived",
        drain: index_entries_of_archive,
    },
    MarkerDrain {
        work: core_memory::words::WORK_ERASE_PURGE,
        what: "Memory: an erase whose purge has not landed; core_memory::purge (ME-12)",
        drain: erase_purges,
    },
    MarkerDrain {
        work: core_memory::words::WORK_ERASE_CARRY,
        what: "Memory: a purged erase to carry on; Replica's carry_erase, the marks sent to every machine that must confirm, then Memory's case folded one confirmation per commit; cleared when complete in the vault",
        drain: super::erase::carry_erases,
    },
    MarkerDrain {
        work: core_memory::words::WORK_ERASE_SWEEP,
        what: "Memory: the old carriers to sweep; a due row of memory.erase_sweep armed, run as a Run by the due step, which clears the marker",
        drain: |g, p| super::erase::arm_sweeps(g, p, &core_memory::words::WORK_ERASE_SWEEP),
    },
    MarkerDrain {
        work: core_memory::words::WORK_ERASE_SWEEP_ARRIVED,
        what: "Memory: an arriving erase took bytes here; scrub before this machine confirms",
        drain: |g, p| super::erase::arm_sweeps(g, p, &core_memory::words::WORK_ERASE_SWEEP_ARRIVED),
    },
    MarkerDrain {
        work: core_secret::custody::WORK_RETIRE_KEYS,
        what: "Secret: the keys a committed erase, take-back or rotation no longer needs; resume_retires retires them and the marker is cleared",
        drain: super::owed::keys_to_retire,
    },
    MarkerDrain {
        work: core_secret::custody::WORK_LEND_CLEANUP,
        what: "Secret: an ended lend's clean-up; cleared when the lend needs none (no row, not ended, seen done); a clean-up owed stays: no port sees it done",
        drain: super::owed::lend_cleanups,
    },
    MarkerDrain {
        work: core_run::WORK_ASK_STOP,
        what: "Run: a stop asked of a running try's holder; the tick stands for every holder of this process (nothing runs between two entries): stop_confirmed for a stopping try, cleared",
        drain: super::owed::stops_asked,
    },
    MarkerDrain {
        work: core_schedule::WORK_NOTICE_FIRING_REFUSED,
        what: "Schedule: the armer and the lead to be told that a firing was refused; one line in the tick's report, cleared",
        drain: super::owed::refused_firings,
    },
    MarkerDrain {
        work: core_checkin::WORK_NOTICE,
        what: "Check-in: people to be told of an ask; notice() to the notifier port",
        drain: notices,
    },
    MarkerDrain {
        work: crate::kinds::WORK_OUTCOME_OWED,
        what: "Gate: the outcome of an effect outside is owed to the pack that sent it; told once at the entry its verb declared",
        drain: outcomes_owed,
    },
    MarkerDrain {
        work: crate::kinds::WORK_INTENT_OPEN,
        what: "Gate: an intent whose outcome is not recorded; effect::work, called once",
        drain: open_intents,
    },
    MarkerDrain {
        work: crate::kinds::WORK_STANDING_ACCESS,
        what: "Gate: the access records of the Owner's reads that stood when this Gate opened, and the receipt lines that name one, leave a page a tick; cleared by the Store's upkeep, once the log is compacted behind the last",
        drain: super::standing_access::take_a_page_out,
    },
    // Right behind the access records: a tick takes a page out for one of the two (`peer_receipt_lines`).
    MarkerDrain {
        work: crate::kinds::WORK_PEER_RECEIPT_LINES,
        what: "Gate: the receipt lines that stayed here, name a row of the Gate's own receipts and stood when this Gate opened, leave a page a tick; cleared by the Store's upkeep, once the log is compacted behind the last",
        drain: super::peer_receipt_lines::take_a_page_out,
    },
    MarkerDrain {
        work: crate::kinds::WORK_MODEL_IDS,
        what: "Gate: a stored row names something with no short number; model_ids::give gives it in the tick's upkeep, one commit each, after what is due; on a machine that handed the numbers on, cleared here",
        drain: super::model_ids::drop_owed,
    },
];

/// Step 2: every family of [`MARKERS`], in order.
pub(super) fn drain_all(gate: &mut Gate, pass: &mut Pass<'_>) {
    for request in crate::budget::park_requests(gate) {
        if !pass.take() {
            return;
        }
        let planned = crate::budget::apply_park(gate, request, pass.times);
        match planned.and_then(|c| land(gate, c, pass.times)) {
            Ok(done) => pass.landed(done),
            Err(r) => pass.refuse(r),
        }
    }
    for family in MARKERS {
        (family.drain)(gate, pass);
    }
    drain_budget(gate, pass);
}

fn drain_budget(gate: &mut Gate, pass: &mut Pass<'_>) {
    let mut tried = std::collections::BTreeSet::new();
    loop {
        let inputs = match crate::budget::next(gate) {
            Ok(keys) => keys,
            Err(r) => return pass.refuse(r),
        };
        let mut any = false;
        for k in inputs {
            if !tried.insert(k.clone()) {
                continue;
            }
            if !pass.take() {
                return;
            }
            any = true;
            let planned = crate::budget::dispatch(gate, k, pass.times);
            match planned.and_then(|c| land(gate, c, pass.times)) {
                Ok(done) => pass.landed(done),
                Err(r) => pass.refuse(r),
            }
        }
        if !any {
            return;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Step 1: has this copy joined
// ---------------------------------------------------------------------------------------------

/// Step 1. The join landed (Replica's `replica.made_current`, written with "joined"): the Gate's
/// copy state is read again from Replica's row, so that from this tick on the work that came with
/// the image may be claimed ("queued work starts on join, and nothing is lost"). Until then every
/// later step reads `gate.copy` as it is: on a copy that has not joined, `due` and `claim_due`
/// leave out every row and try that came with the image (GA-10, SC-5, RP-12), while the copy's own
/// drains (step 2) run (`may_run(DrainOwnMarkers)`).
// CHOICE[C58]: until the copy joins, the join's own work and the copy's own drains run; the rest waits.
pub(super) fn copy_joined(gate: &mut Gate, pass: &mut Pass<'_>) {
    let markers = gate.store.markers(&core_replica::copies::WORK_MADE_CURRENT);
    if markers.is_empty() || !pass.take() {
        return;
    }
    let view = gate.store.snapshot();
    let had_joined = gate.copy.joined;
    if let Some((_, row)) = core_replica::copies::copy_state_row(&view) {
        gate.copy = core_rows::replica::CopyState {
            storage: row.storage,
            joined: row.joined,
        };
    }
    // A copy that has just joined may seal to a public key again: the acts parked for the encryption policy are
    // owed their next run at the next tick (`Gate::parked_seals_owed`), whichever way the join landed.
    gate.parked_seals_owed |= gate.copy.joined && !had_joined;
    gate.refresh_read_handle();
    let n = markers.len();
    let mut c = CoreCommit::new(gate, core_replica::copies::WORK_MADE_CURRENT, b"");
    for m in markers {
        c = c.clear(m);
    }
    match land(gate, c, pass.times) {
        Ok(done) => {
            pass.landed(done);
            pass.drained(n);
        }
        Err(r) => pass.refuse(r),
    }
}

// ---------------------------------------------------------------------------------------------
// Pack, Vault
// ---------------------------------------------------------------------------------------------

/// `pack.rebuild_verb_table`: the tables are built again once for every marker there is, then
/// every marker is cleared in one commit, with the due rows of the jobs that came into force
/// (Schedule's `arm_jobs_in_force`: "an install for a pack's"; a job armed already is left as it
/// is). A refusal leaves them all for the next tick.
fn rebuild_verb_table(gate: &mut Gate, pass: &mut Pass<'_>) {
    let work = core_pack::catalogue::WORK_REBUILD_VERB_TABLE;
    let markers = gate.store.markers(&work);
    if markers.is_empty() || !pass.take() {
        return;
    }
    // Need G2: a pack the catalogue no longer holds in any state but "removed" keeps no told mark and no place in the feed.
    if let Err(r) = crate::open::rebuild_tables(gate, pass.times)
        .and_then(|()| super::hear::drop_removed(gate, pass))
    {
        pass.refuse(r);
        return;
    }
    // TRIAL[gate-j2-6]: the commit that puts a pack in force holds its jobs' first due rows (card T17, `core_body::pack`); this arming is kept for what comes into force another way (a pack switched on again, an accepted upgrade), in the commit that clears the marker. A job armed already is left as it is.
    let (armed, refused) = match super::due::arm_jobs_in_force(gate, pass) {
        Ok(result) => result,
        Err(r) => {
            pass.refuse(r);
            return;
        }
    };
    for r in refused {
        pass.refuse(r);
    }
    let n = markers.len();
    let mut c = CoreCommit::new(gate, work, b"").batch(armed);
    for m in markers {
        c = c.clear(m);
    }
    match land(gate, c, pass.times) {
        Ok(done) => {
            pass.landed(done);
            pass.drained(n);
        }
        Err(r) => pass.refuse(r),
    }
}

/// `vault.retry_held`: G4's `retry_held` folds every act whose wait landed, chained, from one read
/// state; its steps' batches are joined in order into ONE commit that clears exactly the markers
/// that read state held. The commit door folds only the plan's own acts, so the folded state the
/// steps leave is put on the Gate here, at the number of the commit that landed (G4's notes).
// TRIAL[gate-g7-tick-3]: `retry_held` takes every marker at once, so the budget counts it as one step however many acts it folds.
fn retry_held(gate: &mut Gate, pass: &mut Pass<'_>) {
    gate.publish_after(|gate| retry_and_fold(gate, pass));
}

fn retry_and_fold(gate: &mut Gate, pass: &mut Pass<'_>) {
    let read = gate.read_state(pass.times);
    let markers = read.snapshot.markers(&core_vault::log::WORK_RETRY_HELD);
    if markers.is_empty() || !pass.take() {
        return;
    }
    let steps = match gate.with_mldsa87(|| crate::fold::retry_held(&read)) {
        Ok(steps) => steps,
        Err(r) => {
            pass.refuse(r);
            return;
        }
    };
    drop(read);
    let n = markers.len();
    let next = steps.last().map(|s| s.next.clone());
    let mut c = CoreCommit::new(gate, core_vault::log::WORK_RETRY_HELD, b"");
    for s in steps {
        c = c.batch(s.batch);
    }
    for m in markers {
        c = c.clear(m);
    }
    match land(gate, c, pass.times) {
        Ok(done) => {
            if let Some(mut next) = next {
                next.store_seq = done.committed.seq;
                let before = std::mem::replace(&mut gate.folded, std::sync::Arc::new(next));
                gate.end_organs_of_ended_grants(&before);
            }
            pass.landed(done);
            pass.drained(n);
        }
        Err(r) => pass.refuse(r),
    }
}

// ---------------------------------------------------------------------------------------------
// Check-in
// ---------------------------------------------------------------------------------------------

/// True when the ask settled with a go the held act may go on from (step 3, 1.15: answered with a
/// go, the window passed, gone ahead on silence; bound and spent are a go the Gate already used,
/// and `resume_held` finds it spent, GA-4).
fn is_go(ask: &AskRow) -> bool {
    if core_checkin::ask::opening::is_opening(ask) {
        return match ask.state {
            AskState::Answered => ask
                .settlement
                .as_ref()
                .is_some_and(|s| matches!(s.reply, Reply::ApproveOnce | Reply::ApproveAlways)),
            AskState::Bound | AskState::Spent => true,
            _ => false,
        };
    }
    match ask.state {
        AskState::Answered => ask
            .settlement
            .as_ref()
            .is_some_and(|s| s.reply != Reply::Deny),
        AskState::WindowPassed | AskState::GoneAhead | AskState::Bound | AskState::Spent => true,
        _ => false,
    }
}

/// True when the held act of a settled ask takes words back: an act of the class erase (a pack's as well as the
/// core's) or Memory's redaction (`memory.redact`, whose class is the one that deletes items). The fan-out's ruling
/// REDACTION-SWEEP: a redaction owes what an erase owes.
fn takes_words_back(view: &dyn core_rows::store::View, ask: &AskRow) -> bool {
    ask.act.class == core_checkin::classes::ERASE
        || crate::call::read_held(view, &HeldId(ask.act.held_act))
            .is_some_and(|(held, _)| held.verb == crate::core_body::part_a::memory::REDACT)
}

/// `checkin.settled`: the held act of that ask goes on (`call::resume_held`) on a go, and is
/// dropped (`call::drop_held`) otherwise (step 3, 1.17 rows "resume" and "drop").
///
/// The packs' need MR18-1 (the design's rule "an erase leaves nothing", step 3, 1.5): an erase whose ask settled is
/// taken on FIRST, and so is a held redaction ([`takes_words_back`]), so a yes given between the Owner's confirm of
/// one and this tick is read after its mark is in the store, and a held act whose chain read the row ends dropped
/// below with nothing sent. The limit, open: an erase whose go did not end in this pass (its resume refused with
/// nothing written, its marker kept) holds no other go back, so a yes read after it may still resume an act that
/// read the row; holding every go back instead would stall every yes of the vault for as long as that erase cannot
/// land (a pack removed while its erase is held), so it is not done here.
fn settled_asks(gate: &mut Gate, pass: &mut Pass<'_>) {
    let view = gate.store.snapshot();
    let ask_of = |marker: &Marker| {
        Id::from_stored(&marker.key)
            .and_then(|id| core_checkin::read_ask(&view, AskId(id)).ok())
            .map(|(ask, _)| ask)
    };
    let (first, then): (Vec<_>, Vec<_>) = gate
        .store
        .markers(&core_checkin::WORK_SETTLED)
        .into_iter()
        .map(|marker| (ask_of(&marker), marker))
        .partition(|(ask, _)| ask.as_ref().is_some_and(|ask| takes_words_back(&view, ask)));
    drop(view);
    for (_, marker) in first.into_iter().chain(then) {
        if !pass.take() {
            return;
        }
        match settle_one(gate, &marker, pass) {
            Ok(true) => pass.drained(1),
            Ok(false) => {}
            Err(r) => pass.refuse(r),
        }
    }
    resume_covered_quote_holds(gate, pass);
}

fn resume_covered_quote_holds(gate: &mut Gate, pass: &mut Pass<'_>) {
    let pending = crate::meter::pending_quote_holds(&gate.store.snapshot());
    if pending.is_empty() {
        return;
    }
    for qh in pending {
        if !pass.has_budget() {
            return;
        }
        let Some((answer, _)) = crate::call::resume_quote_by_standing(gate, qh.held, pass.times)
        else {
            continue;
        };
        let _ = pass.take();
        match answer {
            CallAnswer::Done { receipt, .. } | CallAnswer::Held { receipt, .. } => {
                pass.receipt(receipt);
                pass.drained(1);
            }
            CallAnswer::Refused { refusal, receipt } => {
                if let Some(receipt) = receipt {
                    pass.receipt(receipt);
                }
                pass.refuse(refusal);
            }
        }
    }
}

/// `gate.inner_decided`: each outer act whose held inner act is decided runs again, in the same pass
/// that resumed or dropped the inner act (this family follows `checkin.settled`). The act's own commit
/// clears the marker (applied, kept waiting on another inner act, or refused with a receipt); with no
/// commit, a marker whose waiting act is gone is cleared alone and any other stays for the next tick.
/// An outer act that is a due job's firing has its try parked on its own held id: it ends as the act ends.
fn inner_acts_decided(gate: &mut Gate, pass: &mut Pass<'_>) {
    let work = crate::kinds::WORK_INNER_DECIDED;
    for marker in gate.store.markers(&work) {
        if !pass.take() {
            return;
        }
        let Some(inner) = Id::from_stored(&marker.key).map(HeldId) else {
            pass.refuse(Refusal::new(
                words::MARKER_UNREADABLE,
                "a decided inner act's marker names no held act",
            ));
            continue;
        };
        let waiting = crate::call::read_waiting(&gate.store.snapshot(), &inner).map(|(row, _)| row);
        // An answer its verb keeps nowhere stood on the row for this one hand-over (`WaitingAct::handed`
        // or the companion row for a `runs_armers_program` firing). A row that is gone may have held one.
        let handed_over = waiting.as_ref().is_none_or(|row| row.handed.is_some())
            || crate::call::waiting::read_waiting_program(&gate.store.snapshot(), &inner).is_some();
        let next = waiting.as_ref().map(|row| crate::judge::held_of(row.call));
        let firing = waiting.and_then(|row| {
            row.origin
                .job_work()
                .map(|work| (core_run::WorkId(work), crate::judge::held_of(row.call)))
        });
        // The ruling "a Grant taken back ends a reserved job", and Run's fence, BEFORE the body runs
        // again (the resume itself judges the pack, not the armer): a firing whose try was revoked,
        // whose armer's Grant was taken back since it waited, or whose try is no longer this machine's
        // open one does not go on. Its waiting row and the key of its call leave with the marker in
        // one commit; after a take-back its try is closed as REVOKED by Run's `grant_rechecked` (the
        // ruling's own path), any other stop ends it failed with Run's word.
        if let Some((work, held)) = firing
            && let Some(word) = super::waits::firing_stopped(gate, work, pass.times)
        {
            match drop_waiting(gate, &inner, marker, pass.times) {
                Ok(done) => {
                    pass.landed(done);
                    pass.drained(1);
                    if handed_over {
                        sweep_after_hand_over(gate, pass);
                    }
                    if word == core_run::words::GRANT_GONE {
                        super::waits::revoke_firing(gate, pass, work);
                    } else {
                        super::due::end_held_firing(
                            gate,
                            pass,
                            work,
                            held,
                            core_run::EndHow::Failed { cause: word },
                            &[],
                        );
                    }
                }
                Err(r) => pass.refuse(r),
            }
            continue;
        }
        let (answer, told) = crate::call::run_again(gate, inner, vec![marker.clone()], pass.times);
        // The row left with the commit that ended the wait: what carried the handed answer leaves the files here. Where
        // that commit handed an answer on to the act that waits for this one, the next tick hands it over there, and its
        // sweep takes what carried both: the files are written once for an answer, however many acts it goes through.
        let goes_on = next.is_some_and(|act| {
            let waits = crate::call::read_waiting(&gate.store.snapshot(), &act);
            waits.is_some_and(|(row, _)| row.handed.is_some())
        });
        if handed_over && !goes_on {
            sweep_after_hand_over(gate, pass);
        }
        let how = match answer {
            CallAnswer::Done { receipt, .. } => {
                pass.receipt(receipt);
                Some(core_run::EndHow::Done)
            }
            CallAnswer::Held { receipt, .. } => {
                pass.receipt(receipt);
                None
            }
            CallAnswer::Refused { refusal, receipt } => {
                let cause = refusal.word.clone();
                let gone = receipt.is_none() && cause == crate::words::HELD_ACT_GONE;
                let ended = receipt.is_some();
                if let Some(receipt) = receipt {
                    pass.receipt(receipt);
                }
                pass.refuse(refusal);
                if gone {
                    match land(
                        gate,
                        CoreCommit::new(gate, work.clone(), &marker.key).clear(marker),
                        pass.times,
                    ) {
                        Ok(done) => pass.landed(done),
                        Err(r) => pass.refuse(r),
                    }
                }
                if !ended {
                    continue;
                }
                Some(core_run::EndHow::Failed { cause })
            }
        };
        pass.drained(1);
        if let (Some((work, held)), Some(how)) = (firing, how) {
            super::due::end_held_firing(gate, pass, work, held, how, &super::due::asked_of(told));
        }
    }
}

fn sweep_after_hand_over(gate: &mut Gate, pass: &mut Pass<'_>) {
    if let Err(r) = crate::commit::compact_after_hand_over(gate) {
        pass.refuse(r);
    }
}

/// A waiting act that may not run again is dropped: its row (as read) and the key of its call
/// leave, and the marker that owed its continuation is cleared, in ONE commit of the core.
// TRIAL[join-waiting-drop]: the call door has a drop for a held act (`call::drop_held_clearing`, with a receipt of the act and its key at the stage "ended") and none for a waiting one; until it has, the tick deletes the two rows itself and the act gets no receipt of its own.
fn drop_waiting(
    gate: &mut Gate,
    inner: &HeldId,
    marker: Marker,
    times: Times,
) -> Result<crate::types::CommitDone, Refusal> {
    crate::effect::duplex::abort_for_wait(gate, *inner);
    let mut batch = Batch::new();
    let snapshot = gate.store.snapshot();
    if let Some((row, version)) = crate::call::read_waiting(&snapshot, inner) {
        let key = RowKey::by_id(crate::kinds::TABLE_WAITING, inner.0);
        batch = batch
            .expect(key.clone(), Expected::Version(version))
            .delete(key)
            .delete(RowKey::by_id(crate::kinds::TABLE_CALL, row.call.0));
        if crate::call::waiting::read_waiting_program(&snapshot, inner).is_some() {
            batch = batch.delete(crate::call::waiting::waiting_program_key(inner));
        }
    }
    let c = CoreCommit::new(gate, crate::kinds::WORK_INNER_DECIDED, &marker.key)
        .batch(batch)
        .clear(marker);
    land(gate, c, times)
}

/// One settled ask. First G7-effect's own asks (about a send whose outcome is unknown):
/// `effect::route_settled` settles them and clears their marker in that commit; an ask of its
/// that still waits keeps its marker. Every other ask belongs to a held act.
///
/// The held act is resumed (or dropped) with its marker cleared in the act's own commit
/// (`call::resume_held_clearing`): the answer's spend, the act's rows and the clear land together.
/// A commit that ends the act always carries the clear (applied, or refused with a receipt). When
/// nothing was committed because the held act is gone already (GA-4), the marker is cleared in a
/// commit of its own; any other refusal with no receipt (a stale commit, a marker written again)
/// keeps it for the next tick (ST-3).
///
/// A held act that was a due job's firing has its try parked on the held row (j2-14): once the act
/// is over, the try is woken and ended (done when the act applied, failed with the word
/// otherwise), so the Schedule's answer at the due step moves the job to its next occurrence.
pub(crate) fn settle_one(
    gate: &mut Gate,
    marker: &Marker,
    pass: &mut Pass<'_>,
) -> Result<bool, Refusal> {
    let id = Id::from_stored(&marker.key).map(AskId).ok_or_else(|| {
        Refusal::new(
            words::MARKER_UNREADABLE,
            "a settled ask's marker names no ask",
        )
    })?;
    if let Some((_, ask)) = crate::budget::review_of(&gate.store.snapshot(), id)? {
        return acknowledge(gate, marker, pass, ask);
    }
    if let Some(routed) = crate::effect::route_settled(gate, id, pass.times) {
        return match routed {
            Ok(receipt) => {
                pass.receipt(receipt);
                Ok(true)
            }
            Err(r) if r.word == crate::effect::words::ASK_NOT_SETTLED => Ok(false),
            Err(r) => Err(r),
        };
    }
    let (ask, _) = core_checkin::read_ask(&gate.store.snapshot(), id)?;
    if ask.state.is_waiting() {
        // Nothing settled yet; the marker stays until the ask settles.
        return Ok(false);
    }
    let held = HeldId(ask.act.held_act);
    let firing = crate::call::read_held(&gate.store.snapshot(), &held)
        .and_then(|(row, _)| row.origin.job_work().map(core_run::WorkId));
    // Check-in's `owed_markers` (its second pass, item 2; tick-4): the settled marker taken here and
    // the ask's notice marker, if still owed, leave in the act's own commit, not in commits of their own.
    // The ruling "a Grant taken back ends a reserved job": the resume checks the try first. A
    // firing whose try was revoked, or whose armer's Grant was taken back since it parked, does not
    // go on, whatever the ask's answer says (the resume itself judges the pack, not the armer).
    // Its held act is dropped; Check-in withdraws the go that was not bound (CK-12) and owes this
    // marker again, so the next tick finds the act gone and clears the marker alone.
    if is_go(&ask)
        && firing.is_some_and(|work| super::waits::firing_revoked(gate, work, pass.times))
    {
        let receipt = crate::call::drop_held_clearing(
            gate,
            held,
            core_run::words::GRANT_GONE,
            Vec::new(),
            pass.times,
        )?;
        pass.receipt(receipt);
        return Ok(true);
    }
    // The packs' needs CHAN-R5 and TAG-N8, by the same path: a held act bound to a row that is gone or changed, or
    // made from a row that was erased or redacted since, does not go on, whatever the ask's answer says. It ends
    // dropped with the word of a changed envelope.
    let read = gate.read_state(pass.times);
    if is_go(&ask)
        && crate::call::read_held(&read.snapshot, &held)
            .is_some_and(|(row, _)| !crate::call::held_rows_stand(gate, &read, &row))
    {
        let receipt = crate::call::drop_held_clearing(
            gate,
            held,
            crate::effect::words::ENVELOPE_CHANGED,
            Vec::new(),
            pass.times,
        )?;
        pass.receipt(receipt);
        return Ok(true);
    }
    let mut clear = vec![marker.clone()];
    for (work, key) in core_checkin::owed_markers(id) {
        clear.extend(
            gate.store
                .markers(&work)
                .into_iter()
                .filter(|m| m.key == key && m != marker),
        );
    }
    let mut asked = Vec::new();
    let (end, how) = if is_go(&ask) {
        let (answer, told) = crate::call::resume_held_on_its_yes(gate, held, clear, pass.times);
        asked = super::due::asked_of(told);
        match answer {
            CallAnswer::Done { receipt, .. } => {
                pass.receipt(receipt);
                (Ended::InTheActsCommit, Some(core_run::EndHow::Done))
            }
            CallAnswer::Held { receipt, .. } => {
                pass.receipt(receipt);
                (Ended::InTheActsCommit, None)
            }
            // q58: an act a key on its caller's own device must sign stays held with its yes, its frame asked under
            // its call; the caller's next telling of that call signs it and lands it. Nothing is refused: the marker
            // is cleared alone, so the tick does not resume it again.
            answer if crate::call::waits_for_its_device(&answer) => (Ended::Gone, None),
            CallAnswer::Refused { refusal, receipt } => {
                let cause = refusal.word.clone();
                let end = match receipt {
                    Some(receipt) => {
                        pass.receipt(receipt);
                        Ended::InTheActsCommit
                    }
                    None if refusal.word == crate::words::HELD_ACT_GONE => Ended::Gone,
                    None => Ended::NotYet,
                };
                let keep_suspended = cause == crate::meter::no_room().word;
                pass.refuse(refusal);
                let how = (!keep_suspended).then_some(core_run::EndHow::Failed { cause });
                (end, how)
            }
        }
    } else {
        let word = ask.closed.clone().unwrap_or(words::ASK_DENIED);
        match crate::call::drop_held_clearing(gate, held, word.clone(), clear, pass.times) {
            Ok(receipt) => {
                pass.receipt(receipt);
                (
                    Ended::InTheActsCommit,
                    Some(core_run::EndHow::Failed { cause: word }),
                )
            }
            // The act is gone already: the Gate dropped it in the commit that closed its ask (an erase's sweep, the
            // end of its outer act). Nothing is refused: the marker is cleared alone.
            Err(refusal) if refusal.word == crate::words::HELD_ACT_GONE => (Ended::Gone, None),
            Err(refusal) => {
                pass.refuse(refusal);
                (Ended::NotYet, None)
            }
        }
    };
    if let (Some(work), Some(how), Ended::InTheActsCommit) = (firing, how, end) {
        super::due::end_held_firing(gate, pass, work, held, how, &asked);
    }
    match end {
        Ended::InTheActsCommit => Ok(true),
        Ended::NotYet => Ok(false),
        Ended::Gone => {
            let c = CoreCommit::new(gate, core_checkin::WORK_SETTLED, &marker.key)
                .clear(marker.clone());
            let done = land(gate, c, pass.times)?;
            pass.landed(done);
            Ok(true)
        }
    }
}

/// How the held act of a settled ask ended, for its marker.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// A commit ended the act and cleared the marker with it.
    InTheActsCommit,
    /// The held act was gone already, or it waits for its caller's own device to sign it (q58): nothing committed,
    /// the marker is cleared alone.
    Gone,
    /// Nothing committed for another reason: the marker stays for the next tick.
    NotYet,
}

fn acknowledge(
    gate: &mut Gate,
    marker: &Marker,
    pass: &mut Pass<'_>,
    ask: AskRow,
) -> Result<bool, Refusal> {
    if ask.state.is_waiting() {
        return Ok(false);
    }
    let mut c = CoreCommit::new(gate, Name::new("gate.budget_ack"), &marker.key);
    c.place = ask.act.place;
    let view = gate.store.snapshot();
    if is_go(&ask) {
        let here = core_checkin::Here {
            machine: gate.machine,
            copy: gate.copy.storage,
            now: pass.times.authority,
        };
        c.batch = core_checkin::spend(&view, ask.id, ask.act.held_act, ask.act.effect, &here)?;
    }
    let ack = crate::budget::ack_key(ask.id);
    if core_rows::store::View::get(&view, &ack).is_none() {
        c.batch = c
            .batch
            .expect(ack.clone(), Expected::Absent)
            .put(core_rows::store::Draft::of(
                ack,
                crate::budget::FACT,
                c.place,
                &(ask.id, ask.state),
            ));
    }
    for (work, key) in core_checkin::owed_markers(ask.id) {
        c.clear.extend(
            gate.store
                .markers(&work)
                .into_iter()
                .filter(|m| m.key == key),
        );
    }
    pass.landed(land(gate, c, pass.times)?);
    Ok(true)
}

fn in_app(gate: &Gate, id: AskId) -> Result<bool, Refusal> {
    let Some((_, ask)) = crate::budget::review_of(&gate.store.snapshot(), id)? else {
        return Ok(false);
    };
    if !ask
        .reached()
        .iter()
        .any(|p| gate.folded.owners().contains(p))
    {
        return Err(Refusal::new(
            Name::new("gate.budget_no_owner"),
            "no Owner can reach the budget review",
        ));
    }
    Ok(true)
}

/// `checkin.notice`: `notice` handed to the host notifier port and, for the agents on the rung,
/// to every installed pack entry filling `checkin.notifier checkin.notifier.send` (`Origin::Asked`),
/// standing side by side so people are told as before. With neither filled, the host lists the
/// open asks (`open_asks`), so nothing is owed and the marker goes; a notifier or pack fill that
/// did not send (or was refused) keeps the marker for the next tick. An ask that no longer waits
/// needs no notice.
fn notices(gate: &mut Gate, pass: &mut Pass<'_>) {
    for marker in gate.store.markers(&core_checkin::WORK_NOTICE) {
        if !pass.take() {
            return;
        }
        let Some(id) = Id::from_stored(&marker.key).map(AskId) else {
            pass.refuse(Refusal::new(
                words::MARKER_UNREADABLE,
                "a notice's marker names no ask",
            ));
            continue;
        };
        let delivered = match in_app(gate, id) {
            Ok(in_app) => in_app,
            Err(r) => {
                pass.refuse(r);
                continue;
            }
        };
        let told = delivered || {
            let snap = gate.store.snapshot();
            match core_checkin::notice(&snap, id) {
                None => true,
                Some(notice) => {
                    let ask_place = core_checkin::read_ask(&snap, id)
                        .ok()
                        .map_or_else(core_vault::log::log_place, |(ask, _)| ask.act.place);
                    let agents: Vec<Id> = notice
                        .to
                        .iter()
                        .filter(|p| {
                            gate.folded.people.kind(p) == Some(core_people::PersonKind::Agent)
                        })
                        .map(|p| p.0)
                        .collect();
                    let host_key = (notice.ask, notice.rung, notice.held, None);
                    let host_told = match &gate.ports.notifier {
                        None => true,
                        Some(_) if gate.notice_told.contains(&host_key) => true,
                        Some(notifier) => {
                            let sent = notifier.send(&notice) == core_checkin::port::Delivery::Sent;
                            if sent {
                                gate.notice_told.insert(host_key);
                            }
                            sent
                        }
                    };
                    drop(snap);
                    let pack_told = if agents.is_empty() {
                        true
                    } else {
                        ask_notifier_fillers(gate, pass, &notice, &agents, ask_place)
                    };
                    host_told && pack_told
                }
            }
        };
        if !told {
            continue;
        }
        let c = CoreCommit::new(gate, core_checkin::WORK_NOTICE, &marker.key).clear(marker.clone());
        match land(gate, c, pass.times) {
            Ok(done) => {
                gate.notice_told.retain(|(ask, ..)| *ask != id);
                pass.landed(done);
                pass.drained(1);
            }
            Err(r) => pass.refuse(r),
        }
    }
}

/// Asks every ACTIVE pack entry in `gate.verbs` filling `checkin.notifier checkin.notifier.send`
/// for `agents`, as that pack's own act under `Origin::Asked` at `ask_place`. Packs not installed
/// or switched off are absent from `gate.verbs` and are neither called nor block marker clearing.
/// An active filler whose compiled body this machine lacks (`VerbBody::NotHere`) leaves the marker
/// quietly with no refusal logged, as `tell_outcome` does. A filler that already answered
/// `Delivery::Sent` for this `(ask, rung, held)` notice is not told a second time.
fn ask_notifier_fillers(
    gate: &mut Gate,
    pass: &mut Pass<'_>,
    notice: &core_checkin::port::Notice,
    agents: &[Id],
    ask_place: core_rows::scope::Place,
) -> bool {
    use core_pack_api::{ActInput, PortCall, notifier};
    let line = PortCall::new(notifier::PORT, notifier::SEND);
    let fillers: Vec<(Name, Name, bool)> = gate
        .verbs
        .iter()
        .filter(|row| row.owner != core_pack::CORE && row.entry.decl.fills.as_ref() == Some(&line))
        .map(|row| {
            (
                row.owner.clone(),
                row.entry.decl.name.clone(),
                !matches!(row.body, crate::verbs::VerbBody::NotHere),
            )
        })
        .collect();
    if fillers.is_empty() {
        return true;
    }
    let port_notice = notifier::Notice {
        ask: notice.ask.0,
        to: agents.to_vec(),
        rung: notice.rung,
        class: notice.class.clone(),
        effect: notice.effect,
        held: notice.held,
    };
    let request = postcard::to_allocvec(&port_notice).expect("a notice is plain data");
    let mut all_sent = true;
    for (pack, entry, body_here) in fillers {
        let told_key = (
            notice.ask,
            notice.rung,
            notice.held,
            Some((pack.clone(), entry.clone())),
        );
        if gate.notice_told.contains(&told_key) {
            continue;
        }
        if !body_here {
            // Active in this vault, but this machine lacks the matching body: keep the marker
            // quietly without logging a refusal each tick, mirroring `tell_outcome`.
            all_sent = false;
            continue;
        }
        let seq = core_rows::store::View::seq(&gate.store.snapshot());
        let req = CallReq {
            call: CallId::of(&[
                notifier::PORT.as_str().as_bytes(),
                pack.as_str().as_bytes(),
                &request,
                &pass.times.recording.0.to_le_bytes(),
                &seq.to_le_bytes(),
            ]),
            verb: entry,
            input: ActInput {
                args: request.clone(),
                ..ActInput::default()
            }
            .encode(),
            presented: core_people::Presented::OneMachine,
            for_whom: None,
            place: ask_place,
        };
        let origin = Origin::Asked {
            pack: pack.clone(),
            line: line.clone(),
        };
        match crate::call::run(gate, req, origin, pass.times) {
            CallAnswer::Done { output, .. } => {
                match postcard::from_bytes::<notifier::Delivery>(&output) {
                    Ok(notifier::Delivery::Sent) => {
                        gate.notice_told.insert(told_key);
                    }
                    Ok(notifier::Delivery::NotSent) => {
                        all_sent = false;
                    }
                    Err(_) => {
                        pass.refuse(Refusal::new(
                            crate::words::INPUT_UNREADABLE,
                            format!(
                                "the answer of {} from {pack} does not read as its form",
                                notifier::PORT
                            ),
                        ));
                        all_sent = false;
                    }
                }
            }
            CallAnswer::Refused { refusal, .. } => {
                pass.refuse(refusal);
                all_sent = false;
            }
            CallAnswer::Held { .. } => {
                pass.refuse(Refusal::new(
                    crate::words::NOT_AVAILABLE_HERE,
                    format!("the ask of {} was held", notifier::PORT),
                ));
                all_sent = false;
            }
        }
    }
    all_sent
}

// ---------------------------------------------------------------------------------------------
// Memory and Replica: the index
// ---------------------------------------------------------------------------------------------

const VECTOR_BATCH_MAX: usize = 64;

/// `memory.index.vector`: with no embedder port the markers stay (the word index and the graph
/// walk answer meanwhile). Budget one step per runnable marker and yield between batches.
fn vectors(gate: &mut Gate, pass: &mut Pass<'_>) {
    match model_index::owe_after_bind(gate, pass.times) {
        Ok(Some(done)) => pass.landed(done),
        Ok(None) => {}
        Err(r) => pass.refuse(r),
    }
    let Some(ready) = model_index::bound_index_embedder(gate) else {
        return;
    };
    let snap = gate.store.snapshot();
    model_index::prune_marker_state(gate, &snap);
    // Don't read thousands of pending markers while the embedder has all it can work on.
    if ready.embedder.progress().is_none() {
        return;
    }
    let mut pending = snap.markers(&core_memory::index::WORK_VECTOR).into_iter();
    drop(snap);
    while !pending.as_slice().is_empty() {
        let Some(progress) = ready.embedder.progress() else {
            return;
        };
        let times = pass.times;
        let chunk: Vec<_> = {
            let snap = gate.store.snapshot();
            let feed = FeedRecency::of(gate);
            pending
                .by_ref()
                .filter(|m| ready.runnable(gate, &snap, m, progress, times, &feed))
                .take(VECTOR_BATCH_MAX)
                .take_while(|_| pass.take())
                .collect()
        };
        if chunk.is_empty() {
            return;
        }
        match model_index::vector_batch_bound(gate, &chunk, ready.embedder.as_ref(), pass.times) {
            Ok(Some((done, cleared))) => {
                pass.landed(done);
                pass.drained(cleared);
            }
            Ok(None) => {}
            Err(model_index::BatchFailure::Refused(r)) => pass.refuse(r),
            Err(model_index::BatchFailure::Retry(markers)) => {
                retry_vectors(gate, pass, markers, ready.embedder.as_ref());
            }
        }
        if vector_door_waits(gate, pass) || chunk.len() < VECTOR_BATCH_MAX {
            return;
        }
    }
}

/// These markers were already charged to the pass. Recheck each against the new snapshot.
fn retry_vectors(
    gate: &mut Gate,
    pass: &mut Pass<'_>,
    markers: Vec<&Marker>,
    embedder: &dyn Embedder,
) {
    for marker in markers {
        if vector_door_waits(gate, pass) {
            return;
        }
        match vector_one(gate, marker, embedder, pass.times) {
            Ok(Some(done)) => {
                pass.landed(done);
                pass.drained(1);
            }
            Ok(None) => {}
            Err(r) => pass.refuse(r),
        }
    }
}

fn vector_door_waits(gate: &Gate, pass: &mut Pass<'_>) -> bool {
    let waiting = gate
        .door_waiting
        .as_ref()
        .is_some_and(|line| line.load(Ordering::SeqCst));
    if waiting {
        pass.report.more = true;
    }
    waiting
}

/// One vector marker (Memory's notes): `Filled`, the batch and the clear in one commit;
/// `NothingOwed`, the clear alone; `NoAnswer`, nothing, and the marker stays.
pub(crate) fn vector_one(
    gate: &mut Gate,
    marker: &Marker,
    embedder: &dyn Embedder,
    times: Times,
) -> Result<Option<crate::types::CommitDone>, Refusal> {
    model_index::vector_one_bound(gate, marker, embedder, times)
}

fn index_entries(gate: &mut Gate, pass: &mut Pass<'_>) {
    index_family(gate, pass, core_memory::index::WORK_INDEX_OWED);
}

fn index_entries_of_arrival(gate: &mut Gate, pass: &mut Pass<'_>) {
    index_family(gate, pass, core_replica::WORK_INDEX_ARRIVAL);
}

fn index_entries_of_archive(gate: &mut Gate, pass: &mut Pass<'_>) {
    index_family(gate, pass, core_replica::copies::WORK_INDEX_OWED);
}

/// The three markers of index entries owed for a stored row name one thing (Memory's notes): each
/// is drained by `index_arrived` with the table of kinds in force, plus its clear.
fn index_family(gate: &mut Gate, pass: &mut Pass<'_>, work: Name) {
    for marker in gate.store.markers(&work) {
        if !pass.take() {
            return;
        }
        match index_one(gate, &marker, pass.times) {
            Ok(done) => {
                pass.landed(done);
                pass.drained(1);
            }
            Err(r) => pass.refuse(r),
        }
    }
}

/// One marker of index entries owed. A key that names no row can never be drained: its marker is
/// cleared alone and the report says so.
pub(crate) fn index_one(
    gate: &mut Gate,
    marker: &Marker,
    times: Times,
) -> Result<crate::types::CommitDone, Refusal> {
    use core_rows::store::{Expectation, View as _};
    let snap = gate.store.snapshot();
    let decoded = core_memory::index::decode_row_key(&marker.key);
    let indexed_key = decoded.as_ref().and_then(|row| {
        if row.table == core_memory::shapes::TABLE_DOCUMENT {
            core_memory::keys::entity_of_document_key(row).map(core_memory::entity_key)
        } else {
            Some(row.clone())
        }
    });
    let push_expect = |batch: &mut Batch, key: RowKey| {
        if !batch.expects.iter().any(|e| e.key == key) {
            let is = match snap.get(&key) {
                Some(r) => Expected::Version(r.version()),
                None => Expected::Absent,
            };
            batch.expects.push(Expectation { key, is });
        }
    };
    let mut commit = CoreCommit::new(gate, marker.work.clone(), &marker.key).clear(marker.clone());
    if let Some(ref row) = decoded {
        let mut batch = core_memory::index_arrived(&snap, row, &gate.tables.kinds);
        if snap.get(row).is_some() {
            push_expect(&mut batch, row.clone());
        }
        if let Some(ref target) = indexed_key
            && snap.get(target).is_some()
        {
            push_expect(&mut batch, target.clone());
            push_expect(&mut batch, core_memory::keys::lineage_key(target));
            push_expect(&mut batch, core_memory::keys::mark_key_of(target));
            push_expect(&mut batch, core_memory::keys::archive_key_of(target));
            if target.table == core_memory::TABLE_ENTITY
                && let Some(id) = Id::from_stored(&target.key).map(core_memory::EntityId)
            {
                for (doc_key, _) in crate::commit::entity_all_document_rows(&snap, id) {
                    push_expect(&mut batch, doc_key.clone());
                    push_expect(&mut batch, core_memory::keys::lineage_key(&doc_key));
                    push_expect(&mut batch, core_memory::keys::mark_key_of(&doc_key));
                    push_expect(&mut batch, core_memory::keys::archive_key_of(&doc_key));
                }
            }
        }
        commit = commit.batch(batch);
    }
    land(gate, commit, times)
}

// ---------------------------------------------------------------------------------------------
// Memory: the erase
// ---------------------------------------------------------------------------------------------

/// `memory.erase.purge`: the purge tried again until it lands (ME-12, CHOICE C36). The purge
/// commit owes `memory.erase.carry` and `memory.erase.sweep`, drained next in this same step
/// (`tick::erase`).
// CHOICE[C36]: an owed purge is tried again at every tick until it lands.
// TRIAL[gate-g7-tick-5]: Memory's writer has the classes human, agent and outside, none for the core's own upkeep; the retried purge is written by this machine as `Outside`.
fn erase_purges(gate: &mut Gate, pass: &mut Pass<'_>) {
    for marker in gate.store.markers(&core_memory::words::WORK_ERASE_PURGE) {
        if !pass.take() {
            return;
        }
        let Ok(asked) = postcard::from_bytes::<RowKey>(&marker.key) else {
            pass.refuse(Refusal::new(
                words::MARKER_UNREADABLE,
                "an erase's marker names no row",
            ));
            continue;
        };
        let cx = core_rows::memory::WriteContext {
            writer: core_rows::memory::Writer {
                id: gate.machine,
                class: core_rows::memory::WriterClass::Outside,
            },
            at: pass.times.recording,
        };
        let batch = match core_memory::purge(&gate.store.snapshot(), &cx, &asked) {
            Ok(batch) => batch,
            Err(r) => {
                pass.refuse(r);
                continue;
            }
        };
        // Need G2: the told marks of the rows that go, which no stretch will take away, go in this same commit.
        let marks =
            crate::call::heard::marks_going_with(&gate.store.snapshot(), &gate.tables, &batch)
                .and(super::hear::untold_marks_of_an_erase(
                    gate, &batch, pass.times,
                ))
                .and(crate::call::session_evidence::erased_bindings(
                    &gate.store.snapshot(),
                    &batch,
                ));
        let c = CoreCommit::new(gate, marker.work.clone(), &marker.key)
            .batch(batch.and(marks))
            .clear(marker.clone());
        match land(gate, c, pass.times) {
            Ok(done) => {
                pass.landed(done);
                pass.drained(1);
            }
            Err(r) => pass.refuse(r),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The Gate's own
// ---------------------------------------------------------------------------------------------

/// `gate.intent_open` is `effect::work`'s: called once per tick when an intent is open; it claims,
/// sends, records and clears by itself.
fn open_intents(gate: &mut Gate, pass: &mut Pass<'_>) {
    if gate
        .store
        .markers(&crate::kinds::WORK_INTENT_OPEN)
        .is_empty()
        || !pass.take()
    {
        return;
    }
    for receipt in crate::effect::work(gate, pass.times) {
        pass.receipt(receipt);
    }
}

/// The verb on the receipt of an owed outcome that ended with no delivery because its pack was removed.
pub(crate) const OUTCOME_PACK_REMOVED: Name = Name::new("gate.outcome_pack_removed");
/// The verb on the receipt of an owed outcome that a holder let go.
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "no verb lets an owed outcome go yet (TRIAL[join-T12-let-go])"
    )
)]
pub(crate) const OUTCOME_LET_GO: Name = Name::new("gate.outcome_let_go");
/// The verb on the receipts of the tries of an owed outcome's delivery.
const OUTCOME_TOLD: Name = Name::new("gate.outcome_told");

/// `run.outcome_owed` (card T12): each recorded outcome is owed to the pack that sent as work in
/// Run, with one executor, behind the fence. This machine, when it is that executor, tells it once:
/// an act of the pack's own at the entry the intent froze, under the pack's own Grant, at the act's
/// place. The mark ends in three ways, each with a receipt: the entry landed (Run's
/// `outcome_delivered`); the pack was removed (here); a holder let it go ([`end_owed_outcome`]).
/// A pack that is off, a body that is not here: the outcome stands and waits, and no try is spent.
/// An entry that refuses ends its try failed; Run's rule for the next try decides what follows.
fn outcomes_owed(gate: &mut Gate, pass: &mut Pass<'_>) {
    for (request_key, work) in core_run::outcomes_owed(&gate.store.snapshot()) {
        match tell_outcome(gate, pass, &request_key, work) {
            Ok(true) => {}
            Ok(false) => return,
            Err(r) => pass.refuse(r),
        }
    }
}

/// Ends an owed outcome with no delivery, for the reason `why` names on the receipt
/// ([`OUTCOME_PACK_REMOVED`], [`OUTCOME_LET_GO`]): Run's `outcome_no_longer_owed`, so no try follows
/// on any machine and a delivery that runs cannot land. Who may let an outcome go is judged by the
/// caller before this.
// TRIAL[join-T12-let-go]: no verb lets an owed outcome go yet (a core verb's body, judged as a guarded act of a holder of the pack's power, would call this with `OUTCOME_LET_GO`); the tick calls it for a removed pack.
pub(crate) fn end_owed_outcome(
    gate: &mut Gate,
    request_key: &[u8],
    why: Name,
    times: Times,
) -> Result<crate::types::CommitDone, Refusal> {
    let view = gate.store.snapshot();
    let batch = core_run::let_outcome_go(
        &view,
        &super::due::run_here(gate, times.authority),
        super::due::run_home(gate, &view),
        request_key,
    )
    .map(core_run::LetGo::batch)?;
    // The mark ends in this commit: what the intent kept for the entry goes with it (card T12).
    let batch = batch.and(crate::effect::mark_ended(gate, &view, request_key));
    drop(view);
    land(
        gate,
        CoreCommit::new(gate, why, request_key).batch(batch),
        times,
    )
}

/// One owed outcome. False when the budget ran out.
fn tell_outcome(
    gate: &mut Gate,
    pass: &mut Pass<'_>,
    request_key: &[u8],
    work: core_run::WorkId,
) -> Result<bool, Refusal> {
    use core_run::TryState;
    let view = gate.store.snapshot();
    let intent = core_rows::store::View::scan(&view, &crate::kinds::TABLE_INTENT, request_key)
        .into_iter()
        .find_map(|(_, row)| row.read_in_form::<crate::effect::IntentRow>().ok())
        .ok_or_else(|| {
            Refusal::new(
                words::MARKER_UNREADABLE,
                "an outcome is owed for an intent that is not in the store",
            )
        })?;
    let (Some(told), Some(outcome)) = (intent.told.clone(), intent.outcome.clone()) else {
        return Ok(true);
    };
    // The second end: the pack was removed (its row says so, or the catalogue holds none).
    let removed = core_pack::catalogue::read_row(&view, &told.pack)?
        .is_none_or(|(_, row)| row.state == core_pack::catalogue::PackState::Removed);
    if removed {
        if !pass.take() {
            return Ok(false);
        }
        drop(view);
        pass.landed(end_owed_outcome(
            gate,
            request_key,
            OUTCOME_PACK_REMOVED,
            pass.times,
        )?);
        pass.drained(1);
        return Ok(true);
    }
    // Off, or no body here: the outcome stands and the mark waits.
    if gate.verbs.get(&told.entry).is_none() {
        return Ok(true);
    }
    // The try of this delivery: Run's ready try claimed and started by this process's worker, each
    // in its commit; after a try that closed, Run's next try where Run's rule gives the core one
    // (RN-5: after a lapse). A try another process holds is left to Run's recovery (the tick's
    // step "lapsed"), and the next tick goes on.
    let here = super::due::run_here(gate, pass.now());
    let holder = super::due::worker(gate);
    let lease_ms = super::lease_ms(gate)?;
    let subject = |step: &[u8]| [request_key, step].concat();
    let mut latest = core_run::read_work(&view, work).and_then(|w| w.latest().map(|t| t.id));
    let closed = latest
        .and_then(|id| core_run::read_try(&view, id))
        .is_some_and(|tr| tr.state() == TryState::Closed);
    let next = match closed.then(|| core_run::next_try(&view, &here, work, core_run::Asker::Core)) {
        // A telling that the entry refused ended its try failed, and Run gives the core no next
        // try of it: the outcome stays owed, with no step spent, until a person asks again, its
        // pack is removed or a holder lets it go. The Gate invents no back-off and no retry.
        Some(Err(r)) if r.word == core_run::words::NEEDS_A_PERSON => return Ok(true),
        Some(Err(r)) => return Err(r),
        Some(Ok(next)) => Some(next),
        None => None,
    };
    drop(view);
    if !pass.take() {
        return Ok(false);
    }
    if let Some((next, batch)) = next {
        pass.landed(land(
            gate,
            CoreCommit::new(gate, OUTCOME_TOLD, &subject(b"next try")).batch(batch),
            pass.times,
        )?);
        latest = Some(next);
    }
    let Some(try_id) = latest else {
        return Ok(true);
    };
    let state = |gate: &Gate| {
        core_run::read_try(&gate.store.snapshot(), try_id)
            .map(|t| (t.state(), t.holder(), t.reference()))
    };
    if matches!(state(gate), Some((TryState::Ready, ..))) {
        let batch = core_run::claim_under_grant(
            &gate.store.snapshot(),
            &here,
            try_id,
            holder,
            lease_ms,
            true,
            None,
        )?;
        pass.landed(land(
            gate,
            CoreCommit::new(gate, OUTCOME_TOLD, &subject(b"claim")).batch(batch),
            pass.times,
        )?);
    }
    if let Some((TryState::Claimed, Some(by), at)) = state(gate)
        && by == holder
    {
        let batch = match core_run::start(&gate.store.snapshot(), &here, at, &holder, true, None)? {
            core_run::Started::Running(batch) | core_run::Started::Revoked(batch) => batch,
        };
        pass.landed(land(
            gate,
            CoreCommit::new(gate, OUTCOME_TOLD, &subject(b"start")).batch(batch),
            pass.times,
        )?);
    }
    let Some((TryState::Running, Some(by), at)) = state(gate) else {
        return Ok(true);
    };
    if by != holder {
        return Ok(true);
    }
    // RN-13, before the entry runs: this machine is the executor at the try's fence and its lease
    // is live. The Gate is the one writer of this Store and the clock is handed in, so what the
    // check says holds through the entry's commit.
    // TRIAL[join-T12-one-commit]: the card joins the entry's batch and the end of the owed try in ONE commit; `call::run_clearing` takes marks to clear and no batch to join, and `call.rs` is not this builder's; built: the fence check, the entry's commit, then Run's `outcome_delivered` in the next commit. A stop between the two leaves the outcome owed; the next try calls the entry under the same call id, which answers by its kept call and runs nothing again.
    core_run::fence_check(&gate.store.snapshot(), &here, at)?;
    let outcome = match outcome {
        crate::effect::IntentOutcome::Sent { answer } => {
            core_pack_api::OutsideOutcome::Sent { answer }
        }
        crate::effect::IntentOutcome::Failed { word, .. } => {
            core_pack_api::OutsideOutcome::Failed { word }
        }
        crate::effect::IntentOutcome::NotConfirmed => core_pack_api::OutsideOutcome::NotConfirmed,
    };
    let reads_place = gate
        .verbs
        .get(&told.entry)
        .is_some_and(|v| v.entry.decl.place == core_pack_api::PlaceFrom::Input);
    let args = postcard::to_allocvec(&core_pack_api::OutcomeTold {
        act: intent.key.call.0,
        request: u32::from(intent.key.number),
        port: intent.port.clone(),
        outcome,
    })
    .expect("an answer encodes: plain data");
    let req = CallReq {
        call: CallId::of(&[b"outcome told".as_slice(), request_key]),
        verb: told.entry,
        // An entry that reads its place from its input is told at the place of the act that sent.
        input: core_pack_api::ActInput {
            args,
            place: reads_place.then_some(intent.place),
            ..Default::default()
        }
        .encode(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place: intent.place,
    };
    match crate::call::run_clearing(
        gate,
        req,
        Origin::Outcome { pack: told.pack },
        Vec::new(),
        pass.times,
    ) {
        CallAnswer::Done { receipt, .. } => {
            pass.receipt(receipt);
            // The first end: the entry landed.
            let view = gate.store.snapshot();
            let batch = core_run::deliver_outcome(
                &view,
                &here,
                super::due::run_home(gate, &view),
                request_key,
                at,
                &holder,
            )?;
            // The mark ends in this commit: what the intent kept for the entry goes with it (card T12).
            let batch = batch.and(crate::effect::mark_ended(gate, &view, request_key));
            drop(view);
            pass.landed(land(
                gate,
                CoreCommit::new(gate, OUTCOME_TOLD, &subject(b"delivered")).batch(batch),
                pass.times,
            )?);
            pass.drained(1);
        }
        CallAnswer::Refused { refusal, .. } => {
            let cause = refusal.word.clone();
            pass.refuse(refusal);
            let batch = core_run::end(
                &gate.store.snapshot(),
                &here,
                at,
                &holder,
                core_run::EndHow::Failed { cause },
            )?;
            pass.landed(land(
                gate,
                CoreCommit::new(gate, OUTCOME_TOLD, &subject(b"refused")).batch(batch),
                pass.times,
            )?);
        }
        // The entry is held for an ask: its try stays running until the ask settles or its lease runs out.
        CallAnswer::Held { receipt, .. } => pass.receipt(receipt),
    }
    Ok(true)
}
