//! A real board through the Gate. The shelf reads only the caller's notes.

use crate::fixtures::TEST;
use crate::set_up::{Fills, LEDGE, SHELF, drop_frame, home, lines, note, pin, rows_in, run, step, vault};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{
    BuildArgs, Frame, FrameRef, FrameSection, LayoutEdit, LayoutEdits, LayoutStaged, Part, PinArgs, Pinned,
    RowsCut, SectionView,
};
use pack_context_board::verbs::{FRAME_BUILD, FRAME_PEEK};
use pack_context_board::{keys, kinds, verbs};
use proofs_host::{Vault, refused};

fn state(v: &mut Vault, verb: Name, label: &str) -> Frame {
    v.owner(verb, &step(label, Part::State, Some(SHELF)), home())
}

fn kept(frame: &Frame) -> FrameRef {
    FrameRef { run: run(), frame: frame.frame.expect("a kept frame") }
}

#[track_caller]
fn section<'a>(frame: &'a Frame, key: &str) -> &'a FrameSection {
    frame.sections.iter().find(|s| s.key == key).unwrap_or_else(|| panic!("missing {key} in {frame:?}"))
}

fn fold_shelf(v: &mut Vault) {
    let fold = LayoutEdit::Fold { section: "shelf".into(), note: None, keep: vec![] };
    let staged: LayoutStaged = v.owner(verbs::LAYOUT_SET, &LayoutEdits { edits: vec![fold] }, home());
    assert_eq!(staged.staged, 1);
}

#[test]
fn two_readers_with_different_grants_at_one_place_get_no_line_no_label_and_no_count_from_a_world_only_the_other_may_read()
 {
    let mut v = vault(&[(SHELF, Fills::Notes)]);
    note(&mut v, "a note at home", home());
    let east = crate::set_up::elsewhere();
    let west = crate::set_up::third_world();
    let east_row = note(&mut v, "the east orchard ledger", east);
    let west_row = note(&mut v, "the west cellar ledger", west);
    let bea = v.let_in("Bea", Some(home()));
    let ada = v.let_in("Ada", Some(home()));
    let readers = [
        (bea, "east", east, &east_row, "west", west, &west_row),
        (ada, "west", west, &west_row, "east", east, &east_row),
    ];
    for (who, label, at, row, ..) in readers {
        v.give(Holder::person(who.person), Some(roles::MEMBER), &[], core_grant::Reach::At(at));
        let pin = PinArgs { row: row.clone(), reason: label.into() };
        let _: Pinned = v.done_by(Some(who.key), verbs::PIN_PUT, &pin, home());
    }
    let [beas, adas] = readers.map(|(who, label, at, row, hidden, other, forbidden)| {
        let args = step(label, Part::State, Some(SHELF));
        let frame: Frame = v.done_by(Some(who.key), FRAME_BUILD, &args, home());
        let rows = frame.sections.iter().flat_map(|s| &s.lines).filter_map(|line| line.row.as_ref());
        let visible: Vec<_> = rows.collect();
        let text = format!("{} {}", frame.state_text, lines(&frame).join(" "));
        assert!(visible.contains(&row) && text.contains(label));
        assert!(frame.state_text.contains(&at.world.short()));
        assert!(!visible.contains(&forbidden), "{label} can see a hidden row");
        assert!(!text.contains(hidden) && !text.contains(&other.world.short()), "{text}");
        assert_eq!(section(&frame, "worlds").total, 2);
        kept(&frame)
    });
    for (who, foreign) in [(ada, beas), (bea, adas)] {
        let denied = refused(v.call_as(&who.key, verbs::FRAME_READ, &foreign, home()));
        assert_eq!(denied.word.as_str(), "board.frame_gone");
    }
}

