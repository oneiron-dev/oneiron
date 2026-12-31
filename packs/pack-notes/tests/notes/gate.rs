//! The life of a note, a pad and an archive, and who is shown what of them.

use crate::laboratory::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::BlobHash;
use pack_context_board::forms::{BuildArgs, Frame, Part};
use pack_context_board::verbs::FRAME_PEEK;
use pack_notes::forms::*;
use pack_notes::note_kinds::{Level, Retention};
use pack_notes::{PACK, jobs, keys, kinds, verbs, words};
use proofs_host::{Build, done, refused};

const TEXT: &str = "water the seedlings before noon";

#[test]
fn an_archived_note_is_out_of_the_lists_and_the_search_and_back_after_notes_restore_and_a_seal_is_set_once()
 {
    let mut n = Notes::open();
    let origin = Some(b"transcript 1".to_vec());
    let landing = CreateArgs {
        origin,
        ..note("handoff", "Shift", TEXT)
    };
    let id = n.write(None, &landing);
    n.v.reopen();
    assert_eq!(
        n.write(None, &landing),
        id,
        "the same origin is the same note"
    );
    for _ in 0..2 {
        assert_eq!(n.status(None, verbs::SEAL, id), Status::Sealed);
    }
    assert_eq!(n.status(None, verbs::ARCHIVE, id), Status::Archived);
    assert!(n.listed(None).is_empty() && n.found(None, "seedlings").is_empty());
    let archived = refused(n.v.owner_answer(verbs::BRIEF_VIEW, &named(id), home()));
    assert_eq!(archived.word, words::ARCHIVED);
    assert!(archived.why.contains(verbs::ARCHIVED_VIEW.as_str()));
    let view: BriefView = n.call(None, verbs::ARCHIVED_VIEW, &named(id));
    assert_eq!(
        (view.note.status, view.text.as_str()),
        (Status::Archived, TEXT)
    );
    assert_eq!(n.status(None, verbs::RESTORE, id), Status::Sealed);
    assert_eq!(n.listed(None), [id]);
}

#[test]
fn restore_returns_active_and_sealed_notes_to_every_list_before_tick() {
    let mut n = Notes::open();
    let active = n.write(None, &locked("diary", "Morning", TEXT));
    let sealed = n.write(None, &note("diary", "Evening", TEXT));
    n.status(None, verbs::SEAL, sealed);
    let before: Vec<NoteSeen> = n.call(None, verbs::LIST, &ListArgs::default());
    assert_eq!(before.len(), 2);
    for id in [active, sealed] {
        n.status(None, verbs::ARCHIVE, id);
    }
    assert!(n.listed(None).is_empty());
    assert_eq!(n.status(None, verbs::RESTORE, sealed), Status::Sealed);
    assert_eq!(n.status(None, verbs::RESTORE, active), Status::Active);
    for args in [
        ListArgs::default(),
        ListArgs {
            count: Some(10),
            ..ListArgs::default()
        },
        ListArgs {
            kind: Some("diary".into()),
            include_above: true,
            ..ListArgs::default()
        },
    ] {
        let after: Vec<NoteSeen> = n.call(None, verbs::LIST, &args);
        assert_eq!(after, before);
    }
}

