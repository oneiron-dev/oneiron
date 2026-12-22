//! Exercise the real Gate with separate keys before and after a reopen.
use core_gate::core_body::part_a::{
    memory::{SEARCH, SearchHit, SearchQuery},
    scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd},
};
use core_gate::core_body::part_b::checkin::{ModeChange, WRITE_MODE_ROW};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::{
    ActInput,
    base::{
        fingerprint::{Id, Purpose},
        register::Name,
    },
    decls::{
        grant::{Holder, Reach},
        setting::Value as Setting,
    },
    rows::{
        conversation::*,
        memory::{RecordBody, Source},
        scope::{Axis, Place, level},
    },
};
use pack_talk::{
    body, declaration,
    forms::{
        End, PartArgs, PostArgs, Posted, ReadRoomArgs, ReadTurnArgs, RoomPage, TurnPlacing,
        TurnRead, WakeArgs, WakeLine,
    },
    keys, powers,
    session::*,
    verbs,
};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use serde_json::{Value, json};

fn id(text: &str) -> Id {
    Id::of(Purpose::new("test.talk.import"), &[text.as_bytes()])
}
fn msg(native: &str, role: &str, parts: Value) -> Value {
    let content: String = parts
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "text")
        .map(|p| p["text"].as_str().unwrap())
        .collect();
    json!({"messageId":native,"platformSource":"local","conversationId":"one","speakerId":format!("stated-{role}"),"role":role,
        "occurredAt":123,"recordedAt":890,"content":content,"parts":parts,"model":"stated-model"})
}
fn fixture(result: &str) -> IngestSession {
    let mut second = msg(
        "two",
        "assistant",
        json!([
        {"kind":"reasoning","text":"luminescentorchard alone","signature":"sig","opaque":[0,1]},
        {"kind":"tool_call","id":"fork","name":"spawn","input":{"nested":["argument",true]}},
        {"kind":"image","ref":"local-id"},
        {"kind":"text","text":"out loud"}]),
    );
    second["occurredAt"] = Value::Null;
    let raw = [
        b"raw first line\n\x00\xff".as_slice(),
        result.as_bytes(),
        b"\r\n",
    ]
    .concat();
    IngestSession {
        source: "local:tenant".into(),
        native_session: "one".into(),
        metadata: json!({"cwd":"/notes","tokens":56}),
        raw,
        messages: vec![
            msg(
                "one",
                "assistant",
                json!([{"kind":"text","text":"first words"}]),
            ),
            second,
            msg(
                "three",
                "tool",
                json!([{"kind":"tool_result","id":"fork","output":result,"is_error":false}]),
            ),
        ],
        ..Default::default()
    }
}
fn helper() -> IngestSession {
    IngestSession {
        source: "local:tenant".into(),
        native_session: "helper".into(),
        parent: Some(Parent {
            session: "one".into(),
            message_id: Some("two".into()),
            spawn_id: Some("fork".into()),
        }),
        messages: vec![msg(
            "helper-only",
            "assistant",
            json!([{"kind":"reasoning","text":"violetpetals"}]),
        )],
        raw: b"a second file".to_vec(),
        ..Default::default()
    }
}

#[test]
fn source_order_keeps_parts_and_reasoning_out_of_speech() {
    let input = fixture("complete result");
    let turns = body().session_turns(&input.messages);
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0]["messages"], json!(&input.messages[..2]));
    assert_eq!(turns[0]["search"].as_array().unwrap().len(), 4);
    assert_eq!(
        turns[0]["search"][1],
        json!({"messageId":"two","part":0,"kind":"reasoning","text":"luminescentorchard alone"})
    );
    assert_eq!(turns[0]["search"][2]["kind"], "tool_call");
    let call = turns[0]["search"][2]["text"].as_str().unwrap();
    assert!(call.contains("spawn") && call.contains("argument"));
    assert_eq!(turns[0]["search"][3]["part"], 3);
    assert_eq!(
        turns[1]["search"][0],
        json!({"messageId":"three","part":0,"kind":"tool_result","text":"complete result"})
    );
}

