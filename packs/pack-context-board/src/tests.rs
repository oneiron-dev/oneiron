//! The declaration and the board's own pure parts. (The properties of the four ported modules arrive with their
//! bodies.)

use crate::{body, declaration, keys, kinds, port, verbs, words};
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::ReaderRule;
use core_pack_api::{CompiledBody, Declaration, Reach, Undo};
use crate::delta::{AppliedState, ApplyOutcome, Base, FrameKind, Snapshot, StreamFrame};
use crate::forms::DeltaLine;
use crate::forms::LayoutEdit;
use crate::frame::{CollapseRank, RenderRules, Section, SectionPolicy, one_line};
use crate::layout::{self, FoldBaseline, FoldCounts, FoldSummary, Layout, LayoutError, SectionFilter, SectionFold, SectionLayout};
use core_pack_api::rows::store::RowKey;
use crate::turn_opener::{TurnWake, WakeSeen, is_turn_opener_line, turn_opener_line, turn_wake_line, wake_batch_opener};
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;
use std::collections::BTreeMap;

#[test]
fn the_declaration_is_pinned_and_reads_back_as_written_and_every_refusal_ends_in_a_declared_word() {
    let decl = declaration();
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERRORS {
        assert!(decl.words.error_words.contains(word));
    }
    assert_eq!(decl.words.receipt_words, vec![words::NONE]);
}

#[test]
fn the_port_has_one_operation_inside_the_vault_and_a_member_holds_every_verb_but_the_fold() {
    let decl = declaration();
    let [offered] = decl.ports_offered.as_slice() else { panic!("one port") };
    assert_eq!((offered.name.clone(), offered.operations.len(), offered.operation(&port::FILL).map(|operation| operation.reach)), (port::SECTION, 1, Some(Reach::Inside)));
    let [member] = decl.words.role_presets.as_slice() else { panic!("one preset") };
    assert_eq!(member.role, roles::MEMBER);
    assert!(!member.powers.contains(&verbs::FRAME_FOLD) && member.powers.len() == decl.verbs.len() - 1);
    // Every undo names a verb the pack declares.
    for verb in &decl.verbs {
        if let core_pack_api::Access::Write { undo: Undo::ByVerb { verb: undone_by }, .. } = &verb.access {
            assert!(decl.verbs.iter().any(|other| &other.name == undone_by), "{} is undone by a declared verb", verb.name);
        }
    }
}

#[test]
fn a_frame_and_a_pin_are_shown_to_readers_of_their_sources_and_the_one_risky_key_is_the_fence() {
    let decl = declaration();
    let rule = |kind| decl.kinds.iter().find(|declared| declared.name == kind).map(|declared| declared.readers);
    assert_eq!((rule(kinds::FRAME), rule(kinds::PIN), rule(kinds::LAYOUT)), (Some(ReaderRule::ReadersOfSources), Some(ReaderRule::ReadersOfSources), Some(ReaderRule::Undeclared)));
    let risky: Vec<_> = decl.keys.iter().filter(|key| !key.set_by.is_normal()).map(|key| key.name.clone()).collect();
    assert_eq!(risky, vec![keys::OUTSIDE_TEXT_FENCED_AS_DATA]);
}

fn snapshot(epoch: u64, rows: &BTreeMap<String, String>) -> Snapshot {
    Snapshot { epoch, keyframe: rows.values().cloned().collect::<Vec<_>>().join("\n"), rows: rows.clone() }
}

fn rows() -> impl Strategy<Value = BTreeMap<String, String>> {
    proptest::collection::btree_map("[a-c]{1,2}[\n\u{2028}]?", "[x-z \n]{0,4}", 0..6)
}

