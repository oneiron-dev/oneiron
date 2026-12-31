//! A file part of a turn. The turn names a kept file by its pin and holds none of its bytes; who reads the file is
//! decided by the place it is kept at; and an erase of the file leaves a part that says a file was here.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_a::memory::DELETE;
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_pack_api::carry::RunCut;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::setting::{SettingPlace, Value as Setting};
use core_pack_api::rows::store::BlobHash;
use laboratory::*;
use pack_artifacts::forms::{BytesRead, FileVersion, ReadAsked, Upload, Uploaded, VersionAsked};
use pack_artifacts::{file_key, version_key};
use pack_talk::forms::*;
use pack_talk::kept_forms::turn_row_key;
use pack_talk::turn_files::*;
use pack_talk::{keys, kinds, powers, verbs, words};
use proofs_host::running_pack::{Runs, START};
use serde_json::{Value, json};

const NAME: &str = "heron.png";
/// No picture at all: the Engine opens no file, so nothing here is ever told so.
const PICTURE: &[u8] = b"the heron at the weir";

/// The laboratory of talk in a vault that keeps files.
fn lab() -> Lab {
    let files = pack_artifacts::declaration();
    let files = Build::default().with_pack(files, pack_artifacts::body());
    Lab::with(pack_talk::declaration(), files)
}

/// The same laboratory with the pack whose run calls talk for the agent who started it.
fn lab_with_runs() -> (Lab, Runs) {
    let runs = Runs::of(pack_talk::PACK);
    let files = pack_artifacts::declaration();
    let more = Build::default()
        .with_pack(files, pack_artifacts::body())
        .with_pack(runs.declaration(), runs.clone());
    (Lab::with(pack_talk::declaration(), more), runs)
}

/// An agent of the room who may start a run, and who is a member at `place` too.
fn runner(lab: &mut Lab, place: Place) -> LetIn {
    let agent = lab.lead("Di");
    lab.allow(agent, &[START]);
    let holder = Holder::person(agent.person);
    let reach = Reach::At(place);
    lab.vault.give(holder, Some(roles::MEMBER), &[], reach);
    agent
}

/// What the turn's one file part says in a run of `agent` whose view is narrowed to `places`.
fn in_a_run(lab: &mut Lab, runs: &Runs, agent: LetIn, places: &[Place], turn: Id) -> FileState {
    let cut = RunCut {
        places: Some(places.iter().copied().collect()),
        ..RunCut::default()
    };
    let Room { id: room, place } = lab.room;
    let (vault, ask) = (&mut lab.vault, ReadTurnArgs { room, turn });
    let read: RelayTurnRead = runs.answer(vault, &agent.key, &cut, verbs::READ_TURN, &ask, place);
    let [part] = &read.turn_files[0].parts[..] else {
        panic!("one part: {read:?}")
    };
    part.file.clone()
}

fn pin(kept: Uploaded) -> FilePart {
    FilePart {
        file: kept.file,
        version: kept.version,
        hash: kept.hash,
        bytes: kept.bytes,
        width: None,
        height: None,
        length_ms: None,
    }
}

/// Keeps `bytes` at `at`: a new file, or the next version of one.
fn keep(lab: &mut Lab, at: Place, who: Who, file: Option<Id>, bytes: &[u8]) -> FilePart {
    let upload = Upload {
        file,
        name: NAME.into(),
        media_type: "image/png".into(),
        bytes: bytes.to_vec(),
        fork_from: None,
        made_from: None,
    };
    let verb = pack_artifacts::verbs::UPLOAD;
    let kept = lab.call_at(at, who, verb.clone(), &upload);
    pin(decode(&done(kept, &verb).0))
}

/// A post of these parts after the room's head, as a program writes it.
fn post(lab: &mut Lab, parts: Value) -> PostInput {
    let placing = placing(lab.room.id, lab.page(None).head);
    of_json(json!({"placing": placing, "parts": parts, "end": "Complete"}))
}

fn said(lab: &mut Lab, who: Who, parts: Value) -> Posted {
    let post = post(lab, parts);
    lab.done(who, verbs::TURN_POST, &post)
}

/// The files of a turn as every read that gives it to `who` gives them: its own, the room's (whole, and as headers
/// alone), its thread's, and those that start at the turn it follows. All say the same.
fn files(lab: &mut Lab, who: Who, turn: Id) -> Vec<FilePartSeen> {
    let (room, after, rows) = (lab.room.id, None, None);
    let own = lab.read_turn(who, turn);
    let row = own.turn.expect("the turn is shown").row;
    let mut given = vec![own.turn_files];
    for limit in [None, Some(BodyLimit(0))] {
        let ask = ReadRoomInput {
            room,
            after,
            rows,
            order: None,
            limit,
            exchange: false,
            speech_only: false,
            roots_only: false,
        };
        let page: RoomPageWithFiles = lab.done(who, verbs::READ_ROOM, &ask);
        given.push(page.turn_files);
    }
    if let (Some(thread), Some(follows)) = (row.thread, row.follows) {
        let ask = ReadThreadArgs {
            room,
            thread,
            after: None,
            rows,
        };
        let page: ThreadPage = lab.done(who, verbs::READ_THREAD, &ask);
        given.push(page.turn_files);
        let ask = ReadRepliesArgs {
            room,
            turn: follows,
            after: None,
            rows,
        };
        let page: RepliesPage = lab.done(who, verbs::READ_REPLIES, &ask);
        given.push(page.turn_files);
        let ask = ReadSpanArgs {
            room,
            after: follows,
            through: turn,
            session: None,
            include_forks: false,
        };
        let span: SpanRead = lab.done(who, verbs::READ_SPAN, &ask);
        given.push(span.turn_files);
    }
    let of_turn = given.into_iter().map(|turns| {
        let of = turns.into_iter().find(|files| files.turn == turn);
        of.map(|files| files.parts).unwrap_or_default()
    });
    let given: Vec<Vec<FilePartSeen>> = of_turn.collect();
    assert!(given.iter().all(|parts| *parts == given[0]), "{given:#?}");
    given[0].clone()
}

/// A turn as it is shown to `who`, in its order: the words of each text, and each file by its name or by what is said
/// in its stead.
fn shown(lab: &mut Lab, who: Who, turn: Id) -> Vec<String> {
    let read = lab.read_turn(who, turn);
    let texts = read.turn.expect("the turn is shown").messages.into_iter();
    let texts = texts.map(|message| (message.row.order, 1, message.text.expect("a text")));
    let files = files(lab, who, turn).into_iter().map(|part| {
        let said = match part.file {
            FileState::Shown(facts) => facts.name,
            FileState::Withheld => "(withheld)".into(),
            FileState::Erased => "(erased)".into(),
        };
        (part.order, 0, said)
    });
    let mut parts: Vec<(u32, u8, String)> = files.chain(texts).collect();
    parts.sort_by_key(|(order, sort, _)| (*order, *sort));
    parts.into_iter().map(|(.., said)| said).collect()
}

/// A read of `len` bytes from `from` of the turn's first file part.
fn stretch(lab: &mut Lab, who: Who, turn: Id, from: u64, len: Option<u64>) -> ReadFileArgs {
    ReadFileArgs {
        room: lab.room.id,
        turn,
        part: files(lab, who, turn)[0].part,
        from,
        len,
    }
}

