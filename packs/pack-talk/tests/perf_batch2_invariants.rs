//! The second performance batch of `pack-talk` (patches `0005`-`0007`): each read answers what the rows read whole
//! answer, and looks at no more of a room than that takes. A view between the body and the Gate notes every look.

mod laboratory;

use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::setting::place_key;
use core_pack_api::room_binding::{RoomBindingRow, Watermark};
use core_pack_api::rows::memory::{TABLE_CLAIM, TABLE_ENTITY, entity_id};
use core_pack_api::rows::scope::ScopeValue;
use core_pack_api::rows::store::{ReaderRule, RowIndex};
use laboratory::entity_writer::{Entity, EntityWriter};
use laboratory::*;
use pack_talk::conversation_shape::{ConversationShape, ShapeRecord};
use pack_talk::forms::*;
use pack_talk::kept_forms::{
    conversation_row_key, message_body, message_row_key, turn_body, turn_row_key,
};
use pack_talk::turn_files::PostInput;
use pack_talk::{keys, kinds, powers, verbs};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// One look at a table: at the row of one key, or a scan from there.
#[derive(Clone, Debug)]
struct Look {
    table: Name,
    at: Vec<u8>,
    scan: bool,
    /// The most rows a scan asked for; `None`: every row there is.
    most: Option<usize>,
}

/// Rows a view gives otherwise than they stand: at another place or, with `None`, not at all.
type Changed = Vec<(RowKey, Option<Place>)>;

/// The view a call is given, its changed rows as they are told, with each look at it noted.
struct Watched<'a> {
    view: &'a dyn View,
    looks: Arc<Mutex<Vec<Look>>>,
    changed: Changed,
}

impl Watched<'_> {
    fn look(&self, table: &Name, at: &[u8], scan: bool, most: Option<usize>) {
        let (table, at) = (table.clone(), at.to_vec());
        let look = Look {
            table,
            at,
            scan,
            most,
        };
        self.looks.lock().unwrap().push(look);
    }

    fn given(&self, table: &Name, key: &[u8], mut row: Row) -> Option<Row> {
        let mut changed = self.changed.iter();
        if let Some((_, place)) = changed.find(|(at, _)| at.table == *table && at.key == key) {
            row.place = (*place)?;
        }
        Some(row)
    }

    fn rows(&self, table: &Name, rows: Vec<(Vec<u8>, Row)>) -> Vec<(Vec<u8>, Row)> {
        let given = |(key, row): (Vec<u8>, Row)| {
            let row = self.given(table, &key, row)?;
            Some((key, row))
        };
        rows.into_iter().filter_map(given).collect()
    }
}

impl View for Watched<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.look(&key.table, &key.key, false, None);
        self.given(&key.table, &key.key, self.view.get(key)?)
    }
    fn get_for_display(&self, key: &RowKey) -> Option<Row> {
        self.look(&key.table, &key.key, false, None);
        self.given(&key.table, &key.key, self.view.get_for_display(key)?)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.look(table, prefix, true, None);
        self.rows(table, self.view.scan(table, prefix))
    }
    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.look(table, from, true, Some(limit));
        self.rows(table, self.view.scan_range(table, from, to, limit))
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn fault(&self) -> Option<Refusal> {
        self.view.fault()
    }
    fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
        self.view.callers_value(key)
    }
    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.view.kind_of(kind)
    }
    /// What changed rows give is no sum of the vault's.
    fn kept(&self, what: &[u8]) -> Option<Vec<u8>> {
        if !self.changed.is_empty() {
            return None;
        }
        self.view.kept(what)
    }
    fn keep(&self, what: &[u8], sum: &[u8]) {
        if self.changed.is_empty() {
            self.view.keep(what, sum);
        }
    }
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        self.view.indexed(index, key)
    }
    fn indexed_range(
        &self,
        index: &Name,
        lo: &[u8],
        hi: Option<&[u8]>,
        limit: usize,
        newest: bool,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        self.view.indexed_range(index, lo, hi, limit, newest)
    }
    fn indexed_entries(
        &self,
        index: &RowIndex,
        from: (&[u8], &[u8]),
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
        self.view.indexed_entries(index, from, to, limit)
    }
}

