//! The sentences of the board's gate (the pack brief, section 6), one test per sentence, named as the sentence.

use crate::set_up::{Fills, LEDGE, SHELF, home, lines, note, owner_confirming, owner_sets, rows_in, run, step, vault};
use core_pack_api::decls::setting::Value;
use pack_context_board::forms::{
    BuildArgs, Dropped, Frame, FrameRef, LayoutEdit, LayoutEdits, LayoutStaged, Part, PinArgs,
    Pinned, SectionView,
};
use pack_context_board::{keys, kinds, verbs};
use proofs_host::{Vault, refused};

/// Sentence 2.
#[test]
fn two_readers_with_different_grants_at_one_place_get_no_line_no_label_and_no_count_from_a_world_only_the_other_may_read() {
    use core_pack_api::decls::grant::{Holder, roles};
    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    let (east, west) = (crate::set_up::elsewhere(), crate::set_up::third_world());
    note(&mut vault, "a note at home", home());
    let in_east = note(&mut vault, "the east orchard ledger", east);
    let in_west = note(&mut vault, "the west cellar ledger", west);
    let (bea, ada) = (vault.let_in("Bea", Some(home())), vault.let_in("Ada", Some(home())));
    vault.give(Holder::person(bea.person), Some(roles::MEMBER), &[], core_grant::Reach::At(east));
    vault.give(Holder::person(ada.person), Some(roles::MEMBER), &[], core_grant::Reach::At(west));
    // Each pins, at home, the note of the world only she reads.
    let _: Pinned = vault.done_by(Some(bea.key), verbs::PIN_PUT, &PinArgs { row: in_east.clone(), reason: "east".into() }, home());
    let _: Pinned = vault.done_by(Some(ada.key), verbs::PIN_PUT, &PinArgs { row: in_west.clone(), reason: "west".into() }, home());
    let beas: Frame = vault.done_by(Some(bea.key), verbs::FRAME_BUILD, &step("bea", Part::State, Some(SHELF)), home());
    let adas: Frame = vault.done_by(Some(ada.key), verbs::FRAME_BUILD, &step("ada", Part::State, Some(SHELF)), home());
    let holds = |frame: &Frame, row: &core_pack_api::rows::store::RowKey, words: &str, world: core_pack_api::rows::scope::Place| {
        let text = format!("{} {}", frame.state_text, lines(frame).join(" "));
        frame.sections.iter().flat_map(|section| &section.lines).any(|line| line.row.as_ref() == Some(row)) || text.contains(words) || text.contains(&world.world.short())
    };
    assert!(holds(&beas, &in_east, "east", east) && holds(&adas, &in_west, "west", west), "each sees her own world's row: a check that can see");
    assert!(!holds(&beas, &in_west, "west", west), "Bea's frame holds nothing of the west: {beas:?}");
    assert!(!holds(&adas, &in_east, "east", east), "Ada's frame holds nothing of the east: {adas:?}");
    // The worlds section, drawn from the scope the Gate made for each act: each is shown her own second world by
    // its label (so the check above can see), and counts her own two worlds and not the third.
    assert!(beas.state_text.contains(&east.world.short()) && adas.state_text.contains(&west.world.short()), "each is shown the label of her own second world");
    let worlds = |frame: &Frame| frame.sections.iter().find(|section| section.key == "worlds").map(|section| section.total);
    assert_eq!((worlds(&beas), worlds(&adas)), (Some(2), Some(2)), "each counts her own two worlds and not the third");
    // The kept frame of one is not read by the other: a frame row's key starts with its reader, so Ada's read of
    // Bea's id looks at a key of Ada's own, where no row stands.
    let refusal = refused(vault.call_as(&ada.key, verbs::FRAME_READ, &FrameRef { run: run(), frame: beas.frame.expect("kept") }, home()));
    assert_eq!(refusal.word.as_str(), "board.frame_gone", "{refusal}");
}

