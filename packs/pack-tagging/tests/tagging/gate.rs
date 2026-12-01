//! The sentences of the pack's gate, one test each, named as the sentence; and the four every pack owes.

use crate::standins::{model, talk};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_tagging::forms::{Freshness, MadeBy, Observation, Outcome, ReadArgs, ReadOutput, Reading, StatusArgs, StatusOutput, TurnArgs, TurnOutput};
use pack_tagging::{keys, kinds, verbs, words};
use proofs_host::{Build, Vault, done, refused};

const WORDS: &str = "Marguerite met Jonas in Lisbon";
/// Fixed spans over [`WORDS`]: two people, a place, one relation, a mood, a named stack.
const SPANS: &str = r#"{"spans":[{"message":0,"start":0,"end":10,"label":"person","confidence":0.9},{"message":0,"start":15,"end":20,"label":"person","confidence":0.8},{"message":0,"start":24,"end":30,"label":"place","confidence":0.7}],"links":[],"vad":{"valence":0.2,"arousal":0.3,"dominance":0.4},"relations":[{"head":0,"tail":1,"label":"met","confidence":0.6}],"stack_sha16":"0123456789abcdef"}"#;

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("tag.tests"), &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("tag.tests"), &[b"elsewhere"]))
}

/// A rooted vault with the two stand-ins and the tag pack, each installed with the core's verb and one tick; the
/// tag slot answers [`SPANS`].
fn vault() -> Vault {
    let build = Build::default().with_pack(talk::declaration(), talk::body()).with_pack(model::declaration(), model::body()).with_pack(pack_tagging::declaration(), pack_tagging::body());
    let mut vault = Vault::open(build);
    vault.install(&talk::declaration());
    vault.install(&model::declaration());
    vault.install(&pack_tagging::declaration());
    // Need G10: a pack that calls another pack's verb starts at "always ask", so every firing of `tag.pay` would
    // wait for the Owner at its call of `model.tag`. The Owner's own row "reversible work never asks", written
    // once at set-up with the core's verb, is the way the pack's brief names while G10 is open.
    vault.never_ask_for_reversible_work();
    set(&mut vault, model::ANSWER, Value::Text(SPANS.into()));
    vault
}

fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
}

/// A turn with one message, written through the stand-in talk pack's verbs at `place`: the turn's key.
fn turn_at(vault: &mut Vault, origin: &str, follows: Option<&RowKey>, text: &str, place: Place) -> RowKey {
    turn_and_message(vault, origin, follows, text, place).0
}

fn turn_and_message(vault: &mut Vault, origin: &str, follows: Option<&RowKey>, text: &str, place: Place) -> (RowKey, RowKey) {
    let turn: RowKey = vault.owner(talk::POST_TURN, &talk::PostTurn { origin: origin.into(), follows: follows.cloned(), side: Some("A".into()) }, place);
    let message = write_message(vault, origin, &turn, text, place);
    (turn, message)
}

fn turn(vault: &mut Vault, origin: &str, follows: Option<&RowKey>, text: &str) -> RowKey {
    turn_at(vault, origin, follows, text, home())
}

/// The first message of a turn, written or written again (an edit).
fn write_message(vault: &mut Vault, turn_origin: &str, turn: &RowKey, text: &str, place: Place) -> RowKey {
    vault.owner(talk::POST_MESSAGE, &talk::PostMessage { origin: format!("{turn_origin}/0"), turn_origin: turn_origin.into(), turn: turn.clone(), text: text.into() }, place)
}

/// The observations as they are stored, by the key of their turn. The vault is closed for the scan and opened again.
fn observations(vault: &mut Vault) -> Vec<(Vec<u8>, Observation)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::OBSERVATION).map(|(key, row)| (key.key, row.read_in_form::<Observation>().expect("an observation reads as its form"))).collect();
    vault.reopen();
    rows
}

fn stored_in(vault: &mut Vault, table: &Name) -> usize {
    let count = vault.stored_rows().into_iter().filter(|(key, _)| key.table == *table).count();
    vault.reopen();
    count
}

fn read(vault: &mut Vault, turn: &RowKey) -> ReadOutput {
    vault.owner(verbs::READ, &ReadArgs { turns: vec![turn.clone()] }, home())
}