/// What `ask` is answered, and the looks of its one call of `verb`, which reads the rows as `changed` gives them.
fn watched<T>(
    lab: &mut Lab,
    verb: Name,
    changed: Changed,
    ask: impl FnOnce(&mut Lab) -> T,
) -> (T, Vec<Look>) {
    let looks: Arc<Mutex<Vec<Look>>> = Arc::default();
    let noted = looks.clone();
    lab.steps.next(verb, move |call| {
        call.answer_over(&Watched {
            view: call.view,
            looks: noted,
            changed,
        })
    });
    let answer = ask(lab);
    let looks = looks.lock().unwrap().clone();
    (answer, looks)
}

/// The key `tail` names under the conversation of `room`.
fn under(table: Name, room: Id, tail: &str) -> RowKey {
    let conversation = conversation_row_key(room).key;
    RowKey::new(table, [conversation.as_slice(), tail.as_bytes()].concat())
}

/// Whether a scan took every row that `table` holds of `room`.
fn read_whole(looks: &[Look], table: &Name, room: Id) -> bool {
    let of_room = conversation_row_key(room).key;
    let whole = |look: &Look| look.scan && look.most.is_none() && of_room.starts_with(&look.at);
    looks.iter().any(|look| look.table == *table && whole(look))
}

/// The looks at rows whose key begins with that of `key`, in its table.
fn looks_at<'a>(looks: &'a [Look], key: &RowKey) -> Vec<&'a Look> {
    let begins = |look: &&Look| look.table == key.table && look.at.starts_with(&key.key);
    looks.iter().filter(begins).collect()
}

/// A page of a room with no reaction looks for one once, not under every turn, and the first one put is on the next
/// page. Two comments on one view, in a room that holds more views than a page takes, read that view alone and once.
#[test]
fn reactions_probe_and_comment_views_avoid_room_wide_fanout() {
    let mut lab = Lab::open();
    let bo = lab.person("Bo");
    let room = lab.room.id;
    let page = |lab: &mut Lab, rows: u32| {
        let ask = ReadRoomInput {
            room,
            after: None,
            rows: Some(rows),
            order: Some(RoomOrder::NewestFirst),
            limit: None,
            exchange: false,
            speech_only: false,
            roots_only: false,
        };
        watched(lab, verbs::READ_ROOM, Changed::new(), |lab| {
            let page: RoomPageWithFiles = lab.done(None, verbs::READ_ROOM, &ask);
            (page.page.page.turns, page.turn_files)
        })
    };
    let claims = |looks: &[Look]| {
        looks
            .iter()
            .filter(|look| look.table == TABLE_CLAIM)
            .count()
    };

    let posted = [0; 8].map(|_| lab.post(None, lab.to(&[]), "plain"));
    let ((turns, _), looks) = page(&mut lab, 8);
    assert_eq!((turns.len(), claims(&looks)), (8, 1), "{looks:?}");
    let (_, looks) = page(&mut lab, 8);
    assert_eq!(claims(&looks), 0, "the view keeps that there is none");
    let mark = ReactionArgs {
        room,
        turn: posted[3].turn,
        message: Some(posted[3].messages[0]),
        mark: "👍".into(),
    };
    let told: Reacted = lab.done(None, verbs::REACTION_PUT, &mark);
    assert!(told.written);
    let own = lab.read_turn(None, mark.turn).turn.unwrap();
    assert_eq!(own.messages[0].reactions[0].mark, mark.mark);
    let ((turns, _), _) = page(&mut lab, 8);
    assert!(turns.contains(&own), "{turns:#?}");

    let post =
        |lab: &mut Lab, who: Who, parts: Vec<Value>, comment: Option<ViewAnchor>| -> Posted {
            let placing = placing(room, lab.page(None).head);
            let mut post: PostInput =
                of_json(json!({"placing": placing, "parts": parts, "end": "Complete"}));
            post.comment = comment;
            lab.done(who, verbs::TURN_POST, &post)
        };
    let score = |text: &str| {
        let blocks = json!([
            {"start": 0, "end": 4, "data": "wave"},
            {"start": 5, "end": 10, "data": "staff"}
        ]);
        let view = json!({"pack": "studio", "component": "score", "version": 1, "blocks": blocks});
        json!({"text": text, "view": view})
    };
    post(&mut lab, None, vec![score("wave staff"); 65], None);
    // The view's text goes on in a second message, which nothing but the proof of the view reads.
    lab.set(keys::MESSAGE_SPLIT_AT, json!(16));
    let parts = vec![score("wave staff, and words past the cut")];
    let source = post(&mut lab, None, parts, None);
    let read = lab.read_turn(None, source.turn);
    let view = &read.turn_files[0].views[0];
    let comments = [(0, 0, 4), (1, 5, 10)].map(|(block, start, end)| {
        let anchor = ViewAnchor {
            turn: source.turn,
            part: view.part,
            block: view.blocks[block],
            revision: view.row.revision,
            quote: QuoteArgs {
                message: view.row.messages[0],
                start,
                end,
            },
        };
        let words = vec![json!({"text": "a comment"})];
        let said = post(&mut lab, Some(bo.key), words, Some(anchor));
        (said.turn, anchor)
    });
    let ((turns, files), looks) = page(&mut lab, 2);
    assert_eq!(turns.len(), 2);
    for (turn, anchor) in comments {
        let own = lab.read_turn(None, turn).turn_files;
        assert_eq!(own[0].comments[0].source, anchor);
        assert!(files.contains(&own[0]), "{files:#?}");
    }
    assert!(!read_whole(&looks, &kinds::TURN_VIEW, room), "{looks:?}");
    let of_source = RowKey::new(kinds::TURN_VIEW, turn_row_key(room, source.turn).key);
    let proof = message_row_key(room, source.turn, view.row.messages[1]);
    let looked = [of_source, proof].map(|key| looks_at(&looks, &key).len());
    assert_eq!(looked, [1, 1], "once for both comments: {looks:?}");
}