/// The bytes of the turn's first file part, whole.
fn bytes(lab: &mut Lab, who: Who, turn: Id) -> Vec<u8> {
    let whole = stretch(lab, who, turn, 0, None);
    let read: FileRead = lab.done(who, verbs::READ_TURN_FILE, &whole);
    read.bytes
}

/// No stretch of the turn's first file part is given to `who`.
fn gives_no_byte(lab: &mut Lab, who: Who, turn: Id) {
    for (from, len) in [(0, None), (0, Some(1)), (4, Some(4))] {
        let stretch = stretch(lab, who, turn, from, len);
        let refused = lab.refused(who, verbs::READ_TURN_FILE, &stretch);
        assert_eq!(refused, words::FILE_REFUSED, "from {from}, {len:?} bytes");
    }
}

#[test]
fn a_turn_of_text_picture_text_is_read_in_order_and_the_pictures_bytes_in_two_ranges_match_its_hash()
 {
    let mut lab = lab();
    let here = lab.room.place;
    let picture = keep(&mut lab, here, None, None, PICTURE);
    let root = lab.post(None, lab.to(&[]), "What is at the weir?").turn;
    // In a thread, so that every read of a room has the turn to give.
    let mut post = post(
        &mut lab,
        json!([{"text": "Before."}, {"file": picture}, {"text": "After."}]),
    );
    post.post.placing.thread = Some(root);
    let Posted { turn, .. } = lab.done(None, verbs::TURN_POST, &post);
    assert_eq!(shown(&mut lab, None, turn), ["Before.", NAME, "After."]);

    let mut read = |from, len| -> FileRead {
        let stretch = stretch(&mut lab, None, turn, from, len);
        lab.done(None, verbs::READ_TURN_FILE, &stretch)
    };
    let (first, rest) = (read(0, Some(9)), read(9, None));
    assert_eq!((first.bytes.len(), first.total), (9, picture.bytes));
    let whole = [first.bytes, rest.bytes].concat();
    assert_eq!(BlobHash::of(&whole), first.hash);
    assert_eq!(first.hash, picture.hash);
    // A stretch is cut at the end of the file, and none starts past it.
    assert_eq!(read(20, Some(9)).bytes, PICTURE[20..]);
    assert_eq!(read(21, None).bytes, b"");
    let past = stretch(&mut lab, None, turn, 22, None);
    let refused = lab.refused(None, verbs::READ_TURN_FILE, &past);
    assert_eq!(refused, words::FILE_REFUSED);
}

#[test]
fn a_new_file_posted_into_a_turn_is_kept_at_the_rooms_place_and_every_reader_of_the_room_reads_it()
{
    let mut lab = lab();
    let (here, bo, cy) = (lab.room.place, lab.person("Bo"), lab.person("Cy"));
    // In the room with no role at its place: what this one may do there is read the room.
    let di = lab.agent("Di", &[powers::READ]);
    let picture = keep(&mut lab, here, Some(bo.key), None, PICTURE);
    let kept = lab.rows(&core_pack_api::rows::memory::TABLE_ENTITY);
    assert_eq!(kept[&file_key(picture.file)].place, here);

    let posted = said(
        &mut lab,
        Some(bo.key),
        json!([{"text": "Look."}, {"file": picture}]),
    );
    for who in [None, Some(bo.key), Some(cy.key), Some(di.key)] {
        assert_eq!(shown(&mut lab, who, posted.turn), ["Look.", NAME]);
        assert_eq!(bytes(&mut lab, who, posted.turn), PICTURE);
    }
}

#[test]
fn a_part_of_a_file_at_another_place_is_withheld_from_a_reader_of_the_room_who_may_not_read_that_place_until_the_posters_copy()
 {
    let mut lab = lab();
    let (here, studio) = (lab.room.place, world("studio"));
    let (bo, cy) = (lab.person("Bo"), lab.person("Cy"));
    let holder = Holder::person(cy.person);
    let reach = Reach::At(studio);
    lab.vault.give(holder, Some(roles::MEMBER), &[], reach);

    let picture = keep(&mut lab, studio, None, None, PICTURE);
    let by_pin = said(
        &mut lab,
        None,
        json!([{"text": "Look."}, {"file": picture}]),
    )
    .turn;
    // Whoever may read the studio reads the part, and the post gave nobody else that read.
    for who in [None, Some(cy.key)] {
        assert_eq!(shown(&mut lab, who, by_pin), ["Look.", NAME]);
        assert_eq!(bytes(&mut lab, who, by_pin), PICTURE);
    }
    assert_eq!(
        shown(&mut lab, Some(bo.key), by_pin),
        ["Look.", "(withheld)"]
    );
    gives_no_byte(&mut lab, Some(bo.key), by_pin);

    // The poster's own act, and the one that lets the room read it: a new file at the room's place.
    let asked = VersionAsked {
        artifact: file_key(picture.file),
        version: picture.version,
    };
    let copy = pack_artifacts::verbs::COPY;
    let answer = lab.call_at(here, Some(bo.key), copy.clone(), &asked);
    assert_eq!(word(answer), pack_artifacts::words::NO_SUCH_ARTIFACT);
    let copied = lab.call_at(here, None, copy.clone(), &asked);
    let copied = pin(decode(&done(copied, &copy).0));
    assert_ne!(copied.file, picture.file);
    let copied = said(
        &mut lab,
        None,
        json!([{"text": "A copy."}, {"file": copied}]),
    )
    .turn;
    assert_eq!(shown(&mut lab, Some(bo.key), copied), ["A copy.", NAME]);
    assert_eq!(bytes(&mut lab, Some(bo.key), copied), PICTURE);
    // The part posted by its pin is what it was.
    assert_eq!(
        shown(&mut lab, Some(bo.key), by_pin),
        ["Look.", "(withheld)"]
    );
}

#[test]
fn a_part_states_width_height_and_length_kept_as_stated_and_read_without_the_bytes() {
    let mut lab = lab();
    let here = lab.room.place;
    let mut clip = keep(&mut lab, here, None, None, PICTURE);
    // As stated: the file is a line of text, and nothing opens it to say otherwise.
    (clip.width, clip.height, clip.length_ms) = (Some(1920), Some(0), Some(u64::MAX));
    let posted = said(&mut lab, None, json!([{"text": "A clip."}, {"file": clip}]));
    let parts = files(&mut lab, None, posted.turn);
    let [part] = &parts[..] else {
        panic!("one part: {parts:?}")
    };
    let facts = json!({
        "file": clip.file, "version": 1, "name": NAME, "media_type": "image/png",
        "bytes": PICTURE.len(), "hash": clip.hash,
        "width": 1920, "height": 0, "length_ms": u64::MAX,
    });
    assert_eq!(json!(part.file), json!({ "Shown": facts }));
}

#[test]
fn a_part_that_states_none_of_them_reads_as_before() {
    let mut lab = lab();
    let here = lab.room.place;
    let picture = keep(&mut lab, here, None, None, PICTURE);
    let pinned = json!({
        "file": picture.file, "version": 1, "hash": picture.hash, "bytes": picture.bytes,
    });
    let posted = said(&mut lab, None, json!([{"text": "Look."}, {"file": pinned}]));
    let parts = files(&mut lab, None, posted.turn);
    let facts = json!({
        "file": picture.file, "version": 1, "name": NAME, "media_type": "image/png",
        "bytes": PICTURE.len(), "hash": picture.hash,
    });
    assert_eq!(json!(parts[0].file), json!({ "Shown": facts }));
}

