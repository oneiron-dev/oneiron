//! Live fold verbs through the Gate. The step fixture uses the published closed half and
//! the same ReadersOfSources rule as the loop; only the sandbox itself is absent.

use crate::set_up::{home, log, run, turn_at, vault};
use crate::writer::{Replies, vault_with_a_writer_that_asks};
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
use proofs_host::{Build, Reach, Steered, Steps, Vault, calling_pack, frame, refused};

fn window(v: &mut Vault, turns: &[RowKey], step: u64) -> WindowWithPlan {
    v.owner(
        verbs::WINDOW,
        &WindowArgs {
            run: run(),
            turns: turns.to_vec(),
            step,
            used_tokens: 10,
            window_tokens: 1000,
        },
        home(),
    )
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
    let steps = Steps::default();
    let fixture = Steered::pinned(d.pin(), calling_pack::calling_any([]).1, steps.clone());
    v.build = v.build.clone().with_pack(d.clone(), fixture);
    v.reopen();
    v.install(&d);
    consoles
        .iter()
        .enumerate()
        .map(|(n, console)| {
            let step = n as u64;
            let key = RowKey::new(
                STEP,
                [
                    run().to_stored().as_slice(),
                    b"/step/",
                    &step.to_be_bytes(),
                    b"/1",
                ]
                .concat(),
            );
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
            let draft = Draft::in_form(key.clone(), STEP, home(), &row).unwrap();
            let kind = kind.clone();
            let source = source.clone();
            steps.next(PUT, move |call| {
                let memory = call.core.memory();
                let writer = WriteContext {
                    writer: memory.writer().unwrap(),
                    at: call.cx.at,
                };
                let batch = memory.put_table_row(call.view, &kind, &writer, draft, &[source])?;
                Ok(Answer {
                    batch,
                    ..Answer::default()
                })
            });
            let _: () = v.owner(PUT, &row, home());
            key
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
    use pack_model_routing::{
        forms::{Locality, Provider, RowsChanged},
        verbs as model,
    };
    let console =
        "surveyed the orchard, checked the trees for insects and recorded this season's harvest"
            .repeat(3);
    for (local, band, expected) in [
        (true, level::PUBLIC, None),
        (false, level::PUBLIC, Some(words::ROUTE_NOT_PROVED)),
        (true, level::SEALED, Some(words::SPAN_SEALED)),
    ] {
        let (mut v, heard) = vault_with_a_writer_that_asks(Replies::Summary);
        v.never_ask_for_reversible_work();
        if local {
            let mut provider = v
                .rows_and_reopen()
                .into_iter()
                .find_map(|(_, row)| {
                    (row.kind == pack_model_routing::kinds::PROVIDER)
                        .then(|| row.read_in_form::<Provider>().unwrap())
                })
                .unwrap();
            provider.host = None;
            provider.locality = Locality::OnDevice;
            let _: RowsChanged = v.owner(model::PROVIDER_PUT, &provider, home());
            let _: RowsChanged = v.owner(model::HERE_REPORT, &(), home());
        }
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
                },
                home(),
            );
            let plan = window(&mut v, &turns, 4).plan;
            let kind = if local {
                PrefixCutKind::GeneratedSummary
            } else {
                PrefixCutKind::ReferenceOnly
            };
            assert_eq!(plan.eligible_prefix_ends.last().unwrap().cut_kind, kind);
        }
        let _: CompactAsked = v.owner(
            verbs::COMPACT,
            &CompactArgs {
                run: run(),
                turns: turns.clone(),
                note: None,
            },
            home(),
        );
        v.ticks(6);
        let after = window(&mut v, &turns, 4);
        let heard = heard.lock().unwrap();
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
    let board = pack_context_board::declaration();
    let notes = proofs_test_client::declaration();
    let mut v = Vault::open(
        Build::default()
            .with_pack(board.clone(), pack_context_board::body())
            .with_pack(notes.clone(), proofs_test_client::body())
            .with_pack(d.clone(), fold),
    );
    for pack in [board, notes, d] {
        v.install(&pack);
    }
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

    let args = mark(&turns, 0, 0, None, "first step", 2);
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
    for agent in [first, second] {
        v.give(
            Holder::person(agent.person),
            None,
            &[
                START,
                powers::READ,
                powers::WORK,
                verbs::MARK,
                verbs::UNFOLD,
                verbs::COMPACT,
            ],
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
        };
        if verb == verbs::UNFOLD {
            let marked: Marked = v.owner(verbs::MARK, &mark(own), home());
            let _: StubPut = v.owner(
                verbs::STUB_PUT,
                &StubArgs {
                    run: own,
                    fold: marked.fold,
                    turns: turns.clone(),
                    outputs: vec![FoldedTurn {
                        turn: 0,
                        handles: vec!["out:0".into()],
                        ids: Vec::new(),
                    }],
                },
                home(),
            );
        }
        let input = |run| {
            frame(match verb.as_str() {
                "fold.mark" => encode(&mark(run)),
                "fold.unfold" => encode(&UnfoldArgs {
                    run,
                    fold: 1,
                    step: 2,
                }),
                _ => encode(&CompactArgs {
                    run,
                    turns: turns.clone(),
                    note: None,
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
