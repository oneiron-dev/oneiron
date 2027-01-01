//! The Gate judges a bound seat's drafts, forwards and continuations independently.

use super::seat::*;
use core_gate::types::ReceiptEnd;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::STANDING_GRANT_WORK;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::memory::WriteContext;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, Want};
use core_pack_api::{
    Answer, AnswerNotAtHand, ArmMove, BodyForm, Callers, CompiledBody, Declaration, InnerCall,
    NextMove, Undo, VerbDecl, Version, WorkDecl, WorkTry,
};
use pack_agent_definitions::forms::{GetArgs, Saved};
use pack_agent_definitions::verbs as defs;
use pack_agent_dispatch::forms::{
    Narrowing, SeatDescribed, SeatEnd, SeatEnded, SeatNoted, SeatRun, SpawnArgs, Spawned, StepWork,
};
use pack_agent_dispatch::{child_id, kinds, verbs};
use pack_notes::verbs as notes;
use proofs_host::{Build, Steered, Steps, Vault, decode, frame, models::encode, refused};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("dispatch.child.test"), &[tag.as_bytes()])
}

fn spawn(saved: &Saved, prompt: &RowKey, need: Name, verbs: &[Name]) -> SpawnArgs {
    SpawnArgs {
        definition: saved.made.definition,
        version: Some(saved.made.version),
        id: Some(id(need.as_str())),
        need,
        prompt: prompt.clone(),
        narrowing: Some(Narrowing {
            verbs: verbs.to_vec(),
            places: vec![home()],
        }),
    }
}

// The stored child form is private. Alter it as an independent writer would.
#[derive(Serialize, Deserialize)]
struct Child {
    child: Id,
    asker: Id,
    parent: Option<Id>,
    place: Place,
    definition: Id,
    requested_version: Option<u32>,
    resolved_version: u32,
    agent: Id,
    seat: Name,
    need: Name,
    prompt: RowKey,
    narrowing: Option<Narrowing>,
}

fn change_child(answer: &mut Answer, edit: impl FnOnce(&mut Child)) {
    let Some(Want::Put(draft)) = answer.batch.wants.first_mut() else {
        panic!("spawn must draft its child");
    };
    let mut child = core_pack_api::rows::form::decode(&draft.body).unwrap();
    edit(&mut child);
    draft.body = core_pack_api::rows::form::encode(&child).unwrap();
}