#[test]
fn a_frame_applied_before_any_keyframe_or_of_an_older_epoch_changes_nothing() {
    let mut held = AppliedState::default();
    let delta = |epoch| StreamFrame { epoch, kind: FrameKind::Delta(vec![DeltaLine { key: "a".into(), line: "b".into() }]) };
    assert_eq!(held.apply(delta(3)), ApplyOutcome::IgnoredUntilKeyframe { held_epoch: None });
    assert_eq!(held.apply(StreamFrame { epoch: 3, kind: FrameKind::Keyframe("full".into()) }), ApplyOutcome::KeyframeTaken { previous_epoch: None });
    assert_eq!(held.apply(delta(2)), ApplyOutcome::IgnoredStale { held_epoch: Some(3) });
    assert_eq!(held.apply(delta(4)), ApplyOutcome::IgnoredUntilKeyframe { held_epoch: Some(3) });
    assert_eq!(held.apply(StreamFrame { epoch: 2, kind: FrameKind::Keyframe("old".into()) }), ApplyOutcome::IgnoredStale { held_epoch: Some(3) });
    assert_eq!((held.keyframe.as_deref(), held.delta_overlay.len()), (Some("full"), 0), "nothing of the ignored frames is held");
    assert_eq!(held.apply(delta(3)), ApplyOutcome::DeltaApplied { rows: 1 });
    assert_eq!(held.apply(StreamFrame { epoch: 4, kind: FrameKind::Keyframe("next".into()) }), ApplyOutcome::KeyframeTaken { previous_epoch: Some(3) });
    assert!(held.delta_overlay.is_empty(), "a keyframe clears the overlay");
}

#[test]
fn a_batch_of_wakes_opens_as_a_task_wake_then_a_room_wake_then_a_review_wake_and_an_empty_batch_has_no_opener() {
    let at = Moment(1_767_225_600_000);
    let (task, room, review) = (WakeSeen { review: false, room: false }, WakeSeen { review: false, room: true }, WakeSeen { review: true, room: false });
    let wake_of = |wakes: &[WakeSeen]| wake_batch_opener(wakes, at);
    assert_eq!(wake_of(&[]), None);
    assert_eq!(wake_of(&[review, room, task]), Some(turn_wake_line(at, TurnWake::Task)), "a batch that names a task is a task wake");
    assert_eq!(wake_of(&[review, room]), Some(turn_wake_line(at, TurnWake::Room)), "else one that names a room turn is a room wake");
    assert_eq!(wake_of(&[review, review]), Some(turn_wake_line(at, TurnWake::Review)), "one of reviews only is a review wake");
    assert_eq!(turn_opener_line(at), "<turn now=\"2026-01-01T00:00:00Z\"/>");
    assert_eq!(turn_wake_line(at, TurnWake::Channel), "<turn now=\"2026-01-01T00:00:00Z\" wake=\"channel\" response=\"optional\"/>");
    assert_eq!(turn_opener_line(Moment(u64::MAX)), "<turn now=\"1970-01-01T00:00:00Z\"/>", "a moment no calendar holds reads as the epoch");
}

fn layout_of(sections: &[(&str, SectionLayout)]) -> Layout {
    Layout { sections: sections.iter().map(|(key, section)| ((*key).to_owned(), section.clone())).collect() }
}

fn share(percent: u8) -> SectionLayout {
    SectionLayout { share_pct: Some(percent), ..SectionLayout::default() }
}

fn a_row(number: usize) -> RowKey {
    RowKey::new(crate::kinds::PIN, number.to_be_bytes().to_vec())
}

#[test]
fn a_layout_past_one_of_its_bounds_is_refused_with_the_bound_it_broke() {
    let folded = |fold: SectionFold| SectionLayout { fold: Some(fold), ..SectionLayout::default() };
    let filtered = |status: Vec<String>| SectionLayout { filter: Some(SectionFilter { who: None, status }), ..SectionLayout::default() };
    let many: Vec<(String, SectionLayout)> = (0..=layout::LAYOUT_SECTIONS_MAX).map(|number| (format!("s{number}"), share(1))).collect();
    assert_eq!(Layout { sections: many.into_iter().collect() }.validate(), Err(LayoutError::TooManySections { max: 32 }));
    assert_eq!(layout_of(&[("Tasks", share(1))]).validate(), Err(LayoutError::InvalidKey { key: "Tasks".into() }));
    assert_eq!(layout_of(&[("tasks", share(101))]).validate(), Err(LayoutError::SharePastCap { key: "tasks".into(), share: 101 }));
    assert_eq!(layout_of(&[("tasks", share(60)), ("worlds", share(41))]).validate(), Err(LayoutError::SharesPastCap { total: 101 }));
    assert_eq!(layout_of(&[("tasks", share(60)), ("worlds", share(40))]).validate(), Ok(()), "shares may sum to the whole cap");
    assert_eq!(layout_of(&[("tasks", folded(SectionFold { note: Some("n".repeat(513)), ..SectionFold::default() }))]).validate(), Err(LayoutError::NoteTooLong { key: "tasks".into(), bytes: 513, max: 512 }));
    assert_eq!(layout_of(&[("tasks", folded(SectionFold { keep: (0..65).map(a_row).collect(), ..SectionFold::default() }))]).validate(), Err(LayoutError::TooManyKept { key: "tasks".into(), count: 65, max: 64 }));
    assert_eq!(layout_of(&[("tasks", filtered((0..9).map(|number| format!("s{number}")).collect()))]).validate(), Err(LayoutError::TooManyStatuses { key: "tasks".into(), count: 9, max: 8 }));
    assert_eq!(layout_of(&[("tasks", filtered(vec!["Not A Token".into()]))]).validate(), Err(LayoutError::InvalidStatus { key: "tasks".into(), status: "Not A Token".into() }));
}

