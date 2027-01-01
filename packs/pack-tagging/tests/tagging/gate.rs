use crate::conversation::{self, Turn};
use crate::standins::{ANSWER, CALLS, TOLD, bind, listener, tagger};
use core_gate::{Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::{ConversationId, TurnId};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_tagging::forms::{
    HeldTags, MadeBy, Marked, Outcome, ReadArgs, ReadOutput, Reading, SentMessage, StatusArgs,
    StatusOutput, TurnArgs, TurnOutput,
};
use pack_tagging::talk::to_hex;
use pack_tagging::{kinds, verbs, words};
use pack_talk::session::{IngestSession, Ingested};
use proofs_host::{Build, Vault, decode, done, refused};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

pub(crate) const WORDS: &str = "Marguerite met Jonas in Lisbon";
/// Fixed spans over [`WORDS`]: two people, a place, one relation, a mood, a named stack.
pub(crate) const SPANS: &str = r#"{"spans":[{"message":0,"start":0,"end":10,"label":"person","confidence":0.9},{"message":0,"start":15,"end":20,"label":"person","confidence":0.8},{"message":0,"start":24,"end":30,"label":"place","confidence":0.7}],"links":[],"vad":{"valence":0.2,"arousal":0.3,"dominance":0.4},"relations":[{"head":0,"tail":1,"label":"met","confidence":0.6}],"stack_sha16":"0123456789abcdef"}"#;

pub(crate) fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("tag.tests"), &[b"home"]))
}

pub(crate) fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("tag.tests"), &[b"elsewhere"]))
}

fn build() -> Build {
    let (declaration, body) = conversation::keeper();
    Build::default().with_pack(declaration, body)
}

fn places() -> [Place; 3] {
    [home(), elsewhere(), core_vault::log::log_place()]
}

fn open(build: Build, catalogues: &[Place]) -> Vault {
    let slot = tagger();
    let mut v = Vault::open(
        build
            .with_pack(
                pack_model_routing::declaration(),
                pack_model_routing::body(),
            )
            .with_pack(slot.declaration.clone(), slot)
            .with_pack(pack_tagging::declaration(), pack_tagging::body()),
    );
    for d in v.build.compiled.clone() {
        v.install(&d);
    }
    for &place in catalogues {
        bind(&mut v, place);
    }
    v.put_setting(ANSWER, Value::Text(SPANS.into()));
    v.never_ask_for_reversible_work();
    v
}

pub fn vault() -> Vault {
    open(build(), &places())
}

pub fn turn(v: &mut Vault, label: &str, text: &str) -> RowKey {
    Turn::new(label, text).post(v, None, home()).turn
}

pub fn stored_in(v: &mut Vault, table: Name) -> usize {
    v.rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == table)
        .count()
}

pub fn read(v: &mut Vault, turn: &RowKey) -> ReadOutput {
    v.owner_at(
        verbs::READ,
        &ReadArgs {
            turns: vec![turn.clone()],
        },
        home(),
    )
}

pub fn armed(v: &mut Vault, place: Place) -> Vec<(RowKey, Reading)> {
    let status: StatusOutput = v.owner_at(verbs::STATUS, &StatusArgs::default(), place);
    status
        .armed
        .into_iter()
        .map(|row| (row.turn, row.reading))
        .collect()
}

pub fn pay_words(receipts: &[Receipt]) -> Vec<Name> {
    receipts
        .iter()
        .filter(|r| r.verb == verbs::PAY && r.end == ReceiptEnd::Applied)
        .filter_map(|r| r.word.clone())
        .collect()
}

pub fn held(turn: &RowKey, answer: &str) -> TurnArgs {
    TurnArgs {
        turn: turn.clone(),
        held: Some(HeldTags {
            model: "import-tagger-v0".into(),
            answer: answer.into(),
            sent: None,
        }),
    }
}

fn tag_now(v: &mut Vault, turn: &RowKey) -> Outcome {
    let tagged: TurnOutput = v.owner(
        verbs::TURN,
        &TurnArgs {
            turn: turn.clone(),
            held: None,
        },
        home(),
    );
    tagged.outcome
}

fn ingest(v: &mut Vault, messages: Vec<Json>) -> Vec<(RowKey, RowKey)> {
    let session = IngestSession {
        source: "local:tagging".into(),
        native_session: "chat".into(),
        raw: serde_json::to_vec(&messages).unwrap(),
        messages,
        ..Default::default()
    };
    let kept: Ingested = v.owner_at(pack_talk::verbs::SESSION_INGEST, &session, home());
    assert_eq!(kept.associations.len(), session.messages.len());
    kept.associations
        .iter()
        .map(|a| a.keys(ConversationId(kept.conversation)))
        .collect()
}

