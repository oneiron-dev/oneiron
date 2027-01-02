//! Need G2 at the tick: a heard change reaches a body.
//!
//! A pack in force that lists kinds it hears and declares the job that hears (`JobDecl::hearing`) has that job
//! ARMED by this step, due at once, when its feed holds a change it was not told. Everything else is the job's:
//! the due step claims it on the one machine that runs the jobs wanted once in the vault, fires it as the pack's
//! own act, and after a refusal tries it again with the job's back-off. [`fire`] is the firing's own part: the
//! stretch as the entry's input, and the told marks and the cursor's move for the entry's commit
//! (`call::run_heard`), so that a stretch is done once and a refused entry loses no change.
//!
//! What is told is decided by [`stretch`], alike for the step and the firing: a change of a kind the pack hears,
//! in this machine's commit order, of a row the view of the pack's own act gives (a row it may not read is not
//! told), not yet told by the row's mark (`call::heard`); a row that has gone is told only when the pack was told
//! of it before or the row was ERASED ([`untold_marks_of_an_erase`]), with its key and nothing else. A row has one line in a stretch: the body reads the row as it
//! stands, so two changes of one row that wait together are told as one. A machine that is not the home moves its own cursor over what
//! the marks say was told and waits before the first change that was not: when the home moves to it, it goes on
//! from there.

use super::{CoreCommit, Pass, land};
use crate::call::heard::{self, Heard, Told};
use crate::types::{CallAnswer, CallId, CallReq, Origin};
use crate::Gate;
use core_base::register::{Name, Refusal};
use core_decls::schedule::{JobDecl, When};
use core_pack_api::{AskedToRead, HeardChange, HeardChanges, HeardHow};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Op, View};
use core_run::WorkId;
use core_schedule::{DueItem, DueKey, Trigger};
use std::collections::BTreeSet;

/// The verb named on the receipt of a commit that only moves a pack's cursor.
pub const VERB_HEAR: Name = Name::new("gate.hear");

/// A page of the feed read for one pack: about this many entries, in whole commits.
const FEED_PAGE: usize = 256;
/// The most entries a stretch that has room reads on to past a full page ([`stretch`]).
const FEED_READ_ON: usize = FEED_PAGE * 16;

/// On a machine that is not the home, the least time between two runs of the step while a hand-over is under way.
const REST_IN_A_HANDOVER: std::time::Duration = std::time::Duration::from_millis(250);

/// The reader of the Store's feed that is the pack's place in it on this machine.
pub(crate) fn reader(pack: &Name) -> Vec<u8> {
    [b"gate.hears.".as_slice(), pack.as_str().as_bytes()].concat()
}

/// One stretch: what the entry is handed, and what its commit carries.
struct Stretch {
    changes: Vec<HeardChange>,
    marks: Batch,
    rows: Vec<core_gate_read::types::HeardRow>,
    /// The commit the cursor moves to when the stretch is done.
    through: u64,
    more: bool,
    /// The page held a change of a kind the pack hears (told here, told elsewhere, or of a row it may not read).
    heard_kinds: bool,
    /// How many changes of the page are not the Gate's own ([`super::standing_access::is_own`]).
    others: usize,
    /// The page was full and ended with this stretch holding a change and room for more.
    room: bool,
}

/// The firing of `job` as a request. The call is named by the pack, the cursor's place and the stretch's FIRST
/// change as it stands (its key, how it is told, and the version of the row told), not by the whole stretch: a
/// firing tried again after a refusal is the same act however far its stretch grew since, and a firing after a
/// stretch landed is another act (the cursor moved; or, for a stretch cut inside one commit, the marks pass what it
/// told, so the next one starts at another change or another version). The inner calls of its body are named by
/// the request as well (`call::nested`'s `slot_base`): a try with the same stretch finds the inner acts an earlier
/// try made, and a try with a grown stretch runs them anew. The place is the vault's own level.
fn request(gate: &Gate, pack: &Name, job: &JobDecl, work: WorkId, changes: HeardChanges) -> (CallReq, Origin) {
    let from = gate.store.cursor(&reader(pack)).map_or(0, |c| c.through);
    let first = changes.changes.first().map(|c| (c, gate.store.snapshot().get(&c.key).map(|row| row.stamp.basis)));
    let first = postcard::to_allocvec(&first).expect("a change and a version encode: plain data");
    let args = postcard::to_allocvec(&changes).expect("a stretch encodes: plain data");
    let call = CallId::of(&[b"gate.heard".as_slice(), pack.as_str().as_bytes(), &from.to_be_bytes(), &first]);
    super::due::job_call(gate, job, pack.clone(), crate::open::vault_place(), call, args, work)
}

