use super::*;
use crate::sureness::*;
use Rung::{DecisionWire, Large};
use core_gate::core_body::part_a::setting::READ;
use core_pack_api::decls::setting::{Value, ValueInForce};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Vault, models::id};

#[test]
fn the_walk_asks_a_person_from_the_threshold_the_setting_holds_and_answers_below_it() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), crate::body()));
    vault.install(&declaration());
    let mut run = |setting, readings: &[(u16, bool)]| {
        if let Some(value) = setting {
            vault.put_setting(keys::SIDE_ASK_UP_PERMILLE, Value::Int(value));
        }
        let current: ValueInForce = vault.owner(READ, &keys::SIDE_ASK_UP_PERMILLE, Place::whole_world(id("home")));
        let p = Policy { ask_up_permille: crate::walk::ask_up_permille(&current.value), ..policy() };
        for &(reading, asks) in readings {
            let mut reply = answer(DecisionWire, DecisionAnswer::Noul(true), 990);
            reply.ask_up_permille = Some(reading);
            let mut reader = script(&[DecisionWire], vec![Read::Answer(reply)]);
            let result = walk(&LIST, &noul_q(), &p, &mut reader);
            assert_eq!(
                result.abstained,
                asks.then_some(AbstainWhy::AskUp),
                "setting {setting:?}, reading {reading}"
            );
            assert_eq!(result.answer, if asks { DecisionAnswer::Abstain } else { DecisionAnswer::Noul(true) });
        }
    };
    run(None, &[(899, false), (900, true)]);
    run(Some(700), &[(699, false), (700, true)]);
    run(Some(1001), &[(1000, false)]);
}

#[test]
fn b4_judge_walk_ask_up_maps_go_ask_and_enforces_one_way_fail_closed() {
    let input =
        TypedInput { asks: ASK_UP_QUESTION, about: id("act"), context: &["work"], labels: &[LABEL_GO, LABEL_ASK] };
    let decide = |first| {
        let mut reader = script(&[DecisionWire, Large], vec![Read::Answer(first), Read::Cut { pin: None }]);
        decide_typed(&input, &default_rungs(), &policy(), &mut reader)
    };
    for (yes, chance, expected) in [
        (true, 980, Some((LABEL_GO.into(), 980))),
        (false, 30, Some((LABEL_ASK.into(), 970))),
        (false, 1001, None),
    ] {
        assert_eq!(decide(answer(DecisionWire, DecisionAnswer::Noul(yes), chance)).0, expected);
    }
    let mut first = answer(DecisionWire, DecisionAnswer::Noul(true), 980);
    first.think_more_permille = Some(policy().more_thought_permille);
    let (label, result) = decide(first);
    assert_eq!((label, result.answered), (None, None));
    assert_eq!((result.stop, result.abstained), (StopCause::Deadline, Some(AbstainWhy::Late)));
}

#[test]
fn b4_judge_walk_choice_multi_label_and_unlisted_refused() {
    let input = TypedInput {
        asks: "checkin.decide",
        about: id("choice"),
        context: &["work", "review"],
        labels: &["first", "second", "third"],
    };
    let decide = |q: &TypedInput<'_>, chosen: &str| {
        let mut reader =
            script(&[DecisionWire], vec![said(DecisionWire, DecisionAnswer::Choice(chosen.into()), 840)]);
        decide_typed(q, &default_rungs(), &default_policy(), &mut reader)
    };
    assert_eq!(decide(&input, "third").0, Some(("third".into(), 840)));
    assert_eq!(decide(&input, "other").0, None);
    assert!(decide(&TypedInput { asks: "", ..input }, "first").1.pins.is_empty());
    let long = "x".repeat(OPTION_MAX_BYTES + 1);
    for labels in [&["one"][..], &["a", " "], &["a", "a"], &["a", long.as_str()]] {
        let (label, result) = decide(&TypedInput { labels, ..input }, labels[0]);
        assert_eq!(label, None);
        assert!(result.abstained.is_some() && result.pins.is_empty());
    }
}