#[test]
fn a_fold_line_shows_the_total_its_change_since_the_fold_each_count_that_is_not_zero_the_open_command_and_the_note() {
    let summary = FoldSummary::total(7).count_rows("running", 4, vec!["a1".into(), "b2".into(), "c3".into(), "d4".into()]).count("failed", 0).count("done", 3);
    let fold = SectionFold { note: Some("back on friday".into()), ..SectionFold::default() };
    let baseline = FoldBaseline { total: 5, counts: [("running".to_owned(), 4), ("done".to_owned(), 1)].into_iter().collect() };
    assert_eq!(layout::fold_line("tasks", &summary, &fold, Some(&baseline), 3), "7 (+2 since fold) · 4 running: a1, b2, c3 +1 · 3 done (+2) · open: board.layout.set({unfold: \"tasks\"}) · note: back on friday");
    assert_eq!(layout::fold_line("tasks", &summary, &SectionFold::default(), None, 0), "7 · 4 running · 3 done · open: board.layout.set({unfold: \"tasks\"})", "with no attention rows a count stands alone, and an empty note is not shown");
    assert_eq!(summary.baseline(), FoldBaseline { total: 7, counts: [("running".to_owned(), 4), ("failed".to_owned(), 0), ("done".to_owned(), 3)].into_iter().collect() });
}

#[test]
fn a_fold_keeps_the_counts_of_its_activation_and_a_fold_that_has_a_baseline_keeps_it() {
    let seen: BTreeMap<String, FoldCounts> = [("tasks".to_owned(), FoldCounts { total: FoldBaseline { total: 9, counts: BTreeMap::new() }, sections: [("TASKS".to_owned(), FoldBaseline { total: 9, counts: BTreeMap::new() })].into_iter().collect() })].into_iter().collect();
    let staged = Layout::default().with_edit(&LayoutEdit::Fold { section: "tasks".into(), note: None, keep: vec![a_row(1)] }).with_edit(&LayoutEdit::Fold { section: "worlds".into(), note: None, keep: Vec::new() });
    assert!(staged.fold("tasks").is_some_and(|fold| fold.baseline.is_none()), "a staged fold carries no baseline");
    let applied = staged.with_fold_baselines(&seen);
    assert_eq!(applied.fold("tasks").and_then(|fold| fold.baseline.clone()).map(|baseline| baseline.total), Some(9));
    assert_eq!(applied.fold("tasks").map(|fold| fold.section_baselines.len()), Some(1));
    assert_eq!(applied.fold("worlds").map(|fold| fold.baseline.clone()), Some(None), "a key the build did not see keeps none");
    let later: BTreeMap<String, FoldCounts> = [("tasks".to_owned(), FoldCounts { total: FoldBaseline { total: 50, counts: BTreeMap::new() }, sections: BTreeMap::new() })].into_iter().collect();
    assert_eq!(applied.clone().with_fold_baselines(&later).fold("tasks"), applied.fold("tasks"), "a baseline once set stands");
}

fn count_four_bytes(text: &str) -> usize {
    crate::body::count_tokens(text)
}

fn rules() -> RenderRules<'static> {
    RenderRules { order: &crate::frame::COLLAPSE_ORDER, fenced_as_data: true, count_tokens: &count_four_bytes }
}

