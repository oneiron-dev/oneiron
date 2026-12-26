//! The renderer's unit tests and properties.

use super::*;
use core_pack_api::base::register::Name;
use proptest::prelude::*;

fn quarter_bytes(text: &str) -> usize {
    text.len().div_ceil(4)
}
fn rules(order: &'static [CollapseRank], fenced: bool) -> RenderRules<'static> {
    RenderRules { order, fenced_as_data: fenced, count_tokens: &quarter_bytes }
}
fn key(n: u8) -> RowKey {
    RowKey::new(Name::new("notes.note"), vec![n])
}
fn lines(prefix: &str, count: usize) -> Vec<String> {
    (0..count).map(|n| format!("{prefix} row {n} with some words")).collect()
}
const PLAIN: SectionPolicy = SectionPolicy { pinned: false, rank: None };
const PINNED: SectionPolicy = SectionPolicy { pinned: true, rank: None };
fn at(rank: CollapseRank) -> SectionPolicy {
    SectionPolicy { pinned: false, rank: Some(rank) }
}
fn section(name: &str, pinned: usize, detail: usize, policy: SectionPolicy) -> Section {
    let keys = (0..detail).map(|n| Some(key(n as u8))).collect();
    Section::new(name, lines(&format!("{name} pinned"), pinned), lines(name, detail), vec![format!("{detail} rows")], policy, &rules(&COLLAPSE_ORDER, true)).unwrap().with_row_keys(keys)
}
static HEADER: Header = Header { epoch: 7, scope: String::new() };
fn input(sections: &[Section]) -> FrameInput<'_> {
    FrameInput { header: &HEADER, sections, you: None, changes: &[] }
}
fn cap(tokens: usize) -> BudgetRequest {
    BudgetRequest { default_tokens: tokens, caller_limit_tokens: None }
}

#[test]
fn the_escapes_make_one_line_and_escape_each_character_once() {
    assert_eq!(escape_text("a&<b>\n\u{2028}\u{2029}c"), "a&amp;&lt;b&gt;   c");
    assert_eq!(escape_text("&amp;"), "&amp;amp;");
    assert_eq!(escape_text("\"'"), "\"'");
    assert_eq!(escape_attribute("\"'<"), "&quot;&apos;&lt;");
    assert_eq!(quoted_leaf("a\"b\\c\rd"), "\"a\\\"b\\\\c d\"");
}

#[test]
fn a_section_refuses_a_pinned_rank_a_missing_count_and_a_count_larger_than_its_rows() {
    let rules = rules(&COLLAPSE_ORDER, true);
    let new = |detail: Vec<String>, counts: Vec<String>, policy| Section::new("MEMORIES world=a", Vec::new(), detail, counts, policy, &rules);
    assert_eq!(new(Vec::new(), Vec::new(), SectionPolicy { pinned: true, rank: Some(CollapseRank::Worlds) }), Err(FrameError::PinnedSectionHasRank { section: "MEMORIES world=a".into() }));
    assert_eq!(new(vec!["a".into()], Vec::new(), at(CollapseRank::MemorySnippets)), Err(FrameError::MissingCountFallback { section: "MEMORIES world=a".into() }));
    assert_eq!(new(vec!["a".into()], vec!["a much longer count row".into()], at(CollapseRank::MemorySnippets)), Err(FrameError::NonReducingCountFallback { section: "MEMORIES world=a".into() }));
    // The hints rank needs no count; an empty detail view has nothing to reduce.
    assert!(new(vec!["a".into()], Vec::new(), at(CollapseRank::Hints)).is_ok());
    let empty = new(Vec::new(), vec!["0 memories, and a long count line".into()], at(CollapseRank::MemorySnippets)).unwrap();
    assert_eq!(empty.layout_key(), "memories");
}

