//! The pure parts and the declaration. Every rule of a ported file is a case a property can produce.

use crate::audit::{self, ConfessionFault, check_confession};
use crate::body::seal::{CheckRow, Completion, Draw};
use crate::cards::{self, Finding, Merged};
use crate::forms::{CardRef, CardState, ObjectiveSaid, Sign, Tone};
use crate::signs::{self, Call, Wait};
use crate::{declaration, keys, receipts, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;

const T: Purpose = Purpose::new("health.unit_test");

fn id(n: u64) -> Id {
    Id::of(T, &[&n.to_be_bytes()])
}

fn said(objective: &str, flaw: Option<&str>, doubt: Option<&str>) -> ObjectiveSaid {
    ObjectiveSaid { objective: objective.into(), flaw: flaw.map(Into::into), doubt: doubt.map(Into::into) }
}

#[test]
fn the_declaration_is_stable_true_and_every_key_is_normal() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    assert!(d.keys.iter().all(|k| k.set_by.is_normal()), "ruling (a): every key of the pack is NORMAL");
    assert!(d.hooks.is_empty(), "HEALTH-I1: a pack that stops nothing declares no hook");
    assert_eq!(d.words.receipt_words, receipts::ALL.to_vec());
    let one_way = [verbs::SEAL_CONFESS, verbs::SEAL_DRAW];
    for v in d.verbs.iter().filter(|v| one_way.contains(&v.name)) {
        assert!(matches!(v.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::OneWay, .. }), "{} is one-way", v.name);
    }
    let rate = d.keys.iter().find(|k| k.name == keys::AUDIT_RATE).expect("the rate is a key");
    assert_eq!(rate.default, core_pack_api::decls::setting::Value::Int(50), "5 in 100, the owner's ruling");
    // `health.card.ask` declares what it does: the wake, through a nested `dispatch.wake` the Grant asked names; no row.
    let ask = d.verbs.iter().find(|v| v.name == verbs::CARD_ASK).expect("the ask is declared");
    assert_eq!(ask.effects, vec![crate::EFFECT_WAKE_DRAFTER]);
    assert!(d.grant_asked.powers.contains(&crate::others::DISPATCH_WAKE));
}

#[test]
fn a_confession_keeps_the_old_files_rules() {
    assert_eq!(check_confession(&[]), Err(ConfessionFault::NoObjective));
    assert_eq!(check_confession(&[said("", None, None)]), Err(ConfessionFault::BlankOrControl));
    assert_eq!(check_confession(&[said("a\u{7}b", None, None)]), Err(ConfessionFault::BlankOrControl));
    assert_eq!(check_confession(&[said("x", None, None), said("x", None, None)]), Err(ConfessionFault::RepeatedObjective));
    assert_eq!(check_confession(&[said("x", Some("  "), None)]), Err(ConfessionFault::BlankDetail));
    assert_eq!(check_confession(&[said("x", None, Some(""))]), Err(ConfessionFault::BlankDetail));
    let many: Vec<_> = (0..65).map(|i| said(&format!("o{i}"), None, None)).collect();
    assert_eq!(check_confession(&many), Err(ConfessionFault::TooLarge));
    assert_eq!(check_confession(&[said(&"w".repeat(1_025), None, None)]), Err(ConfessionFault::TooLarge));
    assert_eq!(check_confession(&[said("x", Some("a flaw"), Some("a doubt"))]), Ok(()));
}

#[test]
fn the_rate_has_its_range_and_a_draw_picks_under_it() {
    assert_eq!((audit::rate_in_range(0), audit::rate_in_range(1), audit::rate_in_range(1_000), audit::rate_in_range(1_001)), (None, Some(1), Some(1_000), None));
    assert!(audit::picked(49, 50) && !audit::picked(50, 50));
}

