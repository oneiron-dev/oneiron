//! A session of another program kept in the vault (`talk.session.ingest`): its messages in their own order with every
//! part, its bytes whole, linked to the room's turn it worked from, read by the people of the place.

mod laboratory;

use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_gate::core_body::part_a::scope::{MAKE_ROOM, Nothing, READ_ROOMS, ScopeRoom};
use core_pack_api::ActInput;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::rows::conversation::*;
use core_pack_api::rows::memory::{RecordBody, Source};
use laboratory::*;
use pack_talk::session::*;
use pack_talk::{keys, powers, verbs};
use serde_json::{Value, json};

fn message(native: &str, role: &str, parts: Value) -> Value {
    let said = parts
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "text");
    let content: String = said.map(|p| p["text"].as_str().unwrap()).collect();
    json!({"messageId": native, "platformSource": "local", "conversationId": "one", "speakerId": role, "role": role,
        "occurredAt": 123, "recordedAt": 890, "content": content, "parts": parts, "model": "stated"})
}

/// A session of three messages: words, a turn that thinks and calls a tool, and the tool's `result`.
fn session(result: &str) -> IngestSession {
    let second = json!([{"kind": "reasoning", "text": "luminescentorchard alone", "signature": "sig"},
        {"kind": "tool_call", "id": "fork", "name": "spawn", "input": {"nested": ["argument", true]}},
        {"kind": "text", "text": "out loud"}]);
    let third = json!([{"kind": "tool_result", "id": "fork", "output": result, "is_error": false}]);
    IngestSession {
        source: "local:tenant".into(),
        native_session: "one".into(),
        metadata: json!({"cwd": "/notes"}),
        raw: [b"raw\n\x00\xff".as_slice(), result.as_bytes()].concat(),
        messages: vec![
            message(
                "one",
                "assistant",
                json!([{"kind": "text", "text": "first words"}]),
            ),
            message("two", "assistant", second),
            message("three", "tool", third),
        ],
        ..Default::default()
    }
}

/// The session the call `fork` of the one above started.
fn helper() -> IngestSession {
    let thought = json!([{"kind": "reasoning", "text": "violetpetals"}]);
    IngestSession {
        source: "local:tenant".into(),
        native_session: "helper".into(),
        parent: Some(Parent {
            session: "one".into(),
            message_id: Some("two".into()),
            spawn_id: Some("fork".into()),
        }),
        messages: vec![message("helper-only", "assistant", thought)],
        raw: b"a second file".to_vec(),
        ..Default::default()
    }
}

struct Kept {
    lab: Lab,
    seat: LetIn,
    reader: LetIn,
}

impl Kept {
    fn open() -> Kept {
        let mut lab = Lab::open();
        let (seat, reader) = (lab.lead("seat"), lab.person("reader"));
        lab.allow(seat, &[powers::SESSION_INGEST]);
        Kept { lab, seat, reader }
    }
    fn ingest(&mut self, session: &IngestSession) -> Ingested {
        self.lab
            .done(Some(self.seat.key), verbs::SESSION_INGEST, session)
    }
    fn read(&mut self, args: &ReadSessionArgs) -> Value {
        let read: SessionRead = self
            .lab
            .done(Some(self.reader.key), verbs::READ_SESSION, args);
        read.0
    }
    /// The bytes a read names (`raw`, a long output), read piece by piece.
    fn bytes(&mut self, session: Id, named: &Value) -> Vec<u8> {
        let mut args = ReadSessionArgs::start(session);
        args.binding = Some(of_json(named["binding"].clone()));
        let mut bytes = Vec::new();
        loop {
            args.offset = Some(bytes.len() as u64);
            let read = self.read(&args);
            bytes.extend(of_json::<Vec<u8>>(read["bytes"].clone()));
            if read["next"].is_null() {
                assert_eq!(named["length"], bytes.len());
                return bytes;
            }
            assert_eq!(read["next"], bytes.len());
        }
    }
    fn found(&mut self, who: LetIn, word: &str) -> Vec<SearchHit> {
        let query = SearchQuery {
            words: Some(word.into()),
            vector: None,
            tables: Vec::new(),
            limit: 0,
            inside: Vec::new(),
        };
        self.lab.done(Some(who.key), SEARCH, &query)
    }
}