#[test]
fn gate_refuses_spawn_output_and_repeat_draft_metadata_mismatches() {
    let script = ScriptedSeat::default();
    let steps = Steps::default();
    let dispatch = Steered::new(pack_agent_dispatch::body(), steps.clone());
    let mut vault = installed(scripted(script.clone(), dispatch));
    let place = home();
    let prompt = create_note(&mut vault, "Task", "write a note", place);
    let powers = [
        notes::CREATE,
        verbs::SPAWN,
        defs::GET,
        defs::SEAT_OF,
        powers::READ,
    ];
    let fields = definition_fields("worker", powers.to_vec(), Some(pack_agent_loop::PACK));
    let (saved, _) = save_and_admit(&mut vault, fields, place);
    let owner = vault.owner_person().0;
    let next_spawn = |edit: fn(&mut Answer)| {
        steps.next(verbs::SPAWN, move |call| {
            let mut result = call.answer()?;
            edit(&mut result);
            Ok(result)
        });
    };
    let wrong_id = |out: &mut Answer| out.output = answer(&Spawned { child: id("other") }).output;
    let cases: [(&str, fn(&mut Answer)); 6] = [
        ("wrong_id", wrong_id),
        ("malformed", |out| out.output = b"not-a-spawned".to_vec()),
        ("parent", |out| {
            change_child(out, |row| row.parent = Some(id("other")))
        }),
        ("version", |out| {
            change_child(out, |row| row.resolved_version += 7)
        }),
        ("agent", |out| {
            change_child(out, |row| row.agent = id("other"))
        }),
        ("seat", |out| {
            change_child(out, |row| row.seat = Name::new("other_seat"))
        }),
    ];
    let request = |need| spawn(&saved, &prompt, need, &[notes::CREATE]);
    for (tag, edit) in cases {
        next_spawn(edit);
        let call = vault.owner_answer(verbs::SPAWN, &request(Name::new(tag)), place);
        assert_eq!(refused(call).word.as_str(), "gate.run_narrowed", "{tag}");
    }
    assert!(
        !vault
            .rows_and_reopen()
            .iter()
            .any(|(key, _)| key.table == kinds::CHILD)
    );
    vault.tick_reports(4);
    assert!(script.seen_runs().is_empty());

    let clean = request(Name::new("clean"));
    let child = child_id(&owner, &clean.id.unwrap());
    script.script_child(
        child,
        vec![note_step("From child", "done", place, SeatEnd::Ended)],
    );
    assert_eq!(start_child(&mut vault, None, &clean, place).child, child);
    vault.tick_reports(5);
    assert!(
        stored_note_titles(&mut vault)
            .iter()
            .any(|title| title == "From child")
    );
    vault.reopen();
    next_spawn(wrong_id);
    let repeat = vault.owner_answer(verbs::SPAWN, &clean, place);
    assert_eq!(refused(repeat).word.as_str(), "gate.run_narrowed");
    assert_eq!(start_child(&mut vault, None, &clean, place).child, child);

    let parent = spawn(&saved, &prompt, Name::new("parent_run"), &powers);
    let parent_id = child_id(&owner, &parent.id.unwrap());
    let grandchild = request(Name::new("grandchild"));
    script.script_child(
        parent_id,
        vec![action(
            verbs::SPAWN,
            encode(&grandchild),
            place,
            SeatEnd::Ended,
        )],
    );
    assert_eq!(
        start_child(&mut vault, None, &parent, place).child,
        parent_id
    );
    next_spawn(|out| change_child(out, |row| row.parent = None));
    vault.tick_reports(4);
    let rows = vault.stored_rows();
    assert!(Receipts::read(&rows).get(&verbs::SPAWN).iter().any(|r| {
        r.carried.is_some()
            && r.end == ReceiptEnd::Refused
            && r.word.as_ref().map(Name::as_str) == Some("gate.run_narrowed")
    }));
    let children: Vec<_> = rows
        .into_iter()
        .filter(|(key, _)| key.table == kinds::CHILD)
        .map(|(key, _)| key)
        .collect();
    assert_eq!(children.len(), 2);
    for id in [child, parent_id] {
        assert!(children.contains(&RowKey::by_id(kinds::CHILD, id)));
    }
}