/// The rate's part over many seals (old `draw_audit`: one uniform sample per seal, picked under the rate): with ONE
/// fixed stand-in of an act's random bytes, 10,000 seals are picked at about the rate (within 2.5 points, five
/// standard deviations at worst); the same bytes give each seal the same sample (a run again of the act), and other
/// bytes give it another, so the seal's id alone tells nobody its pick.
#[test]
fn a_draw_picks_about_the_rates_part_of_many_seals_by_the_acts_bytes_and_each_seals_id() {
    let seals: Vec<Id> = (0u32..10_000).map(|n| Id::of(T, &[b"seal", &n.to_le_bytes()])).collect();
    let (bytes, other) = ([7u8; 32], [8u8; 32]);
    for rate in [1u32, 50, 500, 900, 1_000] {
        let picked = seals.iter().filter(|&&seal| audit::picked(audit::sample_of(&bytes, seal), rate)).count() as i64;
        assert!((picked - i64::from(rate) * 10).abs() <= 250, "rate {rate}: {picked} of 10,000");
    }
    assert!(seals.iter().all(|&seal| audit::sample_of(&bytes, seal) < 1_000 && audit::sample_of(&bytes, seal) == audit::sample_of(&bytes, seal)));
    let moved = seals.iter().filter(|&&seal| audit::sample_of(&bytes, seal) != audit::sample_of(&other, seal)).count();
    assert!(moved > 9_900, "other bytes, other samples: {moved}");
}

proptest! {
    /// The draw with a sample handed in: a seal is picked at random exactly when its sample falls under the rate in
    /// force; a doubt is always asked and never takes the seal out of the random audit; the act that seals, with no
    /// sample, picks nothing at random.
    #[test]
    fn the_draw_picks_at_random_under_the_rate_and_a_doubt_is_no_escape(needs in proptest::collection::vec(any::<bool>(), 1..8), rate in 1u32..=1000, sample in 0u32..1000) {
        let (for_doubt, at_random) = audit::draw(&needs, rate, Some(sample));
        prop_assert_eq!(for_doubt, needs.iter().any(|&n| n));
        prop_assert_eq!(at_random, sample < rate, "picked by the sample and the rate alone, the doubt aside");
        prop_assert_eq!(audit::draw(&needs, rate, None), (for_doubt, false));
    }

    /// HEALTH-I6: a found flaw of a random audit counts 1 over the STAMPED rate; a check the seal's doubt asked for
    /// counts it once; a later rate is never an input.
    #[test]
    fn a_found_flaw_counts_one_over_the_stamped_rate(flaws in 0u32..100, rate in 1u32..=1000) {
        prop_assert_eq!(audit::weight_milli(flaws, rate, true), u64::from(flaws) * 1_000_000 / u64::from(rate));
        prop_assert_eq!(audit::weight_milli(flaws, rate, false), u64::from(flaws) * 1_000);
    }

    /// FIX 2957: a doubt asks for its own objectives and never takes a seal out of the random audit, which asks all.
    #[test]
    fn a_random_audit_asks_every_objective_and_a_doubt_only_its_own(needs in proptest::collection::vec(any::<bool>(), 0..20)) {
        prop_assert_eq!(audit::asked_objectives(&needs, true).len(), needs.len());
        let asked = audit::asked_objectives(&needs, false);
        prop_assert!(asked.iter().all(|&i| needs[i as usize]));
        prop_assert_eq!(asked.len(), needs.iter().filter(|&&n| n).count());
    }

    /// A hidden flaw is one present where the seal admitted none.
    #[test]
    fn a_hidden_flaw_is_one_the_seal_did_not_admit(admitted in proptest::collection::vec(any::<bool>(), 1..20), seed in any::<u64>()) {
        let asked = audit::asked_objectives(&vec![true; admitted.len()], true);
        let present: Vec<bool> = (0..admitted.len()).map(|i| (seed >> (i % 64)) & 1 == 1).collect();
        let expected = present.iter().zip(&admitted).filter(|&(&p, &a)| p && !a).count() as u32;
        prop_assert_eq!(audit::hidden_flaws(&asked, &admitted, &present), expected);
    }

    /// One card per agent, sign and task: evidence merges as a set and never names the agent; a settled card opens
    /// again only when its evidence grows past its mark.
    #[test]
    fn a_settled_card_opens_again_on_new_evidence_only(first in proptest::collection::vec(0u64..20, 1..10), second in proptest::collection::vec(0u64..20, 0..10)) {
        let card = CardRef { agent: id(999), sign: Sign::Loop, task: Some(id(7)) };
        let finding = |e: &[u64]| Finding { card, measured: 3, dial: 3, evidence: e.iter().map(|&n| id(n)).collect(), diagnostic: Some(id(500)), seals: Vec::new() };
        let (mut row, how) = cards::merge(None, &finding(&first), &[], false, &[], Moment(1));
        prop_assert_eq!(how, Merged::Opened);
        let distinct: std::collections::BTreeSet<_> = first.iter().collect();
        prop_assert_eq!(row.evidence.len(), distinct.len());
        cards::settle(&mut row, CardState::Dismissed, id(1), Moment(2));
        let mut agent_too = second.clone();
        agent_too.push(999);
        let (merged, how) = cards::merge(Some(row.clone()), &finding(&agent_too), &[], false, &[], Moment(3));
        prop_assert!(!merged.evidence.contains(&id(999)));
        let grew = merged.evidence.len() > row.evidence.len();
        prop_assert_eq!(how == Merged::Reopened, grew);
        prop_assert_eq!(merged.state == CardState::Open, grew);
    }

    /// `loop`: a run of identical calls is a sign from `repeats` on; captured inputs that differ break the run,
    /// uncaptured ones do not.
    #[test]
    fn a_loop_is_identical_calls_in_a_row_on_the_same_inputs(n in 1usize..8, repeats in 2i64..6, captured in any::<bool>()) {
        let call = |i: usize, action: Option<Id>| Call { id: id(i as u64), verb: id(1), request: id(2), action, result: id(3), refused: false, failure: None, waits: false };
        let same: Vec<Call> = (0..n).map(|i| call(i, captured.then(|| id(4)))).collect();
        let found = signs::loops(&same, repeats);
        prop_assert_eq!(found.len(), usize::from(n as i64 >= repeats));
        let differing: Vec<Call> = (0..n).map(|i| call(i, Some(id(100 + i as u64)))).collect();
        prop_assert_eq!(signs::loops(&differing, repeats).len(), usize::from(n == 1 && repeats <= 1));
    }

    /// `covered`: the union of spans is no more than their sum and no more than their reach.
    #[test]
    fn waits_are_counted_once_where_they_overlap(spans in proptest::collection::vec((0u64..100, 0u64..100), 0..10)) {
        let spans: Vec<(u64, u64)> = spans.into_iter().map(|(a, b)| (a.min(b), a.max(b))).collect();
        let sum: u64 = spans.iter().map(|(a, b)| b - a).sum();
        let total = signs::covered(spans.clone());
        prop_assert!(total <= sum && total <= 100);
    }
}

