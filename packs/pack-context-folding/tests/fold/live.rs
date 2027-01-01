//! Live fold verbs through the Gate. The step fixture uses the published closed half and
//! the same ReadersOfSources rule as the loop; only the sandbox itself is absent.

use crate::set_up::{compact, home, log, open, run, turn_at, vault, window};
use crate::writer::{CLOUD, LOCAL, writers};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityBody, WriteContext};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Draft, KindDecl, ReaderRule, RowKey, Shape};
use core_pack_api::{
    Answer, BodyForm, CompiledBody, Declaration, EffectDecl, InnerCall, Narrowing, NextMove, Undo,
    VerbDecl, Version, WorkDecl,
};
use forms_agent_loop::{StepClosed, StepEnd, StepPart, StepRow};
use pack_context_folding::forms::*;
use pack_context_folding::{body, declaration, keys, kinds, loop_step::STEP, verbs, words};
use proofs_host::models::encode;
use proofs_host::running_pack::{Runs, START};
use proofs_host::{Build, Reach, Steered, Steps, Vault, frame, refused};

fn step_key(run: Id, step: u64, half: &[u8]) -> RowKey {
    let key = [
        run.to_stored().as_slice(),
        b"/step/",
        &step.to_be_bytes(),
        half,
    ]
    .concat();
    RowKey::new(STEP, key)
}