#[test]
fn the_ladder_collapses_in_its_order_stops_when_the_frame_fits_and_never_collapses_a_pinned_section() {
    let sections = [section("PINS", 2, 0, PINNED), section("TASKS", 0, 4, at(CollapseRank::Tasks)), section("WORLDS", 0, 40, at(CollapseRank::Worlds)), section("NOTES", 0, 4, at(CollapseRank::OtherPacks))];
    let full = render(&input(&sections), cap(usize::MAX), &rules(&COLLAPSE_ORDER, true));
    assert!(full.settled.applied.is_empty() && !full.settled.floor_exceeds_cap);
    // Worlds first in this order: collapsing it alone makes the frame fit, so the ladder stops there.
    const WORLDS_FIRST: [CollapseRank; 2] = [CollapseRank::Worlds, CollapseRank::Tasks];
    let fits = render(&input(&sections), cap(full.settled.rendered_tokens / 2), &rules(&WORLDS_FIRST, true));
    assert_eq!(fits.settled.applied, vec![CollapseRank::Worlds]);
    let views: Vec<SettledView> = fits.settled.sections.iter().map(|section| section.view).collect();
    assert_eq!(views, vec![SettledView::Full, SettledView::Full, SettledView::Counts, SettledView::Full]);
    assert!(fits.settled.sections.iter().all(|section| section.rows_cut == 0));
    // Under a cap of nothing every step runs, in the default order; the pinned section keeps its rows.
    let none = render(&input(&sections), cap(0), &rules(&COLLAPSE_ORDER, true));
    assert_eq!(none.settled.applied, COLLAPSE_ORDER.to_vec());
    assert_eq!(none.settled.sections[0].rows, sections[0].pinned_rows().to_vec());
    assert!(none.settled.floor_exceeds_cap);
    // A rank the Setting names twice is one step.
    const TWICE: [CollapseRank; 3] = [CollapseRank::Tasks, CollapseRank::Tasks, CollapseRank::Worlds];
    assert_eq!(render(&input(&sections), cap(0), &rules(&TWICE, true)).settled.applied, vec![CollapseRank::Tasks, CollapseRank::Worlds]);
}

#[test]
fn the_hints_step_takes_only_hints_and_never_grows_a_collapsed_section_back() {
    let hinted = section("TASKS", 0, 2, at(CollapseRank::Tasks)).with_hint_rows(lines("fits:", 30)).unwrap();
    let sections = [hinted.clone()];
    let full = render(&input(&sections), cap(usize::MAX), &rules(&COLLAPSE_ORDER, true));
    const HINTS: [CollapseRank; 1] = [CollapseRank::Hints];
    let no_hints = render(&input(&sections), cap(full.settled.rendered_tokens / 2), &rules(&HINTS, true));
    assert_eq!(no_hints.settled.sections[0].rows, hinted.detail_rows().to_vec());
    assert_eq!(no_hints.settled.sections[0].view, SettledView::Full);
    const TASKS_THEN_HINTS: [CollapseRank; 2] = [CollapseRank::Tasks, CollapseRank::Hints];
    let collapsed = render(&input(&sections), cap(0), &rules(&TASKS_THEN_HINTS, true));
    assert_eq!(collapsed.settled.applied, TASKS_THEN_HINTS.to_vec());
    assert_eq!(collapsed.settled.sections[0].view, SettledView::Counts);
    assert!(collapsed.settled.sections[0].rows.iter().all(|row| !row.starts_with("fits:")));
}

