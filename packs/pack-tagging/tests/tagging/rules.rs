//! The rules beside the gate's sentences, each through the base host: what `tag.remark` leaves alone, a firing
//! whose row is gone, a turn with nothing to read, the old refusals of held tags, the old fix 11314.

use crate::gate::{SPANS, WORDS, armed, home, pay_words, read, set, stored_in, turn, vault};
use crate::standins::tagger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_tagging::forms::{Freshness, HeldTags, Outcome, Reading, TurnArgs, TurnOutput};
use pack_tagging::{keys, kinds, verbs, words};
use proofs_host::refused;

/// An answer of the tagger that does not read as the tag slot's answer.
const NOT_THE_FORM: &str = "not the tag slot's form";

fn held(turn: &RowKey, model: &str) -> TurnArgs {
    TurnArgs { turn: turn.clone(), held: Some(HeldTags { model: model.into(), answer: SPANS.into(), sent: None }) }
}

#[test]
fn tag_turn_by_human_stamps_human_writer_class() {
    use core_pack_api::rows::memory::{RecordBody, WriterClass};
    use pack_tagging::forms::observation_key;

    let mut vault = vault();
    let agent = vault.let_in_agent("Scribe", Some(home()));
    vault.name_agent(agent.person);
    let first = turn(&mut vault, "t1", None, WORDS);
    let second = turn(&mut vault, "t2", None, WORDS);
    vault.tick_after(1_000);

    let calls = [
        (&first, None, WriterClass::Human),
        (&second, Some(agent.key), WriterClass::Agent),
    ];
    for (turn, who, _) in calls {
        let tags = held(turn, "import-tagger-v0");
        let saved: TurnOutput = vault.done_by(who, verbs::TURN, &tags, home());
        assert_eq!(saved.outcome, Outcome::Saved);
    }

    let rows = vault.stored_rows();
    for (turn, _, class) in calls {
        let key = observation_key(turn, 0);
        let (_, row) = rows.iter().find(|(k, _)| *k == key).expect("stored observation");
        let record: RecordBody = row.read().expect("an observation record");
        assert_eq!(record.writer.class, class);
    }
}

/// A second reading refused for good is not lost: the firing leaves its row as refused, with which reading it
/// was and its later turns; the first reading's observation stands, current; the next run of `tag.remark` arms
/// the row again, and the second reading's observation stands by one more call.
#[test]
fn a_second_reading_whose_answer_is_refused_stays_owed_and_the_next_tag_remark_arms_it_again_and_the_second_readings_observation_stands() {
    let mut vault = vault();
    set(&mut vault, keys::AGAIN_AFTER, Value::Int(1));
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    set(&mut vault, tagger::ANSWER, Value::Text(NOT_THE_FORM.into()));
    // A later turn with no message: it makes the first due for its second reading, and no tagger reads it.
    turn(&mut vault, "t2", Some(&first), "");
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert_eq!((pay_words(&receipts), refusals.len()), (vec![words::READING_REFUSED], 0), "the second reading ends done in the word, once: {receipts:?} {refusals:?}");
    assert_eq!(armed(&mut vault).armed.iter().map(|each| (each.turn.clone(), each.reading)).collect::<Vec<_>>(), vec![(first.clone(), Reading::Second)], "tag.status lists the second reading as owed");
    let stands = read(&mut vault, &first).turns.remove(0);
    assert_eq!((stands.state, stands.observation.envelope.reading), (Freshness::Current, Reading::First), "the first reading's observation stands, current");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 2);
    // A good answer is set. Nothing arms the row before the sweep.
    set(&mut vault, tagger::ANSWER, Value::Text(SPANS.into()));
    vault.machine.later(400_000);
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert!(receipts.iter().all(|receipt| receipt.verb != verbs::PAY) && refusals.is_empty(), "{receipts:?} {refusals:?}");
    vault.tick_after(86_400_000);
    vault.ticks(8);
    let stands = read(&mut vault, &first).turns.remove(0);
    assert_eq!((stands.state, stands.observation.envelope.reading), (Freshness::Current, Reading::Second), "the second reading's observation stands");
    assert_eq!((stored_in(&mut vault, &tagger::CALLS), stored_in(&mut vault, &kinds::ARMED)), (3, 0), "by one more call, and the firing that saved took its row");
}

/// A label has no longest size until somebody sets one: tags with a label of a hundred bytes land, and once
/// `tag.label.max_bytes` says 64 the same tags are refused with the key named, and nothing is saved of them.
#[test]
fn a_label_of_any_length_is_kept_until_a_longest_one_is_set() {
    let mut vault = vault();
    let long = format!(r#""label":"{}""#, "p".repeat(100));
    let tags = |of: &RowKey| {
        let mut args = held(of, "import-tagger-v0");
        let held = args.held.as_mut().expect("held tags");
        held.answer = held.answer.replacen(r#""label":"place""#, &long, 1);
        args
    };
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.tick_after(1_000);
    let landed: TurnOutput = vault.owner(verbs::TURN, &tags(&first), home());
    assert_eq!((landed.outcome, landed.mentions), (Outcome::Saved, 3));
    set(&mut vault, keys::LABEL_MAX_BYTES, Value::Int(64));
    let second = turn(&mut vault, "t2", None, WORDS);
    vault.tick_after(1_000);
    let refusal = refused(vault.owner_answer(verbs::TURN, &tags(&second), home()));
    assert_eq!(refusal.word, words::OUTPUT_REFUSED);
    assert!(
        refusal.why.contains("tag.label.max_bytes = 64"),
        "{}",
        refusal.why
    );
    assert!(
        read(&mut vault, &second).turns.is_empty(),
        "nothing is saved of refused tags"
    );
}
