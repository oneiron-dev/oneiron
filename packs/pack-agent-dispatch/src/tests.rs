//! Unit tests for `pack-agent-dispatch`: declaration validity, form walking, body pin agreement,
//! wire form compatibility, and child id determinism.

use crate::forms::*;
use crate::{PACK, body, declaration, forms, ports, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Callers, CompiledBody, FormNames, PlaceFrom};

#[test]
fn declaration_validates_and_matches_body_pin() {
    let decl = declaration();
    assert_eq!(decl.name, PACK);
    assert!(core_pack::validate(&decl).is_ok());
    assert_eq!(decl.pin(), body().pin());

    let spawn = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::SPAWN)
        .expect("dispatch.spawn declared");
    assert!(spawn.is_write());
    assert_eq!(spawn.place, PlaceFrom::Call);
    assert_eq!(spawn.callers, Callers::HoldersOfPower);

    let step = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::STEP)
        .expect("dispatch.step declared");
    assert!(step.is_write());
    assert_eq!(step.callers, Callers::CoreOnly);

    let seat_port = decl
        .ports_offered
        .iter()
        .find(|p| p.name == ports::SEAT)
        .expect("dispatch.seat offered");
    assert!(seat_port.operation(&ports::SEAT_DESCRIBE).is_some());
    assert!(seat_port.operation(&ports::SEAT_RUN).is_some());
    assert!(seat_port.operation(&ports::SEAT_NOTE).is_some());

    // Native advances meet the dispatcher's exact onward powers as well as the agent's Grant.
    let expected_powers: std::collections::BTreeSet<Name> = [
        verbs::STEP,
        verbs::CURSOR_MOVE,
        verbs::NOTIFY,
        crate::outside::AGENTDEF_GET,
        crate::outside::AGENTDEF_SEAT_OF,
        crate::outside::TASKS_GET,
        crate::outside::MODEL_GENERATE_UNKEPT,
        crate::outside::MODEL_BIND,
        crate::outside::MODEL_ATTEMPT_FREE_UNKEPT,
        crate::outside::BOARD_FRAME_PEEK,
        crate::outside::RECALL_ASK,
        crate::outside::CODEMODE_VIEW,
        crate::outside::CODEMODE_EXECUTE,
        crate::outside::CODEMODE_RESUME,
        crate::outside::NOTES_CREATE,
        crate::outside::NOTES_LIST,
        crate::outside::TALK_TURN_POST,
        crate::outside::TALK_READ_ROOM,
        crate::outside::TALK_READ_TURN,
        crate::outside::TALK_READ_SPAN,
        core_pack_api::decls::grant::powers::READ,
    ]
    .into_iter()
    .collect();
    assert_eq!(decl.grant_asked.powers, expected_powers);
    assert!(
        !decl
            .grant_asked
            .powers
            .contains(&core_pack_api::decls::grant::powers::WORK)
    );
}

#[test]
fn every_form_the_declaration_names_is_walked_once() {
    let mut walked = FormNames::default();
    forms(&mut walked);
    let against = walked.against(&declaration());
    assert!(against.is_ok(), "{against:?}");
}

#[test]
fn cursor_state_machine_enforces_single_use_fence_due_and_unknown() {
    use crate::body::advance::{
        PrepareParams, prepare_cursor, settle_cursor_ended, settle_cursor_failed,
        settle_cursor_unknown,
    };
    use core_pack_api::rows::scope::Moment;

    let p = Purpose::new("dispatch.tests.sm");
    let agent = Id::of(p, &[b"agent"]);
    let place = Place::whole_world(Id::of(p, &[b"world"]));
    let task = Id::of(p, &[b"task"]);
    let fact = Id::of(p, &[b"fact"]);
    let attempt = Id::of(p, &[b"attempt"]);
    let cause = Cause {
        kind: crate::outside::TASKS_FACT,
        row: RowKey::new(
            crate::outside::TASKS_FACT,
            [
                task.to_stored().as_slice(),
                b"/",
                fact.to_stored().as_slice(),
            ]
            .concat(),
        ),
    };
    let wake = crate::wake_id(&agent, &cause);
    let run = crate::holder_run_id(&agent, &place, &attempt);
    let act1 = Id::of(p, &[b"act1"]);
    let act2 = Id::of(p, &[b"act2"]);
    let act3 = Id::of(p, &[b"act3"]);

    let params = |expected: u64, owner_act: Id| PrepareParams {
        run,
        agent,
        place,
        wake,
        cause: cause.clone(),
        task,
        attempt,
        expected,
        owner_act,
        seat: None,
    };

    // First visit must expect 0.
    assert_eq!(
        prepare_cursor(None, &params(1, act1), Moment(100))
            .unwrap_err()
            .word,
        crate::words::EXPECTED_MISMATCH
    );
    let reserved0 = prepare_cursor(None, &params(0, act1), Moment(100)).expect("reserves try 0");
    assert_eq!(reserved0.generation, 1);
    assert_eq!(reserved0.landed, 0);
    assert_eq!(reserved0.sequence_fence, 1);

    // Concurrent or replayed caller while reserved is refused.
    assert_eq!(
        prepare_cursor(Some(&reserved0), &params(0, act2), Moment(100))
            .unwrap_err()
            .word,
        crate::words::RUN_BUSY
    );

    // Wrong generation or wrong owner_act cannot settle.
    assert_eq!(
        settle_cursor_ended(&reserved0, 99, act1, SeatEnd::Ended, Moment(100))
            .unwrap_err()
            .word,
        crate::words::RUN_BUSY
    );
    assert_eq!(
        settle_cursor_ended(&reserved0, 1, act2, SeatEnd::Ended, Moment(100))
            .unwrap_err()
            .word,
        crate::words::RUN_BUSY
    );

    // Park with wait 250ms advances landed to 1 and fence stays at 1.
    let idle1 = settle_cursor_ended(
        &reserved0,
        1,
        act1,
        SeatEnd::Parked {
            after_ms: 250,
            left: vec![7],
        },
        Moment(100),
    )
    .expect("settles park");
    assert_eq!(idle1.generation, 2);
    assert_eq!(idle1.landed, 1);
    assert_eq!(idle1.sequence_fence, 1);

    // Replay of expected 0 is refused; before due moment (350) is refused.
    assert_eq!(
        prepare_cursor(Some(&idle1), &params(0, act2), Moment(400))
            .unwrap_err()
            .word,
        crate::words::EXPECTED_MISMATCH
    );
    assert_eq!(
        prepare_cursor(Some(&idle1), &params(1, act2), Moment(349))
            .unwrap_err()
            .word,
        crate::words::NOT_DUE
    );

    // At due moment 350, expected 1 reserves and bumps sequence_fence to 2.
    let reserved1 =
        prepare_cursor(Some(&idle1), &params(1, act2), Moment(350)).expect("reserves try 1");
    assert_eq!(reserved1.generation, 3);
    assert_eq!(reserved1.landed, 1);
    assert_eq!(reserved1.sequence_fence, 2);

    // Unknown outcome permanently blocks auto-resend.
    let unknown = settle_cursor_unknown(&reserved1, 3, act2).expect("settles unknown");
    assert_eq!(unknown.phase, RunPhase::Unknown);
    assert_eq!(
        prepare_cursor(Some(&unknown), &params(1, act3), Moment(1000))
            .unwrap_err()
            .word,
        crate::words::OUTCOME_UNKNOWN
    );

    // Failed outcome permanently ends the run.
    let failed =
        settle_cursor_failed(&reserved1, 3, act2, crate::words::SEAT_GAVE_BACK).expect("failed");
    assert_eq!(
        prepare_cursor(Some(&failed), &params(1, act3), Moment(1000))
            .unwrap_err()
            .word,
        crate::words::RUN_ENDED
    );
}