#[test]
fn default_and_approved_lists_match_a_full_scan_without_reading_the_vault() {
    use core_pack_api::rows::scope::Moment;
    use proofs_host::rows_read;
    use std::time::{Duration, Instant};

    let mut n = Notes::open();
    let other = Some(n.member("Bea"));
    let mut approved = Vec::new();
    for i in 0..2_000 {
        let kind = if i % 2 == 0 {
            "observation"
        } else {
            "research"
        };
        let mut entry = note(kind, &format!("Plot {i}"), TEXT);
        entry.tags.push(format!("bed-{}", i % 7));
        n.write(None, &entry);
        if i % 500 == 0 {
            let rule = n.write(None, &note("conduct", "Rule", TEXT));
            n.status(None, verbs::APPROVE, rule);
            approved.push(rule);
        }
    }
    n.write(None, &note("conduct", "Draft", TEXT));
    let mine = n.write(None, &locked("diary", "Mine", TEXT));
    n.write(other, &locked("diary", "Hers", TEXT));
    let mut start = note("observation", "Start", TEXT);
    start.tags.push("start-map".into());
    n.write(None, &start);

    // At the whole world, reaching above it adds no place. Adding `since` at the
    // beginning of time forces the exhaustive path without excluding a single note.
    let plain = ListArgs::default();
    let conduct = ListArgs {
        kind: Some("conduct".into()),
        approved_only: true,
        include_above: true,
        ..ListArgs::default()
    };
    for args in [plain, conduct] {
        let scan = ListArgs {
            include_above: true,
            since: Some(Moment(0)),
            count: Some(64),
            ..args.clone()
        };
        let expected: Vec<NoteSeen> = n.call(None, verbs::LIST, &scan);
        if args.approved_only {
            let ids: Vec<_> = expected.iter().map(|item| item.note).collect();
            assert_eq!(ids, approved.iter().rev().copied().collect::<Vec<_>>());
        } else {
            assert_eq!(expected.len(), 64);
            assert_eq!(expected[0].note, mine);
        }

        // The Store counter is process-wide. Take the minimum across repeated calls
        // to exclude unrelated reads by concurrent tests and scheduling stalls.
        let mut rows = u64::MAX;
        let mut elapsed = Duration::MAX;
        for _ in 0..5 {
            let before = rows_read();
            let start = Instant::now();
            let page: Vec<NoteSeen> = n.call(None, verbs::LIST, &args);
            elapsed = elapsed.min(start.elapsed());
            rows = rows.min(rows_read() - before);
            assert_eq!(page, expected);
        }
        let budget = 256 + 32 * expected.len() as u64;
        eprintln!("{:?}: {rows} rows in {elapsed:?}", args.kind);
        assert!(rows < budget, "{:?}: {rows} rows read", args.kind);
        let ms = if cfg!(debug_assertions) { 50 } else { 15 };
        assert!(
            elapsed < Duration::from_millis(ms),
            "{:?}: {elapsed:?}",
            args.kind
        );
    }
}

#[test]
fn named_origin_replay_reports_standing_note_bytes_not_retry_input_bytes() {
    let mut n = Notes::open();
    let mut landing = CreateArgs {
        origin: Some(b"transcript".to_vec()),
        ..note("handoff", "Shift", TEXT)
    };
    let note = n.write(None, &landing);
    let edit = EditArgs {
        note,
        text: "café at noon".into(),
    };
    let standing: Edited = n.call(None, verbs::EDIT, &edit);

    landing.text = "retry".into();
    let replay: Created = n.call(None, verbs::CREATE, &landing);
    assert_eq!((replay.note, replay.pin), (note, standing.pin));
    assert_eq!(replay.bytes, edit.text.len() as u64);
}

#[test]
fn own_pad_refuses_when_document_read_is_unavailable_while_allowing_empty_pad() {
    use core_pack_api::rows::memory::{EntityId, document_op_key};
    use core_pack_api::rows::readers::Readers;

    let mut n = Notes::open();
    let writer = Some(n.member("Bea"));
    let opened: PadState = n.call(writer, verbs::PAD_OPEN, &PadOpenArgs { run: id("run") });
    let pad = opened.pad;
    let line = PadLineArgs {
        pad,
        text: TEXT.into(),
        mark: None,
        pin: false,
    };
    let written: PadState = n.call(writer, verbs::PAD_LINE, &line);
    assert_eq!(written.lines, 1);

    // Withhold just the document's latest edit, not the pad's own row.
    let pin = n.view(writer, pad).note.pin.unwrap();
    let edit = document_op_key(EntityId(pad), pin);
    n.v.hold_rows(&[edit], Readers::named([]));
    assert!(n.listed(writer).contains(&pad));
    assert_eq!(n.no(writer, verbs::PAD_LINE, &line), words::NO_SUCH_NOTE);
    let mark = PadMarkArgs {
        pad,
        line: 0,
        mark: Some(Mark::Keep),
        pin: false,
    };
    assert_eq!(n.no(writer, verbs::PAD_MARK, &mark), words::NO_SUCH_NOTE);
}