/// The packs' need VOL-HEARD-ERASE, for the commit of an ERASE (Memory's purge): a told mark for every row `batch`
/// takes away, for each pack in force that hears the row's kind, was never told of the row, and whose own act's
/// view gives it (the reach every hearing has). The pack's next stretch then tells it that the row went, with the
/// key alone, and takes the mark away; a plain delete and a redaction write none. Only the home in force writes
/// them, as only it runs the entries that hear: a second machine's purge of the same row leaves no second mark.
pub(crate) fn untold_marks_of_an_erase(gate: &Gate, batch: &Batch, times: crate::types::Times) -> Batch {
    let whole = gate.store.snapshot();
    let mut marks = Batch::new();
    if !super::due::home_in_force(gate, &whole) {
        return marks;
    }
    for (pack, kinds) in gate.tables.hears.iter() {
        let Some(job) = gate.tables.jobs.iter().find(|d| d.what.hears() && &d.owner == pack) else { continue };
        let mut view = None;
        let mut read_state = None;
        for want in &batch.wants {
            let core_rows::store::Want::Delete(key) = want else { continue };
            let Some(row) = whole.get(key).filter(|row| kinds.contains(&row.kind) && heard::told(&whole, pack, key).is_none()) else { continue };
            if view.is_none() {
                let (req, origin) = request(gate, pack, &job.what, WorkId(core_base::fingerprint::Id::of(super::PURPOSE_TICK, &[b"hearing"])), HeardChanges::default());
                let rs = gate.read_state(times);
                view = crate::call::own_view_with(gate, &rs, req, origin).ok();
                read_state = Some(rs);
            }
            let heard_row = read_state
                .as_ref()
                .and_then(|rs| core_gate_read::types::HeardRow::of_kept(rs, key, &row));
            if view.as_ref().is_some_and(|v| v.gives_heard(key, heard_row.as_ref())) {
                marks = marks.put(heard::mark(pack, key, row.place, Told { basis: row.stamp.basis, archived: false }));
            }
        }
    }
    marks
}

/// The next stretch for `pack`, from its cursor. `Err`: the reader has no cursor, the feed has a gap, or the
/// pack's own act is refused at the door (its Grant is gone): the word says which.
///
/// Changes that wait together are told together, up to the job's bound: a full page whose stretch holds a change
/// and has room reads on (to [`FEED_READ_ON`] entries), so where a page ends does not split them, however many of
/// the Gate's own entries (each commit's receipt and its signature) stand between them. That is a BOUND: past
/// [`FEED_READ_ON`] entries, and wherever the job's own bound or a tick falls, a stretch ends between two commits
/// that belong together, and the entry that hears is told the second in a later stretch. The arming step and the
/// firing read the same stretch: both begin with a page of `limit` = [`FEED_PAGE`] on the home.
fn stretch(gate: &Gate, pass: &Pass<'_>, pack: &Name, job: &JobDecl, mut limit: usize) -> Result<Stretch, Refusal> {
    loop {
        let found = stretch_within(gate, pass, pack, job, limit)?;
        if !found.room || limit >= FEED_READ_ON {
            return Ok(found);
        }
        limit *= 2;
    }
}