fn talk_vault() -> Vault {
    let talk = Build::default().with_pack(pack_talk::declaration(), pack_talk::body());
    open(talk, &places())
}

fn requests(v: &mut Vault) -> BTreeMap<String, Json> {
    let mut sent = BTreeMap::new();
    for (_, row) in v
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == CALLS)
    {
        let json = row.read::<String>().unwrap();
        let request: Json = serde_json::from_str(&json).unwrap();
        let turn = request["turn"].as_str().unwrap().to_owned();
        assert!(
            sent.insert(turn, request).is_none(),
            "two requests for one turn"
        );
    }
    sent
}

#[test]
fn speaker_side_requires_a_proved_writer() {
    use core_pack_api::decls::grant::{Holder, Reach};
    let mut v = vault();
    let agent = v.let_in_agent("Scribe", Some(home()));
    v.name_agent(agent.person);
    v.give(
        Holder::person(agent.person),
        None,
        &[conversation::POST],
        Reach::At(home()),
    );
    let expected = [
        ("human", None, None, Some(json!("A"))),
        ("agent", Some(agent), None, Some(json!("B"))),
        ("import", None, Some(agent.person.0), None),
    ]
    .map(|(label, who, author, speaker)| {
        let draft = Turn {
            author,
            ..Turn::new(label, WORDS)
        };
        let key = draft.post(&mut v, who, home()).turn;
        assert_eq!(tag_now(&mut v, &key), Outcome::Saved);
        (to_hex(&key.key), speaker)
    });
    let sent = requests(&mut v);
    assert_eq!(sent.len(), expected.len());
    for (turn, speaker) in expected {
        assert_eq!(sent[&turn].get("speaker"), speaker.as_ref(), "{turn}");
    }
}

#[test]
fn imported_session_ingest_turns_omit_speaker_side() {
    let mut v = talk_vault();
    let parts = json!([{"kind":"text","text":WORDS}]);
    let messages = vec![
        json!({"messageId":"one","role":"user","parts":parts}),
        json!({"messageId":"two","role":"assistant","speakerId":"bot","parts":parts}),
        json!({"messageId":"three","parts":parts}),
    ];
    let kept = ingest(&mut v, messages.clone());
    for (key, _) in &kept {
        assert_eq!(tag_now(&mut v, key), Outcome::Saved);
    }
    let mut sent = requests(&mut v);
    for ((turn, _), message) in kept.into_iter().zip(messages) {
        let request = sent.remove(&to_hex(&turn.key)).unwrap();
        assert!(request.get("speaker").is_none());
        assert_eq!(request["imported"], true);
        assert_eq!(request.get("role"), message.get("role"));
        assert_eq!(request.get("speaker_id"), message.get("speakerId"));
    }
    assert!(sent.is_empty());
}

#[test]
fn installed_defaults_translate_tags_to_memory_kinds() {
    use core_gate::core_body::part_a::setting::READ;
    use core_pack_api::decls::setting::{Source, ValueInForce};
    use pack_tagging::keys;
    let mut v = vault();
    let mut map = |key: Name| {
        let installed: ValueInForce = v.owner(READ, &key, home());
        assert_eq!(installed.source, Source::Default);
        let Value::Map(map) = installed.value else {
            panic!("{key} is not a map")
        };
        map
    };
    let labels = map(keys::LABELS);
    assert_eq!(labels["person"].as_text(), Some("people.person"));
    assert_eq!(labels["organization"].as_text(), Some("org"));
    for kind in ["place", "project", "tool", "topic", "date", "preference"] {
        assert_eq!(labels[kind].as_text(), Some(kind));
    }
    let relations = map(keys::RELATIONS);
    for relation in [
        "works_at",
        "lives_in",
        "knows",
        "prefers",
        "uses",
        "part_of",
        "authored_by",
        "related_to",
    ] {
        assert_eq!(relations[relation].as_text(), Some(relation));
    }
}

#[test]
fn a_message_revision_rearms_the_same_turn() {
    let mut v = talk_vault();
    let mut revise = |text: &str| {
        let message = json!({
            "messageId":"one","platformSource":"local","conversationId":"chat",
            "role":"assistant","speakerId":"speaker","content":text,
            "parts":[{"kind":"text","text":text}]
        });
        let (turn, message) = ingest(&mut v, vec![message]).remove(0);
        v.tick_after(1_000);
        assert_eq!(armed(&mut v, home())[0].0, turn);
        v.ticks(8);
        let obs = read(&mut v, &turn).turns.remove(0).observation;
        assert_eq!(obs.mentions.len(), 3);
        (turn, message, obs.envelope.input_hash)
    };
    let (turn, message, hash) = revise(WORDS);
    let (same, revised, next) = revise("Marguerite met Jonas in Lisbon today");
    assert_eq!(same, turn);
    assert_ne!(revised, message);
    assert_ne!(next, hash);
}

