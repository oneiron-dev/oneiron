//! Room, thread and wake history through the Gate, including pre-index rows.
use crate::laboratory::*;
use core_gate::core_body::part_a::scope::History;
use pack_talk::forms::*;
use pack_talk::kept_forms::{message_body, message_row_key, turn_body, turn_row_key};
use pack_talk::placed::WakeInput;
use pack_talk::turn_files::{FilePartSeen, TurnFiles};
use pack_talk::{kinds, verbs};
use serde::Serialize;

pub const STREAM_IDLE_SECS: u64 = 30;

pub fn texts(page: &RoomPage) -> Vec<&str> {
    let messages = page.turns.iter().flat_map(|turn| &turn.messages);
    messages.filter_map(|m| m.text.as_deref()).collect()
}

pub fn message_texts(turn: &TurnSeen) -> impl Iterator<Item = &str> {
    turn.messages.iter().map(|m| m.text.as_deref().unwrap())
}

pub fn frame(
    stream: Id,
    sequence: u32,
    text: &str,
    fragment: &str,
    end: bool,
) -> StreamAppendInput {
    StreamAppendInput {
        stream,
        text: text.into(),
        frame: Some(StreamFrame {
            sequence,
            view_fragment: fragment.into(),
            end,
        }),
    }
}

pub fn turn_ids(turns: &[TurnSeen]) -> Vec<Id> {
    turns.iter().map(|t| t.turn).collect()
}

pub fn reply_to(room: Id, thread: Id, head: Id) -> TurnPlacing {
    TurnPlacing {
        thread: Some(thread),
        ..placing(room, Some(head))
    }
}

pub fn thread_args(room: Id, thread: Id) -> ReadThreadArgs {
    ReadThreadArgs {
        room,
        thread,
        after: None,
        rows: None,
    }
}

pub fn replies_args(room: Id, turn: Id) -> ReadRepliesArgs {
    ReadRepliesArgs {
        room,
        turn,
        after: None,
        rows: None,
    }
}

pub fn span_args(room: Id, after: Id, through: Id) -> ReadSpanArgs {
    ReadSpanArgs {
        room,
        after,
        through,
        session: None,
        include_forks: false,
    }
}

/// The key of the mark of a lead's wakes, and of the room-wide mark of before (`None`).
pub fn mark_key(room: Id, lead: Option<Id>) -> RowKey {
    let mut key = under(kinds::WAKE_MARK, room, "/wake");
    if let Some(lead) = lead {
        key.key.push(b'/');
        key.key.extend_from_slice(&lead.to_stored());
    }
    key
}

pub fn pings(line: &WakeLine) -> Vec<Id> {
    line.pings.iter().map(|ping| ping.turn).collect()
}