#[test]
fn with_the_total_budget_at_200_the_frame_fits_rows_below_the_pinned_floor_are_cut_last_rendered_first_no_pinned_row_is_cut_the_frame_names_the_cut_and_no_frame_is_refused()
 {
    let mut v = vault(&[(SHELF, Fills::Notes)]);
    let notes: Vec<_> = (0..40)
        .map(|n| {
            let words = format!("note number {n}: a long line about the garden beds and the seeds");
            note(&mut v, &words, home())
        })
        .collect();
    pin(&mut v, &notes[0], "the pinned one", home());
    let rows = |frame: &Frame| {
        section(frame, "shelf").lines.iter().filter_map(|line| line.row.clone()).collect::<Vec<RowKey>>()
    };
    let wide = state(&mut v, FRAME_BUILD, "wide");
    let all = rows(&wide);
    assert_eq!(all.len(), 16);
    assert_eq!(wide.cut, Default::default());
    assert!(wide.rendered_tokens > 200 && !wide.state_text.contains("cut:"));

    v.put_setting(keys::BUDGET_TOTAL, Value::Int(200));
    let collapsed = state(&mut v, FRAME_BUILD, "collapsed");
    assert_eq!(collapsed.cut.collapsed, ["other_packs"]);
    assert!(collapsed.state_text.lines().any(|line| line == "cut: collapsed other_packs"));

    v.put_setting(keys::COLLAPSE_ORDER, Value::List(vec![]));
    let cut = state(&mut v, FRAME_BUILD, "cut");
    for frame in [&collapsed, &cut] {
        assert!(frame.frame.is_some());
        assert_eq!(frame.budget_tokens, 200);
        assert!(frame.rendered_tokens <= 200 && !frame.cut.floor_exceeds_cap, "{frame:?}");
        let pins = &section(frame, "pins").lines;
        assert!(pins.iter().any(|line| line.pinned && line.row.as_ref() == Some(&notes[0])));
    }
    let kept = rows(&cut);
    assert!(!kept.is_empty() && kept.len() < all.len());
    assert!(all.starts_with(&kept));
    let omitted = (all.len() - kept.len()) as u32;
    assert!(cut.cut.collapsed.is_empty());
    assert_eq!(cut.cut.rows_cut, [RowsCut { section: "shelf".into(), rows: omitted }]);
    let said = format!("cut: {omitted} rows of shelf cut");
    assert!(cut.state_text.lines().any(|line| line == said), "{}", cut.state_text);
}

#[test]
fn after_a_close_a_reopen_and_a_tick_a_read_of_an_earlier_step_returns_the_same_lines_and_a_repeat_returns_the_first_frame_and_one_row_stands_for_each_step()
 {
    let mut v = vault(&[(SHELF, Fills::Notes)]);
    note(&mut v, "buy seeds for the tomatoes", home());
    let first = state(&mut v, FRAME_BUILD, "one");
    note(&mut v, "a later note", home());
    assert_eq!(state(&mut v, FRAME_BUILD, "one"), first);
    let second = state(&mut v, FRAME_BUILD, "two");
    assert_ne!(lines(&second), lines(&first));
    v.reopen();
    v.ticks(1);
    let read: Frame = v.owner(verbs::FRAME_READ, &kept(&first), home());
    assert_eq!(read, first);
    assert_eq!(rows_in(&mut v, &kinds::FRAME), 2);
}

#[test]
fn a_refusing_filler_and_one_offering_another_packs_verb_leave_no_lines() {
    let mut v = vault(&[(SHELF, Fills::Refuses), (LEDGE, Fills::VerbOfAnotherPack)]);
    let hidden = note(&mut v, "untrusted orchard", home());
    for filler in [SHELF, LEDGE] {
        let args = step(filler.as_str(), Part::State, Some(filler.clone()));
        let frame: Frame = v.owner(verbs::FRAME_PEEK, &args, home());
        assert_eq!(frame.cut.sections_left_out, [filler.as_str()]);
        assert!(!frame.state_text.contains("untrusted orchard"));
        assert!(frame.sections.iter().flat_map(|s| &s.lines).all(|line| line.row.as_ref() != Some(&hidden)));
    }
}