/// A bind and a poll by the index give what the room read whole gives, and look at none of its chatter. A request to
/// make an ask again answers nothing, and a message answers though its turn is not shown.
#[test]
fn relay_bind_and_read_avoid_full_room_scans_and_keep_ask_again_and_orphan_rules() {
    let mut lab = Lab::open();
    let (lead, relay) = (lab.lead("lead"), lab.agent("relay", &[]));
    let (room, owner, by) = (lab.room.id, lab.owner, Some(lead.key));
    let chatter = [0; 12].map(|_| lab.post(None, lab.to(&[]), "chatter").turn);
    let root = lab.post(None, lab.to(&[lead.person.0]), "status?");
    let [_, closed, again] =
        ["open?", "answered?", "once more?"].map(|text| lab.post(by, lab.to(&[owner]), text));
    let answer = lab.post(None, lab.answering(&closed, &[lead.person.0]), "yes");
    let ask = AskAgain {
        turn: again.turn,
        how: AskHow::MakeAgain,
    };
    let _: Posted = lab.done(None, verbs::TURN_ASK_AGAIN, &AskAgainArgs { room, ask });
    // The clock of this reply ran ahead of the binds below, which leave it behind by its moment and its id.
    let now = lab.vault.now();
    lab.vault.machine.at(now + 60_000);
    let early = lab.post(by, lab.answering(&root, &[owner]), "told before the bind");
    lab.vault.machine.at(now);
    let quiet = |looks: &[Look]| {
        let mut turns = chatter.iter().map(|turn| turn_row_key(room, *turn).key);
        let mut whole = [kinds::TURN, kinds::MESSAGE].into_iter();
        !whole.any(|table| read_whole(looks, &table, room))
            && !turns.any(|key| looks.iter().any(|look| look.at.starts_with(&key)))
    };

    let mut bind = |route: &str, changed: Changed| {
        let grant = lab.delegate(relay, &[powers::RELAY_READ]);
        watched(&mut lab, verbs::RELAY_BIND, changed, |lab| {
            lab.bind(grant, lead, route)
        })
    };
    let (binding, looks) = bind("by the index", Changed::new());
    assert!(quiet(&looks), "{looks:?}");
    let by_place = under(kinds::ROOM_BY_PLACE, room, "/by_place");
    let (other, looks) = bind("whole", vec![(by_place, None)]);
    assert!(read_whole(&looks, &kinds::TURN, room));
    let behind = Watermark {
        at: lab.read_turn(None, early.turn).turn.unwrap().row.at,
        at_ids: vec![early.turn],
    };
    let rows = lab.rows(&kinds::RELAY_BINDING);
    for binding in [binding, other] {
        let bound = rows
            .values()
            .filter_map(|row| RoomBindingRow::decode(&row.body));
        let mut bound = bound.filter(|row| row.binding.binding == binding);
        assert_eq!(bound.next().unwrap().binding.bound_watermark, behind);
    }

    lab.vault.machine.at(now + 120_000);
    lab.post(by, lab.answering(&root, &[owner]), "told after it");
    let mut poll = |changed: Changed| {
        watched(&mut lab, verbs::RELAY_READ, changed, |lab| {
            lab.mail(relay, binding, None)
        })
    };
    let (mail, _) = poll(Changed::new());
    let open = [
        ("ask", "open?"),
        ("ask", "once more?"),
        ("text", "told after it"),
    ];
    assert_eq!(said(&mail), open);
    let (next, looks) = poll(Changed::new());
    assert_eq!(next, mail);
    assert!(quiet(&looks), "{looks:?}");
    let scans = |table: Name| looks.iter().any(|look| look.scan && look.table == table);
    assert!(!scans(kinds::TURN), "{looks:?}");
    // An index of asks that is not there, or stands at another place, proves nothing (TALK-N10).
    let marker = under(kinds::ROOM_INDEX, room, "/index/asks");
    for place in [None, Some(world("elsewhere"))] {
        let (whole, looks) = poll(vec![(marker.clone(), place)]);
        assert_eq!(whole, mail);
        assert!(read_whole(&looks, &kinds::TURN, room));
    }
    let turn = (turn_row_key(room, answer.turn), None);
    let words = message_row_key(room, answer.turn, answer.messages[0]);
    for more in [None, Some((marker, None))] {
        let mut unseen = Changed::from([turn.clone()]);
        unseen.extend(more);
        assert_eq!(poll(unseen.clone()).0, mail);
        unseen.push((words.clone(), None));
        assert_eq!(said(&poll(unseen).0)[1], ("ask", "answered?"));
    }
}