/// An addressed thread turn and message from a room without the secondary indexes.
pub fn said_at(
    lab: &Lab,
    place: Place,
    [from, to]: [Id; 2],
    near: &Posted,
    root: Id,
    answers: Option<Id>,
    text: &str,
) -> (Vec<Draft>, Id, Id) {
    let room = lab.room.id;
    let turn = Id::of(Purpose::new("talk.laboratory"), &[&raw(&(from, answers))]);
    let message = Id::of(Purpose::new("talk.laboratory"), &[&turn.to_stored()]);
    let row = Turn {
        thread: Some(root),
        answers,
        addressed_to: vec![to],
        ..lab.turn_after(from, near)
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
    let words = message_body(room, &words, text.into(), level::PRIVATE).unwrap();
    let key = message_row_key(room, turn, message);
    let rows = vec![
        Draft::in_form(turn_row_key(room, turn), kinds::TURN, place, &row).unwrap(),
        Draft::in_form(key, kinds::MESSAGE, place, &words).unwrap(),
    ];
    (rows, turn, message)
}

/// Each person can read at home but joins only the child room.
pub fn child_room<const N: usize>(label: &str, names: [&str; N]) -> (Lab, [LetIn; N]) {
    let mut lab = Lab::open();
    let home = lab.room.place;
    let room = lab.make_room(inside(home, label));
    lab.enter(room);
    let people = names.map(|label| {
        let who = lab.vault.let_in(label, Some(home));
        lab.join(who);
        who
    });
    (lab, people)
}

impl Lab {
    pub fn late_member(&mut self, label: &str, at: Place) -> LetIn {
        self.vault.machine.later(1_000);
        let member = self.vault.let_in(label, Some(at));
        self.join_with(member.person.0, History::FromNow);
        self.vault.machine.later(1_000);
        member
    }

    pub fn private_thread(&mut self, place: Place, members: impl IntoIterator<Item = LetIn>) -> Id {
        use core_gate::core_body::part_a::scope::START_THREAD;
        let room = self.room.id;
        let thread = decode(&self.owner_placed(START_THREAD, place, &room));
        for member in members {
            self.join_thread(place, thread, member.person.0);
        }
        thread
    }

    pub fn join_thread(&mut self, place: Place, thread: Id, who: Id) {
        use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, ThreadAdd};
        let add = ThreadAdd {
            thread,
            who,
            history: History::Full,
        };
        self.owner_placed(ADD_TO_THREAD, place, &add);
    }

    pub fn reply(&mut self, who: Who, root: Id, head: Id, text: &str) -> Id {
        self.post(who, reply_to(self.room.id, root, head), text)
            .turn
    }

    pub fn begin(&mut self, who: Who, placing: TurnPlacing) -> Id {
        let args = StreamBeginArgs {
            placing,
            quote: None,
        };
        let begun: StreamSeen = self.done(who, verbs::STREAM_BEGIN, &args);
        begun.stream
    }

    pub fn append(&mut self, who: Who, stream: Id, text: &str) -> StreamSeen {
        let args = StreamAppendArgs {
            stream,
            text: text.into(),
        };
        self.done(who, verbs::STREAM_APPEND, &args)
    }

    pub fn append_frame(&mut self, input: &StreamAppendInput) -> StreamProgress {
        self.done(None, verbs::STREAM_APPEND, input)
    }

    pub fn finish(&mut self, who: Who, stream: Id) -> Posted {
        let ended: StreamEnded = self.done(who, verbs::STREAM_FINISH, &StreamEndArgs { stream });
        ended.posted.expect("the finish posts the turn")
    }

    pub fn assert_no_streams(&mut self) {
        for table in [kinds::STREAM, kinds::STREAM_PART] {
            assert!(self.rows(&table).is_empty(), "{table}");
        }
    }

    pub fn tick_idle(&mut self) {
        let tick = self.vault.tick_after((STREAM_IDLE_SECS + 1) * 1_000);
        assert!(
            tick.receipts
                .iter()
                .any(|r| r.verb == verbs::STREAM_END_IDLE)
        );
    }

    pub fn output(&mut self, who: Who, verb: Name, args: &impl Serialize) -> Vec<u8> {
        done(self.call(who, verb.clone(), args), &verb).0
    }

    /// Check the same row and file pins across all projections that include this turn.
    pub fn projected(&mut self, who: Who, turn: Id) -> (TurnSeen, Vec<FilePartSeen>) {
        let parts = |files: Vec<TurnFiles>| {
            files
                .into_iter()
                .find(|f| f.turn == turn)
                .map(|f| f.parts)
                .unwrap_or_default()
        };
        let direct = self.read_turn(who, turn);
        let shown = direct.turn.unwrap();
        let expected = parts(direct.turn_files);
        let check = |turns: &[TurnSeen], files| {
            let row = turns.iter().find(|t| t.turn == turn).map(|t| &t.row);
            assert_eq!(row, Some(&shown.row));
            assert_eq!(parts(files), expected);
        };
        let room = self.room.id;
        let args = room_args(room);
        let page: RoomPageWithFiles = self.done(who, verbs::READ_ROOM, &args);
        check(&page.page.page.turns, page.turn_files);
        let headers = ReadRoomArgs {
            limit: Some(BodyLimit(0)),
            ..args
        };
        let page: RoomPageWithFiles = self.done(who, verbs::READ_ROOM, &headers);
        assert_eq!(parts(page.turn_files), expected);

        if let (Some(root), Some(parent)) = (shown.row.thread, shown.row.follows) {
            let thread: ThreadPage = self.done(who, verbs::READ_THREAD, &thread_args(room, root));
            check(&thread.turns, thread.turn_files);
            let replies: RepliesPage =
                self.done(who, verbs::READ_REPLIES, &replies_args(room, parent));
            check(&replies.replies, replies.turn_files);
            let span: SpanRead = self.done(who, verbs::READ_SPAN, &span_args(room, parent, turn));
            check(&span.turns, span.turn_files);
        }
        (shown, expected)
    }

    pub fn turn_after(&self, author: Id, after: &Posted) -> Turn {
        Turn {
            room: self.room.id,
            session: after.session,
            author,
            at: Moment(self.vault.now()),
            follows: Some(after.turn),
            thread: None,
            answers: None,
            addressed_to: Vec::new(),
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end: End::Complete,
            mark: None,
        }
    }

    pub fn plant_at(&mut self, place: Place, rows: Vec<Draft>) {
        let room = self.enter(Room { place, ..self.room });
        self.plant(rows);
        self.enter(room);
    }

    pub fn plant_room_marker(&mut self, room: Room) {
        let marker = under(kinds::ROOM_INDEX, room.id, "/index");
        let index = Draft::new(marker, kinds::ROOM_INDEX, room.place, b"indexed".to_vec());
        self.plant_at(room.place, vec![index]);
    }

    pub fn gated(&mut self, who: Who, verb: Name, lead: Id, filter: &WakeFilter) -> WakeLine {
        let args = WakeArgs {
            filter: Some(filter.clone()),
            ..self.wake_args(lead)
        };
        self.done(who, verb, &WakeInput::Plain(args))
    }

    pub fn mark(&mut self, lead: Id) -> (WakeMark, Vec<Id>) {
        let key = mark_key(self.room.id, Some(lead));
        let row = &self.rows(&kinds::WAKE_MARK)[&key];
        let (mark, rest) = postcard::take_from_bytes(&row.body).unwrap();
        let tail = if rest.is_empty() {
            Vec::new()
        } else {
            postcard::from_bytes(rest).unwrap()
        };
        (mark, tail)
    }

    pub fn assert_cursor(&mut self, lead: Id, cursor: Option<Id>, tail: &[Id]) {
        let (mark, actual) = self.mark(lead);
        assert_eq!(mark.read_on.map(|point| point.turn), cursor);
        assert_eq!(actual, tail);
    }

    pub fn served(&mut self, receipt: &core_gate::types::Receipt) -> Vec<RowKey> {
        use core_gate::call::{Measurement, measurement_key};
        use core_gate::kinds::TABLE_MEASUREMENT;
        let row = &self.rows(&TABLE_MEASUREMENT)[&measurement_key(&receipt.call)];
        row.read::<Measurement>().expect("measurement").served
    }
}
