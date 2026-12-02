//! How a change enters and leaves, the holds on symbols, and the read of a repository's queue.

use super::rows::{hold_key, proposal_key};
use super::{Act, done, read, step};
use crate::forms::{BatchState, EnterArgs, HoldArgs, HoldMoved, HoldRef, HoldRow, Moved, ProposalRef, ProposalRow, ProposalState, Status, StatusArgs};
use crate::declaration::HOLD_LASTS_MS;
use crate::{jobs, keys, kinds, purposes, words};
use core_pack_api::rows::scope::Moment;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Expected};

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
    let row = ProposalRow {
        proposal,
        repository: a.repository,
        change: a.change,
        base: a.base,
        files: sorted(a.files),
        symbols: sorted(a.symbols),
        made_by_try: a.made_by_try,
        entered_by: act.cx.actor.id,
        entered_at: act.cx.at,
        state: ProposalState::Queued,
        batch: None,
        returned_with: None,
        held_for: Vec::new(),
    };
    let expected = act.view.get(&key).map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let batch = act.put_proposal(&row)?.expect(key, expected);
    Ok(step::owing_a_step(act, a.repository, done(&Moved { proposal, state: row.state }, batch)).ending_in(words::ENTERED))
}

/// `queue.withdraw`: by its writer, before it is staged or landed.
pub fn withdraw(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: ProposalRef = read(args, "the proposal")?;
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
pub fn hold_declare(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: HoldArgs = read(args, "the hold")?;
    within_ceiling(&a.symbols, "symbols")?;
    let key = hold_key(a.repository, a.held_by_try);
    let stands = act.row::<HoldRow>(&key);
    declared_by_the_caller(act, &key)?;
    // The hold ends at the moment its declarer names, else `queue.hold.lasts` after this act: the old lease
    // expired by its own clock. The job armed for this row and that moment ends it.
    let ends_at = a.until.unwrap_or(Moment(act.cx.at.0.saturating_add(act.int(&keys::HOLD_LASTS, HOLD_LASTS_MS).max(1) as u64)));
    if ends_at <= act.cx.at {
        return Err(Refusal::new(words::INPUT_UNREADABLE, "the moment the hold ends has passed"));
    }
    let row = HoldRow { repository: a.repository, held_by_try: a.held_by_try, symbols: sorted(a.symbols), declared_at: stands.as_ref().map_or(act.cx.at, |row| row.declared_at), ends_at, held: true };
    let answer = done(&HoldMoved { symbols: row.symbols.len() as u32 }, act.put(kinds::HOLD, a.repository, key.clone(), &row)?).arming(jobs::HOLD_ENDS, key, ends_at);
    // A declaration that replaces one, or that holds again after its end, changes who waits behind whom: the
    // order is worked out again.
    Ok(if stands.is_some_and(|before| before.symbols != row.symbols || !before.held) { step::owing_a_step(act, a.repository, answer) } else { answer })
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
    let batch = act.put(kinds::HOLD, ended.repository, key.clone(), &ended)?.expect(key, expected);
    Ok(step::owing_a_step(act, ended.repository, done(&HoldMoved { symbols: ended.symbols.len() as u32 }, batch)))
}

/// `queue.hold.release`: the hold is gone, and the order of the queued proposals is worked out again. Only its
/// declarer releases it by this verb. `queue.hold.clear` (`whoever_declared_it`) releases any hold: the Gate
/// judged that verb's power, which no preset gives.
pub fn hold_release(act: &Act, args: &[u8], whoever_declared_it: bool) -> Result<Answer, Refusal> {
    let a: HoldRef = read(args, "the hold")?;
    let key = hold_key(a.repository, a.held_by_try);
    if act.row::<HoldRow>(&key).is_none() {
        return Err(Refusal::new(words::NO_SUCH_ROW, "no such hold here"));
    }
    if !whoever_declared_it {
        declared_by_the_caller(act, &key)?;
    }
    Ok(step::owing_a_step(act, a.repository, done(&HoldMoved { symbols: 0 }, Batch::new().delete(key))))
}

/// `queue.status`: the rows of the repository the caller's view gives. A reader who may not read the repository
/// is given no row: nothing, and two pointers that name nothing.
pub fn status(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: StatusArgs = read(args, "the repository")?;
    let batches = act.batches(a.repository);
    // The two pointers as the queue last moved them, by the one order of commits the step lands in.
    let (head, green) = (step::head_by_rows(&batches), step::newest_landed(&batches, &[BatchState::Green]));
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
