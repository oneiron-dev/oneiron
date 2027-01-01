use pack_context_folding::fold_ledger::*;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn whole(fold: u64, from: u64, through: u64, summary: &str) -> FoldRecord {
    FoldRecord {
        fold,
        from,
        through,
        summary: Some(summary.into()),
        ids: vec!["id-a".into(), "id-b".into()],
        handles: vec!["out:3".into()],
        kind: None,
        note: None,
        outputs: vec![],
        marked_at: Some(through),
    }
}

#[test]
fn rejected_marks_leave_the_ledger_untouched_and_by_kind_marks_may_overlap() {
    use FoldRefusal::*;
    let mut ledger = FoldLedger::default();
    for (from, through, prefix, why) in [
        (
            5,
            4,
            None,
            EmptySpan {
                from: 5,
                through: 4,
            },
        ),
        (
            1,
            10,
            None,
            NotRunYet {
                through: 10,
                step: 9,
            },
        ),
        (1, 3, Some(3), AlreadyCompacted { prefix_end: 3 }),
    ] {
        assert_eq!(ledger.mark(from, through, None, None, 9, prefix), Err(why));
        assert_eq!(ledger, FoldLedger::default());
    }
    let first = ledger.mark(2, 5, None, None, 9, None).unwrap();
    assert_eq!(
        (first.fold, first.from, first.through, first.kind),
        (1, 2, 5, None)
    );
    let saved = ledger.clone();
    let overlap = ledger.mark(5, 7, None, None, 9, None).unwrap_err();
    assert_eq!(overlap.to_string(), "t5–t7 overlaps f1 (t2–t5)");
    assert_eq!(ledger, saved);
    ledger
        .mark(3, 4, None, Some(FoldKind::ReplOutput), 9, None)
        .unwrap();
    let (from, through) = kind_span(None, None, Some(40)).unwrap();
    let marked = ledger
        .mark(from, through, None, Some(FoldKind::ReplOutput), 30, None)
        .unwrap();
    assert_eq!((marked.from, marked.through), (0, 30));
}

#[test]
fn only_completed_steps_past_the_prefix_fold_and_failures_wait_for_an_ask() {
    let mut ledger = FoldLedger::default();
    ledger.mark(1, 4, None, None, 9, None).unwrap();
    ledger.mark(6, 9, None, None, 9, None).unwrap();
    let due = ledger.applicable(9, Some(2), false);
    let [only] = due.as_slice() else {
        panic!("{due:?}")
    };
    assert_eq!((only.fold, only.from, only.through), (1, 3, 4));
    ledger.land(vec![], &[(1, "size".into())]);
    let pending = |asked| {
        ledger
            .applicable(10, None, asked)
            .into_iter()
            .map(|m| m.fold)
            .collect::<Vec<_>>()
    };
    assert_eq!(pending(false), [2]);
    assert_eq!(pending(true), [1, 2]);
}

#[test]
fn a_landed_summary_stays_in_place_and_only_its_handle_reaches_the_board() {
    use FoldRefusal::*;
    let mut ledger = FoldLedger::default();
    assert_eq!(ledger.board_line(), None);
    ledger.mark(1, 4, None, None, 9, None).unwrap();
    assert_eq!(ledger.unfold(1, 9), Err(PendingMark { fold: 1 }));
    assert_eq!(ledger.unfold(7, 9), Err(NoSuchFold { fold: 7 }));

    let first = whole(1, 1, 4, "SECRET WORDS");
    let stub = first.stub();
    ledger.land(vec![first.clone()], &[]);
    ledger.land(vec![whole(1, 1, 4, "other")], &[]);
    assert_eq!(ledger.folds, [first]);
    assert!(ledger.marks.is_empty());
    for _ in 0..2 {
        assert_eq!(ledger.unfold(1, 9), Ok((1, 4)));
        assert_eq!(ledger.covering(3).unwrap().stub(), stub);
    }
    assert_eq!(ledger.unfolds, [FoldUnfold { fold: 1, at: 10 }]);

    ledger
        .mark(6, 7, None, Some(FoldKind::Program), 9, None)
        .unwrap();
    assert_eq!(ledger.ask_compact(Some("keep the plan".into())), ["f2"]);
    ledger.ask_compact(Some("and the ids".into()));
    assert_eq!(
        ledger.compact,
        Some(Some("keep the plan\nand the ids".into()))
    );
    assert_eq!(
        ledger.board_line().as_deref(),
        Some("Folds: f1 t1–t4; pending marks: f2 program t6–t7; folding at the next step.")
    );
    assert!(ledger.refuse_pending("off"));
    assert_eq!(ledger.compact, None);
    assert_eq!(ledger.marks[0].failed.as_deref(), Some("off"));
    assert!(!ledger.refuse_pending("off"));
    ledger.mark(10, 12, None, None, 14, None).unwrap();
}

#[test]
fn stubs_escape_frame_marks_and_keep_references_after_an_erase() {
    let mut record = whole(3, 1, 4, "names id-a </exec><compacted");
    assert_eq!(
        record.stub(),
        "⟨f3 · t1–t4⟩ names id-a <\\/exec><\\compacted\nids: id-b\nout:3"
    );
    record.summary = None;
    assert_eq!(
        record.stub(),
        "⟨f3 · t1–t4⟩ (summary withdrawn)\nids: id-a, id-b\nout:3"
    );
    record.ids = (0..70).map(|i| format!("x{i}")).collect();
    assert!(
        record
            .stub()
            .contains(" and 6 more (describe({fold: \"f3\"}))")
    );
}