/// Sentence 4.
#[test]
fn with_the_total_budget_at_200_the_frame_fits_rows_below_the_pinned_floor_are_cut_last_rendered_first_no_pinned_row_is_cut_the_frame_names_the_cut_and_no_frame_is_refused() {
    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    let mut keys_of = Vec::new();
    for number in 0..40 {
        keys_of.push(note(&mut vault, &format!("note number {number}: a long line about the garden beds and the seeds"), home()));
    }
    let _: Pinned = vault.owner(verbs::PIN_PUT, &PinArgs { row: keys_of[0].clone(), reason: "the pinned one".into() }, home());
    let shelf_rows = |frame: &Frame| -> Vec<_> { frame.sections.iter().filter(|section| section.key == "shelf").flat_map(|section| section.lines.iter().filter_map(|line| line.row.clone())).collect() };
    let pinned_stays = |frame: &Frame| frame.sections.iter().any(|section| section.key == "pins" && section.lines.iter().any(|line| line.pinned && line.row.as_ref() == Some(&keys_of[0])));
    let wide: Frame = vault.owner(verbs::FRAME_BUILD, &step("wide", Part::State, Some(SHELF)), home());
    let all = shelf_rows(&wide);
    assert!(all.len() == 16 && wide.cut == Default::default() && wide.rendered_tokens > 200, "under the default cap the section's sixteen rows are shown and nothing is cut: {} tokens", wide.rendered_tokens);
    assert!(!wide.state_text.contains("cut:"), "and the frame has no line of a cut");

    // The cap at 200: the collapse order runs first, and the frame names the step it took.
    owner_sets(&mut vault, keys::BUDGET_TOTAL, Value::Int(200));
    let collapsed: Frame = vault.owner(verbs::FRAME_BUILD, &step("collapsed", Part::State, Some(SHELF)), home());
    assert!(collapsed.budget_tokens == 200 && collapsed.rendered_tokens <= 200 && !collapsed.cut.floor_exceeds_cap, "the frame fits: {} tokens", collapsed.rendered_tokens);
    assert_eq!(collapsed.cut.collapsed, vec!["other_packs".to_string()], "the frame names the step of the collapse");
    assert!(collapsed.state_text.lines().any(|line| line == "cut: collapsed other_packs"), "in a line the reader of the text is handed: {}", collapsed.state_text);
    assert!(pinned_stays(&collapsed), "the pinned row is not cut");

    // With no step of a collapse left to take, rows below the pinned floor are cut from the end.
    owner_sets(&mut vault, keys::COLLAPSE_ORDER, Value::List(Vec::new()));
    let cut: Frame = vault.owner(verbs::FRAME_BUILD, &step("cut", Part::State, Some(SHELF)), home());
    assert!(cut.frame.is_some() && cut.rendered_tokens <= 200 && !cut.cut.floor_exceeds_cap, "no frame is refused and it fits: {} tokens", cut.rendered_tokens);
    let kept = shelf_rows(&cut);
    assert!(!kept.is_empty() && kept.len() < all.len() && kept.as_slice() == &all[..kept.len()], "the rows that stay are the first rendered: the cut took the last");
    assert_eq!(cut.cut.rows_cut.iter().map(|rows| (rows.section.as_str(), rows.rows as usize)).collect::<Vec<_>>(), vec![("shelf", all.len() - kept.len())], "the frame names the cut");
    let said = format!("cut: {} rows of shelf cut", all.len() - kept.len());
    assert!(cut.state_text.lines().any(|line| line == said), "the text names the cut, inside the cap: {}", cut.state_text);
    assert!(cut.cut.collapsed.is_empty() && pinned_stays(&cut), "no pinned row is cut");
}

/// Sentence 5.
#[test]
fn after_a_close_a_reopen_and_a_tick_a_read_of_an_earlier_step_returns_the_same_lines_and_a_repeat_returns_the_first_frame_and_one_row_stands_for_each_step() {
    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    note(&mut vault, "buy seeds for the tomatoes", home());
    let first: Frame = vault.owner(verbs::FRAME_BUILD, &step("one", Part::State, Some(SHELF)), home());
    note(&mut vault, "a later note", home());
    let again: Frame = vault.owner(verbs::FRAME_BUILD, &step("one", Part::State, Some(SHELF)), home());
    assert_eq!(again, first, "a repeat for the same step answers the first frame, not a new one");
    let second: Frame = vault.owner(verbs::FRAME_BUILD, &step("two", Part::State, Some(SHELF)), home());
    assert_ne!(lines(&second), lines(&first), "the next step sees the later note");
    vault.reopen();
    vault.ticks(1);
    let read: Frame = vault.owner(verbs::FRAME_READ, &FrameRef { run: run(), frame: first.frame.expect("kept") }, home());
    assert_eq!(read, first, "the earlier step reads back as it was served");
    assert_eq!(rows_in(&mut vault, &kinds::FRAME), 2, "one frame row for each step");
}