/// A pad's lines are marked in place, shown on the board with the newest whole, and handed to a review once it is
/// sealed without its scratch. A locked pad is its writer's alone, on the board and off it.
#[test]
fn a_pad_takes_a_keep_a_scratch_and_an_unmarked_line_and_the_filler_of_board_section_answers_the_newest_lines_whole_and_after_its_seal_notes_review_next_gives_the_keep_line_and_the_unmarked_line_and_not_the_scratch_line()
 {
    const KEEP: &str = "remember the frost date in april";
    const SCRATCH: &str = "maybe ask about mulch";
    const PLAIN: &str = "the beans need a taller fence";
    let board = pack_context_board::declaration();
    let mut n = Notes::beside(Build::default().with_pack(board, pack_context_board::body()));
    let (bea, cal) = (n.member("Bea"), n.member("Cal"));
    let open = |n: &mut Notes, who, run: &str| -> PadState {
        n.call(who, verbs::PAD_OPEN, &PadOpenArgs { run: id(run) })
    };
    let line = |pad, text: &str, mark| {
        let (text, pin) = (text.into(), false);
        PadLineArgs {
            pad,
            text,
            mark,
            pin,
        }
    };
    let pad = open(&mut n, None, "run").pad;
    assert_eq!(open(&mut n, None, "run").pad, pad, "one pad a run");
    for (text, mark) in [(KEEP, Some(Mark::Keep)), (SCRATCH, None), (PLAIN, None)] {
        let _: PadState = n.call(None, verbs::PAD_LINE, &line(pad, text, mark));
    }
    let mark = Some(Mark::Scratch);
    let _: PadState = n.call(
        None,
        verbs::PAD_MARK,
        &PadMarkArgs {
            pad,
            line: 1,
            mark,
            pin: false,
        },
    );
    let recall = |pad, query: &str| PadRecallArgs {
        pad,
        query: query.into(),
    };
    let recalled: PadRecalled = n.call(Some(bea), verbs::PAD_RECALL, &recall(pad, "fence beans"));
    assert_eq!(recalled.lines, [(2, PLAIN.to_string())]);
    assert_eq!(
        n.no(Some(bea), verbs::PAD_LINE, &line(pad, "another's", None)),
        words::NO_SUCH_NOTE
    );

    n.v.put_setting(keys::PAD_NEWEST_WHOLE, Value::Int(2));
    n.v.put_setting(keys::PAD_FOLD_WORDS, Value::Int(3));
    let shown = |n: &mut Notes, who, run: &str| -> Vec<String> {
        let build = BuildArgs {
            run: id(run),
            step: id("step"),
            turn: None,
            part: Part::State,
            message: None,
            budget_tokens: None,
            base: None,
            filler: Some(PACK),
        };
        let frame: Frame = n.call(who, FRAME_PEEK, &build);
        let own = frame
            .sections
            .into_iter()
            .filter(|section| section.key == PACK.as_str());
        own.flat_map(|section| section.lines)
            .map(|line| line.text)
            .collect()
    };
    let lines = shown(&mut n, None, "run");
    let at = |text: &str| lines.iter().position(|line| line.contains(text));
    assert!(
        at("remember the frost…") < at(SCRATCH) && at(SCRATCH) < at(PLAIN),
        "{lines:?}"
    );
    assert!(at("remember the frost…").is_some() && at(KEEP).is_none());

    n.v.put_setting(keys::KIND_LEVEL, Value::Text("writer_only".into()));
    let hers = open(&mut n, Some(bea), "her run").pad;
    let _: PadState = n.call(
        Some(bea),
        verbs::PAD_LINE,
        &line(hers, "her own line", None),
    );
    n.v.put_setting(keys::KIND_LEVEL, Value::Text("kind".into()));
    let sees = |n: &mut Notes, who| shown(n, who, "her run").concat().contains("her own line");
    assert!(sees(&mut n, Some(bea)) && !sees(&mut n, Some(cal)));
    for who in [Some(cal), None] {
        assert_eq!(
            n.no(who, verbs::PAD_RECALL, &recall(hers, "line")),
            words::NO_SUCH_NOTE
        );
    }

    let next = |n: &mut Notes| -> Vec<NoteForReview> {
        n.call(None, verbs::REVIEW_NEXT, &ReviewNextArgs::default())
    };
    let review = |text_read, verdict| {
        let (note, importance, topic) = (pad, 3, None);
        ReviewArgs {
            note,
            text_read,
            verdict,
            importance,
            topic,
        }
    };
    assert!(next(&mut n).is_empty());
    let unread = review(id("a text nobody was given"), Verdict::Extract);
    assert_eq!(
        n.no(None, verbs::REVIEW_RECORD, &unread),
        words::REFUSED_BY_RULE
    );
    n.status(None, verbs::SEAL, pad);
    assert_eq!(
        n.no(None, verbs::PAD_LINE, &line(pad, "one more", None)),
        words::SEALED
    );
    let [given] = &next(&mut n)[..] else {
        panic!("the sealed pad alone")
    };
    let text = given.parts.concat();
    assert_eq!((given.note, given.mode), (pad, ReadMode::SealedPad));
    assert!(text.contains(PLAIN) && !text.contains(SCRATCH));
    let kept = given
        .keep
        .iter()
        .map(|(from, to)| &text[*from as usize..*to as usize]);
    assert_eq!(kept.collect::<Vec<_>>(), [KEEP]);
    assert_eq!(
        n.no(None, verbs::REVIEW_RECORD, &unread),
        words::REFUSED_BY_RULE
    );
    for verdict in [Verdict::Extract, Verdict::Skip] {
        let _: NoteNamed = n.call(
            None,
            verbs::REVIEW_RECORD,
            &review(given.text_read, verdict),
        );
        assert!(next(&mut n).is_empty() && n.rows(kinds::REVIEW) == 1);
    }
}