#[test]
fn source_order_keeps_parts_and_reasoning_out_of_speech() {
    let messages = session("complete result").messages;
    let turns = pack_talk::body().session_turns(&messages);
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0]["messages"], json!(&messages[..2]));
    let search = turns[0]["search"].as_array().unwrap();
    let kinds: Vec<_> = search
        .iter()
        .map(|entry| (entry["kind"].clone(), entry["part"].clone()))
        .collect();
    let wanted = [("text", 0), ("reasoning", 0), ("tool_call", 1), ("text", 2)];
    assert_eq!(json!(kinds), json!(wanted));
    assert!(search[2]["text"].as_str().unwrap().contains("argument"));
    assert_eq!(turns[1]["search"][0]["text"], "complete result");
}

/// From the room's turn to the session it started, its long output and its bytes, to the helper it spawned; a thought is
/// found by its words and named as a thought, after a restart too.
#[test]
fn a_place_reader_follows_the_link_and_searches_an_exact_thought_after_reopen() {
    let mut k = Kept::open();
    k.lab.set(keys::MESSAGE_SPLIT_AT, json!(16384));
    let turn = k
        .lab
        .post(Some(k.seat.key), k.lab.to(&[]), "work pointer")
        .turn;
    let result = "  complete tool output 🌊\n".repeat(2000);
    let mut source = session(&result);
    let room = k.lab.room.id;
    source.links.push(RoomLink { room, turn });
    let parent = k.ingest(&source);
    let child = k.ingest(&helper());
    assert_eq!((parent.added, parent.conversation), (3, child.conversation));
    let conversation = ConversationId(child.conversation);
    let key = session_key(conversation, SessionId(child.session));
    let rows = k.lab.stored();
    let (_, row) = rows.iter().find(|(stored, _)| *stored == key).unwrap();
    assert_eq!(
        (row.stamp.who, row.place),
        (k.seat.person.0, k.lab.room.place)
    );
    let born: SessionBody = row.read_in_form().unwrap();
    let spawned = parent.associations[1].turn;
    assert_eq!(
        (born.anchor, born.level),
        (Some(TurnId(spawned)), level::PUBLIC)
    );

    let page = k.lab.page(Some(k.reader.key));
    assert_eq!(page.turns.len(), 1, "a kept session is no turn of the room");
    let session = page.turns[0].row.started_session.unwrap();
    let read = k.read(&ReadSessionArgs::start(session));
    assert_eq!(
        (&read["links"], &read["metadata"]),
        (&json!(source.links), &source.metadata)
    );
    let messages = read["messages"].as_array().unwrap();
    for (kept, given) in messages.iter().zip(&source.messages[..2]) {
        let given = given.as_object().unwrap();
        assert!(
            given.iter().all(|(field, value)| kept[field] == *value),
            "{kept}"
        );
    }
    assert_eq!(
        k.bytes(session, &messages[2]["parts"][0]["output"]),
        result.as_bytes()
    );
    assert_eq!(k.bytes(session, &read["raw"]), source.raw);
    assert_eq!(
        k.read(&ReadSessionArgs::start(child.session))["anchor"],
        json!(spawned)
    );

    let hits = k.found(k.reader, "luminescentorchard");
    assert_eq!(hits.len(), 1);
    let record: RecordBody = hits[0].row.read().unwrap();
    assert_eq!(
        (record.source, record.text.as_str()),
        (Source::Imported, "luminescentorchard alone")
    );
    let pin: PartPin = serde_json::from_str(&record.fields["pin"]).unwrap();
    assert_eq!(json!(pin), messages[1]["pins"][0]);
    assert_eq!(
        (pin.turn, pin.message),
        parent.associations[1].keys(conversation)
    );
}

