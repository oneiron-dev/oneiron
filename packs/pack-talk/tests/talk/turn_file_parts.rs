//! File pins and framed content through the same Gate projections as ordinary text.

use crate::history::{replies_args, thread_args};
use crate::laboratory::*;
use core_gate::core_body::part_a::memory::DELETE;
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_pack_api::carry::RunCut;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::setting::{SettingPlace, Value as Setting};
use core_pack_api::rows::store::BlobHash;
use pack_artifacts::forms::{BytesRead, FileVersion, ReadAsked, Upload, Uploaded, VersionAsked};
use pack_artifacts::{file_key, version_key};
use pack_talk::forms::*;
use pack_talk::kept_forms::turn_row_key;
use pack_talk::turn_files::*;
use pack_talk::{keys, kinds, powers, verbs::*, words};
use proofs_host::running_pack::{Runs, START};
use serde_json::{Value, json};

const NAME: &str = "heron.png";
const PICTURE: &[u8] = b"the heron at the weir";

fn lab() -> Lab {
    let files = pack_artifacts::declaration();
    let files = Build::default().with_pack(files, pack_artifacts::body());
    Lab::with(pack_talk::declaration(), files)
}

fn lab_with_runs() -> (Lab, Runs) {
    let runs = Runs::of(pack_talk::PACK);
    let files = pack_artifacts::declaration();
    let more = Build::default()
        .with_pack(files, pack_artifacts::body())
        .with_pack(runs.declaration(), runs.clone());
    (Lab::with(pack_talk::declaration(), more), runs)
}

fn runner(lab: &mut Lab, place: Place) -> LetIn {
    let agent = lab.lead("Di");
    lab.allow(agent, &[START]);
    let holder = Holder::person(agent.person);
    let reach = Reach::At(place);
    lab.vault.give(holder, Some(roles::MEMBER), &[], reach);
    agent
}

