//! A reader's own view in a real vault: when an edit of it is shown, where its blocks stand, and what a kept frame says
//! of why it was as it was. (A block of tasks, a program and the record of a model call are read with the packs that
//! hold them, in `hosts/home/tests/context_definition.rs`.)

use crate::set_up::{elsewhere, home, note, owner_confirming, owner_sets, run, step, vault};
use core_gate::core_body::part_a::setting;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::definition::{Block, BlockKind, Edit, Field, FieldValue, Placement, Size};
use core_pack_api::rows::scope::{Axis, Location};
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{
    BlockState, BuildArgs, BuildCall, Dropped, Explain, FrameAnswer, FrameReadCall, FrameRef,
    LayoutCall, LayoutEdits, LayoutStaged, Part, PinArgs, Pinned, Select, ViewAsked, ViewEdits,
};
use pack_context_board::{keys, verbs};
use proofs_host::{Vault, refused};

/// A block of the reader's own words.
fn words(id: &str, text: &str) -> Block {
    Block::new(id, BlockKind::Text).with(FieldValue::Text(text.to_owned()))
}

fn first(block: Block) -> Edit {
    Edit::Put { block, after: None }
}

fn edited(vault: &mut Vault, edits: Vec<Edit>) -> u32 {
    let edits = ViewEdits {
        select: Select::Turn,
        edits,
    };
    let asked = LayoutCall {
        plain: LayoutEdits { edits: Vec::new() },
        view: Some(edits),
    };
    let staged: LayoutStaged = vault.owner(verbs::LAYOUT_SET, &asked, home());
    staged.staged
}

fn asked(name: &str, turn: &RowKey) -> BuildArgs {
    BuildArgs {
        turn: Some(turn.clone()),
        ..step(name, Part::State, None)
    }
}

/// The frame of a step in `turn`, kept or only looked at, with why it is so.
fn frame(vault: &mut Vault, keeps: bool, name: &str, turn: &RowKey) -> FrameAnswer {
    let view = ViewAsked {
        explain: true,
        ..ViewAsked::default()
    };
    let call = BuildCall {
        plain: asked(name, turn),
        view: Some(view),
    };
    let verb = if keeps {
        verbs::FRAME_BUILD
    } else {
        verbs::FRAME_PEEK
    };
    vault.owner(verb, &call, home())
}

#[test]
fn an_edit_of_a_view_is_shown_at_the_next_turn_and_neither_in_a_repeat_nor_in_a_preview() {
    let mut vault = vault(&[]);
    let one = note(&mut vault, "the first turn", home());
    let two = note(&mut vault, "the second turn", home());
    let pin = PinArgs {
        row: one.clone(),
        reason: "so that there is a board to keep".into(),
    };
    let _: Pinned = vault.owner(verbs::PIN_PUT, &pin, home());
    let shown = |answer: &FrameAnswer| answer.plain.state_text.contains("water the beds");
    let before = frame(&mut vault, true, "one", &one);
    assert!(edited(&mut vault, vec![first(words("mine", "water the beds"))]) >= 1);
    let again = frame(&mut vault, true, "one", &one);
    assert_eq!(again, before, "a repeat answers the first frame");
    assert!(
        !shown(&frame(&mut vault, true, "one more", &one)),
        "the turn it was made in"
    );
    assert!(
        !shown(&frame(&mut vault, false, "a look", &two)),
        "a preview applies nothing"
    );
    let next = frame(&mut vault, true, "two", &two);
    assert!(shown(&next), "the next turn: {}", next.plain.state_text);
    assert!(shown(&frame(&mut vault, false, "another look", &two)));

    // A drop of the frame that applied it lets the edit wait again.
    let frame_ref = FrameRef {
        run: run(),
        frame: next.plain.frame.expect("kept"),
    };
    let _: Option<Dropped> = owner_confirming(&mut vault, verbs::FRAME_DROP, &frame_ref, home());
    assert!(!shown(&frame(&mut vault, false, "after the drop", &two)));
    assert!(shown(&frame(&mut vault, true, "three", &two)));
}

#[test]
fn a_block_of_the_prefix_stands_first_and_apart_for_a_caller_that_asks_of_the_view() {
    let mut vault = vault(&[]);
    let one = note(&mut vault, "the first turn", home());
    let manner = words("manner", "answer briefly").with(FieldValue::Placement(Placement::Prefix));
    edited(
        &mut vault,
        vec![first(manner), first(words("mine", "water the beds"))],
    );
    let apart = frame(&mut vault, true, "one", &one);
    let prefix = apart.view.expect("asked of the view").prefix_text;
    let state = apart.plain.state_text;
    assert!(
        prefix.contains("answer briefly") && !prefix.contains("water the beds"),
        "{prefix}"
    );
    assert!(
        state.contains("water the beds") && !state.contains("answer briefly"),
        "{state}"
    );
    let plain: FrameAnswer = vault.owner(verbs::FRAME_PEEK, &asked("a look", &one), home());
    assert_eq!(plain.view, None);
    let text = plain.plain.state_text;
    let (manner, mine) = (text.find("answer briefly"), text.find("water the beds"));
    assert!(
        manner.is_some() && manner < mine,
        "one who does not know of a prefix has it first: {text}"
    );
}