/// Past its kind's days a note is archived, once; long after that it is proposed for deletion, unless somebody read
/// it from the archive since. A proposal names a title only to who would be shown it, and no job deletes.
#[test]
fn after_a_close_a_reopen_and_a_tick_notes_age_archives_a_handoff_past_60_days_once_and_it_is_out_of_notes_find_and_back_in_the_lists_after_notes_restore_and_notes_tombstone_review_marks_its_proposal_once_and_deletes_nothing()
 {
    let mut n = Notes::open();
    let bea = n.member("Bea");
    let proposed = verbs::TOMBSTONE_PROPOSED;
    n.v.give(
        Holder::person(bea.person),
        None,
        &[proposed.clone()],
        Reach::At(home()),
    );
    let lasting = n.write(None, &note("observation", "Garden", TEXT));
    let forgotten = n.write(None, &note("handoff", "Shift", TEXT));
    let read = n.write(None, &note("handoff", "Keys", "the shed key"));
    let aging = |note: CreateArgs| {
        let (retention, archive_after_days) = (Some(Retention::ArchiveAfterDays), Some(60));
        let overrides = Overrides {
            retention,
            archive_after_days,
            ..note.overrides
        };
        CreateArgs { overrides, ..note }
    };
    let hers = n.write(Some(bea), &aging(locked("diary", "Tuesday", "i doubt it")));
    let by_name = note("observation", "By name", "the cellar key");
    let by_name = n.write(None, &aging(at_level(Level::ExplicitOnly, by_name)));
    let not_archived = n.no(None, verbs::ARCHIVED_VIEW, &named(read));
    assert_eq!(not_archived, words::REFUSED_BY_RULE);

    n.days(59);
    assert_eq!(n.listed(None).len(), 3);
    n.v.reopen();
    n.days(8);
    assert_eq!(n.found(None, "seedlings"), [lasting]);
    n.days(8);
    assert_eq!(n.rows(kinds::AGED), 4, "each once");
    assert_eq!(n.no(None, verbs::BRIEF_VIEW, &named(read)), words::ARCHIVED);
    assert_eq!(n.rows(kinds::READ_RECORD), 0);
    let _: BriefView = n.call(None, verbs::ARCHIVED_VIEW, &named(read));
    assert_eq!(n.rows(kinds::READ_RECORD), 1);

    n.days(125);
    // By hand once more: what the job did not reach yet, and then nothing twice.
    let _: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});
    let again: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});
    assert_eq!(again, 0);
    let mut titles = |who| {
        let all: Vec<Proposed> = n.call(who, proposed.clone(), &Nothing {});
        let mut all: Vec<_> = all.into_iter().map(|one| (one.note, one.title)).collect();
        all.sort();
        all
    };
    let mut the_owners = vec![
        (forgotten, Some("Shift".to_string())),
        (hers, None),
        (by_name, None),
    ];
    the_owners.sort();
    assert_eq!(titles(None), the_owners);
    assert!(titles(Some(bea)).contains(&(hers, Some("Tuesday".into()))));
    assert!(n.v.open_asks().is_empty());
    let view: BriefView = n.call(None, verbs::ARCHIVED_VIEW, &named(forgotten));
    assert_eq!(view.text, TEXT, "no job deletes");
    assert_eq!(n.status(None, verbs::RESTORE, forgotten), Status::Active);
    n.days(8);
    assert_eq!(
        n.listed(None),
        [forgotten, lasting],
        "its days count from the restore"
    );
}