/// A finished turn by `from` to `to` that answers `answers`, in the thread of `near`, and its one message: the rows a
/// post at `place` writes.
fn said_at(
    lab: &Lab,
    place: Place,
    [from, to]: [Id; 2],
    near: &Posted,
    answers: Option<Id>,
) -> (Vec<Draft>, Id, Id) {
    let (room, now) = (lab.room.id, lab.vault.now());
    let turn = Id::of(Purpose::new("talk.laboratory"), &[&raw(&(from, answers))]);
    let message = Id::of(Purpose::new("talk.laboratory"), &[&turn.to_stored()]);
    let row = Turn {
        room,
        session: near.session,
        author: from,
        at: Moment(now),
        follows: Some(near.turn),
        thread: Some(near.turn),
        answers,
        addressed_to: vec![to],
        once_for: None,
        regenerates: None,
        asks_again: None,
        started_session: None,
        end: End::Complete,
        mark: None,
    };
    let words = Message {
        turn,
        order: 0,
        parent: None,
        answers,
        quote: None,
        end: Some(End::Complete),
    };
    let row = turn_body(&row, String::new(), level::PRIVATE).unwrap();
    let words = message_body(room, &words, "said aside".into(), level::PRIVATE).unwrap();
    let key = message_row_key(room, turn, message);
    let rows = vec![
        Draft::in_form(turn_row_key(room, turn), kinds::TURN, place, &row).unwrap(),
        Draft::in_form(key, kinds::MESSAGE, place, &words).unwrap(),
    ];
    (rows, turn, message)
}