/// One long cell of outside text does not hide its section (the old frame's preview of a long label, and its
/// count rows for a row still over the ceiling, FIX 9757).
#[test]
fn a_long_text_cell_is_cut_to_a_preview_and_a_section_with_a_row_over_the_ceiling_shows_its_counts_and_names_the_cut() {
    let mut vault = vault(&[(SHELF, Fills::OneLongText), (LEDGE, Fills::TwoLongTexts)]);
    let seeds = note(&mut vault, "buy seeds for the tomatoes", home());
    // A cap wide enough for one row at the ceiling: the cut under test is the row ceiling's, not the budget's.
    owner_sets(&mut vault, keys::BUDGET_TOTAL, Value::Int(20_000));
    let previewed: Frame = vault.owner(verbs::FRAME_PEEK, &step("one", Part::State, Some(SHELF)), home());
    let shelf = previewed.sections.iter().find(|section| section.key == "shelf").expect("the section is in the frame");
    let line = &shelf.lines[0];
    assert!(previewed.cut.sections_left_out.is_empty() && line.row.as_ref() == Some(&seeds), "the row keeps its line: {:?}", previewed.cut);
    assert!(line.text.contains("buy seeds for the tomatoes") && line.text.contains('…') && line.text.len() <= 16 * 1024, "its long cell is a preview that ends in an ellipsis: {} bytes", line.text.len());
    let counted: Frame = vault.owner(verbs::FRAME_BUILD, &step("two", Part::State, Some(LEDGE)), home());
    let ledge = counted.sections.iter().find(|section| section.key == "ledge").expect("the section is in the frame");
    assert_eq!((ledge.view, ledge.total, ledge.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>()), (SectionView::Counts, 1, vec!["count: 1"]), "a row over the ceiling: the section shows its count rows");
    assert!(counted.cut.sections_left_out.is_empty() && !counted.state_text.contains("buy seeds"), "the section is not left out, and no part of the row is drawn");
    assert_eq!(counted.cut.rows_cut.iter().map(|rows| (rows.section.as_str(), rows.rows)).collect::<Vec<_>>(), vec![("ledge", 1)], "the frame names the cut");
    assert!(counted.state_text.lines().any(|line| line == "cut: 1 rows of ledge cut"), "in a line of its text: {}", counted.state_text);
    // The row was read for the frame: it is a source of the kept row, and its erase takes the frame.
    vault.erase(&seeds, home());
    assert_eq!(rows_in(&mut vault, &kinds::FRAME), 0, "the frame row goes with the row it counted");
}

/// The build's undo is the drop of its frame: the row goes, and the layout edits that build applied wait again.
#[test]
fn a_drop_of_a_frame_takes_its_row_and_makes_the_layout_edits_its_build_applied_wait_again() {
    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    note(&mut vault, "buy seeds for the tomatoes", home());
    let folded = |frame: &Frame| frame.sections.iter().any(|section| section.key == "shelf" && section.view == SectionView::Folded);
    let _: LayoutStaged = vault.owner(verbs::LAYOUT_SET, &LayoutEdits { edits: vec![LayoutEdit::Fold { section: "shelf".into(), note: None, keep: Vec::new() }] }, home());
    let built: Frame = vault.owner(verbs::FRAME_BUILD, &step("one", Part::State, Some(SHELF)), home());
    let peek: Frame = vault.owner(verbs::FRAME_PEEK, &step("peek", Part::State, Some(SHELF)), home());
    assert!(folded(&built) && folded(&peek), "the build applied the waiting fold, and it is the layout in force");
    let _: Option<Dropped> = owner_confirming(&mut vault, verbs::FRAME_DROP, &FrameRef { run: run(), frame: built.frame.expect("kept") }, home());
    assert_eq!(rows_in(&mut vault, &kinds::FRAME), 0, "the frame row is gone");
    let after: Frame = vault.owner(verbs::FRAME_PEEK, &step("after", Part::State, Some(SHELF)), home());
    assert!(!folded(&after), "the fold is not in force any more: a peek applies no waiting edit");
    let next: Frame = vault.owner(verbs::FRAME_BUILD, &step("two", Part::State, Some(SHELF)), home());
    assert!(folded(&next), "the edit waits again, and the next keeping build applies it");
}

