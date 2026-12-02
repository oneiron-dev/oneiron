//! The sentences of the pack's gate, one test each, named as the sentence; and the four every pack owes.

use crate::standins::{listener, tagger, talk};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::rows::memory::{RecordBody, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY};
use pack_tagging::forms::{ForgetArgs, ForgetOutput, Freshness, MadeBy, Observation, Outcome, ReadArgs, ReadOutput, Reading, StatusArgs, StatusOutput, TurnArgs, TurnOutput};
use pack_tagging::slot::{TagMessage, TagRequest};
use pack_tagging::talk::to_hex;
use pack_tagging::{keys, kinds, verbs, words};
use core_gate::{CallAnswer, ReceiptEnd};
use core_pack_api::ActInput;
use core_secret::KeyHandle;
use proofs_host::{Build, Vault, done, refused};

pub(crate) const WORDS: &str = "Marguerite met Jonas in Lisbon";
/// Fixed spans over [`WORDS`]: two people, a place, one relation, a mood, a named stack.
pub(crate) const SPANS: &str = r#"{"spans":[{"message":0,"start":0,"end":10,"label":"person","confidence":0.9},{"message":0,"start":15,"end":20,"label":"person","confidence":0.8},{"message":0,"start":24,"end":30,"label":"place","confidence":0.7}],"links":[],"vad":{"valence":0.2,"arousal":0.3,"dominance":0.4},"relations":[{"head":0,"tail":1,"label":"met","confidence":0.6}],"stack_sha16":"0123456789abcdef"}"#;

pub(crate) fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("tag.tests"), &[b"home"]))
}

pub(crate) fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("tag.tests"), &[b"elsewhere"]))
}

/// A rooted vault with the two stand-ins and the tag pack, each installed with the core's verb and one tick; the
/// tag slot answers [`SPANS`].
pub(crate) fn vault() -> Vault {
    let mut vault = vault_as_installed();
    // Need G10: a pack that calls another pack's verb starts at "always ask", so every firing of `tag.pay` would
    // wait for the Owner at its call of `model.tag`. The Owner's own row "reversible work never asks", written
    // once at set-up with the core's verb, is the way the pack's brief names while G10 is open.
    vault.never_ask_for_reversible_work();
    vault
}

/// The same vault with nothing but the installs: no row of the Owner's about asking.
pub(crate) fn vault_as_installed() -> Vault {
    let mut vault = Vault::open(build());
    install(&mut vault);
    vault
}

/// The packs of every test's vault: the stand-in `talk`, the REAL pack `model-routing` that serves the tag slot,
/// the stand-in of the outside tagger that fills its port, and the tag pack.
fn build() -> Build {
    Build::default().with_pack(talk::declaration(), talk::body()).with_pack(pack_model_routing::declaration(), pack_model_routing::body()).with_pack(tagger::declaration(), tagger::body()).with_pack(pack_tagging::declaration(), pack_tagging::body())
}

/// Each installed with the core's verb and one tick; then the serving pack's catalogue, put by the Owner through
/// its own verbs in both places of the tests and at the vault's level, and the tagger's answer [`SPANS`].
fn install(vault: &mut Vault) {
    for declaration in [talk::declaration(), pack_model_routing::declaration(), tagger::declaration(), pack_tagging::declaration()] {
        vault.install(&declaration);
    }
    for place in [home(), elsewhere(), core_vault::log::log_place()] {
        tagger::catalogue_at(vault, place);
    }
    set(vault, tagger::ANSWER, Value::Text(SPANS.into()));
}

pub(crate) fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
}

/// A turn with one message, written through the stand-in talk pack's verbs at `place`: the turn's key.
pub(crate) fn turn_at(vault: &mut Vault, origin: &str, follows: Option<&RowKey>, text: &str, place: Place) -> RowKey {
    turn_and_message(vault, origin, follows, text, place).0
}

pub(crate) fn turn_and_message(vault: &mut Vault, origin: &str, follows: Option<&RowKey>, text: &str, place: Place) -> (RowKey, RowKey) {
    let turn: RowKey = vault.owner(talk::POST_TURN, &talk::PostTurn { origin: origin.into(), follows: follows.cloned(), side: Some("A".into()) }, place);
    let message = write_message(vault, origin, &turn, text, place);
    (turn, message)
}

pub(crate) fn turn(vault: &mut Vault, origin: &str, follows: Option<&RowKey>, text: &str) -> RowKey {
    turn_at(vault, origin, follows, text, home())
}

/// The first message of a turn, written or written again (an edit).
pub(crate) fn write_message(vault: &mut Vault, turn_origin: &str, turn: &RowKey, text: &str, place: Place) -> RowKey {
    vault.owner(talk::POST_MESSAGE, &talk::PostMessage { origin: format!("{turn_origin}/0"), turn_origin: turn_origin.into(), turn: turn.clone(), text: text.into() }, place)
}

/// Which observation is the current one of a turn, as the pack's own row says it.
#[derive(serde::Serialize, serde::Deserialize)]
struct Current {
    record: RowKey,
}

/// The current observations as they are stored, by the key of their turn: the pack's row for each turn, and the
/// record it names. The vault is closed for the scan and opened again.
pub(crate) fn observations(vault: &mut Vault) -> Vec<(Vec<u8>, Observation)> {
    let rows = vault.stored_rows();
    let current = rows.iter().filter(|(key, _)| key.table == kinds::CURRENT).map(|(key, row)| {
        let named = row.read_in_form::<Current>().expect("the row reads as its form").record;
        let record = rows.iter().find(|(key, row)| *key == named && row.kind == kinds::OBSERVATION).expect("the record it names is stored");
        let body: RecordBody = record.1.read().expect("a record of Memory's");
        (key.key.clone(), serde_json::from_str(&body.text).expect("an observation reads as its form"))
    });
    let current = current.collect();
    vault.reopen();
    current
}