#[test]
fn a_width_height_or_length_that_is_not_a_plain_whole_number_is_refused_at_the_post() {
    let mut lab = lab();
    let here = lab.room.place;
    let picture = keep(&mut lab, here, None, None, PICTURE);
    let mut states = |field: &str, value: Value| {
        let mut file = json!(picture);
        file[field] = value;
        let head = lab.page(None).head;
        let post = json!({
            "placing": placing(lab.room.id, head), "end": "Complete",
            "parts": [{"text": "Look."}, {"file": file}],
        });
        serde_json::from_value::<PostInput>(post).map(|post| post.files[0].part)
    };
    for field in ["width", "height", "length_ms"] {
        assert!(states(field, json!(640)).is_ok());
        for value in [
            json!(640.5),
            json!(640.0),
            json!(-1),
            json!("640"),
            json!(true),
            json!([640]),
        ] {
            let refused = states(field, value.clone());
            assert!(refused.is_err(), "{field} {value}: {refused:?}");
        }
    }
    // In the bytes too: a number of more than 64 bits is no whole number of the form's, and nothing is written.
    let mut whole = post(&mut lab, json!([{"text": "Look."}, {"file": picture}]));
    whole.files[0].part.length_ms = Some(0);
    let mut bytes = raw(&whole);
    assert_eq!(bytes.pop(), Some(0));
    bytes.extend([0xff; 10]);
    let refused = lab.call_raw(here, None, verbs::TURN_POST, bytes);
    assert_eq!(word(refused), words::INPUT_UNREADABLE);
    assert!(lab.page(None).turns.is_empty());
}

#[test]
fn a_new_version_of_the_file_leaves_the_turn_showing_the_pinned_one() {
    let mut lab = lab();
    let here = lab.room.place;
    let first = keep(&mut lab, here, None, None, PICTURE);
    let posted = said(&mut lab, None, json!([{"text": "Look."}, {"file": first}]));
    let next = keep(&mut lab, here, None, Some(first.file), b"it flew off");
    assert_eq!((next.file, next.version), (first.file, 2));

    let parts = files(&mut lab, None, posted.turn);
    let FileState::Shown(facts) = &parts[0].file else {
        panic!("shown: {parts:?}")
    };
    assert_eq!((facts.version, facts.hash), (1, first.hash));
    assert_eq!(bytes(&mut lab, None, posted.turn), PICTURE);
}

#[test]
fn erased_bytes_leave_a_part_that_says_so_every_read_refused_and_the_text_standing() {
    let mut lab = lab();
    let (here, bo) = (lab.room.place, lab.person("Bo"));
    let studio = world("studio");
    // One version of the file, or the file whole; kept in the room, or at another place.
    let version = |part: FilePart| version_key(part.file, part.version);
    let whole = |part: FilePart| file_key(part.file);
    let erases: [(Place, &dyn Fn(FilePart) -> RowKey); 3] =
        [(here, &version), (here, &whole), (studio, &whole)];
    for (at, erased) in erases {
        let picture = keep(&mut lab, at, None, None, PICTURE);
        let parts = json!([{"text": "Before."}, {"file": picture}, {"text": "After."}]);
        let Posted { turn, .. } = said(&mut lab, None, parts);
        assert_eq!(shown(&mut lab, None, turn), ["Before.", NAME, "After."]);
        lab.vault.erase(&erased(picture), at);
        for who in [None, Some(bo.key)] {
            assert_eq!(
                shown(&mut lab, who, turn),
                ["Before.", "(erased)", "After."]
            );
            gives_no_byte(&mut lab, who, turn);
        }
    }
    // The turns still stand, and nothing of a file that went stands in them: the one place its name is left at is the
    // file that itself still stands, of which one version was erased.
    let holding = lab.vault.tables_holding(NAME.as_bytes());
    assert_eq!(holding, ["memory.entity (artifacts.file)"]);
}

#[test]
fn a_turn_of_text_parts_only_is_byte_for_byte_as_before() {
    let mut lab = lab();
    let (room, here) = (lab.room.id, lab.room.place);
    let root = lab.post(None, lab.to(&[]), "What is at the weir?").turn;
    let texts = json!([{"text": "A heron."}, {"text": "It is asleep."}]);
    // The post is the bytes that every caller of before writes, and its JSON the same.
    let mut post = post(&mut lab, texts);
    post.post.placing.thread = Some(root);
    assert_eq!(raw(&post), raw(&post.post));
    assert_eq!(json!(post), json!(post.post));
    let Posted { turn, .. } = lab.done(None, verbs::TURN_POST, &post);

    // Each read's answer is, to its last byte, the form it had before there were files.
    fn as_before<T: serde::Serialize + serde::de::DeserializeOwned>(bytes: &[u8]) {
        assert_eq!(raw(&decode::<T>(bytes)), bytes);
    }
    let read = ReadTurnArgs { room, turn };
    let mut given = |verb: Name, ask: Vec<u8>| {
        let answer = lab.call_raw(here, None, verb.clone(), ask);
        done(answer, &verb).0
    };
    let own = given(verbs::READ_TURN, raw(&read));
    as_before::<TurnRead>(&own);
    let ask: ReadRoomInput = of_json(json!({ "room": room }));
    as_before::<RoomPageWithSources>(&given(verbs::READ_ROOM, raw(&ask)));
    let ask: ReadThreadArgs = of_json(json!({"room": room, "thread": root}));
    type Thread = (Vec<TurnSeen>, Option<Id>, u64, Option<Moment>, bool);
    as_before::<Thread>(&given(verbs::READ_THREAD, raw(&ask)));
    let ask: ReadRepliesArgs = of_json(json!({"room": room, "turn": root}));
    type Replies = (Vec<TurnSeen>, Vec<QuoteStrip>, Option<Id>);
    as_before::<Replies>(&given(verbs::READ_REPLIES, raw(&ask)));
    let ask = json!({"room": room, "after": root, "through": turn, "include_forks": false});
    let ask: ReadSpanArgs = of_json(ask);
    as_before::<Vec<TurnSeen>>(&given(verbs::READ_SPAN, raw(&ask)));
    assert!(lab.rows(&kinds::TURN_FILE).is_empty());

    // A file in another turn of the room changes nothing of this one.
    let picture = keep(&mut lab, here, None, None, PICTURE);
    said(
        &mut lab,
        None,
        json!([{"text": "Look."}, {"file": picture}]),
    );
    let answer = lab.call(None, verbs::READ_TURN, &read);
    assert_eq!(done(answer, &verbs::READ_TURN).0, own);
}