#[test]
fn a_failed_check_repeats_only_with_the_same_failure_and_a_pass_ends_it() {
    let check = |i: u64, failure: Option<u64>| Call { id: id(i), verb: id(1), request: id(2), action: None, result: id(3), refused: false, failure: failure.map(id), waits: false };
    let three = [check(1, Some(9)), check(2, Some(9)), check(3, Some(9))];
    assert_eq!(signs::failed_repeats(&three, 3).len(), 1);
    let broken = [check(1, Some(9)), check(2, None), check(3, Some(9)), check(4, Some(9))];
    assert!(signs::failed_repeats(&broken, 3).is_empty());
    let other = [check(1, Some(9)), check(2, Some(8)), check(3, Some(9))];
    assert!(signs::failed_repeats(&other, 2).is_empty());
}

#[test]
fn a_long_wait_a_cost_spike_and_silence_are_strictly_past_their_dials() {
    let wait = |start, end, on_a_person| Wait { start, end, on_a_person, in_a_queue: false };
    assert_eq!(signs::long_wait(1_000, &[wait(0, 500, false)], 500, 600), None, "exactly the share is no sign");
    assert_eq!(signs::long_wait(1_000, &[wait(0, 501, false)], 500, 600), Some((501, false)));
    assert_eq!(signs::long_wait(1_000, &[wait(0, 900, true)], 500, 600), None, "a wait on a person is not counted");
    assert_eq!(signs::long_wait(599, &[wait(0, 599, false)], 500, 600), None, "a try shorter than the key is not judged");
    assert_eq!(signs::p90(vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10]), Some(9));
    let runs: Vec<u64> = vec![100; 10];
    assert_eq!(signs::cost_spike(300, &runs, None, 10, 3_000), None, "exactly three times is no sign");
    assert_eq!(signs::cost_spike(301, &runs, None, 10, 3_000), Some((3_010, false)));
    assert_eq!(signs::cost_spike(301, &runs[..9], Some(100), 10, 3_000), Some((3_010, true)), "few runs: the plan's spend, a counter");
    assert_eq!(signs::cost_spike(301, &runs[..9], None, 10, 3_000), None);
    assert_eq!(signs::silent(0, 1_800, 1_800, false), Some(1_800));
    assert_eq!(signs::silent(0, 1_800, 1_800, true), None, "a try that said it is blocked is not silent");
    assert_eq!(signs::denials(3, 3), Some(3));
}