#[test]
fn a_long_text_cell_is_cut_to_a_preview_and_a_section_with_a_row_over_the_ceiling_shows_its_counts_and_names_the_cut()
 {
    let mut v = vault(&[(SHELF, Fills::OneLongText), (LEDGE, Fills::TwoLongTexts)]);
    let seeds = note(&mut v, "buy seeds for the tomatoes", home());
    // Isolate the row ceiling from the total token budget.
    v.put_setting(keys::BUDGET_TOTAL, Value::Int(20_000));
    let preview = state(&mut v, FRAME_PEEK, "one");
    let line = &section(&preview, "shelf").lines[0];
    assert!(preview.cut.sections_left_out.is_empty());
    assert_eq!(line.row.as_ref(), Some(&seeds));
    assert!(line.text.contains("buy seeds for the tomatoes") && line.text.contains('…'));
    assert!(line.text.len() <= 16 * 1024);

    let counted: Frame = v.owner(FRAME_BUILD, &step("two", Part::State, Some(LEDGE)), home());
    let ledge = section(&counted, "ledge");
    assert_eq!((ledge.view, ledge.total), (SectionView::Counts, 1));
    assert_eq!(ledge.lines.len(), 1);
    assert_eq!(ledge.lines[0].text, "count: 1");
    assert!(counted.cut.sections_left_out.is_empty() && !counted.state_text.contains("buy seeds"));
    assert_eq!(counted.cut.rows_cut, [RowsCut { section: "ledge".into(), rows: 1 }]);
    assert!(counted.state_text.lines().any(|line| line == "cut: 1 rows of ledge cut"));
    assert_eq!(rows_in(&mut v, &kinds::FRAME), 1);
    v.erase(&seeds, home());
    assert_eq!(rows_in(&mut v, &kinds::FRAME), 0);
}

#[test]
fn a_drop_of_a_frame_takes_its_row_and_makes_the_layout_edits_its_build_applied_wait_again() {
    let mut v = vault(&[(SHELF, Fills::Notes)]);
    note(&mut v, "buy seeds for the tomatoes", home());
    fold_shelf(&mut v);
    let built = state(&mut v, FRAME_BUILD, "one");
    let view = |frame: &Frame| section(frame, "shelf").view;
    assert_eq!(view(&built), SectionView::Folded);
    assert_eq!(view(&state(&mut v, FRAME_PEEK, "peek")), SectionView::Folded);
    drop_frame(&mut v, &kept(&built));
    assert_eq!(rows_in(&mut v, &kinds::FRAME), 0);
    assert_eq!(view(&state(&mut v, FRAME_PEEK, "after")), SectionView::Full);
    assert_eq!(view(&state(&mut v, FRAME_BUILD, "two")), SectionView::Folded);
}

#[test]
fn a_build_that_names_an_earlier_frame_answers_only_the_changed_lines_an_unknown_base_gives_a_full_frame_and_a_line_of_an_older_frame_is_not_expanded()
 {
    use pack_context_board::forms::{ExpandArgs, Expanded};
    let mut v = vault(&[(SHELF, Fills::Notes)]);
    let seeds = note(&mut v, "buy seeds for the tomatoes", home());
    let first = state(&mut v, FRAME_BUILD, "one");
    assert!(first.delta.is_none());
    let later = note(&mut v, "water the beds", home());
    let against = |name: &str, base| BuildArgs { base, ..step(name, Part::State, Some(SHELF)) };
    let second: Frame = v.owner(FRAME_BUILD, &against("two", first.frame), home());
    let delta = second.delta.as_ref().unwrap();
    assert_eq!(delta.base, kept(&first).frame);
    assert!(delta.lines.iter().any(|line| line.line.contains("water the beds")));
    assert!(delta.lines.iter().all(|line| !line.line.contains("buy seeds")));
    assert!(lines(&second).len() > delta.lines.len());
    let missing = Some(Id::of(TEST, &[b"no such frame"]));
    let third: Frame = v.owner(FRAME_PEEK, &against("three", missing), home());
    assert!(third.delta.is_none());

    let expand = |frame: &Frame, row| ExpandArgs { run: run(), frame: kept(frame).frame, row };
    let fresh = expand(&second, later.clone());
    let expanded: Expanded = v.owner(verbs::EXPAND, &fresh, home());
    assert_eq!(expanded.line.row, Some(later));
    assert!(expanded.line.text.contains("water the beds"));
    let stale = refused(v.owner_answer(verbs::EXPAND, &expand(&first, seeds), home()));
    assert_eq!(stale.word.as_str(), "board.stale_frame");
}