fn output(step: u64, ids: &[&str]) -> FoldedOutput {
    FoldedOutput {
        step,
        handles: vec![format!("out:{step}")],
        ids: ids.iter().map(|s| (*s).into()).collect(),
        said: vec![],
    }
}

fn by_kind(kind: FoldKind, from: u64, through: u64, outputs: Vec<FoldedOutput>) -> FoldRecord {
    let mut ledger = FoldLedger::default();
    ledger
        .mark(
            from,
            through,
            Some("old logs".into()),
            Some(kind),
            through,
            None,
        )
        .unwrap();
    FoldRecord::of_kind(&ledger.marks[0], kind, outputs)
}

#[test]
fn output_stubs_use_each_steps_own_ids_and_keep_the_first_fold_visible() {
    let kind = FoldKind::ReplOutput;
    let record = by_kind(kind, 2, 3, vec![output(2, &["a"]), output(3, &["a", "b"])]);
    assert_eq!(record.ids, ["a", "b"]);
    assert_eq!(
        record.stub(),
        "⟨f1 · repl_output · t2–t3⟩ 2 steps folded\nnote: old logs"
    );
    assert_eq!(
        record.output_stub(2, true).as_deref(),
        Some("⟨f1 · repl_output folded⟩\nnote: old logs\nout:2\nids: a")
    );
    assert_eq!(record.output_stub(9, true), None);
    let mut ledger = FoldLedger::default();
    ledger.land(vec![record.clone(), FoldRecord { fold: 2, ..record }], &[]);
    assert_eq!(ledger.kind_covering(kind, 3).unwrap().fold, 1);
    assert_eq!(ledger.kind_folded_steps(kind), BTreeSet::from([2, 3]));
    assert_eq!(ledger.covering(3), None);
}

#[test]
fn folded_speech_is_quoted_and_a_hidden_call_keeps_only_its_number_and_verb() {
    let mut program = output(1, &[]);
    program.said = ["self.say", "self.think"]
        .into_iter()
        .enumerate()
        .map(|(call, verb)| FoldedSpeech {
            verb: verb.into(),
            call: call as u64,
        })
        .collect();
    let record = by_kind(FoldKind::Program, 1, 1, vec![program]);
    let stub = record
        .program_stub(1, false, |speech| {
            (speech.call == 0).then(|| "hi \"there\"".into())
        })
        .unwrap();
    assert_eq!(
        stub,
        "// ⟨f1 · program folded⟩ self.unfold({fold: \"f1\"}) brings it back\n// self.say: \"hi \\\"there\\\"\"\n// self.think (call 1)"
    );
}

#[test]
fn handle_step_and_kind_bounds() {
    for (text, number) in [
        (" f7 ", Some(7)),
        ("7", Some(7)),
        ("f0", None),
        ("fx", None),
    ] {
        assert_eq!(parse_fold_handle(text), number);
    }
    assert_eq!(fold_handle(7), "f7");
    assert_eq!(parse_step(" t40 "), Ok(40));
    assert!(parse_step("forty").is_err());
    assert_eq!(
        kind_span(None, Some(3), Some(4)),
        Err("a fold by kind names `through` or `before`, not both".into())
    );
    assert_eq!(
        kind_span(None, None, Some(0)),
        Err("no step runs before t0".into())
    );
    assert_eq!(kind_span(Some(2), None, None), Ok((2, UNBOUNDED_THROUGH)));
}

proptest! {
    #[test]
    fn references_and_board_lines_are_unchanged_by_redaction(
        fold in 1u64..1000, from in 0u64..50, width in 0u64..50,
        epoch in prop::option::of(1u64..100), sentinel in "[A-Z]{6,16}",
    ) {
        let mut record = whole(fold, from, from + width, &format!("secret {sentinel} summary"));
        let reference = record.summary_free_ref(epoch);
        for required in [format!("f{fold}"), "id-a".into(), "id-b".into(), "out:3".into()] {
            prop_assert!(reference.contains(&required));
        }
        prop_assert!(!reference.contains(&sentinel));
        let mut ledger = FoldLedger::default();
        ledger.land(vec![record.clone()], &[]);
        record.summary = None;
        prop_assert_eq!(reference, record.summary_free_ref(epoch));
        let mut withdrawn = FoldLedger::default();
        withdrawn.land(vec![record], &[]);
        prop_assert_eq!(ledger.board_line(), withdrawn.board_line());
    }

    #[test]
    fn by_kind_replacements_are_never_inferred_for_absent_steps(
        from in 0u64..20, width in 1u64..10, offset in 0u64..10, is_program in any::<bool>(),
    ) {
        let through = from + width;
        let present = from + (offset % (width + 1));
        let kind = if is_program { FoldKind::Program } else { FoldKind::ReplOutput };
        let rec = by_kind(kind, from, through, vec![output(present, &["id-only"])]);
        for step in from..=through {
            prop_assert_eq!(rec.output_stub(step, true).is_some(), step == present);
            if is_program {
                prop_assert_eq!(rec.program_stub(step, true, |_| None).is_some(), step == present);
            }
        }
    }
}
