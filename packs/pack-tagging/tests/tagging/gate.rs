//! The sentences of the pack's gate, one test each, named as the sentence; and the four every pack owes.

use crate::standins::{listener, tagger, talk};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::rows::memory::{RecordBody};
use pack_tagging::forms::{MadeBy, Observation, Outcome, ReadArgs, ReadOutput, Reading, StatusArgs, StatusOutput, TurnArgs, TurnOutput};
use pack_tagging::{kinds, verbs, words};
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

fn build() -> Build {
    with_tagging(Build::default().with_pack(talk::declaration(), talk::body()))
}

fn with_tagging(build: Build) -> Build {
    build
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(tagger::declaration(), tagger::body())
        .with_pack(pack_tagging::declaration(), pack_tagging::body())
}

/// Install the linked packs, then put the serving pack's catalogue and the tagger's answer.
fn install(vault: &mut Vault) {
    install_at(vault, &[home(), elsewhere(), core_vault::log::log_place()]);
}

fn vault_without_catalogue() -> Vault {
    let mut vault = Vault::open(build());
    install_at(&mut vault, &[]);
    vault.never_ask_for_reversible_work();
    vault
}

fn install_at(vault: &mut Vault, catalogues: &[Place]) {
    for declaration in vault.build.compiled.clone() {
        vault.install(&declaration);
    }
    for &place in catalogues {
        tagger::catalogue_at(vault, place);
    }
    set(vault, tagger::ANSWER, Value::Text(SPANS.into()));
}

pub(crate) fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
}

/// The stand-in writes the text on the turn itself, so a reading in a different place
/// can follow it by key even where a scan would not show its messages.
fn turn_at(
    vault: &mut Vault,
    origin: &str,
    follows: Option<&RowKey>,
    text: &str,
    place: Place,
) -> RowKey {
    use core_pack_api::rows::conversation::TurnId;
    let follows = follows.map(|row| TurnId(pack_talk::kept_forms::own_id(&row.key).unwrap()));
    let args = talk::PostTurn {
        origin: origin.into(),
        author: None,
        follows,
        text: text.into(),
        message: None,
    };
    let (key, _): (RowKey, Option<RowKey>) = vault.owner(talk::POST_TURN, &args, place);
    key
}

pub(crate) fn turn(vault: &mut Vault, origin: &str, follows: Option<&RowKey>, text: &str) -> RowKey {
    turn_at(vault, origin, follows, text, home())
}

fn turn_and_message(vault: &mut Vault, origin: &str, text: &str) -> (RowKey, RowKey) {
    let args = talk::PostTurn {
        origin: origin.into(),
        author: None,
        follows: None,
        text: String::new(),
        message: Some(text.into()),
    };
    let (key, message): (RowKey, Option<RowKey>) = vault.owner(talk::POST_TURN, &args, home());
    (key, message.expect("the message of the turn"))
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
    armed_at(vault, home())
}

fn armed_at(vault: &mut Vault, place: Place) -> StatusOutput {
    asked(vault, None, verbs::STATUS, &StatusArgs::default(), place)
}

/// The words the firings of `tag.pay` ended in, in order (the job's own receipts about a try carry none).
pub(crate) fn pay_words(receipts: &[core_gate::Receipt]) -> Vec<Name> {
    receipts.iter().filter(|receipt| receipt.verb == verbs::PAY && receipt.end == ReceiptEnd::Applied).filter_map(|receipt| receipt.word.clone()).collect()
}

pub(crate) fn tag_now(vault: &mut Vault, turn: &RowKey) -> TurnOutput {
    vault.owner(verbs::TURN, &TurnArgs { turn: turn.clone(), held: None }, home())
}

