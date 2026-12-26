//! The sentences of the gate (the brief's section 6), each proved once through the base host. A sentence or a part
//! of one that cannot pass on the core as it is, or before a pack this one waits for, is in NOTES.md with its id.

use crate::set_up::{home, run};
use pack_context_folding::forms::{Window, WindowArgs};
use pack_context_folding::{verbs};
use proofs_host::{Vault};

fn window_of(vault: &mut Vault, turns: &[core_pack_api::rows::store::RowKey], used: u64) -> Window {
    vault.owner(verbs::WINDOW, &WindowArgs { run: run(), turns: turns.to_vec(), step: turns.len() as u64, used_tokens: used, window_tokens: 1000 }, home())
}

/// BUG-031: unmarking the highest pending mark (or erasing a stub) never causes the next
/// `fold.mark` to reuse a prior handle number, including across vault reopen.
#[test]
fn unmark_never_reuses_fold_handle_number() {
    use crate::set_up::{list, log, mark, marked, vault};
    use pack_context_folding::forms::{FoldKind, FoldRef, FoldedTurn, StubArgs, StubPut, Unmarked};

    let mut vault = vault();
    let turns = log(
        &mut vault,
        &["turn zero", "turn one", "turn two", "turn three"],
        home(),
    );

    // Mark f1, unmark it (leaving no live marks or stubs), reopen, then mark the same span again.
    let first = marked(&mut vault, &mark(&turns, 0, 0, None, "first mark", 3), home());
    assert_eq!(first.fold, 1);
    let unmarked: Unmarked = vault.owner(
        verbs::UNMARK,
        &FoldRef {
            run: run(),
            fold: first.fold,
        },
        home(),
    );
    assert_eq!(unmarked.fold, 1);
    vault.reopen();
    let second = marked(&mut vault, &mark(&turns, 0, 0, None, "second mark", 3), home());
    assert_eq!(
        second.fold, 2,
        "unmarking f1 must not allow the next fold.mark to reuse f1"
    );

    // Mark f3 while f2 stands, unmark the highest pending mark f3, reopen, then mark again.
    let third = marked(&mut vault, &mark(&turns, 1, 1, None, "third mark", 3), home());
    assert_eq!(third.fold, 3);
    let _: Unmarked = vault.owner(
        verbs::UNMARK,
        &FoldRef {
            run: run(),
            fold: third.fold,
        },
        home(),
    );
    vault.reopen();
    let fourth = marked(&mut vault, &mark(&turns, 1, 1, None, "fourth mark", 3), home());
    assert_eq!(
        fourth.fold, 4,
        "unmarking highest pending mark f3 must not allow reuse of f3"
    );

    // Land a by-kind stub f5, erase its source turn so the stub disappears, then mark again.
    let fifth = marked(
        &mut vault,
        &mark(&turns, 2, 2, Some(FoldKind::ReplOutput), "output fold", 3),
        home(),
    );
    assert_eq!(fifth.fold, 5);
    let _: StubPut = vault.owner(
        verbs::STUB_PUT,
        &StubArgs {
            run: run(),
            fold: fifth.fold,
            turns: turns.clone(),
            outputs: vec![FoldedTurn {
                turn: 2,
                handles: vec!["output:2".into()],
                ids: vec!["id-2".into()],
            }],
        },
        home(),
    );
    vault.erase(&turns[2], home());
    let sixth = marked(&mut vault, &mark(&turns, 3, 3, None, "sixth mark", 3), home());
    assert_eq!(
        sixth.fold, 6,
        "erasing a folded stub must not allow reuse of its handle"
    );

    let handles: Vec<u64> = list(&mut vault, home())
        .folds
        .into_iter()
        .map(|line| line.fold)
        .collect();
    assert_eq!(handles, vec![2, 4, 6]);
}

