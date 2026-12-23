//! A run records a check it ran, takes a peer's pass on identical inputs, or asks for a check again.

use super::rows::{contract_output_key, repository_row, verdict_key};
use super::{Act, done, read, step};
use crate::check_inputs::{self, CheckEnvironment, CheckInputs};
use crate::declaration::{NETWORK_NONE, PEER_CHECKS_PROJECT};
use crate::forms::{BatchRow, BatchState, CheckOutcome, CheckPhase, ContractOutputArgs, ContractOutputRow, Fence, NamedOutput, RecheckArgs, Rechecked, RecordArgs, Recorded, ReuseArgs, Reused, VerdictRow};
use crate::{keys, kinds, purposes, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{NewRecord, RecordId, Source, TABLE_RECORD};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Expected, RowKey};
use std::collections::BTreeMap;

/// Ceilings that keep the process alive, no policy: a check's item, its log, the names of its environment.
pub const ITEM_BYTES_CEILING: usize = 256;
pub const LOG_BYTES_CEILING: usize = 16 * 1024 * 1024;
pub const ENVIRONMENT_NAMES_CEILING: usize = 1024;
/// The most named outputs one check's answer carries; each name is under the item's ceiling, each output's bytes
/// under the log's.
pub const OUTPUTS_CEILING: usize = 64;

/// The id of a verdict: what it judged, and whose it is: `None` for the queue's own run, else the try a caller
/// named and that caller. The try is the caller's word (need MQ-N1), so the caller is part of the id: nobody
/// writes over the row of a peer by naming the peer's try.
pub fn verdict_id(repository: Id, tree: Id, item: &str, phase: CheckPhase, inputs: Id, by: Option<(Id, Id)>) -> Id {
    let by = by.map(|(by_try, caller)| [by_try.to_stored(), caller.to_stored()].concat());
    Id::of(purposes::VERDICT, &[&repository.to_stored(), &tree.to_stored(), item.as_bytes(), &[phase as u8], &inputs.to_stored(), by.as_deref().unwrap_or(&[])])
}

/// The exact inputs of one check of one tree, as the PACK reads them: nothing of them is taken on a caller's word
/// but the environment's names and digest, which are data of the verdict.
// NAMES[code-history]: the plan's digest and the phase's commands are read from the base commit (`code.read`);
// until that pack is built they are left empty here, the same for every check of a tree.
#[allow(clippy::too_many_arguments)]
pub fn inputs_of(act: &Act, repository: Id, tree: Id, base: Id, baseline: Option<Id>, item: &str, phase: CheckPhase, fence: &Fence, names: &[String], digest: [u8; 32], reads_world: bool) -> CheckInputs {
    let mut names = names.to_vec();
    names.sort();
    names.dedup();
    CheckInputs {
        repository,
        tree,
        base,
        baseline,
        plan_digest: [0; 32],
        item: item.to_owned(),
        phase,
        commands: Vec::new(),
        contract_outputs: BTreeMap::new(),
        environment: CheckEnvironment { fence: fence.name.clone(), fence_proved: fence.proved, network: act.text(&keys::CHECK_NETWORK).unwrap_or(NETWORK_NONE).to_owned(), names, digest, reads_world },
        asked_for: None,
    }
}

/// The batch that puts a verdict's row and its log. The log is content: it is put as a record of Memory's, written
/// from the repository's row (so only the repository's readers are given it, and an erase of the repository takes
/// its words), and the verdict's row keeps the record's id and the log's length. A record is put ONCE for an
/// answer that decides and carries a log. "No verdict" (the filler has not decided, and the check is asked again
/// at every step) puts none, like an answer with no log: the row goes on naming the log its check gave before, if
/// it gave one. A later log of the same check (it was asked again after `queue.recheck`, or recorded again) is a
/// record of its own, a record's words are not replaced, and it names the earlier log as a source beside the
/// repository: the row names the last one, and an erase of either source reaches every log of the check. A log
/// that is not UTF-8 is kept as text with the unreadable bytes replaced.
pub fn put_with_log(act: &Act, row: &VerdictRow, log: &[u8]) -> Result<Batch, Refusal> {
    let earlier = act.row::<VerdictRow>(&verdict_key(row.repository, row.verdict)).and_then(|stored| stored.log_record.map(|record| (record, stored.log_bytes)));
    if log.is_empty() || row.outcome == CheckOutcome::NoVerdict {
        let (log_record, log_bytes) = earlier.map_or((None, 0), |(record, bytes)| (Some(record), bytes));
        return act.put_verdict(&VerdictRow { log_record, log_bytes, ..row.clone() });
    }
    let mut written_from = vec![repository_row(row.repository)];
    written_from.extend(earlier.map(|(record, _)| RowKey::by_id(TABLE_RECORD, record)));
    let new = NewRecord {
        place: act.cx.place,
        text: String::from_utf8_lossy(log).into_owned(),
        fields: BTreeMap::new(),
        source: Source::ToolOutput,
        level: level::PRIVATE,
        written_from,
        origin: [&row.verdict.to_stored()[..], &act.cx.act.to_stored()[..]].concat(),
        occurred: None,
    };
    let (RecordId(log_record), put) = act.core.memory().put_record(act.view, act.kind(&kinds::VERDICT_LOG), &act.writer(), new)?;
    Ok(put.and(act.put_verdict(&VerdictRow { log_record: Some(log_record), log_bytes: log.len() as u64, ..row.clone() })?))
}