pub(crate) fn stored_in(vault: &mut Vault, table: &Name) -> usize {
    let count = vault.stored_rows().into_iter().filter(|(key, _)| key.table == *table).count();
    vault.reopen();
    count
}

/// A call of one of the two reads, which act at the place their frame names: the Gate's answer as it is.
pub(crate) fn ask<T: serde::Serialize>(vault: &mut Vault, who: Option<KeyHandle>, verb: Name, args: &T, place: Place) -> CallAnswer {
    vault.call(who, verb, ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }, place)
}

pub(crate) fn asked<T: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, who: Option<KeyHandle>, verb: Name, args: &T, place: Place) -> O {
    proofs_host::decode(&done(ask(vault, who, verb.clone(), args, place), &verb).0)
}

pub(crate) fn read(vault: &mut Vault, turn: &RowKey) -> ReadOutput {
    asked(vault, None, verbs::READ, &ReadArgs { turns: vec![turn.clone()] }, home())
}

pub(crate) fn armed(vault: &mut Vault) -> StatusOutput {
    asked(vault, None, verbs::STATUS, &StatusArgs::default(), home())
}

/// The words the firings of `tag.pay` ended in, in order (the job's own receipts about a try carry none).
pub(crate) fn pay_words(receipts: &[core_gate::Receipt]) -> Vec<Name> {
    receipts.iter().filter(|receipt| receipt.verb == verbs::PAY && receipt.end == ReceiptEnd::Applied).filter_map(|receipt| receipt.word.clone()).collect()
}

/// MR-11, today with the Gate of c-gate-15b; it turns back to one ask when the Gate lets a callee mark its kind
/// nameable. The serving pack's fill, held first, is asked a second time: the Owner says yes to the one ask that
/// stands; after the ticks nothing has reached the tagger and nothing more is saved, and one ask stands, the fill's.
/// He says yes to it too: the receipts and refusals of the ticks after the second yes.
pub(crate) fn both_yeses_today(vault: &mut Vault) -> (Vec<core_gate::Receipt>, Vec<core_pack_api::base::register::Refusal>) {
    let (calls, saved) = (stored_in(vault, &tagger::CALLS), observations(vault).len());
    vault.answer_the_one_open_ask();
    vault.ticks_and_refusals(8);
    assert_eq!((stored_in(vault, &tagger::CALLS), observations(vault).len(), vault.open_asks().len()), (calls, saved, 1), "MR-11 today: after the first yes nothing is sent and nothing more is saved, and the held fill is asked a second time");
    vault.answer_the_one_open_ask();
    vault.ticks_and_refusals(8)
}

pub(crate) fn tag_now(vault: &mut Vault, turn: &RowKey) -> TurnOutput {
    vault.owner(verbs::TURN, &TurnArgs { turn: turn.clone(), held: None }, home())
}

#[test]
fn tag_turn_on_one_turn_writes_one_observation_whose_envelope_names_the_inputs_hash_the_model_and_the_label_map_and_tag_read_returns_it_and_a_second_tag_turn_leaves_one_row() {
    let mut vault = vault();
    set(&mut vault, keys::ON, Value::Bool(false));
    let (turn, message) = turn_and_message(&mut vault, "t1", None, WORDS, home());
    let (saved, receipt) = done(vault.owner_answer(verbs::TURN, &TurnArgs { turn: turn.clone(), held: None }, home()), &verbs::TURN);
    let saved: TurnOutput = proofs_host::decode(&saved);
    assert_eq!((saved.outcome, saved.mentions, receipt.word), (Outcome::Saved, 3, Some(words::SAVED)), "the receipt of the act that saved ends in tag.saved");
    let shown = read(&mut vault, &turn);
    assert_eq!(shown.turns.len(), 1, "tag.read returns the observation");
    let (state, observation) = (shown.turns[0].state, shown.turns[0].observation.clone());
    assert_eq!(state, Freshness::Current);
    assert_eq!(observation.mentions.iter().map(|m| (m.start, m.end, m.label.as_str())).collect::<Vec<_>>(), vec![(0, 10, "person"), (15, 20, "person"), (24, 30, "place")]);
    assert_eq!(observation.relations.as_ref().map(Vec::len), Some(1));
    assert_eq!(observation.messages, vec![message.clone()], "the messages its mentions index");
    let envelope = &observation.envelope;
    assert_eq!((envelope.model.as_str(), envelope.stack.as_deref(), envelope.made_by, envelope.reading), (tagger::MODEL, Some("0123456789abcdef"), MadeBy::Tagger, Reading::First));
    // The envelope names the input's hash: the fingerprint of the request the tagger was sent for this turn alone.
    let sent = TagRequest { turn: to_hex(&turn.key), messages: vec![TagMessage { id: to_hex(&message.key), text: WORDS.into() }], context: Vec::new(), following: Vec::new(), speaker: Some("A".into()) };
    assert_eq!(envelope.input_hash, pack_tagging::input::fingerprint(&sent));
    let stored = observations(&mut vault);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].0, turn.key, "the row is keyed by the turn");
    // The label map: another map in force gives another fingerprint, so the same answer is saved again under it.
    let (again, receipt) = done(vault.owner_answer(verbs::TURN, &TurnArgs { turn: turn.clone(), held: None }, home()), &verbs::TURN);
    assert_eq!((proofs_host::decode::<TurnOutput>(&again).outcome, receipt.word), (Outcome::Unchanged, None), "a second tag.turn under the same envelope writes nothing, and its receipt names no word");
    assert_eq!(observations(&mut vault), stored, "and leaves the one row as it was");
    set(&mut vault, keys::LABELS, Value::Map([("person".to_string(), Value::Text("people".into()))].into_iter().collect()));
    assert_eq!(tag_now(&mut vault, &turn).outcome, Outcome::Saved, "the envelope names the label map: a new map is a new derivation");
    let after = observations(&mut vault);
    assert_eq!(after.len(), 1, "still one row for the turn");
    assert_ne!(after[0].1.envelope.labels_hash, envelope.labels_hash);
    assert_eq!(after[0].1.envelope.input_hash, envelope.input_hash, "the same input, the same hash");
}

