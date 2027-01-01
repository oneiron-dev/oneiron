//! Notes among the parts of a turn: what a post may carry, what each reader is given of it, and the bytes of both.

use crate::history::{replies_args, reply_to, span_args, thread_args};
use crate::laboratory::*;
use crate::turn_file_parts::{post, said, with_picture};
use core_pack_api::VerbMark;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::document::{OpId, Version};
use core_pack_api::rows::conversation::TurnBody;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::level;
use forms_talk::TurnReadWithNotes;
use pack_notes::forms::{CreateArgs, Created, EditArgs, Edited, NoteNamed, NoteState, Overrides};
use pack_notes::kinds::{NOTE, PRIVATE_NOTE};
use pack_notes::note_kinds::Level;
use pack_talk::forms::*;
use pack_talk::kept_forms::turn_row_key;
use pack_talk::turn_files::*;
use pack_talk::{keys, kinds, powers, verbs::*, words};
use proofs_host::refused;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fmt::Debug;

const TITLE: &str = "Zephyrine ledger";
const KIND: &str = "research";
const WITHHELD: &str = "(withheld)";
const ERASED: &str = "(erased)";
const PICTURE: &str = "heron.png";

fn key(note: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, note)
}

fn version(pin: Option<OpId>) -> Version {
    Version::of([pin.expect("a text has a pin")])
}

/// A note of `who`'s at `at`, and the version it was born with.
fn write_at(
    lab: &mut Lab,
    at: Place,
    who: Who,
    title: &str,
    level: Option<Level>,
) -> (Id, Version) {
    let args = CreateArgs {
        overrides: Overrides {
            level,
            ..Overrides::default()
        },
        ..of_json(json!({"kind": KIND, "title": title, "text": "its first words"}))
    };
    let made: Created = lab.done_at(at, who, pack_notes::verbs::CREATE, &args);
    (made.note, version(made.pin))
}

fn write(lab: &mut Lab, title: &str) -> Id {
    let here = lab.room.place;
    write_at(lab, here, None, title, None).0
}

fn part(note: Id) -> Value {
    json!({"note": {"note": note}})
}

/// Reads an answer as `T` and writes it again, as bytes and as JSON; `wire` is given both.
fn read_as<T>(wire: &mut Vec<Vec<u8>>, bytes: Vec<u8>) -> T
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let read: T = decode(&bytes);
    assert_eq!(raw(&read), bytes);
    let text = serde_json::to_string(&read).unwrap();
    assert_eq!(serde_json::from_str::<T>(&text).unwrap(), read);
    wire.extend([bytes, text.into_bytes()]);
    read
}

/// One turn as `who` reads it, and every byte each read that gives it answered him.
struct Given {
    turn: RelayTurnRead,
    notes: Vec<NotePartSeen>,
    wire: Vec<Vec<u8>>,
}

/// Reads the turn by each of the reads that give turns; all of them give the same parts of it.
fn given(lab: &mut Lab, who: Who, turn: Id) -> Given {
    let room = lab.room.id;
    let mut wire = Vec::new();
    let of = |files: &[TurnFiles]| {
        assert!(files.iter().all(|held| *held != empty(held.turn)));
        files.iter().find(|held| held.turn == turn).cloned()
    };
    let own = lab.output(who, READ_TURN, &turn_args(room, turn));
    let published: TurnReadWithNotes = decode(&own);
    let read: RelayTurnRead = read_as(&mut wire, own);
    let held = of(&read.turn_files);
    let notes = held.clone().map_or(Vec::new(), |held| held.notes);
    let as_published = published.turn_notes.into_iter().flat_map(|turn| turn.parts);
    assert_eq!(as_published.collect::<Vec<_>>(), notes);
    let text = serde_json::from_value::<TurnReadWithNotes>(json!(read)).unwrap();
    let as_published = text.turn_notes.into_iter().flat_map(|turn| turn.parts);
    assert_eq!(as_published.collect::<Vec<_>>(), notes);

    let page = lab.output(who, READ_ROOM, &room_args(room));
    let page: RoomPageWithFiles = read_as(&mut wire, page);
    assert_eq!(of(&page.turn_files), held);
    let headers = ReadRoomArgs {
        limit: Some(BodyLimit(0)),
        ..room_args(room)
    };
    let headers = lab.output(who, READ_ROOM, &headers);
    let headers: RoomPageWithFiles = read_as(&mut wire, headers);
    let of_header = of(&headers.turn_files).map_or(Vec::new(), |held| held.notes);
    assert_eq!(of_header, notes);

    let row = &read.turn.as_ref().expect("the turn is shown").row;
    if let Some(parent) = row.follows {
        if let Some(root) = row.thread {
            let thread = lab.output(who, READ_THREAD, &thread_args(room, root));
            let thread: ThreadPage = read_as(&mut wire, thread);
            assert_eq!(of(&thread.turn_files), held);
            let replies = lab.output(who, READ_REPLIES, &replies_args(room, parent));
            let replies: RepliesPage = read_as(&mut wire, replies);
            assert_eq!(of(&replies.turn_files), held);
        }
        let span = lab.output(who, READ_SPAN, &span_args(room, parent, turn));
        let span: SpanRead = read_as(&mut wire, span);
        assert_eq!(of(&span.turn_files), held);
    }
    Given {
        turn: read,
        notes,
        wire,
    }
}

fn empty(turn: Id) -> TurnFiles {
    TurnFiles {
        turn,
        parts: vec![],
        views: vec![],
        comments: vec![],
        notes: vec![],
    }
}