/// A helper kept before its parent is anchored when the parent comes; the same file again adds nothing, a longer one
/// adds its tail and keeps the bytes of before; the erase takes all of it.
#[test]
fn late_parent_retry_append_branch_and_erasure() {
    let mut k = Kept::open();
    let child = k.ingest(&helper()).session;
    assert!(k.read(&ReadSessionArgs::start(child))["anchor"].is_null());
    let mut source = session("a small result");
    let first = source.raw.clone();
    let parent = k.ingest(&source);
    let again = k.ingest(&source);
    assert_eq!(
        (again.added, &again.associations),
        (0, &parent.associations)
    );
    assert_eq!(
        k.read(&ReadSessionArgs::start(child))["anchor"],
        json!(parent.associations[1].turn)
    );

    let tail = message("tail", "tool", json!([{"kind": "text", "text": "later"}]));
    let mut branch = tail.clone();
    branch["branch"] = json!("different");
    source.messages.extend([tail, branch]);
    source.raw.extend_from_slice(b"appended\n");
    let more = k.ingest(&source);
    assert_eq!((more.added, more.session), (2, parent.session));
    let turns: Vec<_> = more.associations.iter().map(|a| a.turn).collect();
    assert!(
        turns[3] == turns[2] && turns[4] != turns[3],
        "a branch is a turn of its own"
    );
    k.lab.vault.reopen();
    let read = k.read(&ReadSessionArgs::start(parent.session));
    assert_eq!(k.bytes(parent.session, &read["versions"][0]), first);
    assert_eq!(k.bytes(parent.session, &read["raw"]), source.raw);
    let foreign = ReadSessionArgs {
        binding: Some(of_json(read["raw"]["binding"].clone())),
        ..ReadSessionArgs::start(child)
    };
    k.lab
        .refused(Some(k.reader.key), verbs::READ_SESSION, &foreign);

    let conversation = conversation_key(ConversationId(parent.conversation));
    k.lab.vault.erase(&conversation, k.lab.room.place);
    for word in ["luminescentorchard", "violetpetals"] {
        assert!(k.found(k.reader, word).is_empty());
    }
    let start = ReadSessionArgs::start(parent.session);
    k.lab
        .refused(Some(k.reader.key), verbs::READ_SESSION, &start);
}

proptest::proptest! {
    /// Neighbours of one session, branch, role and speaker are one turn; nothing is lost or moved, and a thought is
    /// searched as a thought.
    #[test]
    fn grouping_preserves_every_ordinal_and_never_speaks_a_thought(
        runs in proptest::collection::vec((0u8..3, 0u8..3, 0u8..3, 0u8..3), 1..30)
    ) {
        let messages: Vec<Value> = runs.iter().enumerate().map(|(i, (session, branch, role, speaker))| json!({
            "sessionId": session, "branch": branch, "role": role, "speakerId": speaker, "messageId": i, "content": "",
            "parts": [{"kind": "image", "id": i}, {"kind": "reasoning", "text": format!("thought {i}")}],
        })).collect();
        let turns = pack_talk::body().session_turns(&messages);
        let changes = runs.windows(2).filter(|pair| pair[0] != pair[1]).count();
        proptest::prop_assert_eq!(turns.len(), changes + 1);
        let of = |field: &str| -> Vec<Value> {
            turns.iter().flat_map(|turn| turn[field].as_array().unwrap().clone()).collect()
        };
        proptest::prop_assert_eq!(of("messages"), messages);
        let thoughts: Vec<Value> = (0..runs.len())
            .map(|i| json!({"messageId": i, "part": 1, "kind": "reasoning", "text": format!("thought {i}")})).collect();
        proptest::prop_assert_eq!(of("search"), thoughts);
    }
}

/// A sealed span is masked for every reader but the one who kept it and the Owner, and found by nobody; a page goes on
/// in the revision it was begun in.
#[test]
fn continuation_keeps_its_revision_and_only_a_match_is_masked() {
    let mut k = Kept::open();
    k.lab.set(keys::READ_ROOM_PAGE_MAX, json!(1));
    let mut source = session("result");
    let (open, masked) = ("before privateword after", "before *********** after");
    source.raw = open.into();
    source.messages[1]["parts"][0]["text"] = json!(open);
    source.spans = vec![SealedSpan {
        reference: id("sealed"),
        offset: 7,
        length: 11,
        fields: vec![("/messages/1/parts/0/text".into(), 7, 11)],
    }];
    let born = k.ingest(&source);
    let start = ReadSessionArgs::start(born.session);
    let page = k.read(&start);
    assert_eq!(page["messages"].as_array().unwrap().len(), 1);
    assert!(page.get("spans").is_none());
    assert_eq!(k.bytes(born.session, &page["raw"]), masked.as_bytes());
    for key in [Some(k.seat.key), None] {
        let read: SessionRead = k.lab.done(key, verbs::READ_SESSION, &start);
        assert_eq!(read.0["spans"], json!(source.spans));
    }
    let outsider = k
        .lab
        .vault
        .let_in("not in the room", Some(k.lab.room.place));
    k.lab
        .refused(Some(outsider.key), verbs::READ_SESSION, &start);
    assert!(k.found(outsider, "before").is_empty());
    assert!(k.found(k.reader, "privateword").is_empty());
    assert_eq!(k.found(k.reader, "before").len(), 1);

    source.messages[1]["parts"][0]["text"] = json!("corrected");
    source.spans.clear();
    assert_eq!(k.ingest(&source).added, 1);
    let latest = k.read(&start);
    for (page, text) in [(page, masked), (latest, "corrected")] {
        let after = of_json(page["next"].clone());
        let next = k.read(&ReadSessionArgs {
            after,
            ..start.clone()
        });
        assert_eq!(next["messages"][0]["parts"][0]["text"], text);
    }
}