/// The stretch of the page of at most `limit` entries from the pack's cursor.
fn stretch_within(gate: &Gate, pass: &Pass<'_>, pack: &Name, job: &JobDecl, limit: usize) -> Result<Stretch, Refusal> {
    let page = gate.store.read_feed(&reader(pack), limit)?;
    let at_most = match job.when {
        When::Heard { at_most } => at_most.max(1) as usize,
        _ => 1,
    };
    let none = Vec::new();
    let kinds = gate.tables.hears.get(pack).unwrap_or(&none);
    let whole = gate.store.snapshot();
    // The view of the pack's own act, made only when a change of a heard kind is there to be judged.
    let mut view = None;
    let mut read_state = None;
    let mut out = Stretch {
        changes: Vec::new(),
        marks: Batch::new(),
        rows: Vec::new(),
        through: page.through,
        more: page.through < whole.seq(),
        heard_kinds: false,
        others: 0,
        room: false,
    };
    let mut cut = false;
    let mut told_here = BTreeSet::new();
    let mut last = None;
    // The commit before the one that is being read: where the cursor stays when a stretch is cut inside a commit.
    let mut before = gate.store.cursor(&reader(pack)).map_or(0, |cursor| cursor.through);
    for item in &page.items {
        let entry = &item.entry;
        if let Some(ended) = last.filter(|seq| *seq != entry.seq) {
            if out.changes.len() >= at_most {
                // A full stretch that ends at the end of a commit: the cursor moves past that commit.
                out.through = ended;
                out.more = true;
                cut = true;
                break;
            }
            before = ended;
        }
        last = Some(entry.seq);
        out.others += usize::from(!super::standing_access::is_own(entry));
        // Memory's archive of a row of a heard kind is a mark beside the row: told, with the row's key, of a row
        // the pack was told of before and that still stands. Nothing of the row or of the mark is handed over.
        if entry.kind == core_rows::memory::KIND_ARCHIVE_MARK && !entry.deleted {
            let about = core_memory::keys::row_of_side_key(&entry.key).and_then(|key| whole.get(&key).map(|row| (key, row)));
            let Some((key, row)) = about.filter(|(_, row)| kinds.contains(&row.kind)) else { continue };
            out.heard_kinds = true;
            // One line for a row in a stretch: a row this stretch already tells of is told as archived in that line.
            let full = out.changes.len() >= at_most;
            let line = out.changes.iter_mut().find(|c| c.key == key);
            // Else told only of the version the pack was told of, and once in the vault: the mark keeps that it
            // was told, so another machine passes it when the home moves there. A row that changed out of the
            // pack's sight since it was told (the view did not give the change) is not told as archived.
            // TRIAL[gate-G2-archived-view]: the narrowed view gives no archived row at all, so "the view still gives the row" cannot be asked of it once the archive stands; built: the version told is the version archived.
            let told_this_version = heard::told(&whole, pack, &key).is_some_and(|mark| !mark.archived && mark.basis == row.stamp.basis);
            if line.is_none() && !told_this_version {
                continue;
            }
            if line.is_none() && full {
                // One more line would pass the stretch's bound inside a commit: cut here, as below.
                (out.through, out.more, cut) = (before, true, true);
                break;
            }
            out.marks = std::mem::take(&mut out.marks).put(heard::mark(pack, &key, row.place, Told { basis: row.stamp.basis, archived: true }));
            match line {
                Some(line) => line.how = HeardHow::Archived,
                None => {
                    told_here.insert(key.clone());
                    out.changes.push(HeardChange { key, kind: row.kind, how: HeardHow::Archived });
                }
            }
            continue;
        }
        if !kinds.contains(&entry.kind) {
            continue;
        }
        out.heard_kinds = true;
        // One line for a row in one stretch: the body reads the row as it stands, whatever came between.
        if !told_here.insert(entry.key.clone()) {
            continue;
        }
        let mark = heard::told(&whole, pack, &entry.key);
        let known = mark.is_some();
        let (how, marked, kept_row) = match whole.get(&entry.key) {
            // The row has gone and no later change wrote it again: told only of a row the pack was told of.
            None if known => (HeardHow::Erased, Batch::new().delete(heard::mark_key(pack, &entry.key)), None),
            None => continue,
            // Told already, here or on another machine, or written by the entry itself.
            Some(row) if mark.is_some_and(|mark| mark.basis == row.stamp.basis) => continue,
            Some(row) => {
                if view.is_none() {
                    let (req, origin) = request(gate, pack, job, WorkId(core_base::fingerprint::Id::of(super::PURPOSE_TICK, &[b"hearing"])), HeardChanges::default());
                    let rs = gate.read_state(pass.times);
                    view = Some(crate::call::own_view_with(gate, &rs, req, origin)?);
                    read_state = Some(rs);
                }
                let heard_row = read_state
                    .as_ref()
                    .and_then(|rs| core_gate_read::types::HeardRow::of_kept(rs, &entry.key, &row));
                // A row the pack's own act may not read is not told, and leaves no mark.
                if view.as_ref().is_none_or(|v| !v.gives_heard(&entry.key, heard_row.as_ref())) {
                    told_here.remove(&entry.key);
                    continue;
                }
                (if known { HeardHow::Changed } else { HeardHow::Written }, Batch::new().put(heard::mark(pack, &entry.key, row.place, Told { basis: row.stamp.basis, archived: false })), heard_row)
            }
        };
        // One more line would pass the stretch's bound INSIDE a commit: the stretch is cut here and the cursor
        // stays before this commit. When the commit is read again, the told marks pass the rows this stretch told.
        if out.changes.len() >= at_most {
            (out.through, out.more, cut) = (before, true, true);
            break;
        }
        if let Some(kept_row) = kept_row {
            out.rows.push(kept_row);
        }
        out.marks = std::mem::take(&mut out.marks).and(marked);
        out.changes.push(HeardChange { key: entry.key.clone(), kind: entry.kind.clone(), how });
    }
    out.room = !cut && out.more && !out.changes.is_empty() && out.changes.len() < at_most;
    Ok(out)
}

