//! A run records a check it ran, takes a peer's pass on identical inputs, or asks for a check again.

use super::rows::verdict_key;
use super::{Act, done, read, step};
use crate::check_inputs::{self, CheckEnvironment, CheckInputs};
use crate::declaration::{NETWORK_NONE, PEER_CHECKS_PROJECT};
use crate::forms::{CheckOutcome, CheckPhase, Fence, RecheckArgs, Rechecked, RecordArgs, Recorded, ReuseArgs, Reused, VerdictRow};
use crate::{keys, purposes, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Expected};
use std::collections::BTreeMap;

/// Ceilings that keep the process alive, no policy: a check's item, its log, the names of its environment.
pub const ITEM_BYTES_CEILING: usize = 256;
pub const LOG_BYTES_CEILING: usize = 16 * 1024 * 1024;
pub const ENVIRONMENT_NAMES_CEILING: usize = 1024;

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
    }
}

/// The batch that puts a verdict's row and binds its log to it as large bytes.
pub fn put_with_log(act: &Act, row: &VerdictRow, log: &[u8]) -> Result<Batch, Refusal> {
    let key = verdict_key(row.repository, row.verdict);
    let batch = act.put_verdict(row)?;
    Ok(if log.is_empty() { batch } else { batch.use_blob(key, act.core.stage_blob(log)?) })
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
    let row = VerdictRow { verdict, ran_by_try: Some(a.asked_by_try), reused_from: Some(source.verdict), reused_from_try: source.ran_by_try, log_bytes: 0, at: act.cx.at, ..source.clone() };
    Ok(done(&Reused { verdict: Some(verdict), source: Some(source.verdict), source_try: source.ran_by_try }, act.put_verdict(&row)?))
}

/// `queue.recheck`: the verdict stays readable and stands for nothing; the check is owed again.
pub fn recheck(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: RecheckArgs = read(args, "the verdict to check again")?;
    let key = verdict_key(a.repository, a.verdict);
    let row: VerdictRow = act.row(&key).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "no such verdict here"))?;
    let expected = act.view.get(&key).map_or(Expected::Absent, |stored| Expected::Version(stored.version()));
    let batch = act.put_verdict(&VerdictRow { stands: false, ..row })?.expect(key, expected);
    Ok(step::owing_a_step(act, a.repository, done(&Rechecked { verdict: a.verdict }, batch)))
}
