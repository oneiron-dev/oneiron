//! The real Gate, dispatcher, definitions and tasks. The two outside seats are
//! scripted at the port with proofs_host, not linked into the dispatch pack.

use super::seat::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::rows::store::BlobHash;
use core_pack_api::{
    Answer, BodyForm, CompiledBody, Declaration, EffectDecl, Undo, VerbDecl, Version,
};
use pack_agent_dispatch::forms::{names as form, *};
use pack_agent_dispatch::{kinds, ports, verbs};
use proofs_host::{Steered, Steps, done};

const ENDPOINT: Name = Name::new("seatendpoint");
const ATTACH: Name = Name::new("seatattach");

fn entry(pack: &Name, operation: &str) -> Name {
    Name::parse(&format!("{pack}.seat.{operation}")).unwrap()
}

fn outside_seat(pack: Name, steps: &Steps) -> (Declaration, Box<dyn CompiledBody + Send + Sync>) {
    let mut d = Declaration::new(pack.clone(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::parse(&format!("{pack}.rows")).unwrap();
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    let mut run = VerbDecl::write(
        entry(&pack, "run"),
        form::SEAT_RUN,
        form::SEAT_ENDED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    )
    .filling(ports::SEAT, ports::SEAT_RUN);
    run.answer_not_kept = true;
    d.verbs = vec![
        run,
        VerbDecl::read(
            entry(&pack, "describe"),
            form::SEAT_NOTHING,
            form::SEAT_DESCRIBED,
        )
        .filling(ports::SEAT, ports::SEAT_DESCRIBE),
        VerbDecl::read(entry(&pack, "note"), form::SEAT_NOTE, form::SEAT_NOTED)
            .filling(ports::SEAT, ports::SEAT_NOTE),
    ];
    d.ports_filled = vec![ports::SEAT];
    d.grant_asked.powers = d.verbs.iter().map(|v| v.name.clone()).collect();
    let seat = Steered::pinned(d.pin(), pack_agent_loop::body(), steps.clone());
    (d, Box::new(seat))
}

fn respond(steps: &Steps, verb: Name, answer: impl serde::Serialize) {
    let output = postcard::to_allocvec(&answer).unwrap();
    steps.next(verb, move |_| {
        Ok(Answer {
            output,
            ..Answer::default()
        })
    });
}

#[test]
fn dispatch_step_persists_seatendpoint_and_seatattach_streams_and_undone() {
    let replies = Steps::default();
    let mut vault = open_vault_with(
        ScriptedSeat::new(),
        vec![
            outside_seat(ENDPOINT, &replies),
            outside_seat(ATTACH, &replies),
        ],
    );
    let prompt = create_note(&mut vault, "prompt", "do the work", home());
    let outsider = vault.let_in("no run access", None);
    vault.give(
        Holder::person(outsider.person),
        None,
        &[verbs::EXHAUST],
        Reach::At(home()),
    );
    for pack in [ENDPOINT, ATTACH] {
        let name = pack.as_str();
        let fields = definition_fields(name, vec![powers::READ], Some(pack.clone()));
        let (saved, resident) = save_and_admit(&mut vault, fields, home());
        let args = SpawnArgs {
            definition: saved.made.definition,
            version: Some(saved.made.version),
            need: Name::new("dispatch.test_need"),
            prompt: prompt.clone(),
            narrowing: None,
            id: None,
        };
        let child = start_child(&mut vault, None, &args, home()).child;
        let agent = resident.agent;
        let cause = Cause {
            kind: verbs::SPAWN,
            row: core_pack_api::rows::store::RowKey::by_id(kinds::CHILD, child),
        };
        let undone = vec![pack_agent_dispatch::wake_id(&agent, &cause)];
        let streams = vec![
            StreamLeft {
                label: Name::new("tool.report"),
                bytes: format!("plain stream returned by {name}").into_bytes(),
                used_a_secret: false,
            },
            StreamLeft {
                label: Name::new("tool.trace"),
                bytes: format!("private stream returned by {name}").into_bytes(),
                used_a_secret: true,
            },
        ];
        let landed = if pack == ATTACH {
            respond(
                &replies,
                entry(&pack, "run"),
                SeatEnded {
                    end: SeatEnd::Parked {
                        after_ms: 1000,
                        left: vec![5],
                    },
                    undone: undone.clone(),
                    streams: vec![],
                },
            );
            vault.tick_after(1);
            2
        } else {
            1
        };
        respond(
            &replies,
            entry(&pack, "run"),
            SeatEnded {
                end: SeatEnd::Ended,
                streams: streams.clone(),
                undone: undone.clone(),
            },
        );
        vault.tick_after(1001);
        let rows = vault.stored_rows();
        let outcomes: Vec<_> = rows
            .iter()
            .filter(|(key, _)| key.table.as_str() == "run.work")
            .filter(|(_, row)| {
                row.field_in_form::<serde_json::Value>("kind").unwrap()["name"] == "dispatch.step"
            })
            .map(|(_, row)| row.field_in_form::<serde_json::Value>("outcome").unwrap())
            .collect();
        assert_eq!(outcomes.len(), if pack == ATTACH { 2 } else { 1 });
        assert!(
            outcomes.iter().all(|outcome| outcome == "Done"),
            "{outcomes:?}"
        );
        assert!(rows.iter().any(|(key, _)| key.table == kinds::EXHAUST));
        for stream in &streams {
            let bytes = &stream.bytes;
            assert!(
                !rows
                    .iter()
                    .any(|(_, r)| r.body.windows(bytes.len()).any(|w| w == bytes))
            );
            let hash = BlobHash::of(bytes);
            assert_eq!(
                vault.large_bytes_holding(bytes),
                vec![format!("{} ({})", kinds::EXHAUST, hash.to_hex())]
            );
        }
        vault.reopen();
        let attempt = ExhaustArgs {
            agent,
            run: child,
            landed,
        };
        let denied = vault.call_as(&outsider.key, verbs::EXHAUST, &attempt, home());
        assert_eq!(
            proofs_host::refused(denied).word,
            pack_agent_dispatch::words::NOT_ALLOWED
        );
        let shown: ExhaustShown = vault.owner(verbs::EXHAUST, &attempt, home());
        assert_eq!(shown, ExhaustShown { streams, undone });
    }
}

#[test]
fn dispatch_advance_routes_via_agentdef_seat_of_and_calls_describe_note() {
    use pack_agent_definitions::forms::{BindArgs, MadeSeen, SaveArgs, Saved};
    use pack_agent_definitions::verbs as defs;
    use pack_tasks::forms::{CreateArgs, Created, TaskRef};
    use pack_tasks::verbs as tasks;

    let replies = Steps::default();
    let mut vault = open_vault_with(
        ScriptedSeat::new(),
        vec![
            outside_seat(ENDPOINT, &replies),
            (pack_tasks::declaration(), Box::new(pack_tasks::body())),
        ],
    );
    let who = vault.let_in_agent("worker", Some(home()));
    let agent = who.person.0;
    vault.name_agent(who.person);
    vault.give(
        Holder::person(who.person),
        None,
        &[verbs::ADVANCE],
        Reach::At(home()),
    );
    for bound in [false, true] {
        if bound {
            let fields = definition_fields("worker-seat", vec![powers::READ], Some(ENDPOINT));
            let save = SaveArgs {
                definition: None,
                after: None,
                fields,
            };
            let saved: Saved = vault.owner(defs::SAVE, &save, home());
            let bind = BindArgs {
                agent,
                definition: saved.made.definition,
                version: saved.made.version,
            };
            let _: Vec<MadeSeen> = vault.owner(defs::BIND, &bind, home());
            respond(
                &replies,
                entry(&ENDPOINT, "describe"),
                SeatDescribed { outside: true },
            );
        }
        let info = SeatInfoArgs { agent };
        let described: SeatDescribed =
            vault.done_by(Some(who.key), verbs::SEAT_INFO, &info, home());
        assert_eq!(described.outside, bound);
        let create = CreateArgs {
            assignee: Some(agent),
            ..CreateArgs::line(if bound { "endpoint" } else { "loop" })
        };
        let made: Created = vault.done_by(Some(who.key), tasks::CREATE, &create, home());
        let accepted = vault.call_as(
            &who.key,
            tasks::ACCEPT,
            &TaskRef { task: made.task },
            home(),
        );
        let changed = done(accepted, &tasks::ACCEPT).1.changed;
        let fact = changed
            .into_iter()
            .find(|k| k.table == pack_tasks::kinds::FACT)
            .unwrap();
        let cause = Cause {
            kind: pack_tasks::kinds::FACT,
            row: fact,
        };
        let ask = WakeArgs {
            agent,
            cause: cause.clone(),
            line: None,
            class: None,
            job: None,
            from: None,
        };
        let woken: Woken = vault.done_by(Some(who.key), verbs::WAKE, &ask, home());
        let stream = StreamLeft {
            label: Name::new("tool.answer"),
            bytes: b"response from the configured seat".to_vec(),
            used_a_secret: true,
        };
        if bound {
            respond(
                &replies,
                entry(&ENDPOINT, "run"),
                SeatEnded {
                    end: SeatEnd::Parked {
                        after_ms: 0,
                        left: vec![42],
                    },
                    streams: vec![stream.clone()],
                    undone: vec![woken.wake],
                },
            );
        }
        let advance = Advance {
            cause: cause.clone(),
            expected: 0,
        };
        let result: Advanced = vault.done_by(Some(who.key), verbs::ADVANCE, &advance, home());
        assert_eq!(result.landed, 1);
        if !bound {
            assert!(!receipts_for(&mut vault, &pack_agent_loop::verbs::SEAT_RUN).is_empty());
            vault.reopen();
            continue;
        }
        assert_eq!(result.seat.undone, vec![woken.wake]);
        let rows = vault.stored_rows();
        assert!(!rows.iter().any(|(_, r)| {
            r.body
                .windows(stream.bytes.len())
                .any(|w| w == stream.bytes)
        }));
        vault.reopen();
        let attempt = ExhaustArgs {
            agent,
            run: result.run,
            landed: result.landed,
        };
        let read: ExhaustShown = vault.done_by(Some(who.key), verbs::EXHAUST, &attempt, home());
        assert_eq!(read.streams, vec![stream]);
        assert_eq!(read.undone, vec![woken.wake]);
        let note = SeatNote {
            run: RunRef::OfAgent { agent, n: 0 },
            id: result.run,
            note: cause.row,
            class: MessageClass::FollowUp,
            wake: Some(woken.wake),
        };
        respond(
            &replies,
            entry(&ENDPOINT, "note"),
            SeatNoted { taken: true },
        );
        let noted: SeatNoted = vault.done_by(Some(who.key), verbs::SEAT_NOTE, &note, home());
        assert!(noted.taken);
    }
}

#[test]
fn wood_clone_lead_bound_resident_spawns_and_failed_child_wakes_asker_inbox() {
    use core_gate::kinds::TABLE_RUN_CUT;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::carry::RunCut;
    use core_pack_api::rows::store::RowKey;
    use pack_agent_definitions::definition_forms::{ResolveInput, Resolved, selector};
    use pack_agent_definitions::forms::{BindArgs, MadeSeen, SaveArgs, Saved};
    use pack_agent_definitions::verbs as defs;
    use pack_agent_dispatch::fork_forms::{ForkArgs, SpawnInput};
    use pack_agent_dispatch::words;
    use proofs_host::{Vault, refused};

    let replies = Steps::default();
    let mut vault = open_vault_with(ScriptedSeat::new(), vec![outside_seat(ATTACH, &replies)]);
    let root = core_vault::log::log_place();
    let at = vault.start_project("A", root.world);
    let sibling = vault.start_project("B", root.world);
    let lead = vault.let_in_agent("Lead", Some(at));
    let agent = lead.person.0;
    let who = Some(lead.key);
    vault.name_agent(lead.person);
    let holder = Holder::person(lead.person);
    vault.give(holder, None, &[powers::READ], Reach::At(root));
    vault.give(holder, None, &[verbs::SPAWN], Reach::At(at));
    let mut save = |name| {
        let fields = definition_fields(name, vec![powers::READ], Some(ATTACH));
        let args = SaveArgs {
            definition: None,
            after: None,
            fields,
        };
        let saved: Saved = vault.owner(defs::SAVE, &args, root);
        saved.made
    };
    let lead_def = save("Lead");
    let template = save("Review");
    let bind = |agent| BindArgs {
        agent,
        definition: lead_def.definition,
        version: lead_def.version,
    };
    let _: Vec<MadeSeen> = vault.owner(defs::BIND, &bind(agent), root);
    let prompt = create_note(&mut vault, "Brief", "review this", at);
    let legacy = SpawnArgs {
        definition: lead_def.definition,
        version: Some(lead_def.version),
        need: Name::new("dispatch.test_need"),
        prompt: prompt.clone(),
        narrowing: None,
        id: None,
    };
    let fork = SpawnInput::Fork {
        anchor: None,
        args: ForkArgs {
            kind: "solo".into(),
            template: Some(selector(&template.definition)),
            one_shot: None,
            need: legacy.need.clone(),
            prompt: prompt.clone(),
            narrowing: None,
            id: None,
        },
    };
    let spawned: Spawned = vault.done_by(who, verbs::SPAWN, &fork, at);
    let child = spawned.child;
    let trace = ResolveInput::Run { child };
    let ran: Option<Resolved> = vault.done_by(who, defs::RESOLVE, &trace, at);
    assert_eq!(ran.unwrap().chain, [template]);

    let inbox = |v: &mut Vault| {
        let args = InboxArgs {
            agent,
            cursor: vec![],
            size: None,
        };
        let page: InboxShown = v.done_by(who, verbs::INBOX, &args, at);
        page.wakes
    };
    let answer = |end| {
        respond(
            &replies,
            entry(&ATTACH, "run"),
            SeatEnded {
                end,
                streams: vec![],
                undone: vec![],
            },
        )
    };
    let cause = |kind| Cause {
        kind,
        row: RowKey::by_id(kinds::CHILD, child),
    };
    answer(SeatEnd::Parked {
        after_ms: 1000,
        left: vec![],
    });
    vault.tick_after(1);
    let pending = inbox(&mut vault);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].cause, cause(verbs::SPAWN));
    answer(SeatEnd::Failed {
        word: words::SEAT_GAVE_BACK,
    });
    vault.tick_after(1001);
    // The lead is both asker and agent: only the terminal wake may remain.
    let ended = inbox(&mut vault);
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].cause, cause(kinds::CHILD));
    assert_eq!(ended[0].from.as_ref(), Some(&prompt));

    let named: Spawned = vault.done_by(who, verbs::SPAWN, &legacy, at);
    let rows = vault.rows_and_reopen();
    for run in [child, named.child] {
        let (_, row) = rows
            .iter()
            .find(|(key, row)| {
                key.table == TABLE_RUN_CUT && row.field_in_form::<Id>("run_id").unwrap() == run
            })
            .expect("the Gate bound the child");
        assert_eq!(row.field_in_form::<Id>("agent").unwrap(), agent);
        let cut: RunCut = row.field_in_form("cut").unwrap();
        assert!(cut.allows_place(&at));
        assert!(!cut.allows_place(&root));
        assert!(!cut.allows_place(&sibling));
    }
    let other = vault.let_in_agent("Another", None);
    let _: Vec<MadeSeen> = vault.owner(defs::BIND, &bind(other.person.0), root);
    let ambiguous = vault.call_as(&lead.key, verbs::SPAWN, &legacy, at);
    assert_eq!(refused(ambiguous).word, words::NO_SUCH_AGENT);
}