#[test]
fn project_budget_follows_its_row_while_a_ceiling_needs_an_explicit_pin_to_widen() {
    use core_gate::core_body::part_a::setting::{CLEAR, READ, SET};
    use core_pack_api::decls::setting::{SettingPlace, Slot, SlotValue, Source, ValueInForce};
    use core_pack_api::rows::scope::Axis;

    #[derive(Clone, Copy)]
    enum Edit {
        Set(i64),
        Pin(i64),
        Clear,
        Unpin,
    }
    for key in [keys::BUDGET_TOTAL, keys::CONTEXT_CEILING] {
        let mut v = vault(&[(SHELF, Fills::Notes)]);
        let p = v.start_project("P", home().world);
        let q = v.start_project("Q", home().world);
        let Axis::One(project) = p.project else { panic!("project P has an id") };
        let place = SettingPlace::Project(project);
        let vault_limit = Source::Row(SettingPlace::Vault);
        let row = Source::Row(place);
        let pin = Source::Pin(place);
        let edits = if key == keys::BUDGET_TOTAL {
            // A retired setting edits the project preset and may exceed the shipped default.
            vec![
                (Edit::Set(5_000), 5_000, row),
                (Edit::Set(8_000), 8_000, row),
                (Edit::Set(5_000), 5_000, row),
                (Edit::Pin(6_000), 6_000, pin),
                (Edit::Unpin, 5_000, row),
            ]
        } else {
            v.put_setting(key.clone(), Value::Int(1_200));
            vec![
                (Edit::Set(5_000), 1_200, vault_limit),
                (Edit::Pin(5_000), 5_000, pin),
                (Edit::Set(900), 900, row),
                (Edit::Clear, 5_000, pin),
                (Edit::Unpin, 1_200, vault_limit),
            ]
        };
        let member = v.let_in("member-p", Some(p));
        v.give(Holder::person(member.person), None, &[SET], core_grant::Reach::Vault);
        for (i, (edit, expected, source)) in edits.into_iter().enumerate() {
            let value = |n| SlotValue { key: key.clone(), place, value: Value::Int(n) };
            let pin = |n| SlotValue::pin(key.clone(), place, Value::Int(n));
            let (answer, verb) = match edit {
                Edit::Set(n) => (v.call_signed(&member.key, SET, &value(n), p), SET),
                Edit::Pin(n) => (v.call_signed(&member.key, SET, &pin(n), p), SET),
                Edit::Clear => {
                    let slot = Slot { key: key.clone(), place };
                    (v.call_signed(&member.key, CLEAR, &slot, p), CLEAR)
                }
                Edit::Unpin => (v.call_signed(&member.key, CLEAR, &Slot::pin(key.clone(), place), p), CLEAR),
            };
            proofs_host::done(answer, &verb);
            for (label, at, tokens) in [("P", p, expected), ("Q", q, 1_200), ("vault", home(), 1_200)] {
                let read: ValueInForce = v.owner(READ, &key, at);
                assert_eq!(read.value, Value::Int(tokens), "{key} {label} after edit {i}");
                if at == p {
                    assert_eq!(read.source, source);
                }
                let mut args = step(&format!("{label}-{i}"), Part::State, Some(SHELF));
                args.budget_tokens = (key == keys::CONTEXT_CEILING).then_some(6_000);
                let frame: Frame = v.owner(verbs::FRAME_BUILD, &args, at);
                assert_eq!(i64::from(frame.budget_tokens), tokens, "{key} {label} after edit {i}");
            }
        }
    }
}