/// The delta and the expand: doors of two verbs the gate's sentences do not name.
#[test]
fn a_build_that_names_an_earlier_frame_answers_only_the_changed_lines_an_unknown_base_gives_a_full_frame_and_a_line_of_an_older_frame_is_not_expanded() {
    use pack_context_board::forms::{ExpandArgs, Expanded};
    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    let seeds = note(&mut vault, "buy seeds for the tomatoes", home());
    let first: Frame = vault.owner(verbs::FRAME_BUILD, &step("one", Part::State, Some(SHELF)), home());
    assert!(first.delta.is_none(), "a build that names no base answers a full frame");
    let later = note(&mut vault, "water the beds", home());
    let mut against_first = step("two", Part::State, Some(SHELF));
    against_first.base = first.frame;
    let second: Frame = vault.owner(verbs::FRAME_BUILD, &against_first, home());
    let delta = second.delta.clone().expect("a delta against the named frame");
    assert_eq!(delta.base, first.frame.expect("kept"));
    assert!(delta.lines.iter().any(|line| line.line.contains("water the beds")) && delta.lines.iter().all(|line| !line.line.contains("buy seeds")), "only the line that is new: {:?}", delta.lines);
    assert!(lines(&second).len() > delta.lines.len(), "the frame itself is whole");
    let mut against_nothing = step("three", Part::State, Some(SHELF));
    against_nothing.base = Some(core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("board.real_vault_test"), &[b"no such frame"]));
    let third: Frame = vault.owner(verbs::FRAME_PEEK, &against_nothing, home());
    assert!(third.delta.is_none(), "an unknown base gives a full frame");

    let expanded: Expanded = vault.owner(verbs::EXPAND, &ExpandArgs { run: run(), frame: second.frame.expect("kept"), row: later.clone() }, home());
    assert!(expanded.line.row == Some(later) && expanded.line.text.contains("water the beds"));
    let stale = refused(vault.owner_answer(verbs::EXPAND, &ExpandArgs { run: run(), frame: first.frame.expect("kept"), row: seeds }, home()));
    assert_eq!(stale.word.as_str(), "board.stale_frame", "{stale}");
}

/// Retired preset-edit numeric knob (`board.budget.total`, `SmallerIsStricter`, `retired == true`,
/// default `1_200`): retired keys edit presets without meeting (`!decl.values_meet()`), so an
/// authorized holder sets `5_000` at Project P while vault and Project Q keep `1_200`, and an
/// explicit `WriteMode::Pin` in `TABLE_SHAPE` overrides an equal-rank Value row until cleared.
#[test]
fn project_loosens_board_budget_total_past_shipped_default_while_vault_and_other_project_keep_default() {
    use core_gate::core_body::part_a::setting::{CLEAR, READ, SET};
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::decls::setting::{SettingPlace, Slot, SlotValue, Source, ValueInForce};
    use core_pack_api::rows::scope::Axis;

    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    let p = vault.start_project("P", home().world);
    let q = vault.start_project("Q", home().world);
    let Axis::One(p_id) = p.project else {
        panic!("project P has a project id");
    };
    let p_slot = SettingPlace::Project(p_id);

    let member = vault.let_in("member-p", Some(p));
    vault.give(
        Holder::person(member.person),
        None,
        &[SET],
        core_grant::Reach::Vault,
    );
    for target in [5_000, 8_000, 5_000] {
        let slot = SlotValue {
            key: keys::BUDGET_TOTAL,
            place: p_slot,
            value: Value::Int(target),
        };
        let answer = vault.call_signed(&member.key, SET, &slot, p);
        assert!(
            matches!(answer, CallAnswer::Done { .. }),
            "authorized holder moves retired board.budget.total to {target} at P: {answer:?}"
        );
    }

    let read_p: ValueInForce = vault.owner(READ, &keys::BUDGET_TOTAL, p);
    let read_vault: ValueInForce = vault.owner(READ, &keys::BUDGET_TOTAL, home());
    let read_q: ValueInForce = vault.owner(READ, &keys::BUDGET_TOTAL, q);
    assert_eq!(read_p.value, Value::Int(5_000));
    assert_eq!(read_vault.value, Value::Int(1_200));
    assert_eq!(read_q.value, Value::Int(1_200));

    let frame_p: Frame = vault.owner(
        verbs::FRAME_BUILD,
        &step("budget-p", Part::State, Some(SHELF)),
        p,
    );
    let frame_vault: Frame = vault.owner(
        verbs::FRAME_BUILD,
        &step("budget-vault", Part::State, Some(SHELF)),
        home(),
    );
    let frame_q: Frame = vault.owner(
        verbs::FRAME_BUILD,
        &step("budget-q", Part::State, Some(SHELF)),
        q,
    );
    assert_eq!(
        frame_p.budget_tokens, 5_000,
        "board build in P receives 5_000"
    );
    assert_eq!(
        frame_vault.budget_tokens, 1_200,
        "board build at vault keeps 1_200"
    );
    assert_eq!(frame_q.budget_tokens, 1_200, "board build in Q keeps 1_200");

    // Pin in TABLE_SHAPE overrides equal-rank retired Value row at P and clear restores Value.
    let pin = SlotValue::pin(keys::BUDGET_TOTAL, p_slot, Value::Int(6_000));
    assert!(matches!(
        vault.call_signed(&member.key, SET, &pin, p),
        CallAnswer::Done { .. }
    ));
    let pinned_p: ValueInForce = vault.owner(READ, &keys::BUDGET_TOTAL, p);
    assert_eq!(
        (pinned_p.value, pinned_p.source),
        (Value::Int(6_000), Source::Pin(p_slot))
    );
    assert!(matches!(
        vault.call_signed(
            &member.key,
            CLEAR,
            &Slot::pin(keys::BUDGET_TOTAL, p_slot),
            p
        ),
        CallAnswer::Done { .. }
    ));
    let unpinned_p: ValueInForce = vault.owner(READ, &keys::BUDGET_TOTAL, p);
    assert_eq!(
        (unpinned_p.value, unpinned_p.source),
        (Value::Int(5_000), Source::Row(p_slot))
    );
}