#[test]
fn a_turn_written_in_a_place_that_is_on_is_armed_by_the_commit_of_the_entry_that_hears_at_the_first_tick_after_the_write_with_no_other_commit_of_the_pack_between_and_after_a_tick_one_observation_with_no_ask_and_where_tag_on_is_off_nothing_is_armed_until_it_is_switched_on() {
    let mut vault = vault();
    // The write of the turn did not wait: it is done before any tick, and its own commit arms nothing.
    let first = turn(&mut vault, "t1", None, WORDS);
    assert!(observations(&mut vault).is_empty() && armed(&mut vault).armed.is_empty(), "nothing before a tick");
    // "Armed in the commit that follows the write" is the commit of the entry that hears, at the first tick
    // after the write: after ONE tick the turn is armed, and that tick held no other commit of the pack.
    let mut of_the_pack: Vec<Name> = vault.tick_after(1_000).receipts.into_iter().map(|receipt| receipt.verb).filter(|verb| verb.as_str().starts_with("tag.")).collect();
    of_the_pack.dedup();
    assert_eq!(of_the_pack, vec![verbs::MARK], "every commit of the pack in the first tick is the entry that hears: no other stands between");
    assert_eq!(armed(&mut vault).armed.iter().map(|each| each.turn.clone()).collect::<Vec<_>>(), vec![first.clone()], "after one tick the turn is armed");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 0, "and not read yet");
    vault.ticks(8);
    let stored = observations(&mut vault);
    assert_eq!(stored.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>(), vec![first.key.clone()], "after the ticks, one observation");
    assert!(armed(&mut vault).armed.is_empty(), "and the turn waits for nothing more");
    assert!(vault.open_asks().is_empty(), "no ask on the Owner's list");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "the tagger was asked once");
    // Off: nothing is armed.
    set(&mut vault, keys::ON, Value::Bool(false));
    vault.ticks(8);
    let second = turn(&mut vault, "t2", None, "Jonas stayed in Lisbon for a week!");
    vault.ticks(8);
    assert!(armed(&mut vault).armed.is_empty(), "in a vault where tag.on is off nothing is armed");
    assert_eq!(observations(&mut vault).len(), 1);
    // Switching it on arms the turn through tag.remark (the key's hook arms the job again).
    set(&mut vault, tagger::ANSWER, Value::Text(r#"{"spans":[]}"#.into()));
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
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 0, "not paid yet");
    vault.reopen();
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "paid once after the reopen");
    assert_eq!(observations(&mut vault).len(), 1);
    vault.reopen();
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "and not again after another close and open");
    assert_eq!(tag_now(&mut vault, &first).outcome, Outcome::Unchanged, "paid a second time by hand");
    assert_eq!(observations(&mut vault).len(), 1, "a turn paid twice has one row");
    assert_eq!(vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::OBSERVATION).count(), 1, "one stored record of the kind, not only one current");
}