/// The artifacts pack reads a note through this pack's entries: its one version, and its lines as units.
#[test]
fn the_artifacts_pack_reads_a_note_as_an_artifact_through_this_packs_entries_its_one_version_and_its_lines_as_units()
 {
    use pack_artifacts::forms::{ArtifactAsked, Unit, VersionAsked, VersionSeen};
    let artifacts = pack_artifacts::declaration();
    let mut n = Notes::beside(Build::default().with_pack(artifacts, pack_artifacts::body()));
    let filler = |kind: Name, pack| (kind.to_string(), Value::Name(pack));
    let fillers = [
        filler(pack_artifacts::kinds::FILE, pack_artifacts::PACK),
        filler(kinds::NOTE, PACK),
    ];
    n.v.put_setting(
        pack_artifacts::keys::KIND_FILLERS,
        Value::Map(fillers.into()),
    );
    let text = "compost warms the beds\nmulch keeps them damp";
    let artifact = key(n.write(None, &note("research", "Soil", text)));
    let asked = ArtifactAsked {
        artifact: artifact.clone(),
    };
    let versions: Vec<VersionSeen> = n.call(None, pack_artifacts::verbs::VERSIONS, &asked);
    let [one] = &versions[..] else {
        panic!("{versions:?}")
    };
    assert_eq!(
        (one.number, one.name.as_str(), one.hash),
        (1, "Soil.md", BlobHash::of(text.as_bytes()))
    );
    let units = VersionAsked {
        artifact,
        version: 1,
    };
    let units: Vec<Unit> = n.call(None, pack_artifacts::verbs::UNITS, &units);
    let units: Vec<_> = units.into_iter().filter_map(|unit| unit.text).collect();
    assert_eq!(units, text.lines().collect::<Vec<_>>());
}

/// The erase takes a locked note's words, seal and review with the pack switched off; no read of it, not the
/// Owner's either, is kept, and a member with the power to read diaries is not given it.
#[test]
fn with_the_body_switched_off_an_erase_of_a_note_takes_its_words_its_seal_and_its_review_from_every_stored_row_and_no_kept_answer_of_a_read_holds_its_words()
 {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let (bea, cal) = (n.member("Bea"), n.member("Cal"));
    n.v.give(
        Holder::person(cal.person),
        None,
        &[verbs::DIARY_READ],
        Reach::At(home()),
    );
    let id = n.write(
        Some(bea),
        &locked("reflection", "Pantry", "quince marmalade"),
    );
    n.status(Some(bea), verbs::SEAL, id);
    let owed: Vec<NoteForReview> = n.call(None, verbs::REVIEW_NEXT, &ReviewNextArgs::default());
    let text_read = owed.iter().find(|one| one.note == id).unwrap().text_read;
    let (verdict, importance, topic) = (Verdict::Skip, 1, None);
    let review = ReviewArgs {
        note: id,
        text_read,
        verdict,
        importance,
        topic,
    };
    let _: NoteNamed = n.call(None, verbs::REVIEW_RECORD, &review);
    assert_eq!(n.found(Some(bea), "marmalade"), [id]);
    let read = DiaryReadArgs {
        note: id,
        reason: "an audit".into(),
    };
    assert_eq!(
        n.no(Some(cal), verbs::DIARY_READ, &read),
        words::NO_SUCH_NOTE
    );
    let told: DiaryRead = n.call(None, verbs::DIARY_READ, &read);
    assert_eq!(told.text, "quince marmalade");
    assert!(
        n.holding("quince marmalade")
            .iter()
            .all(|table| table.starts_with("memory."))
    );
    assert!(n.holding("an audit").is_empty());
    let rows =
        |n: &mut Notes| [kinds::SEAL, kinds::REVIEW, kinds::READ_RECORD].map(|table| n.rows(table));
    assert_eq!(rows(&mut n), [1, 1, 0]);
    let off = core_pack::verbs::SWITCH_OFF;
    done(
        n.v.owner_answer(off.clone(), &PACK, core_vault::log::log_place()),
        &off,
    );
    n.v.erase(&key(id), home());
    assert!(n.holding("marmalade").is_empty() && n.holding("Pantry").is_empty());
    assert_eq!(rows(&mut n), [0; 3]);
}