fn conversation_within(lab: &mut Lab, conversation: Id) -> Option<Within> {
    let rows = lab.rows(&TABLE_CONVERSATION);
    let row = rows
        .get(&conversation_key(ConversationId(conversation)))
        .expect("conversation row stands");
    let body: ConversationBody = row.read_in_form().unwrap();
    body.within
}

/// A cross-place work link never adopts another place's room as the conversation's roster.
#[test]
fn cross_place_room_link_never_sets_conversations_roster() {
    let mut k = Kept::open();
    let room_a = k.lab.room;
    let turn_a = k
        .lab
        .post(Some(k.seat.key), k.lab.to(&[]), "work at place A")
        .turn;
    let link_a = RoomLink {
        room: room_a.id,
        turn: turn_a,
    };

    let place_b = world("other");
    let room_b = k.lab.make_room(place_b);
    k.lab.enter(room_b);
    k.lab.vault.give(
        Holder::person(k.seat.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place_b),
    );
    k.lab.allow(k.seat, &[powers::SESSION_INGEST]);
    k.lab.join(k.seat);
    let reader_b = k.lab.person("reader-b");
    k.lab.vault.give(
        Holder::person(k.reader.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place_b),
    );

    let mut source = session("cross-place output");
    source.links.push(link_a);
    let ingested = k.ingest(&source);
    assert_eq!(
        conversation_within(&mut k.lab, ingested.conversation),
        Some(Within::Room(room_b.id))
    );

    let start = ReadSessionArgs::start(ingested.session);
    let read_b: SessionRead = k.lab.done(Some(reader_b.key), verbs::READ_SESSION, &start);
    assert_eq!(read_b.0["messages"].as_array().unwrap().len(), 3);
    assert_eq!(k.found(reader_b, "luminescentorchard").len(), 1);
    k.lab
        .refused(Some(k.reader.key), verbs::READ_SESSION, &start);
    assert!(k.found(k.reader, "luminescentorchard").is_empty());

    // At a place with no room of its own, place A's room is still never adopted.
    let place_c = world("roomless");
    k.lab.vault.give(
        Holder::person(k.seat.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place_c),
    );
    k.lab.vault.give(
        Holder::person(k.seat.person),
        None,
        &[powers::SESSION_INGEST],
        Reach::At(place_c),
    );
    let reader_c = k.lab.vault.let_in("reader-c", Some(place_c));
    let ingested_c: Ingested = decode(
        &done(
            k.lab
                .call_at(place_c, Some(k.seat.key), verbs::SESSION_INGEST, &source),
            &verbs::SESSION_INGEST,
        )
        .0,
    );
    assert_eq!(
        conversation_within(&mut k.lab, ingested_c.conversation),
        None
    );
    let read_c: SessionRead = decode(
        &done(
            k.lab.call_at(
                place_c,
                Some(reader_c.key),
                verbs::READ_SESSION,
                &ReadSessionArgs::start(ingested_c.session),
            ),
            &verbs::READ_SESSION,
        )
        .0,
    );
    assert_eq!(read_c.0["messages"].as_array().unwrap().len(), 3);
    let hits_c: Vec<SearchHit> = decode(
        &done(
            k.lab.call_at(
                place_c,
                Some(reader_c.key),
                SEARCH,
                &SearchQuery {
                    words: Some("luminescentorchard".into()),
                    vector: None,
                    tables: Vec::new(),
                    limit: 0,
                    inside: Vec::new(),
                },
            ),
            &SEARCH,
        )
        .0,
    );
    assert_eq!(hits_c.len(), 1);
}