#[test]
fn edit_the_turn_and_tag_read_answers_stale_until_the_next_pay_and_after_tag_again_after_later_turns_the_turn_is_armed_once_more_and_the_first_reading_did_not_wait_for_them() {
    let mut vault = vault();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    assert_eq!(read(&mut vault, &first).turns[0].state, Freshness::Current, "the first reading did not wait for later turns");
    // An edit of the turn's message, the same length so the fixed spans still fit.
    write_message(&mut vault, "t1", &first, "Marguerite saw Jonas in Lisbon", home());
    let (stale, receipt) = done(ask(&mut vault, None, verbs::READ, &ReadArgs { turns: vec![first.clone()] }, home()), &verbs::READ);
    assert_eq!(proofs_host::decode::<ReadOutput>(&stale).turns[0].state, Freshness::Stale, "stale until the next pay, and still answered");
    assert_eq!(receipt.word, Some(words::STALE), "the receipt of a read that answered a stale observation ends in tag.stale");
    let paid = vault.ticks(8);
    assert!(paid.iter().any(|receipt| receipt.verb == verbs::PAY && receipt.word == Some(words::SAVED)), "the receipt of the firing that saved ends in tag.saved: {paid:?}");
    assert_eq!(read(&mut vault, &first).turns[0].state, Freshness::Current, "current again after the pay");
    // Two later turns (tag.again_after = 2): the first turn is read a second time, shown them.
    set(&mut vault, tagger::ANSWER, Value::Text(r#"{"spans":[]}"#.into()));
    let second = turn(&mut vault, "t2", Some(&first), "And then?");
    vault.ticks(8);
    assert_eq!(read(&mut vault, &first).turns[0].observation.envelope.reading, Reading::First, "one later turn is not enough");
    turn(&mut vault, "t3", Some(&second), "They walked to the river.");
    vault.ticks(8);
    let twice = read(&mut vault, &first).turns.remove(0);
    assert_eq!((twice.observation.envelope.reading, twice.state), (Reading::Second, Freshness::Current), "armed once more after two later turns");
    let calls = stored_in(&mut vault, &tagger::CALLS);
    turn(&mut vault, "t4", None, "Another conversation.");
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), calls + 1, "once: a turn elsewhere arms only itself");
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
    set(&mut vault, tagger::ANSWER, Value::Text(r#"{"spans":[]}"#.into()));
    let third = turn(&mut vault, "t3", None, "A third turn, armed and not yet read.");
    // The control: a turn of his own place that follows nothing. He may read it and all its observation is made from.
    let alone = turn_at(&mut vault, "t4", None, "A turn that follows nothing.", elsewhere());
    vault.tick_after(1_000);
    let everything = vec![first.clone(), own.clone(), third.clone(), alone.clone()];
    let owners: StatusOutput = asked(&mut vault, None, verbs::STATUS, &StatusArgs { turns: everything.clone() }, home());
    assert!(owners.armed.iter().any(|each| each.turn == third), "the Owner sees the third turn armed: {owners:?}");
    // In the turn's place he holds no power: refused. In his own place, with the power: nothing of a turn he may not read.
    refused(ask(&mut vault, Some(ben.key), verbs::READ, &ReadArgs { turns: everything.clone() }, home()));
    refused(ask(&mut vault, Some(ben.key), verbs::STATUS, &StatusArgs::default(), home()));
    let status: StatusOutput = asked(&mut vault, Some(ben.key), verbs::STATUS, &StatusArgs { turns: everything.clone() }, elsewhere());
    let mut his_armed: Vec<RowKey> = status.armed.iter().map(|each| each.turn.clone()).collect();
    his_armed.sort();
    let mut his_own = vec![own.clone(), alone.clone()];
    his_own.sort();
    assert_eq!(his_armed, his_own, "tag.status shows him the two armed turns he may read, and nothing of a turn he may not read");
    vault.ticks(8);
    let all = ReadArgs { turns: everything };
    let (at_home, there): (ReadOutput, ReadOutput) = (asked(&mut vault, None, verbs::READ, &all, home()), asked(&mut vault, None, verbs::READ, &all, elsewhere()));
    assert_eq!((at_home.turns.len(), there.turns.len()), (2, 2), "the four observations are there for the Owner, each at its turn's place");
    let his: ReadOutput = asked(&mut vault, Some(ben.key), verbs::READ, &all, elsewhere());
    assert_eq!(his.turns.iter().map(|each| each.turn.clone()).collect::<Vec<_>>(), vec![alone], "tag.read gives him the observation of the turn he may read, and nothing else: not the turns he may not read, not the one made from talk he may not read");
}

/// A row of the pack's own tables or of Memory's: what a receipt of the pack's act lists beside the core's rows.
pub(crate) fn of_the_pack_or_memory(key: &RowKey) -> bool {
    key.table.as_str().starts_with("tag.") || key.table.as_str().starts_with("memory.")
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
    set(&mut vault, tagger::ANSWER, Value::Text(r#"{"spans":[]}"#.into()));
    let second = turn(&mut vault, "t2", Some(&first), "Jonas stayed for a week!");
    vault.ticks(8);
    let before: Vec<Vec<u8>> = observations(&mut vault).into_iter().map(|(key, _)| key).collect();
    assert!(before.contains(&first.key) && before.contains(&second.key), "both turns are observed; the second was shown the first");
    // An earlier observation of the first turn, replaced under another label map: it is archived, and still stored.
    set(&mut vault, keys::LABELS, Value::Map([("person".to_string(), Value::Text("people".into()))].into_iter().collect()));
    assert_eq!(tag_now(&mut vault, &first).outcome, Outcome::Saved);
    assert_eq!(vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::OBSERVATION).count(), 3, "two of the first turn (one replaced), one of the second");
    vault.reopen();
    assert!(vault.tables_holding(WORDS.as_bytes()).iter().any(|table| table.starts_with("memory.")), "the words sit in Memory's rows");
    vault.reopen();
    // The pack's body is switched off: the erase is the core's alone.
    done(vault.owner_answer(Name::new("pack.switch_off"), &pack_tagging::PACK, vault_wide()), &Name::new("pack.switch_off"));
    // The erase is confirmed, and applied by the one tick that follows. With the body off no entry of the pack
    // runs in that tick: what is gone after it went in the erase's own commit.
    vault.erase_confirmed(&first, home());
    vault.tick_after(1_000);
    let own_tables = |vault: &mut Vault| -> Vec<String> {
        let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("tag.") || row.kind == kinds::OBSERVATION).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
        vault.reopen();
        rows
    };
    // The one row left names the second turn's current observation by its key, and that record is gone: the row is
    // written from its turn alone, so that the turn can be read again (no row is made again at an erased key).
    assert_eq!(own_tables(&mut vault), vec!["tag.current (tag.current)".to_string()], "in the erase's own commit: no observation of the erased turn, current or replaced, none of the turn that was shown it, and no row of the erased turn");
    vault.erase(&first_message, home());
    assert!(vault.tables_holding(WORDS.as_bytes()).is_empty(), "no stored row holds the turn's words once its message is erased too");
    vault.reopen();
    // A job that fires for a turn that is gone ends with no row. First, a turn that is armed and erased before
    // its firing: the core drops an arming with the row it is about, the erase took the row, and no firing runs.
    let mut vault = vault_as_installed();
    let third = turn(&mut vault, "t3", None, "A turn that will be gone.");
    vault.tick_after(1_000);
    assert_eq!(armed(&mut vault).armed.iter().map(|each| each.turn.clone()).collect::<Vec<_>>(), vec![third.clone()], "armed");
    let receipts = vault.erase(&third, home());
    assert!(receipts.iter().all(|receipt| receipt.verb != verbs::PAY), "no firing for a turn whose row went with the erase: {receipts:?}");
    assert!(own_tables(&mut vault).is_empty(), "no row of the pack stands for the erased turn");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 0, "and the tagger was not asked about it");
    // Then a firing that was already on its way when the turn went: it waits for the Owner's yes at model.tag, the
    // turn is erased, and after the yes it runs for a turn that is gone. It ends done, with no row.
    let (held, held_message) = turn_and_message(&mut vault, "t1", None, WORDS, home());
    vault.ticks_and_refusals(4);
    assert_eq!((vault.open_asks().len(), armed(&mut vault).armed.len()), (1, 1), "the firing waits for the Owner");
    vault.erase_confirmed(&held, home());
    let (mut receipts, mut refusals) = vault.ticks_and_refusals(4);
    vault.erase_confirmed(&held_message, home());
    let after = vault.ticks_and_refusals(8);
    receipts.extend(after.0);
    refusals.extend(after.1);
    assert!(own_tables(&mut vault).is_empty(), "the erase took the pack's row of the turn");
    // THE SENTENCE, under the default asking policy: the erase ends the held call of the tag slot, takes the
    // request the Gate kept for it and withdraws its ask (the core's page of held acts and erasure, line 11).
    let kept = vault.tables_holding(WORDS.as_bytes());
    vault.reopen();
    assert!(kept.is_empty(), "with the turn and its message erased, no stored row holds the words: not Memory's, not the pack's, not the Gate's row of the held call: {kept:?}");
    assert!(vault.open_asks().is_empty(), "the ask of the held call is withdrawn: the Owner is asked nothing about a turn that is gone");
    let fired: Vec<_> = receipts.iter().filter(|receipt| receipt.verb == verbs::PAY && receipt.end == ReceiptEnd::Applied).map(|receipt| receipt.changed.iter().filter(|key| of_the_pack_or_memory(key)).count()).collect();
    assert!(!fired.is_empty() && fired.iter().all(|rows| *rows == 0), "the firing ran for the turn that is gone and ended done, with no row written and none removed: {receipts:?} {refusals:?}");
    assert!(own_tables(&mut vault).is_empty(), "and no row of the pack stands");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 0, "the tagger is never called for the erased turn");
}