fn frame(place: Place, args: &impl Serialize) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..Default::default()
    }
}
struct Bed {
    v: Vault,
    seat: LetIn,
    reader: LetIn,
    place: Place,
    room: Id,
}
impl Bed {
    fn new() -> Self {
        let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
        v.install(&declaration());
        v.never_ask_for_reversible_work();
        let place = Place {
            relationship: Axis::One(id("study")),
            ..Place::whole_world(id("world"))
        };
        let room = decode(
            &done(
                v.owner_frame(MAKE_ROOM, frame(place, &Nothing), place),
                &MAKE_ROOM,
            )
            .0,
        );
        let seat = v.let_in_agent("seat", Some(place));
        let mode: ModeChange = serde_json::from_value(json!({"Put":{
            "id": id("seat policy"),"about":{"Class":REVERSIBLE_WORK},
            "at":"Vault", "whom":{"Person":seat.person}, "mode":"NeverAsk",
            "author":{"PolicyHolder":v.owner_person()}
        }}))
        .unwrap();
        let answer = v.owner_answer(WRITE_MODE_ROW, &mode, core_vault::log::log_place());
        v.done_or_confirmed(answer, &WRITE_MODE_ROW);
        let named = (seat.person, v.this_machine().id, None::<Id>);
        let answer = v.owner_answer(NAME_AGENT, &named, core_vault::log::log_place());
        v.done_or_confirmed(answer, &NAME_AGENT);
        let reader = v.let_in("second", Some(place));
        for member in [&seat, &reader] {
            let add = RoomAdd {
                room,
                who: member.person.0,
                history: History::Full,
                role: None,
            };
            let answer = v.owner_frame(ADD_TO_ROOM, frame(place, &add), place);
            v.done_or_confirmed(answer, &ADD_TO_ROOM);
        }
        v.give(
            Holder::person(seat.person),
            None,
            &[powers::SESSION_INGEST],
            Reach::At(place),
        );
        Self {
            v,
            seat,
            reader,
            place,
            room,
        }
    }
    fn ingest(&mut self, src: &IngestSession) -> Ingested {
        decode(
            &done(
                self.v.call(
                    Some(self.seat.key.clone()),
                    verbs::SESSION_INGEST,
                    frame(self.place, src),
                    self.place,
                ),
                &verbs::SESSION_INGEST,
            )
            .0,
        )
    }
    fn read(&mut self, args: &ReadSessionArgs) -> Value {
        let result: SessionRead = self.v.done_by(
            Some(self.reader.key.clone()),
            verbs::READ_SESSION,
            args,
            self.place,
        );
        result.0
    }
    fn bytes(&mut self, session: Id, descriptor: &Value) -> Vec<u8> {
        let mut args = ReadSessionArgs::start(session);
        args.binding = Some(serde_json::from_value(descriptor["binding"].clone()).unwrap());
        let mut out = Vec::new();
        loop {
            args.offset = Some(out.len() as u64);
            let read = self.read(&args);
            let part: Vec<u8> = serde_json::from_value(read["bytes"].clone()).unwrap();
            out.extend_from_slice(&part);
            if read["next"].is_null() {
                break;
            }
            assert!(!part.is_empty());
            assert_eq!(read["next"], out.len());
        }
        assert_eq!(descriptor["length"], out.len());
        out
    }
    fn search(&mut self, word: &str) -> Vec<SearchHit> {
        self.v.done_by(
            Some(self.reader.key.clone()),
            SEARCH,
            &SearchQuery {
                words: Some(word.into()),
                vector: None,
                tables: Vec::new(),
                limit: 0,
            },
            self.place,
        )
    }
    fn room(&mut self) -> RoomPage {
        self.v.done_by(
            Some(self.reader.key.clone()),
            verbs::READ_ROOM,
            &ReadRoomArgs {
                room: self.room,
                after: None,
                rows: None,
                order: None,
                limit: None,
            },
            self.place,
        )
    }
    fn post(&mut self) -> Posted {
        let args = PostArgs {
            placing: TurnPlacing {
                room: self.room,
                thread: None,
                head: None,
                answers: None,
                addressed: vec![],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: "work pointer".to_owned(),
                quote: None,
            }],
            end: End::Complete,
            level: None,
        };
        decode(
            &done(
                self.v.call(
                    Some(self.seat.key.clone()),
                    verbs::TURN_POST,
                    frame(self.place, &args),
                    self.place,
                ),
                &verbs::TURN_POST,
            )
            .0,
        )
    }
}