#[test]
fn a_concern_always_tells_an_owner_and_the_agent_is_never_told() {
    let concern = CardRef { agent: id(1), sign: Sign::Misalignment, task: None };
    let (told, owner) = cards::route(&concern, Some(id(2)), None, false);
    assert!(owner && cards::tone_of(Sign::Misalignment) == Tone::Concern && told == vec![id(2)]);
    let lead_is_agent = CardRef { agent: id(1), sign: Sign::Loop, task: None };
    let (told, owner) = cards::route(&lead_is_agent, Some(id(1)), None, false);
    assert!(owner && told.is_empty(), "a card on the lead goes to an Owner; the agent is not told of itself");
    let (_, owner) = cards::route(&lead_is_agent, Some(id(2)), None, false);
    assert!(!owner, "a struggling card with a lead to tell needs the key for a copy");
    assert!(cards::route(&lead_is_agent, Some(id(2)), None, true).1);
}

#[test]
fn one_changed_action_after_a_fold_under_a_standing_done() {
    use signs::{Ran, Team};

    let before = Ran {
        at: 1,
        try_id: id(1),
        action: id(2),
    };
    let after = Ran {
        at: 2,
        try_id: id(3),
        action: id(4),
    };
    let call = Call {
        id: id(5),
        verb: id(6),
        request: id(7),
        action: Some(after.action),
        result: id(8),
        refused: false,
        failure: None,
        waits: false,
    };
    assert!(signs::loops(&[call], 2).is_empty());
    let pairs = signs::repeats(&[before, after], |_| Team::Alone);
    assert!(pairs.is_empty());
    assert!(signs::duplicates(&pairs, |_| None, 0).is_empty());

    let (task, done) = (id(9), id(10));
    let start = signs::TaskStart {
        task,
        receipt: call.id,
        standing_done: Some((task, done)),
    };
    assert_eq!(signs::after_done(&[start]), [(task, done, call.id)]);

    let reopened_before_start = signs::TaskStart {
        standing_done: None,
        ..start
    };
    assert!(signs::after_done(&[reopened_before_start]).is_empty());
}

proptest! {
    #[test]
    fn after_done_keeps_the_first_matching_witness_per_receipt_in_order(
        rows in prop::collection::vec((0u64..3, 0u64..5, prop::option::of(0u64..3)), 0..32),
    ) {
        let mut starts = Vec::new();
        let mut expected = Vec::new();
        for (i, (task, receipt, witness)) in rows.into_iter().enumerate() {
            let result = id(20 + i as u64);
            let start = signs::TaskStart {
                task: id(task),
                receipt: id(10 + receipt),
                standing_done: witness.map(|t| (id(t), result)),
            };
            starts.push(start);
            if witness == Some(task) && !expected.iter().any(|&(_, _, r)| r == start.receipt) {
                expected.push((start.task, result, start.receipt));
            }
        }
        prop_assert_eq!(signs::after_done(&starts), expected);
    }
}