#[test]
fn keeper_turn_emits_side_a_for_human_side_b_for_agent_and_none_for_unproved() {
    use core_pack_api::decls::grant::{Holder, Reach};
    use pack_tagging::talk::to_hex;
    use serde_json::json;

    let mut vault = vault();
    let agent = vault.let_in_agent("Scribe", Some(home()));
    vault.name_agent(agent.person);
    vault.give(
        Holder::person(agent.person),
        None,
        &[talk::POST_TURN],
        Reach::At(home()),
    );

    let mut expected = Vec::new();
    for (origin, writer, author, speaker) in [
        ("human", None, None, Some(json!("A"))),
        ("agent", Some(agent.key), None, Some(json!("B"))),
        ("import", None, Some(agent.person.0), None),
    ] {
        let args = talk::PostTurn {
            origin: origin.into(),
            author,
            follows: None,
            text: WORDS.into(),
            message: None,
        };
        let (turn, _): (RowKey, Option<RowKey>) =
            vault.done_by(writer, talk::POST_TURN, &args, home());
        assert_eq!(tag_now(&mut vault, &turn).outcome, Outcome::Saved);
        expected.push((to_hex(&turn.key), speaker));
    }

    let requests: Vec<serde_json::Value> = vault
        .rows_of::<(Id, String)>(&tagger::CALLS)
        .into_iter()
        .map(|(_, sent)| serde_json::from_str(&sent).expect("tag request"))
        .collect();
    for (turn, speaker) in expected {
        let request = requests
            .iter()
            .find(|request| request["turn"] == turn)
            .expect("the tagger received this turn");
        assert_eq!(request.get("speaker"), speaker.as_ref(), "turn {turn}");
    }
}

#[test]
fn imported_session_ingest_turns_omit_speaker_side() {
    use core_pack_api::rows::conversation::ConversationId;
    use pack_tagging::talk::to_hex;
    use pack_talk::session::{IngestSession, Ingested};
    use serde_json::json;

    let build = Build::default().with_pack(pack_talk::declaration(), pack_talk::body());
    let mut vault = Vault::open(with_tagging(build));
    install(&mut vault);
    vault.never_ask_for_reversible_work();

    let parts = json!([{"kind": "text", "text": WORDS}]);
    let messages = vec![
        json!({"messageId": "one", "role": "user", "parts": parts}),
        json!({"messageId": "two", "role": "assistant", "speakerId": "bot", "parts": parts}),
        json!({"messageId": "three", "parts": parts}),
    ];
    let session = IngestSession {
        source: "local:tagging".into(),
        native_session: "chat".into(),
        raw: serde_json::to_vec(&messages).unwrap(),
        messages,
        ..IngestSession::default()
    };
    let kept: Ingested = asked(
        &mut vault,
        None,
        pack_talk::verbs::SESSION_INGEST,
        &session,
        home(),
    );
    let mut expected = std::collections::BTreeMap::new();
    for (association, message) in kept.associations.iter().zip(&session.messages) {
        let (turn, _) = association.keys(ConversationId(kept.conversation));
        assert_eq!(tag_now(&mut vault, &turn).outcome, Outcome::Saved);
        expected.insert(to_hex(&turn.key), message);
    }
    assert_eq!(expected.len(), session.messages.len());

    for (_, sent) in vault.rows_of::<(Id, String)>(&tagger::CALLS) {
        let request: serde_json::Value = serde_json::from_str(&sent).expect("tag request");
        let turn = request["turn"].as_str().expect("turn id");
        let message = expected.remove(turn).expect("an imported turn");
        assert!(request.get("speaker").is_none(), "turn {turn}");
        assert_eq!(request["imported"], true);
        assert_eq!(request.get("role"), message.get("role"));
        assert_eq!(request.get("speaker_id"), message.get("speakerId"));
    }
    assert!(expected.is_empty(), "the tagger received every imported turn");
}

