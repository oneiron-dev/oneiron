//! How a change enters and leaves, the holds on symbols, and the read of a repository's queue.

use super::leaned::{self, POINTER_GREEN, POINTER_HEAD};
use super::rows::{hold_key, proposal_key, repository_row};
use super::{Act, done, read, step};
use crate::forms::{BatchState, EnterArgs, HoldArgs, HoldMoved, HoldRef, HoldRow, Moved, ProposalRef, ProposalRow, ProposalState, Status, StatusArgs};
use crate::{jobs, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey};
use core_pack_api::{Answer, HeardChanges, HeardHow};

/// The most files and the most symbols one change or one hold names. A ceiling that keeps the process alive, set
/// high and no policy: the old lease observed a long declaration and kept it whole.
pub const NAMED_IDS_CEILING: usize = 65_536;

fn within_ceiling(ids: &[Id], what: &str) -> Result<(), Refusal> {
    if ids.len() > NAMED_IDS_CEILING {
        return Err(Refusal::new(words::INPUT_UNREADABLE, format!("{} {what}; one call names at most {NAMED_IDS_CEILING}", ids.len())));
    }
    Ok(())
}

fn sorted(mut ids: Vec<Id>) -> Vec<Id> {
    ids.sort();
    ids.dedup();
    ids
}

/// `queue.enter`: entered once. The same change answers its proposal as it stands; a change a batch ever listed is
/// not queued again; a withdrawn change that no batch listed is entered anew, with the new arguments. Nothing is
/// approved, staged or landed here.
pub fn enter(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: EnterArgs = read(args, "the change that enters")?;
    within_ceiling(&a.files, "files")?;
    within_ceiling(&a.symbols, "symbols")?;
    act.repository_here(a.repository)?;
    let proposal = Id::of(purposes::PROPOSAL, &[&a.repository.to_stored(), &a.change.to_stored()]);
    let key = proposal_key(a.repository, proposal);
    match act.row::<ProposalRow>(&key) {
        // A withdrawn change that no batch listed is entered anew: the row takes THIS call's base, files, symbols
        // and try, so a change that waited on a moved base is judged on the base its writer names now.
        // Only the one who entered it enters it again: another holder of `queue.enter` would take the row, and its
        // writer could no longer withdraw it.
        Some(row) if row.state == ProposalState::Withdrawn && row.batch.is_none() && row.entered_by != act.cx.actor.id => return Err(Refusal::new(words::NOT_READY, "a withdrawn change is entered again by the one who entered it")),
        Some(row) if row.state == ProposalState::Withdrawn && row.batch.is_none() => {}
        Some(row) => return Ok(done(&Moved { proposal, state: row.state }, Batch::new())),
        None => {}
    }
    // WHO MADE IT, proved: a try named in the input is the caller's word. It is kept only when the real pack
    // `tasks` says that the caller holds that open try of the task named beside it; else the proposal names no try,
    // and no hold counts it as its own try's change.
    let made_by_try = a.made_by_try.filter(|made_by| a.made_by_task.is_some_and(|task| leaned::open_try(act.core, task, None) == Some(Some((act.cx.actor.id, *made_by)))));
    let row = ProposalRow {
        proposal,
        repository: a.repository,
        change: a.change,
        base: a.base,
        files: sorted(a.files),
        symbols: sorted(a.symbols),
        made_by_try,
        entered_by: act.cx.actor.id,
        entered_at: act.cx.at,
        state: ProposalState::Queued,
        batch: None,
        returned_with: None,
        held_for: Vec::new(),
    };
    let expected = act.view.get(&key).map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let batch = act.put_proposal(&row)?.expect(key, expected);
    Ok(step::owing_a_step(act, a.repository, done(&Moved { proposal, state: row.state }, batch))?.ending_in(words::ENTERED))
}

/// `queue.withdraw`: by its writer, before it is staged or landed.
pub fn withdraw(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: ProposalRef = read(args, "the proposal")?;
    act.repository_here(a.repository)?;
    let key = proposal_key(a.repository, a.proposal);
    let row: ProposalRow = act.row(&key).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "no such proposal here"))?;
    if row.entered_by != act.cx.actor.id {
        return Err(Refusal::new(words::NOT_READY, "a proposal is withdrawn by the one who entered it"));
    }
    if row.state == ProposalState::Withdrawn {
        return Ok(done(&Moved { proposal: row.proposal, state: row.state }, Batch::new()));
    }
    // A batch that is still to be staged, checked or landed lists it: its paths hold this change. It is withdrawn
    // before a batch lists it, or after its batch ended or returned it.
    let listed = row.batch.is_some_and(|id| act.batches(a.repository).iter().any(|batch| batch.batch == id && matches!(batch.state, BatchState::Queued | BatchState::Staged | BatchState::Ready)));
    if listed || !matches!(row.state, ProposalState::Queued | ProposalState::HeldForPerson | ProposalState::Returned) {
        return Err(Refusal::new(words::NOT_READY, "the proposal is staged or landed: it is withdrawn before a batch lists it, or after it was returned"));
    }
    let row = ProposalRow { state: ProposalState::Withdrawn, held_for: Vec::new(), ..row };
    let expected = act.view.get(&key).map_or(Expected::Absent, |stored| Expected::Version(stored.version()));
    Ok(done(&Moved { proposal: row.proposal, state: row.state }, act.put_proposal(&row)?.expect(key, expected)).ending_in(words::WITHDRAWN))
}