/// A standing vault holds this pack as it was before the wake stood in the presets of the roles that may accept a task.
/// Opened by the program that links this declaration, the update waits for the Owner's yes and asks him for nothing but
/// the wake of those three roles, and no wake is taken before it. His yes has two effects: the holders of those roles
/// may ask a wake, and a held wake is asked of them before him. With it the resident, a member with no power by name,
/// asks for the wake of the task it accepted.
#[test]
fn a_standing_vaults_update_asks_the_owners_yes_for_the_wake_power() {
    use core_pack_api::decls::grant::roles;
    use pack_tasks::forms::{CreateArgs, Created, TaskRef};
    use proofs_host::{Build, Vault, done, refused};

    let now = Build::default()
        .with_pack(declaration(), body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    let before = now.linked_before(|pack| {
        if pack.name == PACK {
            pack.version = core_pack_api::Version::new(0, 0, 1);
            for preset in &mut pack.words.role_presets {
                preset.powers.retain(|power| *power != verbs::WAKE);
            }
        }
    });
    let mut vault = Vault::open(before.clone());
    for pack in &before.compiled {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    let desk = Place::whole_world(Id::of(Purpose::new("dispatch.tests.update"), &[b"desk"]));
    let resident = vault.let_in_agent("resident", Some(desk));
    vault.name_agent(resident.person);
    let given = CreateArgs {
        assignee: Some(resident.person.0),
        ..CreateArgs::line("mend the lock")
    };
    let made: Created = vault.done_by(Some(resident.key), pack_tasks::verbs::CREATE, &given, desk);
    let accept = TaskRef { task: made.task };
    let taken = vault.call_as(&resident.key, pack_tasks::verbs::ACCEPT, &accept, desk);
    let changed = done(taken, &pack_tasks::verbs::ACCEPT).1.changed;
    let fact = changed.into_iter().find(|key| key.table == pack_tasks::kinds::FACT);
    let wake = WakeArgs {
        agent: resident.person.0,
        cause: Cause {
            kind: pack_tasks::kinds::FACT,
            row: fact.expect("the fact the accept wrote"),
        },
        line: None,
        class: None,
        job: None,
        from: None,
    };
    let asks = |vault: &mut Vault| vault.call_as(&resident.key, verbs::WAKE, &wake, desk);
    assert_eq!(refused(asks(&mut vault)).word, core_grant::words::MISSING_POWER);

    vault.build = now;
    vault.reopen();
    let changed = vault.host().gate().changed_packs();
    let [update] = &changed[..] else {
        panic!("the update of dispatch alone waits: {changed:?}")
    };
    let presets = [roles::ADMIN, roles::MEMBER, roles::DELEGATE].map(|role| (role, verbs::WAKE));
    let asked = core_pack::Widening {
        presets: presets.into(),
        ..core_pack::Widening::default()
    };
    assert_eq!((&update.pack, &update.asks), (&PACK, &asked));
    assert_eq!(refused(asks(&mut vault)).word, core_gate::words::NOT_AVAILABLE_HERE);
    vault.accept_upgrade(&declaration());
    done(asks(&mut vault), &verbs::WAKE);
}

proptest::proptest! {
    /// Row the-inbox-page-reads-one-agents-wakes-by-an-index: where the Store keeps the index of
    /// the wakes by agent, the reader's inbox is read by it, and each page is the page the scan of
    /// every row of `dispatch.cursor` gave before, from the first until none waits, at any size:
    /// the same wakes in the same order (the oldest first, those of one moment by their ids) and
    /// the same cursor, or the same refusal. The rows are wakes of the reader and of two others, at
    /// the place of the call, inside it and elsewhere, recorded by two machines at moments they
    /// share, beside a run's cursor and at times a row in a stored form this build does not read,
    /// or a wake of a class there is none of.
    #[test]
    fn the_inbox_page_is_the_same_page_as_before_for_the_same_rows(
        wakes in proptest::collection::vec(
            (0..3_usize, 0..2_usize, 0..4_u64, 0..3_usize, proptest::option::of(0..4_u8)),
            0..24,
        ),
        unreadable in proptest::collection::vec(
            (proptest::bool::ANY, proptest::bool::ANY, 0..3_usize),
            0..2,
        ),
        size in 1..5_u32,
    ) {
        use crate::body::wake::{WAKES_BY_AGENT, run_key, wake_key};
        use core_pack_api::SettingsInForce;
        use core_pack_api::rows::scope::{Axis, Moment};
        use core_pack_api::rows::store::{Draft, Row, Stamp, View};
        use proofs_host::models::{BodyAlone, Keeping, Rows, call_of_a_person, encode, id};

        let reader = id("person");
        let agents = [reader, id("another agent"), id("a third agent")];
        let machines = [id("machine"), id("another machine")];
        let here = Place::whole_world(id("world"));
        let room = Place {
            relationship: Axis::One(id("room")),
            ..here
        };
        let places = [here, room, Place::whole_world(id("another world"))];
        let cause = |n: usize| Cause {
            kind: crate::outside::TASKS_FACT,
            row: RowKey::new(crate::outside::TASKS_FACT, n.to_be_bytes()),
        };
        let stamp = |machine: usize, at: u64| Stamp {
            who: id("writer"),
            when: Moment(at),
            basis: id("basis"),
            machine: machines[machine],
        };
        let record = |n: usize, agent: Id, at: u64, place: Place, class: Option<u8>| WakeRecord {
            wake: crate::wake_id(&agent, &cause(n)),
            agent,
            cause: cause(n),
            line: None,
            class,
            job: None,
            from: None,
            woken_by: agent,
            woken_at: Moment(at),
            place,
        };
        let laid = |key: RowKey, place: Place, stamp: Stamp, value: &CursorRow| {
            let draft = Draft::in_form(key, crate::kinds::CURSOR, place, value);
            draft.expect("a row of dispatch.cursor").stamped(&stamp)
        };
        let mut rows = Rows::default();
        for (n, &(agent, machine, at, place, class)) in wakes.iter().enumerate() {
            let wake = record(n, agents[agent], at, places[place], class);
            let key = wake_key(wake.wake);
            let (key, row) = laid(key, places[place], stamp(machine, at), &CursorRow::Wake(wake));
            rows.0.insert(key, row);
        }
        let run = RunCursor {
            run: id("run"),
            agent: reader,
            place: here,
            wake: crate::wake_id(&reader, &cause(0)),
            cause: cause(0),
            task: id("task"),
            attempt: id("attempt"),
            generation: 1,
            landed: 0,
            sequence_fence: 1,
            phase: RunPhase::Unknown,
        };
        let (key, row) = laid(run_key(run.run), here, stamp(0, 0), &CursorRow::Run(run));
        rows.0.insert(key, row);
        for (n, (later_form, at_a_wake, place)) in unreadable.into_iter().enumerate() {
            let wake = record(wakes.len() + n, reader, 1, places[place], Some(9));
            let key = if at_a_wake { wake_key(wake.wake) } else { run_key(wake.wake) };
            let (key, row) = if later_form {
                // Its first byte names a later version of the stored form.
                (key, Row::new(crate::kinds::CURSOR, places[place], stamp(0, 1), vec![2]))
            } else {
                laid(key, places[place], stamp(0, 1), &CursorRow::Wake(wake))
            };
            rows.0.insert(key, row);
        }

        let dispatch = body();
        let cx = call_of_a_person(here, 10, SettingsInForce::default());
        let core = BodyAlone::new(&dispatch, cx.clone(), Rows::default(), Vec::new());
        let by_index = Keeping {
            rows: rows.clone(),
            index: WAKES_BY_AGENT,
        };
        let page = |view: &dyn View, cursor: &[InboxMark]| {
            let args = InboxArgs {
                agent: reader,
                cursor: cursor.to_vec(),
                size: Some(size),
            };
            let input = proofs_host::frame(encode(&args));
            dispatch.call(&verbs::INBOX, &cx, view, &input, &core)
        };
        let mut cursor = Vec::new();
        for _ in 0..=wakes.len() {
            let read = page(&by_index, &cursor);
            proptest::prop_assert_eq!(&read, &page(&rows, &cursor));
            let Ok(read) = read else { break };
            let shown: InboxShown = proofs_host::decode(&read.output);
            if shown.wakes.is_empty() {
                break;
            }
            cursor = shown.cursor;
        }
    }
}

/// A vault that a program before the index of the wakes by agent kept its wakes in (row
/// the-inbox-page-reads-one-agents-wakes-by-an-index). Opened by the program of today, its Store
/// files them as it opens, and the resident's page is the page that program gave: the oldest first,
/// and without the wake whose task the resident may not read. Opened by that program again, the
/// folder gives the same page.
#[test]
fn wakes_kept_before_the_index_are_still_shown() {
    use crate::body::wake::WAKES_BY_AGENT;
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::View;
    use pack_tasks::forms::{CreateArgs, Created, TaskRef};
    use proofs_host::{Build, Vault, decode, done};

    let now = Build::default()
        .with_pack(declaration(), body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    let before = now.keeping_no_index();
    let mut vault = Vault::open(before.clone());
    for pack in &before.compiled {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    let purpose = Purpose::new("dispatch.tests.kept_before");
    let desk = Place::whole_world(Id::of(purpose, &[b"desk"]));
    let elsewhere = Place::whole_world(Id::of(purpose, &[b"elsewhere"]));
    let resident = vault.let_in_agent("resident", Some(desk));
    vault.name_agent(resident.person);
    let wake = |cause: Cause| WakeArgs {
        agent: resident.person.0,
        cause,
        line: None,
        class: None,
        job: None,
        from: None,
    };
    for line in ["mend the lock", "trim the lamp"] {
        let given = CreateArgs {
            assignee: Some(resident.person.0),
            ..CreateArgs::line(line)
        };
        let made: Created =
            vault.done_by(Some(resident.key), pack_tasks::verbs::CREATE, &given, desk);
        let accept = TaskRef { task: made.task };
        let taken = vault.call_as(&resident.key, pack_tasks::verbs::ACCEPT, &accept, desk);
        let changed = done(taken, &pack_tasks::verbs::ACCEPT).1.changed;
        let fact = changed
            .into_iter()
            .find(|key| key.table == pack_tasks::kinds::FACT);
        let row = fact.expect("the fact the accept wrote");
        let asked = wake(Cause {
            kind: pack_tasks::kinds::FACT,
            row,
        });
        done(
            vault.call_as(&resident.key, verbs::WAKE, &asked, desk),
            &verbs::WAKE,
        );
    }
    // The Owner wakes the resident for a task kept where the resident does not reach.
    let line = CreateArgs::line("count the keys");
    let unseen: Created = vault.done_by(None, pack_tasks::verbs::CREATE, &line, elsewhere);
    let asked = wake(Cause {
        kind: pack_tasks::kinds::TASK,
        row: RowKey::by_id(TABLE_ENTITY, unseen.task),
    });
    done(vault.owner_answer(verbs::WAKE, &asked, desk), &verbs::WAKE);

    let agent = resident.person.0;
    let page = |vault: &mut Vault| -> InboxShown {
        let args = InboxArgs {
            agent,
            cursor: Vec::new(),
            size: None,
        };
        let read = vault.call_as(&resident.key, verbs::INBOX, &args, desk);
        decode(&done(read, &verbs::INBOX).0)
    };
    let filed = |vault: &mut Vault| {
        let kept = vault.host().gate().store_snapshot();
        let rows = kept.indexed(&WAKES_BY_AGENT, &agent.to_stored());
        rows.map(|rows| rows.len())
    };
    let shown_before = page(&mut vault);
    assert_eq!(
        shown_before.wakes.len(),
        2,
        "the wakes of its two tasks: {shown_before:?}"
    );
    assert_eq!(
        filed(&mut vault),
        None,
        "a program before the index keeps none"
    );

    vault.build = now;
    vault.reopen();
    assert_eq!(
        filed(&mut vault),
        Some(3),
        "its Store files the three wakes as it opens"
    );
    assert_eq!(page(&mut vault), shown_before);

    vault.build = before;
    vault.reopen();
    assert_eq!(
        page(&mut vault),
        shown_before,
        "the program before reads the folder as it was"
    );
}

/// Row the-inbox-gives-the-wakes-oldest-first-again-after-landings: the page gives the oldest wake
/// first, and those of one moment by their ids. Of the three wakes here the one of the later moment
/// is written first and has the least id, and of the two of one moment the one with the greater id
/// is written first: so the page's order is neither the order they were written in nor the order of
/// their keys, in which the index gives them. It is one order by the index that the Store keeps as
/// they are written, by the scan of a program before the index, and by the index that the Store
/// makes when the program of today opens what either of them kept.
#[test]
fn wakes_of_one_moment_and_of_later_moments_come_oldest_first_then_by_id() {
    use crate::body::wake::WAKES_BY_AGENT;
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::View;
    use pack_tasks::forms::{CreateArgs, Created};
    use proofs_host::{Build, Vault, decode, done};

    const CAUSE: Name = Name::new("dispatch.tests.order");
    let desk = Place::whole_world(Id::of(Purpose::new("dispatch.tests.order"), &[b"desk"]));
    let now = Build::default()
        .with_pack(declaration(), body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    for (kept_by, filed) in [(now.clone(), Some(3)), (now.keeping_no_index(), None)] {
        let mut vault = Vault::open(kept_by.clone());
        for pack in &kept_by.compiled {
            vault.install(pack);
        }
        vault.never_ask_for_reversible_work();
        let resident = vault.let_in_agent("resident", Some(desk));
        vault.name_agent(resident.person);
        let agent = resident.person.0;
        let line = CreateArgs::line("what the wakes stand on");
        let made: Created =
            vault.done_by(Some(resident.key), pack_tasks::verbs::CREATE, &line, desk);

        let mut wakes = [0_u8, 1, 2].map(|n| {
            let cause = Cause {
                kind: CAUSE,
                row: RowKey::new(CAUSE, [n]),
            };
            (crate::wake_id(&agent, &cause), cause)
        });
        wakes.sort_by_key(|(id, _)| *id);
        let [least, lesser, greater] = wakes;
        let moment = vault.now() + 100;
        let later = moment + 100;
        for (at, (_, cause)) in [(later, &least), (moment, &greater), (moment, &lesser)] {
            // A call is made 10 ms after the clock is set.
            vault.machine.at(at - 10);
            let asked = WakeArgs {
                agent,
                cause: cause.clone(),
                line: None,
                class: None,
                job: None,
                from: Some(RowKey::by_id(TABLE_ENTITY, made.task)),
            };
            done(
                vault.call_as(&resident.key, verbs::WAKE, &asked, desk),
                &verbs::WAKE,
            );
        }
        vault.machine.at(later);

        // How many wakes the Store files for the resident, and its page: each wake's moment and id.
        let page = |vault: &mut Vault| {
            let kept = vault.host().gate().store_snapshot();
            let filed = kept.indexed(&WAKES_BY_AGENT, &agent.to_stored());
            let args = InboxArgs {
                agent,
                cursor: Vec::new(),
                size: None,
            };
            let read = vault.call_as(&resident.key, verbs::INBOX, &args, desk);
            let shown: InboxShown = decode(&done(read, &verbs::INBOX).0);
            let shown = shown.wakes.iter().map(|wake| (wake.at.0, wake.wake));
            (filed.map(|rows| rows.len()), shown.collect::<Vec<_>>())
        };
        let oldest_first = vec![(moment, lesser.0), (moment, greater.0), (later, least.0)];
        assert_eq!(page(&mut vault), (filed, oldest_first.clone()));
        vault.build = now.clone();
        vault.reopen();
        assert_eq!(page(&mut vault), (Some(3), oldest_first));
    }
}

#[test]
fn dispatch_inbox_projects_wake_record_job_id() {
    use proofs_host::models::{encode, id};
    use proofs_host::{Build, Vault, decode};

    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    let desk = Place::whole_world(id("desk"));
    let agent = vault.owner_person().0;
    let mut wake = |text: &str, job| {
        let row = vault.keep_record(text, desk);
        let args = WakeArgs {
            agent,
            cause: Cause {
                kind: row.table.clone(),
                row,
            },
            line: None,
            class: None,
            job,
            from: None,
        };
        let woken: Woken = vault.owner(verbs::WAKE, &args, desk);
        woken.wake
    };
    let with_job = wake("mend the lock", Some(3u8));
    let without_job = wake("trim the lamp", None);
    let args = InboxArgs {
        agent,
        cursor: Vec::new(),
        size: None,
    };
    let page: InboxShown = vault.owner(verbs::INBOX, &args, desk);
    let [first, second] = page.wakes.as_slice() else {
        panic!("expected both wakes: {page:?}");
    };
    assert_eq!((first.wake, first.job), (with_job, Some(3u8)));
    assert_eq!((second.wake, second.job), (without_job, None));
    let text = serde_json::to_value(&page).unwrap();
    assert_eq!(text["wakes"][0]["job"], 3);
    assert!(text["wakes"][1].get("job").is_none());

    // The old six fields, both alone and before a page's cursor.
    let legacy = (
        second.wake,
        &second.cause,
        second.class,
        &second.from,
        second.at,
        second.place,
    );
    let old: WakeShown = decode(&encode(&legacy));
    assert_eq!(&old, second);
    let old_page: InboxShown = decode(&encode(&(vec![legacy], &page.cursor)));
    assert_eq!(old_page.wakes, [old]);
    assert_eq!(old_page.cursor, page.cursor);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.13.0 a7145c74c5d78441d915e9b8443726ccd0f050047f9953a0fafb83a13ce600b1",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod hold_defect_unit_tests {

    use crate::body::wake::{TaskFact, TaskFactRow, run_key, wake_key};
    use crate::forms::*;
    use crate::{body, holder_run_id, kinds, outside, verbs, wake_id, words};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::memory::{
        Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, TABLE_ENTITY, WriteContext,
        Writer, WriterClass,
    };
    use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{
        Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, Stamp, View, Want,
    };
    use core_pack_api::{
        ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, HeldAct,
        InnerCall, PortAnswer, PortCall, SettingsInForce,
    };
    use forms_agentdef::SeatOf;
    use forms_tasks::{Role, TaskSeen, TaskState};
    use proofs_host::models::{Rows as UnitView, encode, id};
    use serde::Serialize;
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, VecDeque};

    struct UnitMemory {
        writer: Id,
    }

    impl MemoryCalls for UnitMemory {
        fn put_record(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            _: NewRecord,
        ) -> Result<(RecordId, Batch), Refusal> {
            unreachable!("not used in dispatch unit test")
        }

        fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
            unreachable!("not used in dispatch unit test")
        }

        fn put_table_row(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            draft: Draft,
            _: &[RowKey],
        ) -> Result<Batch, Refusal> {
            Ok(Batch::new().put(draft))
        }

        fn writer(&self) -> Option<Writer> {
            Some(Writer {
                id: self.writer,
                class: WriterClass::Outside,
            })
        }

        fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
            view.get(key)
        }

        fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
            Vec::new()
        }

        fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
            Vec::new()
        }
    }

    struct UnitCore {
        memory: UnitMemory,
        prepare_at: Option<(ActContext, UnitView)>,
        preparing: Cell<bool>,
        prepared: RefCell<Batch>,
        reads: BTreeMap<Name, Vec<u8>>,
        seat_reads: Cell<usize>,
        cursor_moves: RefCell<VecDeque<InnerCall>>,
        recorded_moves: RefCell<Vec<CursorMove>>,
        port_answers: RefCell<VecDeque<PortAnswer>>,
        port_calls: RefCell<usize>,
        runs: RefCell<Vec<Name>>,
        probes: RefCell<Vec<Name>>,
        prior_fills: RefCell<BTreeMap<Name, PortAnswer>>,
    }

    impl UnitCore {
        fn new(agent: Id, seen: TaskSeen) -> Self {
            Self {
                memory: UnitMemory { writer: agent },
                prepare_at: None,
                preparing: Cell::new(false),
                prepared: RefCell::default(),
                reads: BTreeMap::from([(outside::TASKS_GET, encode(&seen))]),
                seat_reads: Cell::new(0),
                cursor_moves: RefCell::new(VecDeque::new()),
                recorded_moves: RefCell::new(Vec::new()),
                port_answers: RefCell::new(VecDeque::new()),
                port_calls: RefCell::new(0),
                runs: RefCell::default(),
                probes: RefCell::default(),
                prior_fills: RefCell::default(),
            }
        }

        fn bind(&mut self, seat: Name, on: bool, retired: bool) {
            let binding = SeatOf {
                definition: id("definition"),
                version: 1,
                on,
                retired,
                seat,
            };
            self.reads
                .insert(outside::AGENTDEF_SEAT_OF, encode(&binding));
        }

        fn push_cursor_move(&self, call: InnerCall) {
            self.cursor_moves.borrow_mut().push_back(call);
        }

        fn push_port_answer(&self, answer: PortAnswer) {
            self.port_answers.borrow_mut().push_back(answer);
        }

        fn set_prior_fill(&self, fill: Option<PortAnswer>) {
            let mut fills = self.prior_fills.borrow_mut();
            if let Some(fill) = fill {
                fills.insert(outside::LOOP_PACK, fill);
            } else {
                fills.remove(&outside::LOOP_PACK);
            }
        }
    }

    impl CoreCalls for UnitCore {
        fn calling_pack(&self) -> Option<Name> {
            self.preparing.get().then_some(crate::PACK)
        }

        fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
            if verb == &outside::AGENTDEF_SEAT_OF {
                self.seat_reads.set(self.seat_reads.get() + 1);
            }
            if let Some(bytes) = self.reads.get(verb) {
                return InnerCall::Done(bytes.clone());
            }
            if verb == &outside::AGENTDEF_SEAT_OF {
                return InnerCall::Refused(Refusal::new(
                    outside::AGENTDEF_NO_SUCH_AGENT,
                    "no bound seat",
                ));
            }
            if verb == &verbs::CURSOR_MOVE {
                let frame: ActInput = postcard::from_bytes(input).expect("ActInput decodes");
                let mov: CursorMove =
                    postcard::from_bytes(&frame.args).expect("CursorMove decodes");
                self.recorded_moves.borrow_mut().push(mov);
                if let Some((cx, view)) = &self.prepare_at {
                    self.preparing.set(true);
                    let answer = body().call(verb, cx, view, input, self).unwrap();
                    self.preparing.set(false);
                    self.prepared.replace(answer.batch);
                    return InnerCall::Done(answer.output);
                }
                return self
                    .cursor_moves
                    .borrow_mut()
                    .pop_front()
                    .expect("expected scripted dispatch.cursor.move answer");
            }
            panic!("unexpected call_verb: {verb}");
        }

        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            assert_eq!(call.operation, crate::ports::SEAT_RUN);
            self.runs.borrow_mut().push(call.filler.clone().unwrap());
            *self.port_calls.borrow_mut() = self.runs.borrow().len();
            self.port_answers
                .borrow_mut()
                .pop_front()
                .expect("expected scripted call_port answer")
        }

        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!("not used")
        }

        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!("not used")
        }

        fn memory(&self) -> &dyn MemoryCalls {
            &self.memory
        }

        fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
            assert_eq!(call.operation, crate::ports::SEAT_RUN);
            let seat = call.filler.as_ref().unwrap();
            self.probes.borrow_mut().push(seat.clone());
            self.prior_fills.borrow().get(seat).cloned()
        }
    }

    struct Fixture {
        agent: Id,
        task: Id,
        attempt: Id,
        place_q: Place,
        place_p: Place,
        cause: Cause,
        wake: Id,
        run_p: Id,
        act1: Id,
        act2: Id,
        stamp_agent: Stamp,
    }

    impl Fixture {
        fn new(tag: &str) -> Self {
            let p = Purpose::new("dispatch.tests.hold_defects");
            let agent = Id::of(p, &[tag.as_bytes(), b"agent"]);
            let task = Id::of(p, &[tag.as_bytes(), b"task"]);
            let fact = Id::of(p, &[tag.as_bytes(), b"fact"]);
            let attempt = Id::of(p, &[tag.as_bytes(), b"attempt"]);
            let place_q = Place::whole_world(Id::of(p, &[tag.as_bytes(), b"world"]));
            let place_p = Place {
                relationship: Axis::One(Id::of(p, &[tag.as_bytes(), b"room-p"])),
                ..place_q
            };
            let cause = Cause {
                kind: outside::TASKS_FACT,
                row: RowKey::new(
                    outside::TASKS_FACT,
                    [
                        task.to_stored().as_slice(),
                        b"/",
                        fact.to_stored().as_slice(),
                    ]
                    .concat(),
                ),
            };
            let wake = wake_id(&agent, &cause);
            let run_p = holder_run_id(&agent, &place_p, &attempt);
            let act1 = Id::of(p, &[tag.as_bytes(), b"act1"]);
            let act2 = Id::of(p, &[tag.as_bytes(), b"act2"]);
            let stamp_agent = Stamp {
                who: agent,
                when: Moment(100),
                basis: Id::of(p, &[tag.as_bytes(), b"basis"]),
                machine: Id::of(p, &[tag.as_bytes(), b"machine"]),
            };
            Self {
                agent,
                task,
                attempt,
                place_q,
                place_p,
                cause,
                wake,
                run_p,
                act1,
                act2,
                stamp_agent,
            }
        }

        fn cx(&self, place: Place, act: Id) -> ActContext {
            ActContext {
                actor: Holder::person(self.agent),
                for_whom: Holder::person(self.agent),
                place,
                settings: SettingsInForce::default(),
                at: Moment(200),
                act,
                scope: ScopeValue::nothing(self.agent, Moment(200)),
            }
        }

        fn live_seen(&self) -> TaskSeen {
            TaskSeen {
                task: self.task,
                line: "unit test task".to_owned(),
                role: Role::Task,
                state: TaskState::Taken,
                ready: true,
                parent: None,
                waits_on: Vec::new(),
                due: None,
                type_ref: None,
                owner: None,
                assignee: Some(self.agent),
                holder: Some(self.agent),
                attempt: Some(self.attempt),
                partner: None,
                open_to_take: false,
                watch: false,
                blocked_on: Vec::new(),
                fork: None,
                brief: None,
                result: None,
                ask: None,
                key: RowKey::by_id(TABLE_ENTITY, self.task),
                done_at: None,
            }
        }

        fn insert_in_form<T: Serialize>(
            &self,
            view: &mut UnitView,
            key: RowKey,
            kind: Name,
            place: Place,
            value: &T,
        ) {
            let draft = Draft::in_form(key, kind, place, value).expect("draft encodes");
            let (k, row) = draft.stamped(&self.stamp_agent);
            view.0.insert(k, row);
        }

        fn base_view(&self, wake_place: Place, fact_place: Place) -> UnitView {
            let mut view = UnitView::default();
            let fact = TaskFactRow {
                task: self.task,
                fact: TaskFact::Accepted {
                    by: self.agent,
                    attempt: self.attempt,
                    number: 1,
                    after: None,
                    machine: None,
                },
            };
            self.insert_in_form(
                &mut view,
                self.cause.row.clone(),
                outside::TASKS_FACT,
                fact_place,
                &fact,
            );
            view.0.insert(
                RowKey::by_id(TABLE_ENTITY, self.task),
                Row::new(
                    Name::new("tasks.task"),
                    fact_place,
                    self.stamp_agent,
                    vec![0],
                ),
            );
            let wake_row = CursorRow::Wake(WakeRecord {
                wake: self.wake,
                agent: self.agent,
                cause: self.cause.clone(),
                line: None,
                class: None,
                job: None,
                from: None,
                woken_by: self.agent,
                woken_at: Moment(100),
                place: wake_place,
            });
            self.insert_in_form(
                &mut view,
                wake_key(self.wake),
                kinds::CURSOR,
                wake_place,
                &wake_row,
            );
            view
        }

        fn insert_cursor(&self, view: &mut UnitView, cur: RunCursor) {
            let place = cur.place;
            let key = run_key(cur.run);
            self.insert_in_form(view, key, kinds::CURSOR, place, &CursorRow::Run(cur));
        }

        fn advance_input(&self, expected: u64) -> Vec<u8> {
            ActInput {
                args: postcard::to_allocvec(&Advance {
                    cause: self.cause.clone(),
                    expected,
                })
                .expect("Advance encodes"),
                ..ActInput::default()
            }
            .encode()
        }

        fn reserved_cursor(&self, owner_act: Id, left: Option<Vec<u8>>) -> RunCursor {
            RunCursor {
                run: self.run_p,
                agent: self.agent,
                place: self.place_p,
                wake: self.wake,
                cause: self.cause.clone(),
                task: self.task,
                attempt: self.attempt,
                generation: 1,
                landed: 0,
                sequence_fence: 1,
                phase: RunPhase::Reserved {
                    owner_act,
                    left,
                    undone: Vec::new(),
                    seat: None,
                },
            }
        }

        fn wakes(&self) -> [AdvanceWake; 2] {
            [
                AdvanceWake::Task {
                    cause: self.cause.clone(),
                },
                AdvanceWake::Room {
                    room: id("room"),
                    turn: id("turn"),
                },
            ]
        }

        // A single complete HEAD turn, with the same message in Talk and in storage.
        fn room_head(&self, view: &mut UnitView, core: &mut UnitCore, room: Id, turn: Id) {
            use crate::room::{conversation_of, message_row_key, turn_row_key};
            use core_pack_api::rows::conversation::{
                MessageBody, SessionId, TABLE_MESSAGE, TABLE_TURN, TurnBody, TurnId,
            };
            use core_pack_api::rows::form;
            use forms_talk::{
                End, Message, MessageKept, MessageSeen, RoomPage, Turn, TurnKept, TurnRead,
                TurnSeen,
            };

            let conversation = conversation_of(room);
            let message = id("message");
            let row = Turn {
                room,
                session: id("session"),
                author: self.agent,
                at: self.stamp_agent.when,
                follows: None,
                thread: None,
                answers: None,
                addressed_to: Vec::new(),
                once_for: None,
                regenerates: None,
                asks_again: None,
                started_session: None,
                end: End::Complete,
                mark: None,
            };
            let kept = TurnKept {
                room,
                answers: None,
                addressed_to: Vec::new(),
                once_for: None,
                regenerates: None,
                asks_again: None,
                started_session: None,
                end: row.end,
                mark: None,
                thread_participants: Vec::new(),
            };
            self.insert_in_form(
                view,
                turn_row_key(room, turn),
                TABLE_TURN,
                self.place_p,
                &TurnBody {
                    conversation,
                    session: SessionId(row.session),
                    author: row.author,
                    at: row.at,
                    follows: None,
                    thread: None,
                    text: String::new(),
                    level: 1,
                    kept: form::encode(&kept).unwrap(),
                },
            );
            let part = Message {
                turn,
                order: 0,
                parent: None,
                answers: None,
                quote: None,
                end: Some(row.end),
            };
            let text = String::from("advance");
            let kept = MessageKept {
                parent: None,
                answers: None,
                quote: None,
                end: part.end,
                host_ended: false,
            };
            self.insert_in_form(
                view,
                message_row_key(room, turn, message),
                TABLE_MESSAGE,
                self.place_p,
                &MessageBody {
                    conversation,
                    turn: TurnId(turn),
                    order: 0,
                    text: text.clone(),
                    level: 1,
                    kept: form::encode(&kept).unwrap(),
                },
            );
            let seen = TurnSeen {
                turn,
                row,
                messages: vec![MessageSeen {
                    message,
                    row: part,
                    text: Some(text),
                    reactions: Vec::new(),
                }],
                end: End::Complete,
                answered: None,
                reactions: Vec::new(),
            };
            let page = RoomPage {
                turns: Vec::new(),
                next_after: None,
                head: Some(turn),
                read_on: None,
                turn_headers: Vec::new(),
            };
            let read = TurnRead {
                turn: Some(seen),
                exchange: None,
            };
            core.reads.insert(outside::TALK_READ_ROOM, encode(&page));
            core.reads.insert(outside::TALK_READ_TURN, encode(&read));
        }

        fn advance(
            &self,
            core: &UnitCore,
            view: &UnitView,
            wake: &AdvanceWake,
            act: Id,
            expected: u64,
        ) -> Result<core_pack_api::Answer, Refusal> {
            let request = AdvanceRequest {
                wake: wake.clone(),
                expected,
            };
            let input = ActInput {
                args: encode(&request),
                ..ActInput::default()
            };
            body().call(
                &verbs::ADVANCE,
                &self.cx(self.place_p, act),
                view,
                &input.encode(),
                core,
            )
        }

        fn commit_cursor(&self, view: &mut UnitView, batch: Batch) -> RunPhase {
            let [Want::Put(draft)] = batch.wants.as_slice() else {
                panic!("expected a cursor write");
            };
            let (key, row) = draft.clone().stamped(&self.stamp_agent);
            let cursor = row.read_in_form::<CursorRow>().unwrap();
            view.0.insert(key, row);
            match cursor {
                CursorRow::Run(cur) => cur.phase,
                CursorRow::RoomRun(cur) => cur.phase,
                CursorRow::Wake(_) => panic!("expected a run"),
            }
        }

        fn held_on_a(&self, wake: &AdvanceWake) -> (UnitCore, UnitView) {
            let mut core = UnitCore::new(self.agent, self.live_seen());
            let mut view = self.base_view(self.place_p, self.place_p);
            if let AdvanceWake::Room { room, turn } = wake {
                self.room_head(&mut view, &mut core, *room, *turn);
            }
            core.bind(SEAT_A, true, false);
            // Let the inner move produce the actual reservation seen when the act resumes.
            core.prepare_at = Some((self.cx(self.place_p, self.act1), view.clone()));
            let held = HeldAct(id("held"));
            core.push_port_answer(PortAnswer::Held(held));
            let answer = self.advance(&core, &view, wake, self.act1, 0).unwrap();
            assert_eq!(answer.waits_on, Some(held));
            assert_eq!(*core.runs.borrow(), [SEAT_A]);

            core.prepare_at = None;
            let phase = self.commit_cursor(&mut view, core.prepared.take());
            assert!(matches!(phase, RunPhase::Reserved { seat: Some(s), .. } if s == SEAT_A));
            (core, view)
        }

        fn settle_a(
            &self,
            core: &UnitCore,
            view: &mut UnitView,
            wake: &AdvanceWake,
            end: SeatEnd,
        ) -> RunPhase {
            let ended = SeatEnded {
                end,
                undone: Vec::new(),
                streams: Vec::new(),
            };
            core.prior_fills
                .borrow_mut()
                .insert(SEAT_A, PortAnswer::Answered(encode(&ended)));
            let answer = self.advance(core, view, wake, self.act1, 0).unwrap();
            let advanced: Advanced = proofs_host::decode(&answer.output);
            assert_eq!(advanced.seat, ended);
            assert_eq!(advanced.landed, 1);
            assert_eq!(
                core.seat_reads.get(),
                1,
                "only the initial prepare resolves"
            );
            assert_eq!(*core.probes.borrow(), [SEAT_A]);
            assert_eq!(*core.runs.borrow(), [SEAT_A], "no second send");
            let phase = self.commit_cursor(view, answer.batch);

            // The same act may also return after settlement, before its answer was delivered.
            let replay = self.advance(core, view, wake, self.act1, 0).unwrap();
            assert_eq!(proofs_host::decode::<Advanced>(&replay.output).seat, ended);
            core.prior_fills.borrow_mut().clear();
            phase
        }
    }

    const SEAT_A: Name = Name::new("seat.a");
    const SEAT_B: Name = Name::new("seat.b");

    #[test]
    fn talk_edit_b15_room_wake_accepts_new_text_but_checks_the_posted_message() {
        use crate::room::{RoomProofOutcome, message_row_key, prove_room_wake, turn_row_key};
        use core_pack_api::rows::conversation::{MessageBody, TABLE_MESSAGE};
        use core_pack_api::rows::form;
        use forms_talk::{MessageKept, TurnRead};

        let f = Fixture::new("edited");
        let cx = f.cx(f.place_p, f.act1);
        let (room, turn) = (id("room"), id("turn"));
        let mut view = UnitView::default();
        let mut core = UnitCore::new(f.agent, f.live_seen());
        f.room_head(&mut view, &mut core, room, turn);
        let verb = outside::TALK_READ_TURN;
        let mut read: TurnRead = proofs_host::decode(&core.reads[&verb]);
        let part = &mut read.turn.as_mut().unwrap().messages[0];
        let key = message_row_key(room, turn, part.message);
        let posted: MessageBody = view.0[&key].read_in_form().unwrap();
        assert_ne!(posted.text, "edited");
        part.text = Some("edited".into());
        core.reads.insert(verb.clone(), encode(&read));
        let prove =
            |view: &UnitView, core: &UnitCore| prove_room_wake(&cx, view, core, room, turn, true);
        let RoomProofOutcome::Proved(wake) = prove(&view, &core).unwrap() else {
            panic!("an edited wake should not be held");
        };
        assert_eq!(wake.sources, [turn_row_key(room, turn), key.clone()]);

        // Keep Talk's chain valid: each mismatch must be caught against memory.message.
        let kept: MessageKept = form::decode(&posted.kept).unwrap();
        for (order, parent, end) in [
            (1, None, kept.end),
            (0, Some(turn), kept.end),
            (0, None, None),
        ] {
            let mut wrong = view.clone();
            let mut body = posted.clone();
            body.order = order;
            let meta = MessageKept {
                parent,
                end,
                ..kept.clone()
            };
            body.kept = form::encode(&meta).unwrap();
            f.insert_in_form(&mut wrong, key.clone(), TABLE_MESSAGE, f.place_p, &body);
            assert_eq!(
                prove(&wrong, &core).err().unwrap().word,
                words::AMBIGUOUS_FACT
            );
        }
        let mut wrong = view.clone();
        wrong.0.get_mut(&key).unwrap().place = f.place_q;
        assert_eq!(prove(&wrong, &core).err().unwrap().word, words::NOT_HOLDER);
        wrong.0.remove(&key);
        assert_eq!(prove(&wrong, &core).err().unwrap().word, words::NOT_HOLDER);

        for (text, word) in [
            (None, words::NOT_HOLDER),
            (Some("  "), words::STALE_ATTEMPT),
        ] {
            read.turn.as_mut().unwrap().messages[0].text = text.map(str::to_owned);
            core.reads.insert(verb.clone(), encode(&read));
            assert_eq!(prove(&view, &core).err().unwrap().word, word);
        }
    }

    #[test]
    fn reserved_advance_settles_when_definition_turned_off_or_retired() {
        let f = Fixture::new("disabled");
        for wake in f.wakes() {
            for (on, retired, word) in [
                (false, false, outside::AGENTDEF_OFF),
                (true, true, outside::AGENTDEF_RETIRED),
            ] {
                let (mut core, mut view) = f.held_on_a(&wake);
                core.bind(SEAT_A, on, retired);
                let end = SeatEnd::Parked {
                    after_ms: 0,
                    left: vec![7],
                };
                let phase = f.settle_a(&core, &mut view, &wake, end);
                assert!(matches!(phase, RunPhase::Idle { .. }));
                let next = f.advance(&core, &view, &wake, f.act2, 1).unwrap_err();
                assert_eq!(next.word, word);
                assert_eq!(*core.runs.borrow(), [SEAT_A]);
            }
        }
    }

    #[test]
    fn reserved_advance_reconciles_original_seat_after_rebind_no_double_send() {
        let f = Fixture::new("rebound");
        for wake in f.wakes() {
            let (mut core, mut view) = f.held_on_a(&wake);
            core.bind(SEAT_B, true, false);
            let phase = f.settle_a(&core, &mut view, &wake, SeatEnd::Ended);
            assert!(matches!(phase, RunPhase::Terminal { .. }));
            let next = f.advance(&core, &view, &wake, f.act2, 1).unwrap_err();
            assert_eq!(next.word, words::RUN_ENDED);
            assert_eq!(*core.runs.borrow(), [SEAT_A]);
        }
    }

    #[test]
    fn undecodable_answered_port_bytes_settle_reservation_as_unknown() {
        let f = Fixture::new("undecodable-seat");
        let dispatch = body();
        let mut trailing = body::encode(&SeatEnded {
            end: SeatEnd::Ended,
            undone: Vec::new(),
            streams: Vec::new(),
        });
        trailing.push(0);

        for resumed in [false, true] {
            let mut view = f.base_view(f.place_p, f.place_p);
            let core = UnitCore::new(f.agent, f.live_seen());
            if resumed {
                f.insert_cursor(&mut view, f.reserved_cursor(f.act1, None));
                core.set_prior_fill(Some(PortAnswer::Answered(Vec::new())));
            } else {
                core.push_cursor_move(InnerCall::Done(body::encode(&CursorMoved::Prepared {
                    generation: 1,
                    landed: 0,
                    left: None,
                })));
                core.push_port_answer(PortAnswer::Answered(trailing.clone()));
            }
            core.push_cursor_move(InnerCall::Done(body::encode(&CursorMoved::Settled {
                landed: 0,
            })));

            let err = dispatch
                .call(
                    &verbs::ADVANCE,
                    &f.cx(f.place_p, f.act1),
                    &view,
                    &f.advance_input(0),
                    &core,
                )
                .unwrap_err();
            assert_eq!(err.word, words::OUTCOME_UNKNOWN);
            assert_eq!(*core.port_calls.borrow(), usize::from(!resumed));
            assert_eq!(
                core.recorded_moves.borrow().last(),
                Some(&CursorMove::SettleUnknown {
                    run: f.run_p,
                    agent: f.agent,
                    expected_generation: 1,
                    owner_act: f.act1,
                    source: RowKey::by_id(TABLE_ENTITY, f.task),
                })
            );
        }
    }

    #[test]
    fn invalid_seat_ended_propagates_settle_unknown_hold_and_preserves_seat_unreadable() {
        let f = Fixture::new("settle-unknown-hold");
        let dispatch = body();
        let p = Purpose::new("dispatch.tests.held");
        let held_direct = HeldAct(Id::of(p, &[b"held-direct"]));
        let held_resume = HeldAct(Id::of(p, &[b"held-resume"]));

        let corrupt = vec![0xff, 0xff];

        // 1. Direct seat::run_seat path: SettleUnknown holding MUST return Answer::waiting_on(held).
        let view_fresh = f.base_view(f.place_p, f.place_p);
        let core_direct = UnitCore::new(f.agent, f.live_seen());
        core_direct.push_cursor_move(InnerCall::Done(
            postcard::to_allocvec(&CursorMoved::Prepared {
                generation: 1,
                landed: 0,
                left: None,
            })
            .expect("Prepared encodes"),
        ));
        core_direct.push_port_answer(PortAnswer::Answered(corrupt.clone()));
        core_direct.push_cursor_move(InnerCall::Held(held_direct));

        let ans_direct = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view_fresh,
                &f.advance_input(0),
                &core_direct,
            )
            .expect("held SettleUnknown on direct path must return Waiting answer");
        assert_eq!(ans_direct.waits_on, Some(held_direct));
        assert!(matches!(
            core_direct.recorded_moves.borrow().as_slice(),
            [
                CursorMove::Prepare { .. },
                CursorMove::SettleUnknown {
                    expected_generation: 1,
                    owner_act,
                    ..
                }
            ] if *owner_act == f.act1
        ));

        // 2. RunPhase::Reserved resume path: SettleUnknown holding MUST return Answer::waiting_on(held).
        let mut view_reserved = f.base_view(f.place_p, f.place_p);
        f.insert_cursor(&mut view_reserved, f.reserved_cursor(f.act1, None));
        let core_resume = UnitCore::new(f.agent, f.live_seen());
        core_resume.set_prior_fill(Some(PortAnswer::Answered(corrupt.clone())));
        core_resume.push_cursor_move(InnerCall::Held(held_resume));

        let ans_resume = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view_reserved,
                &f.advance_input(0),
                &core_resume,
            )
            .expect("held SettleUnknown on Reserved resume path must return Waiting answer");
        assert_eq!(ans_resume.waits_on, Some(held_resume));
        assert_eq!(*core_resume.port_calls.borrow(), 0);
        assert!(matches!(
            core_resume.recorded_moves.borrow().as_slice(),
            [CursorMove::SettleUnknown {
                expected_generation: 1,
                owner_act,
                ..
            }] if *owner_act == f.act1
        ));

        // 3. Once RunPhase::Unknown commits: resuming act with invalid prior SeatEnded gets
        //    SEAT_UNREADABLE; subsequent acts get OUTCOME_UNKNOWN.
        let mut view_unknown = f.base_view(f.place_p, f.place_p);
        let mut unknown_cur = f.reserved_cursor(f.act1, None);
        unknown_cur.generation = 2;
        unknown_cur.phase = RunPhase::Unknown;
        f.insert_cursor(&mut view_unknown, unknown_cur);

        let core_after = UnitCore::new(f.agent, f.live_seen());
        core_after.set_prior_fill(Some(PortAnswer::Answered(corrupt)));
        let err_owner = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act1),
                &view_unknown,
                &f.advance_input(0),
                &core_after,
            )
            .unwrap_err();
        assert_eq!(err_owner.word, words::SEAT_UNREADABLE);

        let core_next = UnitCore::new(f.agent, f.live_seen());
        let err_next = dispatch
            .call(
                &verbs::ADVANCE,
                &f.cx(f.place_p, f.act2),
                &view_unknown,
                &f.advance_input(0),
                &core_next,
            )
            .unwrap_err();
        assert_eq!(err_next.word, words::OUTCOME_UNKNOWN);
    }

    // Guards against a former holder advancing a run another holder now holds.
    #[test]
    fn only_the_tasks_current_holder_can_advance_its_run() {
        let f = Fixture::new("not-holder");
        let view = f.base_view(f.place_p, f.place_p);
        let other = Id::of(Purpose::new("dispatch.tests.hold_defects"), &[b"not-holder", b"other"]);
        let mut seen = f.live_seen();
        seen.holder = Some(other);
        let core = UnitCore::new(f.agent, seen);
        // The advance a former holder would take, if the holder check were gone: reserve, run the seat to its end, settle.
        core.push_cursor_move(InnerCall::Done(postcard::to_allocvec(&CursorMoved::Prepared { generation: 1, landed: 0, left: None }).expect("Prepared encodes")));
        core.push_port_answer(PortAnswer::Answered(postcard::to_allocvec(&SeatEnded { end: SeatEnd::Ended, undone: Vec::new(), streams: Vec::new() }).expect("SeatEnded encodes")));
        core.push_cursor_move(InnerCall::Done(postcard::to_allocvec(&CursorMoved::Settled { landed: 1 }).expect("Settled encodes")));

        let result = body().call(&verbs::ADVANCE, &f.cx(f.place_p, f.act1), &view, &f.advance_input(0), &core);
        let refused = result.expect_err("a caller whom tasks.get no longer shows as holder does not advance the run");
        assert_eq!(refused.word, words::NOT_HOLDER, "only the current holder advances: {refused:?}");
        assert!(core.recorded_moves.borrow().is_empty(), "no try was reserved");
        assert_eq!(*core.port_calls.borrow(), 0, "the seat was not handed over");
    }
}

