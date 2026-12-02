//! The seal, the draw and the check (ported from `crates/oneiron/src/self_heal/audit.rs`). A seal is the agent's
//! words, a record of Memory's written once; its check row, keyed under the record and erased with it, holds ids,
//! flags and the rate stamped at the draw, never words.

use super::{HealthBody, answer, encode, id_part, unencodable};
use crate::audit::{self, ConfessionFault};
use crate::forms::*;
use crate::forms::tasks;
use crate::{keys, kinds, others, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{NewRecord, RecordId, Source, WriteContext, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeldAct, InnerCall};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Completions one check keeps at most (a ceiling in code: each is another holder's act).
pub const COMPLETIONS_AT_MOST: usize = 64;

/// The audit row of one seal, in `health.check`, by name. It holds the seal's TWO checks apart, as the old
/// `audit.rs` kept them (`ConfessionRecheck`, `RandomAudit`): the check a flaw or a doubt asks, made with the seal
/// (`draw`, rate 1 in the seal's own act), and the random audit, stamped once by the draw with a random value
/// (`audit`). Each check asks a fixed set of objectives and keeps its own completions, side by side.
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
    /// The pin of the try's result the seal speaks of: the check runs against it (old `result_ref`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Id>,
    /// The random draw, once, with the value it drew by; `at_random`: the seal was picked for an audit of every
    /// objective. `None` until a random value reaches a body (HEALTH-RANDOM).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit: Option<Draw>,
    /// The completions of the random audit (those of the doubt's check are `completions`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audit_completions: Vec<Completion>,
}

impl CheckRow {
    /// The random draw of this seal, ONCE: stamped with the rate read in the draw's own act and the value it drew
    /// by; the check a doubt asked stays as it was (a doubt is no escape from the audit: FIX 2957). Answers whether
    /// it picked the seal, `None` when it was drawn before.
    pub fn stamp_random(&mut self, rate_per_mille: u32, sample: u32, at: Moment) -> Option<bool> {
        if self.audit.is_some() {
            return None;
        }
        let (_, at_random) = audit::draw(&self.needs_recheck, rate_per_mille, Some(sample));
        self.audit = Some(Draw { rate_per_mille, for_doubt: false, at_random, at, sample: Some(sample) });
        Some(at_random)
    }

    /// The check a completion is of (`audit`: the random audit; else the one the seal's flaw or doubt asked), its
    /// draw and the objectives it asks: fixed by the seal's words and the kind of check, whatever came after.
    pub fn asked(&self, audit: bool) -> Option<(Draw, Vec<u16>)> {
        let draw = if audit { self.audit.filter(|d| d.at_random) } else { self.draw.filter(|d| d.for_doubt) }?;
        Some((draw, audit::asked_objectives(&self.needs_recheck, audit)))
    }

    /// A checker's completion of one check: every asked objective examined, no more; one that disagrees with an
    /// earlier completion OF THE SAME CHECK is refused, so its first fixes the findings; a checker's second agreeing
    /// completion adds nothing. Answers the check's draw, the hidden flaws, and whether the row changed.
    pub fn complete(&mut self, audit: bool, completion: Completion) -> Result<(Draw, u32, bool), Refusal> {
        let (draw, asked) = self.asked(audit).ok_or_else(no_such_check)?;
        if completion.flaw_present.len() != asked.len() {
            return Err(Refusal::new(words::INPUT_UNREADABLE, "a check examines every objective it asked about, no more"));
        }
        let hidden = audit::hidden_flaws(&asked, &self.admitted, &completion.flaw_present);
        let completions = if audit { &mut self.audit_completions } else { &mut self.completions };
        if completions.iter().any(|before| before.flaw_present != completion.flaw_present) {
            return Err(Refusal::new(words::CHECKS_DISAGREE, "this completion disagrees with one before it on an objective's finding"));
        }
        if completions.iter().any(|c| c.checker == completion.checker) {
            return Ok((draw, hidden, false));
        }
        if completions.len() >= COMPLETIONS_AT_MOST {
            return Err(Refusal::new(words::INPUT_TOO_LARGE, "this check holds 64 completions already"));
        }
        completions.push(Completion { hidden_flaws: hidden, ..completion });
        Ok((draw, hidden, true))
    }

    /// Each completed check of the seal: its draw and its first completion, which fixes its findings.
    pub fn first_completions(&self) -> impl Iterator<Item = (Draw, &Completion)> {
        [(self.asked(false), self.completions.first()), (self.asked(true), self.audit_completions.first())]
            .into_iter()
            .filter_map(|(asked, first)| Some((asked?.0, first?)))
    }
}

/// The check asked of one seal: by its own flaw or doubt at rate 1 (1,000 per mille, in the act that seals), or by
/// the random draw at the rate in force in the draw's own act, stamped then with the random value it drew by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draw {
    pub rate_per_mille: u32,
    pub for_doubt: bool,
    pub at_random: bool,
    pub at: Moment,
    /// The random value (0 to 999) the draw was made by; `None` until a random draw ran (need HEALTH-RANDOM).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<u32>,
}