#[test]
fn taking_the_part_out_ends_the_showing_and_leaves_the_file() {
    let mut lab = lab();
    let (here, bo, cy) = (lab.room.place, lab.person("Bo"), lab.person("Cy"));
    let picture = keep(&mut lab, here, Some(bo.key), None, PICTURE);
    let parts = json!([{"text": "One."}, {"file": picture}, {"text": "Two."}, {"file": picture}]);
    let Posted { turn, .. } = said(&mut lab, Some(bo.key), parts);
    let ReadFileArgs { room, part, .. } = stretch(&mut lab, None, turn, 0, None);
    let named = FileNamed { room, turn, part };

    // It is the turn's author's to take out, or an Owner's.
    let refused = lab.refused(Some(cy.key), verbs::TURN_FILE_TAKE_OUT, &named);
    assert_eq!(refused, words::FILE_REFUSED);
    let taken: FileNamed = lab.done(Some(bo.key), verbs::TURN_FILE_TAKE_OUT, &named);
    assert_eq!(taken, named);
    for who in [None, Some(bo.key), Some(cy.key)] {
        assert_eq!(shown(&mut lab, who, turn), ["One.", "Two.", NAME]);
        let read = ReadFileArgs {
            room,
            turn,
            part,
            from: 0,
            len: None,
        };
        let refused = lab.refused(who, verbs::READ_TURN_FILE, &read);
        assert_eq!(refused, words::FILE_REFUSED);
    }
    // An Owner takes out the other; the file is kept as it was, for whoever reads it where it lives.
    let ReadFileArgs { part, .. } = stretch(&mut lab, None, turn, 0, None);
    let named = FileNamed { room, turn, part };
    let _: FileNamed = lab.done(None, verbs::TURN_FILE_TAKE_OUT, &named);
    assert_eq!(shown(&mut lab, None, turn), ["One.", "Two."]);
    let kept = ReadAsked {
        artifact: file_key(picture.file),
        version: None,
        from: 0,
        len: None,
        encoding: None,
    };
    let kept: BytesRead = lab.done(Some(cy.key), pack_artifacts::verbs::READ, &kept);
    assert_eq!((kept.version, &kept.bytes[..]), (1, PICTURE));
}

#[test]
fn a_place_setting_may_bound_file_parts_and_by_default_none() {
    let mut lab = lab();
    let garden = lab.vault.start_project("garden", lab.room.place.world);
    let Axis::One(project) = garden.project else {
        panic!("a project: {garden:?}")
    };
    let garden = lab.make_room(garden);
    let picture = keep(&mut lab, garden.place, None, None, PICTURE);
    let one = json!({ "file": picture });
    let many: Vec<Value> = [json!({"text": "Look."})]
        .into_iter()
        .chain(vec![one.clone(); 100])
        .collect();
    let yard = lab.enter(garden);
    let posted = said(&mut lab, None, json!(many));
    assert_eq!(files(&mut lab, None, posted.turn).len(), 100);

    // Bounded in the garden alone, and each refusal names the key that would let the post through.
    let bound = |lab: &mut Lab, key, most| {
        let (place, value) = (SettingPlace::Project(project), Setting::Int(most));
        let slot = SlotValue { key, place, value };
        let set = lab.vault.owner_answer(SET, &slot, garden.place);
        lab.vault.done_or_confirmed(set, &SET);
    };
    let refused = |lab: &mut Lab, parts: Value, key: Name| {
        let post = post(lab, parts);
        let refused = proofs_host::refused(lab.call(None, verbs::TURN_POST, &post));
        assert_eq!(refused.word, words::TOO_MANY);
        assert!(refused.why.contains(key.as_str()), "{}", refused.why);
    };
    let three = json!([{"text": "Look."}, one, one]);
    bound(&mut lab, keys::TURN_PARTS_MAX, 2);
    refused(&mut lab, three, keys::TURN_PARTS_MAX);
    said(&mut lab, None, json!([{"text": "Look."}, one]));
    bound(
        &mut lab,
        keys::TURN_FILE_BYTES_MAX,
        PICTURE.len() as i64 - 1,
    );
    refused(
        &mut lab,
        json!([{"text": "Look."}, one]),
        keys::TURN_FILE_BYTES_MAX,
    );

    lab.enter(yard);
    let one = json!({ "file": keep(&mut lab, yard.place, None, None, PICTURE) });
    let posted = said(&mut lab, None, json!([{"text": "Look."}, one, one]));
    assert_eq!(files(&mut lab, None, posted.turn).len(), 2);
}

/// The core writes no turn outside a room whose rows its act read, so the post must not read this file at all.
#[test]
fn a_file_kept_in_a_room_inside_the_turns_place_is_posted_as_it_is_when_the_post_says_it_lives_elsewhere()
 {
    let mut lab = lab();
    let garden = lab.vault.start_project("garden", lab.room.place.world);
    let garden = lab.make_room(garden);
    let picture = keep(&mut lab, garden.place, None, None, PICTURE);
    let mut parts = json!([{"text": "Look."}, {"file": picture}]);
    let looked = post(&mut lab, parts.clone());
    let refused = proofs_host::refused(lab.call(None, verbs::TURN_POST, &looked));
    assert_eq!(refused.word, words::FILE_REFUSED);
    assert!(refused.why.contains("elsewhere"), "{}", refused.why);

    parts[1]["elsewhere"] = json!(true);
    let post = post(&mut lab, parts);
    assert_eq!(of_json::<PostInput>(json!(post)), post);
    let Posted { turn, .. } = lab.done(None, verbs::TURN_POST, &post);
    assert_eq!(shown(&mut lab, None, turn), ["Look.", NAME]);
    assert_eq!(bytes(&mut lab, None, turn), PICTURE);
}

#[test]
fn an_erase_of_the_turn_takes_its_file_parts_with_it_and_leaves_the_file() {
    let mut lab = lab();
    let here = lab.room.place;
    let picture = keep(&mut lab, here, None, None, PICTURE);
    let parts = json!([{"text": "Look."}, {"file": picture}, {"file": picture}]);
    let Posted { turn, .. } = said(&mut lab, None, parts);
    assert_eq!(lab.rows(&kinds::TURN_FILE).len(), 2);

    let turn = turn_row_key(lab.room.id, turn);
    lab.vault.erase(&turn, here);
    assert!(lab.rows(&kinds::TURN_FILE).is_empty());
    let files = lab.rows(&core_pack_api::rows::memory::TABLE_ENTITY);
    assert!(files.contains_key(&file_key(picture.file)));
}

#[test]
fn a_pin_that_names_other_bytes_than_its_version_holds_shows_nobody_the_file() {
    let mut lab = lab();
    let (here, studio) = (lab.room.place, world("studio"));
    let [at_home, elsewhere] = [here, studio].map(|at| FilePart {
        hash: BlobHash::of(b"another picture"),
        ..keep(&mut lab, at, None, None, PICTURE)
    });
    let never = FilePart {
        version: 2,
        ..elsewhere
    };
    for wrong in [at_home, never] {
        let post = post(&mut lab, json!([{"text": "Look."}, {"file": wrong}]));
        let refused = lab.refused(None, verbs::TURN_POST, &post);
        assert_eq!(refused, words::FILE_REFUSED);
    }
    // The post reads no file of another place: there each read of the turn holds the pin against the version.
    let parts = json!([{"text": "Look."}, {"file": elsewhere}]);
    let Posted { turn, .. } = said(&mut lab, None, parts);
    assert_eq!(shown(&mut lab, None, turn), ["Look.", "(withheld)"]);
    gives_no_byte(&mut lab, None, turn);
}