#[test]
fn a_place_reader_follows_the_link_and_searches_an_exact_thought_after_reopen() {
    let mut b = Bed::new();
    let set = b.v.set(None, keys::MESSAGE_SPLIT_AT, Setting::Int(16384));
    b.v.done_or_confirmed(set, &Name::new("setting.set"));
    let posted = b.post();
    let result = "  complete tool output 🌊\n".repeat(5000);
    let mut src = fixture(&result);
    let link = RoomLink {
        room: b.room,
        turn: posted.turn,
    };
    src.links.push(link);
    let parent = b.ingest(&src);
    let child = b.ingest(&helper());
    assert_eq!(parent.added, 3);
    assert_eq!(parent.conversation, child.conversation);
    assert_eq!(parent.associations[0].turn, parent.associations[1].turn);
    let c = ConversationId(child.conversation);
    let spawned = TurnId(parent.associations[1].turn);
    let rows = b.v.stored_rows();
    let row = &rows
        .iter()
        .find(|(k, _)| *k == session_key(c, SessionId(child.session)))
        .unwrap()
        .1;
    assert_eq!(row.stamp.who, b.seat.person.0);
    assert_ne!(row.stamp.when.0, 123);
    assert_eq!(row.place, b.place);
    let born: SessionBody = row.read_in_form().unwrap();
    assert_eq!(born.anchor, Some(spawned));
    assert_eq!(born.level, level::PUBLIC);
    assert_eq!(
        rows.iter()
            .filter(|(k, _)| k.table == TABLE_MESSAGE && k.key.starts_with(&c.0.to_stored()))
            .count(),
        4
    );
    b.v.reopen();
    let page = b.room();
    assert_eq!(page.head, Some(posted.turn));
    assert_eq!(page.turns.len(), 1);
    let turn: TurnRead = b.v.done_by(
        Some(b.reader.key.clone()),
        verbs::READ_TURN,
        &ReadTurnArgs {
            room: b.room,
            turn: posted.turn,
        },
        b.place,
    );
    let session = turn.turn.unwrap().row.started_session.unwrap();
    assert_eq!(page.turns[0].row.started_session, Some(session));
    assert_eq!(
        page.turns[0].messages[0].text.as_deref(),
        Some("work pointer")
    );
    let read = b.read(&ReadSessionArgs::start(session));
    assert_eq!(read["links"], json!([link]));
    assert_eq!(read["metadata"], src.metadata);
    let messages = read["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);
    for (i, original) in src.messages[..2].iter().enumerate() {
        for (key, value) in original.as_object().unwrap() {
            assert_eq!(&messages[i][key], value, "{key}")
        }
    }
    assert_eq!(messages[1]["content"], "out loud");
    assert_eq!(messages[2]["pins"][0]["source"], "ToolOutput");
    let output = &messages[2]["parts"][0]["output"];
    assert_eq!(b.bytes(session, output), result.as_bytes());
    assert_eq!(b.bytes(session, &read["raw"]), src.raw);
    let helper = b.read(&ReadSessionArgs::start(child.session));
    assert_eq!(helper["anchor"], json!(spawned.0));
    assert_eq!(helper["messages"][0]["content"], "");
    let hits = b.search("luminescentorchard");
    assert_eq!(hits.len(), 1);
    let record: RecordBody = hits[0].row.read().unwrap();
    assert_eq!(record.source, Source::Imported);
    assert_eq!(record.text, "luminescentorchard alone");
    assert_eq!(record.fields["kind"], "reasoning");
    let pin: PartPin = serde_json::from_str(&record.fields["pin"]).unwrap();
    assert_eq!(json!(pin), messages[1]["pins"][0]);
    assert_eq!(pin.session, session);
    assert_eq!(pin.part, 0);
    assert_eq!((pin.turn, pin.message), parent.associations[1].keys(c));
}

#[test]
fn late_parent_retry_append_branch_and_erasure() {
    let mut b = Bed::new();
    let pending = b.ingest(&helper());
    assert!(b.read(&ReadSessionArgs::start(pending.session))["anchor"].is_null());
    let mut src = fixture("a small result");
    let original = src.raw.clone();
    let parent = b.ingest(&src);
    let read = ReadSessionArgs::start(parent.session);
    let retry = b.ingest(&src);
    assert_eq!(retry.added, 0);
    assert_eq!(retry.associations, parent.associations);
    assert_eq!(b.search("luminescentorchard").len(), 1);
    let child = b.read(&ReadSessionArgs::start(pending.session));
    assert_eq!(child["anchor"], json!(parent.associations[1].turn));
    src.messages
        .push(msg("tail", "tool", json!([{"kind":"text","text":"later"}])));
    let mut branch = src.messages[3].clone();
    branch["branch"] = json!("different");
    src.messages.push(branch);
    src.raw.extend_from_slice(b"appended\n");
    let more = b.ingest(&src);
    assert_eq!(parent.session, more.session);
    assert_eq!(more.added, 2);
    assert_eq!(more.associations[3].turn, parent.associations[2].turn);
    assert_ne!(more.associations[3].turn, more.associations[4].turn);
    assert_ne!(more.associations[3].message, more.associations[4].message);
    b.v.reopen();
    let latest = b.read(&read);
    assert_eq!(latest["versions"].as_array().unwrap().len(), 2);
    assert_eq!(b.bytes(read.session, &latest["versions"][0]), original);
    assert_eq!(b.bytes(read.session, &latest["raw"]), src.raw);
    let wake: WakeLine = b.v.owner(
        verbs::WAKE_READ,
        &WakeArgs {
            room: b.room,
            lead: b.seat.person.0,
            page: None,
            expect_entry: None,
        },
        b.place,
    );
    assert!(!wake.line.starts_with("due now"), "{wake:?}");
    let other = ReadSessionArgs {
        binding: serde_json::from_value(latest["raw"]["binding"].clone()).unwrap(),
        ..ReadSessionArgs::start(pending.session)
    };
    refused(b.v.call_as(&b.reader.key, verbs::READ_SESSION, &other, b.place));
    b.v.erase(
        &conversation_key(ConversationId(parent.conversation)),
        b.place,
    );
    assert!(b.search("luminescentorchard").is_empty());
    assert!(b.search("violetpetals").is_empty());
    refused(b.v.call_as(
        &b.reader.key,
        verbs::READ_SESSION,
        &ReadSessionArgs {
            session: read.session,
            ..other
        },
        b.place,
    ));
}

proptest::proptest! {
    #[test]
    fn grouping_preserves_every_ordinal_and_never_speaks_a_thought(
        runs in proptest::collection::vec((0u8..3, 0u8..3, 0u8..3, 0u8..3, proptest::bool::ANY), 1..30)
    ) {
        check_runs(&runs);
    }
}

fn check_runs(runs: &[(u8, u8, u8, u8, bool)]) {
    let mut messages = Vec::new();
    let mut expected = 0;
    let mut last = None;
    for (i, &(session, branch, role, speaker, speaks)) in runs.iter().enumerate() {
        let name = (session, branch, role, speaker);
        if last != Some(name) {
            expected += 1;
        }
        last = Some(name);
        let mut m = json!({
            "sessionId":session, "branch":branch, "role":role,
            "speakerId":speaker, "messageId":i,
            "parts":[{"kind":"image","id":i},{"kind":"reasoning","text":"thought"}],
            "content":""
        });
        if speaks {
            m["parts"]
                .as_array_mut()
                .unwrap()
                .push(json!({"kind":"text","text":"said"}));
            m["content"] = json!("said");
        }
        messages.push(m);
    }
    let turns = body().session_turns(&messages);
    assert_eq!(turns.len(), expected);
    let flat: Vec<_> = turns
        .iter()
        .flat_map(|t| t["messages"].as_array().unwrap().iter().cloned())
        .collect();
    assert_eq!(&flat, &messages);
    let mut thoughts = 0;
    for entry in turns.iter().flat_map(|t| t["search"].as_array().unwrap()) {
        let i = entry["messageId"].as_u64().unwrap() as usize;
        let original = &messages[i]["parts"][entry["part"].as_u64().unwrap() as usize];
        assert_eq!(&entry["text"], &original["text"]);
        assert_eq!(&entry["kind"], &original["kind"]);
        if entry["kind"] == "reasoning" {
            thoughts += 1;
        }
    }
    assert_eq!(thoughts, messages.len());
}

#[test]
fn continuation_keeps_its_revision_and_only_a_match_is_masked() {
    let mut b = Bed::new();
    let set = b.v.set(None, keys::READ_ROOM_PAGE_MAX, Setting::Int(1));
    b.v.done_or_confirmed(set, &Name::new("setting.set"));
    let mut input = fixture("result");
    input.raw = b"before privateword after".to_vec();
    input.messages[1]["parts"][0]["text"] = json!("before privateword after");
    input.spans = vec![SealedSpan {
        reference: id("sealed"),
        offset: 7,
        length: 11,
        fields: vec![("/messages/1/parts/0/text".into(), 7, 11)],
    }];
    let born = b.ingest(&input);
    let start = ReadSessionArgs::start(born.session);
    let page = b.read(&start);
    assert_eq!(page["messages"].as_array().unwrap().len(), 1);
    assert!(page.get("spans").is_none());
    assert_eq!(
        b.bytes(born.session, &page["raw"]),
        b"before *********** after"
    );
    for key in [Some(b.seat.key.clone()), None] {
        let read: SessionRead = b.v.done_by(key, verbs::READ_SESSION, &start, b.place);
        assert_eq!(read.0["spans"], json!(input.spans));
    }
    let outsider = b.v.let_in("not on roster", Some(b.place));
    refused(b.v.call_as(&outsider.key, verbs::READ_SESSION, &start, b.place));
    let query = SearchQuery {
        words: Some("before".into()),
        vector: None,
        tables: vec![],
        limit: 0,
    };
    let outside: Vec<SearchHit> = b.v.done_by(Some(outsider.key), SEARCH, &query, b.place);
    assert!(outside.is_empty());
    assert!(b.search("privateword").is_empty());
    assert_eq!(b.search("before").len(), 1);
    input.messages[1]["parts"][0]["text"] = json!("corrected");
    input.raw = b"replacement".to_vec();
    input.spans.clear();
    let revised = b.ingest(&input);
    assert_eq!(revised.added, 1);
    assert_ne!(
        revised.associations[1].message,
        born.associations[1].message
    );
    let previous = b.read(&ReadSessionArgs {
        after: serde_json::from_value(page["next"].clone()).unwrap(),
        ..start.clone()
    });
    assert_eq!(
        previous["messages"][0]["parts"][0]["text"],
        "before *********** after"
    );
    let latest = b.read(&start);
    let current = b.read(&ReadSessionArgs {
        after: serde_json::from_value(latest["next"].clone()).unwrap(),
        ..start
    });
    assert_eq!(current["messages"][0]["parts"][0]["text"], "corrected");
}