#[test]
fn with_no_tagger_on_this_machine_the_turn_stays_armed_with_a_later_due_time_and_the_receipt_ends_in_tag_no_tagger_here_and_an_answer_with_a_span_outside_the_text_or_a_label_over_the_bound_ends_in_tag_output_refused_and_nothing_is_saved() {
    let mut vault = vault();
    tagger::bind(&mut vault, &[]);
    let first = turn(&mut vault, "t1", None, WORDS);
    // Three ticks, a second apart: the entry that hears, the firing, and one tick inside the wait after a failed try.
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert_eq!(refusals.iter().filter(|refusal| refusal.word == words::NO_TAGGER_HERE).count(), 1, "the firing ends in tag.no_tagger_here, and the next try is due later: {refusals:?}");
    assert_eq!(refused_after(&mut vault, 300_000), vec![words::NO_TAGGER_HERE], "after the wait it is tried again, and fails again");
    assert_eq!(armed(&mut vault).armed.iter().map(|each| each.turn.clone()).collect::<Vec<_>>(), vec![first.clone()], "the turn stays armed");
    assert!(observations(&mut vault).is_empty());
    // TAG-N2, as the core stands against the real serving pack: a try taken again is the same act, and what the
    // serving pack bound for that act is kept with it. Once a tagger serves, the turn's own next try is still
    // answered "no offer": the turn is read by a new act only (a person's tag.turn, or a turn written again).
    tagger::bind(&mut vault, &[tagger::MODEL]);
    assert_eq!(refused_after(&mut vault, 400_000), vec![words::NO_TAGGER_HERE], "TAG-N2: the same act's next try is handed the binding it had");
    // The rest in a vault where a tagger serves from the start.
    let mut vault = crate::gate::vault();
    let outside = SPANS.replace(r#""start":24,"end":30"#, r#""start":24,"end":31"#);
    set(&mut vault, tagger::ANSWER, Value::Text(outside));
    let first = turn(&mut vault, "t1", None, WORDS);
    // The job's firing: a try taken again is the same act and is handed the answer model.tag gave it before
    // (request TAG-N2), so a firing whose answer breaks the form ends DONE, in the word of a reading refused for
    // good, and leaves its row as refused; `rules.rs` proves that tag.remark then arms it again as a new act.
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert_eq!((pay_words(&receipts), refusals.len()), (vec![words::READING_REFUSED], 0), "the firing ends done in tag.reading_refused: {receipts:?} {refusals:?}");
    assert!(observations(&mut vault).is_empty(), "and nothing is saved");
    assert_eq!(armed(&mut vault).armed.len(), 1, "the turn is still owed its reading, by the next sweep");
    // The same answer to a person's tag.turn (a new act) ends in tag.output_refused, and the refusal names the fault.
    let by_hand = |vault: &mut Vault| refused(vault.owner_answer(verbs::TURN, &TurnArgs { turn: first.clone(), held: None }, home()));
    let outside = by_hand(&mut vault);
    assert_eq!((outside.word.clone(), outside.why.contains("BadOffsets")), (words::OUTPUT_REFUSED, true), "a span outside the text ends in tag.output_refused: {outside:?}");
    assert!(observations(&mut vault).is_empty(), "and nothing is saved");
    // A label over the bound: 65 bytes are refused, and the refusal names the key that bounds a label.
    let labelled = |bytes: usize| Value::Text(SPANS.replace(r#""label":"place""#, &format!(r#""label":"{}""#, "p".repeat(bytes))));
    set(&mut vault, tagger::ANSWER, labelled(65));
    let over = by_hand(&mut vault);
    assert_eq!((over.word.clone(), over.why.contains("BadLabel"), over.why.contains("tag.label.max_bytes = 64")), (words::OUTPUT_REFUSED, true, true), "a label over the bound ends in tag.output_refused: {over:?}");
    assert!(observations(&mut vault).is_empty(), "and nothing is saved");
    // A label of exactly the bound is inside it.
    set(&mut vault, tagger::ANSWER, labelled(64));
    assert_eq!(tag_now(&mut vault, &first).outcome, Outcome::Saved, "a label of 64 bytes is saved");
}

/// Sentence 8, the money half, AS THE SERVING PACK STANDS (request MW-1): the tag slot bound to an offer paid by
/// use alone. The serving pack carries no paid request inside its act yet and passes the offer over, so no hold
/// is asked and none is refused: what is seen is that no request leaves, nothing is saved and the turn stays armed.
#[test]
fn with_the_tag_slot_bound_to_an_offer_paid_by_use_no_request_leaves_no_observation_is_written_and_the_turn_stays_armed() {
    let mut vault = vault();
    tagger::bind_offers(&mut vault, &[tagger::PAID_OFFER.to_string()]);
    let first = turn(&mut vault, "t1", None, WORDS);
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert!(refusals.iter().any(|refusal| refusal.word == words::NO_TAGGER_HERE && refusal.why.contains("model.no_offer")), "MW-1: the firing ends as with no tagger: {refusals:?}");
    assert!(observations(&mut vault).is_empty(), "no observation is written");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 0, "no request left, so nothing was spent");
    assert_eq!(armed(&mut vault).armed.iter().map(|each| each.turn.clone()).collect::<Vec<_>>(), vec![first], "the turn stays armed");
}

/// The serving pack's `model.all_cooling`: the one offer of the tag slot rests after a rate limit.
#[test]
fn when_the_one_offer_of_the_tag_slot_rests_after_a_rate_limit_no_observation_is_written_and_the_turn_stays_armed() {
    let mut vault = vault();
    set(&mut vault, tagger::ANSWER, Value::Text("rate_limited".into()));
    let first = turn(&mut vault, "t1", None, WORDS);
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert!(refusals.iter().any(|refusal| refusal.word == words::TAGGER_REFUSED && refusal.why.contains("model.all_cooling")), "{refusals:?}");
    assert!(observations(&mut vault).is_empty(), "no observation is written");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "one request left, and it was not served");
    assert_eq!(armed(&mut vault).armed.iter().map(|each| each.turn.clone()).collect::<Vec<_>>(), vec![first], "the turn stays armed");
}

/// The port of the old `tagging/held.rs`: tags that came with an import land through the same checks, with no
/// tagger call; tags that break a rule for the turn's text change nothing.
#[test]
fn held_tags_of_an_import_land_through_the_same_checks_with_no_tagger_call() {
    let mut vault = vault();
    let turn = turn(&mut vault, "t1", None, WORDS);
    // Owed and still queued: the entry that hears armed the turn, and no reading has run.
    vault.tick_after(1_000);
    let held = |answer: String| TurnArgs { turn: turn.clone(), held: Some(pack_tagging::forms::HeldTags { model: "import-tagger-v0".into(), answer, sent: None }) };
    let outside = SPANS.replace(r#""start":24,"end":30"#, r#""start":24,"end":31"#);
    assert_eq!(refused(vault.owner_answer(verbs::TURN, &held(outside), home())).word, words::OUTPUT_REFUSED);
    assert_eq!(refused(vault.owner_answer(verbs::TURN, &held(r#"{"spans":[],"surprise":1}"#.into()), home())).word, words::OUTPUT_REFUSED, "a field outside the form refuses the answer");
    assert!(observations(&mut vault).is_empty(), "nothing is saved of refused tags");
    let landed: TurnOutput = vault.owner(verbs::TURN, &held(SPANS.into()), home());
    assert_eq!((landed.outcome, landed.mentions), (Outcome::Saved, 3));
    let envelope = read(&mut vault, &turn).turns.remove(0).observation.envelope;
    assert_eq!((envelope.made_by, envelope.model.as_str()), (MadeBy::Held, "import-tagger-v0"), "the envelope says what made them");
    // The firing that was on its way finds nothing owed: the held tags stand and no tagger is called.
    vault.ticks(8);
    assert_eq!(read(&mut vault, &turn).turns.len(), 1, "the held tags stand after the firing that was due");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 0, "no tagger was called");
    // Tags sent with the list of the messages they were read from: they land only when they read the turn's text.
    let second = turn_and_message(&mut vault, "t2", None, WORDS, home());
    vault.tick_after(1_000);
    let with_sent = |text: &str| TurnArgs {
        turn: second.0.clone(),
        held: Some(pack_tagging::forms::HeldTags { model: "import-tagger-v0".into(), answer: SPANS.into(), sent: Some(vec![pack_tagging::forms::SentMessage { message: second.1.clone(), text: text.into() }]) }),
    };
    assert_eq!(refused(vault.owner_answer(verbs::TURN, &with_sent("Marguerite met Jonas in Porto!"), home())).word, words::HELD_TEXT_UNREAD, "tags read from other text than the turn shows");
    let landed: TurnOutput = vault.owner(verbs::TURN, &with_sent(WORDS), home());
    assert_eq!(landed.outcome, Outcome::Saved);
    assert_eq!(observations(&mut vault).len(), 2);
}

/// The rewrite of the old `tagging/reconciler/older_sets.rs`: the job finds an observation made by an older tagger.
#[test]
fn tag_remark_arms_a_turn_whose_observation_was_made_by_another_tagger_than_the_tag_slots_now() {
    let mut vault = vault();
    let turn = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    assert_eq!(read(&mut vault, &turn).turns[0].observation.envelope.model, tagger::MODEL);
    vault.tick_after(86_400_000);
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "a day later, under the same tagger, nothing is read again");
    tagger::bind(&mut vault, &[tagger::OTHER_MODEL]);
    vault.tick_after(86_400_000);
    vault.ticks(8);
    assert_eq!(read(&mut vault, &turn).turns[0].observation.envelope.model, tagger::OTHER_MODEL, "the next run arms it, and the new tagger's observation replaces the old one");
    assert_eq!(observations(&mut vault).len(), 1);
}

/// A body under this pack's declaration whose `tag.forget` answers a batch that names a row of Memory's: the
/// table of the key it is asked with says which (an entity is deleted; a claim or an edge is put).
struct Rogue(core_pack_api::Declaration);

impl core_pack_api::CompiledBody for Rogue {
    fn pin(&self) -> core_pack_api::Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &core_pack_api::ActContext, _view: &dyn core_pack_api::rows::store::View, input: &[u8], _core: &dyn core_pack_api::CoreCalls) -> Result<core_pack_api::Answer, core_pack_api::base::register::Refusal> {
        use core_pack_api::rows::store::{Batch, Draft};
        // Its jobs and the entry that hears answer nothing: only tag.forget is turned.
        if *name != verbs::FORGET {
            return Ok(Default::default());
        }
        let verb = self.0.verbs.iter().find(|verb| verb.name == *name).expect("a verb of the declaration");
        let asked: ForgetArgs = postcard::from_bytes(&core_pack_api::read_input(verb, &cx.place, input)?.args).expect("the test's arguments");
        let batch = if asked.turn.table == TABLE_ENTITY { Batch::new().delete(asked.turn.clone()) } else { Batch::new().put(Draft::of(asked.turn.clone(), kinds::OBSERVATION, cx.place, &())) };
        Ok(core_pack_api::Answer { output: postcard::to_allocvec(&ForgetOutput { turn: asked.turn, dropped: true }).expect("plain data"), batch, ..Default::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &core_pack_api::ActContext, _view: &dyn core_pack_api::rows::store::View, _point: &core_pack_api::HookPoint) -> Result<Vec<core_pack_api::HookOutcome>, core_pack_api::base::register::Refusal> {
        Ok(Vec::new())
    }
}

#[test]
fn a_batch_of_this_pack_that_names_a_claim_an_entity_or_an_edge_is_refused_by_the_gate_and_it_deletes_only_its_own_rows() {
    // The pack's own body: tag.forget drops the observation, and the turn and its message stand.
    let mut vault = vault();
    set(&mut vault, keys::ON, Value::Bool(false));
    let (turn, message) = turn_and_message(&mut vault, "t1", None, WORDS, home());
    tag_now(&mut vault, &turn);
    let forgot: ForgetOutput = vault.owner(verbs::FORGET, &ForgetArgs { turn: turn.clone() }, home());
    assert!(forgot.dropped);
    let own: Vec<String> = vault.stored_rows().into_iter().map(|(key, _)| key.table.to_string()).filter(|table| table.starts_with("tag.")).collect();
    assert_eq!(own, vec![kinds::PASSED_OVER.to_string()], "of its own tables only the row that keeps the job from the forgotten turn stands");
    vault.reopen();
    assert!(read(&mut vault, &turn).turns.is_empty(), "and the observation is out of the reads");
    let stored: Vec<RowKey> = vault.stored_rows().into_iter().map(|(key, _)| key).collect();
    assert!(stored.contains(&turn) && stored.contains(&message), "the turn and its message stand");
    vault.reopen();
    // The declared undo of tag.forget: a row the pack deleted itself can be made again at its key.
    assert_eq!(tag_now(&mut vault, &turn).outcome, Outcome::Saved, "tag.turn after tag.forget observes the turn again");
    assert_eq!(read(&mut vault, &turn).turns.len(), 1);
    // The same declaration over a body that names Memory's rows: the Gate refuses each batch whole.
    let build = Build::default().with_pack(talk::declaration(), talk::body()).with_pack(pack_tagging::declaration(), Rogue(pack_tagging::declaration()));
    let mut vault = Vault::open(build);
    vault.install(&talk::declaration());
    vault.install(&pack_tagging::declaration());
    let turn = turn_at(&mut vault, "t1", None, WORDS, home());
    let claim = RowKey::new(TABLE_CLAIM, turn.key.clone());
    let edge = RowKey::new(TABLE_EDGE, turn.key.clone());
    let gates_words: Vec<String> = [turn.clone(), claim.clone(), edge.clone()].iter().map(|named| refused(vault.owner_answer(verbs::FORGET, &ForgetArgs { turn: named.clone() }, home())).word.to_string()).collect();
    assert_eq!(gates_words, vec!["gate.not_your_table"; 3], "the Gate's own word for a delete of an entity, a put of a claim and a put of an edge");
    let stored: Vec<RowKey> = vault.stored_rows().into_iter().map(|(key, _)| key).collect();
    assert!(stored.contains(&turn), "the entity stands");
    assert!(!stored.contains(&claim) && !stored.contains(&edge), "no claim and no edge was written");
}

/// What three packs lean on: a pack that hears `tag.observation` is told of an observation when it is written,
/// is given its row by its own view, and reads it through `tag.read` with the key it was told.
#[test]
fn another_pack_that_hears_tag_observation_is_told_of_it_and_reads_it_through_tag_read_with_the_heard_key() {
    let mut vault = Vault::open(build().with_pack(listener::declaration(), listener::body()));
    install(&mut vault);
    vault.install(&listener::declaration());
    vault.never_ask_for_reversible_work();
    let turn = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    let told: Vec<(Vec<u8>, u32)> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == listener::TOLD).map(|(key, row)| (key.key, row.read::<u32>().expect("a count"))).collect();
    assert_eq!(told, vec![(turn.key.clone(), 3)], "the hearer was told once, and tag.read answered it the observation of the turn");
}

/// The old rule of `tagging/input.rs`: a turn that is absent, deleted or archived owes nothing.
#[test]
fn a_turn_the_owner_archived_owes_nothing_and_its_observation_leaves_the_reads_at_the_next_tick() {
    let mut vault = vault();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    assert_eq!(read(&mut vault, &first).turns.len(), 1);
    let archive = Name::new("memory.archive");
    let asked = vault.owner_frame(archive.clone(), ActInput { place: Some(home()), args: postcard::to_allocvec(&first).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(asked, &archive);
    vault.ticks(8);
    assert!(read(&mut vault, &first).turns.is_empty(), "the observation of an archived turn is out of the reads");
    assert!(armed(&mut vault).armed.is_empty(), "and nothing waits for it");
    assert_eq!(stored_in(&mut vault, &kinds::CURRENT), 0, "no row of the pack names a current observation for it");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "the tagger was not asked again");
    // A day later the job's own run of tag.remark does not arm it: an archived turn is not among the turns it walks.
    let (receipts, refusals) = { vault.machine.later(86_400_000); vault.ticks_and_refusals(4) };
    assert!(receipts.iter().any(|receipt| receipt.verb == verbs::REMARK) && receipts.iter().all(|receipt| receipt.verb != verbs::PAY) && refusals.is_empty(), "tag.remark ran and no firing followed: {receipts:?} {refusals:?}");
    assert!(armed(&mut vault).armed.is_empty() && stored_in(&mut vault, &kinds::ARMED) == 0, "nothing is armed for the archived turn");
}

/// The old rule of `tagging/tags.rs`: saved tags are read only while the text they were read from reads, the turn
/// and every message of it.
#[test]
fn an_observation_is_not_answered_once_a_message_it_was_read_from_is_deleted() {
    let mut vault = vault();
    set(&mut vault, keys::ON, Value::Bool(false));
    let (turn, message) = turn_and_message(&mut vault, "t1", None, WORDS, home());
    tag_now(&mut vault, &turn);
    assert_eq!(read(&mut vault, &turn).turns.len(), 1);
    let delete = Name::new("memory.delete");
    let asked = vault.owner_frame(delete.clone(), ActInput { place: Some(home()), args: postcard::to_allocvec(&message).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(asked, &delete);
    assert!(read(&mut vault, &turn).turns.is_empty(), "the observation of a turn whose message is gone is not answered");
}

/// MR-11, today: the serving pack's fill, held first, is asked a second time; this turns back to one ask when the
/// Gate lets a callee mark its kind nameable.
/// Need G10, as the core stands: with no row of the Owner's about asking, a firing of `tag.pay` waits at its call
/// of `model.tag` for the Owner's yes. Nothing is lost by the wait: after the yes the turn is observed, once, by
/// one call (TAG-N10: the serving pack's own attempt goes under the same yes).
#[test]
fn today_with_no_row_of_the_owners_a_reading_waits_for_his_yes_at_model_tag_and_after_it_the_turn_is_observed_once_by_one_call() {
    let mut vault = vault_as_installed();
    turn(&mut vault, "t1", None, WORDS);
    vault.ticks_and_refusals(4);
    assert!(observations(&mut vault).is_empty(), "nothing is saved before the Owner's yes");
    assert_eq!(vault.open_asks().len(), 1, "one ask on the Owner's list for the one reading");
    assert_eq!(armed(&mut vault).armed.len(), 1, "the turn stays armed while it waits");
    // TAG-N10, MENDED in the core: his yes runs the held model.tag, and the one-way attempt its body makes goes
    // under the same yes. MR-11 today: the serving pack's fill is asked a second time; after that yes, one
    // observation by one call.
    let (_, refusals) = both_yeses_today(&mut vault);
    assert!(refusals.iter().all(|refusal| refusal.word.as_str() != "gate.nested_act_held"), "TAG-N10: model.tag is not refused after the yes: {refusals:?}");
    assert_eq!(observations(&mut vault).len(), 1, "TAG-N10: the turn is observed once after the yes");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "TAG-N10: one request reached the tagger");
    assert_eq!(armed(&mut vault).armed.len(), 0, "the turn is no longer armed");
}

/// MR-11, today: the serving pack's fill, held first, is asked a second time; this turns back to one ask when the
/// Gate lets a callee mark its kind nameable.
/// The old rule of the settle: an answer settles against the text it tagged. A turn edited while its reading
/// waits for the Owner's yes never gets the tags of its earlier text under the fingerprint of its new text: the
/// act that runs again is refused at `model.tag` (its request changed) at every try, so the firing ends done in
/// `tag.reading_refused` and leaves its row as refused. The reading of the text as it is now is a new act, armed
/// by the next run of `tag.remark` and by nothing else: the edit, heard after the firing ended, leaves the row.
#[test]
fn today_a_turn_edited_while_its_reading_waits_gets_no_observation_of_its_earlier_text() {
    let mut vault = vault_as_installed();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks_and_refusals(4);
    assert_eq!(vault.open_asks().len(), 1, "the reading waits for the Owner");
    write_message(&mut vault, "t1", &first, "Marguerite saw Jonas in Lisbon", home());
    both_yeses_today(&mut vault);
    assert!(read(&mut vault, &first).turns.is_empty(), "nothing is saved of an answer made for the earlier text");
    // TAG-N10, mended in the core: the yes pays the one request the Owner was shown (the earlier text), once;
    // nothing of its answer is saved (above). OPEN, noted for the contract: a pack has no way to end its own held act.
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "open: after an edit the earlier text is sent and its answer dropped");
}

/// Sentence 4 for a turn that still WAITS for its first reading when it is edited: the entry that hears writes
/// its row again and does not arm it again; the firing that is on its way reads the turn as it is then.
#[test]
fn a_turn_edited_while_it_still_waits_for_its_reading_is_read_from_its_new_text_and_nothing_stays_armed() {
    let mut vault = vault();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.tick_after(1_000);
    assert_eq!(armed(&mut vault).armed.len(), 1, "armed, not read yet");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 0);
    let message = write_message(&mut vault, "t1", &first, "Marguerite saw Jonas in Lisbon", home());
    vault.ticks(8);
    let observed = read(&mut vault, &first).turns.remove(0);
    assert_eq!(observed.state, Freshness::Current, "the reading is of the text as it reads now");
    let sent = TagRequest { turn: to_hex(&first.key), messages: vec![TagMessage { id: to_hex(&message.key), text: "Marguerite saw Jonas in Lisbon".into() }], context: Vec::new(), following: Vec::new(), speaker: Some("A".into()) };
    assert_eq!(observed.observation.envelope.input_hash, pack_tagging::input::fingerprint(&sent));
    assert!(armed(&mut vault).armed.is_empty(), "nothing stays armed");
    assert!(stored_in(&mut vault, &tagger::CALLS) <= 2, "the tagger was asked for the new text, at most once more when the change was heard after the reading");
}