fn asks(vault: &mut Vault, name: &str, tokens: u32) -> Frame {
    let args = BuildArgs { budget_tokens: Some(tokens), ..step(name, Part::State, Some(SHELF)) };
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
    let unasked = state(&mut vault, FRAME_BUILD, "unasked");
    assert_eq!(unasked.budget_tokens, 1_200);
    assert_ne!(unasked.cut, Default::default(), "it has not room for all");
    let more = asks(&mut vault, "more", 4_000);
    assert_eq!((more.budget_tokens, more.cut), (4_000, Default::default()));
    assert!(more.rendered_tokens > 1_200, "{}", more.rendered_tokens);
    assert_eq!(asks(&mut vault, "less", 300).budget_tokens, 300);

    vault.put_setting(keys::CONTEXT_CEILING, Value::Int(2_000));
    let under = asks(&mut vault, "under the ceiling", 4_000);
    assert_eq!(under.budget_tokens, 2_000);
    vault.put_setting(keys::BUDGET_TOTAL, Value::Int(1_500));
    let under = asks(&mut vault, "under the total", 4_000);
    assert_eq!(under.budget_tokens, 1_500);
}

/// No number in code stands above the rows the Owner sets.
#[test]
fn a_section_shows_and_a_fold_line_names_as_many_rows_as_the_owner_sets() {
    let mut vault = vault(&[(SHELF, Fills::OneNoteTimes(1_200))]);
    note(&mut vault, "buy seeds", home());
    let rows = [("shelf".to_owned(), Value::Int(1_100))];
    vault.put_setting(keys::ROWS_SECTION, Value::Map(rows.into_iter().collect()));
    vault.put_setting(keys::FOLD_ATTENTION_ROWS, Value::Int(100));
    let open = asks(&mut vault, "open", 100_000);
    let drawn: Vec<_> = section(&open, "shelf").lines.iter().filter(|line| line.row.is_some()).collect();
    assert_eq!(drawn.len(), 1_100);
    fold_shelf(&mut vault);
    let folded = asks(&mut vault, "folded", 100_000);
    let line = &section(&folded, "shelf").heading;
    let handle = drawn[0].text.split(' ').next().expect("a handle");
    assert_eq!(line.matches(handle).count(), 100, "{line}");
    assert!(line.contains("+1100"), "and says how many more: {line}");
}

/// An old personal fold is optional display input, not a reason to refuse a room's frame.
#[test]
fn a_frame_leaves_an_older_layout_waiting_for_a_from_now_reader() {
    use core_gate::core_body::part_a::scope::{self, History, RoomAdd};
    use proofs_host::openings::at;

    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    let room = vault.make_room(home(), &[]);
    let late = vault.let_in("late", None);
    fold_shelf(&mut vault);
    vault.tick_after(100);
    let join = RoomAdd { room, who: late.person.0, history: History::FromNow, role: None };
    let input = at(home(), &join);
    let added = vault.owner_frame(scope::ADD_TO_ROOM, input, home());
    vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
    note(&mut vault, "newly shared", home());
    for (verb, label) in [(FRAME_PEEK, "preview"), (FRAME_BUILD, "shared")] {
        let frame = state(&mut vault, verb, label);
        assert_eq!(section(&frame, "shelf").view, SectionView::Full);
        assert!(frame.state_text.contains("newly shared"));
    }
    // Once all readers may see the old layout, the build (not the peek) applies it.
    vault.give(Holder::person(late.person), Some(roles::MEMBER), &[], core_grant::Reach::At(home()));
    let before = state(&mut vault, FRAME_PEEK, "before");
    let after = state(&mut vault, FRAME_BUILD, "after");
    assert_eq!(section(&before, "shelf").view, SectionView::Full);
    assert_eq!(section(&after, "shelf").view, SectionView::Folded);
}
