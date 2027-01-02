use crate::forms::*;
use crate::{PACK, body, declaration, ports, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Callers, CompiledBody, PlaceFrom};
use pack_tasks::forms::{CreateArgs, Created, TaskRef};
use proofs_host::{Build, LetIn, Vault, done};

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
        crate::outside::NOTES_BRIEF_VIEW,
        crate::outside::NOTES_EDIT_REQUEST_ANSWER,
        crate::outside::NOTES_SUGGEST,
        crate::outside::NOTES_EDIT,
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

fn dispatch_and_tasks() -> Build {
    Build::default()
        .with_pack(declaration(), body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
}

fn opened(build: Build, place: Place) -> (Vault, LetIn) {
    let mut vault = Vault::open(build.clone());
    for pack in &build.compiled {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    let resident = vault.let_in_agent("resident", Some(place));
    vault.name_agent(resident.person);
    (vault, resident)
}

fn wake_for(agent: Id, kind: Name, row: RowKey) -> WakeArgs {
    WakeArgs {
        agent,
        cause: Cause { kind, row },
        line: None,
        class: None,
        job: None,
        from: None,
        facet_id: None,
    }
}

fn assigned(vault: &mut Vault, resident: LetIn, desk: Place, line: &str) -> Id {
    let args = CreateArgs {
        assignee: Some(resident.person.0),
        ..CreateArgs::line(line)
    };
    let made: Created = vault.done_by(Some(resident.key), pack_tasks::verbs::CREATE, &args, desk);
    made.task
}

fn accepted(vault: &mut Vault, resident: LetIn, desk: Place, task: Id) -> WakeArgs {
    let take = pack_tasks::verbs::ACCEPT;
    let answer = vault.call_as(&resident.key, take.clone(), &TaskRef { task }, desk);
    let changed = done(answer, &take).1.changed;
    let fact = changed
        .into_iter()
        .find(|key| key.table == pack_tasks::kinds::FACT)
        .expect("acceptance writes a fact");
    wake_for(resident.person.0, pack_tasks::kinds::FACT, fact)
}

#[test]
fn a_standing_vaults_update_asks_the_owners_yes_for_the_wake_power() {
    use core_pack_api::decls::grant::roles;
    use proofs_host::refused;

    let now = dispatch_and_tasks();
    let before = now.linked_before(|pack| {
        if pack.name == PACK {
            pack.version = core_pack_api::Version::new(0, 0, 1);
            for preset in &mut pack.words.role_presets {
                preset.powers.retain(|power| *power != verbs::WAKE);
            }
        }
    });
    let desk = Place::whole_world(Id::of(Purpose::new("dispatch.tests.update"), &[b"desk"]));
    let (mut vault, resident) = opened(before, desk);
    let task = assigned(&mut vault, resident, desk, "mend the lock");
    let wake = accepted(&mut vault, resident, desk, task);
    let asks = |vault: &mut Vault| vault.call_as(&resident.key, verbs::WAKE, &wake, desk);
    assert_eq!(
        refused(asks(&mut vault)).word,
        core_grant::words::MISSING_POWER
    );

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
    assert_eq!(
        refused(asks(&mut vault)).word,
        core_gate::words::NOT_AVAILABLE_HERE
    );
    vault.accept_upgrade(&declaration());
    done(asks(&mut vault), &verbs::WAKE);
}

mod inbox {
    use super::*;
    use crate::body::wake::{WAKES_BY_AGENT, run_key, wake_key};
    use core_pack_api::rows::scope::{Axis, Moment};
    use core_pack_api::rows::store::{Draft, Row, View};
    use proofs_host::models::{BodyAlone, Keeping, Rows, call_of_a_person, encode, id, stamp};
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    fn add(rows: &mut Rows, value: CursorRow, machine: usize, key: RowKey, at: u64, place: Place) {
        let draft = Draft::in_form(key, crate::kinds::CURSOR, place, &value).unwrap();
        let mut written = stamp("inbox");
        written.machine = id(&format!("machine-{machine}"));
        written.when = Moment(at);
        let (key, row) = draft.stamped(&written);
        rows.0.insert(key, row);
    }

    fn wake(n: usize, agent: Id, at: u64, place: Place, class: Option<u8>) -> WakeRecord {
        let kind = crate::outside::TASKS_FACT;
        let cause = Cause {
            row: RowKey::new(kind.clone(), n.to_be_bytes()),
            kind,
        };
        WakeRecord {
            wake: crate::wake_id(&agent, &cause),
            agent,
            cause,
            line: None,
            class,
            job: None,
            from: None,
            woken_by: agent,
            woken_at: Moment(at),
            place,
            facet_id: None,
        }
    }

    fn page(
        rows: &Rows,
        cursor: Vec<InboxMark>,
        size: u32,
    ) -> Result<InboxShown, core_pack_api::base::register::Refusal> {
        let dispatch = body();
        let cx = call_of_a_person(Place::whole_world(id("world")), 10, Default::default());
        let core = BodyAlone::new(&dispatch, cx.clone(), Rows::default(), []);
        let args = InboxArgs {
            agent: cx.actor.id,
            cursor,
            size: Some(size),
        };
        let input = proofs_host::frame(encode(&args));
        let read = |view: &dyn View| dispatch.call(&verbs::INBOX, &cx, view, &input, &core);
        let indexed = read(&Keeping {
            rows: rows.clone(),
            index: WAKES_BY_AGENT,
        });
        assert_eq!(indexed, read(rows));
        indexed.map(|answer| proofs_host::decode(&answer.output))
    }

    proptest! {
        #[test]
        fn the_inbox_page_is_the_same_page_as_before_for_the_same_rows(
            wakes in prop::collection::vec(
                (0..3_usize, 0..2_usize, 0..4_u64, 0..3_usize, prop::option::of(0..4_u8)),
                0..24,
            ),
            unreadable in prop::collection::vec((any::<bool>(), any::<bool>(), 0..3_usize), 0..2),
            size in 1..5_u32,
        ) {
            let reader = id("person");
            let agents = [reader, id("another agent"), id("a third agent")];
            let here = Place::whole_world(id("world"));
            let room = Place { relationship: Axis::One(id("room")), ..here };
            let places = [here, room, Place::whole_world(id("another world"))];
            let mut rows = Rows::default();
            for (n, &(agent, machine, at, place, class)) in wakes.iter().enumerate() {
                let record = wake(n, agents[agent], at, places[place], class);
                let key = wake_key(record.wake);
                add(&mut rows, CursorRow::Wake(record), machine, key, at, places[place]);
            }
            let first = wake(0, reader, 0, here, None);
            let run = RunCursor {
                run: id("run"), agent: reader, place: here, wake: first.wake,
                cause: first.cause, task: id("task"), attempt: id("attempt"),
                generation: 1, landed: 0, sequence_fence: 1, phase: RunPhase::Unknown,
            };
            let key = run_key(run.run);
            add(&mut rows, CursorRow::Run(run), 0, key, 0, here);
            for (later_form, at_wake, place) in unreadable {
                let record = wake(wakes.len(), reader, 1, places[place], Some(9));
                let key = if at_wake { wake_key(record.wake) } else { run_key(record.wake) };
                if later_form {
                    let row = Row::new(crate::kinds::CURSOR, places[place], stamp("later"), vec![2]);
                    rows.0.insert(key, row);
                } else {
                    add(&mut rows, CursorRow::Wake(record), 0, key, 1, places[place]);
                }
            }
            let mut cursor = Vec::new();
            for _ in 0..=wakes.len() {
                let Ok(read) = page(&rows, cursor, size) else { break };
                if read.wakes.is_empty() { break }
                cursor = read.cursor;
            }
        }

        #[test]
        fn reading_on_by_the_cursor_gives_the_oldest_of_what_was_not_given_yet(
            arrivals in prop::collection::vec((0..3_usize, 0..3_u64, 0..3_usize), 1..24),
            size in 1..4_u32,
        ) {
            let here = Place::whole_world(id("world"));
            let mut rows = Rows::default();
            let mut clocks = [0; 3];
            let mut pending = BTreeSet::new();
            let mut cursor = Vec::new();
            let last = arrivals.len() - 1;
            for (n, (machine, later, pages)) in arrivals.into_iter().enumerate() {
                clocks[machine] += later;
                let at = clocks[machine];
                let record = wake(n, id("person"), at, here, None);
                let key = wake_key(record.wake);
                pending.insert((at, record.wake));
                add(&mut rows, CursorRow::Wake(record), machine, key, at, here);
                for _ in 0..if n == last { n + 1 } else { pages } {
                    let read = page(&rows, cursor, size).unwrap();
                    let count = pending.len().min(size as usize);
                    prop_assert_eq!(read.wakes.len(), count);
                    for w in read.wakes {
                        prop_assert_eq!(pending.pop_first(), Some((w.at.0, w.wake)));
                    }
                    cursor = read.cursor;
                }
            }
            prop_assert!(pending.is_empty());
        }
    }
}

#[test]
fn the_inbox_keeps_order_visibility_and_legacy_pages_across_index_upgrades() {
    use crate::body::wake::WAKES_BY_AGENT;
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::View;
    use proofs_host::decode;
    use proofs_host::models::{encode, id};

    let desk = Place::whole_world(id("desk"));
    let elsewhere = Place::whole_world(id("elsewhere"));
    let now = dispatch_and_tasks();
    let before = now.keeping_no_index();
    for (kept_by, filed) in [(now.clone(), Some(4)), (before.clone(), None)] {
        let (mut vault, resident) = opened(kept_by, desk);
        let agent = resident.person.0;
        let mut wakes = ["lock", "lamp", "door"].map(|line| {
            let task = assigned(&mut vault, resident, desk, line);
            let args = if line == "door" {
                let kind = Name::new("dispatch.tests.order");
                WakeArgs {
                    from: Some(RowKey::by_id(TABLE_ENTITY, task)),
                    ..wake_for(agent, kind.clone(), RowKey::new(kind, [0]))
                }
            } else {
                accepted(&mut vault, resident, desk, task)
            };
            (crate::wake_id(&agent, &args.cause), args)
        });
        wakes.sort_by_key(|(id, _)| *id);
        let [least, mut lesser, greater] = wakes;
        lesser.1.job = Some(3);
        let moment = vault.now() + 100;
        let later = moment + 100;
        for (at, (id, args)) in [(later, &least), (moment, &greater), (moment, &lesser)] {
            // The test clock advances 10 ms per call.
            vault.machine.at(at - 10);
            let woken: Woken = vault.done_by(Some(resident.key), verbs::WAKE, args, desk);
            assert_eq!(woken.wake, *id);
        }
        vault.machine.at(later);
        let unseen: Created = vault.owner(
            pack_tasks::verbs::CREATE,
            &CreateArgs::line("keys"),
            elsewhere,
        );
        let invisible = wake_for(
            agent,
            pack_tasks::kinds::TASK,
            RowKey::by_id(TABLE_ENTITY, unseen.task),
        );
        let _: Woken = vault.owner(verbs::WAKE, &invisible, desk);
        let page = |vault: &mut Vault, count| -> InboxShown {
            let kept = vault.host().gate().store_snapshot();
            let rows = kept.indexed(&WAKES_BY_AGENT, &agent.to_stored());
            assert_eq!(rows.map(|rows| rows.len()), count);
            let args = InboxArgs {
                agent,
                cursor: vec![],
                size: None,
            };
            vault.done_by(Some(resident.key), verbs::INBOX, &args, desk)
        };
        let shown = page(&mut vault, filed);
        let times = shown
            .wakes
            .iter()
            .map(|w| (w.at.0, w.wake, w.job))
            .collect::<Vec<_>>();
        assert_eq!(
            times,
            [
                (moment, lesser.0, Some(3)),
                (moment, greater.0, None),
                (later, least.0, None)
            ]
        );
        let json = serde_json::to_value(&shown).unwrap();
        assert_eq!(json["wakes"][0]["job"], 3);
        assert!(json["wakes"][1].get("job").is_none());

        // The six-field wake predates job IDs, both alone and before a page cursor.
        let second = &shown.wakes[1];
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
        let old_page: InboxShown = decode(&encode(&(vec![legacy], &shown.cursor)));
        assert_eq!(old_page.wakes, [old]);
        assert_eq!(old_page.cursor, shown.cursor);
        for (build, count) in [(now.clone(), Some(4)), (before.clone(), None)] {
            vault.build = build;
            vault.reopen();
            assert_eq!(page(&mut vault, count), shown);
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.14.0 4a69a053c7a55a40b6506c1d581092deec07c38e1d170815568642f5a77085bd",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;


mod hold_defect_unit_tests {
    use super::{Id, accepted, assigned, dispatch_and_tasks, opened};
    use crate::body::wake::{run_key, wake_key};
    use crate::forms::*;
    use crate::room::{conversation_of, message_row_key, turn_row_key};
    use crate::{body, holder_run_id, note_run_id, outside, room_run_id, verbs, words};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::document::Version;
    use core_pack_api::rows::conversation::{MessageBody, SessionId, TABLE_TURN, TurnBody, TurnId};
    use core_pack_api::rows::form;
    use core_pack_api::rows::memory::{
        Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, TABLE_ENTITY, WriteContext,
    };
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::{
        Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, View, Want,
    };
    use core_pack_api::{
        ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, HeldAct, InnerCall,
        PortAnswer, PortCall,
    };
    use forms_agentdef::{FacetResolvedOut, FacetStamp, SeatOf, VersionRef};
    use forms_talk::{
        End, Message, MessageKept, MessageSeen, NotePartFacts, NotePartSeen, NotePartState,
        RoomPage, Turn, TurnKept, TurnNotes, TurnRead, TurnSeen,
    };
    use forms_tasks::{TaskRef, TaskSeen};
    use pack_notes::forms::{EditMode, EditRequestSeen, EditRequestView, RequestState};
    use proofs_host::models::{Rows, call_of_a_person, encode, id, stamp};
    use proofs_host::{decode, frame};
    use serde::Serialize;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::sync::LazyLock;

    const SEAT_A: Name = Name::new("seat.a");
    const SEAT_B: Name = Name::new("seat.b");

    fn ended(end: SeatEnd) -> SeatEnded {
        SeatEnded {
            end,
            undone: vec![],
            streams: vec![],
        }
    }

    fn park(after_ms: u64) -> SeatEnd {
        SeatEnd::Parked {
            after_ms,
            left: vec![7],
        }
    }

    fn desk() -> Place {
        Place::whole_world(id("world"))
    }

    struct AcceptedTask {
        wake: WakeArgs,
        seen: TaskSeen,
        rows: Rows,
    }

    // Avoid opening a fresh vault for each generated advance.
    static TASK: LazyLock<AcceptedTask> = LazyLock::new(|| {
        let place = desk();
        let (mut vault, resident) = opened(dispatch_and_tasks(), place);
        let task = assigned(&mut vault, resident, place, "unit test task");
        let wake = accepted(&mut vault, resident, place, task);
        let who = Some(resident.key);
        let woken: Woken = vault.done_by(who, verbs::WAKE, &wake, place);
        let seen: TaskSeen = vault.done_by(who, pack_tasks::verbs::GET, &TaskRef { task }, place);
        let snapshot = vault.host().gate().store_snapshot();
        let mut rows = Rows::default();
        for key in [&seen.key, &wake.cause.row, &wake_key(woken.wake)] {
            rows.0.insert(key.clone(), snapshot.get(key).unwrap());
        }
        AcceptedTask { wake, seen, rows }
    });

    // Cursor moves commit as nested calls, even if the outer advance is held or refused.
    struct Door {
        cx: ActContext,
        wake: AdvanceWake,
        facet_id: Option<String>,
        rows: RefCell<Rows>,
        reads: BTreeMap<Name, Vec<u8>>,
        seat_reads: Cell<usize>,
        nested: Cell<bool>,
        moves: RefCell<Vec<CursorMove>>,
        runs: RefCell<Vec<(Name, SeatRun)>>,
        probes: RefCell<Vec<Name>>,
        prior: Option<(Name, PortAnswer)>,
        answer: PortAnswer,
        hold_unknown: bool,
    }

    impl Door {
        fn new(wake: AdvanceWake) -> Self {
            let mut door = Self {
                cx: call_of_a_person(desk(), 100, Default::default()),
                wake,
                facet_id: None,
                rows: RefCell::default(),
                reads: BTreeMap::new(),
                seat_reads: Cell::new(0),
                nested: Cell::new(false),
                moves: RefCell::default(),
                runs: RefCell::default(),
                probes: RefCell::default(),
                prior: None,
                answer: PortAnswer::Held(HeldAct(id("held"))),
                hold_unknown: false,
            };
            door.bind(SEAT_A, true, false);
            door
        }

        fn bind(&mut self, seat: Name, on: bool, retired: bool) {
            let binding = SeatOf {
                definition: id("definition"),
                version: 1,
                seat,
                on,
                retired,
            };
            self.reads
                .insert(outside::AGENTDEF_SEAT_OF, encode(&binding));
        }

        fn put(&self, key: RowKey, row: &impl Serialize) {
            let draft = Draft::in_form(key.clone(), key.table, self.cx.place, row).unwrap();
            self.commit(draft);
        }

        fn commit(&self, draft: Draft) {
            let mut stamp = stamp("advance");
            stamp.who = self.cx.actor.id;
            let (key, row) = draft.stamped(&stamp);
            self.rows.borrow_mut().0.insert(key, row);
        }

        fn task() -> Self {
            let mut door = Self::new(AdvanceWake::Task {
                cause: TASK.wake.cause.clone(),
            });
            door.cx.actor.id = TASK.wake.agent;
            door.cx.for_whom = door.cx.actor;
            door.cx.scope.reader = TASK.wake.agent;
            door.reads.insert(outside::TASKS_GET, encode(&TASK.seen));
            door.rows = RefCell::new(TASK.rows.clone());
            door
        }

        fn room() -> Self {
            let (room, turn, message) = (id("room"), id("turn"), id("message"));
            let mut door = Self::new(AdvanceWake::Room { room, turn });
            let conversation = conversation_of(room);
            let row = Turn {
                room,
                session: id("session"),
                author: door.cx.actor.id,
                at: Moment(1),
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
            door.put(
                turn_row_key(room, turn),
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
            door.put(
                message_row_key(room, turn, message),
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
            door.reads.insert(outside::TALK_READ_ROOM, encode(&page));
            door.reads.insert(outside::TALK_READ_TURN, encode(&read));

            door
        }

        /// The room door, asked as the facet `lab`, which `agentdef` gives with a seat and a model of its own.
        fn facet() -> Self {
            let mut door = Self::room();
            door.facet_id = Some("lab".into());
            door.resolves(SEAT_B, "big");
            let (key, wake) = door.wake_of_the_facet();
            door.put(key, &CursorRow::Wake(wake));
            door
        }

        fn resolves(&mut self, seat: Name, model: &str) {
            let person = self.cx.actor.id;
            let resolved = FacetResolvedOut {
                made: VersionRef {
                    definition: id("definition"),
                    version: 1,
                },
                revision: 1,
                effective_prompt: String::new(),
                effective_skills: Vec::new(),
                effective_models: None,
                effective_ceiling: Default::default(),
                effective_authority: None,
                seat,
                model_slot: Some(model.into()),
                memory_sharing: Default::default(),
                qualified_handle: "mira:lab".into(),
                stamp: FacetStamp {
                    person,
                    facet_id: "lab".into(),
                    facet_key: id("lab"),
                    display_name: "Lab".into(),
                    avatar: Default::default(),
                },
            };
            self.reads
                .insert(outside::AGENTDEF_FACET_RESOLVE, encode(&resolved));
        }

        fn wake_of_the_facet(&self) -> (RowKey, WakeRecord) {
            let AdvanceWake::Room { room, turn } = self.wake else {
                panic!("a facet has no task")
            };
            let cause = Cause {
                kind: TABLE_TURN,
                row: turn_row_key(room, turn),
            };
            let agent = self.cx.actor.id;
            let wake = crate::facet_wake_id(&agent, &cause, Some("lab"));
            let record = WakeRecord {
                wake,
                agent,
                cause,
                line: None,
                class: None,
                job: None,
                from: None,
                woken_by: agent,
                woken_at: Moment(1),
                place: self.cx.place,
                facet_id: Some("lab".into()),
            };
            (wake_key(wake), record)
        }

        /// An open request to this door's actor, delivered as the notes pack delivers it.
        fn note() -> Self {
            let (request, note) = (id("request"), id("note"));
            let wake = AdvanceWake::Note {
                delivery_id: id("delivery"),
                request,
                note,
            };
            let mut door = Self::new(wake);
            door.put(RowKey::by_id(TABLE_ENTITY, note), &"a note");
            door.deliver(|_| {});
            door.ask(|_| {});
            door
        }

        fn delivery(&self) -> RowKey {
            let agent = self.cx.actor.id.to_stored();
            let key = [agent, id("delivery").to_stored()].concat();
            RowKey::new(outside::NOTES_EDIT_DELIVERY, key)
        }

        fn deliver(&self, edit: impl FnOnce(&mut super::NoteDelivered)) {
            let agent = self.cx.actor.id;
            let mut row = super::NoteDelivered {
                contract: "notes.edit_request.deliver".into(),
                delivery_id: id("delivery"),
                request: id("request"),
                note: id("note"),
                sender: agent,
                recipient: agent,
            };
            edit(&mut row);
            self.put(self.delivery(), &row);
        }

        fn ask(&mut self, edit: impl FnOnce(&mut EditRequestSeen)) {
            let agent = self.cx.actor.id;
            let mut request = EditRequestSeen {
                request: id("request"),
                note: id("note"),
                by: agent,
                for_whom: agent,
                addressed: agent,
                instruction: "make it shorter".into(),
                mode: EditMode::Direct,
                follows: None,
                written: Moment(1),
                state: RequestState::Open,
                settled_at: None,
                offset: 0,
                len: 1,
                at: Version::default(),
                now: None,
                before: "the words".into(),
                answer: None,
                suggestion: None,
                applied_version: None,
                applied_by: None,
            };
            edit(&mut request);
            let view = EditRequestView {
                request,
                selected_text: "the words".into(),
                before_context: String::new(),
                after_context: String::new(),
            };
            self.reads
                .insert(outside::NOTES_EDIT_REQUEST_READ, encode(&view));
        }

        /// Talk's answer to a read of the turn, with these notes among its parts.
        fn with_notes(&mut self, states: Vec<NotePartState>) {
            let verb = outside::TALK_READ_TURN;
            let read: TurnRead = decode(&self.reads[&verb]);
            let parts = states.into_iter().enumerate();
            let parts = parts.map(|(at, state)| NotePartSeen {
                part: id("part"),
                order: 0,
                slot: at as u32,
                state,
            });
            let notes = vec![TurnNotes {
                turn: id("turn"),
                parts: parts.collect(),
            }];
            // No relay, no file and no view stand between the turn and its notes.
            let nothing: [Vec<()>; 2] = [vec![], vec![]];
            self.reads
                .insert(verb, encode(&(read, None::<()>, nothing, notes)));
        }

        fn run_id(&self) -> Id {
            let agent = &self.cx.actor.id;
            let place = &self.cx.place;
            match self.wake {
                AdvanceWake::Task { .. } => {
                    holder_run_id(agent, place, &TASK.seen.attempt.unwrap())
                }
                AdvanceWake::Room { room, turn } => {
                    crate::facet_room_run_id(agent, place, &room, &turn, self.facet_id.as_deref())
                }
                AdvanceWake::Note {
                    delivery_id,
                    request,
                    note,
                } => note_run_id(agent, place, &delivery_id, &request, &note),
            }
        }

        fn cursor(&self) -> CursorRow {
            self.rows.borrow().0[&run_key(self.run_id())]
                .read_in_form()
                .unwrap()
        }

        fn phase(&self, generation: u64, landed: u64, fence: u64) -> RunPhase {
            let (counts, phase) = match self.cursor() {
                CursorRow::Run(c) => ((c.generation, c.landed, c.sequence_fence), c.phase),
                CursorRow::RoomRun(c) => ((c.generation, c.landed, c.sequence_fence), c.phase),
                CursorRow::NoteRun(c) => ((c.generation, c.landed, c.sequence_fence), c.phase),
                CursorRow::Wake(_) => panic!("expected a run"),
            };
            assert_eq!(counts, (generation, landed, fence));
            phase
        }

        fn call(&self, verb: &Name, input: &[u8]) -> Result<Answer, Refusal> {
            let snapshot = self.rows.borrow().clone();
            let answer = body().call(verb, &self.cx, &snapshot, input, self)?;
            for want in &answer.batch.wants {
                let Want::Put(draft) = want else {
                    panic!("expected a cursor write")
                };
                self.commit(draft.clone());
            }
            Ok(answer)
        }

        fn advance(&self, expected: u64) -> Result<Answer, Refusal> {
            let request = AdvanceRequest {
                wake: self.wake.clone(),
                expected,
                facet_id: self.facet_id.clone(),
            };
            self.call(&verbs::ADVANCE, &frame(encode(&request)))
        }

        fn expect_advance(&self, expected: u64, seat: &SeatEnded) {
            let next: Advanced = decode(&self.advance(expected).unwrap().output);
            assert_eq!(next.run, self.run_id());
            assert_eq!(next.landed, expected + 1);
            assert_eq!(&next.seat, seat);
        }

        fn refused(&self, expected: u64, word: Name) {
            let runs = self.runs.borrow().len();
            assert_eq!(self.advance(expected).unwrap_err().word, word);
            assert_eq!(self.runs.borrow().len(), runs);
        }

        fn reserve(&self, expected: u64) {
            assert_eq!(
                self.advance(expected).unwrap().waits_on,
                Some(HeldAct(id("held")))
            );
            assert!(
                matches!(self.phase(2 * expected + 1, expected, expected + 1),
                    RunPhase::Reserved { seat: Some(s), owner_act, .. }
                    if s == SEAT_A && owner_act == self.cx.act)
            );
        }
    }

    impl CoreCalls for Door {
        fn calling_pack(&self) -> Option<Name> {
            self.nested.get().then_some(crate::PACK)
        }

        fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
            if verb == &outside::AGENTDEF_SEAT_OF {
                self.seat_reads.set(self.seat_reads.get() + 1);
            }
            if verb != &verbs::CURSOR_MOVE {
                return InnerCall::Done(self.reads[verb].clone());
            }
            let act: ActInput = decode(input);
            let mov: CursorMove = decode(&act.args);
            let held = self.hold_unknown
                && matches!(
                    mov,
                    CursorMove::SettleUnknown { .. }
                        | CursorMove::SettleRoomUnknown { .. }
                        | CursorMove::SettleNoteUnknown { .. }
                );
            self.moves.borrow_mut().push(mov);
            if held {
                return InnerCall::Held(HeldAct(id("settlement")));
            }
            self.nested.set(true);
            let result = self.call(verb, input);
            self.nested.set(false);
            match result {
                Ok(answer) => InnerCall::Done(answer.output),
                Err(r) => InnerCall::Refused(r),
            }
        }

        fn call_port(
            &self,
            call: &PortCall,
            input: &[u8],
            _: Option<&BoundEnvelope>,
        ) -> PortAnswer {
            assert_eq!(call.operation, crate::ports::SEAT_RUN);
            self.runs
                .borrow_mut()
                .push((call.filler.clone().unwrap(), decode(input)));
            self.answer.clone()
        }

        fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
            assert_eq!(call.operation, crate::ports::SEAT_RUN);
            let seat = call.filler.as_ref().unwrap();
            self.probes.borrow_mut().push(seat.clone());
            self.prior
                .as_ref()
                .filter(|(name, _)| name == seat)
                .map(|(_, answer)| answer.clone())
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!()
        }

        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!()
        }

        fn memory(&self) -> &dyn MemoryCalls {
            self
        }
    }

    #[test]
    fn two_facets_of_one_agent_run_as_that_agent_each_on_its_own_seat_and_model() {
        use crate::body::seat::{RunsOn, resolve_for_facet};
        let mut door = Door::room();
        let agent = door.cx.actor.id;
        let on = |seat: Name, model: Option<&str>| RunsOn {
            agent,
            seat,
            model_slot: model.map(str::to_owned),
        };
        let runs_on = |door: &Door, seat: Option<Name>, model: Option<&str>| {
            resolve_for_facet(door, agent, seat, model.map(str::to_owned))
        };
        let lab = runs_on(&door, Some(SEAT_B), Some("big")).unwrap();
        let daily = runs_on(&door, None, Some("small")).unwrap();
        assert_eq!(lab, on(SEAT_B, Some("big")));
        assert_eq!(daily, on(SEAT_A, Some("small")));
        assert_eq!(runs_on(&door, None, None).unwrap(), on(SEAT_A, None));
        for (is_on, retired, word) in [
            (false, false, outside::AGENTDEF_OFF),
            (true, true, outside::AGENTDEF_RETIRED),
        ] {
            door.bind(SEAT_A, is_on, retired);
            assert_eq!(runs_on(&door, Some(SEAT_B), None).unwrap_err().word, word);
        }
    }

    impl MemoryCalls for Door {
        fn put_record(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            _: NewRecord,
        ) -> Result<(RecordId, Batch), Refusal> {
            unreachable!()
        }

        fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
            unreachable!()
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
        fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
            view.get(key)
        }

        fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
            unreachable!()
        }

        fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
            unreachable!()
        }
    }

    #[test]
    fn only_the_tasks_current_holder_can_advance_its_run() {
        let mut door = Door::task();
        let mut seen = TASK.seen.clone();
        seen.holder = Some(id("other"));
        door.reads.insert(outside::TASKS_GET, encode(&seen));
        door.answer = PortAnswer::Answered(encode(&ended(SeatEnd::Ended)));
        door.refused(0, words::NOT_HOLDER);
        assert!(door.moves.borrow().is_empty());
        assert!(door.runs.borrow().is_empty());
    }

    #[test]
    fn only_dispatch_can_settle_the_owners_current_generation() {
        let door = Door::task();
        door.reserve(0);
        for (generation, owner_act) in [(99, door.cx.act), (1, id("other"))] {
            let mov = CursorMove::SettleEnded {
                run: door.run_id(),
                agent: door.cx.actor.id,
                expected_generation: generation,
                owner_act,
                source: TASK.seen.key.clone(),
                ended: ended(SeatEnd::Ended),
            };
            let input = frame(encode(&mov));
            assert_eq!(
                door.call(&verbs::CURSOR_MOVE, &input).unwrap_err().word,
                words::NOT_ALLOWED
            );
            let InnerCall::Refused(r) = door.call_verb(&verbs::CURSOR_MOVE, &input) else {
                panic!("an invalid settlement passed")
            };
            assert_eq!(r.word, words::RUN_BUSY);
            assert!(matches!(door.phase(1, 0, 1), RunPhase::Reserved { .. }));
        }
    }

    proptest::proptest! {
        #[test]
        fn one_try_per_fence_and_never_before_due(
            after_ms in 1..=u64::MAX,
            left in proptest::collection::vec(proptest::num::u8::ANY, 0..64),
        ) {
            for mut door in [Door::task(), Door::room(), Door::note()] {
                door.refused(1, words::EXPECTED_MISMATCH);
                door.reserve(0);
                door.cx.act = id("other");
                door.refused(0, words::RUN_BUSY);

                door.cx.act = id("act");
                let park = ended(SeatEnd::Parked {
                    after_ms,
                    left: left.clone(),
                });
                door.prior = Some((SEAT_A, PortAnswer::Answered(encode(&park))));
                door.expect_advance(0, &park);
                let due = 100u64.saturating_add(after_ms);
                assert!(
                    matches!(door.phase(2,1,1), RunPhase::Idle{due_at,..} if due_at==Moment(due))
                );
                door.prior = None;
                door.cx.act = id("next");
                door.cx.at = Moment(due - 1);
                door.refused(1, words::NOT_DUE);
                door.cx.at = Moment(due);
                door.refused(0, words::EXPECTED_MISMATCH);
                door.reserve(1);
                let runs = door.runs.borrow();
                assert_eq!(runs.len(), 2);
                assert_eq!(runs[1].1.left.as_ref(), Some(&left));
                assert_eq!(runs[1].1.landed, 1);

                drop(runs);
                let finish = ended(SeatEnd::Ended);
                door.prior = Some((SEAT_A, PortAnswer::Answered(encode(&finish))));
                door.expect_advance(1, &finish);
                assert!(matches!(
                    door.phase(4, 2, 2),
                    RunPhase::Terminal {
                        end: SeatEnd::Ended,
                        ..
                    }
                ));
                door.prior = None;
                door.cx.act = id("third");
                door.refused(2, words::RUN_ENDED);
            }
        }
    }

    #[test]
    fn failed_seat_is_never_resent() {
        for resumed in [false, true] {
            for mut door in [Door::task(), Door::room(), Door::note()] {
                let failure = PortAnswer::Refused(Refusal::new(words::SEAT_GAVE_BACK, "give back"));
                if resumed {
                    door.reserve(0);
                    door.prior = Some((SEAT_A, failure));
                } else {
                    door.answer = failure;
                }
                assert_eq!(door.advance(0).unwrap_err().word, words::SEAT_GAVE_BACK);
                let phase = door.phase(2, 0, 1);
                assert!(
                    matches!(phase, RunPhase::Terminal { end: SeatEnd::Failed { word }, .. }
                    if word == words::SEAT_GAVE_BACK)
                );
                door.prior = None;
                door.refused(0, words::SEAT_GAVE_BACK);
                door.cx.act = id("next");
                door.refused(0, words::RUN_ENDED);
                assert_eq!(door.runs.borrow().len(), 1);
            }
        }
    }

    #[test]
    fn a_failed_or_unreadable_retry_never_reuses_the_parked_slot() {
        let failed = PortAnswer::Refused(Refusal::new(words::SEAT_GAVE_BACK, "give back"));
        for (answer, first, next, after_ms, due) in [
            (failed, words::SEAT_GAVE_BACK, words::RUN_ENDED, 250, 350),
            (
                PortAnswer::Answered(vec![]),
                words::OUTCOME_UNKNOWN,
                words::OUTCOME_UNKNOWN,
                u64::MAX,
                u64::MAX,
            ),
        ] {
            for mut door in [Door::task(), Door::room(), Door::note()] {
                let parked = ended(park(after_ms));
                door.answer = PortAnswer::Answered(encode(&parked));
                door.expect_advance(0, &parked);
                assert!(matches!(
                    door.phase(2, 1, 1), RunPhase::Idle { due_at, .. } if due_at == Moment(due)
                ));
                door.cx.at = Moment(due);
                door.cx.act = id("other");
                door.answer = answer.clone();
                assert_eq!(door.advance(1).unwrap_err().word, first);
                let state = door.phase(4, 1, 2);
                assert_eq!(state == RunPhase::Unknown, next == words::OUTCOME_UNKNOWN);
                door.cx.act = id("next");
                door.refused(1, next.clone());
                assert_eq!(door.runs.borrow().len(), 2);
            }
        }
    }

    #[test]
    fn a_corrupt_first_answer_fences_the_run_even_when_settlement_never_holds() {
        for mut door in [Door::task(), Door::room(), Door::note()] {
            door.answer = PortAnswer::Answered(vec![0xff]);
            assert_eq!(door.advance(0).unwrap_err().word, words::OUTCOME_UNKNOWN);
            assert_eq!(door.phase(2, 0, 1), RunPhase::Unknown);
            door.cx.act = id("other");
            door.refused(0, words::OUTCOME_UNKNOWN);
            assert_eq!(door.runs.borrow().len(), 1);
        }
    }

    #[test]
    fn undecodable_fills_hold_then_settle_unknown_on_first_send_and_resume() {
        let mut trailing = encode(&ended(SeatEnd::Ended));
        trailing.push(0);
        for bytes in [vec![], vec![0xff, 0xff], trailing] {
            let corrupt = PortAnswer::Answered(bytes);
            for resumed in [false, true] {
                for mut door in [Door::task(), Door::room(), Door::note()] {
                    if resumed {
                        door.reserve(0);
                        door.prior = Some((SEAT_A, corrupt.clone()));
                    } else {
                        door.answer = corrupt.clone();
                    }
                    door.hold_unknown = true;
                    assert_eq!(
                        door.advance(0).unwrap().waits_on,
                        Some(HeldAct(id("settlement")))
                    );
                    assert!(matches!(door.phase(1, 0, 1), RunPhase::Reserved { .. }));
                    let moves = door.moves.take();
                    assert_eq!(moves.len(), 2);
                    let agent = door.cx.actor.id;
                    if let AdvanceWake::Task { .. } = door.wake {
                        assert_eq!(
                            moves[1],
                            CursorMove::SettleUnknown {
                                run: door.run_id(),
                                agent,
                                expected_generation: 1,
                                owner_act: door.cx.act,
                                source: TASK.seen.key.clone(),
                            }
                        );
                    }
                    door.prior = Some((SEAT_A, corrupt.clone()));
                    door.hold_unknown = false;
                    door.refused(0, words::OUTCOME_UNKNOWN);
                    assert_eq!(door.phase(2, 0, 1), RunPhase::Unknown);
                    door.refused(0, words::SEAT_UNREADABLE);
                    door.cx.act = id("next");
                    door.prior = None;
                    door.refused(0, words::OUTCOME_UNKNOWN);
                    assert_eq!(door.runs.borrow().len(), 1);
                }
            }
        }
    }

    /// What a try was reserved on is what it is handed to, also after the facet is changed; the next try takes the change.
    #[test]
    fn a_facets_run_keeps_the_seat_and_model_it_was_reserved_on_and_takes_up_only_its_own_wakes() {
        let mut door = Door::facet();
        assert!(door.advance(0).unwrap().waits_on.is_some());
        door.resolves(SEAT_A, "small");
        let other = WakeRecord {
            wake: id("plain"),
            facet_id: None,
            ..door.wake_of_the_facet().1
        };
        let own = WakeRecord {
            wake: id("own"),
            ..other.clone()
        };
        let own = WakeRecord {
            facet_id: Some("lab".into()),
            ..own
        };
        for wake in [&other, &own] {
            door.put(wake_key(wake.wake), &CursorRow::Wake(wake.clone()));
        }
        let undone = vec![other.wake, own.wake];
        let parked = SeatEnded {
            undone,
            ..ended(park(0))
        };
        door.answer = PortAnswer::Answered(encode(&parked));
        door.advance(0).unwrap();
        door.answer = PortAnswer::Answered(encode(&ended(SeatEnd::Ended)));
        door.cx.act = id("next");
        door.advance(1).unwrap();
        let runs = door.runs.take();
        let ran: Vec<_> = runs
            .iter()
            .map(|(seat, run)| {
                (
                    seat.clone(),
                    run.facet_id.as_deref(),
                    run.model_slot.as_deref(),
                    run.wakes.len(),
                )
            })
            .collect();
        let lab = Some("lab");
        assert_eq!(
            ran,
            [
                (SEAT_B, lab, Some("big"), 1),
                (SEAT_B, lab, Some("big"), 1),
                (SEAT_A, lab, Some("small"), 2)
            ]
        );
        assert_eq!(runs[2].1.wakes[1].wake, own.wake);
    }

    #[test]
    fn a_facet_that_no_wake_stands_for_or_that_is_no_slug_is_not_run() {
        let mut door = Door::facet();
        let (key, wake) = door.wake_of_the_facet();
        door.rows.borrow_mut().0.remove(&key);
        door.refused(0, words::NOT_WOKEN);
        // A wake of the agent itself is none of its facet.
        door.put(
            key,
            &CursorRow::Wake(WakeRecord {
                facet_id: None,
                ..wake
            }),
        );
        door.refused(0, words::NOT_WOKEN);
        for name in ["", "Lab", "../lab", "a/b"] {
            door.facet_id = Some(name.into());
            door.refused(0, words::UNREADABLE);
        }
        assert!(door.moves.borrow().is_empty());
    }

    #[test]
    fn a_held_try_replays_only_the_original_seat_after_rebind_retirement_or_switch_off() {
        for (on, retired, end, word) in [
            (false, false, park(0), outside::AGENTDEF_OFF),
            (true, true, park(0), outside::AGENTDEF_RETIRED),
            (true, false, SeatEnd::Ended, words::RUN_ENDED),
        ] {
            let seat = ended(end);
            for mut door in [Door::task(), Door::room(), Door::note()] {
                door.reserve(0);
                door.bind(SEAT_B, on, retired);
                door.prior = Some((SEAT_A, PortAnswer::Answered(encode(&seat))));
                for _ in 0..2 {
                    door.expect_advance(0, &seat);
                }
                assert_eq!(door.seat_reads.get(), 1);
                assert_eq!(*door.probes.borrow(), [SEAT_A, SEAT_A]);
                door.cx.act = id("next");
                door.prior = None;
                door.refused(1, word.clone());
                assert_eq!(door.runs.borrow().len(), 1);
                assert_eq!(door.runs.borrow()[0].0, SEAT_A);
            }
        }
    }

    #[test]
    fn edited_room_wake_checks_posted_message_and_keeps_its_sources() {
        let mut door = Door::room();
        let verb = outside::TALK_READ_TURN;
        let mut read: TurnRead = decode(&door.reads[&verb]);
        let (room, turn) = (id("room"), id("turn"));
        let key = message_row_key(room, turn, id("message"));
        let posted: MessageBody = door.rows.borrow().0[&key].read_in_form().unwrap();
        assert_ne!(posted.text, "edited");
        for (text, word) in [
            (None, words::NOT_HOLDER),
            (Some("  "), words::STALE_ATTEMPT),
        ] {
            read.turn.as_mut().unwrap().messages[0].text = text.map(str::to_owned);
            door.reads.insert(verb.clone(), encode(&read));
            door.refused(0, word);
        }
        read.turn.as_mut().unwrap().messages[0].text = Some("edited".into());
        door.reads.insert(verb, encode(&read));
        let kept: MessageKept = form::decode(&posted.kept).unwrap();
        for (order, parent, end) in [
            (1, None, kept.end),
            (0, Some(turn), kept.end),
            (0, None, None),
        ] {
            let meta = MessageKept {
                parent,
                end,
                ..kept.clone()
            };
            door.put(
                key.clone(),
                &MessageBody {
                    order,
                    kept: form::encode(&meta).unwrap(),
                    ..posted.clone()
                },
            );
            door.refused(0, words::AMBIGUOUS_FACT);
        }
        door.put(key.clone(), &posted);
        door.rows.get_mut().0.get_mut(&key).unwrap().place = Place::whole_world(id("off"));
        door.refused(0, words::NOT_HOLDER);
        door.rows.get_mut().0.remove(&key);
        door.refused(0, words::NOT_HOLDER);
        door.put(key.clone(), &posted);
        door.reserve(0);
        let CursorRow::RoomRun(mut run) = door.cursor() else {
            panic!("expected a room run")
        };
        let head = turn_row_key(room, turn);
        assert_eq!(head.key.len(), 66);
        assert_eq!(key.key.len(), 99);
        assert_eq!(
            &head.key[..33],
            conversation_of(room).0.to_stored().as_slice()
        );
        assert_eq!(run.sources, [head, key]);
        run.turn = id("wrong turn");
        door.put(run_key(run.run), &CursorRow::RoomRun(run));
        door.refused(0, words::UNREADABLE);
    }

    proptest::proptest! {
        #[test]
        fn room_and_legacy_task_advances_have_disjoint_encodings(
            expected in proptest::num::u64::ANY,
        ) {
            let legacy = Advance {
                cause: TASK.wake.cause.clone(),
                expected,
            };
            let task = AdvanceRequest::from(legacy.clone());
            assert_eq!(encode(&legacy), encode(&task));
            assert_eq!(decode::<AdvanceRequest>(&encode(&legacy)), task);
            let tagged = encode(&("", task.wake, expected));
            assert!(postcard::from_bytes::<AdvanceRequest>(&tagged).is_err());
            let room = AdvanceRequest {
                wake: AdvanceWake::Room { room: id("room"), turn: id("turn") },
                expected,
                facet_id: None,
            };
            let bytes = encode(&room);
            assert_eq!(bytes[0], 0);
            assert!(postcard::from_bytes::<Advance>(&bytes).is_err());
            assert_eq!(decode::<AdvanceRequest>(&bytes), room);
            let note = AdvanceRequest {
                wake: AdvanceWake::Note {
                    delivery_id: id("delivery"),
                    request: id("request"),
                    note: id("note"),
                },
                expected,
                facet_id: None,
            };
            let bytes = encode(&note);
            assert_eq!(bytes[0], 0);
            assert!(postcard::from_bytes::<Advance>(&bytes).is_err());
            assert_eq!(decode::<AdvanceRequest>(&bytes), note);
            // An edit request is asked of the agent itself: a facet of it is refused in either form, and never dropped.
            let of_a_facet = AdvanceRequest {
                facet_id: Some("lab".into()),
                ..note.clone()
            };
            assert!(postcard::to_allocvec(&of_a_facet).is_err());
            assert!(serde_json::to_string(&of_a_facet).is_err());
            let bytes = encode(&("", &note.wake, expected, Some("lab")));
            assert!(postcard::from_bytes::<AdvanceRequest>(&bytes).is_err());
            let mut text = serde_json::to_value(&note).unwrap();
            text["facet_id"] = "lab".into();
            assert!(serde_json::from_value::<AdvanceRequest>(text).is_err());
            for said in [room, note] {
                let text = serde_json::to_string(&said).unwrap();
                assert_eq!(serde_json::from_str::<AdvanceRequest>(&text).unwrap(), said);
            }
        }
    }

    #[test]
    fn a_note_run_begins_only_on_its_agents_own_open_request() {
        let mut door = Door::note();
        let edits: [fn(&mut super::NoteDelivered); 6] = [
            |row| row.contract = "notes.edit_request".into(),
            |row| row.recipient = id("other"),
            |row| row.sender = id("other"),
            |row| row.delivery_id = id("other"),
            |row| row.request = id("other"),
            |row| row.note = id("other"),
        ];
        for edit in edits {
            door.deliver(edit);
            door.refused(0, words::NOT_WOKEN);
        }
        door.deliver(|_| {});
        let key = door.delivery();
        door.rows.get_mut().0.get_mut(&key).unwrap().place = Place::whole_world(id("off"));
        door.refused(0, words::NOT_WOKEN);
        door.rows.get_mut().0.remove(&key);
        door.refused(0, words::NOT_WOKEN);
        door.deliver(|_| {});

        let edits: [fn(&mut EditRequestSeen); 3] = [
            |asked| asked.request = id("other"),
            |asked| asked.note = id("other"),
            |asked| asked.addressed = id("other"),
        ];
        for edit in edits {
            door.ask(edit);
            door.refused(0, words::AMBIGUOUS_FACT);
        }
        for state in [
            RequestState::Suggested,
            RequestState::Answered,
            RequestState::Applied,
            RequestState::Closed,
        ] {
            door.ask(|asked| asked.state = state);
            door.refused(0, words::STALE_ATTEMPT);
        }
        door.ask(|_| {});
        let note = RowKey::by_id(TABLE_ENTITY, id("note"));
        let row = door.rows.get_mut().0.remove(&note).unwrap();
        door.refused(0, words::NOT_HOLDER);
        door.rows.get_mut().0.insert(note.clone(), row);
        assert!(door.moves.borrow().is_empty());

        // A run that stands goes on once its request is settled, and never once it is closed.
        let parked = ended(park(0));
        door.answer = PortAnswer::Answered(encode(&parked));
        door.expect_advance(0, &parked);
        let (_, sent) = door.runs.borrow()[0].clone();
        assert_eq!(sent.line, Some(note.clone()));
        assert_eq!(sent.wakes[0].wake, id("delivery"));
        assert_eq!(sent.wakes[0].cause.row, key);
        let CursorMove::PrepareNote { source, .. } = door.moves.borrow()[0].clone() else {
            panic!("expected a note's run")
        };
        assert_eq!(source, note);
        door.cx.act = id("next");
        door.ask(|asked| asked.state = RequestState::Closed);
        door.refused(1, words::STALE_ATTEMPT);
        door.ask(|asked| asked.state = RequestState::Applied);
        let done = ended(SeatEnd::Ended);
        door.answer = PortAnswer::Answered(encode(&done));
        door.expect_advance(1, &done);
    }

    #[test]
    fn a_turn_that_only_shows_a_note_wakes_its_room_run() {
        let shown = |note| {
            NotePartState::Shown(NotePartFacts {
                note,
                pin: None,
                title: "Plan".into(),
                kind: None,
            })
        };
        let note = RowKey::by_id(TABLE_ENTITY, id("note"));
        for with_a_message in [true, false] {
            let mut door = Door::room();
            let verb = outside::TALK_READ_TURN;
            let mut read: TurnRead = decode(&door.reads[&verb]);
            let messages = &mut read.turn.as_mut().unwrap().messages;
            messages[0].text = Some(String::new());
            if !with_a_message {
                messages.clear();
            }
            let bare = encode(&read);
            door.reads.insert(verb.clone(), bare.clone());
            door.refused(0, words::STALE_ATTEMPT);
            // What is withheld, what is erased and what the view does not hold were not said to this reader.
            for states in [
                vec![NotePartState::Withheld, NotePartState::Erased],
                vec![shown(id("note"))],
            ] {
                door.reads.insert(verb.clone(), bare.clone());
                door.with_notes(states);
                door.refused(0, words::STALE_ATTEMPT);
            }
            door.put(note.clone(), &"a note");
            door.reads.insert(verb.clone(), bare.clone());
            door.with_notes(vec![
                NotePartState::Withheld,
                shown(id("note")),
                shown(id("note")),
            ]);
            door.reserve(0);
            let CursorRow::RoomRun(run) = door.cursor() else {
                panic!("expected a room run")
            };
            assert_eq!(run.sources.len(), if with_a_message { 3 } else { 2 });
            assert_eq!(run.sources.last(), Some(&note));
        }

        // A turn of words keeps its run when a note of it is shown to the agent only later.
        let mut door = Door::room();
        let parked = ended(park(0));
        door.answer = PortAnswer::Answered(encode(&parked));
        door.expect_advance(0, &parked);
        door.put(note, &"a note");
        door.with_notes(vec![shown(id("note"))]);
        door.cx.act = id("next");
        door.expect_advance(1, &parked);
    }

    #[test]
    fn note_run_id_binds_each_of_its_parts_and_is_no_other_runs() {
        let [a, d, r, n, x] = ["a", "d", "r", "n", "x"].map(id);
        let [p1, p2] = ["w1", "w2"].map(|w| Place::whole_world(id(w)));
        let ids = [
            note_run_id(&a, &p1, &d, &r, &n),
            note_run_id(&x, &p1, &d, &r, &n),
            note_run_id(&a, &p2, &d, &r, &n),
            note_run_id(&a, &p1, &x, &r, &n),
            note_run_id(&a, &p1, &d, &x, &n),
            note_run_id(&a, &p1, &d, &r, &x),
            room_run_id(&a, &p1, &r, &n),
            holder_run_id(&a, &p1, &d),
        ];
        assert_eq!(std::collections::BTreeSet::from(ids).len(), ids.len());
    }

    #[test]
    fn a_facet_is_in_the_bytes_and_the_ids_only_where_one_is_named() {
        let agent = id("agent");
        let cause = TASK.wake.cause.clone();
        let wake = |facet| crate::facet_wake_id(&agent, &cause, facet);
        let run =
            |facet| crate::facet_room_run_id(&agent, &desk(), &id("room"), &id("turn"), facet);
        assert_eq!(wake(None), crate::wake_id(&agent, &cause));
        assert_eq!(
            run(None),
            room_run_id(&agent, &desk(), &id("room"), &id("turn"))
        );
        let named = [None, Some("lab"), Some("daily")];
        for ids in [named.map(wake), named.map(run)] {
            assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
        }

        let plain = AdvanceRequest {
            wake: AdvanceWake::Room {
                room: id("room"),
                turn: id("turn"),
            },
            expected: 3,
            facet_id: None,
        };
        let faceted = AdvanceRequest {
            facet_id: Some("lab".into()),
            ..plain.clone()
        };
        let bytes = encode(&faceted);
        assert_eq!(
            bytes,
            [encode(&plain), vec![1, 3], b"lab".to_vec()].concat()
        );
        assert_eq!(decode::<AdvanceRequest>(&bytes), faceted);
        // Bytes cut inside the facet are refused, and never read as a request with none.
        for cut in encode(&plain).len() + 1..bytes.len() {
            assert!(
                postcard::from_bytes::<AdvanceRequest>(&bytes[..cut]).is_err(),
                "{cut}"
            );
        }
        for request in [&plain, &faceted] {
            let json = serde_json::to_value(request).unwrap();
            assert_eq!(json.get("facet_id").is_some(), request.facet_id.is_some());
            assert_eq!(
                &serde_json::from_value::<AdvanceRequest>(json).unwrap(),
                request
            );
        }
        let mut of_a_task =
            serde_json::to_value(AdvanceRequest::from(Advance { cause, expected: 0 })).unwrap();
        of_a_task["facet_id"] = "lab".into();
        assert!(serde_json::from_value::<AdvanceRequest>(of_a_task).is_err());
    }

    #[test]
    fn room_run_id_binds_actor_place_room_turn_and_separates_from_holder_run_id() {
        let [a1, a2, r1, r2, t1, t2] = ["a1", "a2", "r1", "r2", "t1", "t2"].map(id);
        let [p1, p2] = ["w1", "w2"].map(|w| Place::whole_world(id(w)));
        let base = room_run_id(&a1, &p1, &r1, &t1);
        assert_ne!(base, room_run_id(&a2, &p1, &r1, &t1));
        assert_ne!(base, room_run_id(&a1, &p2, &r1, &t1));
        assert_ne!(base, room_run_id(&a1, &p1, &r2, &t1));
        assert_ne!(base, room_run_id(&a1, &p1, &r1, &t2));
        assert_ne!(base, holder_run_id(&a1, &p1, &t1));
        assert_ne!(base, holder_run_id(&a1, &p1, &r1));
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
    let mut requests = Vec::new();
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
        requests.push(WakeArgs {
            from: Some(batch.clone()),
            ..wake_for(agent, kind.clone(), key)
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
    let wake = |args: &WakeArgs| core.call(&verbs::WAKE, encode(args));
    for request in &requests[1..] {
        assert_eq!(wake(request).unwrap_err().word, crate::words::NOT_ALLOWED);
    }
    let page = inbox(vec![]);
    assert_eq!(page.wakes.len(), 1);
    assert_eq!(page.wakes[0].from, Some(batch.clone()));
    assert_eq!(page.wakes[0].cause, requests[0].cause);
    assert_eq!(page.wakes[0].wake, id("admitted"));
    for _ in 0..2 {
        let replay = wake(&requests[0]).unwrap();
        assert_eq!(decode::<Woken>(&replay.output).wake, page.wakes[0].wake);
        assert_eq!(replay.batch, core_pack_api::rows::store::Batch::new());
    }
    assert!(inbox(page.cursor).wakes.is_empty());
}

/// One `notes.edit_delivery` row, as the notes pack writes it.
#[derive(Clone, serde::Serialize)]
struct NoteDelivered {
    contract: String,
    delivery_id: Id,
    request: Id,
    note: Id,
    sender: Id,
    recipient: Id,
}

#[test]
fn the_inbox_gives_a_notes_delivery_to_its_recipient_alone_by_ids() {
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::{Batch, Draft};
    use proofs_host::decode;
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp};

    let here = Place::whole_world(id("desk"));
    let cx = call_of_a_person(here, 10, Default::default());
    let agent = cx.actor.id;
    let kind = crate::outside::NOTES_EDIT_DELIVERY;
    let mut rows = Rows::default();
    let mut keys = Vec::new();
    for label in ["good", "contract", "recipient", "sender", "key", "place"] {
        let wrong = |what: &str, good: Id| if label == what { id("wrong") } else { good };
        let delivery_id = id(label);
        let row = NoteDelivered {
            contract: if label == "contract" {
                "@person notes.edit_request.deliver"
            } else {
                "notes.edit_request.deliver"
            }
            .into(),
            delivery_id: wrong("key", delivery_id),
            request: id("request"),
            note: id("note"),
            sender: wrong("sender", stamp(label).who),
            recipient: wrong("recipient", agent),
        };
        let key = RowKey::new(
            kind.clone(),
            [agent.to_stored(), delivery_id.to_stored()].concat(),
        );
        let place = if label == "place" {
            Place::whole_world(id("off"))
        } else {
            here
        };
        let draft = Draft::in_form(key.clone(), kind.clone(), place, &row).unwrap();
        rows.0.insert(key.clone(), draft.stamped(&stamp(label)).1);
        keys.push(key);
    }
    let dispatch = body();
    let args = InboxArgs {
        agent,
        cursor: vec![],
        size: None,
    };
    let core = BodyAlone::new(&dispatch, cx.clone(), rows.clone(), Vec::new());
    let page: InboxShown = decode(&core.call(&verbs::INBOX, encode(&args)).unwrap().output);
    let [wake] = page.wakes.as_slice() else {
        panic!("one wake: {page:?}")
    };
    let cause = Cause {
        kind: kind.clone(),
        row: keys[0].clone(),
    };
    assert_eq!((wake.wake, &wake.cause), (id("good"), &cause));
    assert_eq!(wake.from, Some(RowKey::by_id(TABLE_ENTITY, id("note"))));
    assert_eq!((wake.class, wake.place), (MessageClass::FollowUp, here));

    // `dispatch.wake` acknowledges the delivery that stands and makes none.
    for (at, key) in keys.iter().enumerate() {
        let asked = core.call(
            &verbs::WAKE,
            encode(&wake_for(agent, kind.clone(), key.clone())),
        );
        if at == 0 {
            let answer = asked.unwrap();
            assert_eq!(decode::<Woken>(&answer.output).wake, wake.wake);
            assert_eq!(answer.batch, Batch::new());
        } else {
            assert_eq!(asked.unwrap_err().word, crate::words::NOT_ALLOWED);
        }
    }

    // Nobody else is given it: neither another agent in its own inbox, nor a reader the agent's own powers do not admit.
    let mut other = cx;
    other.actor.id = id("another");
    let core = BodyAlone::new(&dispatch, other, rows, Vec::new());
    let own = InboxArgs {
        agent: id("another"),
        ..args.clone()
    };
    let page: InboxShown = decode(&core.call(&verbs::INBOX, encode(&own)).unwrap().output);
    assert!(page.wakes.is_empty());
    assert!(core.call(&verbs::INBOX, encode(&args)).is_err());
}