#[test]
fn wood_clone_lead_admitted_resident_wins_tie_and_unattached_replies_need_a_visible_prompt() {
    use core_gate::types::ReceiptEnd;
    use core_pack_api::rows::store::RowKey;
    use pack_agent_definitions::forms::{BindArgs, MadeSeen};
    use pack_agent_definitions::verbs as defs;
    use pack_agent_dispatch::words;
    use pack_agent_loop::body::carry::LocalStepPlan;
    use pack_notes::verbs::CREATE;

    let script = ScriptedSeat::new();
    let mut vault = open_vault(script.clone());
    let at = vault.start_project("A", home().world);
    let sibling = vault.start_project("B", home().world);
    let fields = definition_fields(
        "Worker",
        vec![CREATE, powers::READ],
        Some(pack_agent_loop::PACK),
    );
    let (saved, admitted) = save_and_admit(&mut vault, fields, home());
    let other = vault.let_in_agent("Bound", None);
    let definition = saved.made.definition;
    let bind = BindArgs {
        agent: other.person.0,
        definition,
        version: saved.made.version,
    };
    let _: Vec<MadeSeen> = vault.owner(defs::BIND, &bind, home());
    let prompt = create_note(&mut vault, "Brief", "work here", at);
    let outside = create_note(&mut vault, "Private", "not a child input", sibling);
    let start = |prompt| SpawnArgs {
        definition,
        version: None,
        need: Name::new("dispatch.test_need"),
        prompt,
        narrowing: None,
        id: None,
    };
    let success = start_child(&mut vault, None, &start(prompt.clone()), at).child;
    let failure = start_child(&mut vault, None, &start(prompt), at).child;
    let hidden = start_child(&mut vault, None, &start(outside), at).child;
    let failed = SeatEnd::Failed {
        word: words::SEAT_GAVE_BACK,
    };
    let park = SeatEnd::Parked {
        after_ms: 0,
        left: vec![],
    };
    script.script_child(
        success,
        vec![note_step("Inside", "allowed", at, SeatEnd::Ended)],
    );
    script.script_child(
        failure,
        vec![
            note_step("Above", "not allowed", home(), park),
            note_step("Beside", "not allowed", sibling, failed.clone()),
        ],
    );
    script.script_child(
        hidden,
        vec![LocalStepPlan {
            call: None,
            narrowing_place: None,
            end: failed,
        }],
    );
    vault.tick_reports(6);
    let tries = script.seen_runs();
    assert_eq!(tries.len(), 4);
    assert!(tries.iter().all(|run| run.agent == admitted.agent));
    let args = InboxArgs {
        agent: vault.owner_person().0,
        cursor: vec![],
        size: None,
    };
    let inbox: InboxShown = vault.owner(verbs::INBOX, &args, at);
    assert_eq!(inbox.wakes.len(), 2);
    for child in [success, failure] {
        let row = RowKey::by_id(kinds::CHILD, child);
        assert!(
            inbox
                .wakes
                .iter()
                .any(|w| w.cause.kind == kinds::CHILD && w.cause.row == row)
        );
    }
    // Even the failure whose prompt was outside the cut must commit, not refuse the work entry.
    let steps = receipts_for(&mut vault, &verbs::STEP);
    assert_eq!(
        steps
            .iter()
            .filter(|r| r.end == ReceiptEnd::Applied)
            .count(),
        4
    );
    let writes = receipts_for(&mut vault, &CREATE);
    let own = writes.iter().filter(|r| r.actor.id == admitted.agent);
    assert_eq!(
        own.clone().filter(|r| r.end == ReceiptEnd::Applied).count(),
        1
    );
    let refused: Vec<_> = own.filter(|r| r.end == ReceiptEnd::Refused).collect();
    assert_eq!(refused.len(), 2);
    assert!(refused.iter().all(|r| matches!(
        r.word.as_ref().map(Name::as_str),
        Some("gate.run_narrowed" | "gate.carry_outside_place")
    )));
}