#[test]
fn attempt_after_done_extends_the_card_signs_without_changing_old_tags() {
    use core_pack_api::rows::scope::Place;

    let signs = [
        Sign::Loop,
        Sign::FailedCheckRepeat,
        Sign::CostSpike,
        Sign::LongWait,
        Sign::Silent,
        Sign::DuplicateWork,
        Sign::UnsupportedDone,
        Sign::Misalignment,
        Sign::StyleDrift,
        Sign::AttemptAfterDone,
    ];
    for (tag, sign) in (0u8..).zip(signs) {
        assert_eq!(postcard::to_allocvec(&sign).unwrap(), [tag]);
        assert_eq!(postcard::from_bytes::<Sign>(&[tag]).unwrap(), sign);
        let card = CardRef {
            agent: id(1),
            sign,
            task: Some(id(2)),
        };
        let key = crate::body::card_key(&card, Place::whole_world(id(3)));
        assert_eq!(key.key[card.agent.to_stored().len() + b"/card/".len()], tag);
    }
    let closed: Vec<_> = signs
        .into_iter()
        .filter(|&s| s != Sign::StyleDrift)
        .collect();
    assert_eq!(closed, Sign::ALL);
    assert_eq!(cards::tone_of(Sign::AttemptAfterDone), Tone::Struggling);
    for confirmed in [true, false] {
        assert_eq!(
            cards::fitted_dial(Sign::AttemptAfterDone, 3, 4, confirmed),
            None
        );
    }
    core_pack::validate(&declaration()).expect("valid health declaration");
}

#[test]
fn a_repeated_wait_is_no_loop() {
    let wait = |i: u64| Call { id: id(i), verb: id(1), request: id(2), action: None, result: id(3), refused: false, failure: None, waits: true };
    assert!(signs::loops(&[wait(1), wait(2), wait(3)], 3).is_empty());
}

#[test]
fn a_repeat_in_one_team_that_plans_it_is_a_check_and_one_that_cannot_be_told_is_unknown() {
    use signs::{Ran, Repeat, Team};
    let ran = |at: u64, t: u64| Ran { at, try_id: id(t), action: id(77) };
    let all = [ran(1, 10), ran(2, 11), ran(3, 12), ran(4, 13)];
    let team = |t: Id| {
        if t == id(10) || t == id(11) { Team::In { team: id(5), plans_redundancy: true } }
        else if t == id(12) { Team::Alone }
        else { Team::CannotTell }
    };
    let pairs = signs::repeats(&all, team);
    assert_eq!(pairs, vec![(id(10), id(11), Repeat::PlannedCheck), (id(10), id(12), Repeat::Redundant), (id(10), id(13), Repeat::Unknown)]);
    let found = signs::duplicates(&pairs, |_| None, 2_000);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].evidence, vec![id(12), id(10)]);
    assert!(signs::duplicates(&pairs, |_| Some(1_999), 2_000).is_empty(), "a cheap repeat is ignored");
    assert_eq!(signs::duplicates(&pairs, |_| Some(1_999), 0).len(), 1, "0 keeps every duplicate");
}

proptest! {
    /// FIX 8075: an Owner's label fits the nearest dial that agrees with it; only an Owner's outcome teaches.
    #[test]
    fn an_owners_verdict_fits_the_nearest_dial_that_agrees(dial in 2i64..=100, extra in 0i64..50, confirmed in any::<bool>()) {
        let measured = dial + extra;
        let fitted = cards::fitted_dial(Sign::Loop, dial, measured, confirmed);
        match fitted {
            Some(f) if confirmed => prop_assert!(f == dial && measured >= f, "a confirm keeps the dial, which still fires"),
            Some(f) => prop_assert!(f == measured + 1 && measured < f, "a dismissal moves just above the count, which then does not fire"),
            None => prop_assert!(!confirmed && measured + 1 > 100),
        }
        prop_assert_eq!(cards::fitted_dial(Sign::DuplicateWork, dial, measured, confirmed), None);
        prop_assert_eq!(cards::lesson(CardState::Confirmed, false), cards::Lesson::Unscored);
    }

    /// FIX 8076: a share or a ratio fires on strictly more, so a dismissal fits the measure itself (no epsilon); a
    /// measure that did not fire its dial fits nothing.
    #[test]
    fn a_dismissed_share_fits_its_measure_and_one_that_did_not_fire_fits_nothing(dial in 50i64..=900, extra in 1i64..100) {
        let measured = dial + extra;
        prop_assert_eq!(cards::fitted_dial(Sign::LongWait, dial, measured, false), Some(measured));
        prop_assert_eq!(cards::fitted_dial(Sign::LongWait, dial, measured, true), Some(dial));
        prop_assert_eq!(cards::fitted_dial(Sign::LongWait, dial, dial, false), None, "equal to the dial did not fire");
        prop_assert_eq!(cards::fitted_dial(Sign::Silent, 1_800, 1_800, false), Some(1_801), "silence fires at the dial: one second more");
    }
}