fn closed_steps(v: &mut Vault, source: RowKey, consoles: &[&str]) -> Vec<RowKey> {
    const PUT: Name = Name::new("loop.try");
    const EFFECT: Name = Name::new("loop.step_rows");
    let mut d = Declaration::new(Name::new("loop"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let kind = KindDecl::new(STEP, STEP, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    d.kinds.push(kind.clone());
    d.effects.push(EffectDecl {
        name: EFFECT,
        guarded: false,
    });
    d.verbs.push(VerbDecl::write(
        PUT,
        Name::new("loop.form.try_asked"),
        Name::new("loop.form.try_done"),
        core_pack_api::decls::checkin::classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[EFFECT],
    ));
    let fixture = crate::support::probe(&d, move |call| {
        let row: StepRow = call.args();
        let key = step_key(row.run, row.step, b"/1");
        let draft = Draft::in_form(key, STEP, home(), &row).unwrap();
        let memory = call.core.memory();
        let writer = WriteContext {
            writer: memory.writer().unwrap(),
            at: call.cx.at,
        };
        let sources = std::slice::from_ref(&source);
        let batch = memory.put_table_row(call.view, &kind, &writer, draft, sources)?;
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    });
    v.build = v.build.clone().with_pack(d.clone(), fixture);
    v.reopen();
    v.install(&d);
    consoles
        .iter()
        .enumerate()
        .map(|(n, console)| {
            let step = n as u64;
            let row = StepRow {
                run: run(),
                step,
                part: StepPart::Closed(StepClosed {
                    replied: None,
                    console: console.to_string(),
                    acts: Vec::new(),
                    turn: None,
                    end: StepEnd::Ran,
                }),
            };
            let _: () = v.owner(PUT, &row, home());
            step_key(row.run, step, b"/1")
        })
        .collect()
}

#[test]
fn fold_output_decays_after_turns_and_output_read_enforces_access() {
    let mut v = vault();
    let source = turn_at(&mut v, "step input", home(), level::PUBLIC);
    let text = "soil pH 6.3\n✓ raised bed";
    let turns = closed_steps(&mut v, source.clone(), &[text]);
    v.put_setting(
        keys::OUTPUT_AFTER_TURNS,
        Value::Map(
            [
                ("overview".into(), Value::Int(1)),
                ("stub".into(), Value::Int(3)),
            ]
            .into(),
        ),
    );
    let mut console = |step| {
        let seat = window(&mut v, &turns, step);
        let RawItem::ClosedStep(step) = &seat.plan.raw[0].item else {
            panic!("not a closed step")
        };
        step.console.clone()
    };
    assert_eq!(console(0), text);
    let overview = console(1);
    let handle = console(3);
    assert!(!handle.is_empty() && !overview.contains("soil") && !handle.contains("soil"));
    assert!(overview.contains(&handle) && overview != handle);
    let read = |from, len| OutputReadArgs {
        run: run(),
        handle: handle.clone(),
        from,
        len,
        fence_generation: None,
    };
    let all: OutputBytes = v.owner(verbs::OUTPUT_READ, &read(0, u64::MAX), home());
    assert_eq!(all.bytes, text.as_bytes());
    assert_eq!(all.total, text.len() as u64);
    for (from, len, want) in [
        (12, 2, &text.as_bytes()[12..14]),
        (17, u64::MAX, &text.as_bytes()[17..]),
        (u64::MAX, 10, &[][..]),
    ] {
        let part: OutputBytes = v.owner(verbs::OUTPUT_READ, &read(from, len), home());
        assert_eq!(part.bytes, want);
        assert_eq!(part.total, all.total);
    }
    let member = v.let_in("reader", Some(home()));
    assert_eq!(
        refused(v.call_as(&member.key, verbs::OUTPUT_READ, &read(0, 1), home())).word,
        words::NOT_YOUR_RUN
    );
    v.erase(&source, home());
    assert_eq!(
        refused(v.owner_answer(verbs::OUTPUT_READ, &read(0, 1), home())).word,
        words::SOURCE_GONE
    );
}

#[test]
fn fold_land_compacts_loop_step_at_home_and_refuses_off_machine() {
    let console =
        "surveyed the orchard, checked the trees for insects and recorded this season's harvest"
            .repeat(3);
    for (route, band, expected) in [
        (LOCAL, level::PUBLIC, None),
        (CLOUD, level::PUBLIC, Some(words::ROUTE_NOT_PROVED)),
        (LOCAL, level::SEALED, Some(words::SPAN_SEALED)),
    ] {
        let (mut v, writer) = writers(route);
        let source = turn_at(&mut v, "orchard input", home(), band);
        let turns = closed_steps(
            &mut v,
            source,
            &[&console, "second reading", "hot", "hotter"],
        );
        if band != level::SEALED {
            let _: PacketPut = v.owner(
                verbs::PACKET_PUT,
                &PacketArgs {
                    run: run(),
                    text: "handoff on the harvest".into(),
                    read: vec![turns[0].clone()],
                    fence_generation: None,
                },
                home(),
            );
            let plan = window(&mut v, &turns, 4).plan;
            let kind = if route == LOCAL {
                PrefixCutKind::GeneratedSummary
            } else {
                PrefixCutKind::ReferenceOnly
            };
            assert_eq!(plan.eligible_prefix_ends.last().unwrap().cut_kind, kind);
        }
        compact(&mut v, run(), &turns, None);
        v.ticks(6);
        let after = window(&mut v, &turns, 4);
        let calls = writer.lock().unwrap();
        let heard = &calls.requests;
        if let Some(word) = expected {
            assert!(heard.is_empty() && after.window.epoch.is_none());
            let tables = v.tables_holding(word.as_str().as_bytes());
            assert!(
                tables.iter().any(|table| table.starts_with("run.work")),
                "{word}: {tables:?}"
            );
        } else {
            assert_eq!(heard.len(), 1);
            assert!(
                heard[0].contains("handoff on the harvest")
                    && heard[0].contains("orchard")
                    && heard[0].contains("second reading")
                    && !heard[0].contains("hotter")
            );
            let epoch = after.window.epoch.expect("local epoch");
            assert_eq!((epoch.from, epoch.through), (0, 1));
            let (_, row) = v
                .stored_rows()
                .into_iter()
                .find(|(key, _)| *key == epoch.key)
                .unwrap();
            assert_eq!(row.read::<EntityBody>().unwrap().level, level::PRIVATE);
        }
    }
}

// A real Gate over the pack, with one observed act at a time. In the cancellation case
// exercise the core's non-repeatable work path rather than inferring it from a quiet tick.
fn watched(d: Declaration, steps: Steps) -> Vault {
    let fold = Steered::pinned(d.pin(), body(), steps);
    let mut v = open(Build::default(), d, fold);
    v.never_ask_for_reversible_work();
    v
}

#[test]
fn direct_agent_mark_without_act_power_holds_in_check_in() {
    use crate::set_up::mark;
    use core_pack_api::decls::grant::roles;

    let mut v = vault();
    let turns = log(&mut v, &["prior step", "next step", "hot tail"], home());
    let agent = v.let_in_agent("resident", Some(home()));
    v.set_role_power(&verbs::MARK, roles::MEMBER, Reach::Vault, false);

    let args = mark(&turns, 0, None, "first step");
    let answer = v.call_as(&agent.key, verbs::MARK, &args, home());
    v.deny_held_power(answer, &verbs::MARK);
}

#[test]
fn resident_agent_run_writes_own_run_and_refuses_other_run() {
    use core_pack_api::rows::form;
    let watching = Steps::default();
    let mut v = watched(declaration(), watching.clone());
    let runs = Runs::of(pack_context_folding::PACK);
    let bridge = Steps::default();
    v.build = v.build.clone().with_pack(
        runs.declaration(),
        Steered::new(runs.clone(), bridge.clone()),
    );
    v.reopen();
    v.install(&runs.declaration());
    let turns = log(&mut v, &["prior step", "next step", "hot tail"], home());
    let first = v.agent("first");
    let second = v.agent("second");
    let writes = [verbs::MARK, verbs::UNFOLD, verbs::COMPACT];
    let mut powers = vec![START, powers::READ, powers::WORK];
    powers.extend(writes.clone());
    for agent in [first, second] {
        v.give(
            Holder::person(agent.person),
            None,
            &powers,
            Reach::At(home()),
        );
    }
    let step = runs.declaration().work[0].name.clone();
    // A bridge can carry one answer per run. Use the Gate's actual session id, including
    // when preparing the standing stub that unfold needs before the bridge's try.
    let begin = |v: &mut Vault, agent: proofs_host::LetIn| -> Id {
        let _: () = v.done_by(Some(agent.key), START, &(), home());
        let (_, session) = v
            .rows_and_reopen()
            .into_iter()
            .filter(|(_, row)| row.kind.as_str() == "gate.carry_session")
            .max_by_key(|(_, row)| row.stamp.when)
            .unwrap();
        form::field::<core_pack_api::CarrySessionId>(&session.body, "id")
            .unwrap()
            .0
    };
    let other = begin(&mut v, second);
    bridge.next(step.clone(), move |call| {
        assert_eq!(call.core.agent_run().unwrap().id, other);
        Ok(Answer::default())
    });
    v.ticks(2);
    for verb in writes {
        let own = begin(&mut v, first);
        let mark = |run| MarkArgs {
            run,
            turns: turns.clone(),
            from: 0,
            through: 0,
            kind: Some(FoldKind::ReplOutput),
            note: None,
            step: 2,
            fence_generation: None,
        };
        if verb == verbs::UNFOLD {
            let stub = crate::set_up::stub(&mut v, mark(own));
            let _: StubPut = v.owner(verbs::STUB_PUT, &stub, home());
        }
        let input = |run| {
            frame(match verb.as_str() {
                "fold.mark" => encode(&mark(run)),
                "fold.unfold" => encode(&UnfoldArgs {
                    run,
                    fold: 1,
                    step: 2,
                    fence_generation: None,
                }),
                _ => encode(&CompactArgs {
                    run,
                    turns: turns.clone(),
                    note: None,
                    fence_generation: None,
                }),
            })
        };
        let (mine, theirs) = (input(own), input(other));
        let target = verb.clone();
        watching.next(verb.clone(), move |call| {
            assert_eq!(call.core.agent_run().unwrap().id, own);
            assert!(!call.core.grant_basis().is_granted());
            let refusal = body()
                .call(&target, call.cx, call.view, &theirs, call.core)
                .unwrap_err();
            assert_eq!(refusal.word, words::NOT_YOUR_RUN);
            call.answer()
        });
        bridge.next(step.clone(), move |call| {
            let answer = call.core.forward(&verb, &mine, &Narrowing::default());
            assert!(matches!(answer, InnerCall::Done(_)), "{verb}: {answer:?}");
            Ok(Answer::default())
        });
        let receipts = v.ticks(2);
        assert!(receipts.iter().any(|r| r.verb == step));
    }
}

#[test]
fn fold_packet_surfaces_in_window_and_cancelled_work_is_not_requeued() {
    let steps = Steps::default();
    // A try which asks for a continuation of one-shot work is permanently closed by
    // Run. Its exact kind/key then reports work_not_asked_again to the pack.
    let mut d = declaration();
    d.work = vec![WorkDecl::new(verbs::WRITE)];
    let mut v = watched(d, steps.clone());
    let turns = log(&mut v, &["one", "two", "three"], home());
    let packet = |run, text: &str| PacketArgs {
        run,
        text: text.into(),
        read: vec![turns[0].clone()],
        fence_generation: None,
    };
    let put: PacketPut = v.owner(verbs::PACKET_PUT, &packet(run(), "fork handoff"), home());
    let _: PacketPut = v.owner(
        verbs::PACKET_PUT,
        &packet(proofs_host::models::id("other"), "other run"),
        home(),
    );
    let plan = window(&mut v, &turns, 3).plan;
    let packets: Vec<_> = plan
        .raw
        .iter()
        .filter_map(|p| match &p.item {
            RawItem::Record { kind, text } if *kind == kinds::PACKET => {
                Some((&p.key, text.as_str()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(packets, vec![(&put.key, "fork handoff")]);
    let ask = CompactArgs {
        run: run(),
        turns,
        note: None,
        fence_generation: None,
    };
    let _: CompactAsked = v.owner(verbs::COMPACT, &ask, home());
    let (flight, _) = v
        .rows_and_reopen()
        .into_iter()
        .find(|(key, _)| key.table == kinds::RUN_STATE)
        .unwrap();
    steps.next(verbs::WRITE, |_| {
        Ok(Answer::default().then(NextMove::TryAgainAfter {
            after_ms: 0,
            left: Vec::new(),
        }))
    });
    v.ticks(2);
    steps.next(verbs::COMPACT, move |call| {
        assert!(
            call.core
                .work_not_asked_again(&verbs::WRITE, &flight.key)
                .is_some()
        );
        let answer = call.answer()?;
        assert!(
            answer.work.is_empty(),
            "the closed flight must not be enqueued again"
        );
        Ok(answer)
    });
    let _: CompactAsked = v.owner(verbs::COMPACT, &ask, home());
}

#[test]
fn the_window_rejects_open_foreign_and_misordered_steps_even_if_the_row_is_absent() {
    use core_pack_api::rows::conversation::TABLE_MESSAGE;
    use proofs_host::models::id;
    let mut v = vault();
    let step = |run, half: &[u8]| step_key(run, 0, half);
    let closed = step(run(), b"/1");
    let message = RowKey::new(TABLE_MESSAGE, vec![1; 99]);
    for turns in [vec![closed.clone()], vec![message.clone(), closed.clone()]] {
        assert!(window(&mut v, &turns, 2).window.raw.is_empty());
    }
    for turns in [
        vec![closed.clone(), step(run(), b"/0")],
        vec![step(id("elsewhere"), b"/1")],
        vec![closed, message],
    ] {
        let args = crate::set_up::window_args(turns, 2);
        let denied = refused(v.owner_answer(verbs::WINDOW, &args, home()));
        assert_eq!(denied.word, words::INPUT_UNREADABLE);
    }
}

fn surf(v: &mut Vault, cursor: Option<SurfAt>, way: SurfWay, size: u32) -> SurfPage {
    let args = SurfArgs {
        run: run(),
        cursor,
        way,
        size: Some(size),
    };
    v.owner(verbs::SURF, &args, home())
}

#[test]
fn a_run_is_surfed_both_ways_past_its_folds_and_nothing_is_written() {
    let mut v = vault();
    let source = turn_at(&mut v, "step input", home(), level::PUBLIC);
    let turns = closed_steps(&mut v, source.clone(), &["zero", "one", "two", "", "four"]);
    let stub = crate::set_up::stub(
        &mut v,
        crate::set_up::mark(&turns, 1, Some(FoldKind::ReplOutput), "the second step"),
    );
    let _: StubPut = v.owner(verbs::STUB_PUT, &stub, home());

    let at = |step, fold| SurfAt { step, fold };
    let on = [at(0, None), at(1, Some(1)), at(1, None), at(2, None), at(3, None), at(4, None)];
    let before = v.rows_and_reopen();
    let kept = |rows: &[(RowKey, core_pack_api::rows::store::Row)]| {
        let own = |key: &RowKey| key.table == STEP || key.table.as_str().starts_with("fold.");
        rows.iter().filter(|(key, _)| own(key)).cloned().collect::<Vec<_>>()
    };
    for (way, want) in [
        (SurfWay::On, on.to_vec()),
        (SurfWay::Back, on.iter().rev().copied().collect()),
    ] {
        for size in [1, 2, 6, 100] {
            let (mut seen, mut cursor) = (Vec::new(), None);
            loop {
                let page = surf(&mut v, cursor, way, size);
                assert!(!page.items.is_empty() && page.items.len() <= size as usize);
                seen.extend(page.items.iter().map(SurfItem::at));
                let Some(next) = page.next else { break };
                cursor = Some(next);
            }
            assert_eq!(seen, want, "{way:?} by {size}");
        }
    }
    assert_eq!(kept(&v.rows_and_reopen()), kept(&before));

    let page = surf(&mut v, Some(at(0, None)), SurfWay::On, 2);
    let [SurfItem::Fold(fold), SurfItem::Step(step)] = &page.items[..] else {
        panic!("{page:?}")
    };
    assert_eq!((&fold.steps[..], fold.kind), (&[1][..], Some(FoldKind::ReplOutput)));
    assert!(fold.text.as_ref().unwrap().contains(&fold.handle));
    assert_eq!((&step.key, &step.folds[..]), (&turns[1], &[1][..]));
    let (handle, bytes) = step.console.clone().unwrap();
    assert_eq!(bytes, 3);
    let args = OutputReadArgs {
        run: run(),
        handle,
        from: 0,
        len: 10,
        fence_generation: None,
    };
    let read: OutputBytes = v.owner(verbs::OUTPUT_READ, &args, home());
    assert_eq!(read.bytes, b"one", "the folded step is there whole");

    // What the steps were made from is gone, and they with it.
    v.erase(&source, home());
    let gone = surf(&mut v, None, SurfWay::Back, 100);
    assert_eq!((gone.items, gone.next), (Vec::new(), None));
}

#[test]
fn another_forks_run_is_surfed_as_far_as_the_caller_reads_today() {
    use crate::set_up::elsewhere;
    let mut v = vault();
    let source = turn_at(&mut v, "step input", home(), level::PUBLIC);
    closed_steps(&mut v, source, &["zero", "one"]);
    let args = |run| SurfArgs {
        run,
        cursor: None,
        way: SurfWay::Back,
        size: None,
    };
    let reader = v.let_in("reader", Some(home()));
    let page: SurfPage = v.done_by(Some(reader.key), verbs::SURF, &args(run()), home());
    assert_eq!(page.items.len(), 2);

    // The verb alone opens no row: it reads as a run that never was, and so does another world.
    let verb_alone = v.let_in("no reader", None);
    v.give(
        Holder::person(verb_alone.person),
        None,
        &[verbs::SURF],
        Reach::At(home()),
    );
    let none: SurfPage = v.done_by(Some(verb_alone.key), verbs::SURF, &args(run()), home());
    assert_eq!((none.items, none.next), (Vec::new(), None));
    let apart: SurfPage = v.owner(verbs::SURF, &args(run()), elsewhere());
    assert_eq!((apart.items, apart.next), (Vec::new(), None));
    let unknown: SurfPage = v.owner(verbs::SURF, &args(source_id()), home());
    assert!(unknown.items.is_empty());
    let stranger = v.let_in("stranger", None);
    let denied = refused(v.call_as(&stranger.key, verbs::SURF, &args(run()), home()));
    assert_eq!(denied.word, Name::new("grant.missing_power"));
}

fn source_id() -> Id {
    proofs_host::models::id("no such run")
}

/// A dispatcher that says which claim drives a run.
fn lanes(v: &mut Vault, run: Id, generation: u64) {
    let mut d = Declaration::new(Name::new("dispatch"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs.push(VerbDecl::read(
        pack_context_folding::dispatch::FORKS_LIST,
        Name::new("dispatch.form.forks_list_args"),
        Name::new("dispatch.form.forks_listed"),
    ));
    let body = crate::support::probe(&d, move |call| {
        type Asked = (Id, bool, (Option<()>, Option<()>, Option<u32>), bool, Option<(Id, u64)>);
        let (principal, .., by): Asked = call.args();
        assert_eq!(principal, call.cx.for_whom.id);
        let driven = u32::from(by == Some((run, generation)));
        Ok(Answer {
            output: encode(&(Vec::<()>::new(), driven, None::<String>)),
            ..Answer::default()
        })
    });
    v.build = v.build.clone().with_pack(d.clone(), body);
    v.reopen();
    v.install(&d);
}

#[test]
fn a_write_under_a_fence_needs_the_claim_that_stands() {
    let mut v = vault();
    let turns = log(&mut v, &["zero", "one", "two"], home());
    let mark = |turn, fence_generation| MarkArgs {
        fence_generation,
        ..crate::set_up::mark(&turns, turn, None, "a mark")
    };
    // Nobody can say who drives the run: the fence proves nothing.
    let denied = v.owner_answer(verbs::MARK, &mark(0, Some(7)), home());
    assert_eq!(refused(denied).word, words::NOT_YOUR_RUN);
    lanes(&mut v, run(), 7);
    let denied = v.owner_answer(verbs::MARK, &mark(0, Some(6)), home());
    assert_eq!(refused(denied).word, words::NOT_YOUR_RUN);
    let marked: Marked = v.owner(verbs::MARK, &mark(0, Some(7)), home());
    assert_eq!(marked.fold, 1);
    let _: Marked = v.owner(verbs::MARK, &mark(1, None), home());

    // The fence opens no run to a caller whose run it is not.
    let member = v.let_in("member", Some(home()));
    let read = OutputReadArgs {
        run: run(),
        handle: "out:0".into(),
        from: 0,
        len: 1,
        fence_generation: Some(7),
    };
    let denied = v.call_as(&member.key, verbs::OUTPUT_READ, &read, home());
    assert_eq!(refused(denied).word, words::NOT_YOUR_RUN);
}