/// A room returned by `scope.read_rooms` with `in_now: false` (ingester left) is skipped, alone at its place or
/// listed before the room at the same place that the ingester is in.
#[test]
fn left_room_with_in_now_false_is_skipped_in_roster_selection() {
    let mut k = Kept::open();
    k.lab.vault.give(
        core_pack_api::decls::grant::Holder::person(k.seat.person),
        None,
        &[core_pack_api::act_power_name("scope.read_rooms").unwrap()],
        core_pack_api::decls::grant::Reach::Vault,
    );

    // Ingester leaves the room at its place; scope.read_rooms still lists it with `in_now: false`.
    let left_room = k.lab.room;
    k.lab.leave(k.seat);
    let seen: Vec<ScopeRoom> = k.lab.done(Some(k.seat.key), READ_ROOMS, &Nothing);
    assert!(seen.iter().any(|r| r.room == left_room.id && !r.in_now));

    // Skipping the left room leaves `within: None`, so the Gate refuses writing a roomless
    // conversation at the room's place instead of silently adopting the left room's roster.
    let word = k.lab.refused(
        Some(k.seat.key),
        verbs::SESSION_INGEST,
        &session("after leaving"),
    );
    assert_eq!(word, Name::new("gate.kept_row_outside_its_reading"));
    assert!(k.lab.rows(&TABLE_CONVERSATION).is_empty());
    assert!(k.found(k.reader, "luminescentorchard").is_empty());

    // `scope.make_room` keeps a place to one room, so two stand at one place when two machines each made theirs before
    // they heard of the other. The seat joins both.
    let place = inside(left_room.place, "made on two machines");
    let mut second = k.lab.vault.pair_a_second_machine();
    second.reopen(); // a member's role is in force on a joined copy from its next open
    let made_here = k.lab.make_room(place).id;
    let frame = ActInput {
        place: Some(place),
        args: raw(&Nothing),
        ..ActInput::default()
    };
    let made = second.call_frame_signed(Some(k.reader.key), MAKE_ROOM, frame, place);
    let made_there: Id = decode(&done(made, &MAKE_ROOM).0);
    k.lab.vault.exchange_with(&mut second);
    let in_order = [made_here.min(made_there), made_here.max(made_there)];
    let [left_room, active_room] = in_order.map(|id| Room { id, place });
    for room in [left_room, active_room] {
        k.lab.enter(room);
        k.lab.join(k.seat);
    }

    // The leave is stamped by a clock an hour ahead, so the ingest falls inside the seat's stay in the left room and
    // the Gate would take either roster: `in_now` alone tells them apart. A leave stamped before the ingest closes the
    // place to the seat whichever room is named, for every room at a row's place must admit its reader.
    let now = k.lab.vault.now();
    k.lab.vault.machine.later(3_600_000);
    k.lab.enter(left_room);
    k.lab.leave(k.seat);
    k.lab.vault.machine.at(now);
    k.lab.enter(active_room);
    let seen: Vec<ScopeRoom> = k.lab.done(Some(k.seat.key), READ_ROOMS, &Nothing);
    let listed = |room: Room, in_now| ScopeRoom {
        room: room.id,
        place,
        in_now,
    };
    assert_eq!(seen, [listed(left_room, false), listed(active_room, true)]);

    let active = k.ingest(&session("while enrolled"));
    assert_eq!(
        conversation_within(&mut k.lab, active.conversation),
        Some(Within::Room(active_room.id))
    );
}

#[test]
fn imported_session_read_binding_survives_message_moving_to_new_turn() {
    let mut k = Kept::open();
    k.lab.set(keys::MESSAGE_SPLIT_AT, json!(128));
    let thought = "a long thought ".repeat(20);
    let mut source = IngestSession {
        source: "local:tenant".into(),
        native_session: "one".into(),
        messages: vec![
            message("a", "assistant", json!([{"kind": "text", "text": "hi"}])),
            message(
                "b",
                "assistant",
                json!([{"kind": "reasoning", "text": thought}]),
            ),
        ],
        ..Default::default()
    };
    let start = ReadSessionArgs::start(k.ingest(&source).session);
    let before = k.read(&start);
    let old = &before["messages"][1];
    assert_eq!(before["messages"][0]["turn"], old["turn"]);

    source.messages.remove(0);
    k.ingest(&source);
    let after = k.read(&start);
    let moved = &after["messages"][0];
    assert_eq!(old["message"], moved["message"]);
    assert_ne!(old["turn"], moved["turn"]);
    let field = &moved["parts"][0]["text"];
    assert_ne!(old["parts"][0]["text"]["binding"], field["binding"]);
    assert_eq!(k.bytes(start.session, field), thought.as_bytes());
}