/// Each read of the open asks gives, by the index and by the rows read whole, the same asks: an answer closes an ask
/// for who reads it where it stands and never on the trunk outside a thread's place (TALK-N10), and the end of a job
/// closes the requests its first line names and no other.
#[test]
fn place_asks_and_open_asks_preserve_results_and_private_thread_isolation() {
    let mut lab = Lab::open();
    let home = lab.room;
    let (lead, carrier, bo) = (lab.lead("lead"), lab.carrier("carrier"), lab.person("Bo"));
    let (from, to) = (lead.person.0, bo.person.0);
    let room = lab.make_room(inside(home.place, "the room"));
    lab.enter(room);
    for who in [lead, carrier, bo] {
        lab.join(who);
    }
    let [open, closed] =
        ["open?", "closed?"].map(|text| lab.post(Some(lead.key), lab.to(&[to]), text));
    lab.post(Some(bo.key), lab.answering(&closed, &[from]), "yes");

    let unindexed = |room: Id| (under(kinds::ROOM_INDEX, room, "/index/asks"), None);
    let asks_of_bo = |lab: &mut Lab, place: Place, changed: Changed| {
        watched(lab, verbs::READ_ASKS, changed, |lab| {
            let answer = lab.call_at(place, Some(bo.key), verbs::READ_ASKS, &());
            let asks: OpenAsks = decode(&done(answer, &verbs::READ_ASKS).0);
            asks.asks.iter().map(|ask| ask.turn).collect::<Vec<Id>>()
        })
    };
    let asks_of_the_place = |lab: &mut Lab, carrier: LetIn, changed: Changed| {
        let args = PlaceAsksArgs {
            room: Some(lab.room.id),
        };
        watched(lab, verbs::READ_PLACE_ASKS, changed, |lab| -> RoutedAsks {
            lab.done(Some(carrier.key), verbs::READ_PLACE_ASKS, &args)
        })
    };
    let ids = |asks: &RoutedAsks| asks.items.iter().map(|ask| ask.id).collect::<Vec<Id>>();
    let answers = under(kinds::ROOM_INDEX, room.id, "/index/n/");

    // Bo answers the open ask at a place inside the room's own, where the index names the answer too.
    let aside = Place {
        facet: Axis::One(id("aside")),
        ..room.place
    };
    let (mut rows, turn, message) = said_at(&lab, aside, [to, from], &open, Some(open.messages[0]));
    for by in [turn, message] {
        let named = [open.messages[0], by].map(|id| id.to_stored()).concat();
        let key = RowKey::new(answers.table.clone(), [answers.key.clone(), named].concat());
        rows.push(Draft::new(key, kinds::ROOM_INDEX, aside, raw(&turn)));
    }
    lab.enter(Room {
        place: aside,
        ..room
    });
    lab.plant(rows);
    lab.enter(room);
    for changed in [Changed::new(), vec![unindexed(room.id)]] {
        let (asks, _) = asks_of_bo(&mut lab, room.place, changed.clone());
        let (placed, _) = asks_of_the_place(&mut lab, carrier, changed);
        assert_eq!((asks, ids(&placed)), (vec![open.turn], vec![open.turn]));
    }
    let (asks, looks) = asks_of_bo(&mut lab, aside, Changed::new());
    assert!(asks.is_empty());
    assert!(looks_at(&looks, &answers).is_empty(), "{looks:?}");

    // In a private thread, whose rows are in none of the room's families, an ask is open until it is answered there.
    let apart = inside(home.place, "between two");
    lab.private_thread(apart, bo);
    let (rows, asked, words) = said_at(&lab, apart, [from, to], &open, None);
    let (reply, ..) = said_at(&lab, apart, [to, from], &open, Some(words));
    for (rows, left) in [(rows, vec![asked]), (reply, vec![])] {
        lab.enter(Room {
            place: apart,
            ..room
        });
        lab.plant(rows);
        lab.enter(room);
        let (asks, looks) = asks_of_bo(&mut lab, apart, Changed::new());
        assert_eq!(asks, left);
        assert!(looks_at(&looks, &answers).is_empty(), "{looks:?}");
        let (asks, _) = asks_of_bo(&mut lab, room.place, Changed::new());
        assert_eq!(asks, [open.turn]);
    }

    // The Gate does not keep sums for a reader with nested-room exclusions. Check reuse
    // in a room without those exclusions, with the same carrier powers.
    let mut lab = Lab::open();
    let home = lab.room;
    let (lead, carrier) = (lab.lead("lead"), lab.carrier("carrier"));
    let handlers = json!({
        "ask": {"via": "relay", "accepts": ["ask"]},
        "job": {"via": "ticket", "accepts": ["job"]},
    });
    let carry = json!({"room": home.id, "lead": lead.person, "handlers": handlers});
    lab.set(keys::CARRY, json!({(place_key(&home.place)): carry}));
    let ask = lab.post(Some(lead.key), lab.to(&[lab.owner]), "May we?");
    let tags = ["request", "request-job"];
    let [ended, answered, in_words, in_digits, below] = ["1", "2", "3", "4", "5"]
        .map(|text| lab.note(Some(lead.key), "request job: x", &tags, text));
    for words in [
        format!("job end {}: done", ended.to_hex()),
        format!(
            "answer to request {} (job): done after {}",
            answered.to_hex(),
            in_words.to_hex()
        ),
        format!("job end a{}: done", in_digits.to_hex()),
        format!("job end\n{}", below.to_hex()),
    ] {
        lab.job_end(Some(carrier.key), &words);
    }
    let (first, looks) = asks_of_the_place(&mut lab, carrier, Changed::new());
    assert_eq!(ids(&first), [ask.turn, in_words, in_digits, below]);
    let (next, later) = asks_of_the_place(&mut lab, carrier, Changed::new());
    let (whole, _) = asks_of_the_place(&mut lab, carrier, vec![unindexed(home.id)]);
    assert_eq!((&next, &whole), (&first, &first));
    let ends = under(kinds::ROOM_INDEX, home.id, "/index/j/");
    let read = [&looks, &later].map(|looks| looks_at(looks, &ends).len());
    assert_eq!(read, [1, 0], "the view keeps what the jobs' ends name");
}