#[test]
fn reopening_preserves_pending_work_and_manual_retry_does_not_duplicate_records() {
    let mut v = vault();
    let key = turn(&mut v, "t1", WORDS);
    v.tick_after(1_000);
    assert_eq!(armed(&mut v, home()), [(key.clone(), Reading::First)]);
    assert_eq!(stored_in(&mut v, CALLS), 0);
    for _ in 0..2 {
        v.reopen();
        v.ticks(8);
        assert_eq!(stored_in(&mut v, CALLS), 1);
        assert_eq!(read(&mut v, &key).turns.len(), 1);
    }
    assert_eq!(tag_now(&mut v, &key), Outcome::Unchanged);
    assert_eq!(stored_in(&mut v, kinds::CURRENT), 1);
    assert_eq!(
        v.stored_rows()
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::OBSERVATION)
            .count(),
        1
    );
}

#[test]
fn read_and_status_enforce_both_place_and_context_visibility() {
    let mut v = vault();
    let ben = v.let_in("Ben", Some(elsewhere()));
    let first = turn(&mut v, "t1", WORDS);
    v.tick_after(1_000);
    assert_eq!(armed(&mut v, home()), [(first.clone(), Reading::First)]);
    v.ticks(8);
    assert_eq!(read(&mut v, &first).turns.len(), 1);
    // Ben can read his turn but not the one it follows.
    let next = Turn {
        follows: Some(TurnId(pack_talk::kept_forms::own_id(&first.key).unwrap())),
        ..Turn::new("t2", "Jonas stayed in Lisbon for a week!")
    };
    let own = next.post(&mut v, None, elsewhere()).turn;
    v.put_setting(ANSWER, Value::Text(r#"{"spans":[]}"#.into()));
    let third = turn(&mut v, "t3", "A third turn, armed and not yet read.");
    let alone = Turn::new("t4", "A turn that follows nothing.")
        .post(&mut v, None, elsewhere())
        .turn;
    v.tick_after(1_000);
    let turns = vec![first.clone(), own.clone(), third.clone(), alone.clone()];
    let pending = StatusArgs {
        turns: turns.clone(),
    };
    let all = ReadArgs { turns };
    let owners: StatusOutput = v.owner_at(verbs::STATUS, &pending, home());
    assert!(owners.armed.iter().any(|each| each.turn == third));
    refused(v.call_at(Some(ben), verbs::READ, &all, home()));
    refused(v.call_at(Some(ben), verbs::STATUS, &StatusArgs::default(), home()));
    let call = v.call_at(Some(ben), verbs::STATUS, &pending, elsewhere());
    let status: StatusOutput = decode(&done(call, &verbs::STATUS).0);
    let mut his: Vec<_> = status.armed.into_iter().map(|row| row.turn).collect();
    let mut expected = [own.clone(), alone.clone()];
    his.sort();
    expected.sort();
    assert_eq!(his, expected);
    v.ticks(8);
    for (place, mut expected) in [
        (home(), [first, third]),
        (elsewhere(), [own, alone.clone()]),
    ] {
        let seen: ReadOutput = v.owner_at(verbs::READ, &all, place);
        let mut ids: Vec<_> = seen.turns.into_iter().map(|t| t.turn).collect();
        ids.sort();
        expected.sort();
        assert_eq!(ids, expected);
    }
    let call = v.call_at(Some(ben), verbs::READ, &all, elsewhere());
    let seen: ReadOutput = decode(&done(call, &verbs::READ).0);
    assert_eq!(seen.turns.len(), 1);
    assert_eq!(seen.turns[0].turn, alone);
}

#[test]
fn held_tags_of_an_import_land_through_the_same_checks_with_no_tagger_call() {
    let mut v = vault();
    let first = turn(&mut v, "t1", WORDS);
    v.tick_after(1_000);
    for bad in [
        SPANS.replace(r#""start":24,"end":30"#, r#""start":24,"end":31"#),
        r#"{"spans":[],"surprise":1}"#.into(),
    ] {
        let bad = v.owner_answer(verbs::TURN, &held(&first, &bad), home());
        assert_eq!(refused(bad).word, words::OUTPUT_REFUSED);
        assert!(read(&mut v, &first).turns.is_empty());
    }
    assert_eq!(stored_in(&mut v, kinds::CURRENT), 0);
    let saved: TurnOutput = v.owner(verbs::TURN, &held(&first, SPANS), home());
    assert_eq!((saved.outcome, saved.mentions), (Outcome::Saved, 3));
    let envelope = read(&mut v, &first).turns.remove(0).observation.envelope;
    assert_eq!(
        (envelope.made_by, envelope.model.as_str()),
        (MadeBy::Held, "import-tagger-v0")
    );
    v.ticks(8);
    assert_eq!(read(&mut v, &first).turns.len(), 1);

    let second = Turn {
        message: Some(WORDS.into()),
        ..Turn::new("t2", "")
    }
    .post(&mut v, None, home());
    v.tick_after(1_000);
    let message = second.message.unwrap();
    let with_sent = |text: &str| {
        let mut tags = held(&second.turn, SPANS);
        tags.held.as_mut().unwrap().sent = Some(vec![SentMessage {
            message: message.clone(),
            text: text.into(),
        }]);
        tags
    };
    let wrong = with_sent("Marguerite met Jonas in Porto!");
    assert_eq!(
        refused(v.owner_answer(verbs::TURN, &wrong, home())).word,
        words::HELD_TEXT_UNREAD
    );
    let saved: TurnOutput = v.owner(verbs::TURN, &with_sent(WORDS), home());
    assert_eq!(saved.outcome, Outcome::Saved);
    assert_eq!(read(&mut v, &second.turn).turns.len(), 1);
    assert_eq!(stored_in(&mut v, kinds::CURRENT), 2);
    assert_eq!(stored_in(&mut v, CALLS), 0);
}

#[test]
fn another_pack_that_hears_tag_observation_is_told_of_it_and_reads_it_through_tag_read_with_the_heard_key()
 {
    let (d, listener) = listener();
    let mut v = open(build().with_pack(d, listener), &places());
    let first = turn(&mut v, "t1", WORDS);
    v.ticks(8);
    let told: Vec<_> = v
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == TOLD)
        .map(|(k, r)| (k.key, r.read::<u32>().unwrap()))
        .collect();
    assert_eq!(told, [(first.key, 3)]);
}

#[test]
fn manual_remark_rearms_an_unrouted_turn_after_binding() {
    let mut v = open(build(), &[]);
    let first = turn(&mut v, "t1", WORDS);
    assert!(v.ticks(8).iter().all(|r| r.verb != verbs::PAY));
    assert_eq!(armed(&mut v, home()), [(first.clone(), Reading::First)]);
    assert_eq!(stored_in(&mut v, CALLS), 0);
    assert_eq!(stored_in(&mut v, kinds::ARMED), 1);
    for place in places() {
        bind(&mut v, place);
    }
    let _: Marked = v.owner(verbs::REMARK, &(), home());
    v.ticks(8);
    assert_eq!(stored_in(&mut v, CALLS), 1);
    assert_eq!(read(&mut v, &first).turns.len(), 1);
}

fn sweep(v: &mut Vault) -> Vec<Receipt> {
    v.machine.later(86_400_000);
    let receipts = v.ticks(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == verbs::REMARK && r.end == ReceiptEnd::Applied)
    );
    receipts
}

#[test]
fn hearing_and_daily_sweep_route_each_place_without_a_log_catalogue() {
    for bound_at_start in [true, false] {
        let mut v = open(build(), &[]);
        if bound_at_start {
            bind(&mut v, home());
        }
        let first = turn(&mut v, "t1", WORDS);
        if bound_at_start {
            assert_eq!(pay_words(&v.ticks(8)), [words::SAVED]);
            assert_eq!(stored_in(&mut v, CALLS), 1);
        }
        let second = Turn::new("t2", WORDS).post(&mut v, None, elsewhere()).turn;
        assert!(v.ticks(8).iter().all(|r| r.verb != verbs::PAY));
        assert_eq!(
            armed(&mut v, elsewhere()),
            [(second.clone(), Reading::First)]
        );
        if !bound_at_start {
            assert_eq!(armed(&mut v, home()), [(first.clone(), Reading::First)]);
            bind(&mut v, home());
            let receipts = sweep(&mut v);
            assert!(
                receipts
                    .iter()
                    .all(|r| r.verb != verbs::PAY || r.place != elsewhere())
            );
            assert_eq!(
                armed(&mut v, elsewhere()),
                [(second.clone(), Reading::First)]
            );
        }
        assert_eq!(stored_in(&mut v, CALLS), 1);
        assert_eq!(read(&mut v, &first).turns.len(), 1);
        bind(&mut v, elsewhere());
        assert_eq!(pay_words(&sweep(&mut v)), [words::SAVED]);
        assert_eq!(stored_in(&mut v, CALLS), 2);
        let seen: ReadOutput = v.owner_at(
            verbs::READ,
            &ReadArgs {
                turns: vec![second.clone()],
            },
            elsewhere(),
        );
        assert_eq!(seen.turns[0].turn, second);
    }
}