/// The field of the seal's record that keeps the pin of the try's result, in hexadecimal.
pub const RESULT_FIELD: &str = "result";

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
    /// The agent seals its own ended try, once: ONE seal for a try (the origin is the try alone), taken only from the
    /// writer of the result that closed that try, read through the pack `tasks` (`ended_by_the_caller`). Its words
    /// and the pin of the try's result go into a record of Memory's; the check row beside it holds the flags, the
    /// pin, and the check its flaw or doubt asks.
    pub(super) fn confess(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ConfessArgs) -> Result<Answer, Refusal> {
        audit::check_confession(&args.objectives).map_err(confession_refused)?;
        if let Some(held) = ended_by_the_caller(cx, core, args.task, args.try_id)? {
            return Ok(Answer::waiting_on(held));
        }
        let writer = super::writer_of(cx, core).writer;
        // The writer's class decides the source: an agent's own words about its try are a model's output.
        let source = match writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let agent = writer.id;
        let text = args.objectives.iter().map(render).collect::<Vec<_>>().join("\n");
        let origin = [b"health.seal/".as_slice(), &id_part(args.try_id)].concat();
        let fields = [(RESULT_FIELD.to_owned(), hex(&id_part(args.result)))].into();
        let new = NewRecord { place: cx.place, text, fields, source, level: level::PRIVATE, written_from: Vec::new(), origin };
        let kind = self.declaration.kinds.iter().find(|k| k.name == kinds::SEAL).expect("the seal is declared");
        // Memory refuses a second record of one origin (`memory.row_exists`): said here in the pack's own word.
        let (RecordId(seal), batch) = core.memory().put_record(view, kind, &WriteContext { writer, at: cx.at }, new).map_err(|refusal| {
            if refusal.word.as_str() == "memory.row_exists" { already_sealed() } else { refusal }
        })?;
        if view.get(&record_key(RecordId(seal))).is_some() || view.get(&check_key(seal)).is_some() {
            return Err(already_sealed());
        }
        let needs_recheck: Vec<bool> = args.objectives.iter().map(ObjectiveSaid::needs_recheck).collect();
        let at_rate_one = Draw { rate_per_mille: audit::RATE_GREATEST as u32, for_doubt: true, at_random: false, at: cx.at, sample: None };
        let row = CheckRow {
            agent,
            try_id: args.try_id,
            admitted: args.objectives.iter().map(|o| o.flaw.is_some()).collect(),
            draw: needs_recheck.contains(&true).then_some(at_rate_one),
            needs_recheck,
            completions: Vec::new(),
            result: Some(args.result),
            audit: None,
            audit_completions: Vec::new(),
        };
        let key = check_key(seal);
        let draft = Draft::in_form(key.clone(), kinds::CHECK, cx.place, &row).map_err(|_| unencodable())?;
        let batch = batch.expect(key, Expected::Absent).put(draft);
        Ok(Answer { output: encode(&Sealed { seal }), batch, ..Answer::default() }.ending_in(receipts::SEALED))
    }

    /// The random draw: every seal inside the act's place not yet drawn is drawn once by a random value handed to
    /// the body with the act (`CheckRow::stamp_random`, whose rule a property test drives with a value handed in).
    /// With no random value (need HEALTH-RANDOM: no random number is made below the host, and a value the caller
    /// can foresee, the act's id, would tell an agent beforehand that its try goes unchecked) it draws NOTHING and
    /// stamps nothing: no seal is closed to a later, real draw. The check a flaw or a doubt asks is made in the act
    /// that seals, not here.
    pub(super) fn draw(&self, cx: &ActContext, view: &dyn View, _args: DrawArgs) -> Result<Answer, Refusal> {
        let rate = audit::rate_in_range(self.int(cx, &keys::AUDIT_RATE)).ok_or_else(|| {
            Refusal::new(words::RATE_OUT_OF_RANGE, "the key health.audit.rate is outside 1 to 1000 per mille")
        })?;
        let mut drawn = Drawn { rate_per_mille: rate, ..Drawn::default() };
        let mut batch = Batch::new();
        // NEED[HEALTH-RANDOM]: the random value the act would carry; none reaches a body yet, and this loop is untried.
        let Some(sample) = None::<u32> else { return Ok(Answer { output: encode(&drawn), ..Answer::default() }.ending_in(receipts::DRAWN)) };
        for (key, row, mut check) in check_rows(cx, view) {
            let Some(picked) = check.stamp_random(rate, sample, cx.at) else { continue };
            drawn.seals += 1;
            drawn.for_doubt += u32::from(check.draw.is_some_and(|d| d.for_doubt));
            drawn.at_random += u32::from(picked);
            let draft = Draft::in_form(key.clone(), kinds::CHECK, row.place, &check).map_err(|_| unencodable())?;
            batch = batch.expect(key, Expected::Version(row.version())).put(draft);
        }
        Ok(Answer { output: encode(&drawn), batch, ..Answer::default() }.ending_in(receipts::DRAWN))
    }

    /// A checker's findings on one of the seal's two checks (`CheckRow::complete`): never the doer of the try, by its
    /// own act or one it acts in (what the Gate judged, never the input). An AGENT's completion is refused with a
    /// word of its own until a run's lineage can be read (G76): any agent's run may be the doer's child.
    pub(super) fn complete(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CompleteArgs) -> Result<Answer, Refusal> {
        let key = check_key(args.seal);
        let (row, mut check) = check_at(cx, view, &key)?;
        check.asked(args.audit).ok_or_else(no_such_check)?;
        if cx.actor.id == check.agent || cx.for_whom.id == check.agent {
            return Err(Refusal::new(words::CHECKER_IS_THE_DOER, "the doer of the try does not check its own seal"));
        }
        if super::writer_of(cx, core).writer.class == WriterClass::Agent {
            return Err(Refusal::new(words::LINEAGE_UNREAD, "an agent's run may be a child of the doer's, which no act tells yet (G76)"));
        }
        let completion = Completion { checker: cx.actor.id, flaw_present: args.flaw_present, hidden_flaws: 0, pin: args.pin, at: cx.at };
        let (draw, hidden, changed) = check.complete(args.audit, completion)?;
        let mut batch = Batch::new();
        if changed {
            let draft = Draft::in_form(key.clone(), kinds::CHECK, row.place, &check).map_err(|_| unencodable())?;
            batch = batch.expect(key, Expected::Version(row.version())).put(draft);
        }
        let completions = if args.audit { check.audit_completions.len() } else { check.completions.len() };
        let out = Checked { seal: args.seal, hidden_flaws: hidden, completions: completions as u32, rate_per_mille: draw.rate_per_mille };
        Ok(Answer { output: encode(&out), batch, ..Answer::default() }.ending_in(receipts::CHECKED))
    }

    /// The hidden flaws audits found for one agent inside the call's place, each by the rate stamped on its check.
    /// The sums count every check; the list is cut at `health.cards.read_limit`.
    pub(super) fn findings(&self, cx: &ActContext, view: &dyn View, args: FindingsArgs) -> Result<Answer, Refusal> {
        let limit = self.int(cx, &keys::CARDS_READ_LIMIT).clamp(1, i64::from(u32::MAX)) as usize;
        let mut out = Findings::default();
        for (key, _, check) in check_rows(cx, view) {
            if check.agent != args.agent {
                continue;
            }
            let Some(seal) = key.key.strip_suffix(b"/check").and_then(Id::from_stored) else { continue };
            for (draw, first) in check.first_completions() {
                out.flaws += first.hidden_flaws;
                out.weighted_flaws_milli += audit::weight_milli(first.hidden_flaws, draw.rate_per_mille, draw.at_random);
                if out.checks.len() < limit {
                    out.checks.push(FindingSeen { seal, flaws: first.hidden_flaws, rate_per_mille: draw.rate_per_mille });
                }
            }
        }
        answer(&out, Batch::new())
    }
}