mod room_wake_unit_tests {
    use crate::body::advance::{
        PrepareRoomParams, prepare_room_cursor, settle_room_cursor_ended,
        settle_room_cursor_failed, settle_room_cursor_unknown,
    };
    use crate::forms::*;
    use crate::room::{conversation_of, message_row_key, turn_row_key};
    use crate::{holder_run_id, room_run_id, wake_id, words};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::conversation::TABLE_TURN;
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::RowKey;

    #[test]
    fn advance_request_wire_round_trip_and_disjoint_from_legacy_advance() {
        let p = Purpose::new("dispatch.room.tests");
        let task = Id::of(p, &[b"task"]);
        let fact = Id::of(p, &[b"fact"]);
        let room = Id::of(p, &[b"room"]);
        let turn = Id::of(p, &[b"turn"]);

        let cause = Cause {
            kind: crate::outside::TASKS_FACT,
            row: RowKey::new(
                crate::outside::TASKS_FACT,
                [
                    task.to_stored().as_slice(),
                    b"/",
                    fact.to_stored().as_slice(),
                ]
                .concat(),
            ),
        };
        let legacy = Advance {
            cause: cause.clone(),
            expected: 7,
        };
        let legacy_bytes = postcard::to_allocvec(&legacy).expect("legacy Advance encodes");
        let req_task = AdvanceRequest::from(legacy.clone());
        let req_task_bytes = postcard::to_allocvec(&req_task).expect("AdvanceRequest Task encodes");
        assert_eq!(
            legacy_bytes, req_task_bytes,
            "Task AdvanceRequest must match legacy Advance postcard bytes bit-for-bit"
        );
        let decoded_task: AdvanceRequest =
            postcard::from_bytes(&legacy_bytes).expect("legacy bytes decode as AdvanceRequest");
        assert_eq!(decoded_task, req_task);

        let req_room = AdvanceRequest {
            wake: AdvanceWake::Room { room, turn },
            expected: 3,
        };
        let req_room_bytes = postcard::to_allocvec(&req_room).expect("AdvanceRequest Room encodes");
        assert_eq!(req_room_bytes[0], 0, "Room encoding starts with 0x00 tag");
        assert!(
            postcard::from_bytes::<Advance>(&req_room_bytes).is_err(),
            "Room bytes must never decode as legacy Advance"
        );
        let decoded_room: AdvanceRequest =
            postcard::from_bytes(&req_room_bytes).expect("Room bytes decode as AdvanceRequest");
        assert_eq!(decoded_room, req_room);

        let bad_tagged_task = postcard::to_allocvec(&(
            "",
            AdvanceWake::Task {
                cause: cause.clone(),
            },
            7u64,
        ))
        .expect("raw tuple encodes");
        assert!(
            postcard::from_bytes::<AdvanceRequest>(&bad_tagged_task).is_err(),
            "non-canonical tagged Task binary bytes must be rejected"
        );
    }

