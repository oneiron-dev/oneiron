use crate::set_up::*;
use core_pack_api::base::fingerprint::Id;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};
use pack_tasks::forms::{AnswerArgs, Answered, ListArgs, Role, TasksSeen};

fn asks_and_picks(bed: &mut Bed) -> (usize, usize) {
    let args = ListArgs { role: Some(Role::Ask), ..ListArgs::default() };
    let listed: TasksSeen = bed.vault.owner(pack_tasks::verbs::LIST, &args, home());
    (listed.tasks.len(), bed.rows_in(&kinds::PICK))
}

fn slower_and_better(min_families: i64, expected: VerdictWord) -> (Bed, VerdictRef, Option<Id>) {
    let mut bed = bed();
    few_families_suffice(&mut bed, min_families);
    let campaign = bed.open_with_speed();
    let candidate = bed.fork(campaign, INCUMBENT, "slower and better");
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (held_out, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    let every_case = [shown_cases, sealed_cases].concat();
    bed.teaches(INCUMBENT, &every_case, false, Some(800_000));
    bed.teaches(candidate.hash, &every_case, true, Some(600_000));
    bed.measured_and_ready(candidate, development);
    let serving = ScoreArgs { candidate, cohort: held_out };
    let confirmed = expose_and_confirm(&mut bed.vault, serving);
    assert_eq!(confirmed.word, expected);
    bed.vault.tick_after(HOUR_MS);
    let asked = bed.verdicts(candidate)[0].asked;
    let verdict = VerdictRef { campaign, verdict: confirmed.verdict };
    (bed, verdict, asked)
}

#[test]
fn a_tradeoff_below_the_family_floor_stays_unknown_and_asks_nobody() {
    let (mut bed, _, asked) = slower_and_better(3, VerdictWord::Unknown);
    assert_eq!(asked, None);
    assert_eq!(asks_and_picks(&mut bed), (0, 0));
}

fn answer(bed: &mut Bed, ask: Id, option: &str, text: Option<&str>) {
    let args = AnswerArgs { ask, option: option.into(), evidence: vec![], text: text.map(str::to_owned) };
    let answered: Answered = bed.vault.owner(pack_tasks::verbs::ANSWER, &args, home());
    assert!(answered.counted);
    bed.vault.tick_after(HOUR_MS);
}

#[test]
fn one_tick_after_the_ask_of_a_tradeoff_was_settled_the_pick_stands_with_no_callers_hand() {
    let (mut bed, _, asked) = slower_and_better(2, VerdictWord::Tradeoff);
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(asks_and_picks(&mut bed), (1, 0));
    answer(&mut bed, asked.unwrap(), "incumbent", None);
    assert_eq!(asks_and_picks(&mut bed), (1, 1));
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(asks_and_picks(&mut bed), (1, 1));
}

#[test]
fn a_tradeoff_answered_in_own_words_needs_a_pick() {
    let (mut bed, tradeoff, asked) = slower_and_better(2, VerdictWord::Tradeoff);
    answer(&mut bed, asked.unwrap(), "", Some("Neither yet: first show me the slowest case."));
    assert_eq!(asks_and_picks(&mut bed), (1, 0));
    let settled: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &tradeoff, home());
    assert_eq!(settled, TradeoffSettled::NeedsAPick);
}