/// The step: for each pack in force that hears, arm its job when a change waits, or move this machine's cursor
/// over a page that holds nothing to tell.
///
/// A machine that is not the home arms nothing: the step only moves its cursors, a commit for each pack. While a
/// hand-over is under way (`Gate::slice_what_is_due`) every tick finds rows that just came, and the next lot waits
/// for those commits: there the cursors move once in [`REST_IN_A_HANDOVER`], and at the first tick after it.
pub(super) fn arm_hearing(gate: &mut Gate, pass: &mut Pass<'_>) {
    let rests = gate.due_slice.is_some()
        && gate
            .hearing_ran_at
            .is_some_and(|at| at.elapsed() < REST_IN_A_HANDOVER);
    if rests && !super::due::home_in_force(gate, &gate.store.snapshot()) {
        return;
    }
    gate.hearing_ran_at = Some(std::time::Instant::now());
    let jobs = super::due::jobs_here(gate, pass.core_jobs);
    let hearing: Vec<(Name, JobDecl)> = jobs.iter().filter(|d| d.what.hears() && gate.tables.hears.contains_key(&d.owner)).map(|d| (d.owner.clone(), d.what.clone())).collect();
    for (pack, job) in hearing {
        if !pass.take() {
            break;
        }
        if let Err(r) = arm_one(gate, pass, &pack, &job) {
            pass.refuse(r);
        }
    }
}

fn arm_one(gate: &mut Gate, pass: &mut Pass<'_>, pack: &Name, job: &JobDecl) -> Result<(), Refusal> {
    // A page with nothing to tell is passed and the next one read, as far as the tick's budget goes. Each page passed is
    // a commit: a machine that is not the home, which a hand-over gives thousands of entries at a time, goes on with
    // longer ones. The home does not: the firing reads from the cursor again, a page of [`FEED_PAGE`] first, and has to
    // find in it the change the job was armed for.
    let mut limit = FEED_PAGE;
    while arm_from_one_page(gate, pass, pack, job, limit)? && pass.take() {
        if !super::due::home_in_force(gate, &gate.store.snapshot()) {
            limit = FEED_READ_ON;
        }
    }
    Ok(())
}