/// Large split fields record whether the original value was a string or JSON value.
#[test]
fn large_split_string_and_json_object_preserve_distinct_value_kinds() {
    let mut k = Kept::open();
    k.lab.set(keys::MESSAGE_SPLIT_AT, json!(128));

    let object = json!({"a": 1, "pad": "x".repeat(512)});
    let text = object.to_string();
    let array = json!([1, "y".repeat(512)]);

    let source = IngestSession {
        source: "local:tenant".into(),
        native_session: "kind-split".into(),
        raw: b"raw bytes".to_vec(),
        messages: vec![message(
            "m1",
            "tool",
            json!([
                {"kind": "tool_result", "id": "as-string", "output": text, "is_error": false},
                {"kind": "tool_result", "id": "as-object", "output": object, "is_error": false},
                {"kind": "tool_result", "id": "as-array", "output": array, "is_error": false},
            ]),
        )],
        ..Default::default()
    };
    let ingested = k.ingest(&source);
    k.lab.vault.reopen();

    let read = k.read(&ReadSessionArgs::start(ingested.session));
    let parts = read["messages"][0]["parts"].as_array().unwrap();
    let (str_desc, obj_desc, arr_desc) = (
        &parts[0]["output"],
        &parts[1]["output"],
        &parts[2]["output"],
    );
    assert_eq!(str_desc["kind"], "string");
    assert_eq!(obj_desc["kind"], "json");
    assert_eq!(arr_desc["kind"], "json");
    assert_eq!(str_desc["length"], obj_desc["length"]);
    assert_ne!(str_desc["binding"], obj_desc["binding"]);

    let str_chunk = k.read(&ReadSessionArgs {
        binding: Some(of_json(str_desc["binding"].clone())),
        offset: Some(0),
        ..ReadSessionArgs::start(ingested.session)
    });
    let obj_chunk = k.read(&ReadSessionArgs {
        binding: Some(of_json(obj_desc["binding"].clone())),
        offset: Some(0),
        ..ReadSessionArgs::start(ingested.session)
    });
    assert_eq!(str_chunk["kind"], "string");
    assert_eq!(obj_chunk["kind"], "json");

    let str_kind: PayloadKind = of_json(str_desc["kind"].clone());
    let obj_kind: PayloadKind = of_json(obj_desc["kind"].clone());
    let arr_kind: PayloadKind = of_json(arr_desc["kind"].clone());
    let restored_str = str_kind
        .into_value(k.bytes(ingested.session, str_desc))
        .unwrap();
    let restored_obj = obj_kind
        .into_value(k.bytes(ingested.session, obj_desc))
        .unwrap();
    let restored_arr = arr_kind
        .into_value(k.bytes(ingested.session, arr_desc))
        .unwrap();

    assert_eq!(restored_str, Value::String(text));
    assert_eq!(restored_obj, object);
    assert_eq!(restored_arr, array);
    assert_ne!(restored_str, restored_obj);
}

/// An empty raw snapshot reads back as 0 bytes and never falls back to an older version.
#[test]
fn empty_raw_version_reads_as_empty_and_never_falls_back_to_older_bytes() {
    let mut k = Kept::open();
    let mut source = session("raw shrink");
    source.raw = b"abc".to_vec();
    let v0 = k.ingest(&source);

    source.raw.clear();
    let v1 = k.ingest(&source);
    assert_eq!(v1.session, v0.session);
    k.lab.vault.reopen();

    let read = k.read(&ReadSessionArgs::start(v1.session));
    let versions = read["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(read["raw"]["length"], 0);
    assert_eq!(k.bytes(v1.session, &read["raw"]), b"");
    assert_eq!(k.bytes(v1.session, &versions[1]), b"");
    assert_eq!(k.bytes(v1.session, &versions[0]), b"abc");

    let past_end = ReadSessionArgs {
        binding: Some(of_json(read["raw"]["binding"].clone())),
        offset: Some(1),
        ..ReadSessionArgs::start(v1.session)
    };
    k.lab
        .refused(Some(k.reader.key), verbs::READ_SESSION, &past_end);

    source.raw = b"xyz".to_vec();
    k.ingest(&source);
    let after = k.read(&ReadSessionArgs::start(v1.session));
    let versions = after["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 3);
    assert_eq!(k.bytes(v1.session, &versions[0]), b"abc");
    assert_eq!(k.bytes(v1.session, &versions[1]), b"");
    assert_eq!(k.bytes(v1.session, &versions[2]), b"xyz");
    assert_eq!(k.bytes(v1.session, &after["raw"]), b"xyz");
}