impl Given {
    /// The turn's texts, files and notes in the order a page draws them, from what the read gives alone.
    fn laid_out(&self) -> Vec<&str> {
        let none = (&[][..], &[][..]);
        let held = self.turn.turn_files.first();
        let (files, notes) = held.map_or(none, |held| (&held.parts[..], &held.notes[..]));
        let messages = &self.turn.turn.as_ref().unwrap().messages;
        let orders: BTreeSet<u32> = (files.iter().map(|file| file.order))
            .chain(notes.iter().map(|note| note.order))
            .chain(messages.iter().map(|message| message.row.order))
            .collect();
        let mut shown = Vec::new();
        for order in orders {
            let mut files = files.iter().filter(|file| file.order == order).peekable();
            let mut notes = notes.iter().filter(|note| note.order == order).peekable();
            for slot in 0.. {
                if let Some(note) = notes.next_if(|note| note.slot == slot) {
                    shown.push(match &note.state {
                        NotePartState::Shown(facts) => facts.title.as_str(),
                        NotePartState::Withheld => WITHHELD,
                        NotePartState::Erased => ERASED,
                    });
                } else if let Some(file) = files.next() {
                    let FileState::Shown(facts) = &file.file else {
                        panic!("the file is shown: {file:?}")
                    };
                    shown.push(&facts.name);
                } else {
                    break;
                }
            }
            assert!(notes.next().is_none(), "a slot past the parts beside it");
            let message = messages.iter().find(|message| message.row.order == order);
            shown.extend(message.and_then(|message| message.text.as_deref()));
        }
        shown
    }

    /// How many of the answers' bytes, postcard and JSON, hold `needle`.
    fn holding(&self, needle: &[u8]) -> usize {
        let holds = |bytes: &&Vec<u8>| bytes.windows(needle.len()).any(|part| part == needle);
        self.wire.iter().filter(holds).count()
    }

    /// What names a note: its id and its version's, as bytes and as text, its title and its kind.
    fn named(&self, note: Id, pin: &Version) -> [usize; 6] {
        let pin = pin.pin().unwrap().0;
        [
            self.holding(&note.to_stored()),
            self.holding(note.to_hex().as_bytes()),
            self.holding(&pin.to_stored()),
            self.holding(pin.to_hex().as_bytes()),
            self.holding(TITLE.as_bytes()),
            self.holding(KIND.as_bytes()),
        ]
    }
}

#[track_caller]
fn laid_out(lab: &mut Lab, who: Who, turn: Id, expected: &[&str]) {
    assert_eq!(given(lab, who, turn).laid_out(), expected);
}

fn note_rows(lab: &mut Lab) -> Vec<NoteRow> {
    let rows = lab.rows(&kinds::TURN_NOTE).into_values();
    let mut rows: Vec<NoteRow> = rows.map(|row| row.read_in_form().unwrap()).collect();
    rows.sort_by_key(|row| row.index);
    rows
}

/// The post is refused with `word`, and no row of Talk's is written.
#[track_caller]
fn not_posted(lab: &mut Lab, who: Who, post: &PostInput, word: Name) -> String {
    let tables = [
        kinds::TURN,
        kinds::MESSAGE,
        kinds::TURN_FILE,
        kinds::TURN_NOTE,
    ];
    let before = tables.clone().map(|table| lab.rows(&table));
    let refusal = refused(lab.call(who, TURN_POST, post));
    assert_eq!(refusal.word, word, "{refusal}");
    assert_eq!(tables.map(|table| lab.rows(&table)), before);
    refusal.to_string()
}

