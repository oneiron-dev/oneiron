//! Room sources through the Gate, in both an indexed room and a pre-index room.

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::{ActInput, FormNames, FormWalker, PlaceFrom, ShownTo};
use pack_talk::forms::{
    Addressed, BodyLimit, End, PartArgs, PostArgs, Posted, QuoteArgs, ReadRoomArgs, RoomFrom,
    RoomOrder, RoomPage, RoomPageWithSources, TurnPlacing, names,
};
use pack_talk::{body, declaration, powers, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

struct Room {
    vault: Vault,
    place: Place,
    room: Id,
    head: Option<Id>,
}

fn frame(place: Option<Place>, args: &impl Serialize) -> ActInput {
    ActInput {
        place,
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
}

impl Room {
    fn new() -> Self {
        const TEST: Purpose = Purpose::new("talk.owner_word_sources_test");
        let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
        vault.install(&declaration());
        vault.never_ask_for_reversible_work();
        let place = Place {
            relationship: Axis::One(Id::of(TEST, &[b"room"])),
            ..Place::whole_world(Id::of(TEST, &[b"world"]))
        };
        let made = vault.owner_frame(MAKE_ROOM, frame(Some(place), &Nothing), place);
        let room = decode(&done(made, &MAKE_ROOM).0);
        Self {
            vault,
            place,
            room,
            head: None,
        }
    }

    fn member(&mut self, label: &str, history: History) -> LetIn {
        let who = self.vault.let_in(label, Some(self.place));
        let add = RoomAdd {
            room: self.room,
            who: who.person.0,
            history,
            role: None,
        };
        let answer = self
            .vault
            .owner_frame(ADD_TO_ROOM, frame(Some(self.place), &add), self.place);
        self.vault.done_or_confirmed(answer, &ADD_TO_ROOM);
        who
    }

    fn words(&self, text: &str, to: &[Id]) -> PostArgs {
        let placing = TurnPlacing {
            room: self.room,
            head: self.head,
            thread: None,
            answers: None,
            addressed: to.iter().copied().map(Addressed::Person).collect(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        };
        let parts = vec![PartArgs {
            text: text.into(),
            quote: None,
        }];
        PostArgs {
            placing,
            parts,
            end: End::Complete,
            level: None,
        }
    }

    fn post(&mut self, who: Option<&LetIn>, verb: Name, args: PostArgs) -> Posted {
        let key = who.map(|w| w.key.clone());
        let answer = self.vault.call(
            key,
            verb.clone(),
            frame(Some(self.place), &args),
            self.place,
        );
        let posted: Posted = decode(&done(answer, &verb).0);
        self.head = posted.head;
        posted
    }

    fn owner(&mut self, text: &str, to: &[Id]) -> Id {
        self.post(None, verbs::TURN_POST, self.words(text, to)).turn
    }

    fn read(&mut self, who: Option<&LetIn>, args: &ReadRoomArgs) -> Vec<u8> {
        let key = who.map(|w| w.key.clone());
        let answer = self
            .vault
            .call(key, verbs::READ_ROOM, frame(None, args), self.place);
        done(answer, &verbs::READ_ROOM).0
    }
}

/// Decode with the type actually registered for the declared output, as the door does.
struct Walk<'a> {
    bytes: &'a [u8],
    json: Option<Value>,
}

impl FormWalker for Walk<'_> {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        if name == names::ROOM_PAGE {
            let value: T = postcard::from_bytes(self.bytes).expect("registered page");
            let json = serde_json::to_value(&value).unwrap();
            let back: T = serde_json::from_value(json.clone()).expect("page JSON");
            assert_eq!(postcard::to_allocvec(&back), postcard::to_allocvec(&value));
            self.json = Some(json);
        }
    }
    fn bytes(&mut self, _: Name) {}
}

fn walked(bytes: &[u8]) -> Value {
    let mut walk = Walk { bytes, json: None };
    pack_talk::forms(&mut walk);
    walk.json.expect("walked room page")
}

fn check_page(bytes: &[u8], sources: &[Id]) -> RoomPage {
    let (page, tail) = postcard::take_from_bytes::<RoomPage>(bytes).unwrap();
    let direct: Vec<_> = sources.iter().map(|turn| (*turn, false)).collect();
    assert_eq!(tail, postcard::to_allocvec(&direct).unwrap());
    let mut expected = serde_json::to_value(&page).unwrap();
    expected["word_sources"] = Value::Array(
        sources
            .iter()
            .map(|turn| json!({"turn": turn, "relayed": false}))
            .collect(),
    );
    assert_eq!(walked(bytes), expected);
    page
}

fn check_compatibility(bytes: &[u8]) {
    let old: RoomPage = decode(bytes);
    let prefix = postcard::to_allocvec(&old).unwrap();
    assert!(bytes.starts_with(&prefix));
    assert_eq!(walked(&prefix)["word_sources"], json!([]));
    let before: RoomPageWithSources = decode(&prefix);
    assert_eq!(before.page, old);
    assert!(before.word_sources.is_empty());
    for end in prefix.len() + 1..bytes.len() {
        assert!(postcard::from_bytes::<RoomPageWithSources>(&bytes[..end]).is_err());
    }
    let head = old.head.unwrap();
    for invalid in [
        vec![(head, false); 2],
        vec![(head, true)],
        vec![(old.turns[0].row.author, false)],
    ] {
        let wrong = postcard::to_allocvec(&(&old, invalid)).unwrap();
        assert!(postcard::from_bytes::<RoomPageWithSources>(&wrong).is_err());
    }
}

