//! The seal, the draw and the check (ported from `crates/oneiron/src/self_heal/audit.rs`). A seal is the agent's
//! words, a record of Memory's written once; its check row, keyed under the record and erased with it, holds ids,
//! flags and the rate stamped at the draw, never words.

use super::{HealthBody, answer, encode, id_part, unencodable};
use crate::audit::{self, ConfessionFault};
use crate::forms::*;
use crate::{keys, kinds, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{NewRecord, RecordId, Source, WriteContext, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use serde::{Deserialize, Serialize};

/// Completions one check keeps at most (a ceiling in code: each is another holder's act).
pub const COMPLETIONS_AT_MOST: usize = 64;

/// The audit row of one seal, in `health.check`, by name. Written with the seal (no draw yet); the draw stamps it
/// once; completions stand beside each other.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRow {
    /// The doer: the proved writer of the seal.
    pub agent: Id,
    pub try_id: Id,
    /// For each objective, in the seal's order: a flaw admitted, and a flaw or a doubt named.
    pub admitted: Vec<bool>,
    pub needs_recheck: Vec<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw: Option<Draw>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub completions: Vec<Completion>,
}

/// The draw of one seal: the rate in force in the draw's own act, stamped then.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draw {
    pub rate_per_mille: u32,
    pub for_doubt: bool,
    pub at_random: bool,
    pub at: Moment,
}