fn armed(vault: &mut Vault) -> StatusOutput {
    vault.owner(verbs::STATUS, &StatusArgs::default(), home())
}

fn tag_now(vault: &mut Vault, turn: &RowKey) -> TurnOutput {
    vault.owner(verbs::TURN, &TurnArgs { turn: turn.clone(), held: None }, home())
}

#[test]
fn tag_turn_on_one_turn_writes_one_observation_whose_envelope_names_the_inputs_hash_the_model_and_the_label_map_and_tag_read_returns_it_and_a_second_tag_turn_leaves_one_row() {
    let mut vault = vault();
    set(&mut vault, keys::ON, Value::Bool(false));
    let turn = turn(&mut vault, "t1", None, WORDS);
    let saved = tag_now(&mut vault, &turn);
    assert_eq!((saved.outcome, saved.mentions), (Outcome::Saved, 3));
    let shown = read(&mut vault, &turn);
    assert_eq!(shown.turns.len(), 1, "tag.read returns the observation");
    let (state, observation) = (shown.turns[0].state, shown.turns[0].observation.clone());
    assert_eq!(state, Freshness::Current);
    assert_eq!(observation.mentions.iter().map(|m| (m.start, m.end, m.label.as_str())).collect::<Vec<_>>(), vec![(0, 10, "person"), (15, 20, "person"), (24, 30, "place")]);
    assert_eq!(observation.relations.as_ref().map(Vec::len), Some(1));
    let envelope = &observation.envelope;
    assert_eq!((envelope.model.as_str(), envelope.stack.as_deref(), envelope.made_by, envelope.reading), (model::TAGGER, Some("0123456789abcdef"), MadeBy::Tagger, Reading::First));
    // The envelope names the input's hash: the fingerprint of the request the tagger was sent for this turn alone.
    let stored = observations(&mut vault);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].0, turn.key, "the row is keyed by the turn");
    // The label map: another map in force gives another fingerprint, so the same answer is saved again under it.
    let again = tag_now(&mut vault, &turn);
    assert_eq!(again.outcome, Outcome::Unchanged, "a second tag.turn under the same envelope writes nothing");
    assert_eq!(observations(&mut vault), stored, "and leaves the one row as it was");
    set(&mut vault, keys::LABELS, Value::Map([("person".to_string(), Value::Text("people".into()))].into_iter().collect()));
    assert_eq!(tag_now(&mut vault, &turn).outcome, Outcome::Saved, "the envelope names the label map: a new map is a new derivation");
    let after = observations(&mut vault);
    assert_eq!(after.len(), 1, "still one row for the turn");
    assert_ne!(after[0].1.envelope.labels_hash, envelope.labels_hash);
    assert_eq!(after[0].1.envelope.input_hash, envelope.input_hash, "the same input, the same hash");
}