#[test]
fn a_fitted_section_keeps_whole_rows_from_the_top_and_never_splits_a_typed_row() {
    let rules = rules(&COLLAPSE_ORDER, true);
    let tasks = section("TASKS", 1, 10, PLAIN);
    let share = section_tokens("TASKS", tasks.pinned_rows().iter().chain(&[tasks.detail_rows()[..3].to_vec(), vec!["+7 more".to_owned()]].concat()), &rules);
    let fitted = tasks.fitted(share, &rules);
    assert_eq!(fitted.detail_rows(), [&tasks.detail_rows()[..3], &["+7 more".to_owned()]].concat());
    assert_eq!(fitted.pinned_rows(), tasks.pinned_rows());
    assert_eq!(fitted.shown, Some(vec![key(0), key(1), key(2)]));
    assert!(fitted.full_view_tokens(&rules) <= share);
    // No room beside the `+N more` row: the count rows.
    assert_eq!(tasks.fitted(0, &rules).detail_rows(), tasks.count_rows());
    // A typed row drawn on two physical rows is shown whole or not at all.
    let snippet = Section::new("MEMORIES", Vec::new(), lines("m", 4), vec!["4 rows".into()], PLAIN, &rules).unwrap().with_row_keys(vec![Some(key(1)), Some(key(2)), Some(key(2)), Some(key(3))]);
    let two = section_tokens("MEMORIES", [snippet.detail_rows()[..2].to_vec(), vec!["+2 more".to_owned()]].concat().iter(), &rules);
    assert_eq!(snippet.fitted(two, &rules).detail_rows(), [snippet.detail_rows()[..1].to_vec(), vec!["+3 more".to_owned()]].concat());
    // A row a pin holds joins the floor and stays under any share.
    let held = tasks.clone().with_held_rows(vec![key(9)]).fitted(0, &rules);
    assert!(held.pinned_rows().contains(&tasks.detail_rows()[9]));
}

#[test]
fn frame_keeps_detail_when_counts_would_cost_more_tokens() {
    let rules = rules(&COLLAPSE_ORDER, true);
    let tasks = Section::new(
        "TASKS",
        Vec::new(),
        vec!["one".into(), "a long second task that does not fit".into()],
        vec!["2 tasks, both still running".into()],
        at(CollapseRank::Tasks),
        &rules,
    )
    .unwrap()
    .with_row_keys(vec![Some(key(1)), Some(key(2))]);
    let share = quarter_bytes("TASKS\none\n+1 more");
    let fitted = tasks.fitted(share, &rules);
    assert_eq!(fitted.detail_rows(), ["one", "+1 more"]);
    assert_eq!(fitted.shown, Some(vec![key(1)]));
    assert_eq!(fitted.full_view_tokens(&rules), share);
}

#[test]
fn a_folded_section_keeps_its_floor_and_kept_rows_and_its_line_stays_under_the_row_ceiling() {
    let notes = section("NOTES", 1, 4, PLAIN).with_held_rows(vec![key(3)]);
    let folded = notes.folded("é".repeat(MAX_ROW_BYTES), &[key(1)]);
    assert!(folded.is_folded() && folded.header_line().len() <= MAX_ROW_BYTES && folded.header_line().ends_with('…'));
    assert_eq!(folded.pinned_rows(), [notes.pinned_rows()[0].clone(), notes.detail_rows()[1].clone(), notes.detail_rows()[3].clone()]);
    assert!(folded.detail_rows().is_empty() && folded.count_rows().is_empty());
    assert_eq!(folded.shown, Some(vec![key(1), key(3)]));
    assert_eq!(notes.folded("3 · open".into(), &[]).header_line(), "NOTES 3 · open");
}

#[test]
fn a_guest_section_renders_after_the_envelope_as_evidence_with_its_host_escaped() {
    let sections = [section("NOTES", 0, 1, PLAIN), section("ROOM", 0, 1, PLAIN).from_guest("host\"><x")];
    let text = render(&input(&sections), cap(usize::MAX), &rules(&COLLAPSE_ORDER, true)).text;
    let close = text.find("</memory>").unwrap();
    let guest = text.find("<evidence role=\"guest\" host=\"host&quot;&gt;&lt;x\" consolidatable=\"false\">").unwrap();
    assert!(text.find("NOTES").unwrap() < close && close < guest && text.ends_with("</evidence>"));
}