#[test]
fn a_plain_read_of_a_kept_frame_answers_what_its_build_did_the_prefix_with_it() {
    let mut vault = vault(&[]);
    let one = note(&mut vault, "the first turn", home());
    let manner = words("manner", "answer briefly").with(FieldValue::Placement(Placement::Prefix));
    edited(
        &mut vault,
        vec![first(manner), first(words("mine", "water the beds"))],
    );
    let built: FrameAnswer = vault.owner(verbs::FRAME_BUILD, &asked("one", &one), home());
    let kept = FrameRef {
        run: run(),
        frame: built.plain.frame.expect("kept"),
    };
    let read: FrameAnswer = vault.owner(verbs::FRAME_READ, &kept, home());
    let text = &read.plain.state_text;
    let (manner, mine) = (text.find("answer briefly"), text.find("water the beds"));
    assert!(manner.is_some() && manner < mine, "{text}");
    assert_eq!(read, built);
    let peeked: FrameAnswer = vault.owner(verbs::FRAME_PEEK, &asked("one", &one), home());
    assert_eq!(*text, peeked.plain.state_text);
}

#[test]
fn what_a_ceiling_cut_names_the_project_it_was_set_at_and_not_the_one_the_view_is_drawn_in() {
    let mut vault = vault(&[]);
    // The rows of a Project under another need not stand in its world.
    let orchard = vault.start_project("orchard", home().world);
    let nursery = vault.start_child_project("nursery", orchard, elsewhere().world);
    let Axis::One(project) = orchard.project else {
        unreachable!("a Project's place names it")
    };
    let place = SettingPlace::Project(project);
    let ceiling = setting::SlotValue {
        key: keys::CONTEXT_CEILING,
        place,
        value: Value::Int(400),
    };
    let set = vault.owner_answer(setting::SET, &ceiling, orchard);
    vault.done_or_confirmed(set, &setting::SET);

    let view = ViewAsked {
        explain: true,
        ..ViewAsked::default()
    };
    let call = BuildCall {
        plain: step("one", Part::State, None),
        view: Some(view),
    };
    let drawn: FrameAnswer = vault.owner(verbs::FRAME_PEEK, &call, nursery);
    let why = drawn.view.and_then(|view| view.derivation);
    let why = why.expect("asked why");
    let by = why.room.ceiling.expect("set").by;
    let by: Vec<SettingPlace> = by.into_iter().map(|by| by.place).collect();
    assert_eq!(by, [place]);
    // Every block, and the whole of them.
    let blocks = why.blocks.iter();
    let sizes = blocks.map(|block| &block.planned.reasons[&Field::Size]);
    let cut = sizes.chain(&why.room.reason);
    let cut: Vec<Option<Location>> = cut
        .map(|reason| reason.bound.as_ref().map(|bound| bound.place))
        .collect();
    assert_eq!(cut, vec![Some(Location::At(orchard)); why.blocks.len() + 1]);
}

#[test]
fn a_kept_frame_says_why_it_was_so_after_the_settings_moved_and_to_nobody_once_a_source_is_gone() {
    let mut vault = vault(&[]);
    let pinned = note(&mut vault, "the pinned bed", home());
    let one = note(&mut vault, "the first turn", home());
    let pin = PinArgs {
        row: pinned.clone(),
        reason: "read it first".into(),
    };
    let _: Pinned = vault.owner(verbs::PIN_PUT, &pin, home());
    // Longer than a board had room for: 1,500 tokens asked, and some 1,300 of them used.
    let long = "a row of beans. ".repeat(330);
    let sized = words("mine", &long).with(FieldValue::Size(Size::Tokens(1500)));
    edited(&mut vault, vec![first(sized)]);
    let built = frame(&mut vault, true, "one", &one);
    let why = built
        .view
        .clone()
        .and_then(|view| view.derivation)
        .expect("asked why");
    let mine = why
        .blocks
        .iter()
        .find(|block| block.planned.path == ["mine".into()]);
    let mine = mine.expect("the reader's own block");
    assert_eq!(
        (mine.planned.size.tokens, &mine.state),
        (Some(1500), &BlockState::Included)
    );
    assert!(mine.tokens > 1200 && why.room.ceiling.is_none(), "{mine:?}");

    // The Owner sets the one limit there is, for the whole vault: the next frame is kept to it and says so.
    owner_sets(&mut vault, keys::CONTEXT_CEILING, Value::Int(400));
    let cut = frame(&mut vault, true, "two", &one);
    let room = cut
        .view
        .and_then(|view| view.derivation)
        .expect("asked why")
        .room;
    let ceiling = room.ceiling.expect("set");
    assert_eq!((ceiling.most, ceiling.after, room.cap), (400, 400, 400));
    assert!(
        ceiling.before > 1500 && !ceiling.by[0].acts.is_empty(),
        "{ceiling:?}"
    );
    assert!(cut.plain.rendered_tokens <= 400);

    let explain = FrameReadCall {
        plain: FrameRef {
            run: run(),
            frame: built.plain.frame.expect("kept"),
        },
        explain: Some(Explain::Frame),
    };
    let read: FrameAnswer = vault.owner(verbs::FRAME_READ, &explain, home());
    assert_eq!(
        read.view.and_then(|view| view.derivation),
        Some(why),
        "the record, not made again"
    );
    let _ = vault.erase(&pinned, home());
    refused(vault.owner_answer(verbs::FRAME_READ, &explain, home()));
}