/// Live ordered normal ceiling key (`board.context.ceiling`, `SmallerIsStricter`, `!retired`):
/// 1. Ordinary child `WriteMode::Value` wider than Vault ceiling `1_200` stays clamped to `1_200`.
/// 2. Explicit `WriteMode::Pin` by a `Reach::Vault` holder widens cleanly to `5_000` (`Source::Pin`)
///    at Project P while vault and Project Q remain clamped to `1_200`.
/// 3. A stricter Value row at P (`900`) narrows the active Pin (`Source::Row`), clearing that Value
///    restores the Pin (`5_000`), and clearing the Pin restores the Vault ceiling (`1_200`).
#[test]
fn project_board_context_ceiling_clamps_ordinary_value_and_widens_only_via_pin() {
    use core_gate::core_body::part_a::setting::{CLEAR, READ, SET};
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::decls::setting::{SettingPlace, Slot, SlotValue, Source, ValueInForce};
    use core_pack_api::rows::scope::Axis;

    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    let p = vault.start_project("P", home().world);
    let q = vault.start_project("Q", home().world);
    let Axis::One(p_id) = p.project else {
        panic!("project P has a project id");
    };
    let p_slot = SettingPlace::Project(p_id);

    owner_sets(&mut vault, keys::CONTEXT_CEILING, Value::Int(1_200));

    let member = vault.let_in("member-p", Some(p));
    vault.give(
        Holder::person(member.person),
        None,
        &[SET],
        core_grant::Reach::Vault,
    );

    let ask_at = |v: &mut Vault, name: &str, tokens: u32, place| -> Frame {
        let args = BuildArgs {
            budget_tokens: Some(tokens),
            ..step(name, Part::State, Some(SHELF))
        };
        v.owner(verbs::FRAME_BUILD, &args, place)
    };

    // 1. Ordinary WriteMode::Value wider than Vault ceiling (1_200) stays clamped to 1_200.
    let ordinary = SlotValue {
        key: keys::CONTEXT_CEILING,
        place: p_slot,
        value: Value::Int(5_000),
    };
    assert!(matches!(
        vault.call_signed(&member.key, SET, &ordinary, p),
        CallAnswer::Done { .. }
    ));
    let clamped_p: ValueInForce = vault.owner(READ, &keys::CONTEXT_CEILING, p);
    assert_eq!(
        (clamped_p.value, clamped_p.source),
        (Value::Int(1_200), Source::Row(SettingPlace::Vault))
    );
    assert_eq!(
        ask_at(&mut vault, "ceil-clamped", 6_000, p).budget_tokens,
        1_200
    );

    // 2. Explicit WriteMode::Pin widens at P to 5_000 while Vault and Q stay at 1_200.
    let pin = SlotValue::pin(keys::CONTEXT_CEILING, p_slot, Value::Int(5_000));
    assert!(matches!(
        vault.call_signed(&member.key, SET, &pin, p),
        CallAnswer::Done { .. }
    ));
    let read_p: ValueInForce = vault.owner(READ, &keys::CONTEXT_CEILING, p);
    let read_vault: ValueInForce = vault.owner(READ, &keys::CONTEXT_CEILING, home());
    let read_q: ValueInForce = vault.owner(READ, &keys::CONTEXT_CEILING, q);
    assert_eq!(
        (read_p.value, read_p.source),
        (Value::Int(5_000), Source::Pin(p_slot))
    );
    assert_eq!(read_vault.value, Value::Int(1_200));
    assert_eq!(read_q.value, Value::Int(1_200));
    assert_eq!(ask_at(&mut vault, "ceil-p", 6_000, p).budget_tokens, 5_000);
    assert_eq!(
        ask_at(&mut vault, "ceil-vault", 6_000, home()).budget_tokens,
        1_200
    );
    assert_eq!(ask_at(&mut vault, "ceil-q", 6_000, q).budget_tokens, 1_200);

    // 3. Stricter same-scope Value narrows Pin; clear Value restores Pin; clear Pin restores 1_200.
    let tighter = SlotValue {
        key: keys::CONTEXT_CEILING,
        place: p_slot,
        value: Value::Int(900),
    };
    assert!(matches!(
        vault.call_signed(&member.key, SET, &tighter, p),
        CallAnswer::Done { .. }
    ));
    let narrowed_p: ValueInForce = vault.owner(READ, &keys::CONTEXT_CEILING, p);
    assert_eq!(
        (narrowed_p.value, narrowed_p.source),
        (Value::Int(900), Source::Row(p_slot))
    );
    assert_eq!(
        ask_at(&mut vault, "ceil-narrowed", 6_000, p).budget_tokens,
        900
    );

    assert!(matches!(
        vault.call_signed(
            &member.key,
            CLEAR,
            &Slot {
                key: keys::CONTEXT_CEILING,
                place: p_slot
            },
            p
        ),
        CallAnswer::Done { .. }
    ));
    let restored_pin: ValueInForce = vault.owner(READ, &keys::CONTEXT_CEILING, p);
    assert_eq!(
        (restored_pin.value, restored_pin.source),
        (Value::Int(5_000), Source::Pin(p_slot))
    );

    assert!(matches!(
        vault.call_signed(
            &member.key,
            CLEAR,
            &Slot::pin(keys::CONTEXT_CEILING, p_slot),
            p
        ),
        CallAnswer::Done { .. }
    ));
    let restored_p: ValueInForce = vault.owner(READ, &keys::CONTEXT_CEILING, p);
    assert_eq!(
        (restored_p.value, restored_p.source),
        (Value::Int(1_200), Source::Row(SettingPlace::Vault))
    );
    assert_eq!(
        ask_at(&mut vault, "ceil-restored", 6_000, p).budget_tokens,
        1_200
    );
}