/// The batch that keeps the named outputs of one check of one tree: a row of `queue.contract` for each, written
/// from the repository's row like every row of the queue, its bytes bound to it as large bytes.
pub fn put_outputs(act: &Act, verdict: &VerdictRow, outputs: &[NamedOutput]) -> Result<Batch, Refusal> {
    let mut rows = Batch::new();
    for output in outputs {
        let key = contract_output_key(verdict.repository, verdict.tree, &output.name);
        let hash = BlobHash::of(&output.bytes);
        let row = ContractOutputRow { repository: verdict.repository, tree: verdict.tree, name: output.name.clone(), status: output.status, verdict: verdict.verdict, hash: hash.0, bytes: output.bytes.len() as u64, at: act.cx.at };
        let put = act.put(kinds::CONTRACT, verdict.repository, key.clone(), &row)?;
        rows = rows.and(if output.bytes.is_empty() { put } else { put.use_blob(key, act.core.stage_blob(&output.bytes)?) });
    }
    Ok(rows)
}

/// `queue.contract.output`: the named output the last check of a tree left, with its bytes. The verb is judged at
/// the act's place, and the repository a caller names must be that place's: one that is not inside the act's place,
/// or that the act's view does not give (another project's, a sealed one, none at all), is refused
/// `queue.no_such_row` before any row of the queue is read. An output's key holds its repository, so a tree of
/// another repository names no row. Inside its repository an output the queue does not hold reads `None`.
pub fn contract_output(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: ContractOutputArgs = read(args, "the output to read")?;
    if a.name.is_empty() || a.name.len() > ITEM_BYTES_CEILING {
        return Err(Refusal::new(words::INPUT_UNREADABLE, format!("the output's name is over its ceiling of {ITEM_BYTES_CEILING}")));
    }
    if act.view.get(&repository_row(a.repository)).filter(|row| row.place.is_inside(&act.cx.place)).is_none() {
        return Err(Refusal::new(words::NO_SUCH_ROW, "no such repository at this place"));
    }
    let key = contract_output_key(a.repository, a.tree, &a.name);
    let output = match act.row::<ContractOutputRow>(&key) {
        None => None,
        Some(row) => {
            let bytes = if row.bytes == 0 { Vec::new() } else { act.core.read_blob(act.view, &key, &BlobHash(row.hash), ByteRange { from: 0, len: row.bytes })? };
            Some(NamedOutput { name: row.name, status: row.status, bytes })
        }
    };
    Ok(done(&output, Batch::new()))
}

/// `queue.check.record`: the verdict keeps the names of the environment and one digest, and no value.
pub fn record(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: RecordArgs = read(args, "the check a run records")?;
    let over = |what: &str, ceiling: usize| Refusal::new(words::INPUT_UNREADABLE, format!("{what} is over its ceiling of {ceiling}"));
    if a.item.is_empty() || a.item.len() > ITEM_BYTES_CEILING {
        return Err(over("the check's item", ITEM_BYTES_CEILING));
    }
    if a.log.len() > LOG_BYTES_CEILING {
        return Err(over("the log", LOG_BYTES_CEILING));
    }
    if a.environment_names.len() > ENVIRONMENT_NAMES_CEILING || a.environment_names.iter().any(|name| name.len() > ITEM_BYTES_CEILING) {
        return Err(over("the names of the environment", ENVIRONMENT_NAMES_CEILING));
    }
    act.repository_here(a.repository)?;
    // What a caller says is data, not proof. The fence's name is kept; that it HELD is not taken on the caller's
    // word: the row says "not proved" until the runner's own answer proves a fence (NAMES[sandbox-runner]). So a
    // recorded check counts for the caller's own try and is reused for no other (`reuse` asks for a proved fence).
    let fence = Fence { name: a.fence.name, proved: false };
    let inputs = inputs_of(act, a.repository, a.tree, a.tree, None, &a.item, a.phase, &fence, &a.environment_names, a.environment_digest, a.reads_world);
    let digest = check_inputs::digest(&inputs);
    let verdict = verdict_id(a.repository, a.tree, &a.item, a.phase, digest, Some((a.ran_by_try, act.cx.actor.id)));
    let row = VerdictRow {
        verdict,
        repository: a.repository,
        tree: a.tree,
        item: a.item,
        phase: a.phase,
        inputs: digest,
        outcome: a.outcome,
        machine: a.machine,
        fence,
        ran_by_try: Some(a.ran_by_try),
        reused_from: None,
        reused_from_try: None,
        environment_names: inputs.environment.names,
        environment_digest: a.environment_digest,
        reads_world: a.reads_world,
        person_sees: Vec::new(),
        accepts: 0,
        votes: 0,
        log_bytes: a.log.len() as u64,
        log_record: None,
        stands: true,
        at: act.cx.at,
    };
    Ok(done(&Recorded { verdict, inputs: digest }, put_with_log(act, &row, &a.log)?))
}

