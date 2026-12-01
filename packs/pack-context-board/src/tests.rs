//! The declaration and the board's own pure parts. (The properties of the four ported modules arrive with their
//! bodies.)

use crate::{body, declaration, keys, kinds, port, verbs, words};
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::ReaderRule;
use core_pack_api::{CompiledBody, Declaration, Reach, Undo};
use crate::delta::{AppliedState, ApplyOutcome, Base, FrameKind, Snapshot, StreamFrame};
use crate::forms::DeltaLine;
use crate::frame::one_line;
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

proptest! {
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