    #[test]
    fn room_run_id_binds_actor_place_room_turn_and_separates_from_holder_run_id() {
        let p = Purpose::new("dispatch.room.id.tests");
        let a1 = Id::of(p, &[b"a1"]);
        let a2 = Id::of(p, &[b"a2"]);
        let p1 = Place::whole_world(Id::of(p, &[b"w1"]));
        let p2 = Place::whole_world(Id::of(p, &[b"w2"]));
        let r1 = Id::of(p, &[b"r1"]);
        let r2 = Id::of(p, &[b"r2"]);
        let t1 = Id::of(p, &[b"t1"]);
        let t2 = Id::of(p, &[b"t2"]);

        let base = room_run_id(&a1, &p1, &r1, &t1);
        assert_eq!(base, room_run_id(&a1, &p1, &r1, &t1));
        assert_ne!(base, room_run_id(&a2, &p1, &r1, &t1));
        assert_ne!(base, room_run_id(&a1, &p2, &r1, &t1));
        assert_ne!(base, room_run_id(&a1, &p1, &r2, &t1));
        assert_ne!(base, room_run_id(&a1, &p1, &r1, &t2));
        assert_ne!(base, holder_run_id(&a1, &p1, &t1));
        assert_ne!(base, holder_run_id(&a1, &p1, &r1));
    }

