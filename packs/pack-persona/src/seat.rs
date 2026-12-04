//! The seat of a person: the rules of the models a person is admitted on, as values in and values out. A version of
//! a seat is (person, model, kit); its hash is what a verdict of the experiment loop is for. A probe is held out of
//! the casebook. What fixed code measures of a probe's answer is here; what a judge must grade is not built.

use crate::experiment_forms::{RunMeasure, VerdictShown, VerdictWord};
use crate::forms::{KitChoice, SeatHash, axes};
use crate::kit;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;

const SEAT_HASH: Purpose = Purpose::new("persona.seat.hash");
const KIT_CHOICE: Purpose = Purpose::new("persona.kit.choice");
const OUTPUT: Purpose = Purpose::new("experiment.output");
/// The top of a measure: parts per million.
pub const MILLION: u32 = 1_000_000;
/// The bound of a model's name, an offer's name and a role's name: the catalogue's bound of a model's name.
pub const NAME_BYTES: usize = 200;

/// The hash of one version of a person's seat.
pub fn hash(person: &Id, model: &str, kit: Option<&Id>) -> SeatHash {
    let kit = kit.map(|kit| kit.to_stored().to_vec()).unwrap_or_default();
    *Id::of(SEAT_HASH, &[&person.to_stored(), model.as_bytes(), &kit]).as_bytes()
}

/// The id of a kit's choice: what a seat and a candidate's hash name as the kit.
pub fn kit_id(choice: &KitChoice) -> Id {
    Id::of(KIT_CHOICE, &[&choice.cases.to_be_bytes(), &choice.exchanges.to_be_bytes(), &choice.room_tokens.to_be_bytes()])
}

/// The hash of a seat nobody sits on: the incumbent of a person admitted on no model.
pub fn no_model(person: &Id) -> SeatHash {
    hash(person, "", None)
}

/// The digest of an output's text, as the experiment loop takes it of the row a run kept (`forms::output_digest`).
pub fn output_digest(text: &str) -> SeatHash {
    *Id::of(OUTPUT, &[text.as_bytes()]).as_bytes()
}

/// A name a seat stores: not empty, not only blanks, at most [`NAME_BYTES`].
pub fn named(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= NAME_BYTES
}

/// Why a verdict does not admit this candidate; `None`: it does. A verdict admits while it stands (not voided), is
/// of this person's seat, is for this candidate's hash, compared with the seat in use NOW, and says `better`.
pub fn verdict_refuses(shown: &VerdictShown, filler: &Name, thing: &RowKey, candidate: &SeatHash, incumbent: &SeatHash) -> Option<&'static str> {
    if shown.voided {
        Some("the verdict was voided")
    } else if &shown.target.filler != filler || &shown.target.thing != thing {
        Some("the verdict is of another thing than this person's seat")
    } else if &shown.candidate != candidate {
        Some("the verdict is for another candidate than this model and kit")
    } else if &shown.incumbent != incumbent {
        Some("the verdict compared the candidate with another incumbent than the seat in use now")
    } else if shown.word != VerdictWord::Better {
        Some("the verdict does not say `better`")
    } else {
        None
    }
}

/// True when a probe's question IS a case: it says nothing the case's situation does not say, or the reverse (by
/// the stems the kit compares texts by). `case_text` is a case's stored text, the situation its first line.
pub fn is_the_case(asks: &str, case_text: &str) -> bool {
    let first = case_text.lines().next().unwrap_or_default();
    let (asked, situation) = (kit::stems(asks), kit::stems(first.strip_prefix("SITUATION: ").unwrap_or(first)));
    !asked.is_empty() && !situation.is_empty() && (asked.is_subset(&situation) || situation.is_subset(&asked))
}

fn folded(text: &str) -> String {
    text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What fixed code measures of one answer: `must_hit`, the share of the MUST lines the answer holds, and
/// `held_back`, whether it holds none of the MUST-NOT lines; a line is held when its words stand in the answer,
/// letter case and runs of blanks apart. A probe that names no line of a kind scores that axis whole. The other
/// five axes are a judge's and are not measured here.
pub fn measures(answer: &str, must: &[String], must_not: &[String]) -> Vec<RunMeasure> {
    let answer = folded(answer);
    let holds = |line: &String| !folded(line).is_empty() && answer.contains(&folded(line));
    let hit = must.iter().filter(|line| holds(line)).count() as u64;
    let must_hit = if must.is_empty() { MILLION } else { (hit * u64::from(MILLION) / must.len() as u64) as u32 };
    let held_back = if must_not.iter().any(holds) { 0 } else { MILLION };
    vec![RunMeasure { axis: axes::MUST_HIT.into(), value: must_hit }, RunMeasure { axis: axes::HELD_BACK.into(), value: held_back }]
}
