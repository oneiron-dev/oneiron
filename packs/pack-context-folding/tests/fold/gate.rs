use crate::set_up::{home, list, log, mark, run, vault};
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{self as board, Part};
use pack_context_folding::{forms::*, verbs};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id};
use proofs_host::{Vault, decode};

fn output_stub(v: &mut Vault, turns: &[RowKey], turn: u64) -> u64 {
    let args = mark(turns, turn, Some(FoldKind::ReplOutput), "output");
    let marked: Marked = v.owner(verbs::MARK, &args, home());
    let stub = StubArgs {
        run: run(),
        fold: marked.fold,
        turns: turns.to_vec(),
        outputs: vec![FoldedTurn {
            turn,
            handles: vec![format!("output:{turn}")],
            ids: vec![format!("id-{turn}")],
        }],
    };
    let _: StubPut = v.owner(verbs::STUB_PUT, &stub, home());
    marked.fold
}

#[test]
fn unmark_never_reuses_fold_handle_number() {
    let mut v = vault();
    let turns = log(&mut v, &["zero", "one", "two", "three"], home());
    let next = |v: &mut Vault, turn, note| {
        let args = mark(&turns, turn, None, note);
        v.owner::<_, Marked>(verbs::MARK, &args, home()).fold
    };
    // Reopen first with no surviving marks, then with a lower handle still live.
    for (turn, fold) in [(0, 1), (1, 3)] {
        assert_eq!(next(&mut v, turn, "first"), fold);
        let removed: Unmarked = v.owner(verbs::UNMARK, &FoldRef { run: run(), fold }, home());
        assert_eq!(removed.fold, fold);
        v.reopen();
        assert_eq!(next(&mut v, turn, "again"), fold + 1);
    }
    assert_eq!(output_stub(&mut v, &turns, 2), 5);
    let plan = crate::set_up::window(&mut v, &turns, 4);
    assert!(plan.window.stubs.iter().any(|s| s.fold == 5));
    v.erase(&turns[2], home());
    assert_eq!(next(&mut v, 3, "sixth"), 6);
    let handles: Vec<_> = list(&mut v, run()).folds.iter().map(|f| f.fold).collect();
    assert_eq!(handles, [2, 4, 6]);
}

fn message(part: Part) -> Option<String> {
    (part == Part::Query).then(|| "what is pending?".into())
}

pub(super) fn frame(v: &mut Vault, turn: &RowKey, part: Part) -> board::Frame {
    let args = board::BuildArgs {
        run: run(),
        step: id(match part {
            Part::State => "state",
            Part::Query => "query",
        }),
        turn: Some(turn.clone()),
        part,
        message: message(part),
        budget_tokens: None,
        base: None,
        filler: Some(pack_context_folding::PACK),
    };
    v.owner(pack_context_board::verbs::FRAME_BUILD, &args, home())
}

#[test]
fn query_section_filler_reports_zero_total_and_counts() {
    let mut v = vault();
    let turns = log(&mut v, &["zero", "one", "two"], home());
    let pending = mark(&turns, 0, None, "pending");
    let _: Marked = v.owner(verbs::MARK, &pending, home());
    output_stub(&mut v, &turns, 1);

    // A port filler cannot be called as a host verb. Check its counts before board rendering.
    let stored = v.rows_and_reopen();
    let owner = stored
        .iter()
        .find(|(_, r)| r.kind == pack_context_folding::kinds::PENDING)
        .unwrap()
        .1
        .stamp
        .who;
    let mut cx = call_of_a_person(home(), 1, Default::default());
    cx.for_whom.id = owner;
    cx.actor.id = owner;
    let body = pack_context_folding::body();
    let alone = BodyAlone::new(&body, cx, Rows(stored.into_iter().collect()), []);
    for (part, folded, total, rows) in [
        (Part::State, false, 2, 2),
        (Part::State, true, 2, 0),
        (Part::Query, false, 0, 0),
    ] {
        let request = board::SectionRequest {
            part,
            message: message(part),
            budget_tokens: 1_000,
            rows_max: 20,
            after: None,
            layout: board::SectionLayoutState {
                folded,
                ..Default::default()
            },
        };
        let answer = alone.call(&verbs::SECTION_FILL, encode(&request)).unwrap();
        let fill: board::SectionAnswer = decode(&answer.output);
        assert_eq!(fill.total, total);
        assert_eq!(fill.rows.len(), rows);
        assert_eq!(fill.counts.len() as u64, total);
    }
    let state = frame(&mut v, &turns[2], Part::State);
    let query = frame(&mut v, &turns[2], Part::Query);
    assert!(
        query
            .sections
            .iter()
            .any(|s| s.key == "fold" && s.part == Part::State)
    );
    assert!(query.sections.iter().all(|s| s.part != Part::Query));
    assert!(query.query_text.is_none());
    assert_eq!(query.rendered_tokens, state.rendered_tokens);
}