    #[test]
    fn room_cursor_state_machine_enforces_single_use_identity_fence_and_terminal() {
        let p = Purpose::new("dispatch.room.cursor.tests");
        let agent = Id::of(p, &[b"agent"]);
        let place = Place::whole_world(Id::of(p, &[b"world"]));
        let room = Id::of(p, &[b"room"]);
        let turn = Id::of(p, &[b"turn"]);
        let msg0 = Id::of(p, &[b"msg0"]);
        let msg1 = Id::of(p, &[b"msg1"]);
        let t_key = turn_row_key(room, turn);
        let sources = vec![
            t_key.clone(),
            message_row_key(room, turn, msg0),
            message_row_key(room, turn, msg1),
        ];
        assert_eq!(t_key.key.len(), 66);
        assert_eq!(sources[1].key.len(), 99);
        assert_eq!(
            &t_key.key[..33],
            conversation_of(room).0.to_stored().as_slice()
        );

        let cause = Cause {
            kind: TABLE_TURN,
            row: t_key,
        };
        let wake = wake_id(&agent, &cause);
        let run = room_run_id(&agent, &place, &room, &turn);

        let params = |expected: u64, owner_act: Id| PrepareRoomParams {
            run,
            agent,
            place,
            wake,
            cause: cause.clone(),
            room,
            turn,
            sources: sources.clone(),
            expected,
            owner_act,
            seat: None,
        };

        let act0 = Id::of(p, &[b"act0"]);
        let act1 = Id::of(p, &[b"act1"]);

        // Fresh start requires expected == 0.
        assert_eq!(
            prepare_room_cursor(None, &params(1, act0), Moment(1_000))
                .unwrap_err()
                .word,
            words::EXPECTED_MISMATCH
        );

        let r0 = prepare_room_cursor(None, &params(0, act0), Moment(1_000)).expect("try 0");
        assert_eq!(r0.landed, 0);
        assert_eq!(r0.generation, 1);
        assert_eq!(r0.sources, sources);

        // Concurrent reservation refused.
        assert_eq!(
            prepare_room_cursor(Some(&r0), &params(0, act1), Moment(1_000))
                .unwrap_err()
                .word,
            words::RUN_BUSY
        );

        // Settle try 0 -> Parked.
        let idle = settle_room_cursor_ended(
            &r0,
            r0.generation,
            act0,
            SeatEnd::Parked {
                after_ms: 50,
                left: vec![9],
            },
            Moment(1_000),
        )
        .expect("settle 0");
        assert_eq!(idle.landed, 1);

        // Not due yet.
        assert_eq!(
            prepare_room_cursor(Some(&idle), &params(1, act1), Moment(1_020))
                .unwrap_err()
                .word,
            words::NOT_DUE
        );
        // Replay expected 0 refused.
        assert_eq!(
            prepare_room_cursor(Some(&idle), &params(0, act1), Moment(1_050))
                .unwrap_err()
                .word,
            words::EXPECTED_MISMATCH
        );
        // Changed turn / cause refused as identity mismatch.
        let mut wrong_turn = params(1, act1);
        wrong_turn.turn = Id::of(p, &[b"other-turn"]);
        assert_eq!(
            prepare_room_cursor(Some(&idle), &wrong_turn, Moment(1_050))
                .unwrap_err()
                .word,
            words::UNREADABLE
        );

        // Due try 1 reserves and settles Ended.
        let r1 = prepare_room_cursor(Some(&idle), &params(1, act1), Moment(1_050)).expect("try 1");
        let term =
            settle_room_cursor_ended(&r1, r1.generation, act1, SeatEnd::Ended, Moment(1_060))
                .expect("settle 1");
        assert_eq!(term.landed, 2);
        assert_eq!(
            prepare_room_cursor(
                Some(&term),
                &params(2, Id::of(p, &[b"act2"])),
                Moment(2_000)
            )
            .unwrap_err()
            .word,
            words::RUN_ENDED
        );

        // Failed and unknown terminal states lock out further advances.
        let failed =
            settle_room_cursor_failed(&r1, r1.generation, act1, Name::new("loop.cause_not_shown"))
                .expect("settle failed");
        assert_eq!(
            prepare_room_cursor(Some(&failed), &params(1, act1), Moment(2_000))
                .unwrap_err()
                .word,
            words::RUN_ENDED
        );
        let unknown = settle_room_cursor_unknown(&r1, r1.generation, act1).expect("settle unknown");
        assert_eq!(
            prepare_room_cursor(Some(&unknown), &params(1, act1), Moment(2_000))
                .unwrap_err()
                .word,
            words::OUTCOME_UNKNOWN
        );
    }
}