/// `queue.check.reuse`: a peer's pass on the same tree, item and phase, inside this project (the rows are cut to
/// the act's place), whose fence was proved. The new verdict is the asking try's own and names its source. No
/// recorded check has a proved fence today (`record`), so this answers "none" until the runner proves one: "never
/// reuse an unfenced check" rests on no flag a caller sets.
pub fn reuse(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: ReuseArgs = read(args, "the reuse a run asks for")?;
    act.repository_here(a.repository)?;
    let none = Reused { verdict: None, source: None, source_try: None };
    // A value that does not read is the strictest: `off`.
    if act.text(&keys::REUSE_PEER_CHECKS) != Some(PEER_CHECKS_PROJECT) {
        return Ok(done(&none, Batch::new()));
    }
    let world = act.cx.settings.get(&keys::REUSE_WORLD_CHECKS).and_then(|value| value.as_bool()).unwrap_or(false);
    let mut peers: Vec<VerdictRow> = act
        .verdicts(a.repository)
        .into_iter()
        .filter(|row| row.tree == a.tree && row.item == a.item && row.phase == a.phase && row.stands && row.outcome == CheckOutcome::Pass)
        .filter(|row| row.reused_from.is_none() && row.ran_by_try.is_some() && row.ran_by_try != Some(a.asked_by_try))
        .filter(|row| {
            let inputs = inputs_of(act, row.repository, row.tree, row.tree, None, &row.item, row.phase, &row.fence, &row.environment_names, row.environment_digest, row.reads_world);
            check_inputs::digest(&inputs) == row.inputs && check_inputs::reusable(&inputs, world)
        })
        .collect();
    peers.sort_by_key(|row| (row.at, row.verdict));
    let Some(source) = peers.into_iter().next() else { return Ok(done(&none, Batch::new())) };
    let verdict = verdict_id(a.repository, a.tree, &a.item, a.phase, source.inputs, Some((a.asked_by_try, act.cx.actor.id)));
    let row = VerdictRow { verdict, ran_by_try: Some(a.asked_by_try), reused_from: Some(source.verdict), reused_from_try: source.ran_by_try, log_bytes: 0, log_record: None, at: act.cx.at, ..source.clone() };
    Ok(done(&Reused { verdict: Some(verdict), source: Some(source.verdict), source_try: source.ran_by_try }, act.put_verdict(&row)?).ending_in(words::REUSED))
}

/// `queue.recheck`: the verdict stays readable and stands for nothing; the check is owed again. Only a verdict the
/// step would ask for again is taken: the queue's own, on a tree a batch in line or a landed batch that is not
/// green yet still owes. A verdict of a green batch, of a batch that ended, or one a run recorded or reused would
/// stand for nothing and never be asked again: it is refused `queue.not_ready`.
pub fn recheck(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: RecheckArgs = read(args, "the verdict to check again")?;
    act.repository_here(a.repository)?;
    let key = verdict_key(a.repository, a.verdict);
    let row: VerdictRow = act.row(&key).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "no such verdict here"))?;
    let batches = act.batches(a.repository);
    let owes = |batch: &BatchRow| match batch.state {
        BatchState::Staged | BatchState::Ready => row.phase == CheckPhase::Fast && batch.paths.iter().any(|path| path.tree == row.tree),
        BatchState::Landed => row.phase == CheckPhase::Slow && batch.landed == Some(row.tree),
        _ => false,
    };
    if row.ran_by_try.is_some() || !batches.iter().any(owes) {
        return Err(Refusal::new(words::NOT_READY, "no batch that is still to land or to turn green owes this check: it would not be asked again"));
    }
    // FAIL CLOSED: a move of a pointer that was judged on this check was asked for and has not ended (it waits for
    // its work's try, or for a person). The pack cannot end its own held act, and a yes would land the move on
    // evidence taken away meanwhile: the recheck is refused until the move ended. A roll-back that waits was
    // judged on a failed slow check of the landed suffix: no slow verdict is taken away under it.
    let rolling_back = batches.iter().any(|batch| batch.moving == Some(batch.base));
    if batches.iter().any(|batch| batch.moving.is_some() && owes(batch)) || (rolling_back && row.phase == CheckPhase::Slow) {
        return Err(Refusal::new(words::MOVE_WAITS, "a move of a pointer that was judged on this check waits for its work or for a person: the check is asked again after that move ended"));
    }
    let expected = act.view.get(&key).map_or(Expected::Absent, |stored| Expected::Version(stored.version()));
    let batch = act.put_verdict(&VerdictRow { stands: false, ..row })?.expect(key, expected);
    step::owing_a_step(act, a.repository, done(&Rechecked { verdict: a.verdict }, batch))
}