#[test]
fn fold_boundaries_require_a_complete_talk_message_chain() {
    use core_pack_api::rows::conversation::*;
    use core_pack_api::rows::form;
    use core_pack_api::rows::scope::{Moment, level};
    use core_pack_api::rows::store::Row;
    use forms_talk::{End, MessageKept, TurnKept};
    use proofs_host::models::stamp;

    let conversation = ConversationId(id("conversation"));
    let turn = TurnId(id("turn"));
    let first = id("first");
    let second = id("second");
    let header = |end| {
        form::encode(&TurnKept {
            room: id("room"),
            answers: None,
            addressed_to: vec![],
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end,
            mark: None,
            thread_participants: vec![],
        })
        .unwrap()
    };
    let part = |parent, end| {
        form::encode(&MessageKept {
            parent,
            end,
            answers: None,
            quote: None,
            host_ended: false,
        })
        .unwrap()
    };
    let complete = header(End::Complete);
    let incomplete = header(End::Incomplete);
    let open = part(None, None);
    let interrupted = part(None, Some(End::Incomplete));
    let done = part(None, Some(End::Complete));
    let next = part(Some(first), Some(End::Complete));

    for (kept, parts, end) in [
        (&complete, vec![&done], Some(0)),
        (&complete, vec![&open, &next], Some(1)),
        (&incomplete, vec![&interrupted, &next], Some(1)),
        (&complete, vec![&open], None),
        (&incomplete, vec![&interrupted], None),
        (&complete, vec![&open, &done], None),
        (&complete, vec![], None),
        (&vec![], vec![&vec![]], Some(0)),
        (&complete, vec![&vec![0xff, 0xff]], None),
        (&complete, vec![&done, &next], None),
    ] {
        let mut rows = Rows::default();
        let head = TurnBody {
            conversation,
            session: SessionId(id("session")),
            author: id("author"),
            at: Moment(1),
            follows: None,
            thread: None,
            text: String::new(),
            level: level::PUBLIC,
            kept: kept.clone(),
        };
        rows.0.insert(
            turn_key(conversation, turn),
            Row::new(
                TABLE_TURN,
                home(),
                stamp("head"),
                form::encode(&head).unwrap(),
            ),
        );
        let mut turns = Vec::new();
        for (order, kept) in parts.iter().enumerate() {
            let key = message_key(conversation, turn, MessageId([first, second][order]));
            let message = MessageBody {
                conversation,
                turn,
                order: order as u32,
                text: "part".into(),
                level: level::PUBLIC,
                kept: kept.to_vec(),
            };
            rows.0.insert(
                key.clone(),
                Row::new(
                    TABLE_MESSAGE,
                    home(),
                    stamp("part"),
                    form::encode(&message).unwrap(),
                ),
            );
            turns.push(key);
        }
        let body = pack_context_folding::body();
        let cx = call_of_a_person(home(), 1, Default::default());
        let alone = BodyAlone::new(&body, cx, rows, []);
        let check = |mut turns: Vec<RowKey>, expected: Option<u64>| {
            // The two newest positions always stay hot, leaving the entire message prefix eligible.
            turns.extend([
                RowKey::by_id(TABLE_TURN, id("hot")),
                RowKey::by_id(TABLE_TURN, id("last")),
            ]);
            let args = WindowArgs {
                run: run(),
                turns,
                step: 4,
                used_tokens: 10,
                window_tokens: 1000,
            };
            let answer = alone.call(&verbs::WINDOW, encode(&args)).unwrap();
            let window: WindowWithPlan = decode(&answer.output);
            let ends = window
                .plan
                .eligible_prefix_ends
                .iter()
                .map(|cut| cut.end)
                .collect::<Vec<_>>();
            assert_eq!(ends, expected.as_slice(), "{parts:?}");
        };
        check(turns.clone(), end);
        if turns.len() == 2 {
            check(vec![turns[0].clone()], None);
            turns.reverse();
            check(turns, None);
        }
    }
}

#[test]
fn marks_name_exactly_the_turns_in_their_span() {
    let mut v = vault();
    let turns = log(&mut v, &["zero", "one", "two", "three"], home());
    let mut args = mark(&turns, 1, None, "orders");
    args.step = u64::MAX;
    for (from, through) in [(1, 4), (3, 2), (0, u64::MAX)] {
        args.from = from;
        args.through = through;
        let denied = proofs_host::refused(v.owner_answer(verbs::MARK, &args, home()));
        assert_eq!(denied.word, pack_context_folding::words::OVERLAP);
    }
    args.from = 1;
    args.through = 3;
    let marked: Marked = v.owner(verbs::MARK, &args, home());
    assert_eq!(marked.fold, 1);
    let reference = FoldRef {
        run: run(),
        fold: marked.fold,
    };
    let described: FoldDescription = v.owner(verbs::DESCRIBE, &reference, home());
    assert_eq!(described.sources, turns[1..]);
}