/// Good defaults B9 (28 Dec 2026): a `notes.list` that names no count gives `notes.list.count_default` notes (64 as
/// it ships), the newest first, and no list gives more than `notes.list.count_max` (512 as it ships), whatever count
/// it names; a list by `since` that names no count is cut at the most. Here both keys are set small, as an Owner may.
#[test]
fn a_list_with_no_count_is_cut_at_the_default_and_no_list_passes_the_most() {
    use core_pack_api::base::fingerprint::Id;
    let mut n = Notes::open();
    let declared = pack_notes::declaration();
    let default_of = |key: &Name| {
        declared
            .keys
            .iter()
            .find(|k| &k.name == key)
            .map(|k| k.default.clone())
    };
    assert_eq!(
        default_of(&keys::LIST_COUNT_DEFAULT),
        Some(Value::Int(64)),
        "64 as it ships"
    );
    assert_eq!(
        default_of(&keys::LIST_COUNT_MAX),
        Some(Value::Int(512)),
        "512 as it ships"
    );
    let ids: Vec<Id> = (0..7)
        .map(|i| {
            n.write(
                None,
                &note("observation", &format!("Note {i}"), &format!("{TEXT} {i}")),
            )
        })
        .collect();
    assert_eq!(
        n.listed(None).len(),
        7,
        "seven notes are under the default of 64"
    );

    n.v.put_setting(keys::LIST_COUNT_DEFAULT, Value::Int(3));
    n.v.put_setting(keys::LIST_COUNT_MAX, Value::Int(5));
    let listed = n.listed(None);
    assert_eq!(listed.len(), 3, "no count: the default");
    assert!(
        listed.iter().all(|note| ids.contains(note)),
        "the cut keeps notes of the place: {listed:?}"
    );
    let distinct: std::collections::BTreeSet<Id> = listed.iter().cloned().collect();
    assert_eq!(distinct.len(), 3, "each note once");
    let asked = |n: &mut Notes, args: ListArgs| -> usize {
        let seen: Vec<NoteSeen> = n.call(None, verbs::LIST, &args);
        seen.len()
    };
    assert_eq!(
        asked(
            &mut n,
            ListArgs {
                count: Some(2),
                ..ListArgs::default()
            }
        ),
        2,
        "a count under the most is kept"
    );
    assert_eq!(
        asked(
            &mut n,
            ListArgs {
                count: Some(500),
                ..ListArgs::default()
            }
        ),
        5,
        "a count past the most is cut at it"
    );
    let since = ListArgs {
        since: Some(core_pack_api::rows::scope::Moment(0)),
        order: Some(ListOrder::Edited),
        ..ListArgs::default()
    };
    assert_eq!(
        asked(&mut n, since),
        5,
        "a list by since that names no count is cut at the most"
    );
    let since_written = ListArgs {
        since: Some(core_pack_api::rows::scope::Moment(0)),
        ..ListArgs::default()
    };
    assert_eq!(asked(&mut n, since_written), 5, "in either order");
    let kind = ListArgs {
        kind: Some("observation".into()),
        ..ListArgs::default()
    };
    assert_eq!(
        asked(&mut n, kind),
        3,
        "a list of one kind takes the default too"
    );
}