#[test]
fn what_carries_no_note_is_byte_for_byte_as_before_and_a_note_alone_leaves_no_empty_files() {
    let (mut lab, picture) = with_picture();
    let room = lab.room.id;
    // A post with no note is the fields of before and nothing after them, whichever of them it ends in.
    let texts = post(&lab, json!([{"text": "One."}]));
    assert_eq!(raw(&texts), raw(&texts.post));
    assert_eq!(json!(texts), json!(texts.post));
    let mut with_file = post(&lab, json!([{"text": "One."}, {"file": picture}]));
    assert_eq!(raw(&with_file), raw(&(&with_file.post, &with_file.files)));
    with_file.host_ended = true;
    let (words, files) = (&with_file.post, &with_file.files);
    assert_eq!(raw(&with_file), raw(&(words, files, true)));
    let revision = ViewRevision {
        semantic: id("words"),
        presentation: id("look"),
    };
    let mut pressed = texts.clone();
    pressed.choice = Some(ChoiceSelection {
        turn: id("card"),
        revision,
        option: "blue".into(),
        intent: ChoiceIntent::Press,
    });
    let before = (
        &pressed.post,
        &pressed.files,
        false,
        &pressed.views,
        &pressed.comment,
        &pressed.choice,
    );
    assert_eq!(raw(&pressed), raw(&before));

    // Nor do the five reads change, of texts and of files.
    let root = lab.say(None, "What is at the weir?").turn;
    let mut with_file = post(&lab, json!([{"text": "Look."}, {"file": picture}]));
    with_file.post.placing.thread = Some(root);
    let turn = lab.post_with(None, TURN_POST, &with_file).turn;
    let read = turn_args(room, turn);
    let own = lab.output(None, READ_TURN, &read);
    let (seen, parts) = lab.projected(None, turn);
    let files = vec![(turn, parts)];
    let of_turn = TurnRead {
        turn: Some(seen.clone()),
        exchange: None,
    };
    assert_eq!(own, raw(&(of_turn, None::<RelayEvidence>, &files)));
    let thread = lab.output(None, READ_THREAD, &thread_args(room, root));
    let page: ThreadPage = decode(&thread);
    let fields = (
        &page.turns,
        page.next_after,
        page.count,
        page.last_at,
        page.live,
        &files,
    );
    assert_eq!(thread, raw(&fields));
    let replies = lab.output(None, READ_REPLIES, &replies_args(room, root));
    let page: RepliesPage = decode(&replies);
    let fields = (&page.replies, &page.strips, page.next_after, &files);
    assert_eq!(replies, raw(&fields));
    let span = lab.output(None, READ_SPAN, &span_args(room, root, turn));
    assert_eq!(span, raw(&(vec![seen], &files)));
    let whole = lab.output(None, READ_ROOM, &room_args(room));
    let page: RoomPageWithFiles = decode(&whole);
    let RoomPageWithSources {
        page,
        word_sources,
        exchanges,
    } = &page.page;
    assert_eq!(whole, raw(&(page, word_sources, exchanges, &files)));

    // A note in another turn changes nothing of this one. In its own it stands behind everything a reader of before
    // knows, and its turn stands among no files.
    let note = write(&mut lab, TITLE);
    let noted = said(&mut lab, None, json!([part(note)])).turn;
    assert_eq!(lab.output(None, READ_TURN, &read), own);
    let whole = lab.output(None, READ_TURN, &turn_args(room, noted));
    let old: forms_talk::TurnRead = decode(&whole);
    assert_eq!(old.turn.unwrap().turn, noted);
    let given = given(&mut lab, None, noted);
    let none = Vec::<Id>::new();
    let of_turn = TurnRead {
        turn: given.turn.turn.clone(),
        exchange: None,
    };
    let no_relay = None::<RelayEvidence>;
    let notes = vec![(noted, &given.notes)];
    assert_eq!(whole, raw(&(of_turn, no_relay, &none, &none, notes)));
    let text = json!(given.turn);
    assert!(text.get("turn_files").is_none(), "{text}");
    assert_eq!(
        text["turn_notes"],
        json!([{"turn": noted, "parts": given.notes}])
    );
}

#[test]
fn a_page_keeps_its_notes_beside_views_comments_files_and_summaries() {
    let (mut lab, picture) = with_picture();
    let room = lab.room.id;
    let note = write(&mut lab, TITLE);
    let view = json!({
        "pack": "studio", "component": "score", "version": 1,
        "blocks": [{"start": 0, "end": 5, "data": "staff"}],
    });
    let mut turns = vec![lab.say(None, "first").turn];
    let score = json!([{"text": "Score", "view": view}]);
    let viewed = said(&mut lab, None, score);
    turns.push(viewed.turn);
    let pair = json!([{"text": "See"}, part(note), {"text": "and"}, part(note)]);
    turns.push(said(&mut lab, None, pair).turn);
    turns.push(said(&mut lab, None, json!([part(note), {"file": picture}])).turn);
    let held = lab.read_turn(None, viewed.turn).turn_files;
    let held = &held[0].views[0];
    let mut comment = post(&lab, json!([{"text": "A comment"}, part(note)]));
    comment.comment = Some(ViewAnchor {
        turn: viewed.turn,
        part: held.part,
        block: held.blocks[0],
        revision: held.row.revision,
        quote: quote_of(viewed.messages[0], 0, 5),
    });
    turns.push(lab.post_with(None, TURN_POST, &comment).turn);
    // A note beside a view in one turn, and the last turn holds neither.
    let both = json!([part(note), {"text": "Score", "view": view}]);
    turns.push(said(&mut lab, None, both).turn);
    turns.push(lab.say(None, "last").turn);
    lab.reply(None, turns[0], turns[0], "in the thread");

    for roots_only in [false, true] {
        let ask: ReadRoomInput = of_json(json!({"room": room, "roots_only": roots_only}));
        let answer = lab.output(None, READ_ROOM, &ask);
        let page: RoomPageWithFiles = read_as(&mut Vec::new(), answer);
        assert_eq!(page.thread_summaries.is_empty(), !roots_only);
        let mut expected = Vec::new();
        for &turn in &turns {
            expected.extend(lab.read_turn(None, turn).turn_files);
        }
        let of = expected.iter().map(|held| held.turn).collect::<Vec<_>>();
        assert_eq!(of, turns[1..6]);
        let notes: Vec<_> = expected.iter().map(|held| held.notes.len()).collect();
        assert_eq!(notes, [0, 2, 1, 1, 1]);
        assert_eq!(page.turn_files, expected);
        let text = json!(page);
        assert_eq!(text["turn_notes"].as_array().unwrap().len(), 4);
        assert_eq!(text["turn_files"].as_array().unwrap().len(), 4);
    }
}