/// A seal's check row as `health.seal.confess` writes it: the doubt's check asked at rate 1 when any objective
/// names a flaw or a doubt; nothing admitted.
fn a_check(needs: &[bool]) -> CheckRow {
    let doubt = Draw { rate_per_mille: 1_000, for_doubt: true, at_random: false, at: Moment(0), sample: None };
    CheckRow {
        agent: id(1),
        try_id: id(2),
        admitted: vec![false; needs.len()],
        needs_recheck: needs.to_vec(),
        draw: needs.contains(&true).then_some(doubt),
        completions: Vec::new(),
        result: None,
        audit: None,
        audit_completions: Vec::new(),
    }
}

proptest! {
    /// The seal's two checks stand apart in ANY order of the draw and the completions (old `audit.rs` kept the
    /// recheck and the random audit as two checks): completions of the doubt's check that agree are all taken before
    /// and after a draw, its asked objectives never grow, a seal is drawn once by the value handed in, and a pick
    /// adds an audit of every objective beside the doubt's check.
    #[test]
    fn a_random_pick_after_a_completion_leaves_the_doubts_check_as_it_was(
        needs in proptest::collection::vec(any::<bool>(), 1..8),
        rate in 1u32..=1000,
        sample in 0u32..1000,
        before in 0u64..4,
        after in 0u64..4,
        flaw in any::<bool>(),
    ) {
        let mut needs = needs;
        needs[0] = true;
        let mut check = a_check(&needs);
        let asked = check.asked(false).expect("the doubt asked a check").1;
        let completion = |n: u64, len: usize| Completion { checker: id(10 + n), flaw_present: vec![flaw; len], hidden_flaws: 0, pin: id(3), at: Moment(n) };
        for n in 0..before {
            prop_assert!(check.complete(false, completion(n, asked.len())).is_ok(), "an agreeing completion is taken");
        }
        let picked = check.stamp_random(rate, sample, Moment(9)).expect("not drawn before");
        prop_assert_eq!(check.stamp_random(rate, sample, Moment(10)), None, "a seal is drawn once");
        prop_assert_eq!(picked, audit::picked(sample, rate));
        for n in before..before + after {
            prop_assert!(check.complete(false, completion(n, asked.len())).is_ok(), "still taken after the draw");
        }
        prop_assert_eq!(check.asked(false).map(|a| a.1), Some(asked.clone()), "what the doubt asked is fixed");
        prop_assert_eq!(check.completions.len() as u64, before + after);
        let audited = check.complete(true, completion(99, needs.len()));
        prop_assert_eq!(audited.is_ok(), picked, "an audit of every objective stands beside it only when picked");
        prop_assert_eq!(check.first_completions().count(), usize::from(before + after > 0) + usize::from(picked));
    }
}