/// A build of the shelf's section by a caller that asks for `tokens`.
fn asks(vault: &mut Vault, name: &str, tokens: u32) -> Frame {
    let args = BuildArgs {
        budget_tokens: Some(tokens),
        ..step(name, Part::State, Some(SHELF))
    };
    vault.owner(verbs::FRAME_BUILD, &args, home())
}

/// What a frame takes unasked is no limit: it is what the preset gives while nobody set a total.
#[test]
fn a_caller_that_asks_for_more_tokens_has_them_until_the_owner_sets_a_ceiling_or_a_total() {
    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    let long = "a long line about the garden beds and the seeds. ".repeat(10);
    for number in 0..16 {
        note(&mut vault, &format!("note number {number}: {long}"), home());
    }
    let unasked: Frame = vault.owner(
        verbs::FRAME_BUILD,
        &step("unasked", Part::State, Some(SHELF)),
        home(),
    );
    assert_eq!(unasked.budget_tokens, 1_200);
    assert_ne!(unasked.cut, Default::default(), "it has not room for all");
    let more = asks(&mut vault, "more", 4_000);
    assert_eq!((more.budget_tokens, more.cut), (4_000, Default::default()));
    assert!(more.rendered_tokens > 1_200, "{}", more.rendered_tokens);
    assert_eq!(asks(&mut vault, "less", 300).budget_tokens, 300);

    owner_sets(&mut vault, keys::CONTEXT_CEILING, Value::Int(2_000));
    let under = asks(&mut vault, "under the ceiling", 4_000);
    assert_eq!(under.budget_tokens, 2_000);
    owner_sets(&mut vault, keys::BUDGET_TOTAL, Value::Int(1_500));
    let under = asks(&mut vault, "under the total", 4_000);
    assert_eq!(under.budget_tokens, 1_500);
}