/// A section named `name` with `rows` detail rows, each with a row key, a count row and a live summary.
fn section(name: &str, rows: usize, pinned: bool) -> Section {
    let policy = SectionPolicy { pinned, rank: (!pinned).then_some(CollapseRank::OtherPacks) };
    let detail: Vec<String> = (0..rows).map(|number| format!("row {number} of {name} with some words to count")).collect();
    let counts = if pinned { Vec::new() } else { vec![format!("count: {rows}")] };
    let made = Section::new(name, Vec::new(), detail, counts, policy, &rules()).expect("a section the rules take");
    made.with_row_keys((0..rows).map(|number| Some(a_row(number))).collect()).with_fold_summary(FoldSummary::total(rows).count("open", rows))
}

#[test]
fn a_fold_renders_one_line_beside_the_rows_it_keeps_and_a_pinned_section_and_an_empty_layout_change_nothing() {
    let sections = vec![section("TASKS one", 5, false), section("PINS", 2, true), section("TASKS two", 3, false)];
    let untouched = layout::apply_layout(&sections, &Layout::default(), 1_000, 3, &rules());
    assert_eq!((untouched.sections.as_slice(), untouched.folded.len(), untouched.fitted.len()), (sections.as_slice(), 0, 0), "an empty layout leaves every section as it was");

    let folds = Layout::default().with_edit(&LayoutEdit::Fold { section: "tasks".into(), note: None, keep: vec![a_row(1)] }).with_edit(&LayoutEdit::Fold { section: "pins".into(), note: None, keep: Vec::new() });
    let laid = layout::apply_layout(&sections, &folds, 1_000, 3, &rules());
    assert_eq!(laid.folded, vec!["tasks".to_string()], "one key folds both of its sections, and it is named once; a pinned section takes no layout");
    assert_eq!(laid.sections[1], sections[1], "the pinned section is as it was");
    for (index, total) in [(0usize, 5u64), (2, 3)] {
        let folded = &laid.sections[index];
        assert!(folded.is_folded() && folded.detail_rows().is_empty(), "a folded section shows no detail row");
        assert_eq!(folded.pinned_rows(), [sections[index].detail_rows()[1].clone()].as_slice(), "the row the fold keeps stays open in the floor");
        assert_eq!(folded.header_line(), format!("{} {total} · {total} open · open: board.layout.set({{unfold: \"tasks\"}})", sections[index].name()));
    }
    // The counts the build saw, for the baseline the fold keeps: the key's sum and each section's own.
    let seen = &laid.fold_counts["tasks"];
    assert_eq!((seen.total.total, seen.total.counts["open"], seen.sections["TASKS one"].total, seen.sections["TASKS two"].total), (8, 8, 5, 3));
    // Against the baselines of its activation each section shows its own change.
    let grown = vec![section("TASKS one", 7, false), section("TASKS two", 3, false)];
    let again = layout::apply_layout(&grown, &folds.clone().with_fold_baselines(&laid.fold_counts), 1_000, 3, &rules());
    assert!(again.sections[0].header_line().contains("7 (+2 since fold) · 7 open (+2)") && !again.sections[1].header_line().contains("since fold"), "{}", again.sections[0].header_line());
}