#[test]
fn an_archived_version_is_shown_and_gives_no_byte_until_it_is_restored() {
    let mut lab = lab();
    let here = lab.room.place;
    let picture = keep(&mut lab, here, None, None, PICTURE);
    let parts = json!([{"text": "Look."}, {"file": picture}]);
    let Posted { turn, .. } = said(&mut lab, None, parts);
    let named = FileVersion {
        file: picture.file,
        version: picture.version,
    };
    let _: FileVersion = lab.done(None, pack_artifacts::verbs::VERSION_ARCHIVE, &named);
    assert_eq!(shown(&mut lab, None, turn), ["Look.", NAME]);
    gives_no_byte(&mut lab, None, turn);
    let _: FileVersion = lab.done(None, pack_artifacts::verbs::VERSION_RESTORE, &named);
    assert_eq!(bytes(&mut lab, None, turn), PICTURE);
}

#[test]
fn a_post_of_one_picture_and_no_text_is_a_turn_and_a_reader_of_the_room_reads_its_bytes() {
    let mut lab = lab();
    let (here, bo) = (lab.room.place, lab.person("Bo"));
    let picture = keep(&mut lab, here, None, None, PICTURE);
    let posted = said(&mut lab, None, json!([{"file": picture}]));
    for who in [None, Some(bo.key)] {
        assert_eq!(shown(&mut lab, who, posted.turn), [NAME, ""]);
        assert_eq!(bytes(&mut lab, who, posted.turn), PICTURE);
    }

    // It is answered as every turn is, by its last message, and an answer of a picture alone keeps what it quotes.
    let placing = TurnPlacing {
        answers: posted.messages.last().copied(),
        ..placing(lab.room.id, Some(posted.turn))
    };
    let answer = lab.post(Some(bo.key), placing, "A heron.");
    let quote = json!({"message": answer.messages[0], "start": 2, "end": 7});
    let parts = json!([{"text": "", "quote": quote}, {"file": picture}]);
    let Posted { turn, .. } = said(&mut lab, None, parts);
    assert_eq!(shown(&mut lab, None, turn), ["", NAME]);
    let read = lab.read_turn(None, turn).turn.expect("the turn is shown");
    assert_eq!(json!(read.messages[0].row.quote), quote);
}

#[test]
fn a_post_with_no_part_at_all_is_refused_as_before() {
    let mut lab = lab();
    for parts in [json!([]), json!([{"text": ""}])] {
        let post = post(&mut lab, parts);
        let refused = lab.refused(None, verbs::TURN_POST, &post);
        assert_eq!(refused, words::NOTHING_TO_POST);
    }
    assert!(lab.page(None).turns.is_empty());
    // The word is for a post with nothing in it: one part with text is enough.
    let posted = said(&mut lab, None, json!([{"text": ""}, {"text": "Look."}]));
    assert_eq!(shown(&mut lab, None, posted.turn), ["Look."]);
}

#[test]
fn a_narrowed_run_reads_a_kept_file_out_of_its_sight_as_withheld() {
    let (mut lab, runs) = lab_with_runs();
    let (here, studio) = (lab.room.place, world("studio"));
    let di = runner(&mut lab, studio);
    let picture = keep(&mut lab, studio, None, None, PICTURE);
    let parts = json!([{"text": "Look."}, {"file": picture}]);
    let Posted { turn, .. } = said(&mut lab, None, parts);
    // The agent reads the file, and so does a run of its own that holds the studio.
    assert_eq!(shown(&mut lab, Some(di.key), turn), ["Look.", NAME]);
    let wide = in_a_run(&mut lab, &runs, di, &[here, studio], turn);
    assert!(matches!(wide, FileState::Shown(_)), "{wide:?}");
    let narrowed = in_a_run(&mut lab, &runs, di, &[here], turn);
    assert_eq!(narrowed, FileState::Withheld);

    // Nor does an erase at a place out of its sight tell this run anything.
    lab.vault.erase(&file_key(picture.file), studio);
    let narrowed = in_a_run(&mut lab, &runs, di, &[here], turn);
    assert_eq!(narrowed, FileState::Withheld);
}

#[test]
fn after_a_recorded_erase_a_reader_who_holds_the_files_place_is_told_erased() {
    let (mut lab, runs) = lab_with_runs();
    let studio = world("studio");
    let di = runner(&mut lab, studio);
    // A project's room: its place is narrower than its world, which is all that the record of an erase keeps. The agent
    // is in the world's room too: its narrowed run is shown no turn of a place that a room without it holds.
    let garden = lab.vault.start_project("garden", lab.room.place.world);
    let garden = lab.make_room(garden);
    lab.enter(garden);
    lab.join(di);
    let here = garden.place;
    for at in [here, studio] {
        let picture = keep(&mut lab, at, None, None, PICTURE);
        let parts = json!([{"text": "Look."}, {"file": picture}]);
        let Posted { turn, .. } = said(&mut lab, None, parts);
        lab.vault.erase(&file_key(picture.file), at);
        for who in [None, Some(di.key)] {
            assert_eq!(shown(&mut lab, who, turn), ["Look.", "(erased)"]);
            gives_no_byte(&mut lab, who, turn);
        }
        let run = in_a_run(&mut lab, &runs, di, &[here, at], turn);
        assert_eq!(run, FileState::Erased);
    }
}

/// A delete is no erase: the file is out of the vault, and nothing says of it what did not happen.
#[test]
fn a_file_that_was_deleted_and_not_erased_reads_withheld() {
    let mut lab = lab();
    let here = lab.room.place;
    let picture = keep(&mut lab, here, None, None, PICTURE);
    let parts = json!([{"text": "Look."}, {"file": picture}]);
    let Posted { turn, .. } = said(&mut lab, None, parts);
    lab.owner_placed(DELETE, here, &file_key(picture.file));
    assert_eq!(shown(&mut lab, None, turn), ["Look.", "(withheld)"]);
    gives_no_byte(&mut lab, None, turn);
}

#[test]
fn a_post_that_continues_an_unfinished_turn_carries_a_file_part_and_the_turn_reads_with_it_in_order()
 {
    let mut lab = lab();
    let here = lab.room.place;
    let first = keep(&mut lab, here, None, None, PICTURE);
    let second = keep(&mut lab, here, None, None, b"it flew off");
    let begun = half(lab.to(&[]), "One.");
    let Posted { turn, .. } = lab.post_with(None, verbs::TURN_POST, &begun);
    let go_on = |lab: &mut Lab, parts: Value, end: End| {
        let mut post = post(lab, parts);
        post.post.placing.continues = Some(turn);
        post.post.end = end;
        lab.call(None, verbs::TURN_POST, &post)
    };
    let more = json!([{"file": first}, {"text": "Two."}]);
    done(go_on(&mut lab, more, End::Incomplete), &verbs::TURN_POST);
    // A picture alone goes on with the turn too, and ends it.
    let last = json!([{"file": second}]);
    done(go_on(&mut lab, last, End::Complete), &verbs::TURN_POST);

    let whole = ["One.", NAME, "Two.", NAME, ""];
    assert_eq!(shown(&mut lab, None, turn), whole);
    let given = files(&mut lab, None, turn).into_iter();
    let given = given.map(|part| match part.file {
        FileState::Shown(facts) => facts.hash,
        other => panic!("shown: {other:?}"),
    });
    assert_eq!(given.collect::<Vec<_>>(), [first.hash, second.hash]);
    let over = go_on(&mut lab, json!([{"file": second}]), End::Complete);
    assert_eq!(word(over), words::LINK_REFUSED);
}