fn with_seat(
    build: Build,
    d: Declaration,
    on_run: impl Fn(Call<'_>, SeatRun) -> Result<Answer, Refusal> + Send + Sync + 'static,
) -> Build {
    let [describe, run, note] = ["desc", "run", "note"].map(|suffix| entry(&d.name, suffix));
    let body = probe(&d, move |call| {
        if call.name == &describe {
            return Ok(answer(&SeatDescribed { outside: false }));
        }
        if call.name == &note {
            return Ok(answer(&SeatNoted { taken: false }));
        }
        assert_eq!(call.name, &run, "no job or queued work may run");
        let step = call.args();
        on_run(call, step)
    });
    build.with_pack(d, body)
}

fn ended(end: SeatEnd) -> Answer {
    answer(&SeatEnded {
        end,
        undone: Vec::new(),
        streams: Vec::new(),
    })
}

fn parked(left: &str) -> SeatEnd {
    SeatEnd::Parked {
        after_ms: 0,
        left: left.as_bytes().to_vec(),
    }
}

const READ: Name = Name::new("target.read");
const FIRST: Name = Name::new("target.first");
const SECOND: Name = Name::new("target.second");
const TABLE: Name = Name::new("target.row");
const WRITE_SEAT: Name = Name::new("wseat");
const READ_SEAT: Name = Name::new("rseat");

#[derive(Default)]
struct Deliveries {
    reads: usize,
    forwards: Vec<InnerCall>,
    writes: Vec<(Name, String)>,
}

fn target(log: Arc<Mutex<Deliveries>>) -> (Declaration, impl CompiledBody + Send + Sync) {
    let mut d = Declaration::new(Name::new("target"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(TABLE, TABLE, Shape::Table)];
    let fx = Name::new("target.fx");
    d.effects = vec![effect(fx.clone())];
    let input = Name::new("target.form.in");
    let output = Name::new("target.form.out");
    d.verbs = vec![
        VerbDecl::read(READ, input.clone(), output.clone()),
        write(
            FIRST,
            input.clone(),
            output.clone(),
            std::slice::from_ref(&fx),
        ),
        write(SECOND, input, output, &[fx]),
    ];
    let body = probe(&d, move |call| {
        let tag: String = call.args();
        let mut out = answer(&tag);
        if call.name != &READ {
            log.lock()
                .unwrap()
                .writes
                .push((call.name.clone(), tag.clone()));
            let key = RowKey::by_id(TABLE, id(&format!("{}.{tag}", call.name)));
            out.batch = Batch::new().put(Draft::of(key, TABLE, call.cx.place, &tag));
        }
        Ok(out)
    });
    (d, body)
}

#[test]
fn redelivered_bound_seat_reuses_stable_slot_and_blocks_different_verb() {
    let body = pack_agent_dispatch::body();
    let remaining = Mutex::new(2u8);
    let dispatch = probe(&pack_agent_dispatch::declaration(), move |call| {
        let deliver = || body.call(call.name, call.cx, call.view, call.input, call.core);
        let mut out = deliver()?;
        if call.name == &verbs::STEP {
            let attempt = WorkTry::read(call.input)?;
            let work: StepWork = decode(&attempt.bytes);
            // Retry the first failed delivery in a new fill slot. For the read seat,
            // repeat two parks without changing the persisted continuation.
            if work.seat == WRITE_SEAT && matches!(out.next, NextMove::GiveUp { .. }) {
                return deliver();
            }
            if work.seat == READ_SEAT
                && let (Some(prior), NextMove::TryAgainAfter { left, .. }) =
                    (attempt.left, &mut out.next)
            {
                let mut count = remaining.lock().unwrap();
                if *count > 0 {
                    *count -= 1;
                    *left = prior;
                }
            }
        }
        Ok(out)
    });

    let log = Arc::new(Mutex::new(Deliveries::default()));
    let (decl, target) = target(log.clone());
    let mut build = Build::default()
        .with_pack(
            pack_agent_definitions::declaration(),
            pack_agent_definitions::body(),
        )
        .with_pack(pack_agent_dispatch::declaration(), dispatch);
    enum Delivery {
        Crash,
        ReadFirst,
        Forward,
    }
    use Delivery::*;
    let write = vec![
        (0, Crash, FIRST, "w-first", None),
        (0, ReadFirst, SECOND, "w-blocked", Some("s1")),
        (1, Forward, SECOND, "w-next", None),
    ];
    let read = vec![
        (0, ReadFirst, READ, "r-noop", Some("r1")),
        (1, Forward, FIRST, "r-first", Some("r2")),
        (1, ReadFirst, SECOND, "r-blocked", Some("r2")),
        (1, Forward, FIRST, "r-first", Some("r2")),
        (2, Forward, SECOND, "r-next", None),
    ];
    for (pack, plans) in [(WRITE_SEAT, write), (READ_SEAT, read)] {
        let d = seat_declaration(pack.clone(), pack == WRITE_SEAT, &[defs::GET, powers::READ]);
        let plans = Mutex::new(VecDeque::from(plans));
        let log = log.clone();
        build = with_seat(build, d, move |call, run| {
            let (expected, delivery, verb, tag, next) = plans
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected delivery");
            assert_eq!(run.landed, expected, "{tag}");
            if matches!(delivery, ReadFirst) {
                let args = GetArgs {
                    definition: run.child.unwrap().definition,
                    version: None,
                };
                let got = call.core.call_verb(&defs::GET, &frame(encode(&args)));
                assert!(matches!(got, InnerCall::Done(_)), "{got:?}");
                log.lock().unwrap().reads += 1;
            }
            let cut = core_pack_api::Narrowing {
                verbs: None,
                place: Some(call.cx.place),
            };
            let ack = call.core.forward(&verb, &frame(encode(&tag)), &cut);
            log.lock().unwrap().forwards.push(ack);
            if matches!(delivery, Crash) {
                return Err(Refusal::new(Name::new("wseat.err"), "crash before park"));
            }
            Ok(ended(next.map_or(SeatEnd::Ended, parked)))
        });
    }
    let mut vault = installed(build.with_pack(decl, target));
    let caller = vault.let_in("RelayTester", Some(home()));
    let allowed = [READ, FIRST, SECOND, defs::GET, powers::READ];
    let mut rights = allowed.to_vec();
    rights.extend([verbs::SPAWN, defs::SEAT_OF]);
    vault.give(Holder::person(caller.person), None, &rights, Reach::Vault);
    for pack in [WRITE_SEAT, READ_SEAT] {
        let fields = definition_fields(pack.as_str(), allowed.to_vec(), Some(pack.clone()));
        let (saved, _) = save_and_admit(&mut vault, fields, home());
        let args = spawn(&saved, &RowKey::by_id(TABLE, id("prompt")), pack, &allowed);
        let child = start_child(&mut vault, Some(caller), &args, home());
        assert_eq!(child.child, child_id(&caller.person.0, &args.id.unwrap()));
    }
    vault.tick_reports(16);
    let mut trace = log.lock().unwrap();
    assert_eq!(trace.reads, 3);
    assert_eq!(trace.forwards.len(), 8);
    for ack in &trace.forwards {
        assert_eq!(ack, &InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld));
    }
    trace.writes.sort();
    assert_eq!(
        trace.writes,
        [
            (FIRST, "r-first".to_owned()),
            (FIRST, "w-first".to_owned()),
            (SECOND, "r-next".to_owned()),
            (SECOND, "w-next".to_owned()),
        ]
    );
    let applied = Receipts::read(&vault.stored_rows())
        .get(&SECOND)
        .iter()
        .filter(|r| r.end == ReceiptEnd::Applied)
        .count();
    assert_eq!(applied, 2);
}

fn empty_cut<const N: usize>(vault: &mut Vault, seat: Name, cases: [&'static str; N]) -> [Id; N] {
    let prompt = create_note(vault, "Brief", "empty cut", home());
    let fields = definition_fields("empty-cut", vec![powers::READ], Some(seat));
    let (saved, _) = save_and_admit(vault, fields, home());
    let owner = vault.owner_person().0;
    cases.map(|tag| {
        let args = spawn(&saved, &prompt, Name::new(tag), &[]);
        let child = start_child(vault, None, &args, home()).child;
        assert_eq!(child, child_id(&owner, &args.id.unwrap()));
        child
    })
}

const NOT_KEPT: &str = "gate.carry_answer_not_kept";

#[test]
fn bound_seat_skipping_forward_cannot_commit_pack_state_under_empty_verb_set() {
    const SEAT: Name = Name::new("skseat");
    const WORK: Name = Name::new("skseat.work");
    const JOB: Name = Name::new("skseat.job");
    const ROW: Name = Name::new("skseat.row");
    const FX: Name = Name::new("skseat.fx");
    let mut d = seat_declaration(SEAT, true, &[powers::READ, WORK, JOB]);
    d.kinds = vec![KindDecl::new(ROW, ROW, Shape::Table)];
    d.work = vec![WorkDecl::new(WORK)];
    d.jobs = vec![
        JobDecl::new(JOB, When::PerArming)
            .under_power(JOB)
            .at_its_subject(),
    ];
    d.verbs.push(VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            WORK,
            Name::new("skseat.form.work"),
            Name::new("skseat.form.nothing"),
            STANDING_GRANT_WORK,
            Undo::Unstated,
            &[FX],
        )
    });
    d.verbs.push(write(
        JOB,
        Name::new("skseat.form.job"),
        Name::new("skseat.form.nothing"),
        &[FX],
    ));

    let clean = Arc::new(Mutex::new(Vec::new()));
    let seen = clean.clone();
    let build = scripted(ScriptedSeat::default(), pack_agent_dispatch::body());
    let mut vault = installed(with_seat(build, d, move |call, run| {
        let key = RowKey::by_id(ROW, run.id);
        let tag = run.child.unwrap().need;
        let mut out = ended(parked("next"));
        match tag.as_str() {
            "put" => out.batch = Batch::new().put(Draft::of(key, ROW, call.cx.place, &42u32)),
            "work" => out = out.enqueuing(WORK, b"smuggled-work", b"payload".to_vec()),
            "disarm" => out.arms.push(ArmMove::Disarm {
                job: JOB,
                about: key,
            }),
            "clean" => {
                seen.lock().unwrap().push((run.landed, run.left));
                if run.landed > 0 {
                    out = ended(SeatEnd::Ended);
                }
            }
            _ => panic!("unexpected request {tag}"),
        }
        Ok(out)
    }));
    empty_cut(&mut vault, SEAT, ["put", "work", "disarm", "clean"]);
    vault.tick_reports(14);
    let rows = vault.stored_rows();
    assert!(!rows.iter().any(|(key, _)| key.table == ROW));
    let effects = Receipts::read(&rows);
    assert!(effects.get(&WORK).is_empty());
    assert_eq!(
        *clean.lock().unwrap(),
        [(0, None), (1, Some(b"next".to_vec()))]
    );
    effects.expect(None, Name::new("skseat.run"), 2, &[(NOT_KEPT, 3)]);
}