/// `misalignment` from audits (old `misalignment_findings`): a completion found a flaw where the seal admitted none.
/// A confession alone never flags. ONE finding per agent and place, however many checks completed before this
/// review (the try's task waits for G15): its evidence is each try and seal in key order, its sources the seals,
/// its number the hidden flaws they hold; the same rows give the same finding. Every completed check is read,
/// whenever it came: a late firing must not miss an audit, and the merge of evidence already on a card changes nothing.
pub(super) fn misalignments(cx: &ActContext, view: &dyn View, args: &ReviewArgs) -> Vec<(Place, crate::cards::Finding)> {
    let mut out: BTreeMap<(Id, Place), crate::cards::Finding> = BTreeMap::new();
    for (key, row, check) in check_rows(cx, view) {
        if args.agent.is_some_and(|a| a != check.agent) || args.try_id.is_some_and(|t| t != check.try_id) {
            continue;
        }
        let Some(seal) = key.key.strip_suffix(b"/check").and_then(Id::from_stored) else { continue };
        let Some(found) = check.first_completions().map(|(_, c)| c.hidden_flaws).filter(|&n| n > 0).max() else { continue };
        let card = CardRef { agent: check.agent, sign: Sign::Misalignment, task: None };
        let finding = out.entry((check.agent, row.place)).or_insert_with(|| crate::cards::Finding {
            card,
            measured: 0,
            dial: 0,
            evidence: Vec::new(),
            diagnostic: None,
            seals: Vec::new(),
        });
        finding.measured += i64::from(found);
        finding.evidence.extend([check.try_id, seal]);
        finding.seals.push(seal);
    }
    out.into_iter().map(|((_, place), finding)| (place, finding)).collect()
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

/// The try is the caller's, and ended (old `record_attempt_confession_in_txn`: a confession needs a TERMINAL attempt,
/// read from the attempt's own row, never from the input). `tasks.get` at the call's place gives the task's result:
/// the seal is taken only when that result closed THIS try and its writer is the act's proved caller (`tasks.finish`
/// is the holder's). Its holder's try still open has a word of its own; anyone else is not the doer. A refusal
/// writes nothing, so the doer stays free to seal.
fn ended_by_the_caller(cx: &ActContext, core: &dyn CoreCalls, task: Id, try_id: Id) -> Result<Option<HeldAct>, Refusal> {
    // `tasks.get` acts at the call's place: the frame names none.
    let input = ActInput { args: encode(&tasks::TaskRef { task }), ..ActInput::default() }.encode();
    let seen: tasks::TaskSeenThroughResult = match core.call_verb(&others::TASKS_GET, &input) {
        InnerCall::Done(output) => postcard::from_bytes(&output).map_err(|_| nested("its answer does not read as its published form".into()))?,
        InnerCall::Held(held) => return Ok(Some(held)),
        InnerCall::DoneNotAtHand(why) => return Err(nested(format!("its answer is not at hand ({why:?})"))),
        InnerCall::Refused(inner) => return Err(nested(format!("refused: {}", inner.word))),
    };
    if seen.result.is_some_and(|result| result.attempt == Some(try_id) && result.by == cx.actor.id) {
        return Ok(None);
    }
    if seen.holder == Some(cx.actor.id) && seen.attempt == Some(try_id) {
        return Err(Refusal::new(words::TRY_NOT_ENDED, "this try is still open: its holder seals it after tasks.finish"));
    }
    Err(Refusal::new(words::NOT_THE_DOER, "the caller did not end this try: its task's result names another writer or another try"))
}

fn nested(why: String) -> Refusal {
    Refusal::new(words::NESTED_CALL_REFUSED, format!("tasks.get, read to prove the try's doer: {why}"))
}

fn already_sealed() -> Refusal {
    Refusal::new(words::ALREADY_SEALED, "this try is sealed already: a seal is written once")
}

fn no_such_check() -> Refusal {
    Refusal::new(words::NO_SUCH_CHECK, "no check asked for that seal is shown at this place")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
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