#[test]
fn the_refusal_of_a_file_kept_elsewhere_names_the_copy_and_the_word_elsewhere() {
    let mut lab = lab();
    let garden = lab.vault.start_project("garden", lab.room.place.world);
    let garden = lab.make_room(garden);
    let picture = keep(&mut lab, garden.place, None, None, PICTURE);
    let post = post(&mut lab, json!([{"file": picture}]));
    let refused = proofs_host::refused(lab.call(None, verbs::TURN_POST, &post));
    assert_eq!(refused.word, words::FILE_REFUSED);
    let copy = pack_artifacts::verbs::COPY;
    for way in [copy.as_str(), "\"elsewhere\": true"] {
        assert!(refused.why.contains(way), "{way} in: {}", refused.why);
    }
}

#[test]
fn post_input_json_serialize_rejects_out_of_range_and_out_of_order_files() {
    let mut lab = lab();
    let here = lab.room.place;
    let file = keep(&mut lab, here, None, None, PICTURE);
    let mut input = post(
        &mut lab,
        json!([{"file": file}, {"text": "between"}, {"file": file}]),
    );
    let valid = serde_json::to_value(&input).unwrap();
    assert_eq!(of_json::<PostInput>(valid).files, input.files);

    input.files.swap(0, 1);
    assert!(serde_json::to_value(&input).is_err());
    input.files[1].after = 2;
    assert!(serde_json::to_value(&input).is_err());
}

#[test]
fn framed_segments_reconnect_and_fall_back_in_message_order() {
    use pack_talk::turn_messages::Presentation;
    let mut lab = Lab::open();
    let begin = StreamBeginArgs {
        placing: lab.to(&[]),
        quote: None,
    };
    let StreamSeen { stream, .. } = lab.done(None, verbs::STREAM_BEGIN, &begin);
    let frame = |sequence, text: &str, fragment: &str, end| StreamAppendInput {
        stream,
        text: text.into(),
        frame: Some(StreamFrame {
            sequence,
            view_fragment: fragment.into(),
            end,
        }),
    };
    let append = |lab: &mut Lab, input: &StreamAppendInput| -> StreamProgress {
        lab.done(None, verbs::STREAM_APPEND, input)
    };
    let plan = |component, data| {
        json!({
            "pack": "studio", "component": component, "version": 1,
            "blocks": [{"start": 0, "end": 5, "data": data}]
        })
        .to_string()
    };
    let score = plan("score", "staff");
    let drawing = plan("animated drawing", "<action>press</action>");
    let start = frame(0, "Before", "", true);
    let first = append(&mut lab, &start);
    assert_eq!(append(&mut lab, &start).parts, 1);
    let half = frame(1, "Sc", &score[..8], false);
    assert_eq!(append(&mut lab, &half).segments, first.segments);
    lab.vault.reopen();
    let replay = append(&mut lab, &half);
    assert_eq!(replay.parts, 2);
    assert_eq!(replay.segments, first.segments);
    let finish = StreamEndArgs { stream };
    assert_eq!(
        lab.refused(None, verbs::STREAM_FINISH, &finish),
        words::LINK_REFUSED
    );
    for bad in [
        frame(1, "other", "", false),
        frame(2, "ore", "broken", true),
    ] {
        assert_eq!(
            lab.refused(None, verbs::STREAM_APPEND, &bad),
            words::LINK_REFUSED
        );
    }
    let score_end = frame(2, "ore", &score[8..], true);
    let complete = append(&mut lab, &score_end);
    assert_eq!(complete.segments[1].text, "Score");
    assert_eq!(append(&mut lab, &score_end).segments, complete.segments);
    append(&mut lab, &frame(3, "Cloud moves", &drawing, true));
    let last = append(&mut lab, &frame(4, "After", "", true));
    assert_eq!(last.segments.len(), 4);
    let ended: StreamEnded = lab.done(None, verbs::STREAM_FINISH, &finish);
    let posted = ended.posted.unwrap();
    assert_eq!(posted.messages.len(), 4);
    assert!(lab.rows(&kinds::STREAM_PART).is_empty());
    let read = lab.read_turn(None, posted.turn);
    let rich = read.transcript(|v| v.pack == "studio" && v.version == 1);
    assert!(matches!(rich[1].presentation, Presentation::Render(_)));
    assert!(matches!(rich[2].presentation, Presentation::Render(_)));
    let fallback = read.transcript(|_| false);
    let words: Vec<_> = fallback.iter().map(|part| part.text).collect();
    assert_eq!(words, ["Before", "Score", "Cloud moves", "After"]);
    for part in &fallback[1..3] {
        assert!(matches!(
            part.presentation,
            Presentation::InstallOrOpen { pack: "studio", .. }
        ));
    }
    assert!(!json!(fallback).to_string().contains("<action>"));
    assert!(lab.rows(&kinds::CHOICE_WINNER).is_empty());
    assert_eq!(lab.rows(&kinds::MESSAGE).len(), 4);
    let old: forms_talk::TurnRead = decode(&raw(&read));
    let old = old.turn.unwrap();
    let texts: Vec<_> = old
        .messages
        .iter()
        .map(|m| m.text.as_deref().unwrap())
        .collect();
    assert_eq!(texts, words);
}

fn frame(sequence: u32, text: &str, fragment: &str, end: bool) -> (String, StreamFrame) {
    let frame = StreamFrame {
        sequence,
        view_fragment: fragment.into(),
        end,
    };
    (text.into(), frame)
}

fn framed_stream(
    lab: &mut Lab,
    quote: Option<QuoteArgs>,
    frames: impl IntoIterator<Item = (String, StreamFrame)>,
) -> StreamEndArgs {
    let begin = StreamBeginArgs {
        placing: placing(lab.room.id, lab.page(None).head),
        quote,
    };
    let StreamSeen { stream, .. } = lab.done(None, verbs::STREAM_BEGIN, &begin);
    for (text, frame) in frames {
        let input = StreamAppendInput {
            stream,
            text,
            frame: Some(frame),
        };
        let _: StreamProgress = lab.done(None, verbs::STREAM_APPEND, &input);
    }
    StreamEndArgs { stream }
}

fn score_view() -> String {
    json!({
        "pack": "studio", "component": "score", "version": 1,
        "blocks": [{"start": 0, "end": 5, "data": "staff"}]
    })
    .to_string()
}

fn assert_stream_gone(lab: &mut Lab) {
    assert!(lab.rows(&kinds::STREAM).is_empty());
    assert!(lab.rows(&kinds::STREAM_PART).is_empty());
}

fn read_incomplete(lab: &mut Lab, turn: Id, expected: &[&str]) -> RelayTurnRead {
    let read = lab.read_turn(None, turn);
    let turn = read.turn.as_ref().expect("the stream posted a turn");
    assert_eq!(turn.end, End::Incomplete);
    let texts: Vec<_> = turn
        .messages
        .iter()
        .map(|m| m.text.as_deref().unwrap())
        .collect();
    assert_eq!(texts, expected);
    read
}