/// Consumer side of P20. Dispatch reads the producer's named delivery fields,
/// not review text or copies of sender intent supplied to dispatch.wake.
#[test]
fn p20_dispatch_admits_one_durable_delivery_for_only_its_structured_recipient() {
    use core_pack_api::rows::store::Draft;
    use proofs_host::decode;
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp};

    #[derive(serde::Serialize)]
    struct DeliveryFields {
        contract: String,
        recipient: Id,
        batch: RowKey,
        delivery_id: Id,
        sender: Id,
    }
    let here = Place::whole_world(id("desk"));
    let cx = call_of_a_person(here, 10, Default::default());
    let agent = cx.actor.id;
    let kind = crate::outside::REVIEW_DELIVERY;
    let batch = RowKey::by_id(Name::new("artifacts.review.batch"), id("frozen"));
    let mut rows = Rows::default();
    let mut causes = Vec::new();
    for (label, recipient, contract) in [
        ("admitted", agent, "review.batch.deliver"),
        ("other", id("someone else"), "review.batch.deliver"),
        ("copied", agent, "@person review.batch.deliver"),
    ] {
        let delivery_id = id(label);
        let key = RowKey::new(
            kind.clone(),
            [agent.to_stored().as_slice(), &delivery_id.to_stored()].concat(),
        );
        let record = DeliveryFields {
            sender: stamp(label).who,
            recipient,
            delivery_id,
            batch: batch.clone(),
            contract: contract.into(),
        };
        let draft = Draft::in_form(key.clone(), kind.clone(), here, &record).unwrap();
        let (_, row) = draft.stamped(&stamp(label));
        rows.0.insert(key.clone(), row);
        causes.push(Cause {
            kind: kind.clone(),
            row: key,
        });
    }
    let dispatch = body();
    let core = BodyAlone::new(&dispatch, cx, rows, Vec::new());
    let inbox = |cursor| -> InboxShown {
        let args = InboxArgs {
            agent,
            cursor,
            size: None,
        };
        decode(&core.call(&verbs::INBOX, encode(&args)).unwrap().output)
    };
    let wake = |cause| {
        core.call(
            &verbs::WAKE,
            encode(&WakeArgs {
                agent,
                cause,
                line: None,
                class: None,
                from: Some(batch.clone()),
                job: None,
            }),
        )
    };
    for cause in &causes[1..] {
        assert_eq!(
            wake(cause.clone()).unwrap_err().word,
            crate::words::NOT_ALLOWED
        );
    }
    let page = inbox(vec![]);
    assert_eq!(page.wakes.len(), 1);
    assert_eq!(page.wakes[0].from, Some(batch.clone()));
    assert_eq!(page.wakes[0].cause, causes[0]);
    assert_eq!(page.wakes[0].wake, id("admitted"));
    for _ in 0..2 {
        let replay = wake(causes[0].clone()).unwrap();
        assert_eq!(decode::<Woken>(&replay.output).wake, page.wakes[0].wake);
        assert_eq!(replay.batch, core_pack_api::rows::store::Batch::new());
    }
    assert!(inbox(page.cursor).wakes.is_empty());
}