fn scenario(indexed: bool) {
    let mut room = Room::new();
    let owner = room.vault.owner_person().0;
    let peer = room.member("owner", History::Full);
    pack_talk::writes_room_index(indexed);
    let hidden = room.owner("before the lead joined", &[]);
    let lead = room.member("lead", History::FromNow);
    // The previous head is not visible to the whole audience now.
    room.head = None;
    let text = "Keep the note, carried in at the move, in view.\nSecond line";
    let first = room.post(None, verbs::TURN_POST, room.words(text, &[]));
    let mut quote = room.words(text, &[]);
    quote.parts[0].quote = Some(QuoteArgs {
        message: first.messages[0],
        start: 0,
        end: 4,
    });
    let quoted = room.post(Some(&peer), verbs::TURN_POST, quote);
    let other = room.owner("for the peer", &[peer.person.0]);
    let ask = room.post(
        Some(&lead),
        verbs::TURN_POST,
        room.words("Which one?", &[owner]),
    );
    let mut reply = room.words("The first", &[lead.person.0]);
    reply.placing.answers = Some(ask.messages[0]);
    let answer = room.post(None, verbs::TURN_POST, reply).turn;
    let resident = room.owner(
        concat!(
            "ASK-FROM-THE-BINDERY-20261201.md, an ask to you from the bindery, ",
            "dated 2026-12-01, carried in at the move (a record: open until you answer it; ",
            "it notifies nobody):\n\nold request"
        ),
        &[],
    );
    let company = room.owner(
        "ORDER-A.md, carried in at the move, piece 1 of 2:\n\nold order",
        &[],
    );
    let log = room.owner(
        "loop.log, its bytes 0 to 6, carried in at the move:\n\nentry",
        &[],
    );
    let script = room.owner(
        concat!(
            "turns/5/DOOR-ANSWER.json, the answer of the loop's scripts to the turn's request, ",
            "carried in at the move:\n\n{}"
        ),
        &[],
    );
    let job = room.post(None, verbs::TURN_JOB_END, room.words("job ended", &[]));
    let mut partial = room.words("not yet", &[]);
    partial.end = End::Incomplete;
    let incomplete = room.post(None, verbs::TURN_POST, partial);
    let last = room.owner(text, &[lead.person.0, peer.person.0]);
    pack_talk::writes_room_index(true);

    let mut visible = [
        first.turn,
        quoted.turn,
        other,
        ask.turn,
        answer,
        resident,
        company,
        log,
        script,
        job.turn,
        incomplete.turn,
        last,
    ];
    let mut sources = [first.turn, answer, last];
    let mut args = ReadRoomArgs {
        room: room.room,
        after: None,
        rows: None,
        order: None,
        limit: None,
    };
    for order in [RoomOrder::OldestFirst, RoomOrder::NewestFirst] {
        args.order = Some(order);
        args.limit = None;
        let bytes = room.read(Some(&lead), &args);
        let page = check_page(&bytes, &sources);
        check_compatibility(&bytes);
        assert_eq!(
            page.turns.iter().map(|t| t.turn).collect::<Vec<_>>(),
            visible
        );
        assert!(page.turn_headers.is_empty());
        assert!(page.turns.iter().any(|t| t.row.author == peer.person.0));
        assert!(page.turns.iter().any(|t| t.row.author == owner));
        assert_eq!(page.turns[0].messages[0].text.as_deref(), Some(text));
        args.limit = Some(BodyLimit(0));
        let headers = check_page(&room.read(Some(&lead), &args), &sources);
        assert!(headers.turns.is_empty());
        assert_eq!(
            headers
                .turn_headers
                .iter()
                .map(|h| h.turn)
                .collect::<Vec<_>>(),
            visible
        );
        assert_eq!(
            headers.turn_headers[0].messages[0].text.as_deref(),
            text.lines().next()
        );
        assert_eq!(headers.read_on, page.read_on);
        visible.reverse();
        sources.reverse();
    }
    check_page(&room.read(None, &args), &[]);
    check_page(
        &room.read(Some(&peer), &args),
        &[last, other, first.turn, hidden],
    );
    args.order = None;
    args.rows = Some(1);
    args.limit = Some(BodyLimit(1));
    let one = check_page(&room.read(Some(&lead), &args), &[first.turn]);
    args.after = Some(RoomFrom::Read(one.next_after.unwrap()));
    let two = check_page(&room.read(Some(&lead), &args), &[]);
    assert_eq!(two.turn_headers[0].turn, quoted.turn);
}

#[test]
fn owner_word_sources() {
    let d = declaration();
    let read = d.verbs.iter().find(|v| v.name == verbs::READ_ROOM).unwrap();
    assert_eq!(read.input, names::READ_ROOM_ARGS);
    assert_eq!(read.output, names::ROOM_PAGE);
    assert_eq!(read.power, powers::READ);
    assert!(!read.is_write() && read.place == PlaceFrom::Call && read.shows_to == ShownTo::Caller);
    let mut forms = FormNames::default();
    pack_talk::forms(&mut forms);
    forms.against(&d).unwrap();
    scenario(true);
    scenario(false);
}
