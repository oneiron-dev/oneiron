//! A reader's own view in a real vault: when an edit of it is shown, where its blocks stand, and what a kept frame says
//! of why it was as it was. (A block of tasks, a program and the record of a model call are read with the packs that
//! hold them, in `hosts/home/tests/context_definition.rs`.)

use crate::set_up::{
    derivation, drop_frame, elsewhere, explained, home, kept, note, pin, step, turn_edits,
    turn_step, vault,
};
use core_gate::core_body::part_a::setting;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::definition::{Block, BlockKind, Edit, Field, FieldValue, Placement, Size};
use core_pack_api::rows::scope::{Axis, Location};
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{
    BlockState, Explain, FrameAnswer, FrameReadCall, LayoutStaged, Part,
};
use pack_context_board::verbs::{FRAME_BUILD, FRAME_PEEK};
use pack_context_board::{keys, verbs};
use proofs_host::{Vault, refused};

fn words(id: &str, text: &str) -> Block {
    Block::new(id, BlockKind::Text).with(FieldValue::Text(text.to_owned()))
}

fn first(block: Block) -> Edit {
    Edit::Put { block, after: None }
}

fn edited(vault: &mut Vault, edits: Vec<Edit>) -> u32 {
    let staged: LayoutStaged = vault.owner(verbs::LAYOUT_SET, &turn_edits(edits), home());
    staged.staged
}

fn frame(vault: &mut Vault, verb: Name, name: &str, turn: &RowKey) -> FrameAnswer {
    vault.owner(verb, &explained(turn_step(name, turn, None)), home())
}

#[test]
fn an_edit_of_a_view_is_shown_at_the_next_turn_and_neither_in_a_repeat_nor_in_a_preview() {
    let mut vault = vault(&[]);
    let one = note(&mut vault, "the first turn", home());
    let two = note(&mut vault, "the second turn", home());
    pin(&mut vault, &one, "so that there is a board to keep", home());
    let shown = |answer: &FrameAnswer| answer.plain.state_text.contains("water the beds");
    let before = frame(&mut vault, FRAME_BUILD, "one", &one);
    assert!(edited(&mut vault, vec![first(words("mine", "water the beds"))]) >= 1);
    let again = frame(&mut vault, FRAME_BUILD, "one", &one);
    assert_eq!(again, before, "a repeat answers the first frame");
    assert!(
        !shown(&frame(&mut vault, FRAME_BUILD, "one more", &one)),
        "the turn it was made in"
    );
    assert!(
        !shown(&frame(&mut vault, FRAME_PEEK, "a look", &two)),
        "a preview applies nothing"
    );
    let next = frame(&mut vault, FRAME_BUILD, "two", &two);
    assert!(shown(&next), "the next turn: {}", next.plain.state_text);
    assert!(shown(&frame(&mut vault, FRAME_PEEK, "another look", &two)));

    drop_frame(&mut vault, &kept(&next.plain));
    let after_drop = frame(&mut vault, FRAME_PEEK, "after the drop", &two);
    assert!(!shown(&after_drop));
    assert!(shown(&frame(&mut vault, FRAME_BUILD, "three", &two)));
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
    let apart = frame(&mut vault, FRAME_BUILD, "one", &one);
    let prefix = apart.view.unwrap().prefix_text;
    let state = apart.plain.state_text;
    assert!(prefix.contains("answer briefly") && !prefix.contains("water the beds"));
    assert!(state.contains("water the beds") && !state.contains("answer briefly"));

    let plain = turn_step("plain", &one, None);
    let built: FrameAnswer = vault.owner(FRAME_BUILD, &plain, home());
    let peek: FrameAnswer = vault.owner(FRAME_PEEK, &plain, home());
    assert_eq!(peek.view, None);
    let text = &peek.plain.state_text;
    assert!(text.find("answer briefly").unwrap() < text.find("water the beds").unwrap());
    assert_eq!(built.plain.state_text, *text);
    let read: FrameAnswer = vault.owner(verbs::FRAME_READ, &kept(&built.plain), home());
    assert_eq!(read, built);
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

    let call = explained(step("one", Part::State, None));
    let drawn: FrameAnswer = vault.owner(FRAME_PEEK, &call, nursery);
    let why = derivation(&drawn);
    let by = &why.room.ceiling.as_ref().expect("set").by;
    let by: Vec<_> = by.iter().map(|by| by.place).collect();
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
    pin(&mut vault, &pinned, "read it first", home());
    // Longer than a board had room for: 1,500 tokens asked, and some 1,300 of them used.
    let long = "a row of beans. ".repeat(330);
    let sized = words("mine", &long).with(FieldValue::Size(Size::Tokens(1500)));
    edited(&mut vault, vec![first(sized)]);
    let built = frame(&mut vault, FRAME_BUILD, "one", &one);
    let why = derivation(&built);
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

    vault.put_setting(keys::CONTEXT_CEILING, Value::Int(400));
    let cut = frame(&mut vault, FRAME_BUILD, "two", &one);
    let room = &derivation(&cut).room;
    let ceiling = room.ceiling.as_ref().expect("set");
    assert_eq!((ceiling.most, ceiling.after, room.cap), (400, 400, 400));
    assert!(
        ceiling.before > 1500 && !ceiling.by[0].acts.is_empty(),
        "{ceiling:?}"
    );
    assert!(cut.plain.rendered_tokens <= 400);

    let explain = FrameReadCall {
        plain: kept(&built.plain),
        explain: Some(Explain::Frame),
    };
    let read: FrameAnswer = vault.owner(verbs::FRAME_READ, &explain, home());
    assert_eq!(derivation(&read), why, "the record, not made again");
    let _ = vault.erase(&pinned, home());
    refused(vault.owner_answer(verbs::FRAME_READ, &explain, home()));
}