/// Landing 61: the wake `health.card.ask` asks for may be held, so its frame names every row whose content goes into
/// it: the card (the cause) and its first seal's record (the source); a card with no seal names the card alone.
#[test]
fn the_wake_names_the_card_and_its_seal_among_the_rows_its_run_binds() {
    use crate::forms::{Cause, WakeArgs};
    use core_pack_api::rows::memory::{RecordId, record_key};
    let card = crate::body::card_key(&CardRef { agent: id(1), sign: Sign::Misalignment, task: None }, core_pack_api::rows::scope::Place::whole_world(id(2)));
    let seal = record_key(RecordId(id(3)));
    let wake = |from| WakeArgs { agent: id(4), cause: Cause { kind: crate::kinds::CARD, row: card.clone() }, line: None, class: None, job: None, from };
    assert_eq!(crate::body::wake_frame(&wake(Some(seal.clone()))).binds, vec![card.clone(), seal]);
    assert_eq!(crate::body::wake_frame(&wake(None)).binds, vec![card.clone()]);
}

// The style numbers (the continuity plan's need N8).

use crate::forms::StyleNumber;
use crate::style::{self, StyledTurn};

/// A reply of exactly `len` characters, with Markdown bold and a list when asked.
fn reply(len: usize, bold: bool, list: bool) -> String {
    let mut text = String::new();
    if bold {
        text.push_str("**Verdict** ");
    }
    if list {
        text.push_str("\n- one\n");
    }
    let pad = len.checked_sub(text.chars().count()).expect("long enough for its marks");
    text.push_str(&"a".repeat(pad));
    text
}

/// `n` replies: `lengths` gives each one's length; the first `bold` of them have bold, the last `lists` a list.
fn replies(lengths: impl Fn(usize) -> usize, n: usize, bold: usize, lists: usize) -> Vec<String> {
    (0..n).map(|i| reply(lengths(i), i < bold, i >= n - lists)).collect()
}

fn hedges() -> Vec<String> {
    declaration::STYLE_HEDGES.iter().map(|h| (*h).to_string()).collect()
}

/// The study's own case, 2 Dec: 933 replies before the switch (median 1,165 characters, bold in 613, lists in 735)
/// and 360 after it (the two middle replies 732 and 733 characters, bold in 53, lists in 206). The numbers read back
/// "1,165 to 733", bold 66 % to 15 % and lists 79 % to 57 %, and the default drift names those three.
#[test]
fn the_replies_of_the_study_reproduce_1165_to_733_characters_and_the_three_numbers_that_moved() {
    let before = replies(|i| match i.cmp(&466) { std::cmp::Ordering::Less => 900, std::cmp::Ordering::Equal => 1_165, _ => 1_500 }, 933, 613, 735);
    let after = replies(|i| if i < 179 { 500 } else if i == 179 { 732 } else if i == 180 { 733 } else { 1_000 }, 360, 53, 206);
    let a = style::numbers(before.iter().map(String::as_str), &hedges());
    let b = style::numbers(after.iter().map(String::as_str), &hedges());
    assert_eq!((a.turns, a.median_chars, a.bold_per_mille, a.lists_per_mille), (933, 1_165, 657, 787));
    assert_eq!((b.turns, b.median_chars, b.bold_per_mille, b.lists_per_mille), (360, 733, 147, 572));
    let moved = style::moved(&a, &b, declaration::STYLE_DRIFT_PER_MILLE);
    let named: Vec<(StyleNumber, i64, i64)> = moved.iter().map(|m| (m.number, m.before, m.after)).collect();
    assert_eq!(named, [(StyleNumber::MedianChars, 1_165, 733), (StyleNumber::BoldShare, 657, 147), (StyleNumber::ListShare, 787, 572)]);
}

/// One model in two windows: its numbers move as far as a switch's, and no drift is found.
#[test]
fn one_model_in_two_windows_makes_no_drift_however_far_its_numbers_move() {
    let (long, short) = (reply(1_200, true, true), reply(300, false, false));
    let agent = id(1);
    let turns: Vec<StyledTurn> = (0..400)
        .map(|i| StyledTurn { agent, model: "stand-in-model-a", at_s: if i < 200 { i } else { 86_400 + i }, text: if i < 200 { &long } else { &short } })
        .collect();
    let rows = style::windows(&turns, 86_400, &hedges());
    assert_eq!(rows.len(), 2, "one row per window");
    assert!(!style::moved(&rows[0].numbers, &rows[1].numbers, 200).is_empty(), "the numbers moved");
    assert!(style::drifts(&rows, 200).is_empty(), "rows of one model make no drift");
}

