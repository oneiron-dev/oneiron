//! A file part of a turn. The turn names a kept file by its pin and holds none of its bytes; who reads the file is
//! decided by the place it is kept at; and an erase of the file leaves a part that says a file was here.

mod laboratory;

use core_gate::core_body::part_a::setting::{SET, SlotValue};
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