#[test]
fn shipped_labels_and_relations_defaults_are_non_empty_and_map_person_to_people_person() {
    use core_gate::core_body::part_a::setting::READ;
    use core_pack_api::decls::setting::{Source, ValueInForce};
    use pack_tagging::keys;

    let mut vault = vault_as_installed();
    let declaration = pack_tagging::declaration();
    let mut default_map = |key: Name| {
        let declared = declaration.keys.iter().find(|k| k.name == key).unwrap();
        let installed: ValueInForce = vault.owner(READ, &key, home());
        assert_eq!(installed.source, Source::Default);
        assert_eq!(installed.value, declared.default);
        let Value::Map(map) = installed.value else {
            panic!("{key} must be a map");
        };
        map
    };
    let labels = default_map(keys::LABELS);
    assert_eq!(labels["person"].as_text(), Some("people.person"));
    assert_eq!(labels["organization"].as_text(), Some("org"));
    for kind in ["place", "project", "tool", "topic", "date", "preference"] {
        assert_eq!(labels[kind].as_text(), Some(kind));
    }
    let relations = default_map(keys::RELATIONS);
    for predicate in [
        "works_at",
        "lives_in",
        "knows",
        "prefers",
        "uses",
        "part_of",
        "authored_by",
        "related_to",
    ] {
        assert_eq!(relations[predicate].as_text(), Some(predicate));
    }
}

#[test]
fn tag_hears_a_kept_turn_and_a_later_message_revision_from_talk() {
    use core_pack_api::rows::conversation::ConversationId;
    use pack_talk::session::{IngestSession, Ingested};
    use serde_json::json;

    let build = Build::default().with_pack(pack_talk::declaration(), pack_talk::body());
    let mut vault = Vault::open(with_tagging(build));
    install(&mut vault);
    vault.never_ask_for_reversible_work();
    let ingest = |vault: &mut Vault, text: &str| {
        let message = json!({
            "messageId": "one", "platformSource": "local", "conversationId": "chat",
            "role": "assistant", "speakerId": "speaker", "content": text,
            "parts": [{"kind": "text", "text": text}]
        });
        let session = IngestSession {
            source: "local:tagging".into(),
            native_session: "chat".into(),
            raw: json!([message]).to_string().into_bytes(),
            messages: vec![message],
            ..IngestSession::default()
        };
        let kept: Ingested = asked(vault, None, pack_talk::verbs::SESSION_INGEST, &session, home());
        kept.associations[0].keys(ConversationId(kept.conversation))
    };

    let (turn, message) = ingest(&mut vault, WORDS);
    vault.tick_after(1_000);
    assert_eq!(armed(&mut vault).armed[0].turn, turn);
    vault.ticks(8);
    let first = read(&mut vault, &turn).turns.remove(0).observation;
    assert_eq!(first.mentions.len(), 3);

    // A correction writes a new message, not a new turn. Only hearing the message can rearm it.
    let (same, revised) = ingest(&mut vault, "Marguerite met Jonas in Lisbon today");
    assert_eq!(same, turn);
    assert_ne!(revised, message);
    vault.tick_after(1_000);
    assert_eq!(armed(&mut vault).armed[0].turn, turn);
    vault.ticks(8);
    let next = read(&mut vault, &turn).turns.remove(0).observation;
    assert_ne!(first.envelope.input_hash, next.envelope.input_hash);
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
    let second = turn_and_message(&mut vault, "t2", WORDS);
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

/// What three packs lean on: a pack that hears `tag.observation` is told of an observation when it is written,
/// is given its row by its own view, and reads it through `tag.read` with the key it was told.
#[test]
fn another_pack_that_hears_tag_observation_is_told_of_it_and_reads_it_through_tag_read_with_the_heard_key() {
    let mut vault = Vault::open(build().with_pack(listener::declaration(), listener::body()));
    install(&mut vault);
    vault.never_ask_for_reversible_work();
    let turn = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    let told: Vec<(Vec<u8>, u32)> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == listener::TOLD).map(|(key, row)| (key.key, row.read::<u32>().expect("a count"))).collect();
    assert_eq!(told, vec![(turn.key.clone(), 3)], "the hearer was told once, and tag.read answered it the observation of the turn");
}