/// A hold is bound to the one who declared it: only that caller replaces or releases it (the old lease's rule; the
/// stored row's own stamp says who wrote it, so the form carries no second copy). A hold nobody declared yet is
/// anyone's to declare.
fn declared_by_the_caller(act: &Act, key: &core_pack_api::rows::store::RowKey) -> Result<(), Refusal> {
    match act.view.get(key).filter(|row| row.place.is_inside(&act.cx.place)) {
        Some(row) if row.stamp.who != act.cx.actor.id => Err(Refusal::new(words::NOT_READY, "a hold is replaced or released by the one who declared it")),
        _ => Ok(()),
    }
}

/// `queue.hold.declare`: one hold for each try and repository; declared again it replaces the symbols and keeps
/// the moment it was first declared at. It orders later proposals and refuses nobody.
///
/// WHO HOLDS, proved (the old lease, `task_verb/symbol_lease/run.rs`, named the run a declaration was made under:
/// its try and that try's owner): a hold names a task of the pack `tasks` and its open try, and the queue reads
/// the task in this act. The hold is taken only when the act's proved caller holds that open try; a try named in
/// the input proves nothing. The caller hands the moment the hold ends, as the old lease was handed its time:
/// none, or zero, is refused, and there is no default.
pub fn hold_declare(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: HoldArgs = read(args, "the hold")?;
    within_ceiling(&a.symbols, "symbols")?;
    act.repository_here(a.repository)?;
    let Some(ends_at) = a.until.filter(|until| until.0 > 0) else { return Err(Refusal::new(words::HOLD_NAMES_NO_END, "a hold names the moment it ends: its caller hands the time, and there is no default")) };
    if ends_at <= act.cx.at {
        return Err(Refusal::new(words::INPUT_UNREADABLE, "the moment the hold ends has passed"));
    }
    if leaned::open_try(act.core, a.task, None) != Some(Some((act.cx.actor.id, a.held_by_try))) {
        return Err(Refusal::new(words::TRY_NOT_HELD, "a hold is taken by the holder of its task's open try: the caller does not hold that try of that task here"));
    }
    let key = hold_key(a.repository, a.held_by_try);
    let stands = act.row::<HoldRow>(&key);
    declared_by_the_caller(act, &key)?;
    let row = HoldRow { repository: a.repository, held_by_try: a.held_by_try, symbols: sorted(a.symbols), declared_at: stands.as_ref().map_or(act.cx.at, |row| row.declared_at), ends_at, held: true, task: Some(a.task) };
    let answer = done(&HoldMoved { symbols: row.symbols.len() as u32 }, act.put(kinds::HOLD, a.repository, key.clone(), &row)?).arming(jobs::HOLD_ENDS, key, ends_at);
    // A declaration that replaces one, or that holds again after its end, changes who waits behind whom: the
    // order is worked out again.
    if stands.is_some_and(|before| before.symbols != row.symbols || !before.held) { step::owing_a_step(act, a.repository, answer) } else { Ok(answer) }
}

/// The firing of the armed job `queue.hold.ends`, about one hold's row: a hold whose moment has come holds no
/// longer and keeps its declared symbols (the old `expire_symbol_leases`), and the order is worked out again. A
/// hold that is gone, that ended before, or that was declared again to end later is left as it stands. Only the
/// pack's own act is trusted with the key: a call by hand is refused.
pub fn hold_ends(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    if !act.cx.is_own_act_of(&crate::PACK) {
        return Err(Refusal::new(words::NO_SUCH_ENTRY, "queue.hold.ends is run by the pack's own armed job alone"));
    }
    let key = core_pack_api::armed_about(input)?;
    let Some(row) = act.row::<HoldRow>(&key).filter(|row| row.held && row.ends_at <= act.cx.at) else { return Ok(done(&HoldMoved { symbols: 0 }, Batch::new())) };
    let expected = act.view.get(&key).map_or(Expected::Absent, |stored| Expected::Version(stored.version()));
    let ended = HoldRow { held: false, ..row };
    // A hold whose TRY ENDED (it finished, failed or was given back: the task's open try, read from `tasks.get`
    // in this act, is another one or none) is GONE with its row. A hold that ended by its own clock while its try
    // is still open keeps its declared symbols and holds no longer, as the old expiry left it.
    let try_ended = ended.task.is_some_and(|task| leaned::open_try(act.core, task, None).is_some_and(|open| open.map(|(_, attempt)| attempt) != Some(ended.held_by_try)));
    let batch = if try_ended { Batch::new().delete(key.clone()).expect(key, expected) } else { act.put(kinds::HOLD, ended.repository, key.clone(), &ended)?.expect(key, expected) };
    step::owing_a_step(act, ended.repository, done(&HoldMoved { symbols: ended.symbols.len() as u32 }, batch))
}