#[test]
fn a_turn_written_in_a_place_that_is_on_has_tag_pay_armed_in_the_commit_that_follows_the_write_and_after_a_tick_one_observation_with_no_ask_and_where_tag_on_is_off_nothing_is_armed_until_it_is_switched_on() {
    let mut vault = vault();
    // The write of the turn did not wait: it is done before any tick.
    let first = turn(&mut vault, "t1", None, WORDS);
    assert!(observations(&mut vault).is_empty() && armed(&mut vault).armed.is_empty(), "nothing before a tick");
    vault.ticks(8);
    let stored = observations(&mut vault);
    assert_eq!(stored.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>(), vec![first.key.clone()], "after the ticks, one observation");
    assert!(armed(&mut vault).armed.is_empty(), "and the turn waits for nothing more");
    assert!(vault.open_asks().is_empty(), "no ask on the Owner's list");
    assert_eq!(stored_in(&mut vault, &model::CALLS), 1, "the tagger was asked once");
    // Off: nothing is armed.
    set(&mut vault, keys::ON, Value::Bool(false));
    vault.ticks(8);
    let second = turn(&mut vault, "t2", None, "Jonas stayed in Lisbon for a week!");
    vault.ticks(8);
    assert!(armed(&mut vault).armed.is_empty(), "in a vault where tag.on is off nothing is armed");
    assert_eq!(observations(&mut vault).len(), 1);
    // Switching it on arms the turn through tag.remark (the key's hook arms the job again).
    set(&mut vault, model::ANSWER, Value::Text(r#"{"spans":[]}"#.into()));
    set(&mut vault, keys::ON, Value::Bool(true));
    vault.ticks(8);
    assert!(armed(&mut vault).armed.is_empty(), "the key's hook arms tag.remark again at its cadence, not at once");
    // The next run of tag.remark (tag.remark.every, one day) finds the turn and arms it.
    vault.tick_after(86_400_000);
    vault.ticks(8);
    let keys_now: Vec<Vec<u8>> = observations(&mut vault).into_iter().map(|(key, _)| key).collect();
    assert!(keys_now.contains(&second.key), "the turn written while it was off is observed after the switch");
    assert!(vault.open_asks().is_empty(), "still no ask");
}

#[test]
fn after_a_close_a_reopen_and_a_tick_a_turn_armed_before_the_close_is_paid_once_and_a_turn_paid_twice_has_one_row() {
    let mut vault = vault();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.tick_after(1_000);
    let waiting = armed(&mut vault).armed;
    assert_eq!(waiting.iter().map(|each| (each.turn.clone(), each.reading)).collect::<Vec<_>>(), vec![(first.clone(), Reading::First)], "armed in the commit of the entry that hears, before any reading");
    assert_eq!(stored_in(&mut vault, &model::CALLS), 0, "not paid yet");
    vault.reopen();
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &model::CALLS), 1, "paid once after the reopen");
    assert_eq!(observations(&mut vault).len(), 1);
    vault.reopen();
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &model::CALLS), 1, "and not again after another close and open");
    assert_eq!(tag_now(&mut vault, &first).outcome, Outcome::Unchanged, "paid a second time by hand");
    assert_eq!(observations(&mut vault).len(), 1, "a turn paid twice has one row");
}

#[test]
fn edit_the_turn_and_tag_read_answers_stale_until_the_next_pay_and_after_tag_again_after_later_turns_the_turn_is_armed_once_more_and_the_first_reading_did_not_wait_for_them() {
    let mut vault = vault();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    assert_eq!(read(&mut vault, &first).turns[0].state, Freshness::Current, "the first reading did not wait for later turns");
    // An edit of the turn's message, the same length so the fixed spans still fit.
    write_message(&mut vault, "t1", &first, "Marguerite saw Jonas in Lisbon", home());
    let stale = read(&mut vault, &first);
    assert_eq!(stale.turns[0].state, Freshness::Stale, "stale until the next pay, and still answered");
    vault.ticks(8);
    assert_eq!(read(&mut vault, &first).turns[0].state, Freshness::Current, "current again after the pay");
    // Two later turns (tag.again_after = 2): the first turn is read a second time, shown them.
    set(&mut vault, model::ANSWER, Value::Text(r#"{"spans":[]}"#.into()));
    let second = turn(&mut vault, "t2", Some(&first), "And then?");
    vault.ticks(8);
    assert_eq!(read(&mut vault, &first).turns[0].observation.envelope.reading, Reading::First, "one later turn is not enough");
    turn(&mut vault, "t3", Some(&second), "They walked to the river.");
    vault.ticks(8);
    let twice = read(&mut vault, &first).turns.remove(0);
    assert_eq!((twice.observation.envelope.reading, twice.state), (Reading::Second, Freshness::Current), "armed once more after two later turns");
    let calls = stored_in(&mut vault, &model::CALLS);
    turn(&mut vault, "t4", None, "Another conversation.");
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &model::CALLS), calls + 1, "once: a turn elsewhere arms only itself");
}