/// One page of the pack's feed, of `limit` entries or more. True when the page held nothing to tell, the cursor moved
/// past it and more waits.
fn arm_from_one_page(gate: &mut Gate, pass: &mut Pass<'_>, pack: &Name, job: &JobDecl, limit: usize) -> Result<bool, Refusal> {
    let reader = reader(pack);
    // The place of an earlier install that was removed is no place: the pack starts as one that never heard.
    if let Some(left) = gate.store.cursor(&reader).filter(|cursor| cursor.at == heard::DROPPED) {
        let mut c = CoreCommit::new(gate, VERB_HEAR, &[reader.as_slice(), b" again"].concat());
        c.arrived.push(Op::Acknowledge { reader, through: first_place(gate, pack).max(left.through), at: pass.times.recording });
        pass.landed(land(gate, c, pass.times)?);
        return Ok(false);
    }
    let found = match stretch(gate, pass, pack, job, limit) {
        Ok(found) => found,
        // A pack that hears for the first time on this machine starts here.
        Err(r) if r.word == core_rows::store::words::NO_CURSOR => return resync(gate, pass, &reader, first_place(gate, pack)).map(|()| false),
        Err(r) if r.word == core_rows::store::words::FEED_GAP => {
            // TRIAL[gate-G2-gap]: the feed was pruned past the pack's cursor (it was off for longer than the feed is kept): the changes in the cut are not told; built: the report says so and the pack goes on from now.
            pass.refuse(r);
            return resync(gate, pass, &reader, gate.seq()).map(|()| false);
        }
        Err(r) => return Err(r),
    };
    if found.changes.is_empty() {
        // Nothing to tell in this page. A FULL page (more waits behind it) is always passed: the reader would
        // read the same page at every tick and the pack would hear nothing behind it. A page that is not full
        // moves the cursor in a commit of its own only when it held a change of a heard kind or half a page of
        // others: a commit for every few of the Gate's own receipts would write a receipt, which the next tick
        // would read, and the tick would feed itself; one commit for a full page cannot.
        // Need C-3: a cursor idle for longer than the feed is kept moves too (`upkeep::idle_past_retention`).
        let passed = found.more || found.heard_kinds || found.others >= FEED_PAGE / 2 || super::upkeep::idle_past_retention(gate, &reader, pass.times.recording);
        if passed {
            let mut c = CoreCommit::new(gate, VERB_HEAR, &[reader.as_slice(), &found.through.to_be_bytes()].concat());
            c.arrived.push(Op::Acknowledge { reader, through: found.through, at: pass.times.recording });
            pass.landed(land(gate, c, pass.times)?);
        } else {
            super::upkeep::cleanup::looked_through(gate, &reader, found.through);
        }
        return Ok(passed && found.more);
    }
    // A change waits. The job is armed once, due now; a row that is there (armed, running, or waiting out its
    // back-off after a refusal) is left as it is. Only the home in force arms and runs it.
    let view = gate.store.snapshot();
    let key = DueKey::new(job.name.clone(), None);
    if !super::due::home_in_force(gate, &view) || view.get(&key.row_key()).is_some() {
        return Ok(false);
    }
    // Run keeps one piece of work for each moment the job was due at, and takes up none that is over. A clock that
    // stands still or was set back gives such a moment again: armed there, the row would be refused at every tick and
    // the pack would hear nothing any more. So the job is due at the first moment from now on that no hearing used.
    let over = |at: &Moment| {
        let work = core_run::work_of_occurrence(&key, *at);
        core_run::read_work(&view, work).is_some_and(|work| work.outcome().is_some())
    };
    let now = pass.times.recording;
    let due = (now.0..=u64::MAX).map(Moment).find(|at| !over(at)).unwrap_or(now);
    let arming = core_schedule::Arming { now: pass.times.recording, place: crate::open::vault_place(), this_copy: gate.copy.storage, armed_by: None };
    let in_force = core_schedule::InForce::new();
    let batch = core_schedule::arm_with_zones(
        &view,
        job,
        None,
        Some(Trigger::At(due)),
        &in_force,
        &arming,
        &gate.known_zones,
    )?;
    drop(view);
    pass.landed(land(gate, CoreCommit::new(gate, VERB_HEAR, &[reader.as_slice(), b" arm"].concat()).batch(batch), pass.times)?);
    Ok(false)
}