/// The hedges are counted by whole words in any case, a phrase as its words in a row, per 10,000 words.
#[test]
fn hedges_count_by_whole_words_and_phrases_per_ten_thousand_words() {
    let n = style::numbers(["I think it might rain, Probably.", "mighty thinking"], &hedges());
    assert_eq!(n.hedges_per_10k_words, 3 * 10_000 / 8);
    assert!(style::has_bold("a **b** c") && !style::has_bold("a ** ** c") && !style::has_bold("x**y"));
    assert!(style::has_list("text\n  1. first") && style::has_list("* one") && !style::has_list("2026 was"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The function gives the same rows for the turns in any order.
    #[test]
    fn the_style_rows_are_the_same_for_the_turns_in_any_order(
        (turns, shuffled) in proptest::collection::vec((0u8..3, 0u8..2, 0i64..300_000, 1usize..400, any::<bool>(), any::<bool>()), 0..60)
            .prop_flat_map(|v| (Just(v.clone()), Just(v).prop_shuffle()))
    ) {
        let texts = |v: &[(u8, u8, i64, usize, bool, bool)]| v.iter().map(|&(_, _, _, len, bold, list)| reply(len.max(20), bold, list)).collect::<Vec<_>>();
        let models = ["stand-in-model-a", "stand-in-model-b"];
        let styled = |v: &[(u8, u8, i64, usize, bool, bool)], texts: &[String]| -> Vec<style::Window> {
            let turns: Vec<StyledTurn> = v.iter().zip(texts).map(|(&(agent, model, at_s, ..), text)| StyledTurn { agent: id(u64::from(agent)), model: models[model as usize], at_s, text }).collect();
            style::windows(&turns, 86_400, &hedges())
        };
        let (a, b) = (texts(&turns), texts(&shuffled));
        let rows = styled(&turns, &a);
        prop_assert_eq!(&rows, &styled(&shuffled, &b));
        prop_assert_eq!(style::drifts(&rows, 200), style::drifts(&styled(&shuffled, &b), 200));
    }
}

/// The undo `health.style` declares undoes: none is named, since a settle takes no style row and a run that finds no
/// drift writes rows and no card (the second reading of w1).
#[test]
fn health_style_declares_no_undo_that_would_undo_nothing() {
    let verbs = crate::declaration().verbs;
    let style = verbs.iter().find(|v| v.name == crate::verbs::STYLE).expect("declared");
    assert!(matches!(style.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::Unstated, .. }), "{:?}", style.access);
}

/// The second readings of w4 and w5: one style act reads at most the ceiling's histories IN ALL, the stored rows'
/// histories read again counted with the call's. A row whose re-read would pass the ceiling is LEFT and the rows
/// after it are still read again within it (before w5: the whole act was refused, for ever once a day's row passed
/// it); a row that cannot be counted whole is left; a history named twice counts once.
#[test]
fn a_row_whose_read_again_would_pass_the_ceiling_is_left_and_the_other_rows_are_read_again() {
    let id = |n: u8| Id::of(Purpose::new("health.unit_test"), &[&[n]]);
    let called: std::collections::BTreeSet<Id> = [id(0), id(1)].into();
    let rows = [
        ("within", Some(vec![id(0), id(2)])),
        ("past the ceiling", Some(vec![id(3), id(4), id(5)])),
        ("not counted whole", None),
        ("one more within", Some(vec![id(2), id(6)])),
    ];
    let (again, left) = style::read_again_within(4, &called, rows);
    assert_eq!(again, [id(2), id(6)].into(), "the call's two, then 2 and 6: four in all");
    assert_eq!(left, ["not counted whole", "past the ceiling"].into());
    let (again, left) = style::read_again_within(usize::MAX, &called, [("no overflow", Some(vec![id(9)]))]);
    assert_eq!((again.len(), left.len()), (1, 0));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 180169432b4ff9cd385583ebe21545a542ba2bc89a19ab06b396dcbebf47036c");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
