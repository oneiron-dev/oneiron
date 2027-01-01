//! The query and the layout through the Gate, and an agent building for a project room.

use crate::set_up::{Fills, SHELF, drop_frame, home, kept, note, rows_in, section, step, vault};
use core_grant::Reach;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use forms_recall_ranking::{AskArgs, Reply};
use pack_context_board::forms::{
    BlockState, BuildCall, Frame, FrameAnswer, LayoutEdit, LayoutEdits, LayoutStaged, Part,
    RoomPin, RoomPinPutArgs, SectionView, ViewAsked, WhyOmitted,
};
use pack_context_board::layout::FOLD_NOTE_MAX_BYTES;
use pack_context_board::{kinds, verbs, words};
use proofs_host::program::{Home, read};
use proofs_host::refused;
use serde_json::json;

#[test]
fn memories_section_bounds_the_nested_recall_ask_by_both_start_settings() {
    use crate::fixtures::build;
    use core_pack_api::{ActInput, decls::setting::Value};
    use pack_context_board::keys;
    use proofs_host::{decode, openings::overlaid};
    use std::sync::{Arc, Mutex};

    for (rank, deadline, expected) in [
        (None, None, 5_000),
        (Some(12_000), None, 10_000),
        (Some(73), Some(150), 73),
        (Some(170), Some(59), 59),
        (Some(0), Some(59), 1),
    ] {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorder = seen.clone();
        let recall = pack_recall_ranking::declaration();
        let body = overlaid(
            &recall,
            pack_recall_ranking::body(),
            move |_, verb, _, _, input, _| {
                if *verb != pack_recall_ranking::verbs::ASK {
                    return None;
                }
                let ask: AskArgs = decode(&decode::<ActInput>(input).args);
                recorder.lock().unwrap().push(ask);
                Some(Ok(crate::support::answer(&Reply::default())))
            },
        );
        let build = build(pack_context_board::body()).with_pack(recall, body);
        let mut v = crate::support::installed(build);
        for (key, value) in [
            (keys::START_RANK_MS, rank),
            (keys::START_DEADLINE_MS, deadline),
        ] {
            if let Some(ms) = value {
                v.put_setting(key, Value::Int(ms));
            }
        }
        let mut args = step("orchard", Part::Query, None);
        args.message = Some("orchard".into());
        let _: Frame = v.owner(verbs::FRAME_BUILD, &args, home());
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].deadline_ms, Some(expected));
        assert_eq!(requests[0].inside, [home()]);
        assert_eq!(requests[0].question, "orchard");
    }
}

#[test]
fn board_frame_query_populates_memories_section_from_recall_ask() {
    let mut home = Home::with(&["notes", "recall", "board"]);
    home.never_ask();
    let notes = [
        ("Orchard", "Plant saffron by the old wall"),
        ("Saffron harvest", "Pick saffron at dawn"),
    ]
    .map(|(title, words)| {
        let made = home.note("observation", title, words, &[]);
        RowKey::by_id(TABLE_ENTITY, read(&made["note"]))
    });
    let mut args = step("harvest", Part::Query, None);
    args.message = Some("saffron".into());
    let ask = AskArgs {
        question: "saffron".into(),
        inside: vec![read(&home.place)],
        ..Default::default()
    };
    let ranked: Reply = read(&home.owner("recall.ask", json!(ask)));
    for key in notes {
        assert!(ranked.rows.iter().any(|row| row.key == key));
    }
    let built: Frame = read(&home.owner("board.frame.build", json!(args)));
    let peek: Frame = read(&home.owner("board.frame.peek", json!(args)));
    assert!(built.frame.is_some() && peek.frame.is_none());

    // A reader of the board without recall's power gets an explanation, not the words.
    let reader = home.seat("reader");
    home.give(reader.holder(), &["memory.read", "board.frame.peek"]);
    let call = BuildCall {
        plain: args,
        view: Some(ViewAsked {
            explain: true,
            ..Default::default()
        }),
    };
    let denied: FrameAnswer = read(&home.by(&reader, "board.frame.peek", json!(call)));
    assert!(denied.plain.query_text.is_none());
    assert_eq!(denied.plain.cut.sections_left_out, ["memories"]);
    let why = denied.view.unwrap().derivation.unwrap();
    assert!(why.blocks.iter().any(|block| {
        block.planned.path == ["memories".into()]
            && matches!(block.state, BlockState::Omitted(WhyOmitted::Refused(_)))
    }));

    home.stop();
    let stored = home.machine.stored_rows();
    for frame in [built, peek] {
        let section = frame
            .sections
            .iter()
            .find(|s| s.key == "memories")
            .expect("ranked memories");
        assert_eq!(section.part, Part::Query);
        assert_eq!(section.heading, "MEMORIES");
        assert!(!frame.state_text.contains("saffron"));
        let text = frame.query_text.expect("query text");
        assert_eq!(section.lines.len(), ranked.rows.len());
        for (line, row) in section.lines.iter().zip(&ranked.rows) {
            let (_, core) = stored.iter().find(|(key, _)| key == &row.key).unwrap();
            assert_eq!(line.row.as_ref(), Some(&row.key));
            assert_eq!(line.version, Some(core.version()));
            assert!(line.text.contains(&row.text.replace('\n', " ")));
            assert!(text.contains(&line.text));
        }
    }
}