/// BUG-032: `fold.section.fill` returns zero total and empty counts for `Part::Query` so empty
/// query frames omit the `FOLD` heading and spend zero budget, while preserving `Part::State`.
#[test]
fn query_section_filler_reports_zero_total_and_counts() {
    use crate::set_up::{log, mark, marked, vault};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use pack_context_board::forms as board;
    use pack_context_folding::forms::{FoldKind, FoldedTurn, StubArgs, StubPut};

    let mut vault = vault();
    let turns = log(&mut vault, &["turn zero", "turn one", "turn two"], home());
    let _ = marked(&mut vault, &mark(&turns, 0, 0, None, "pending mark", 2), home());
    let kind_mark = marked(
        &mut vault,
        &mark(&turns, 1, 1, Some(FoldKind::ReplOutput), "output mark", 2),
        home(),
    );
    let _: StubPut = vault.owner(
        verbs::STUB_PUT,
        &StubArgs {
            run: run(),
            fold: kind_mark.fold,
            turns: turns.clone(),
            outputs: vec![FoldedTurn {
                turn: 1,
                handles: vec!["output:1".into()],
                ids: vec!["id-1".into()],
            }],
        },
        home(),
    );

    // Exercise `fold.section.fill` directly against the real stored rows of the vault.
    let stored = vault.stored_rows();
    vault.reopen();
    let owner = stored
        .iter()
        .find_map(|(_, row)| {
            (row.kind == pack_context_folding::kinds::PENDING).then_some(row.stamp.who)
        })
        .expect("a pending mark row stands");
    let mut cx = proofs_host::models::call_of_a_person(home(), 1, Default::default());
    cx.for_whom.id = owner;
    cx.actor.id = owner;
    let body = pack_context_folding::body();
    let alone = proofs_host::models::BodyAlone::new(
        &body,
        cx,
        proofs_host::models::Rows(stored.into_iter().collect()),
        [],
    );
    let fill = |request: &board::SectionRequest| -> board::SectionAnswer {
        let answer = alone
            .call(&verbs::SECTION_FILL, postcard::to_allocvec(request).unwrap())
            .expect("fold.section.fill succeeds");
        postcard::from_bytes(&answer.output).expect("SectionAnswer decodes")
    };

    // State part still returns live rows, total and counts (both unfolded and folded).
    let state = fill(&board::SectionRequest {
        part: board::Part::State,
        message: None,
        budget_tokens: 1_000,
        rows_max: 20,
        after: None,
        layout: board::SectionLayoutState::default(),
    });
    assert_eq!(state.total, 2);
    assert_eq!(state.rows.len(), 2);
    assert_eq!(state.counts.len(), 2);

    let folded_state = fill(&board::SectionRequest {
        part: board::Part::State,
        message: None,
        budget_tokens: 1_000,
        rows_max: 20,
        after: None,
        layout: board::SectionLayoutState {
            folded: true,
            ..board::SectionLayoutState::default()
        },
    });
    assert!(folded_state.rows.is_empty());
    assert_eq!(folded_state.total, 2);
    assert_eq!(folded_state.counts.len(), 2);

    // Query part must return empty rows, zero total and empty counts.
    let query = fill(&board::SectionRequest {
        part: board::Part::Query,
        message: Some("what is pending?".into()),
        budget_tokens: 1_000,
        rows_max: 20,
        after: None,
        layout: board::SectionLayoutState::default(),
    });
    assert!(query.rows.is_empty(), "Part::Query returns no rows: {query:?}");
    assert_eq!(query.total, 0, "Part::Query reports zero total: {query:?}");
    assert!(
        query.counts.is_empty(),
        "Part::Query reports empty counts: {query:?}"
    );

    // Through pack-context-board, a query frame omits any Query-part FOLD section and extra budget.
    let purpose = Purpose::new("fold.query_section_test");
    let state_frame: board::Frame = vault.owner(
        pack_context_board::verbs::FRAME_BUILD,
        &board::BuildArgs {
            run: run(),
            step: Id::of(purpose, &[b"state step"]),
            turn: Some(turns[2].clone()),
            part: board::Part::State,
            message: None,
            budget_tokens: None,
            base: None,
            filler: Some(pack_context_folding::PACK),
        },
        home(),
    );
    let query_frame: board::Frame = vault.owner(
        pack_context_board::verbs::FRAME_BUILD,
        &board::BuildArgs {
            run: run(),
            step: Id::of(purpose, &[b"query step"]),
            turn: Some(turns[2].clone()),
            part: board::Part::Query,
            message: Some("what is pending?".into()),
            budget_tokens: None,
            base: None,
            filler: Some(pack_context_folding::PACK),
        },
        home(),
    );
    assert!(
        query_frame
            .sections
            .iter()
            .any(|section| section.key == "fold" && section.part == board::Part::State),
        "state part keeps the FOLD section: {:?}",
        query_frame.sections
    );
    assert!(
        query_frame
            .sections
            .iter()
            .all(|section| section.part != board::Part::Query),
        "query part omits FOLD section when empty: {:?}",
        query_frame.sections
    );
    assert!(
        query_frame.query_text.is_none(),
        "empty query part renders no query text: {:?}",
        query_frame.query_text
    );
    assert_eq!(
        query_frame.rendered_tokens, state_frame.rendered_tokens,
        "empty query part spends zero extra budget"
    );
}