/// The entry that hears a result of the pack `tasks` (sentence 3, its second half: a try that ended holds nothing).
/// For each heard result it reads the task AT THE HEARD ROW'S PLACE and, where the task was read, every hold of
/// that task whose try is no longer the task's open try: such a hold ends now. The hold's row is written at its
/// own place with this moment as its end, and the job `queue.hold.ends` is armed for it and for now: that job
/// fires at the hold's place, ends it and owes the repository's step there. A task that cannot be read ends no
/// hold: the hold then ends at the moment its declarer named.
pub fn try_ends(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    if !act.cx.is_own_act_of(&crate::PACK) {
        return Err(Refusal::new(words::NO_SUCH_ENTRY, "queue.try.ends is run by the pack's own hearing job alone"));
    }
    let heard = HeardChanges::read(input)?;
    let holds = act.view.scan(&kinds::HOLD, &[]);
    let (mut rows, mut ended) = (Batch::new(), Vec::<RowKey>::new());
    for change in heard.changes.iter().filter(|change| (change.kind == crate::leaned::TASKS_RESULT || change.kind == crate::leaned::TASKS_REPORT) && matches!(change.how, HeardHow::Written | HeardHow::Changed)) {
        // The key of a result and of a report: the task's 33 stored bytes, then `/` and the row's own part. Nothing
        // of the heard row is believed: the live try is read from `tasks.get`, so a report of progress, after which
        // the try is still open, ends no hold, and a give-back, after which it is not, ends it at once.
        let (Some(result), Some(task)) = (act.view.get(&change.key), change.key.key.get(..33).and_then(Id::from_stored)) else { continue };
        let Some(open) = leaned::open_try(act.core, task, Some(result.place)) else { continue };
        for (key, stored) in &holds {
            let key = RowKey::new(kinds::HOLD, key.clone());
            let Ok(hold) = stored.read_in_form::<HoldRow>() else { continue };
            if !hold.held || hold.task != Some(task) || open.map(|(_, attempt)| attempt) == Some(hold.held_by_try) || hold.ends_at <= act.cx.at || ended.contains(&key) {
                continue;
            }
            let draft = Draft::in_form(key.clone(), kinds::HOLD, stored.place, &HoldRow { ends_at: act.cx.at, ..hold.clone() }).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the row does not encode in its stored form"))?;
            rows = rows.and(act.core.memory().put_table_row(act.view, act.kind(&kinds::HOLD), &act.writer(), draft, &[repository_row(hold.repository)])?.expect(key.clone(), Expected::Version(stored.version())));
            ended.push(key);
        }
    }
    let answer = done(&HoldMoved { symbols: ended.len() as u32 }, rows);
    Ok(ended.into_iter().fold(answer, |answer, key| answer.arming(jobs::HOLD_ENDS, key, act.cx.at)))
}

/// `queue.hold.release`: the hold is gone, and the order of the queued proposals is worked out again. Only its
/// declarer releases it by this verb. `queue.hold.clear` (`whoever_declared_it`) releases any hold: the Gate
/// judged that verb's power, which no preset gives.
pub fn hold_release(act: &Act, args: &[u8], whoever_declared_it: bool) -> Result<Answer, Refusal> {
    let a: HoldRef = read(args, "the hold")?;
    act.repository_here(a.repository)?;
    let key = hold_key(a.repository, a.held_by_try);
    if act.row::<HoldRow>(&key).is_none() {
        return Err(Refusal::new(words::NO_SUCH_ROW, "no such hold here"));
    }
    if !whoever_declared_it {
        declared_by_the_caller(act, &key)?;
    }
    step::owing_a_step(act, a.repository, done(&HoldMoved { symbols: 0 }, Batch::new().delete(key)))
}

/// `queue.status`: the rows of the repository the caller's view gives. A reader who may not read the repository
/// is given no row: nothing, and two pointers that name nothing.
pub fn status(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: StatusArgs = read(args, "the repository")?;
    // SIGHT FIRST: the caller's own view gives the repository's row at this place, or nothing of its queue is
    // read at all: no row, and no pointer of `code-history` either, whose own read may ask for less.
    if act.repository_here(a.repository).is_err() {
        return Ok(done(&Status { head: None, green: None, proposals: Vec::new(), batches: Vec::new(), verdicts: Vec::new(), holds: Vec::new() }, Batch::new()));
    }
    let batches = act.batches(a.repository);
    // The two pointers as `code-history` says they stand now, read under the caller's own sight: never a view the
    // queue works out from its own rows.
    let (head, green) = (step::pointer(act, a.repository, POINTER_HEAD), step::pointer(act, a.repository, POINTER_GREEN));
    let status = Status {
        head,
        green,
        proposals: act.proposals(a.repository),
        verdicts: act.verdicts(a.repository),
        holds: act.holds(a.repository),
        batches,
    };
    Ok(done(&status, Batch::new()))
}