fn in_a_run(lab: &mut Lab, runs: &Runs, agent: LetIn, places: &[Place], turn: Id) -> FileState {
    let cut = RunCut {
        places: Some(places.iter().copied().collect()),
        ..RunCut::default()
    };
    let Room { id: room, place } = lab.room;
    let (vault, ask) = (&mut lab.vault, ReadTurnArgs { room, turn });
    let read: RelayTurnRead = runs.answer(vault, &agent.key, &cut, READ_TURN, &ask, place);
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

fn keep(lab: &mut Lab, at: Place, who: Who, file: Option<Id>, bytes: &[u8]) -> FilePart {
    let upload = Upload {
        file,
        name: NAME.into(),
        media_type: "image/png".into(),
        bytes: bytes.to_vec(),
        fork_from: None,
        made_from: None,
    };
    pin(lab.done_at(at, who, pack_artifacts::verbs::UPLOAD, &upload))
}

fn with_picture() -> (Lab, FilePart) {
    let mut lab = lab();
    let home = lab.room.place;
    let picture = keep(&mut lab, home, None, None, PICTURE);
    (lab, picture)
}

fn post(lab: &Lab, parts: Value) -> PostInput {
    let placing = lab.to(&[]);
    of_json(json!({"placing": placing, "parts": parts, "end": "Complete"}))
}

fn said(lab: &mut Lab, who: Who, parts: Value) -> Posted {
    let post = post(lab, parts);
    lab.post_with(who, TURN_POST, &post)
}

fn shown(lab: &mut Lab, who: Who, turn: Id, expected: &[&str]) -> Vec<FilePartSeen> {
    let (seen, parts) = lab.projected(who, turn);
    let text = seen
        .messages
        .iter()
        .map(|m| (m.row.order, 1, m.text.as_deref().unwrap()));
    let files = parts.iter().map(|part| {
        let label = match &part.file {
            FileState::Shown(facts) => facts.name.as_str(),
            FileState::Withheld => "(withheld)",
            FileState::Erased => "(erased)",
        };
        (part.order, 0, label)
    });
    let mut items: Vec<_> = files.chain(text).collect();
    items.sort_by_key(|&(order, kind, _)| (order, kind));
    let labels: Vec<_> = items.into_iter().map(|(_, _, label)| label).collect();
    assert_eq!(labels, expected);
    parts
}

fn request(room: Id, turn: Id, part: Id) -> ReadFileArgs {
    ReadFileArgs {
        room,
        turn,
        part,
        from: 0,
        len: None,
    }
}

fn readable(lab: &mut Lab, who: Who, turn: Id, expected: &[&str]) -> FileFacts {
    let [part]: [FilePartSeen; 1] = shown(lab, who, turn, expected).try_into().unwrap();
    let FileState::Shown(facts) = part.file else {
        panic!("missing file facts")
    };
    let ask = request(lab.room.id, turn, part.part);
    let read: FileRead = lab.done(who, READ_TURN_FILE, &ask);
    assert_eq!(read.bytes, PICTURE);
    assert_eq!((read.total, read.hash), (facts.bytes, facts.hash));
    assert_eq!(read.hash, BlobHash::of(PICTURE));
    facts
}

fn unavailable(lab: &mut Lab, who: Who, turn: Id, expected: &[&str]) {
    let [part]: [FilePartSeen; 1] = shown(lab, who, turn, expected).try_into().unwrap();
    let request = request(lab.room.id, turn, part.part);
    for (from, len) in [(0, None), (0, Some(1)), (4, Some(4))] {
        let ask = ReadFileArgs {
            from,
            len,
            ..request
        };
        let why = lab.refused(who, READ_TURN_FILE, &ask);
        assert_eq!(why, words::FILE_REFUSED, "{ask:?}");
    }
}

fn look(lab: &mut Lab, who: Who, pin: FilePart) -> Id {
    said(lab, who, json!([{"text":"Look."},{"file":pin}])).turn
}

#[test]
fn a_turn_of_text_picture_text_is_read_in_order_and_the_pictures_bytes_in_two_ranges_match_its_hash()
 {
    let (mut lab, picture) = with_picture();
    let root = lab.say(None, "What is at the weir?").turn;
    // In a thread, so that every read of a room has the turn to give.
    let mut post = post(
        &lab,
        json!([{"text": "Before."}, {"file": picture}, {"text": "After."}]),
    );
    post.post.placing.thread = Some(root);
    let Posted { turn, .. } = lab.post_with(None, TURN_POST, &post);
    let parts = shown(&mut lab, None, turn, &["Before.", NAME, "After."]);
    let request = request(lab.room.id, turn, parts[0].part);
    let mut read = |from, len| -> FileRead {
        lab.done(
            None,
            READ_TURN_FILE,
            &ReadFileArgs {
                from,
                len,
                ..request
            },
        )
    };
    let (first, rest) = (read(0, Some(9)), read(9, None));
    assert_eq!((first.bytes.len(), first.total), (9, picture.bytes));
    let whole = [first.bytes, rest.bytes].concat();
    assert_eq!(BlobHash::of(&whole), first.hash);
    assert_eq!(first.hash, picture.hash);
    // A stretch is cut at the end of the file, and none starts past it.
    assert_eq!(read(20, Some(9)).bytes, PICTURE[20..]);
    assert_eq!(read(21, None).bytes, b"");
    let past = ReadFileArgs {
        from: 22,
        ..request
    };
    let refused = lab.refused(None, READ_TURN_FILE, &past);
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

    let turn = look(&mut lab, Some(bo.key), picture);
    for who in [None, Some(bo.key), Some(cy.key), Some(di.key)] {
        readable(&mut lab, who, turn, &["Look.", NAME]);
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
    let by_pin = look(&mut lab, None, picture);
    for who in [None, Some(cy.key)] {
        readable(&mut lab, who, by_pin, &["Look.", NAME]);
    }
    unavailable(&mut lab, Some(bo.key), by_pin, &["Look.", "(withheld)"]);

    // The poster's own act, and the one that lets the room read it: a new file at the room's place.
    let asked = VersionAsked {
        artifact: file_key(picture.file),
        version: picture.version,
    };
    let copy = pack_artifacts::verbs::COPY;
    let answer = lab.call_at(here, Some(bo.key), copy.clone(), &asked);
    assert_eq!(word(answer), pack_artifacts::words::NO_SUCH_ARTIFACT);
    let copied = pin(lab.done_at(here, None, copy, &asked));
    assert_ne!(copied.file, picture.file);
    let copied = said(
        &mut lab,
        None,
        json!([{"text": "A copy."}, {"file": copied}]),
    )
    .turn;
    readable(&mut lab, Some(bo.key), copied, &["A copy.", NAME]);
    // The part posted by its pin is what it was.
    unavailable(&mut lab, Some(bo.key), by_pin, &["Look.", "(withheld)"]);
}

#[test]
fn file_dimensions_are_optional_and_never_inferred_from_the_payload() {
    let (mut lab, picture) = with_picture();
    let plain = json!({
        "file": picture.file, "version": 1, "hash": picture.hash, "bytes": PICTURE.len(),
    });
    let mut clip = picture;
    (clip.width, clip.height, clip.length_ms) = (Some(1920), Some(0), Some(u64::MAX));
    for (pin, stated) in [(plain.clone(), false), (json!(clip), true)] {
        let turn = said(&mut lab, None, json!([{"text": "Look."}, {"file": pin}])).turn;
        let (_, parts) = lab.projected(None, turn);
        let [part] = parts.as_slice() else {
            panic!("{parts:?}")
        };
        let mut expected = plain.clone();
        expected["name"] = json!(NAME);
        expected["media_type"] = json!("image/png");
        if stated {
            expected["width"] = json!(1920);
            expected["height"] = json!(0);
            expected["length_ms"] = json!(u64::MAX);
        }
        assert_eq!(json!(part.file), json!({"Shown": expected}));
    }
}

#[test]
fn file_wire_requires_whole_dimensions_and_ordered_part_offsets() {
    let (mut lab, picture) = with_picture();
    let placement = lab.to(&[]);
    let states = |field: &str, value: Value| {
        let mut file = json!(picture);
        file[field] = value;
        let post = json!({
            "placing": placement, "end": "Complete",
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
    let mut input = post(
        &lab,
        json!([{"file": picture}, {"text": "between"}, {"file": picture}]),
    );
    let valid = serde_json::to_value(&input).unwrap();
    assert_eq!(of_json::<PostInput>(valid).files, input.files);

    input.files.swap(0, 1);
    assert!(serde_json::to_value(&input).is_err());
    input.files[1].after = 2;
    assert!(serde_json::to_value(&input).is_err());

    let mut whole = post(&lab, json!([{"text": "Look."}, {"file": picture}]));
    whole.files[0].part.length_ms = Some(0);
    let mut bytes = raw(&whole);
    assert_eq!(bytes.pop(), Some(0));
    bytes.extend([0xff; 10]);
    let refused = lab.call_raw(lab.room.place, None, TURN_POST, bytes);
    assert_eq!(word(refused), words::INPUT_UNREADABLE);
    assert!(lab.page(None).turns.is_empty());
}

#[test]
fn archive_restore_and_new_versions_preserve_the_original_pin() {
    let (mut lab, first) = with_picture();
    let at = lab.room.place;
    let turn = look(&mut lab, None, first);
    let version = FileVersion {
        file: first.file,
        version: first.version,
    };
    let _: FileVersion = lab.done(None, pack_artifacts::verbs::VERSION_ARCHIVE, &version);
    unavailable(&mut lab, None, turn, &["Look.", NAME]);
    let _: FileVersion = lab.done(None, pack_artifacts::verbs::VERSION_RESTORE, &version);
    readable(&mut lab, None, turn, &["Look.", NAME]);

    let next = keep(&mut lab, at, None, Some(first.file), b"it flew off");
    assert_eq!((next.file, next.version), (first.file, 2));
    let facts = readable(&mut lab, None, turn, &["Look.", NAME]);
    assert_eq!((facts.version, facts.hash), (1, first.hash));
}

#[test]
fn erased_bytes_leave_a_part_that_says_so_every_read_refused_and_the_text_standing() {
    let mut lab = lab();
    let (here, bo) = (lab.room.place, lab.person("Bo"));
    let studio = world("studio");
    // One version of the file, or the file whole; kept in the room, or at another place.
    let erases = [(here, true), (here, false), (studio, false)];
    for (at, version) in erases {
        let picture = keep(&mut lab, at, None, None, PICTURE);
        let parts = json!([{"text": "Before."}, {"file": picture}, {"text": "After."}]);
        let Posted { turn, .. } = said(&mut lab, None, parts);
        shown(&mut lab, None, turn, &["Before.", NAME, "After."]);
        let key = if version {
            version_key(picture.file, picture.version)
        } else {
            file_key(picture.file)
        };
        lab.vault.erase(&key, at);
        for who in [None, Some(bo.key)] {
            unavailable(&mut lab, who, turn, &["Before.", "(erased)", "After."]);
        }
    }
    // Erasing one version leaves its parent file as the sole holder of the name.
    let holding = lab.vault.tables_holding(NAME.as_bytes());
    assert_eq!(holding, ["memory.entity (artifacts.file)"]);
}

#[test]
fn a_turn_of_text_parts_only_is_byte_for_byte_as_before() {
    let mut lab = lab();
    let (room, here) = (lab.room.id, lab.room.place);
    let root = lab.say(None, "What is at the weir?").turn;
    let texts = json!([{"text": "A heron."}, {"text": "It is asleep."}]);
    // The post is the bytes that every caller of before writes, and its JSON the same.
    let mut post = post(&lab, texts);
    post.post.placing.thread = Some(root);
    assert_eq!(raw(&post), raw(&post.post));
    assert_eq!(json!(post), json!(post.post));
    let Posted { turn, .. } = lab.post_with(None, TURN_POST, &post);

    // Each read's answer is, to its last byte, the form it had before there were files.
    fn as_before<T: serde::Serialize + serde::de::DeserializeOwned>(bytes: &[u8]) {
        assert_eq!(raw(&decode::<T>(bytes)), bytes);
    }
    let read = ReadTurnArgs { room, turn };
    let own = lab.output(None, READ_TURN, &read);
    as_before::<TurnRead>(&own);
    as_before::<RoomPageWithSources>(&lab.output(None, READ_ROOM, &room_args(room)));
    type Thread = (Vec<TurnSeen>, Option<Id>, u64, Option<Moment>, bool);
    as_before::<Thread>(&lab.output(None, READ_THREAD, &thread_args(room, root)));
    type Replies = (Vec<TurnSeen>, Vec<QuoteStrip>, Option<Id>);
    as_before::<Replies>(&lab.output(None, READ_REPLIES, &replies_args(room, root)));
    let span: ReadSpanArgs =
        of_json(json!({"room":room,"after":root,"through":turn,"include_forks":false}));
    as_before::<Vec<TurnSeen>>(&lab.output(None, READ_SPAN, &span));
    assert!(lab.rows(&kinds::TURN_FILE).is_empty());

    // A file in another turn of the room changes nothing of this one.
    let picture = keep(&mut lab, here, None, None, PICTURE);
    look(&mut lab, None, picture);
    assert_eq!(lab.output(None, READ_TURN, &read), own);
}

#[test]
fn taking_the_part_out_ends_the_showing_and_leaves_the_file() {
    let mut lab = lab();
    let (here, bo, cy) = (lab.room.place, lab.person("Bo"), lab.person("Cy"));
    let picture = keep(&mut lab, here, Some(bo.key), None, PICTURE);
    let parts = json!([{"text": "One."}, {"file": picture}, {"text": "Two."}, {"file": picture}]);
    let Posted { turn, .. } = said(&mut lab, Some(bo.key), parts);
    let [first, second]: [FilePartSeen; 2] =
        shown(&mut lab, None, turn, &["One.", NAME, "Two.", NAME])
            .try_into()
            .unwrap();
    let read = request(lab.room.id, turn, first.part);
    let named = FileNamed {
        room: read.room,
        turn,
        part: read.part,
    };

    let refused = lab.refused(Some(cy.key), TURN_FILE_TAKE_OUT, &named);
    assert_eq!(refused, words::FILE_REFUSED);
    let taken: FileNamed = lab.done(Some(bo.key), TURN_FILE_TAKE_OUT, &named);
    assert_eq!(taken, named);
    for who in [None, Some(bo.key), Some(cy.key)] {
        shown(&mut lab, who, turn, &["One.", "Two.", NAME]);
        let refused = lab.refused(who, READ_TURN_FILE, &read);
        assert_eq!(refused, words::FILE_REFUSED);
    }
    let named = FileNamed {
        part: second.part,
        ..named
    };
    let _: FileNamed = lab.done(None, TURN_FILE_TAKE_OUT, &named);
    shown(&mut lab, None, turn, &["One.", "Two."]);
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
    assert_eq!(lab.projected(None, posted.turn).1.len(), 100);

    // Bounded in the garden alone, and each refusal names the key that would let the post through.
    let bound = |lab: &mut Lab, key, most| {
        let (place, value) = (SettingPlace::Project(project), Setting::Int(most));
        let slot = SlotValue { key, place, value };
        let set = lab.vault.owner_answer(SET, &slot, garden.place);
        lab.vault.done_or_confirmed(set, &SET);
    };
    let refused = |lab: &mut Lab, parts: Value, key: Name| {
        let post = post(lab, parts);
        let refused = proofs_host::refused(lab.call(None, TURN_POST, &post));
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
    assert_eq!(lab.projected(None, posted.turn).1.len(), 2);
}

#[test]
fn a_foreign_file_needs_a_copy_or_an_explicit_elsewhere_pin() {
    let mut lab = lab();
    let garden = lab.vault.start_project("garden", lab.room.place.world);
    let garden = lab.make_room(garden);
    let picture = keep(&mut lab, garden.place, None, None, PICTURE);
    let mut parts = json!([{"text": "Look."}, {"file": picture}]);
    let copy = pack_artifacts::verbs::COPY;
    for parts in [json!([{"file": picture}]), parts.clone()] {
        let ask = post(&lab, parts);
        let error = proofs_host::refused(lab.call(None, TURN_POST, &ask));
        assert_eq!(error.word, words::FILE_REFUSED);
        for way in [copy.as_str(), "\"elsewhere\": true"] {
            assert!(error.why.contains(way), "{error:?}");
        }
    }
    assert!(lab.page(None).turns.is_empty());
    parts[1]["elsewhere"] = json!(true);
    let input = post(&lab, parts);
    assert_eq!(of_json::<PostInput>(json!(input)), input);
    let Posted { turn, .. } = lab.post_with(None, TURN_POST, &input);
    readable(&mut lab, None, turn, &["Look.", NAME]);
}

#[test]
fn an_erase_of_the_turn_takes_its_file_parts_with_it_and_leaves_the_file() {
    let (mut lab, picture) = with_picture();
    let parts = json!([{"text": "Look."}, {"file": picture}, {"file": picture}]);
    let Posted { turn, .. } = said(&mut lab, None, parts);
    assert_eq!(lab.rows(&kinds::TURN_FILE).len(), 2);

    let turn = turn_row_key(lab.room.id, turn);
    lab.vault.erase(&turn, lab.room.place);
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
        let post = post(&lab, json!([{"text": "Look."}, {"file": wrong}]));
        let refused = lab.refused(None, TURN_POST, &post);
        assert_eq!(refused, words::FILE_REFUSED);
    }
    // The post reads no file of another place: there each read of the turn holds the pin against the version.
    let parts = json!([{"text": "Look."}, {"file": elsewhere}]);
    let Posted { turn, .. } = said(&mut lab, None, parts);
    unavailable(&mut lab, None, turn, &["Look.", "(withheld)"]);
}

#[test]
fn a_post_of_one_picture_and_no_text_is_a_turn_and_a_reader_of_the_room_reads_its_bytes() {
    let (mut lab, picture) = with_picture();
    let bo = lab.person("Bo");
    let posted = said(&mut lab, None, json!([{"file": picture}]));
    for who in [None, Some(bo.key)] {
        readable(&mut lab, who, posted.turn, &[NAME, ""]);
    }

    // It is answered as every turn is, by its last message, and an answer of a picture alone keeps what it quotes.
    let answer = lab.post(Some(bo.key), lab.answering(&posted, &[]), "A heron.");
    let quote = json!({"message": answer.messages[0], "start": 2, "end": 7});
    let parts = json!([{"text": "", "quote": quote}, {"file": picture}]);
    let Posted { turn, .. } = said(&mut lab, None, parts);
    shown(&mut lab, None, turn, &["", NAME]);
    let read = lab.read_turn(None, turn).turn.expect("the turn is shown");
    assert_eq!(json!(read.messages[0].row.quote), quote);
}

#[test]
fn a_post_with_no_part_at_all_is_refused_as_before() {
    let mut lab = lab();
    for parts in [json!([]), json!([{"text": ""}])] {
        let post = post(&lab, parts);
        let refused = lab.refused(None, TURN_POST, &post);
        assert_eq!(refused, words::NOTHING_TO_POST);
    }
    assert!(lab.page(None).turns.is_empty());
    // The word is for a post with nothing in it: one part with text is enough.
    let posted = said(&mut lab, None, json!([{"text": ""}, {"text": "Look."}]));
    shown(&mut lab, None, posted.turn, &["Look."]);
}

#[test]
fn a_narrowed_run_reads_a_kept_file_out_of_its_sight_as_withheld() {
    let (mut lab, runs) = lab_with_runs();
    let (here, studio) = (lab.room.place, world("studio"));
    let di = runner(&mut lab, studio);
    let picture = keep(&mut lab, studio, None, None, PICTURE);
    let turn = look(&mut lab, None, picture);
    // The agent reads the file, and so does a run of its own that holds the studio.
    shown(&mut lab, Some(di.key), turn, &["Look.", NAME]);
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
        let turn = look(&mut lab, None, picture);
        lab.vault.erase(&file_key(picture.file), at);
        for who in [None, Some(di.key)] {
            unavailable(&mut lab, who, turn, &["Look.", "(erased)"]);
        }
        let run = in_a_run(&mut lab, &runs, di, &[here, at], turn);
        assert_eq!(run, FileState::Erased);
    }
}

#[test]
fn a_file_that_was_deleted_and_not_erased_reads_withheld() {
    let (mut lab, picture) = with_picture();
    let turn = look(&mut lab, None, picture);
    lab.owner_placed(DELETE, lab.room.place, &file_key(picture.file));
    unavailable(&mut lab, None, turn, &["Look.", "(withheld)"]);
}

#[test]
fn a_post_that_continues_an_unfinished_turn_carries_a_file_part_and_the_turn_reads_with_it_in_order()
 {
    let (mut lab, first) = with_picture();
    let here = lab.room.place;
    let second = keep(&mut lab, here, None, None, b"it flew off");
    let begun = half(lab.to(&[]), "One.");
    let Posted { turn, .. } = lab.post_with(None, TURN_POST, &begun);
    let go_on = |lab: &mut Lab, parts: Value, end: End| {
        let mut post = post(lab, parts);
        post.post.placing.continues = Some(turn);
        post.post.end = end;
        lab.call(None, TURN_POST, &post)
    };
    let more = json!([{"file": first}, {"text": "Two."}]);
    done(go_on(&mut lab, more, End::Incomplete), &TURN_POST);
    // A picture alone goes on with the turn too, and ends it.
    let last = json!([{"file": second}]);
    done(go_on(&mut lab, last, End::Complete), &TURN_POST);

    let whole = ["One.", NAME, "Two.", NAME, ""];
    let given = shown(&mut lab, None, turn, &whole).into_iter();
    let given = given.map(|part| match part.file {
        FileState::Shown(facts) => facts.hash,
        other => panic!("shown: {other:?}"),
    });
    assert_eq!(given.collect::<Vec<_>>(), [first.hash, second.hash]);
    let over = go_on(&mut lab, json!([{"file": second}]), End::Complete);
    assert_eq!(word(over), words::LINK_REFUSED);
}

#[test]
fn framed_segments_reconnect_and_fall_back_in_message_order() {
    use pack_talk::turn_messages::Presentation;
    let mut lab = Lab::open();
    let stream = lab.begin(None, lab.to(&[]));
    let frame =
        |sequence, text: &str, fragment: &str, end| frame(stream, sequence, text, fragment, end);
    let append = |lab: &mut Lab, input: &StreamAppendInput| -> StreamProgress {
        lab.done(None, STREAM_APPEND, input)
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
        lab.refused(None, STREAM_FINISH, &finish),
        words::LINK_REFUSED
    );
    for bad in [
        frame(1, "other", "", false),
        frame(2, "ore", "broken", true),
    ] {
        assert_eq!(lab.refused(None, STREAM_APPEND, &bad), words::LINK_REFUSED);
    }
    let score_end = frame(2, "ore", &score[8..], true);
    let complete = append(&mut lab, &score_end);
    assert_eq!(complete.segments[1].text, "Score");
    assert_eq!(append(&mut lab, &score_end).segments, complete.segments);
    append(&mut lab, &frame(3, "Cloud moves", &drawing, true));
    let last = append(&mut lab, &frame(4, "After", "", true));
    assert_eq!(last.segments.len(), 4);
    let ended: StreamEnded = lab.done(None, STREAM_FINISH, &finish);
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

fn plan(component: &str, data: &str) -> String {
    json!({"pack":"studio","component":component,"version":1,
        "blocks":[{"start":0,"end":5,"data":data}]})
    .to_string()
}

fn frame(stream: Id, sequence: u32, text: &str, fragment: &str, end: bool) -> StreamAppendInput {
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

#[test]
fn incomplete_frames_keep_prose_and_discard_unvalidated_views_on_cancel_and_idle() {
    use pack_talk::turn_messages::Presentation;
    let score = plan("score", "staff");
    let plan: ViewPart = serde_json::from_str(&score).unwrap();
    for idle in [false, true] {
        let mut lab = Lab::open();
        if idle {
            lab.set(keys::STREAM_IDLE_AFTER, 30.into());
        }
        let quote = (!idle).then(|| {
            let anchor = lab.say(None, "anchor");
            QuoteArgs {
                message: anchor.messages[0],
                start: 0,
                end: 6,
            }
        });
        let mut recover = |quote, frames: &[(&str, &str, bool)], expected: &[&str]| {
            let placing = lab.to(&[]);
            let begin = StreamBeginArgs { placing, quote };
            let StreamSeen { stream, .. } = lab.done(None, STREAM_BEGIN, &begin);
            for (i, &(text, fragment, end)) in frames.iter().enumerate() {
                let input = frame(stream, i as u32, text, fragment, end);
                let _: StreamProgress = lab.done(None, STREAM_APPEND, &input);
            }
            let end = StreamEndArgs { stream };
            let turns = lab.rows(&kinds::TURN).len();
            if !expected.is_empty() {
                assert_eq!(lab.refused(None, STREAM_FINISH, &end), words::LINK_REFUSED);
            }
            if idle {
                let streams = lab.rows(&kinds::STREAM);
                let parts = lab.rows(&kinds::STREAM_PART);
                assert_eq!((streams.len(), parts.len()), (1, frames.len()));
                for _ in 0..2 {
                    let tick = lab.vault.tick_after(31_000);
                    assert!(tick.receipts.iter().any(|r| r.verb == STREAM_END_IDLE));
                    assert_eq!(lab.rows(&kinds::TURN).len(), turns);
                    if expected.is_empty() {
                        break;
                    }
                    assert!(lab.rows(&kinds::STREAM).keys().eq(streams.keys()));
                    assert_eq!(lab.rows(&kinds::STREAM_PART), parts);
                }
            }
            let posted = if idle && expected.is_empty() {
                None
            } else {
                let ended: StreamEnded = lab.done(None, STREAM_CANCEL, &end);
                ended.posted
            };
            assert!(lab.rows(&kinds::STREAM).is_empty());
            assert!(lab.rows(&kinds::STREAM_PART).is_empty());
            if expected.is_empty() {
                assert!(posted.is_none());
                assert_eq!(lab.rows(&kinds::TURN).len(), turns);
                return;
            }
            let posted = posted.unwrap();
            assert_eq!(posted.end, End::Incomplete);
            assert_eq!(posted.messages.len(), expected.len());
            let read = lab.read_turn(None, posted.turn);
            let seen = read.turn.as_ref().unwrap();
            assert_eq!(seen.end, End::Incomplete);
            assert_eq!(seen.messages[0].row.quote, quote);
            let texts: Vec<_> = seen
                .messages
                .iter()
                .map(|m| m.text.as_deref().unwrap())
                .collect();
            assert_eq!(texts, expected);
            let fallback = read.transcript(|_| false);
            assert_eq!(
                fallback.iter().map(|p| p.text).collect::<Vec<_>>(),
                expected
            );
            let rich = read.transcript(|v| v.pack == "studio" && v.version == 1);
            assert_eq!(rich.len(), expected.len());
            let score = expected.iter().position(|&text| text == "Score");
            assert_eq!(
                lab.rows(&kinds::TURN_VIEW).len(),
                usize::from(score.is_some())
            );
            for (i, part) in rich.iter().enumerate() {
                assert_eq!(part.text, expected[i]);
                if Some(i) == score {
                    assert!(matches!(part.presentation, Presentation::Render(_)));
                    let row = &read.turn_files[0].views[0].row;
                    assert_eq!(row.messages, [posted.messages[i]]);
                    assert_eq!(row.view, plan);
                } else {
                    assert!(matches!(part.presentation, Presentation::Text));
                }
            }
            let text = json!(rich).to_string();
            for bad in [r#"{\"bad"#, "not-json", "junk", "partial", "broken"] {
                assert!(!text.contains(bad), "{text}");
            }
        };
        recover(
            quote,
            &[
                ("a long answer ", r#"{"bad"#, false),
                ("keeps going", "not-json", false),
            ],
            &["a long answer keeps going"],
        );
        if idle {
            recover(
                None,
                &[
                    ("Score", &score, true),
                    ("Part ", r#"{"bad"#, false),
                    ("two", "junk", false),
                ],
                &["Score", "Part two"],
            );
        } else {
            recover(
                None,
                &[
                    ("Before", "", true),
                    ("Score", &score, true),
                    ("Tail ", r#"{"broken"#, false),
                    ("words", "", false),
                ],
                &["Before", "Score", "Tail words"],
            );
        }
        recover(None, &[("", "{partial", false)], &[]);
    }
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
    let mut reply = post(&lab, json!([{"text":"A comment, not a command"}]));
    reply.comment = Some(ViewAnchor {
        block: score.blocks[0],
        ..anchor
    });
    assert_eq!(
        lab.refused(Some(bo.key), TURN_POST, &reply),
        words::LINK_REFUSED
    );
    reply.comment = Some(anchor);
    let comment: Posted = lab.post_with(Some(bo.key), TURN_POST, &reply);
    let read = lab.read_turn(None, comment.turn);
    let source = &read.turn_files[0].comments[0];
    assert_eq!(source.source, anchor);
    assert_eq!(source.authors, [lab.owner, bo.person.0]);
    let replies: RepliesPage = lab.done(None, READ_REPLIES, &replies_args(room, posted.turn));
    assert_eq!(replies.replies.len(), 1);
    assert_eq!(replies.strips[0].text.as_deref(), Some("alpha"));
    lab.vault.machine.later(1000);
    let late = lab.vault.let_in("late", Some(place));
    lab.join_with(late.person.0, History::FromNow);
    lab.vault.machine.later(1000);
    // A new reply would show this quote to a reader outside its history window.
    assert_eq!(
        lab.refused(Some(bo.key), TURN_POST, &reply),
        words::LINK_REFUSED
    );
    for turn in [posted.turn, comment.turn] {
        let hidden = lab.read_turn(Some(late.key), turn);
        assert!(hidden.turn.is_none() && hidden.turn_files.is_empty());
        assert!(hidden.transcript(|_| true).is_empty());
    }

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
        let refused = proofs_host::refused(lab.call(Some(lead.key), TURN_CHOICE, &card));
        assert_eq!(refused.word, words::RELAY_BAD_OPTION);
        assert!(refused.why.contains(key.as_str()) && refused.why.contains(&seed.to_string()));
        let raise = Setting::Int(seed + 1);
        let denied = lab
            .vault
            .set_signed(Some(outside.key), key.clone(), raise.clone());
        assert_eq!(word(denied).as_str(), "grant.missing_power");
        let denied = lab.refused(Some(lead.key), TURN_CHOICE, &card);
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
    let mut post_ref = post(&lab, json!([{"text":"Considering this one"}]));
    post_ref.choice = pick.reanchor(posted.turn, view);
    let reference: Posted = lab.post_with(None, TURN_POST, &post_ref);
    let remark = lab.read_turn(None, reference.turn).turn.unwrap();
    assert_eq!(remark.row.answers, None);
    assert_eq!(
        remark.messages[0].row.quote.unwrap().message,
        posted.messages[0]
    );
    let mut press = post(&lab, json!([]));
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
            lab.refused(None, TURN_POST, &press),
            words::RELAY_BAD_OPTION
        );
    }
    assert!(lab.rows(&kinds::CHOICE_WINNER).is_empty());
    press.choice = Some(pick);
    let settled: Posted = lab.post_with(None, TURN_POST, &press);
    let answer = lab.read_turn(None, settled.turn).turn.unwrap();
    assert_eq!(answer.row.answers, Some(posted.messages[0]));
    assert_eq!(
        answer.messages[0].text.as_deref(),
        Some("pick-16: Option 16")
    );
    assert_eq!(lab.refused(None, TURN_POST, &press), words::RELAY_CLOSED);
    assert_eq!(lab.rows(&kinds::CHOICE_WINNER).len(), 1);
}