#[test]
fn a_reader_who_may_not_read_the_turn_or_the_earlier_talk_the_tagger_was_shown_gets_nothing_from_tag_read_and_tag_status() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(elsewhere()));
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.tick_after(1_000);
    assert_eq!(armed(&mut vault).armed.len(), 1, "the Owner sees the turn armed");
    vault.ticks(8);
    assert_eq!(read(&mut vault, &first).turns.len(), 1, "the Owner reads the observation");
    // A turn of Ben's own place that follows the one he may not read: its observation is made from both.
    let own = turn_at(&mut vault, "t2", Some(&first), "Jonas stayed in Lisbon for a week!", elsewhere());
    set(&mut vault, model::ANSWER, Value::Text(r#"{"spans":[]}"#.into()));
    let third = turn(&mut vault, "t3", None, "A third turn, armed and not yet read.");
    vault.tick_after(1_000);
    let everything = vec![first.clone(), own.clone(), third.clone()];
    let owners: StatusOutput = vault.owner(verbs::STATUS, &StatusArgs { turns: everything.clone() }, home());
    assert!(owners.armed.iter().any(|each| each.turn == third), "the Owner sees the third turn armed: {owners:?}");
    // In the turn's place he holds no power: refused. In his own place, with the power: nothing of a turn he may not read.
    refused(vault.call_as(&ben.key, verbs::READ, &ReadArgs { turns: everything.clone() }, home()));
    refused(vault.call_as(&ben.key, verbs::STATUS, &StatusArgs::default(), home()));
    let status: StatusOutput = proofs_host::decode(&done(vault.call_as(&ben.key, verbs::STATUS, &StatusArgs { turns: everything.clone() }, elsewhere()), &verbs::STATUS).0);
    assert!(status.armed.iter().all(|each| each.turn == own), "tag.status gives him nothing of a turn he may not read: {status:?}");
    vault.ticks(8);
    let asked = ReadArgs { turns: everything };
    let (at_home, there): (ReadOutput, ReadOutput) = (vault.owner(verbs::READ, &asked, home()), vault.owner(verbs::READ, &asked, elsewhere()));
    assert_eq!((at_home.turns.len(), there.turns.len()), (2, 1), "the three observations are there for the Owner, each at its turn's place");
    let his: ReadOutput = proofs_host::decode(&done(vault.call_as(&ben.key, verbs::READ, &asked, elsewhere()), &verbs::READ).0);
    assert!(his.turns.is_empty(), "tag.read gives him nothing: not the turns he may not read, not the one made from talk he may not read: {his:?}");
}

/// The words the acts of the ticks ended refused in, after the clock moved on by `ms`.
fn refused_after(vault: &mut Vault, ms: u64) -> Vec<Name> {
    vault.machine.later(ms);
    vault.ticks_and_refusals(2).1.into_iter().map(|refusal| refusal.word).collect()
}

fn vault_wide() -> Place {
    core_vault::log::log_place()
}

#[test]
fn erase_the_turn_or_an_earlier_turn_the_tagger_was_shown_and_the_observation_is_gone_in_the_erases_own_commit_and_a_job_that_fires_for_a_turn_that_is_gone_ends_with_no_row() {
    let mut vault = vault();
    let (first, first_message) = turn_and_message(&mut vault, "t1", None, WORDS, home());
    vault.ticks(8);
    set(&mut vault, model::ANSWER, Value::Text(r#"{"spans":[]}"#.into()));
    let second = turn(&mut vault, "t2", Some(&first), "Jonas stayed for a week!");
    vault.ticks(8);
    let before: Vec<Vec<u8>> = observations(&mut vault).into_iter().map(|(key, _)| key).collect();
    assert!(before.contains(&first.key) && before.contains(&second.key), "both turns are observed; the second was shown the first");
    assert!(vault.tables_holding(WORDS.as_bytes()).iter().any(|table| table.starts_with("memory.")), "the words sit in Memory's rows");
    vault.reopen();
    // The pack's body is switched off: the erase is the core's alone.
    done(vault.owner_answer(Name::new("pack.switch_off"), &pack_tagging::PACK, vault_wide()), &Name::new("pack.switch_off"));
    // The erase is confirmed, and applied by the one tick that follows. With the body off no entry of the pack
    // runs in that tick: what is gone after it went in the erase's own commit.
    vault.erase_confirmed(&first, home());
    vault.tick_after(1_000);
    let own_tables = |vault: &mut Vault| -> Vec<String> {
        let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("tag.")).map(|(key, _)| key.table.to_string()).collect();
        vault.reopen();
        rows
    };
    assert!(own_tables(&mut vault).is_empty(), "in the erase's own commit, before any tick: no observation of the erased turn, none of the turn that was shown it");
    vault.erase(&first_message, home());
    assert!(vault.tables_holding(WORDS.as_bytes()).is_empty(), "no stored row holds the turn's words once its message is erased too");
    vault.reopen();
    // A job that fires for a turn that is gone ends with no row.
    done(vault.owner_answer(Name::new("pack.switch_on"), &pack_tagging::PACK, vault_wide()), &Name::new("pack.switch_on"));
    let third = turn(&mut vault, "t3", None, "A turn that will be gone.");
    vault.tick_after(1_000);
    assert_eq!(armed(&mut vault).armed.len(), 1, "armed");
    let calls = stored_in(&mut vault, &model::CALLS);
    vault.erase(&third, home());
    assert!(own_tables(&mut vault).is_empty(), "no row of the pack stands for the erased turn");
    assert_eq!(stored_in(&mut vault, &model::CALLS), calls, "and the tagger was not asked about it");
}

#[test]
fn with_no_tagger_on_this_machine_the_turn_stays_armed_with_a_later_due_time_and_the_receipt_ends_in_tag_no_tagger_here_and_an_answer_with_a_span_outside_the_text_or_a_label_over_the_bound_ends_in_tag_output_refused_and_nothing_is_saved() {
    let mut vault = vault();
    set(&mut vault, model::SERVES, Value::Text(String::new()));
    let first = turn(&mut vault, "t1", None, WORDS);
    // Three ticks, a second apart: the entry that hears, the firing, and one tick inside the wait after a failed try.
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert_eq!(refusals.iter().filter(|refusal| refusal.word == words::NO_TAGGER_HERE).count(), 1, "the firing ends in tag.no_tagger_here, and the next try is due later: {refusals:?}");
    assert_eq!(refused_after(&mut vault, 300_000), vec![words::NO_TAGGER_HERE], "after the wait it is tried again, and fails again");
    assert_eq!(armed(&mut vault).armed.iter().map(|each| each.turn.clone()).collect::<Vec<_>>(), vec![first.clone()], "the turn stays armed");
    assert!(observations(&mut vault).is_empty());
    // A later due time: once a tagger serves, the turn is paid by the job's own next try, with no new arming.
    set(&mut vault, model::SERVES, Value::Text(model::TAGGER.into()));
    let outside = SPANS.replace(r#""start":24,"end":30"#, r#""start":24,"end":31"#);
    set(&mut vault, model::ANSWER, Value::Text(outside));
    assert_eq!(refused_after(&mut vault, 400_000), vec![words::OUTPUT_REFUSED], "a span outside the text ends in tag.output_refused");
    assert!(observations(&mut vault).is_empty(), "and nothing is saved");
    let long_label = SPANS.replace(r#""label":"place""#, &format!(r#""label":"{}""#, "p".repeat(65)));
    set(&mut vault, model::ANSWER, Value::Text(long_label));
    assert_eq!(refused_after(&mut vault, 400_000), vec![words::OUTPUT_REFUSED], "a label over the bound ends in tag.output_refused");
    assert!(observations(&mut vault).is_empty(), "and nothing is saved");
    set(&mut vault, model::ANSWER, Value::Text(SPANS.into()));
    // A try that is taken again is the same act and is handed the answer model.tag gave it before; the next run
    // of tag.remark arms the waiting turn afresh, and that firing asks the tagger again.
    assert_eq!(armed(&mut vault).armed.len(), 1, "the turn stayed armed through every failed try");
    vault.machine.later(86_400_000);
    vault.ticks_and_refusals(4);
    assert_eq!(observations(&mut vault).len(), 1, "and is paid once the answer holds");
    assert!(armed(&mut vault).armed.is_empty());
}

#[test]
fn with_a_tag_offer_whose_hold_is_refused_inside_model_tag_no_observation_is_written_and_the_turn_stays_armed() {
    let mut vault = vault();
    set(&mut vault, model::ANSWER, Value::Text("unpaid".into()));
    let first = turn(&mut vault, "t1", None, WORDS);
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert!(refusals.iter().any(|refusal| refusal.word == words::TAGGER_REFUSED && refusal.why.contains("model.unpaid")), "{refusals:?}");
    assert!(observations(&mut vault).is_empty(), "no observation is written");
    assert_eq!(stored_in(&mut vault, &model::CALLS), 0, "nothing was served");
    assert_eq!(armed(&mut vault).armed.iter().map(|each| each.turn.clone()).collect::<Vec<_>>(), vec![first], "the turn stays armed");
}