#[test]
fn board_layout_set_accepts_and_renders_fold_note() {
    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    note(&mut vault, "plant the bulbs", home());
    let fold = |note| LayoutEdits {
        edits: vec![LayoutEdit::Fold {
            section: "shelf".into(),
            note: Some(note),
            keep: Vec::new(),
        }],
    };
    let long = fold("x".repeat(FOLD_NOTE_MAX_BYTES + 1));
    let error = refused(vault.owner_answer(verbs::LAYOUT_SET, &long, home()));
    assert_eq!(error.word, words::LAYOUT_REFUSED);
    let short = fold("short summary".into());
    let staged: LayoutStaged = vault.owner(verbs::LAYOUT_SET, &short, home());
    assert_eq!(staged.staged, 1);
    let args = step("folded", Part::State, Some(SHELF));
    let built: Frame = vault.owner(verbs::FRAME_BUILD, &args, home());
    vault.reopen();
    // A query in this vault has no recall pack. The folded state still stands.
    let query = step("after reopen", Part::Query, Some(SHELF));
    let peek: Frame = vault.owner(verbs::FRAME_PEEK, &query, home());
    assert_eq!(peek.cut.sections_left_out, ["memories"]);
    for frame in [&built, &peek] {
        let shelf = section(frame, "shelf");
        assert_eq!(shelf.view, SectionView::Folded);
        assert!(shelf.heading.contains("note: short summary"));
        assert!(frame.state_text.contains("note: short summary"));
        assert!(!frame.state_text.contains("plant the bulbs"));
    }

    drop_frame(&mut vault, &kept(&built));
    assert_eq!(rows_in(&mut vault, &kinds::FRAME), 0);
    for (verb, expected) in [
        (verbs::FRAME_PEEK, SectionView::Full),
        (verbs::FRAME_BUILD, SectionView::Folded),
    ] {
        let next: Frame = vault.owner(verb, &step("after drop", Part::State, Some(SHELF)), home());
        assert_eq!(section(&next, "shelf").view, expected);
    }
}

#[test]
fn board_frame_build_multi_project_agent_mixed_scope_regression() {
    let mut vault = vault(&[]);
    vault.never_ask_for_reversible_work();
    let a = vault.start_project("Orchard", home().world);
    let b = vault.start_project("Foundry", home().world);
    let agent = vault.let_in_agent("resident", Some(a));
    let personal = Place {
        facet: Axis::One(agent.person.0),
        ..home()
    };
    for place in [b, personal] {
        vault.give(
            Holder::person(agent.person),
            Some(roles::MEMBER),
            &[],
            Reach::At(place),
        );
    }
    vault.seat_on_project(a, agent.person);
    vault.seat_on_project(b, agent.person);
    let local = vault.let_in("orchard keeper", Some(a));
    let room = vault.make_room(a, &[agent.person, local.person]);
    vault.make_room(b, &[agent.person]);
    vault.make_room(personal, &[agent.person]);

    // The resident can read all three. Only the first pin is fit for the whole room.
    let shared = note(&mut vault, "prune the orchard", a);
    let private = note(&mut vault, "foundry inventory", b);
    let diary = note(&mut vault, "personal diary", personal);
    for (row, reason) in [
        (&shared, "garden"),
        (&private, "bronze"),
        (&diary, "private"),
    ] {
        let pin = RoomPinPutArgs {
            room,
            row: row.clone(),
            reason: reason.into(),
        };
        let _: RoomPin = vault.owner(verbs::ROOM_PIN_PUT, &pin, a);
    }
    let args = step("resident builds in Orchard", Part::State, None);
    let frame: Frame = vault.done_by(Some(agent.key), verbs::FRAME_BUILD, &args, a);
    assert!(!frame.none && frame.frame.is_some());
    assert!(frame.cut.sections_left_out.is_empty());
    let pins = frame.sections.iter().find(|s| s.key == "pins").unwrap();
    assert_eq!((pins.total, pins.lines.len()), (1, 1));
    assert_eq!(pins.lines[0].row.as_ref(), Some(&shared));
    assert!(pins.lines[0].version.is_some());
    assert!(frame.state_text.contains("prune the orchard"));
    for secret in ["foundry inventory", "personal diary", "bronze", "private"] {
        assert!(!frame.state_text.contains(secret), "leaked {secret}");
    }
    for line in frame.sections.iter().flat_map(|section| &section.lines) {
        assert_ne!(line.row.as_ref(), Some(&private));
        assert_ne!(line.row.as_ref(), Some(&diary));
    }
}