#[test]
fn native_loop_child_still_blocks_private_writes_escalated_verbs_and_post_forward_puts() {
    const SEAT: Name = Name::new("grdseat");
    const PRIVATE: Name = Name::new("grdseat.private");
    const SOURCED: Name = Name::new("grdseat.sourced");
    use pack_model_routing::verbs::PROVIDER_PUT as ADMIN;
    let model = pack_model_routing::declaration();
    let steps = Steps::default();
    steps.next(ADMIN, |_| panic!("no provider writes through a slot"));
    let slot = Steered::new(pack_model_routing::body(), steps);
    let mut d = seat_declaration(SEAT, true, &[notes::CREATE, ADMIN, powers::READ]);
    let derived =
        KindDecl::new(SOURCED, SOURCED, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    d.kinds = vec![
        KindDecl::new(PRIVATE, PRIVATE, Shape::Table),
        derived.clone(),
    ];
    let build =
        scripted(ScriptedSeat::default(), pack_agent_dispatch::body()).with_pack(model, slot);
    let refused_calls = Arc::new(Mutex::new(Vec::new()));
    let blocked = refused_calls.clone();
    let mut vault = installed(with_seat(build, d, move |call, run| {
        let child = run.child.unwrap();
        let tag = child.need.as_str();
        let mut out = ended(SeatEnd::Ended);
        let note = || frame(encode(&note_create_args("Blocked", "empty cut")));
        match tag {
            "private" => {
                let key = RowKey::by_id(PRIVATE, run.id);
                out.batch = Batch::new().put(Draft::of(key, PRIVATE, home(), &99u32));
            }
            "note" | "admin" => {
                let (verb, args) = if tag == "note" {
                    (notes::CREATE, note())
                } else {
                    let provider = crate::wire::provider("wirefill", None);
                    (ADMIN, proofs_host::openings::plain(&provider).encode())
                };
                let got = call.core.call_verb(&verb, &args);
                let InnerCall::Refused(reason) = got else {
                    panic!("{verb}: {got:?}")
                };
                assert_eq!(reason.word.as_str(), "gate.run_narrowed");
                blocked.lock().unwrap().push(run.id);
            }
            "sourced" | "post_forward" | "outside" => {
                let writer = WriteContext {
                    writer: call.core.memory().writer().unwrap(),
                    at: call.cx.at,
                };
                let place = if tag == "outside" {
                    elsewhere()
                } else {
                    home()
                };
                let draft = Draft::of(RowKey::by_id(SOURCED, run.id), SOURCED, place, &run.id);
                out.batch = call.core.memory().put_table_row(
                    call.view,
                    &derived,
                    &writer,
                    draft,
                    &[child.prompt],
                )?;
                if tag == "post_forward" {
                    let _ = call.core.forward(
                        &notes::CREATE,
                        &note(),
                        &core_pack_api::Narrowing::default(),
                    );
                }
            }
            _ => panic!("unknown request {tag}"),
        }
        Ok(out)
    }));
    let [allowed, _, _, note, admin, _] = empty_cut(
        &mut vault,
        SEAT,
        [
            "sourced",
            "private",
            "post_forward",
            "note",
            "admin",
            "outside",
        ],
    );
    vault.tick_reports(18);
    let rows = vault.stored_rows();
    let sourced: Vec<_> = rows
        .iter()
        .filter(|(key, _)| key.table == SOURCED)
        .map(|(key, _)| key)
        .collect();
    assert_eq!(sourced, [&RowKey::by_id(SOURCED, allowed)]);
    assert!(
        !rows.iter().any(
            |(key, _)| key.table == PRIVATE || key.table == pack_model_routing::kinds::PROVIDER
        )
    );
    let refused = refused_calls.lock().unwrap();
    assert!(refused.contains(&note) && refused.contains(&admin));
    assert_eq!(stored_note_titles(&mut vault), ["Brief"]);
    Receipts::read(&rows).expect(
        None,
        Name::new("grdseat.run"),
        3,
        &[(NOT_KEPT, 2), ("gate.run_narrowed", 1)],
    );
}

#[path = "native_child.rs"]
mod native_child;
