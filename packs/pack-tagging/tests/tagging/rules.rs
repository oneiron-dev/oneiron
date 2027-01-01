use crate::conversation::Turn;
use crate::gate::{SPANS, WORDS, armed, held, home, pay_words, read, stored_in, turn, vault};
use crate::standins::{ANSWER, CALLS};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::TurnId;
use core_pack_api::rows::memory::{RecordBody, WriterClass};
use pack_tagging::forms::{Freshness, Outcome, Reading, TurnOutput, observation_key};
use pack_tagging::{keys, kinds, verbs, words};
use proofs_host::refused;

#[test]
fn tag_turn_by_human_stamps_human_writer_class() {
    let mut v = vault();
    let agent = v.let_in_agent("Scribe", Some(home()));
    v.name_agent(agent.person);
    let calls = [
        (turn(&mut v, "t1", WORDS), None, WriterClass::Human),
        (
            turn(&mut v, "t2", WORDS),
            Some(agent.key),
            WriterClass::Agent,
        ),
    ];
    v.tick_after(1_000);
    for (turn, who, _) in &calls {
        let saved: TurnOutput = v.done_by(*who, verbs::TURN, &held(turn, SPANS), home());
        assert_eq!(saved.outcome, Outcome::Saved);
    }
    let rows = v.stored_rows();
    for (turn, _, class) in calls {
        let key = observation_key(&turn, 0);
        let (_, row) = rows.iter().find(|(k, _)| *k == key).unwrap();
        assert_eq!(row.read::<RecordBody>().unwrap().writer.class, class);
    }
}

#[test]
fn a_second_reading_whose_answer_is_refused_stays_owed_and_the_next_tag_remark_arms_it_again_and_the_second_readings_observation_stands()
 {
    let mut v = vault();
    v.put_setting(keys::AGAIN_AFTER, Value::Int(1));
    let first = turn(&mut v, "t1", WORDS);
    v.ticks(8);
    v.put_setting(ANSWER, Value::Text("not the tag slot's form".into()));
    // The empty follow-up triggers a second reading without a request of its own.
    let next = Turn {
        follows: Some(TurnId(pack_talk::kept_forms::own_id(&first.key).unwrap())),
        ..Turn::new("t2", "")
    };
    next.post(&mut v, None, home());
    let (receipts, refusals) = v.ticks_and_refusals(8);
    assert_eq!(pay_words(&receipts), [words::READING_REFUSED]);
    assert!(refusals.is_empty());
    assert_eq!(armed(&mut v, home()), [(first.clone(), Reading::Second)]);
    let current = |v: &mut proofs_host::Vault| {
        let seen = read(v, &first).turns.remove(0);
        assert_eq!(seen.state, Freshness::Current);
        seen.observation.envelope.reading
    };
    assert_eq!(current(&mut v), Reading::First);
    assert_eq!(stored_in(&mut v, CALLS), 2);
    v.put_setting(ANSWER, Value::Text(SPANS.into()));
    v.machine.later(400_000);
    let (receipts, refusals) = v.ticks_and_refusals(4);
    assert!(receipts.iter().all(|r| r.verb != verbs::PAY) && refusals.is_empty());
    v.tick_after(86_400_000);
    v.ticks(8);
    assert_eq!(current(&mut v), Reading::Second);
    assert_eq!(stored_in(&mut v, CALLS), 3);
    assert_eq!(stored_in(&mut v, kinds::ARMED), 0);
}

#[test]
fn only_a_configured_label_limit_refuses_a_long_label() {
    let mut v = vault();
    let label = format!(r#""label":"{}""#, "p".repeat(100));
    let tags = SPANS.replacen(r#""label":"place""#, &label, 1);
    let first = turn(&mut v, "t1", WORDS);
    v.tick_after(1_000);
    let landed: TurnOutput = v.owner(verbs::TURN, &held(&first, &tags), home());
    assert_eq!((landed.outcome, landed.mentions), (Outcome::Saved, 3));
    v.put_setting(keys::LABEL_MAX_BYTES, Value::Int(64));
    let second = turn(&mut v, "t2", WORDS);
    v.tick_after(1_000);
    let denial = refused(v.owner_answer(verbs::TURN, &held(&second, &tags), home()));
    assert_eq!(denial.word, words::OUTPUT_REFUSED);
    assert!(
        denial.why.contains("tag.label.max_bytes = 64"),
        "{}",
        denial.why
    );
    assert!(read(&mut v, &second).turns.is_empty());
}