#[test]
fn the_host_reads_a_post_and_writes_every_answer_by_its_forms() {
    let (mut lab, picture) = with_picture();
    let room = lab.room.id;
    let root = lab.say(None, "root").turn;
    let (here, mut forms) = (lab.room.place, lab.vault.host().forms().clone());
    pack_talk::forms(&mut forms);
    let (note, pin) = write_at(&mut lab, here, None, TITLE, None);
    let posted = json!({
        "placing": lab.to(&[]), "end": "Complete",
        "parts": [
            {"file": picture},
            {"note": {"note": note, "pin": pin.pin(), "title": "a page's own", "kind": "diary"}},
            {"text": "Look."},
        ],
    });
    let args = forms.args(&TURN_POST, &posted.to_string(), None).unwrap();
    let args = args.unwrap_or_else(|why| panic!("{why:?}"));
    let read: PostInput = decode(&args);
    let placed = PlacedNote {
        after: 0,
        slot: 1,
        note,
        pin: Some(pin.clone()),
    };
    assert_eq!(read.notes, [placed]);
    for hint in ["a page's own", "diary"] {
        assert!(!args.windows(hint.len()).any(|part| part == hint.as_bytes()));
    }
    let mut read = read;
    read.post.placing.thread = Some(root);
    let turn = lab.post_with(None, TURN_POST, &read).turn;

    let [seen] = &given(&mut lab, None, turn).notes[..] else {
        panic!("one note")
    };
    let facts = json!({"note": note, "pin": pin, "title": TITLE, "kind": KIND});
    assert_eq!(json!(seen.state), json!({"Shown": facts}));
    let answers = [
        (
            READ_TURN,
            lab.output(None, READ_TURN, &turn_args(room, turn)),
        ),
        (READ_ROOM, lab.output(None, READ_ROOM, &room_args(room))),
        (
            READ_THREAD,
            lab.output(None, READ_THREAD, &thread_args(room, root)),
        ),
        (
            READ_REPLIES,
            lab.output(None, READ_REPLIES, &replies_args(room, root)),
        ),
        (
            READ_SPAN,
            lab.output(None, READ_SPAN, &span_args(room, root, turn)),
        ),
    ];
    for (verb, bytes) in answers {
        let text = forms.output(&verb, &bytes);
        let text = text.unwrap_or_else(|| panic!("{verb} has a form"));
        let expected = json!([{"turn": turn, "parts": [seen]}]);
        assert_eq!(text["turn_notes"], expected, "{verb}");
        assert_eq!(text["turn_files"][0]["turn"], json!(turn), "{verb}");
    }
    let schema = forms.schema(&names::POST_ARGS).unwrap().to_string();
    assert!(schema.contains(r#""note""#), "{schema}");
}

#[test]
fn a_vault_says_that_its_posts_take_notes_to_whoever_reads_a_room() {
    let decl = pack_talk::declaration();
    let verb = decl.verbs.iter().find(|verb| verb.name == PARTS_NOTE);
    assert_eq!(verb.expect("it is declared").power, powers::READ);
    assert!(
        decl.verb_marks
            .contains(&(PARTS_NOTE, VerbMark::ReadBeside))
    );

    let mut lab = Lab::open();
    let (bo, di) = (lab.person("Bo"), lab.agent("Di", &[powers::READ]));
    for who in [None, Some(bo.key), Some(di.key)] {
        let answer: PartsNoteSupported = lab.done(who, PARTS_NOTE, &());
        assert!(answer.supported);
    }
    let none = lab.agent("Ed", &[]);
    refused(lab.call(Some(none.key), PARTS_NOTE, &()));
}

#[test]
fn notes_files_and_texts_are_read_in_the_order_they_were_posted_in() {
    let (mut lab, picture) = with_picture();
    let [a, b] = ["A", "B"].map(|title| write(&mut lab, title));
    let file = json!({"file": picture});
    let words = |text: &str| json!({"text": text});
    let root = lab.say(None, "root").turn;
    let cases: [(Value, &[&str]); 6] = [
        (json!([part(a)]), &["A", ""]),
        (json!([file, part(a), file]), &[PICTURE, "A", PICTURE, ""]),
        (
            json!([
                words("One."),
                part(a),
                file,
                part(b),
                words("Two."),
                part(a)
            ]),
            &["One.", "A", PICTURE, "B", "Two.", "A"],
        ),
        (
            json!([part(b), part(a), words("One."), file, part(b), file]),
            &["B", "A", "One.", PICTURE, "B", PICTURE],
        ),
        // A text of no words makes no message: what stands on both sides of it stands before the same one.
        (
            json!([part(a), words(""), file, part(b), words("One.")]),
            &["A", PICTURE, "B", "One."],
        ),
        (
            json!([
                file,
                words(""),
                part(a),
                words(""),
                file,
                part(b),
                words("One.")
            ]),
            &[PICTURE, "A", PICTURE, "B", "One."],
        ),
    ];
    for (parts, expected) in cases {
        let mut post = post(&lab, parts.clone());
        assert_eq!(of_json::<PostInput>(json!(post)), post, "{parts}");
        assert_eq!(decode::<PostInput>(&raw(&post)), post, "{parts}");
        post.post.placing = reply_to(lab.room.id, root, root);
        let posted: Posted = lab.done(None, TURN_POST, &post);
        laid_out(&mut lab, None, posted.turn, expected);
    }

    // A text cut into several messages: the note stands after the last of them.
    lab.set(keys::MESSAGE_SPLIT_AT, json!(8));
    let long = "one two three four five";
    let parts = json!([words(long), part(a), file, words("end")]);
    let posted = said(&mut lab, None, parts);
    assert!(posted.messages.len() > 3, "{posted:?}");
    let given = given(&mut lab, None, posted.turn);
    let shown = given.laid_out();
    let (texts, rest) = shown.split_at(posted.messages.len() - 1);
    assert_eq!(rest, ["A", PICTURE, "end"]);
    let whole = texts.concat();
    assert!(
        whole.starts_with("one") && whole.ends_with("five"),
        "{texts:?}"
    );
}

#[test]
fn a_post_that_goes_on_with_a_turn_goes_on_with_its_notes() {
    let (mut lab, picture) = with_picture();
    let notes = ["A", "B", "C", "D"].map(|title| write(&mut lab, title));
    let [a, b, c, d] = notes.map(part);
    let root = lab.say(None, "root").turn;
    let file = json!({"file": picture});
    let mut begun = post(&lab, json!([{"text": "One."}, a, file]));
    begun.post.end = End::Incomplete;
    begun.post.placing.thread = Some(root);
    let Posted { turn, .. } = lab.post_with(None, TURN_POST, &begun);
    let steps = [
        (json!([b, {"text": "Two."}, c]), End::Incomplete),
        (json!([file, d]), End::Complete),
    ];
    for (parts, end) in steps {
        let mut more = post(&lab, parts);
        more.post.placing = continuing(reply_to(lab.room.id, root, turn), turn);
        more.post.end = end;
        let _: Posted = lab.done(None, TURN_POST, &more);
    }
    let whole = ["One.", "A", PICTURE, "B", "Two.", "C", PICTURE, "D", ""];
    laid_out(&mut lab, None, turn, &whole);
    let rows = note_rows(&mut lab);
    assert_eq!(rows.iter().map(|row| row.note).collect::<Vec<_>>(), notes);
    let places = rows.iter().map(|row| (row.index, row.order, row.slot));
    assert_eq!(
        places.collect::<Vec<_>>(),
        [(0, 1, 0), (1, 1, 2), (2, 2, 0), (3, 2, 2)]
    );

    // A file taken out leaves no hole among the places given.
    let first = lab.read_turn(None, turn).turn_files[0].parts[0].part;
    let (room, part) = (lab.room.id, first);
    let _: FileNamed = lab.done(None, TURN_FILE_TAKE_OUT, &FileNamed { room, turn, part });
    let whole = ["One.", "A", "B", "Two.", "C", PICTURE, "D", ""];
    laid_out(&mut lab, None, turn, &whole);
}

#[test]
fn a_page_of_more_notes_than_one_look_takes_gives_each_turn_its_own() {
    let mut lab = Lab::open();
    let [a, b] = ["A", "B"].map(|title| write(&mut lab, title));
    let mut turns = Vec::new();
    // 72 rows: past the 64 that one look over the room serves.
    for turn in 0..12 {
        let parts: Vec<_> = (0..6).map(|at| part([a, b][(at + turn) % 2])).collect();
        turns.push(said(&mut lab, None, json!(parts)).turn);
    }
    assert_eq!(lab.rows(&kinds::TURN_NOTE).len(), 72);
    for (limit, rows) in [(None, 12), (Some(BodyLimit(0)), 12), (None, 3)] {
        let ask = ReadRoomArgs {
            limit,
            rows: Some(rows),
            ..room_args(lab.room.id)
        };
        let page: RoomPageWithFiles = lab.done(None, READ_ROOM, &ask);
        assert_eq!(page.turn_files.len(), rows as usize);
        for held in page.turn_files {
            let at = turns.iter().position(|turn| *turn == held.turn).unwrap();
            let titles = held.notes.iter().map(|note| match &note.state {
                NotePartState::Shown(facts) => facts.title.as_str(),
                other => panic!("shown: {other:?}"),
            });
            let titles: String = titles.collect();
            assert_eq!(titles, ["ABABAB", "BABABA"][at % 2]);
        }
    }
}

#[test]
fn a_note_with_nothing_said_is_the_owners_word() {
    let mut lab = Lab::open();
    let (lead, bo) = (lab.lead("Di"), lab.person("Bo"));
    let note = write(&mut lab, TITLE);
    let owners = said(&mut lab, None, json!([part(note)])).turn;
    let bos = said(&mut lab, Some(bo.key), json!([part(note)])).turn;
    let args = room_args(lab.room.id);
    let page: RoomPageWithFiles = lab.done(Some(lead.key), READ_ROOM, &args);
    let sources: Vec<_> = page.page.word_sources.iter().map(|of| of.turn).collect();
    assert!(sources.contains(&owners) && !sources.contains(&bos));
}

#[test]
fn a_part_is_one_thing_alone_and_stands_where_the_post_says() {
    let (mut lab, picture) = with_picture();
    let note = write(&mut lab, TITLE);
    let placing = lab.to(&[]);
    let read = |parts: Value| {
        let post = json!({"placing": placing, "parts": parts, "end": "Complete"});
        serde_json::from_value::<PostInput>(post)
    };
    assert!(read(json!([part(note)])).is_ok());
    let quote = json!({"message": note, "start": 0, "end": 1});
    let view = json!({"pack": "studio", "component": "score", "version": 1, "blocks": []});
    for (field, value) in [
        ("text", json!("words")),
        ("file", json!(picture)),
        ("quote", quote),
        ("view", view),
        ("elsewhere", json!(true)),
    ] {
        let mut mixed = part(note);
        mixed[field] = value;
        assert!(read(json!([mixed])).is_err(), "{field}");
    }
    for bad in [json!({}), json!({"note": null}), json!({"note": {}})] {
        assert!(read(json!([bad])).is_err(), "{bad}");
    }

    // In the bytes: what stands past the texts, out of their order, or in a place nothing leads up to.
    let valid = read(json!([{"text": "One."}, {"file": picture}, part(note), part(note)]));
    let valid = valid.unwrap();
    assert_eq!(decode::<PostInput>(&raw(&valid)), valid);
    let places = |places: [(u32, u32); 2]| {
        let mut post = valid.clone();
        for (note, (after, slot)) in post.notes.iter_mut().zip(places) {
            (note.after, note.slot) = (after, slot);
        }
        post
    };
    assert_eq!(places([(1, 1), (1, 2)]), valid);
    for good in [[(1, 0), (1, 1)], [(1, 0), (1, 2)], [(0, 0), (1, 0)]] {
        assert!(postcard::from_bytes::<PostInput>(&raw(&places(good))).is_ok());
    }
    for bad in [
        [(1, 1), (2, 0)],
        [(1, 0), (0, 0)],
        [(1, 2), (1, 1)],
        [(1, 1), (1, 1)],
        [(1, 1), (1, 3)],
        [(0, 1), (1, 0)],
        [(u32::MAX, 0), (u32::MAX, 1)],
    ] {
        let post = places(bad);
        assert!(serde_json::to_value(&post).is_err(), "{bad:?}");
        not_posted(&mut lab, None, &post, words::INPUT_UNREADABLE);
    }
    let mut cut = raw(&valid);
    cut.pop();
    assert!(postcard::from_bytes::<PostInput>(&cut).is_err());
}

#[test]
fn a_post_of_notes_is_held_to_the_ceiling_of_parts_and_presses_no_choice() {
    let (mut lab, picture) = with_picture();
    let note = write(&mut lab, TITLE);
    lab.set(keys::TURN_PARTS_MAX, json!(3));
    let most = json!([{"text": "One."}, {"file": picture}, part(note)]);
    said(&mut lab, None, most);
    let over = post(
        &lab,
        json!([{"text": "One."}, {"file": picture}, part(note), part(note)]),
    );
    not_posted(&mut lab, None, &over, words::TOO_MANY);

    let revision = ViewRevision {
        semantic: id("words"),
        presentation: id("look"),
    };
    let mut pressed = post(&lab, json!([part(note)]));
    pressed.choice = Some(ChoiceSelection {
        turn: id("card"),
        revision,
        option: "blue".into(),
        intent: ChoiceIntent::Press,
    });
    not_posted(&mut lab, None, &pressed, words::LINK_REFUSED);

    // One note that may not be carried keeps the whole post out, its words, its file and its other note with it.
    let mixed = json!([{"text": "One."}, part(note), part(id("no such note"))]);
    let mixed = post(&lab, mixed);
    not_posted(&mut lab, None, &mixed, words::NOTE_REFUSED);
}

#[test]
fn a_post_carries_only_a_live_note_shared_at_the_rooms_own_place_and_says_no_more_of_any_other() {
    let mut lab = Lab::open();
    let home = lab.room.place;
    let child = inside(home, "weir");
    let sibling = inside(home, "mill");
    let room = lab.make_room(child);
    lab.enter(room);
    let bo = lab.person("Bo");
    let root = lab.say(None, "root").turn;
    let private = inside(child, "private");
    lab.private_thread(inside(home, "aside"), [bo]);
    let (shared, pin) = write_at(&mut lab, child, None, TITLE, None);
    let (other, foreign) = write_at(&mut lab, child, None, "Another", None);
    let (held, _) = write_at(&mut lab, child, None, "Held", Some(Level::WriterOnly));
    let (archived, _) = write_at(&mut lab, child, None, "Archived", None);
    let named = NoteNamed { note: archived };
    let _: NoteState = lab.done(None, pack_notes::verbs::ARCHIVE, &named);
    let erased = write(&mut lab, "Gone");
    lab.vault.erase(&key(erased), child);
    let elsewhere = [
        home,
        sibling,
        inside(home, "aside"),
        world("studio"),
        private,
    ]
    .map(|at| write_at(&mut lab, at, None, "Elsewhere", None).0);
    let rows = lab.rows(&TABLE_ENTITY);
    assert_eq!(rows[&key(shared)].kind, NOTE);
    assert_eq!(rows[&key(held)].kind, PRIVATE_NOTE);

    let at = |note: Id, pin: Value| json!({"note": {"note": note, "pin": pin}});
    let mut refused_parts: Vec<Value> = elsewhere.into_iter().map(part).collect();
    refused_parts.extend([
        part(held),
        part(archived),
        part(erased),
        part(id("no such note")),
        // A row that is no note: a person.
        part(bo.person.0),
        part(root),
        at(shared, json!(foreign)),
        at(shared, json!(id("no such version"))),
        at(shared, json!({"heads": []})),
    ]);
    let mut said_of = BTreeSet::new();
    for who in [None, Some(bo.key)] {
        for refused in &refused_parts {
            let post = post(&lab, json!([{"text": "See"}, refused]));
            said_of.insert(not_posted(&mut lab, who, &post, words::NOTE_REFUSED));
        }
    }
    assert_eq!(said_of.len(), 1, "one refusal for all: {said_of:?}");

    for good in [part(shared), part(other), at(shared, json!(pin))] {
        for who in [None, Some(bo.key)] {
            said(&mut lab, who, json!([{"text": "See"}, good]));
        }
    }

    // Whoever may not post is told that and nothing of the note; who may post and not read notes, that it is refused.
    let guest = lab.vault.let_in("Guest", None);
    let words_of = |lab: &mut Lab, parts| {
        let post = post(lab, parts);
        refused(lab.call(Some(guest.key), TURN_POST, &post)).to_string()
    };
    let plain = words_of(&mut lab, json!([{"text": "See"}]));
    for note in [shared, held, id("no such note")] {
        assert_eq!(
            words_of(&mut lab, json!([{"text": "See"}, part(note)])),
            plain
        );
    }
    let di = lab.agent("Di", &[powers::READ, powers::POST]);
    lab.say(Some(di.key), "it may post");
    let post = post(&lab, json!([part(shared)]));
    not_posted(&mut lab, Some(di.key), &post, words::NOTE_REFUSED);
}

#[test]
fn a_turn_with_a_note_stands_where_a_turn_without_does_and_at_the_band_of_one_with_a_file() {
    // Each of the three in a vault of its own, so that each is the first turn of its room.
    let stands = |by_bo: bool, carries: Option<&str>| {
        let (mut lab, picture) = with_picture();
        let bo = lab.person("Bo");
        let who = by_bo.then_some(bo.key);
        let owner = lab.vault.owner_person().0;
        let mut parts = vec![json!({"text": "See"})];
        parts.extend(carries.map(|what| match what {
            "note" => part(write(&mut lab, TITLE)),
            _ => json!({"file": picture}),
        }));
        let stated = [None, None, Some(level::UNSTAMPED), Some(level::RESTRICTED)];
        let bands = stated.map(|stated| {
            let mut post = post(&lab, json!(parts));
            post.post.level = stated;
            let turn = lab.post_with(who, TURN_POST, &post).turn;
            let rows = lab.rows(&kinds::TURN);
            let row = &rows[&turn_row_key(lab.room.id, turn)];
            assert_eq!(row.place, lab.room.place);
            assert_eq!(row.stamp.who, who.map_or(owner, |_| bo.person.0));
            assert!(row.readers.is_none());
            row.read_in_form::<TurnBody>().unwrap().level
        });
        let notes = lab.rows(&kinds::TURN_NOTE);
        assert_eq!(notes.len(), if carries == Some("note") { 4 } else { 0 });
        for row in notes.into_values() {
            assert_eq!(row.place, lab.room.place);
            assert!(row.readers.is_none());
            for word in [TITLE, KIND] {
                let word = word.as_bytes();
                assert!(!row.body.windows(word.len()).any(|part| part == word));
            }
        }
        bands
    };
    for by_bo in [false, true] {
        let [plain, file, noted] =
            [None, Some("file"), Some("note")].map(|carries| stands(by_bo, carries));
        // The row of a file's version and the answer of the notes pack bear no band, and the Gate takes no turn below
        // what its act read. A later post has read its room, whatever it carries: there a note moves nothing, nor does
        // it where the author states that band or a stricter one.
        assert_eq!(noted, file);
        assert_eq!((plain[0], noted[0]), (level::PRIVATE, level::UNSTAMPED));
        assert_eq!(noted[1..], plain[1..]);
        let later = [level::UNSTAMPED, level::UNSTAMPED, level::RESTRICTED];
        assert_eq!(plain[1..], later);
    }
}

/// A turn in a thread of a note of `TITLE` at its version, whose text was edited since.
fn carried() -> (Lab, Id, Version, Id) {
    let mut lab = Lab::open();
    let here = lab.room.place;
    let (note, pin) = write_at(&mut lab, here, None, TITLE, None);
    let text = "its next words".into();
    let _: Edited = lab.done(None, pack_notes::verbs::EDIT, &EditArgs { note, text });
    let root = lab.say(None, "root").turn;
    let parts = json!([{"text": "See"}, {"note": {"note": note, "pin": pin}}]);
    let mut post = post(&lab, parts);
    post.post.placing.thread = Some(root);
    let turn = lab.post_with(None, TURN_POST, &post).turn;
    (lab, note, pin, turn)
}

/// The turn as one who is not given the note reads it: in no byte of any read does anything name it.
#[track_caller]
fn opaque(lab: &mut Lab, who: Who, turn: Id, [note, pin]: [Id; 2], state: NotePartState) {
    let given = given(lab, who, turn);
    assert_eq!(given.notes.len(), 1);
    assert_eq!(given.notes[0].state, state);
    let said = json!(given.notes[0].state);
    assert!(
        said == json!("Withheld") || said == json!("Erased"),
        "{said}"
    );
    assert_eq!(given.named(note, &Version::of([OpId(pin)])), [0; 6]);
}

#[test]
fn each_reader_is_given_the_note_as_it_stands_or_nothing_that_names_it() {
    let (mut lab, note, pin, turn) = carried();
    let (here, bo) = (lab.room.place, lab.person("Bo"));
    let ids = [note, pin.pin().unwrap().0];
    let di = lab.agent("Di", &[powers::READ]);
    let holder = Holder::person(di.person);
    opaque(&mut lab, Some(di.key), turn, ids, NotePartState::Withheld);
    let view = [pack_notes::verbs::BRIEF_VIEW];
    let grant = lab.vault.grant(holder, None, &view, Reach::At(here));
    for who in [None, Some(bo.key), Some(di.key)] {
        let given = given(&mut lab, who, turn);
        assert_eq!(given.laid_out(), ["See", TITLE]);
        // The look over the bytes finds each name while the note is shown, so its silence below says something.
        assert!(given.named(note, &pin).iter().all(|found| *found > 0));
    }
    lab.vault.take_back(grant);
    opaque(&mut lab, Some(di.key), turn, ids, NotePartState::Withheld);
    laid_out(&mut lab, Some(bo.key), turn, &["See", TITLE]);

    // An archived note is given to nobody, and one brought back is.
    let named = NoteNamed { note };
    let _: NoteState = lab.done(None, pack_notes::verbs::ARCHIVE, &named);
    for who in [None, Some(bo.key)] {
        opaque(&mut lab, who, turn, ids, NotePartState::Withheld);
    }
    let _: NoteState = lab.done(None, pack_notes::verbs::RESTORE, &named);
    laid_out(&mut lab, Some(bo.key), turn, &["See", TITLE]);

    // A kind that turns to its writer alone takes the note from every other reader of a turn that stood before.
    lab.set(pack_notes::keys::KIND_LEVEL, json!("writer_only"));
    opaque(&mut lab, Some(bo.key), turn, ids, NotePartState::Withheld);
    laid_out(&mut lab, None, turn, &["See", TITLE]);
    lab.set(pack_notes::keys::KIND_LEVEL, json!("shared"));
    laid_out(&mut lab, Some(bo.key), turn, &["See", TITLE]);
}

#[test]
fn a_title_is_read_from_the_note_at_each_read() {
    use core_gate::core_body::part_a::memory::{REDACT, Redaction};
    let (mut lab, note, pin, turn) = carried();
    let bo = lab.person("Bo");
    laid_out(&mut lab, Some(bo.key), turn, &["See", TITLE]);
    // No verb of the notes pack renames a note; the core's redaction puts other words in the title's place.
    let change = Redaction {
        key: key(note),
        text: "Another title".into(),
    };
    lab.owner_placed(REDACT, lab.room.place, &change);
    for who in [None, Some(bo.key)] {
        let given = given(&mut lab, who, turn);
        assert_eq!(given.laid_out(), ["See", "Another title"]);
        assert_eq!(given.named(note, &pin)[4], 0);
    }
}

#[test]
fn an_erased_note_leaves_its_turn_and_an_erased_turn_leaves_its_note() {
    let (mut lab, note, pin, turn) = carried();
    let (here, bo) = (lab.room.place, lab.person("Bo"));
    let ids = [note, pin.pin().unwrap().0];
    let root = lab.head().unwrap();
    // Of another kind: the look for the first note's kind is over the whole page.
    let kept = lab.note(None, "Kept", &[], "its words");
    let other = said(&mut lab, None, json!([part(kept), part(note)])).turn;
    lab.vault.erase(&key(note), here);
    for who in [None, Some(bo.key)] {
        opaque(&mut lab, who, turn, ids, NotePartState::Erased);
        laid_out(&mut lab, who, turn, &["See", ERASED]);
        laid_out(&mut lab, who, other, &["Kept", ERASED, ""]);
    }

    let rows = lab.rows(&kinds::TURN_NOTE).len();
    assert_eq!(rows, 3);
    lab.erase_turn(other);
    assert_eq!(lab.rows(&kinds::TURN_NOTE).len(), 1);
    assert!(lab.rows(&TABLE_ENTITY).contains_key(&key(kept)));
    laid_out(&mut lab, None, turn, &["See", ERASED]);
    lab.erase_turn(turn);
    assert!(lab.rows(&kinds::TURN_NOTE).is_empty());
    // The room's head went with the erase of `other`: it is moved back before a post goes on from it.
    let moved = head_move_args(lab.room.id, None, root);
    let _: HeadMoved = lab.done(None, HEAD_MOVE, &moved);
    let mut post = post(&lab, json!([part(kept)]));
    post.post.placing.head = Some(root);
    let again = lab.post_with(None, TURN_POST, &post).turn;
    laid_out(&mut lab, None, again, &["Kept", ""]);
}

/// An edit of the note's text, written from a record that no member is given: the note's row
/// stays everybody's, and its text whole is no longer `Bo`'s.
fn an_edit_kept_from_the_members(lab: &mut Lab, note: Id) {
    use core_gate::core_body::part_a::memory::{
        DocumentEditForm, EDIT_DOCUMENT, PUT_RECORD, PutRecordInput,
    };
    use core_pack_api::rows::memory::{EntityId, Source};
    let here = lab.room.place;
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: "amaranth".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::SEALED,
        written_from: vec![],
        origin: b"talk/kept-source".to_vec(),
        occurred: None,
    };
    let source: RowKey = lab.vault.owner_at(PUT_RECORD, &put, here);
    let edit = DocumentEditForm::replace(
        EntityId(note),
        "amaranth".into(),
        None,
        Source::UserStated,
        vec![source],
    );
    lab.owner_placed(EDIT_DOCUMENT, here, &edit);
}

#[test]
fn a_note_named_at_no_version_is_shown_only_to_who_is_given_its_text_whole() {
    let mut lab = Lab::open();
    let (here, bo) = (lab.room.place, lab.person("Bo"));
    let (note, pin) = write_at(&mut lab, here, None, TITLE, None);
    let root = lab.say(None, "root").turn;
    // One turn names no version and one the note's first: each is in a thread, so all five reads give it.
    let turns = [part(note), json!({"note": {"note": note, "pin": pin}})].map(|named| {
        let mut post = post(&lab, json!([{"text": "See"}, named]));
        post.post.placing.thread = Some(root);
        lab.post_with(Some(bo.key), TURN_POST, &post).turn
    });
    for turn in turns {
        laid_out(&mut lab, Some(bo.key), turn, &["See", TITLE]);
    }
    an_edit_kept_from_the_members(&mut lab, note);
    let ids = [note, pin.pin().unwrap().0];
    for turn in turns {
        opaque(&mut lab, Some(bo.key), turn, ids, NotePartState::Withheld);
    }
    // The note itself stands, and its Owner is shown it: what is kept from the member is the edit alone.
    let asked = pack_notes::forms::AttachmentArgs { note, pin: None };
    let shown: pack_notes::forms::NoteAttachmentView =
        lab.done(None, pack_notes::verbs::ATTACHMENT_VIEW, &asked);
    assert_eq!(shown.title, TITLE);
    for named in [part(note), json!({"note": {"note": note, "pin": pin}})] {
        let post = post(&lab, json!([{"text": "See"}, named]));
        not_posted(&mut lab, Some(bo.key), &post, words::NOTE_REFUSED);
    }
}