/// Where a pack's reader starts on this machine, at the first tick that finds the pack in force here.
// CHOICE[G2-start]: on the home a pack starts hearing at that tick, not at the commit of its install: what was committed before is not told.
/// A machine that is NOT the home starts before the commit that brought the pack's catalogue row to it: a change
/// the home has not told yet when this machine first ticks came with or after that commit, so it is not passed
/// here; the told marks pass what the home did tell, and the rest waits for the day the home moves to this machine.
fn first_place(gate: &Gate, pack: &Name) -> u64 {
    let view = gate.store.snapshot();
    if super::due::home_in_force(gate, &view) {
        return gate.seq();
    }
    let came = core_rows::store::WholeView::written_at(&view, &core_pack::catalogue::row_key(pack)).map_or(gate.seq(), |seq| seq.saturating_sub(1));
    came.max(gate.store.feed_pruned_through())
}

fn resync(gate: &mut Gate, pass: &mut Pass<'_>, reader: &[u8], through: u64) -> Result<(), Refusal> {
    let mut c = CoreCommit::new(gate, VERB_HEAR, reader);
    c.arrived.push(Op::Resync { reader: reader.to_vec(), through, at: pass.times.recording });
    pass.landed(land(gate, c, pass.times)?);
    Ok(())
}

/// A pack that was removed keeps no told mark and no place in the feed, on any machine that sees the removal: a
/// second install then starts as a first one does, and nothing of a row the first was told of is left under its
/// name. Run when the catalogue changed (`markers`, the step that builds the tables again).
pub(super) fn drop_removed(gate: &mut Gate, pass: &mut Pass<'_>) -> Result<(), Refusal> {
    let view = gate.store.snapshot();
    for pack in heard::packs_with_a_row_or_a_mark(&view) {
        let Ok(found) = core_pack::read_row(&view, &pack) else { continue };
        // TRIAL[cw2-g2-removed-between-ticks]: the place and the told marks of a removed pack are dropped here, at a tick, and only while its catalogue row says removed or is gone; a pack removed and installed again between two ticks is passed over below and its second install keeps the old place and marks. Dropping them in the removal's own commit ends that.
        if found.is_some_and(|(_, row)| row.state != core_pack::catalogue::PackState::Removed) {
            continue;
        }
        let reader = reader(&pack);
        let marks = heard::marks_of(&view, &pack);
        let stands = gate.store.cursor(&reader).is_some_and(|cursor| cursor.at != heard::DROPPED);
        if marks.is_empty() && !stands {
            continue;
        }
        let mut c = CoreCommit::new(gate, VERB_HEAR, &[reader.as_slice(), b" removed"].concat()).batch(marks);
        if stands {
            c.arrived.push(Op::Acknowledge { reader, through: gate.seq(), at: heard::DROPPED });
        }
        pass.landed(land(gate, c, pass.times)?);
    }
    Ok(())
}

/// The firing of the job that hears, as an act. `None`: nothing waits to be told (the stretch landed before a
/// stop, or what waited was told elsewhere), and the firing is done.
pub(super) fn fire(gate: &mut Gate, pass: &mut Pass<'_>, _item: &DueItem, job: &JobDecl, pack: &Name, work: WorkId) -> Option<(CallAnswer, Vec<AskedToRead>)> {
    let found = match stretch(gate, pass, pack, job, FEED_PAGE) {
        Ok(found) if found.changes.is_empty() => return None,
        Ok(found) => found,
        Err(refusal) => return Some((CallAnswer::Refused { refusal, receipt: None }, Vec::new())),
    };
    // More waits after this stretch: the host is told to tick again, as when a budget ran out.
    pass.report.more |= found.more;
    let acknowledge = vec![Op::Acknowledge { reader: reader(pack), through: found.through, at: pass.times.recording }];
    let (req, origin) = request(gate, pack, job, work, HeardChanges { changes: found.changes, more: found.more });
    Some(crate::call::run_heard(gate, req, origin, Heard { marks: found.marks, acknowledge, rows: found.rows }, pass.times))
}