#[test]
fn p24_framed_stream_cancel_keeps_open_segment_prose_and_drops_unvalidated_view() {
    use pack_talk::turn_messages::Presentation;
    let mut lab = Lab::open();
    let cancel = |lab: &mut Lab, end: StreamEndArgs| {
        assert_eq!(
            lab.refused(None, verbs::STREAM_FINISH, &end),
            words::LINK_REFUSED
        );
        let ended: StreamEnded = lab.done(None, verbs::STREAM_CANCEL, &end);
        assert_stream_gone(lab);
        let posted = ended.posted.expect("cancel keeps saved prose");
        assert_eq!(posted.end, End::Incomplete);
        posted
    };

    let anchor = lab.post(None, lab.to(&[]), "anchor");
    let quote = QuoteArgs {
        message: anchor.messages[0],
        start: 0,
        end: 6,
    };
    let end = framed_stream(
        &mut lab,
        Some(quote),
        [
            frame(0, "a long answer ", "{\"bad", false),
            frame(1, "keeps going", "not-json", false),
        ],
    );
    let posted = cancel(&mut lab, end);
    assert_eq!(posted.messages.len(), 1);
    let read = read_incomplete(&mut lab, posted.turn, &["a long answer keeps going"]);
    let turn = read.turn.as_ref().unwrap();
    assert_eq!(turn.messages[0].row.quote, Some(quote));
    assert!(lab.rows(&kinds::TURN_VIEW).is_empty());
    let plain = read.transcript(|_| true);
    assert_eq!(plain.len(), 1);
    assert_eq!(plain[0].text, "a long answer keeps going");
    assert!(matches!(plain[0].presentation, Presentation::Text));
    let serialized = json!(plain).to_string();
    assert!(!serialized.contains(r#"{\"bad"#));
    assert!(!serialized.contains("not-json"));

    let score = score_view();
    let end = framed_stream(
        &mut lab,
        None,
        [
            frame(0, "Before", "", true),
            frame(1, "Score", &score, true),
            frame(2, "Tail ", "{\"broken", false),
            frame(3, "words", "", false),
        ],
    );
    let posted = cancel(&mut lab, end);
    assert_eq!(posted.messages.len(), 3);
    let expected = ["Before", "Score", "Tail words"];
    let read = read_incomplete(&mut lab, posted.turn, &expected);
    assert_eq!(lab.rows(&kinds::TURN_VIEW).len(), 1);
    assert_eq!(
        read.turn_files[0].views[0].row.messages,
        [posted.messages[1]]
    );
    let rich = read.transcript(|v| v.pack == "studio" && v.version == 1);
    assert_eq!(rich.len(), 3);
    assert!(matches!(rich[0].presentation, Presentation::Text));
    assert!(matches!(rich[1].presentation, Presentation::Render(_)));
    assert!(matches!(rich[2].presentation, Presentation::Text));
    let fallback = read.transcript(|_| false);
    let words: Vec<_> = fallback.iter().map(|part| part.text).collect();
    assert_eq!(words, expected);

    let turns = lab.rows(&kinds::TURN).len();
    let end = framed_stream(&mut lab, None, [frame(0, "", "{\"partial", false)]);
    let ended: StreamEnded = lab.done(None, verbs::STREAM_CANCEL, &end);
    assert_eq!(ended, StreamEnded { posted: None });
    assert_eq!(lab.rows(&kinds::TURN).len(), turns);
    assert_stream_gone(&mut lab);
}

#[test]
fn p24_framed_stream_idle_firing_preserves_open_segment_prose_under_talk_n5() {
    use pack_talk::turn_messages::Presentation;
    let mut lab = Lab::open();
    lab.set(keys::STREAM_IDLE_AFTER, 30.into());
    let fire = |lab: &mut Lab| {
        let tick = lab.vault.tick_after(31_000);
        assert!(
            tick.receipts
                .iter()
                .any(|r| r.verb == verbs::STREAM_END_IDLE)
        );
    };
    let recover = |lab: &mut Lab, end: StreamEndArgs, count: usize| {
        let streams = lab.rows(&kinds::STREAM);
        let parts = lab.rows(&kinds::STREAM_PART);
        let turns = lab.rows(&kinds::TURN).len();
        assert_eq!(streams.len(), 1);
        assert_eq!(parts.len(), count);
        // TALK-N5: the pack job has no roster. A second firing proves it re-armed the deadline.
        for _ in 0..2 {
            fire(lab);
            assert!(lab.rows(&kinds::STREAM).keys().eq(streams.keys()));
            assert_eq!(lab.rows(&kinds::STREAM_PART), parts);
            assert_eq!(lab.rows(&kinds::TURN).len(), turns);
        }
        let ended: StreamEnded = lab.done(None, verbs::STREAM_CANCEL, &end);
        assert_stream_gone(lab);
        let posted = ended.posted.expect("the writer can recover the saved text");
        assert_eq!(posted.end, End::Incomplete);
        posted.turn
    };

    let end = framed_stream(
        &mut lab,
        None,
        [
            frame(0, "before crash ", "{partial", false),
            frame(1, "tail words", "", false),
        ],
    );
    let turn = recover(&mut lab, end, 2);
    let read = read_incomplete(&mut lab, turn, &["before crash tail words"]);
    assert!(lab.rows(&kinds::TURN_VIEW).is_empty());
    let plain = read.transcript(|_| true);
    assert_eq!(plain.len(), 1);
    assert_eq!(plain[0].text, "before crash tail words");
    assert!(matches!(plain[0].presentation, Presentation::Text));

    let score = score_view();
    let end = framed_stream(
        &mut lab,
        None,
        [
            frame(0, "Score", &score, true),
            frame(1, "Part ", "{\"bad", false),
            frame(2, "two", "junk", false),
        ],
    );
    let turn = recover(&mut lab, end, 3);
    let read = read_incomplete(&mut lab, turn, &["Score", "Part two"]);
    assert_eq!(lab.rows(&kinds::TURN_VIEW).len(), 1);
    let score = read.turn.as_ref().unwrap().messages[0].message;
    assert_eq!(read.turn_files[0].views[0].row.messages, [score]);
    let rich = read.transcript(|v| v.pack == "studio" && v.version == 1);
    assert_eq!(rich.len(), 2);
    assert!(matches!(rich[0].presentation, Presentation::Render(_)));
    assert!(matches!(rich[1].presentation, Presentation::Text));
    let serialized = json!(rich).to_string();
    assert!(!serialized.contains(r#"{\"bad"#));
    assert!(!serialized.contains("junk"));

    let turns = lab.rows(&kinds::TURN).len();
    framed_stream(&mut lab, None, [frame(0, "", "{partial", false)]);
    fire(&mut lab);
    assert_stream_gone(&mut lab);
    assert_eq!(lab.rows(&kinds::TURN).len(), turns);
}

#[test]
fn a_block_comment_is_a_scoped_reply_and_keeps_no_copy_when_the_plan_goes() {
    use core_gate::core_body::part_a::scope::History;
    let mut lab = Lab::open();
    let bo = lab.person("Bo");
    let Room { id: room, place } = lab.room;
    let parts = json!([
        {"text":"Prose"},
        {"text":"🌊 alpha", "view": {
            "pack":"studio", "component":"score", "version":1,
            "blocks":[{"start":0,"end":1,"data":"wave"},{"start":2,"end":7,"data":"staff"}]
        }},
        {"text":"Motion", "view": {
            "pack":"studio", "component":"animated drawing", "version":2,
            "blocks":[{"start":0,"end":6,"data":"frames"}]
        }},
        {"text":"After"}
    ]);
    let posted = said(&mut lab, None, parts);
    let read = lab.read_turn(Some(bo.key), posted.turn);
    let views = &read.turn_files[0].views;
    assert_eq!(views.len(), 2);
    let score = &views[0];
    assert_eq!(score.row.messages, [posted.messages[1]]);
    let stored = lab.rows(&kinds::TURN_VIEW);
    let messages = lab.rows(&kinds::MESSAGE);
    for view in views {
        let row = &stored[&view_key(room, posted.turn, view.part)];
        let message =
            pack_talk::kept_forms::message_row_key(room, posted.turn, view.row.messages[0]);
        let text = &messages[&message];
        assert_eq!(
            (row.place, row.stamp, &row.readers),
            (text.place, text.stamp, &text.readers)
        );
    }
    let export = json!(read.transcript(|_| true));
    assert_eq!(export.as_array().unwrap().len(), 4);
    assert_eq!(export.to_string().matches("staff").count(), 1);
    let quote = QuoteArgs {
        message: posted.messages[1],
        start: 2,
        end: 7,
    };
    let anchor = ViewAnchor {
        turn: posted.turn,
        part: score.part,
        block: score.blocks[1],
        revision: score.row.revision,
        quote,
    };
    let mut reply = post(&mut lab, json!([{"text":"A comment, not a command"}]));
    reply.comment = Some(ViewAnchor {
        block: score.blocks[0],
        ..anchor
    });
    assert_eq!(
        lab.refused(Some(bo.key), verbs::TURN_POST, &reply),
        words::LINK_REFUSED
    );
    reply.comment = Some(anchor);
    let comment: Posted = lab.done(Some(bo.key), verbs::TURN_POST, &reply);
    let read = lab.read_turn(None, comment.turn);
    let source = &read.turn_files[0].comments[0];
    assert_eq!(source.source, anchor);
    assert_eq!(source.authors, [lab.owner, bo.person.0]);
    let replies: RepliesPage = lab.done(
        None,
        verbs::READ_REPLIES,
        &ReadRepliesArgs {
            room,
            turn: posted.turn,
            after: None,
            rows: None,
        },
    );
    assert_eq!(replies.replies.len(), 1);
    assert_eq!(replies.strips[0].text.as_deref(), Some("alpha"));
    lab.vault.machine.later(1000);
    let late = lab.vault.let_in("late", Some(place));
    lab.join_with(late.person.0, History::FromNow);
    lab.vault.machine.later(1000);
    // A new reply would show this quote to a reader outside its history window.
    assert_eq!(
        lab.refused(Some(bo.key), verbs::TURN_POST, &reply),
        words::LINK_REFUSED
    );
    let hidden = lab.read_turn(Some(late.key), posted.turn);
    assert!(hidden.turn.is_none() && hidden.turn_files.is_empty());
    assert!(hidden.transcript(|_| true).is_empty());
    let narrowed = lab.read_turn(Some(late.key), comment.turn);
    assert!(narrowed.turn_files.is_empty());
    assert!(narrowed.turn.is_none() && narrowed.transcript(|_| true).is_empty());
    lab.vault.erase(&turn_row_key(room, posted.turn), place);
    assert!(lab.rows(&kinds::TURN_VIEW).is_empty());
    let erased = lab.read_turn(None, posted.turn);
    assert!(erased.transcript(|_| true).is_empty());
    let left = lab.read_turn(None, comment.turn);
    assert!(left.turn_files.is_empty());
    assert_eq!(left.turn.unwrap().messages[0].row.quote, None);
}

#[test]
fn choice_limits_follow_signed_settings_and_only_an_exact_press_settles() {
    let mut lab = Lab::open();
    let lead = lab.lead("lead");
    let setter = lab.vault.let_in("setter", None);
    let outside = lab.vault.let_in("without the grant", None);
    lab.vault
        .give(Holder::person(setter.person), None, &[SET], Reach::Vault);
    let room = lab.room.id;
    let mut card = card_args(room, lab.owner, "Which?");
    card.rec = None;
    card.options = (0..17)
        .map(|n| ChoiceOption {
            id: format!("pick-{n}"),
            then: format!("Option {n}"),
        })
        .collect();
    for (key, seed) in [
        (keys::CHOICE_OPTIONS_MAX, 16),
        (keys::CHOICE_TEXT_BYTES_MAX, 4096),
    ] {
        if key == keys::CHOICE_TEXT_BYTES_MAX {
            card.what = "q".repeat(4097);
        }
        let refused = proofs_host::refused(lab.call(Some(lead.key), verbs::TURN_CHOICE, &card));
        assert_eq!(refused.word, words::RELAY_BAD_OPTION);
        assert!(refused.why.contains(key.as_str()) && refused.why.contains(&seed.to_string()));
        let raise = Setting::Int(seed + 1);
        let denied = lab
            .vault
            .set_signed(Some(outside.key), key.clone(), raise.clone());
        assert_eq!(word(denied).as_str(), "grant.missing_power");
        let denied = lab.refused(Some(lead.key), verbs::TURN_CHOICE, &card);
        assert_eq!(denied, words::RELAY_BAD_OPTION);
        let granted = lab.vault.set_signed(Some(setter.key), key, raise);
        lab.vault.done_or_confirmed(granted, &SET);
    }
    let posted = lab.post_with_choice(lead, &card);
    let read = lab.read_turn(None, posted.turn);
    let fallback = read.transcript(|_| false);
    assert_eq!(fallback.len(), 1);
    let view = &read.turn_files[0].views[0];
    assert_eq!(view.options.len(), 17);
    for opt in &card.options {
        assert!(
            fallback[0]
                .text
                .contains(&format!("{}: {}", opt.id, opt.then))
        );
    }
    let pick = ChoiceSelection {
        turn: posted.turn,
        revision: view.row.revision,
        option: "pick-16".into(),
        intent: ChoiceIntent::Press,
    };
    let mut post_ref = post(&mut lab, json!([{"text":"Considering this one"}]));
    post_ref.choice = pick.reanchor(posted.turn, view);
    let reference: Posted = lab.done(None, verbs::TURN_POST, &post_ref);
    let remark = lab.read_turn(None, reference.turn).turn.unwrap();
    assert_eq!(remark.row.answers, None);
    assert_eq!(
        remark.messages[0].row.quote.unwrap().message,
        posted.messages[0]
    );
    let mut press = post(&mut lab, json!([]));
    for revision in [
        ViewRevision {
            semantic: id("old words"),
            ..pick.revision
        },
        ViewRevision {
            presentation: id("old plan"),
            ..pick.revision
        },
    ] {
        press.choice = Some(ChoiceSelection {
            revision,
            ..pick.clone()
        });
        assert_eq!(
            lab.refused(None, verbs::TURN_POST, &press),
            words::RELAY_BAD_OPTION
        );
    }
    assert!(lab.rows(&kinds::CHOICE_WINNER).is_empty());
    press.choice = Some(pick);
    let settled: Posted = lab.done(None, verbs::TURN_POST, &press);
    let answer = lab.read_turn(None, settled.turn).turn.unwrap();
    assert_eq!(answer.row.answers, Some(posted.messages[0]));
    assert_eq!(
        answer.messages[0].text.as_deref(),
        Some("pick-16: Option 16")
    );
    assert_eq!(
        lab.refused(None, verbs::TURN_POST, &press),
        words::RELAY_CLOSED
    );
    assert_eq!(lab.rows(&kinds::CHOICE_WINNER).len(), 1);
}