/// A turn read borrows what it writes and keeps its bytes; the shape of a conversation answers the same whether its
/// children were asked for before or not; an exchange is known by its first bytes, however its messages are cut; and
/// a wake passes over what a take spent, by the mark of it alone.
#[test]
fn zero_clone_turn_read_lazy_shape_streaming_exchange_and_spent_watch_events() {
    const NOTE: Name = Name::new("notes.note");
    const SIGNAL: Name = Name::new("tools.event_wake");
    let [notes, tools] = [("notes", NOTE), ("tools", SIGNAL)].map(|(p, k)| EntityWriter::of(p, k));
    let more = Build::default().with_pack(notes.0.clone(), notes);
    let more = more.with_pack(tools.0.clone(), tools);
    let mut lab = Lab::with(pack_talk::declaration(), more);
    let Room { id: room, place } = lab.room;
    let by = Some(lab.carrier("carrier").key);
    let reader = lab.agent("reader", &[powers::WATCH_SAMPLE, READ]);
    let lead = lab.person("lead").person.0;
    let fields = |of: [(&str, String); 2]| -> BTreeMap<String, String> {
        of.map(|(name, value)| (name.to_string(), value)).into()
    };

    // A watch hit: due until a take spends it, and then its note is not looked at.
    lab.enrol(30, 20);
    let mut note = |label: &str, tags: &str, count: i64| -> Id {
        let entity = Entity {
            origin: format!("note:{label}").into(),
            label: label.into(),
            text: String::new(),
            fields: fields([("tags", tags.into()), ("count", count.to_string())]),
        };
        lab.done(None, Name::new("notes.put"), &entity)
    };
    note("resumed", "wake-pause", 0);
    let subject = note("waiting", "", 5);
    let rule = json!({
        "rule": "inbox", "read": "notes.note.count", "world": place.world, "facet": "*",
        "relationship": "*", "project": "*", "room": room, "lead": lead, "reader": reader.person,
        "revision": 1, "threshold": 3, "duration_ms": 0, "slot_ms": 0,
    });
    lab.set(keys::WATCH_RULES, json!([rule]));
    let key = RowKey::by_id(TABLE_ENTITY, subject);
    let row = &lab.rows(&TABLE_ENTITY)[&key];
    let sample = Sample {
        rule: "inbox".into(),
        revision: 1,
        cut: row.stamp.when.0,
        subject,
        values: [("count".to_string(), 5)].into(),
        versions: vec![row.version()],
    };
    let told: Sampled = lab.done(Some(reader.key), verbs::WATCH_SAMPLE, &sample);
    assert!(told.accepted);
    let wake = |lab: &mut Lab| {
        watched(lab, verbs::WAKE_READ, Changed::new(), |lab| {
            lab.wake(by, lead).line
        })
    };
    let (line, looks) = wake(&mut lab);
    assert_eq!(line, "due now: the watch inbox came due");
    assert!(!looks_at(&looks, &key).is_empty());
    assert!(lab.take(by, lead).taken);
    let (line, looks) = wake(&mut lab);
    assert_eq!(line, "nothing due");
    assert!(looks_at(&looks, &key).is_empty(), "{looks:?}");

    // Two signals of the tools: each is due once, and the one a take spent hides none behind it.
    let signals = ["one", "two"].map(|name| {
        let origin = raw(&(place, room, lead, id(name)));
        let signal = entity_id(&SIGNAL, &origin).0;
        let facet = format!("tools-event/{}/{}", room.to_hex(), lead.to_hex());
        let entity = Entity {
            origin,
            label: name.into(),
            text: String::new(),
            fields: fields([("kind", facet), ("occurrence", id(name).to_hex())]),
        };
        let _: () = lab.done(None, Name::new("tools.tell"), &entity);
        lab.vault.ticks(4);
        format!("due now: external event {}", signal.to_hex())
    });
    let due = signals.each_ref().map(|_| {
        let (line, _) = wake(&mut lab);
        assert!(lab.take(by, lead).taken);
        line
    });
    assert_eq!(BTreeSet::from(due), BTreeSet::from(signals));
    let (line, looks) = wake(&mut lab);
    assert_eq!(line, "nothing due");
    let mut spent = mark_key(room, Some(lead));
    spent.key.extend_from_slice(b"/event/");
    assert_eq!(looks_at(&looks, &spent).len(), 2, "{looks:?}");

    // An exchange whose first line is cut in three, and two near misses.
    let post = |lab: &mut Lab, texts: &[&str]| -> (RelayTurnRead, TurnRead) {
        let part = |text: &&str| PartArgs {
            text: text.to_string(),
            quote: None,
        };
        let args = PostArgs {
            parts: texts.iter().map(part).collect(),
            ..turn(lab.to(&[]), "")
        };
        let turn = lab.post_with(None, verbs::TURN_POST, &args).turn;
        let plain = lab.done(None, verbs::READ_TURN, &ReadTurnArgs { room, turn });
        (lab.read_turn(None, turn), plain)
    };
    let rest = "\nlead text 3:It.\nend 0:";
    let cut = ["[oneiron.exch", "ange/1]\nexter", "nal text 5:What?", rest];
    let (read, plain) = post(&mut lab, &cut);
    let exchange = plain.exchange.as_ref().expect("the exchange is found");
    assert_eq!(exchange[0].parts[0].payload, "What?");
    for first in [
        "[oneiron.exchange/2]\nexternal text 5:What?",
        "[oneiron.exchange/1]\nextern",
    ] {
        assert_eq!(post(&mut lab, &[first, rest]).1.exchange, None, "{first}");
    }

    // The bytes and the JSON of a turn read are those of the plain form; a relay's evidence is a tail in the bytes
    // and a field of the turn in the JSON.
    assert_eq!(raw(&read), raw(&plain));
    let text = |read: &RelayTurnRead| serde_json::to_string(read).unwrap();
    assert_eq!(text(&read), serde_json::to_string(&plain).unwrap());
    let evidence = RelayEvidence {
        kind: RelayKind::Press,
        actor: lead,
        owner: lab.owner,
        binding: id("binding"),
        grant: id("grant"),
        call: id("call"),
        source: RelaySource {
            route: "phone".into(),
            id: "event".into(),
            at: Moment(1),
        },
        ask: Some(id("ask")),
        option: Some("blue".into()),
    };
    let relayed = RelayTurnRead {
        relay: Some(evidence),
        ..read.clone()
    };
    let tail = raw(&relayed.relay);
    assert_eq!(raw(&relayed), [raw(&plain), tail].concat());
    let (mut told, whole) = (json!(relayed), json!(plain));
    let of_turn = told["turn"].as_object_mut().unwrap();
    assert_eq!(of_turn.remove("relay"), Some(json!(relayed.relay)));
    assert_eq!(told, whole);
    for read in [&read, &relayed] {
        assert_eq!(&decode::<RelayTurnRead>(&raw(read)), read);
        assert_eq!(
            &serde_json::from_str::<RelayTurnRead>(&text(read)).unwrap(),
            read
        );
    }

    // The trunk is root, then left and right; a thread of two hangs off the root.
    let record = |name: &str, parent: Option<&str>, thread: bool, at: u64| ShapeRecord {
        id: id(name),
        parent: parent.map(id),
        thread,
        live: true,
        placement: None,
        at,
    };
    let shape = ConversationShape::new([
        record("root", None, false, 1),
        record("left", Some("root"), false, 2),
        record("right", Some("root"), false, 3),
        record("reply", Some("root"), true, 4),
        record("reply to it", Some("reply"), true, 5),
    ])
    .unwrap();
    let unasked = shape.clone();
    let answers = |shape: &ConversationShape| {
        let line = shape.main_line_to(id("right")).unwrap().path;
        let chain = shape.thread_chain(id("root"), None).unwrap();
        (line, chain, shape.thread_roots(id("root"), None))
    };
    let told = (
        vec![id("root"), id("right")],
        vec![id("reply"), id("reply to it")],
        vec![id("reply")],
    );
    for shape in [&shape, &shape, &shape.clone(), &unasked] {
        assert_eq!(answers(shape), told);
    }
}