/// No number in code stands above the rows the Owner sets.
#[test]
fn a_section_shows_and_a_fold_line_names_as_many_rows_as_the_owner_sets() {
    let mut vault = vault(&[(SHELF, Fills::OneNoteTimes(1_200))]);
    note(&mut vault, "buy seeds", home());
    let rows = [("shelf".to_owned(), Value::Int(1_100))];
    owner_sets(
        &mut vault,
        keys::ROWS_SECTION,
        Value::Map(rows.into_iter().collect()),
    );
    owner_sets(&mut vault, keys::FOLD_ATTENTION_ROWS, Value::Int(100));
    let shelf = |frame: Frame| {
        let mut sections = frame.sections.into_iter();
        let shelf = sections.find(|section| section.key == "shelf");
        shelf.expect("the shelf's section")
    };
    let open = shelf(asks(&mut vault, "open", 100_000));
    let drawn: Vec<_> = open
        .lines
        .iter()
        .filter(|line| line.row.is_some())
        .collect();
    assert_eq!(drawn.len(), 1_100);
    let fold = LayoutEdit::Fold {
        section: "shelf".into(),
        note: None,
        keep: Vec::new(),
    };
    let edits = LayoutEdits { edits: vec![fold] };
    let _: LayoutStaged = vault.owner(verbs::LAYOUT_SET, &edits, home());
    let line = shelf(asks(&mut vault, "folded", 100_000)).heading;
    let handle = drawn[0].text.split(' ').next().expect("a handle");
    assert_eq!(line.matches(handle).count(), 100, "{line}");
    assert!(line.contains("+1100"), "and says how many more: {line}");
}

/// An old personal fold is optional display input, not a reason to refuse a room's frame.
#[test]
fn a_frame_leaves_an_older_layout_waiting_for_a_from_now_reader() {
    use core_gate::core_body::part_a::scope::{self, History, RoomAdd};
    use core_pack_api::ActInput;

    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    let room = vault.make_room(home(), &[]);
    let late = vault.let_in("late", None);
    let edits = LayoutEdits {
        edits: vec![LayoutEdit::Fold {
            section: "shelf".into(),
            note: None,
            keep: Vec::new(),
        }],
    };
    let staged: LayoutStaged = vault.owner(verbs::LAYOUT_SET, &edits, home());
    assert_eq!(staged.staged, 1);
    vault.tick_after(100);
    let join = RoomAdd {
        room,
        who: late.person.0,
        history: History::FromNow,
        role: None,
    };
    let input = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&join).unwrap(),
        ..ActInput::default()
    };
    let added = vault.owner_frame(scope::ADD_TO_ROOM, input, home());
    vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
    note(&mut vault, "newly shared", home());
    let shelf = |frame: &Frame| {
        frame
            .sections
            .iter()
            .find(|s| s.key == "shelf")
            .expect("shared shelf")
            .view
    };
    for (verb, label) in [
        (verbs::FRAME_PEEK, "preview"),
        (verbs::FRAME_BUILD, "shared"),
    ] {
        let frame: Frame = vault.owner(verb, &step(label, Part::State, Some(SHELF)), home());
        assert_eq!(shelf(&frame), SectionView::Full);
        assert!(frame.state_text.contains("newly shared"));
    }
    // Once all readers may see the old layout, the build (not the peek) applies it.
    vault.give(
        core_pack_api::decls::grant::Holder::person(late.person),
        Some(core_pack_api::decls::grant::roles::MEMBER),
        &[],
        core_grant::Reach::At(home()),
    );
    let before: Frame = vault.owner(
        verbs::FRAME_PEEK,
        &step("before", Part::State, Some(SHELF)),
        home(),
    );
    let after: Frame = vault.owner(
        verbs::FRAME_BUILD,
        &step("after", Part::State, Some(SHELF)),
        home(),
    );
    assert_eq!(shelf(&before), SectionView::Full);
    assert_eq!(shelf(&after), SectionView::Folded);
}