/// Good defaults B15 (28 Dec 2026): with no tagger that can serve the tag slot (the serving pack installed, its
/// catalogue empty: `model.offers` refuses `model.no_offer`), a heard turn is put for the sweep and no `tag.pay`
/// firing is armed for it: nothing is owed, nothing fires, the tagger is asked nothing. Once a tagger is bound, the
/// sweep (`tag.remark`) arms the turn and it is read.
#[test]
fn with_no_tagger_that_can_serve_a_heard_turn_arms_no_firing_and_the_sweep_arms_it_once_one_can() {
    let mut vault = Vault::open(build());
    for declaration in vault.build.compiled.clone() {
        vault.install(&declaration);
    }
    // As in [`vault`]: the firing's call of `model.tag` would wait for the Owner (need G10) without this row.
    vault.never_ask_for_reversible_work();
    set(&mut vault, tagger::ANSWER, Value::Text(SPANS.into()));
    let first = turn(&mut vault, "t1", None, WORDS);
    let (receipts, _) = vault.ticks_and_refusals(8);
    assert!(pay_words(&receipts).is_empty(), "no tag.pay fired: {receipts:?}");
    assert!(receipts.iter().all(|receipt| receipt.verb != verbs::PAY), "no firing of tag.pay at all: {receipts:?}");
    let owed: Vec<RowKey> = armed(&mut vault).armed.into_iter().map(|each| each.turn).collect();
    assert_eq!(owed, vec![first.clone()], "the turn still owes its reading, and waits for the sweep");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 0, "the tagger was asked nothing");
    assert_eq!(stored_in(&mut vault, &kinds::ARMED), 1, "the turn's one row");

    // A tagger is bound: the sweep arms the turn, and it is read.
    for place in [home(), elsewhere(), core_vault::log::log_place()] {
        tagger::catalogue_at(&mut vault, place);
    }
    let _: pack_tagging::forms::Marked = vault.owner(verbs::REMARK, &(), home());
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "read once a tagger can serve");
    assert_eq!(read(&mut vault, &first).turns.len(), 1, "its observation stands");
}

/// Run the daily job rather than a person's `tag.remark`, which sees only the caller's place.
fn sweep(vault: &mut Vault) -> Vec<core_gate::Receipt> {
    vault.machine.later(86_400_000);
    let receipts = vault.ticks(8);
    assert!(receipts.iter().any(|r| r.verb == verbs::REMARK && r.end == ReceiptEnd::Applied));
    receipts
}

#[test]
fn tagger_bound_only_at_turns_place_arms_on_hearing_and_sweep_without_log_place_catalogue() {
    let mut vault = vault_without_catalogue();
    tagger::catalogue_at(&mut vault, home());
    let first = turn(&mut vault, "t1", None, WORDS);
    assert_eq!(pay_words(&vault.ticks(8)), vec![words::SAVED]);
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1);
    assert_eq!(read(&mut vault, &first).turns.len(), 1);

    let second = turn_at(&mut vault, "t2", None, WORDS, elsewhere());
    let receipts = vault.ticks(8);
    assert!(receipts.iter().all(|r| r.verb != verbs::PAY));
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1);
    assert_eq!(armed_at(&mut vault, elsewhere()).armed[0].turn, second);

    tagger::catalogue_at(&mut vault, elsewhere());
    assert_eq!(pay_words(&sweep(&mut vault)), vec![words::SAVED]);
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 2);
    assert!(observations(&mut vault).iter().any(|(key, _)| *key == second.key));
}

#[test]
fn tag_remark_arms_only_places_with_an_able_tagger_when_mixed() {
    let mut vault = vault_without_catalogue();
    let first = turn(&mut vault, "t1", None, WORDS);
    let second = turn_at(&mut vault, "t2", None, WORDS, elsewhere());
    assert!(vault.ticks(8).iter().all(|r| r.verb != verbs::PAY));
    assert_eq!(armed(&mut vault).armed[0].turn, first);
    assert_eq!(armed_at(&mut vault, elsewhere()).armed[0].turn, second);

    tagger::catalogue_at(&mut vault, home());
    let receipts = sweep(&mut vault);
    assert!(receipts.iter().all(|r| r.verb != verbs::PAY || r.place != elsewhere()));
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1);
    assert_eq!(read(&mut vault, &first).turns.len(), 1);
    assert_eq!(armed_at(&mut vault, elsewhere()).armed[0].turn, second);
}