mod team_recipe {
    use super::*;
    use crate::{kinds, outside, words};
    use core_pack_api::rows::scope::Axis;
    use pack_agent_definitions::forms::{BindArgs, Bound, Definition, MadeSeen, SaveArgs, Saved};
    use pack_agent_definitions::verbs as defs;
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id};
    use proofs_host::{Build, LetIn, Vault, decode, done, refused};

    fn b18_request(place: Place) -> TeamLaunchArgs {
        let role = |name: &str, amount| TeamRoleSpec {
            role: name.into(),
            definition: id(name),
            version: None,
            need: verbs::INBOX,
            prompt: RowKey::by_id(kinds::NOTICE, id(name)),
            slip: TeamRoleSlip {
                narrowing: Narrowing {
                    verbs: vec![verbs::INBOX],
                    places: vec![place],
                },
                budget_ceiling: Some(amount),
            },
            turn_order: None,
        };
        TeamLaunchArgs {
            recipe: TeamRecipe {
                name: "Review".into(),
                roles: vec![role("author", 6), role("reviewer", 4)],
                who_decides: TeamDecisionMode::Referee,
                convergence: TeamConvergence::Phased,
                promises: vec![TeamPromise {
                    name: "report".into(),
                    holder_role: "reviewer".into(),
                    summary: "Report discrepancies".into(),
                }],
                budget_ceiling: Some(12),
            },
            bounds: TeamCallerBounds {
                allowed_verbs: vec![verbs::INBOX],
                allowed_places: vec![place],
                budget_ceiling: Some(10),
            },
            approved_card_hash: None,
            auto_proceed: true,
            id: Some(id("start")),
        }
    }

    fn b18_residents(place: Place) -> (Vault, TeamLaunchArgs, Vec<LetIn>) {
        let build = Build::default()
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(declaration(), body())
            .with_pack(pack_agent_loop::declaration(), pack_agent_loop::body());
        let mut vault = Vault::open(build.clone());
        for pack in &build.compiled {
            vault.install(pack);
        }
        vault.never_ask_for_reversible_work();
        let mut launch = b18_request(place);
        let mut residents = Vec::new();
        for role in &mut launch.recipe.roles {
            let member = vault.let_in_agent(&role.role, Some(place));
            vault.name_agent(member.person);
            let save = SaveArgs {
                definition: None,
                after: None,
                fields: Definition {
                    name: role.role.clone(),
                    description: "team member".into(),
                    instructions: "Read the inbox".into(),
                    bound: Bound {
                        verbs: vec![verbs::INBOX],
                        places: vec![place],
                        propose_only: false,
                    },
                    ..Definition::default()
                },
            };
            let saved: Saved = vault.owner(defs::SAVE, &save, place);
            let bind = BindArgs {
                agent: member.person.0,
                definition: saved.made.definition,
                version: saved.made.version,
            };
            let _: Vec<MadeSeen> = vault.owner(defs::BIND, &bind, place);
            role.definition = saved.made.definition;
            role.prompt = vault.keep_record(&role.role, place);
            residents.push(member);
        }
        launch.recipe.roles[0].version = Some(1);
        (vault, launch, residents)
    }

    #[test]
    fn b18_team_validate_and_launch_spawns_bounded_roles_with_approval_card() {
        let place = Place::whole_world(id("desk"));
        let (mut vault, mut launch, residents) = b18_residents(place);
        launch.auto_proceed = false;
        launch.recipe.roles[1].slip.narrowing.places[0].project = Axis::One(id("project"));
        let request = TeamValidateArgs {
            recipe: launch.recipe.clone(),
            bounds: launch.bounds.clone(),
        };
        let report: TeamValidationReport = vault.owner(verbs::TEAM_VALIDATE, &request, place);
        assert!(report.valid && report.requires_approval);
        let card = report.card;
        assert_eq!(card.recipe_name, request.recipe.name);
        assert_eq!(card.who_decides, request.recipe.who_decides);
        assert_eq!(card.convergence, request.recipe.convergence);
        assert_eq!(card.promises, request.recipe.promises);
        assert_eq!(card.total_budget_ceiling, Some(10));
        assert_eq!(card.roles.len(), 2);
        for (index, role) in card.roles.iter().enumerate() {
            let spec = &request.recipe.roles[index];
            assert_eq!(role.role, spec.role);
            assert_eq!(role.slip, spec.slip);
            assert_eq!(role.definition, spec.definition);
            assert_eq!(role.resolved_version, 1);
            assert_eq!(role.agent, residents[index].person.0);
            assert_eq!(role.seat, pack_agent_loop::PACK);
        }
        let verb = verbs::TEAM_LAUNCH;
        for hash in [None, Some([0; 32])] {
            launch.approved_card_hash = hash;
            let answer = vault.owner_answer(verb.clone(), &launch, place);
            assert_eq!(refused(answer).word, words::APPROVAL_REQUIRED);
        }
        launch.approved_card_hash = Some(card.recipe_hash);
        let (bytes, receipt) = done(vault.owner_answer(verb.clone(), &launch, place), &verb);
        let started: TeamLaunched = decode(&bytes);
        assert_eq!(started.card, card);
        assert_eq!(started.spawned.len(), 2);
        assert_ne!(started.spawned[0].child, started.spawned[1].child);
        let (again, repeat) = done(vault.owner_answer(verb.clone(), &launch, place), &verb);
        assert_eq!(decode::<TeamLaunched>(&again), started);
        // The receipt includes Core bookkeeping even for an empty pack batch.
        assert!(
            repeat
                .changed
                .iter()
                .all(|key| { !key.table.is_under(&PACK) && key.table.as_str() != "run.pack_work" })
        );
        launch.recipe.roles[1].prompt = launch.recipe.roles[0].prompt.clone();
        let conflict = vault.owner_answer(verb, &launch, place);
        assert_eq!(refused(conflict).word, words::SPAWN_CONFLICT);

        let rows = Rows(vault.stored_rows().into_iter().collect());
        let mut queued = 0;
        for row in rows.0.values() {
            if row.kind.as_str() == "run.pack_work" && row.stamp.basis == receipt.id.0 {
                assert_eq!(row.field_in_form::<Name>("kind").unwrap(), verbs::STEP);
                queued += 1;
            }
        }
        assert_eq!(queued, started.spawned.len());
        let key = RowKey::by_id(kinds::TEAM_RUN, started.team_run);
        assert_eq!(rows.0[&key].stamp.basis, receipt.id.0);
        let run: TeamRunRecord = rows.0[&key].read_in_form().unwrap();
        assert_eq!(run.spawned, started.spawned);
        assert_eq!(run.recipe_hash, card.recipe_hash);
        for (spawned, spec) in run.spawned.iter().zip(request.recipe.roles) {
            let key = RowKey::by_id(kinds::CHILD, spawned.child);
            assert_eq!(rows.0[&key].stamp.basis, receipt.id.0);
            let child: ChildRecord = rows.0[&key].read_in_form().unwrap();
            assert_eq!(child.agent, spawned.agent);
            assert_eq!(child.definition, spec.definition);
            assert_eq!(child.narrowing, Some(spec.slip.narrowing));
            assert_eq!(child.prompt, spec.prompt);
        }
    }

    #[test]
    fn b18_team_validator_refuses_widened_verb_widened_place_or_exceeded_budget_before_spawning() {
        let place = Place::whole_world(id("desk"));
        let (mut vault, launch, _) = b18_residents(place);
        let mut reject = |bad: TeamLaunchArgs, word| {
            let answer = vault.owner_answer(verbs::TEAM_LAUNCH, &bad, place);
            assert_eq!(refused(answer).word, word);
            let args = TeamValidateArgs {
                recipe: bad.recipe,
                bounds: bad.bounds,
            };
            let answer = vault.owner_answer(verbs::TEAM_VALIDATE, &args, place);
            assert_eq!(refused(answer).word, word);
        };
        let mut bad = launch.clone();
        bad.recipe.roles[1].slip.narrowing.verbs.push(verbs::SPAWN);
        reject(bad, words::SLIP_WIDENED);
        let mut bad = launch.clone();
        bad.bounds.allowed_places[0].project = Axis::One(id("only here"));
        bad.recipe.roles[0].slip.narrowing.places = bad.bounds.allowed_places.clone();
        reject(bad, words::SLIP_WIDENED);
        let mut bad = launch.clone();
        let outside = Place::whole_world(id("elsewhere"));
        bad.bounds.allowed_places.push(outside);
        bad.recipe.roles[1].slip.narrowing.places.push(outside);
        reject(bad, words::SLIP_WIDENED);
        for amount in [Some(5), None, Some(u64::MAX)] {
            let mut bad = launch.clone();
            bad.recipe.roles[1].slip.budget_ceiling = amount;
            reject(bad, words::BUDGET_EXCEEDED);
        }
        let mut bad = launch.clone();
        bad.recipe.budget_ceiling = Some(9);
        reject(bad, words::BUDGET_EXCEEDED);
        let mut bad = launch;
        bad.recipe.roles[1].definition = id("unsaved");
        reject(bad, outside::AGENTDEF_NO_SUCH_DEFINITION);
        assert!(
            vault
                .stored_rows()
                .iter()
                .all(|(key, _)| { key.table != kinds::CHILD && key.table != kinds::TEAM_RUN })
        );
    }

    #[test]
    fn b18_team_record_outcome_accepts_anchored_verdict_and_refuses_spawned_agent_self_agreement() {
        let place = Place::whole_world(id("desk"));
        let (mut vault, launch, members) = b18_residents(place);
        let judge = vault.let_in("judge", Some(place));
        let started: TeamLaunched = vault.owner(verbs::TEAM_LAUNCH, &launch, place);
        let verb = verbs::TEAM_RECORD_OUTCOME;
        let args = TeamOutcomeArgs {
            team_run: started.team_run,
            anchor: TeamOutcomeAnchor::OwnerVerdict,
            reliability: 1_000_000,
            edit_cost: 0,
            succeeded: true,
        };
        let external = TeamOutcomeArgs {
            anchor: TeamOutcomeAnchor::HeldOutVerdict(id("independent verdict")),
            reliability: 720_000,
            edit_cost: 32_000,
            succeeded: false,
            ..args
        };
        for member in members {
            for attempt in [args, external] {
                let answer = vault.call_as(&member.key, verb.clone(), &attempt, place);
                assert_eq!(refused(answer).word, words::SELF_AGREEMENT_REFUSED);
            }
        }
        let not_owner = vault.call_as(&judge.key, verb.clone(), &args, place);
        assert_eq!(refused(not_owner).word, words::NOT_ALLOWED);
        for bad in [
            TeamOutcomeArgs {
                reliability: 1_000_001,
                ..args
            },
            TeamOutcomeArgs {
                edit_cost: 1_000_001,
                ..args
            },
        ] {
            let answer = vault.owner_answer(verb.clone(), &bad, place);
            assert_eq!(refused(answer).word, words::RECIPE_INVALID);
        }
        let missing = TeamOutcomeArgs {
            team_run: id("missing"),
            ..args
        };
        let answer = vault.owner_answer(verb.clone(), &missing, place);
        assert_eq!(refused(answer).word, words::NO_SUCH_TEAM_RUN);
        let owner = vault.owner_person().0;
        let mut noted = TeamOutcomeInput {
            team_run: args.team_run,
            anchor: args.anchor,
            reliability: args.reliability,
            edit_cost: args.edit_cost,
            succeeded: args.succeeded,
            owner_note: Some("é".repeat(257)),
        };
        let long = vault.owner_answer(verb.clone(), &noted, place);
        assert_eq!(refused(long).word, words::RECIPE_INVALID);
        noted.owner_note = Some("Reviewed by owner".into());
        let first: TeamOutcomeRecorded = vault.owner(verb.clone(), &noted, place);
        let second: TeamOutcomeRecorded = vault.done_by(Some(judge.key), verb, &external, place);
        let rows = Rows(vault.stored_rows().into_iter().collect());
        for (answer, request, actor) in [(first, args, owner), (second, external, judge.person.0)] {
            let key = RowKey::by_id(kinds::TEAM_OUTCOME, answer.outcome);
            let row: TeamOutcomeRecord = rows.0[&key].read_in_form().unwrap();
            assert_eq!(row.team_run, started.team_run);
            assert_eq!(row.recorded_by, actor);
            assert_eq!(row.anchor, request.anchor);
            assert_eq!(row.reliability, request.reliability);
            assert_eq!(row.edit_cost, request.edit_cost);
            assert_eq!(row.succeeded, request.succeeded);
        }
    }

    #[test]
    fn b18_team_recipe_validation_rejects_duplicate_roles_empty_roles_or_unknown_promise_holder() {
        let place = Place::whole_world(id("desk"));
        let dispatch = body();
        let cx = call_of_a_person(place, 10, Default::default());
        let core = BodyAlone::new(&dispatch, cx, Rows::default(), []);
        let launch = b18_request(place);
        let reject = |recipe| {
            let args = TeamValidateArgs {
                recipe,
                bounds: launch.bounds.clone(),
            };
            let err = core.call(&verbs::TEAM_VALIDATE, encode(&args)).unwrap_err();
            assert_eq!(err.word, words::RECIPE_INVALID);
        };
        let mut bad = launch.recipe.clone();
        bad.roles[0].role = bad.roles[1].role.clone();
        reject(bad);
        let mut bad = launch.recipe.clone();
        bad.roles.clear();
        bad.promises.clear();
        reject(bad);
        let mut bad = launch.recipe.clone();
        bad.promises[0].holder_role = "absent".into();
        reject(bad);
        let mut bad = launch.recipe.clone();
        bad.roles[0].role = "  ".into();
        reject(bad);
        let mut bad = launch.recipe;
        bad.promises[0].summary = "é".repeat(257);
        reject(bad);
        assert!(core.verbs.borrow().is_empty());
    }
}