#[test]
fn a_split_frame_has_one_cap_over_both_parts_and_the_epoch_rides_the_query_part() {
    let sections = [section("NOTES", 0, 2, PLAIN), section("MEMORIES", 0, 2, PLAIN)];
    let rules = rules(&COLLAPSE_ORDER, true);
    let split = render_split(&input(&sections), &[Part::State, Part::Query], cap(usize::MAX), &rules);
    let query = split.query.clone().unwrap();
    assert!(split.state.starts_with("<memory surface=\"board\" part=\"state\"") && !split.state.contains("epoch="));
    assert!(query.starts_with("<memory surface=\"board\" part=\"query\" epoch=\"7\">") && query.contains("MEMORIES") && !split.state.contains("MEMORIES"));
    assert_eq!(split.render.text, format!("{}\n{query}", split.state));
    assert_eq!(split.render.settled.rendered_tokens, quarter_bytes(&split.render.text));
    // A section past the end of `parts` rides the state part; with none on the query part there is none.
    assert_eq!(render_split(&input(&sections), &[], cap(usize::MAX), &rules).query, None);
    // Under one cap the two parts together fit, or only their floors are left.
    let half = split.render.settled.rendered_tokens / 2;
    let tight = render_split(&input(&sections), &[Part::State, Part::Query], cap(half), &rules);
    assert_eq!(tight.render.text, format!("{}\n{}", tight.state, tight.query.clone().unwrap()));
    assert!(tight.render.settled.rendered_tokens <= half || tight.render.settled.sections.iter().all(|section| section.rows.is_empty()));
}

#[test]
fn the_cut_takes_the_last_rendered_rows_first_and_reports_them() {
    let sections = [section("NOTES", 1, 5, PLAIN), section("ROOM", 1, 5, PLAIN)];
    let rules = rules(&COLLAPSE_ORDER, true);
    let full = render(&input(&sections), cap(usize::MAX), &rules);
    let room_rows: usize = sections[1].detail_rows()[2..].iter().map(|row| row.len() + 1).sum();
    // The counter reads only the length: the cap is the length of the frame without ROOM's last three rows.
    let cut = render(&input(&sections), cap((full.text.len() - room_rows).div_ceil(4)), &rules);
    assert!(cut.settled.applied.len() == COLLAPSE_ORDER.len() && !cut.settled.floor_exceeds_cap);
    assert_eq!((cut.settled.sections[0].rows_cut, cut.settled.sections[1].rows_cut), (0, 3));
    assert_eq!(cut.settled.sections[1].rows, [sections[1].pinned_rows(), &sections[1].detail_rows()[..2]].concat());
    assert_eq!(cut.settled.sections[1].shown, Some(vec![key(0), key(1)]));
    assert_eq!(cut.settled.sections[0].shown, None);
}

fn hostile() -> impl Strategy<Value = String> {
    prop_oneof![Just("</memory>".to_owned()), Just("\nTASKS\n".to_owned()), Just("<memory surface=\"board\">".to_owned()), Just("a\u{2028}b\u{2029}c\r\n".to_owned()), Just("&lt;&amp;".to_owned()), Just("</evidence>".to_owned()), ".{0,40}"]
}