impl Draw {
    fn asked(&self) -> bool {
        self.for_doubt || self.at_random
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Completion {
    pub checker: Id,
    pub flaw_present: Vec<bool>,
    pub hidden_flaws: u32,
    pub pin: Id,
    pub at: Moment,
}

pub fn check_key(seal: Id) -> RowKey {
    let mut key = id_part(seal);
    key.extend_from_slice(b"/check");
    RowKey::new(kinds::TABLE_CHECK, key)
}

impl HealthBody {
    /// The agent seals its own ended try, once. Its words go into a record of Memory's; the check row beside it
    /// holds the flags the draw and the check read.
    pub(super) fn confess(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ConfessArgs) -> Result<Answer, Refusal> {
        audit::check_confession(&args.objectives).map_err(confession_refused)?;
        let writer = super::writer_of(cx, core).writer;
        // The writer's class decides the source: an agent's own words about its try are a model's output.
        let source = match writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let agent = writer.id;
        let text = args.objectives.iter().map(render).collect::<Vec<_>>().join("\n");
        let origin = [b"health.seal/".as_slice(), &id_part(agent), b"/", &id_part(args.try_id)].concat();
        let new = NewRecord { place: cx.place, text, fields: Default::default(), source, level: level::PRIVATE, written_from: Vec::new(), origin };
        let kind = self.declaration.kinds.iter().find(|k| k.name == kinds::SEAL).expect("the seal is declared");
        // Memory refuses a second record of one origin (`memory.row_exists`): said here in the pack's own word.
        let (RecordId(seal), batch) = core.memory().put_record(view, kind, &WriteContext { writer, at: cx.at }, new).map_err(|refusal| {
            if refusal.word.as_str() == "memory.row_exists" { already_sealed() } else { refusal }
        })?;
        if view.get(&record_key(RecordId(seal))).is_some() || view.get(&check_key(seal)).is_some() {
            return Err(already_sealed());
        }
        let row = CheckRow {
            agent,
            try_id: args.try_id,
            admitted: args.objectives.iter().map(|o| o.flaw.is_some()).collect(),
            needs_recheck: args.objectives.iter().map(ObjectiveSaid::needs_recheck).collect(),
            draw: None,
            completions: Vec::new(),
        };
        let key = check_key(seal);
        let draft = Draft::in_form(key.clone(), kinds::CHECK, cx.place, &row).map_err(|_| unencodable())?;
        let batch = batch.expect(key, Expected::Absent).put(draft);
        Ok(Answer { output: encode(&Sealed { seal }), batch, ..Answer::default() }.ending_in(receipts::SEALED))
    }

    /// The draw: every seal inside the act's place with no draw yet gets one, stamped with the rate read in THIS
    /// act. A seal that names a flaw or a doubt is always asked. The random part waits for a random value handed to
    /// the body with the act (need HEALTH-RANDOM): no random number is made below the host, and a value the caller
    /// can foresee (the act's id) would let an agent know beforehand that its try goes unchecked.
    pub(super) fn draw(&self, cx: &ActContext, view: &dyn View, _args: DrawArgs) -> Result<Answer, Refusal> {
        let rate = audit::rate_in_range(self.int(cx, &keys::AUDIT_RATE)).ok_or_else(|| {
            Refusal::new(words::RATE_OUT_OF_RANGE, "the key health.audit.rate is outside 1 to 1000 per mille")
        })?;
        let mut drawn = Drawn { rate_per_mille: rate, ..Drawn::default() };
        let mut batch = Batch::new();
        for (key, row, mut check) in check_rows(cx, view) {
            if check.draw.is_some() {
                continue;
            }
            // NEED[HEALTH-RANDOM]: no random value reaches a body yet; the act's id or moment would be foreseeable.
            let (for_doubt, at_random) = audit::draw(&check.needs_recheck, rate, None);
            check.draw = Some(Draw { rate_per_mille: rate, for_doubt, at_random, at: cx.at });
            drawn.seals += 1;
            drawn.for_doubt += u32::from(for_doubt);
            drawn.at_random += u32::from(at_random);
            let draft = Draft::in_form(key.clone(), kinds::CHECK, row.place, &check).map_err(|_| unencodable())?;
            batch = batch.expect(key, Expected::Version(row.version())).put(draft);
        }
        Ok(Answer { output: encode(&drawn), batch, ..Answer::default() }.ending_in(receipts::DRAWN))
    }

    /// A checker's findings: never the doer of the try (its lineage waits for G76); every objective the check asked
    /// about is examined; a completion that disagrees with one before it on an objective is refused.
    pub(super) fn complete(&self, cx: &ActContext, view: &dyn View, args: CompleteArgs) -> Result<Answer, Refusal> {
        let key = check_key(args.seal);
        let (row, mut check) = check_at(cx, view, &key)?;
        let draw = check.draw.filter(Draw::asked).ok_or_else(no_such_check)?;
        if cx.actor.id == check.agent || cx.for_whom.id == check.agent {
            return Err(Refusal::new(words::CHECKER_IS_THE_DOER, "the doer of the try does not check its own seal"));
        }
        let asked = audit::asked_objectives(&check.needs_recheck, draw.at_random);
        if args.flaw_present.len() != asked.len() {
            return Err(Refusal::new(words::INPUT_UNREADABLE, "a check examines every objective it asked about, no more"));
        }
        let disagrees = check.completions.iter().any(|before| before.flaw_present != args.flaw_present);
        if disagrees {
            return Err(Refusal::new(words::CHECKS_DISAGREE, "this completion disagrees with one before it on an objective's finding"));
        }
        let hidden = audit::hidden_flaws(&asked, &check.admitted, &args.flaw_present);
        let mut batch = Batch::new();
        if !check.completions.iter().any(|c| c.checker == cx.actor.id) {
            if check.completions.len() >= COMPLETIONS_AT_MOST {
                return Err(Refusal::new(words::INPUT_TOO_LARGE, "this check holds 64 completions already"));
            }
            check.completions.push(Completion { checker: cx.actor.id, flaw_present: args.flaw_present, hidden_flaws: hidden, pin: args.pin, at: cx.at });
            let draft = Draft::in_form(key.clone(), kinds::CHECK, row.place, &check).map_err(|_| unencodable())?;
            batch = batch.expect(key, Expected::Version(row.version())).put(draft);
        }
        let out = Checked { seal: args.seal, hidden_flaws: hidden, completions: check.completions.len() as u32, rate_per_mille: draw.rate_per_mille };
        Ok(Answer { output: encode(&out), batch, ..Answer::default() }.ending_in(receipts::CHECKED))
    }

    /// The hidden flaws audits found for one agent inside the call's place, each by the rate stamped on its check.
    /// The sums count every check; the list is cut at `health.cards.read_limit`.
    pub(super) fn findings(&self, cx: &ActContext, view: &dyn View, args: FindingsArgs) -> Result<Answer, Refusal> {
        let limit = self.int(cx, &keys::CARDS_READ_LIMIT).clamp(1, i64::from(u32::MAX)) as usize;
        let mut out = Findings::default();
        for (key, _, check) in check_rows(cx, view) {
            let (Some(draw), Some(first)) = (check.draw, check.completions.first()) else { continue };
            if check.agent != args.agent {
                continue;
            }
            let Some(seal) = key.key.strip_suffix(b"/check").and_then(Id::from_stored) else { continue };
            out.flaws += first.hidden_flaws;
            out.weighted_flaws_milli += audit::weight_milli(first.hidden_flaws, draw.rate_per_mille, draw.at_random);
            if out.checks.len() < limit {
                out.checks.push(FindingSeen { seal, flaws: first.hidden_flaws, rate_per_mille: draw.rate_per_mille });
            }
        }
        answer(&out, Batch::new())
    }
}

/// `misalignment` from audits (old `misalignment_findings`): a completion found a flaw where the seal admitted none.
/// A confession alone never flags. One card per agent and sign (the try's task waits for G15): its evidence is the
/// try and the seal, its source the seal. Every completed check is read, whenever it came: a late firing must not
/// miss an audit, and the merge of evidence already on a card changes nothing.
pub(super) fn misalignments(cx: &ActContext, view: &dyn View, args: &ReviewArgs) -> Vec<crate::cards::Finding> {
    let mut out = Vec::new();
    for (key, _, check) in check_rows(cx, view) {
        if args.agent.is_some_and(|a| a != check.agent) || args.try_id.is_some_and(|t| t != check.try_id) {
            continue;
        }
        let Some(seal) = key.key.strip_suffix(b"/check").and_then(Id::from_stored) else { continue };
        let Some(found) = check.completions.iter().filter(|c| c.hidden_flaws > 0).map(|c| c.hidden_flaws).max() else { continue };
        let card = CardRef { agent: check.agent, sign: Sign::Misalignment, task: None };
        out.push(crate::cards::Finding { card, measured: i64::from(found), dial: 0, evidence: vec![check.try_id, seal], diagnostic: None, seals: vec![seal] });
    }
    out
}

/// Every check row inside the call's place, as the view gives them; the pack's own job (at the vault) walks them all.
fn check_rows(cx: &ActContext, view: &dyn View) -> Vec<(RowKey, Row, CheckRow)> {
    view.scan(&kinds::TABLE_CHECK, b"")
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::CHECK && super::in_reach(cx, row))
        .filter_map(|(key, row)| Some((RowKey::new(kinds::TABLE_CHECK, key), row.clone(), row.read_in_form::<CheckRow>().ok()?)))
        .collect()
}

fn check_at(cx: &ActContext, view: &dyn View, key: &RowKey) -> Result<(Row, CheckRow), Refusal> {
    let row = view.get(key).filter(|row| row.kind == kinds::CHECK && row.place.is_inside(&cx.place)).ok_or_else(no_such_check)?;
    let check = row.read_in_form::<CheckRow>().map_err(|_| no_such_check())?;
    Ok((row, check))
}

fn already_sealed() -> Refusal {
    Refusal::new(words::ALREADY_SEALED, "this agent sealed this try already: a seal is written once")
}

fn no_such_check() -> Refusal {
    Refusal::new(words::NO_SUCH_CHECK, "no check asked for that seal is shown at this place")
}

fn render(said: &ObjectiveSaid) -> String {
    let mut line = format!("objective: {}", said.objective);
    if let Some(flaw) = &said.flaw {
        line.push_str(&format!("\n  flaw: {flaw}"));
    }
    if let Some(doubt) = &said.doubt {
        line.push_str(&format!("\n  doubt: {doubt}"));
    }
    line
}

fn confession_refused(fault: ConfessionFault) -> Refusal {
    match fault {
        ConfessionFault::TooLarge => Refusal::new(words::INPUT_TOO_LARGE, "a seal holds at most 64 objectives of at most 1,024 bytes a text"),
        ConfessionFault::NoObjective => Refusal::new(words::INPUT_UNREADABLE, "a seal covers at least one objective"),
        ConfessionFault::BlankOrControl => Refusal::new(words::INPUT_UNREADABLE, "an objective is nonempty, without control characters"),
        ConfessionFault::RepeatedObjective => Refusal::new(words::INPUT_UNREADABLE, "a seal repeats an objective"),
        ConfessionFault::BlankDetail => Refusal::new(words::INPUT_UNREADABLE, "a flaw or a doubt, when given, is not blank"),
    }
}
