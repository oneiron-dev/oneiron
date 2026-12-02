//! The compiled body of the attribution pack. A body does not write: it answers a batch the Gate applies whole.
//! Every row it writes is a row of a derived table of its own, written with the row it was made from
//! (`put_table_row`), so the readers of that row read it and an erase of that row takes it.

mod judge;
mod read;
mod retire;
mod witness;

use crate::declaration::declaration;
use crate::forms::{JudgmentRow, OutcomeState, TaskResultRow};
use crate::labels::OutcomeLabel;
use crate::words;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds its own declaration and pin.
#[derive(Clone, Debug)]
pub struct AttributionBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for AttributionBody {
    fn default() -> Self {
        AttributionBody::new()
    }
}

impl AttributionBody {
    pub fn new() -> AttributionBody {
        let declaration = declaration();
        let pin = declaration.pin();
        AttributionBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("every kind the body writes is declared")
    }

    /// The input's arguments in the verb's form; a byte after the form refuses the call.
    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| no_entry(name))?;
        let frame = read_input(verb, &cx.place, input)?;
        let unreadable = || Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {name} do not read as its form"));
        match postcard::take_from_bytes(&frame.args) {
            Ok((args, [])) => Ok(args),
            _ => Err(unreadable()),
        }
    }
}

impl CompiledBody for AttributionBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        use crate::verbs;
        match name {
            n if n == &verbs::HEARD => self.heard(cx, view, input, core),
            n if n == &verbs::JUDGE => self.judge(cx, view, input, core),
            n if n == &verbs::JUDGE_WITHDRAW => self.withdraw(cx, view, input, core),
            n if n == &verbs::LABEL => self.label(cx, view, input, core),
            n if n == &verbs::WITNESS => self.witness(cx, view, input, core),
            n if n == &verbs::WITNESS_RETRACT => self.retract(cx, view, input, core),
            n if n == &verbs::RELIABILITY => self.reliability(cx, view, input),
            n if n == &verbs::OUTCOMES => self.outcomes(cx, view, input),
            n if n == &verbs::RANK => self.rank(cx, view, input),
            n if n == &verbs::RETIRE_PROPOSE => self.retire(cx, view, input, core),
            // A lesson is a claim about an agent that waits at birth for an Owner (G99, and a claim's subject that is
            // a person, NOTES.md): no lesson is written, so none is read.
            n if n == &verbs::LESSON_PROPOSE || n == &verbs::LESSONS => {
                Err(Refusal::new(words::NOT_BUILT, format!("{name} waits for a claim held at birth about an agent (G99)")))
            }
            _ => Err(no_entry(name)),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_entry(hook))
    }
}

fn no_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is no entry of the attribution pack"))
}

/// Who writes: the act's PROVED writer, as Memory's door reads it; a Memory made for no act (a stand-in) names none,
/// and the proved actor is then written as an agent, which claims no person.
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let writer = core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Agent });
    WriteContext { writer, at: cx.at }
}

fn setting_int(cx: &ActContext, key: &Name, default: i64) -> i64 {
    match cx.settings.get(key) {
        Some(Value::Int(value)) => *value,
        _ => default,
    }
}

/// The key of the one judgment of an outcome: made from the outcome row's key, so the same outcome is judged once.
fn judgment_key(outcome: &RowKey) -> RowKey {
    let id = Id::of(Purpose::new("attribution.judgment.id"), &[outcome.table.as_str().as_bytes(), &outcome.key]);
    RowKey::by_id(crate::kinds::JUDGMENT, id)
}

/// A judgment the act's view gives inside the call's place; out of reach, or of an archived task, reads as not there.
fn judgment_at(view: &dyn View, cx: &ActContext, key: &RowKey) -> Result<(Row, JudgmentRow), Refusal> {
    let none = || Refusal::new(words::NO_SUCH_ROW, "no judgment with that key at this place");
    let row = view.get(key).filter(|row| key.table == crate::kinds::JUDGMENT && row.place.is_inside(&cx.place)).ok_or_else(none)?;
    let body: JudgmentRow = row_in_form(&row)?;
    view.get(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, body.task)).ok_or_else(none)?;
    Ok((row, body))
}