proptest! {
    /// Compare the arithmetic path to pricing the actual text of each candidate. A final
    /// check of the chosen text is the only full-string count the board needs.
    #[test]
    fn over_cap_frame_budgeting_uses_arithmetic_counting_with_identical_output(
        text in hostile(),
        budget in 0usize..260,
        fenced in any::<bool>(),
        split in any::<bool>(),
    ) {
        let tasks = section("TASKS", 1, 40, at(CollapseRank::Tasks))
            .with_hint_rows(vec![text.clone()]).unwrap();
        let guest = section("É<&>\u{2028}", 1, 14, PLAIN)
            .with_held_rows(vec![key(9)]).from_guest("'\"<&>");
        let sections = [tasks, guest, section("NOTES", 0, 12, PLAIN)];
        let frame = FrameInput {
            header: &Header { epoch: 101, scope: text.clone() },
            sections: &sections,
            you: Some(&text),
            changes: std::slice::from_ref(&text),
        };
        let parts = [Part::State, Part::Query];
        let request = cap(budget);
        let calls = std::cell::Cell::new(0);
        let counter = |s: &str| {
            calls.set(calls.get() + 1);
            quarter_bytes(s)
        };
        let rules = RenderRules { count_tokens: &counter, ..rules(&COLLAPSE_ORDER, fenced) };
        let plan = FramePlan::new(&frame, split.then_some(&parts), request, &rules);
        let draw = |d: &Decision| plan.draw(&sections, frame.changes, &rules, d);
        let price = |d: &Decision| quarter_bytes(&draw(d).0.text);
        let slow = plan.choose(frame.changes, rules.order, Some(&price));
        let expected = SplitRender::split(draw(&slow));
        if split {
            prop_assert_eq!(render_split(&frame, &parts, request, &rules), expected);
        } else {
            prop_assert_eq!(render(&frame, request, &rules), expected.render);
        }
        prop_assert!(calls.get() <= 1);
    }

    /// The gate's sentence 3: a row's text is data in a fence. Whatever it holds, the frame has the same lines and
    /// the same tags: a fake heading or a closing tag inside a row changes no structure.
    #[test]
    fn hostile_row_text_changes_no_structure_of_the_frame(rows in prop::collection::vec(prop::collection::vec(hostile(), 0..6), 1..4), you in hostile(), budget in 0usize..400) {
        let rules = rules(&COLLAPSE_ORDER, true);
        let sections: Vec<Section> = rows.iter().enumerate().map(|(index, rows)| Section::new(format!("S{index} {}", rows.first().cloned().unwrap_or_default()), rows.clone(), rows.clone(), vec!["n rows".into()], PLAIN, &rules).unwrap().with_hint_rows(rows.clone()).unwrap()).collect();
        let frame = FrameInput { header: &Header { epoch: 1, scope: you.clone() }, sections: &sections, you: Some(&you), changes: std::slice::from_ref(&you) };
        for request in [cap(usize::MAX), cap(budget)] {
            let render = render(&frame, request, &rules);
            let drawn: usize = render.settled.sections.iter().map(|section| 1 + section.rows.len()).sum();
            prop_assert_eq!(render.text.split('\n').count(), 4 + drawn + 1);
            prop_assert_eq!(render.text.matches('<').count(), 2);
            prop_assert_eq!(render.text.matches('>').count(), 2);
            prop_assert!(render.text.starts_with("<memory surface=\"board\"") && render.text.ends_with("\n</memory>"));
        }
    }

    /// The gate's sentence 4: after the ladder the rows below each floor are cut, across all sections, last
    /// rendered first; no floor row and no held row is ever cut; the frame fits whenever the floors alone fit; the
    /// cut is reported.
    #[test]
    fn the_cut_spares_floors_and_held_rows_fits_when_the_floors_fit_and_is_reported(shape in prop::collection::vec((0usize..3, 0usize..8, prop::collection::vec(0u8..8, 0..3)), 1..5), budget in 0usize..600) {
        let rules = rules(&COLLAPSE_ORDER, true);
        let sections: Vec<Section> = shape.iter().enumerate().map(|(index, (pinned, detail, held))| section(&format!("S{index}"), *pinned, *detail, PLAIN).with_held_rows(held.iter().map(|n| key(*n)).collect())).collect();
        let render = render(&input(&sections), cap(budget), &rules);
        let mut later_has_uncut = false;
        for (section, settled) in sections.iter().zip(&render.settled.sections).rev() {
            let floor = section.pinned_rows().len();
            prop_assert_eq!(&settled.rows[..floor], section.pinned_rows());
            let held: Vec<&String> = section.detail_rows().iter().zip(section.row_keys()).filter(|(_, key)| key.as_ref().is_some_and(|key| section.held.contains(key))).map(|(row, _)| row).collect();
            prop_assert!(held.iter().all(|row| settled.rows.contains(row)));
            prop_assert_eq!(settled.rows_cut, section.detail_rows().len() - (settled.rows.len() - floor));
            // Last rendered first: a section keeps rows the cut could take only when every later one does.
            if settled.rows_cut > 0 {
                prop_assert!(!later_has_uncut);
            }
            later_has_uncut |= settled.rows.len() - floor > held.len();
        }
        if render.settled.floor_exceeds_cap {
            prop_assert!(!later_has_uncut);
        } else {
            prop_assert!(render.settled.rendered_tokens <= budget);
        }
    }
}