#[test]
fn list_reads_heads_not_the_operations_and_skips_bookkeeping_before_kind_settings() {
    use core_gate::{CallId, CallReq, PureReadOutcome, Times};
    use core_pack_api::document::{DocumentId, TextChange, Version};
    use core_pack_api::rows::memory::{EntityId, Source, WriteContext};
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::{ActInput, Answer};
    use proofs_host::openings::overlaid;
    use std::sync::{Arc, Mutex};

    // Batch the fixture's edits under the owning pack, one commit per note.
    // Each TextChange becomes a separate operation. Reads use the real body.
    let decl = pack_notes::declaration();
    let kind_decl = decl
        .kinds
        .iter()
        .find(|k| k.name == kinds::NOTE)
        .unwrap()
        .clone();
    let body = overlaid(
        &decl,
        pack_notes::body(),
        move |_, verb, cx, view, input, core| {
            if *verb != verbs::EDIT {
                return None;
            }
            let frame: ActInput = proofs_host::decode(input);
            let args: EditArgs = proofs_host::decode(&frame.args);
            let document = DocumentId::head(EntityId(args.note));
            let memory = core.memory();
            let read = memory.read_at(view, document, None).unwrap();
            let writer = memory.writer().unwrap();
            let cx = WriteContext { writer, at: cx.at };
            let changes = (1..=201)
                .map(|at| TextChange {
                    from: read.cursor(at),
                    to: read.cursor(at),
                    insert: args.text.clone(),
                })
                .collect();
            let (version, batch) = memory
                .edit(
                    view,
                    &kind_decl,
                    &cx,
                    document,
                    &read.version,
                    changes,
                    Source::UserStated,
                    &[],
                )
                .unwrap();
            Some(Ok(Answer {
                batch,
                output: postcard::to_allocvec(&version).unwrap(),
                ..Answer::default()
            }))
        },
    );
    let mut n = Notes::with_body(Build::default(), body);
    n.v.start_project("North", home().world);
    n.v.start_project("South", home().world);
    let mut expected = Vec::new();
    for i in 0..64 {
        let entry = note("observation", &format!("Plot {i}"), &"a".repeat(201));
        let note = n.write(None, &entry);
        let edit = EditArgs {
            note,
            text: "b".into(),
        };
        let after: Version = n.call(None, verbs::EDIT, &edit);
        let full = n.view(None, note);
        assert_eq!(full.text.len(), 402);
        assert_eq!(full.version, Some(after.clone()));
        assert_eq!(full.note.version, full.version);
        assert_eq!(full.note.pin, after.pin());
        expected.push(full.note);
    }
    let docs = Name::new("memory.document");
    assert!(n.rows(docs.clone()) >= 64 * 202);
    let _: KindNamed = n.call(None, verbs::KIND_REGISTER, &kind("memo", Level::Vault));
    let registered: Vec<KindSeen> = n.call(None, verbs::KINDS, &());
    let skipped = registered
        .into_iter()
        .find(|k| k.kind == "memo")
        .unwrap()
        .key
        .unwrap();
    for i in 0..101 {
        let mut start = note("memo", &format!("Start {i}"), TEXT);
        start.tags.push("start-map".into());
        n.write(None, &start);
    }
    expected.sort_by(|a, b| b.written.cmp(&a.written).then_with(|| a.note.cmp(&b.note)));
    let at = Moment(n.v.now());
    let times = Times {
        authority: at,
        recording: at,
    };
    let call = CallId::of(&[b"flat list"]);
    let req = CallReq {
        call,
        verb: verbs::LIST,
        place: home(),
        for_whom: None,
        input: proofs_host::frame(postcard::to_allocvec(&ListArgs::default()).unwrap()),
        presented: n.v.host().gate().present_signing_key(call, times).unwrap(),
    };
    let trace = Arc::new(Mutex::new(Default::default()));
    let result =
        n.v.host()
            .gate()
            .read_handle()
            .try_call_pure_read(&req, times, Some(trace.clone()));
    let PureReadOutcome::Done { output, .. } = result else {
        panic!("{result:?}")
    };
    let page: Vec<NoteSeen> = proofs_host::decode(&output);
    assert_eq!(page.len(), expected.len());
    for (listed, full) in page.iter().zip(&expected) {
        assert_eq!(listed, full);
    }
    let trace = trace.lock().unwrap();
    let heads = Name::new("memory.index.doc_head");
    assert!(
        trace.tables.contains(&heads)
            || trace.keys.iter().filter(|k| k.table == heads).count() == 64
    );
    assert!(!trace.whole && !trace.tables.contains(&docs));
    assert!(!trace.keys.iter().any(|key| key.table == docs));
    assert!(!trace.prefixes.iter().any(|(table, _)| *table == docs));
    assert!(!trace.ranges.iter().any(|(table, _, _)| *table == docs));
    assert!(!trace.keys.contains(&skipped));
}