/// An outcome's row (a `tasks.result`) the act's view gives inside the call's place.
fn outcome_at(view: &dyn View, cx: &ActContext, key: &RowKey) -> Result<(Row, TaskResultRow), Refusal> {
    let row = view
        .get(key)
        .filter(|row| key.table == crate::others::TASKS_RESULT && row.place.is_inside(&cx.place))
        .ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "no outcome with that key at this place"))?;
    let body = row_in_form(&row)?;
    Ok((row, body))
}

fn row_in_form<T: Serialize + DeserializeOwned>(row: &Row) -> Result<T, Refusal> {
    row.read_in_form::<T>().map_err(|_| Refusal::new(words::ROW_UNREADABLE, format!("a row of {} does not read in its form", row.kind)))
}

fn output<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms encode: plain data")
}

fn done<T: Serialize>(value: &T, batch: core_pack_api::rows::store::Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: output(value), batch, ..Answer::default() })
}

/// A read of another pack that may not be installed: "no such verb" and every refusal read as no answer, so a read
/// of a neighbour never stops an outcome from being judged; a held read is no answer either.
fn read_of_neighbour<T: DeserializeOwned>(core: &dyn CoreCalls, verb: &Name, frame: ActInput) -> Option<T> {
    match core.call_verb(verb, &frame.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes).ok(),
        _ => None,
    }
}

/// The shares of a split, per mille, in label order; rounding goes to the largest share so they sum to 1,000.
fn per_mille_shares(split: &crate::labels::LabelSplit) -> Vec<(OutcomeLabel, u16)> {
    let mut shares: Vec<(OutcomeLabel, u16)> =
        split.shares.iter().map(|share| (share.label, (share.share.clamp(0.0, 1.0) * 1000.0).round() as u16)).collect();
    let sum: i32 = shares.iter().map(|(_, share)| i32::from(*share)).sum();
    if let Some(largest) = shares.iter_mut().max_by_key(|(_, share)| *share) {
        largest.1 = (i32::from(largest.1) + 1000 - sum).clamp(0, 1000) as u16;
    }
    shares
}

/// Whether the judgment's shares count in an estimate: an unclear judgment changes no number.
fn counts(judgment: &JudgmentRow) -> bool {
    judgment.state == OutcomeState::Judged
}

#[cfg(test)]
mod tests {
    use super::per_mille_shares;
    use crate::labels::{HunkAnswer, JudgedLane, OutcomeLabel};
    use crate::split::split_from_answers;
    use proptest::prelude::*;

    proptest! {
        /// The shares of one outcome sum to one (the brief's section 3, "the six labels"): any split the one split
        /// path makes, of any number of regions and masses, reads as per-mille shares that sum to exactly 1,000.
        #[test]
        fn the_per_mille_shares_of_any_split_sum_to_one_thousand(
            regions in proptest::collection::vec((0usize..5, 0.0f64..1000.0), 1..12),
        ) {
            let labels = [OutcomeLabel::SkillDefect, OutcomeLabel::ExecutionLapse, OutcomeLabel::Discovery, OutcomeLabel::Environment, OutcomeLabel::Unclear];
            let masses: Vec<f64> = regions.iter().map(|(_, mass)| *mass).collect();
            // A doubt carries its note (the split path refuses one without: `SplitRefusal::DoubtWithoutNote`).
            let answers = regions.iter().map(|(label, _)| HunkAnswer::certain(labels[*label]).with_note("why it is held")).collect();
            let split = split_from_answers(JudgedLane::Attempt, &masses, answers, 0.6).expect("a split of admitted labels");
            let shares = per_mille_shares(&split);
            prop_assert_eq!(shares.iter().map(|(_, share)| u32::from(*share)).sum::<u32>(), 1000);
        }
    }
}