proptest! {
    /// A share fits its sections: every section of the key together counts no more than the share, in order, each
    /// shows whole rows from the top or its count rows, and a section the share already holds is left as it was.
    #[test]
    fn a_share_is_one_budget_across_every_section_of_its_key_in_order(first in 0usize..12, second in 0usize..12, percent in 1u8..=100, cap in 40usize..600) {
        let sections = vec![section("TASKS one", first, false), section("TASKS two", second, false)];
        let shared = Layout::default().with_edit(&LayoutEdit::Share { section: "tasks".into(), percent: Some(percent) });
        let share = shared.share_tokens("tasks", cap).expect("a share");
        let laid = layout::apply_layout(&sections, &shared, cap, 3, &rules());
        prop_assert_eq!(laid.sections.len(), 2);
        let mut left = share;
        for (before, after) in sections.iter().zip(&laid.sections) {
            let fitted = before.fitted(left, &rules());
            prop_assert_eq!(after, &fitted, "each section is fitted to what the sections before it left");
            if before.full_view_tokens(&rules()) <= left {
                prop_assert_eq!(after, before);
            }
            let shown = after.detail_rows();
            let whole_rows_from_the_top = shown.iter().zip(before.detail_rows()).take_while(|(shown, was)| shown == was).count();
            prop_assert!(shown == before.count_rows() || whole_rows_from_the_top + 1 >= shown.len(), "whole rows from the top, then at most one mark of the rest");
            left = left.saturating_sub(after.full_view_tokens(&rules()));
        }
        prop_assert_eq!(laid.fitted.len() <= 1 && laid.folded.is_empty(), true);
        prop_assert_eq!(laid.fitted.is_empty(), laid.sections == sections);
    }

    /// A section key is a short lower-case token that starts with a letter; a section's layout key is the first
    /// word of its name in lower case.
    #[test]
    fn a_section_key_is_a_short_lower_case_token(key in "[a-zA-Z0-9_.\\- ]{0,40}", rest in "[a-z =]{0,10}") {
        let is_key = !key.is_empty() && key.len() <= 32 && key.as_bytes()[0].is_ascii_lowercase() && key.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-.".contains(&byte));
        prop_assert_eq!(layout::is_section_key(&key), is_key);
        if is_key {
            prop_assert_eq!(layout::section_layout_key(&format!("{} {}", key.to_uppercase(), rest)), key.clone());
        }
    }

    /// An edit that leaves a section with no share, fold or filter takes it out of the layout; a share reads back
    /// as that part of the cap, and the rows to read are never fewer than the default.
    #[test]
    fn an_edit_sets_one_thing_and_a_section_left_empty_leaves_the_layout(percent in 0u8..=100, cap in 0usize..100_000, default_rows in 0usize..200) {
        let section = || "tasks".to_string();
        let shared = Layout::default().with_edit(&LayoutEdit::Share { section: section(), percent: Some(percent) });
        prop_assert_eq!(shared.share_tokens("tasks", cap), Some(cap * usize::from(percent) / 100));
        prop_assert_eq!(shared.row_allotment("tasks", cap, default_rows), default_rows.max(cap * usize::from(percent) / 100));
        prop_assert_eq!(Layout::default().row_allotment("tasks", cap, default_rows), default_rows);
        prop_assert_eq!(shared.clone().with_edit(&LayoutEdit::Share { section: section(), percent: None }), Layout::default());
        let both = shared.with_edit(&LayoutEdit::Fold { section: section(), note: None, keep: Vec::new() }).with_edit(&LayoutEdit::Filter { section: section(), who: None, status: vec!["open".into()] });
        prop_assert!(both.fold("tasks").is_some() && both.filter("tasks").is_some() && both.validate().is_ok());
        let unfolded = both.clone().with_edit(&LayoutEdit::Unfold { section: section() }).with_edit(&LayoutEdit::Filter { section: section(), who: None, status: Vec::new() });
        prop_assert_eq!(unfolded.section("tasks").map(|layout| (layout.share_pct, layout.fold.is_none(), layout.filter.is_none())), Some((Some(percent), true, true)));
        prop_assert_eq!(both.with_edit(&LayoutEdit::Reset { section: section() }), Layout::default());
    }

    /// Shares that sum past the cap are scaled down in proportion: they then sum to no more than the cap, none
    /// grows, and their order stands; shares within the cap are left as they are.
    #[test]
    fn shares_past_the_cap_are_scaled_down_in_proportion(shares in proptest::collection::btree_map("[a-e]", 0u32..300, 0..5)) {
        let (scaled, was_scaled) = layout::scaled_shares(&shares);
        let capped: BTreeMap<String, u32> = shares.iter().map(|(key, share)| (key.clone(), (*share).min(100))).collect();
        prop_assert_eq!(was_scaled, capped.values().sum::<u32>() > 100);
        prop_assert!(scaled.values().map(|share| u32::from(*share)).sum::<u32>() <= 100);
        prop_assert_eq!(scaled.keys().collect::<Vec<_>>(), shares.keys().collect::<Vec<_>>());
        for (key, share) in &scaled {
            prop_assert!(u32::from(*share) <= capped[key]);
            prop_assert!(was_scaled || u32::from(*share) == capped[key]);
        }
        for (one, other) in capped.iter().zip(capped.iter().skip(1)) {
            prop_assert!((one.1 <= other.1) == (scaled[one.0] <= scaled[other.0]) || scaled[one.0] == scaled[other.0]);
        }
    }

    /// An opener line is read back as one, to the second; the wake form and any other text are not opener lines.
    #[test]
    fn an_opener_line_is_recognised_and_a_wake_line_is_not(ms in 0u64..253_402_300_799_000, other in ".{0,40}") {
        let line = turn_opener_line(Moment(ms));
        prop_assert!(is_turn_opener_line(&line));
        prop_assert_eq!(turn_opener_line(Moment(ms / 1_000 * 1_000)), line.clone(), "the opener holds the second, not the millisecond");
        prop_assert!(!is_turn_opener_line(&turn_wake_line(Moment(ms), TurnWake::Task)));
        prop_assert!(!is_turn_opener_line(&other) || other.starts_with("<turn now=\""));
        prop_assert!(!line.contains('\n'));
    }

    /// A reader with no frame, of another epoch, or holding a line that is gone, is handed a full frame.
    #[test]
    fn a_full_frame_is_handed_when_there_is_no_base_the_epoch_differs_or_a_line_of_the_base_is_gone(old in rows(), new in rows(), epoch in 0u64..3) {
        let current = snapshot(1, &new);
        prop_assert_eq!(current.frame_since(None), Some(current.as_keyframe()));
        prop_assert_eq!(current.frame_against(Base::NotABase), current.as_keyframe());
        if epoch != 1 {
            prop_assert_eq!(current.frame_since(Some(&snapshot(epoch, &old))), Some(current.as_keyframe()));
        }
        if old.keys().any(|key| !new.contains_key(key)) {
            prop_assert_eq!(current.frame_since(Some(&snapshot(1, &old))), Some(current.as_keyframe()));
        }
    }

    /// Against a base whose lines all stand, the delta holds the lines that are new or changed, each one physical
    /// line, in key order, one per key; nothing changed is no frame, and against a named base an empty delta.
    #[test]
    fn a_delta_holds_exactly_the_new_and_changed_lines_one_physical_line_each_in_key_order(old in rows(), added in rows()) {
        let mut new = old.clone();
        new.extend(added);
        let (base, current) = (snapshot(1, &old), snapshot(1, &new));
        let changed: BTreeMap<String, String> = new.iter().filter(|(key, line)| old.get(*key) != Some(*line)).map(|(key, line)| (one_line(key), one_line(line))).collect();
        match current.frame_since(Some(&base)) {
            None => prop_assert!(changed.is_empty()),
            Some(StreamFrame { epoch: 1, kind: FrameKind::Delta(lines) }) => {
                prop_assert!(!lines.is_empty());
                prop_assert!(lines.windows(2).all(|pair| pair[0].key < pair[1].key), "in key order, one per key");
                let each_one_physical_line = lines.iter().all(|line| !line.key.contains(['\n', '\u{2028}']) && !line.line.contains('\n'));
                prop_assert!(each_one_physical_line);
                prop_assert_eq!(lines.iter().map(|line| (line.key.clone(), line.line.clone())).collect::<BTreeMap<_, _>>(), changed.clone());
                // A reader that holds the base and applies the delta holds the changed lines.
                let mut held = AppliedState::default();
                held.apply(base.as_keyframe());
                prop_assert_eq!(held.apply(StreamFrame { epoch: 1, kind: FrameKind::Delta(lines.clone()) }), ApplyOutcome::DeltaApplied { rows: lines.len() });
                prop_assert_eq!(&held.delta_overlay, &changed);
            }
            other => prop_assert!(false, "a delta or nothing: {other:?}"),
        }
        if changed.is_empty() {
            prop_assert_eq!(current.frame_against(Base::Known(&base)), StreamFrame { epoch: 1, kind: FrameKind::Delta(Vec::new()) });
        }
    }

    /// One physical line: no control character and neither Unicode line separator survives, and nothing else changes.
    #[test]
    fn a_value_is_always_one_physical_line(value in "[a-z\n\r\t\u{2028}\u{2029}\u{0}é ]{0,30}") {
        let line = one_line(&value);
        let breaks = line.chars().any(|character| character.is_control() || matches!(character, '\u{2028}' | '\u{2029}'));
        prop_assert!(!breaks);
        prop_assert_eq!(line.chars().count(), value.chars().count());
        prop_assert!(value.chars().zip(line.chars()).all(|(before, after)| before == after || after == ' '));
    }

    /// The board's count of tokens never shrinks when text is added, and an empty text counts nothing.
    #[test]
    fn the_count_of_tokens_grows_with_the_text(text in ".{0,200}", more in ".{0,50}") {
        let count = crate::body::count_tokens;
        prop_assert_eq!(count(""), 0);
        let longer = [text.as_str(), more.as_str()].concat();
        prop_assert!(count(&longer) >= count(&text));
        prop_assert!(count(&text) * 4 >= text.len());
    }
}
