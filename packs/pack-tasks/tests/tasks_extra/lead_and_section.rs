//! Project authority, task pages and the reader's TASKS section, through a rooted vault.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_b::people::{BIND_COMPANION, BindCompanionArgs, READ};
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Answer, PortAnswer, PortCall};
use laboratory::*;
use pack_context_board::verbs::FRAME_PEEK;
use pack_tasks::board_forms::*;
use pack_tasks::forms::*;
use pack_tasks::{PACK, keys, ports, verbs, words};
use proofs_host::openings::overlaid;
use proofs_host::{Build, decode, refused};

#[test]
fn project_lead_manages_member_task_and_create_populates_partner() {
    let mut t = Tasks::open();
    let place = t.v.start_project("Garden", id("world"));
    let lead = t.v.let_in("Lee", Some(place));
    let member = t.v.let_in("Mira", Some(place));
    let agent = t.v.let_in_agent("Pip", Some(place));
    t.v.name_agent(agent.person);
    t.v.never_ask_for_reversible_work();
    t.v.set_project_seats(place, &[member.person, agent.person], Some(lead.person));
    // The companion query requires the pack's own people.read, not just memory.read.
    t.v.give(pack_holder(&PACK), None, &[READ], Reach::At(place));
    let bind = BindCompanionArgs {
        agent: agent.person,
        behind: member.person,
    };
    let answer =
        t.v.owner_answer(BIND_COMPANION, &bind, core_vault::log::log_place());
    t.v.done_or_confirmed(answer, &BIND_COMPANION);

    let made: Created =
        t.v.done_by(Some(member.key), verbs::CREATE, &open("plant peas"), place);
    let task = made.task;
    let seen: TaskSeen = t.v.owner(verbs::GET, &of(task), place);
    assert_eq!(seen.owner, Some(who(&member)));
    assert_eq!(seen.partner, Some(who(&lead)));
    let assign = AssignArgs {
        task,
        to: who(&agent),
    };
    let denied = t.v.call_as(&agent.key, verbs::ASSIGN, &assign, place);
    assert_eq!(refused(denied).word, words::NOT_OWNER);
    let _: Moved = t.v.done_by(Some(lead.key), verbs::ASSIGN, &assign, place);
    let revise = ReviseArgs {
        line: Some("plant early peas".into()),
        ..ReviseArgs::of(task)
    };
    let _: Revised = t.v.done_by(Some(lead.key), verbs::REVISE, &revise, place);
    let seen: TaskSeen = t.v.done_by(Some(member.key), verbs::GET, &of(task), place);
    assert_eq!(seen.assignee, Some(who(&agent)));
    assert_eq!(seen.state, TaskState::Assigned);
    assert_eq!(seen.line, "plant early peas");
    let _: Moved = t.v.done_by(
        Some(lead.key),
        verbs::CANCEL,
        &note(task, "too late"),
        place,
    );
    let seen: TaskSeen = t.v.owner(verbs::GET, &of(task), place);
    assert_eq!(seen.state, TaskState::Cancelled);

    let mut ids = vec![task];
    for (setting, partner) in [
        ("companion", Some(who(&member))),
        ("lead", Some(who(&lead))),
        ("none", None),
    ] {
        t.v.put_setting(keys::PARTNER, Value::Text(setting.into()));
        let made: Created =
            t.v.done_by(Some(agent.key), verbs::CREATE, &open(setting), place);
        let seen: TaskSeen = t.v.owner(verbs::GET, &of(made.task), place);
        assert_eq!(seen.partner, partner, "{setting}");
        ids.push(made.task);
    }
    ids.sort_by_key(|id| id.to_stored());
    let mut page = ListArgs {
        count: 2,
        ..ListArgs::default()
    };
    for (expected, next) in [(&ids[..2], Some(ids[1])), (&ids[2..], None)] {
        let seen: ListSeen = t.v.owner(verbs::LIST, &page, place);
        let actual: Vec<_> = seen.tasks.iter().map(|(_, task)| task.task).collect();
        assert_eq!(actual, expected);
        assert_eq!((seen.more, seen.next), (next.is_some(), next));
        page.after = seen.next;
    }
    page.after = ids.last().copied();
    let end: ListSeen = t.v.owner(verbs::LIST, &page, place);
    assert!(end.tasks.is_empty() && !end.more && end.next.is_none());
    let mut truncated = bytes(&page);
    truncated.pop();
    let bad = t.v.call(None, verbs::LIST, frame(truncated), place);
    assert_eq!(refused(bad).word, words::INPUT_UNREADABLE);
}

#[test]
fn an_agents_default_refusal_gives_back_a_personal_bond_but_only_objects_elsewhere() {
    let mut t = Tasks::open();
    let agent = t.v.let_in_agent("Pip", Some(project()));
    t.v.name_agent(agent.person);
    t.v.never_ask_for_reversible_work();
    let bond = Place {
        relationship: Axis::One(id("bond")),
        ..project()
    };
    for (place, expected) in [(project(), TaskState::Taken), (bond, TaskState::Assigned)] {
        let made: Created = t.v.owner(verbs::CREATE, &given("check in", &agent), place);
        let _: Moved =
            t.v.done_by(Some(agent.key), verbs::ACCEPT, &of(made.task), place);
        t.moved(
            Some(&agent),
            verbs::REFUSE,
            &note(made.task, "not comfortable"),
        );
        assert_eq!(t.state(made.task), expected);
    }
}

/// The normal frame always asks for the first page. Use the board's real port and
/// grant with an explicit section request, including the continuation key.
fn with_section_requests() -> Tasks {
    let board = pack_context_board::declaration();
    let body = overlaid(
        &board,
        pack_context_board::body(),
        |_, verb, _, _, input, core| {
            if *verb != FRAME_PEEK {
                return None;
            }
            let frame: ActInput = decode(input);
            let port =
                PortCall::new(ports::BOARD_SECTION, ports::BOARD_SECTION_FILL).filled_by(PACK);
            let output = match core.call_port(&port, &frame.args, None) {
                PortAnswer::Answered(bytes) => bytes,
                other => {
                    let request: SectionRequest = decode(&frame.args);
                    panic!(
                        "tasks section did not answer {:?}: {other:?}",
                        request.layout.who
                    )
                }
            };
            Some(Ok(Answer {
                output,
                ..Answer::default()
            }))
        },
    );
    Tasks::of(Build::default().with_pack(board, body))
}

fn key(task: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, task)
}

#[test]
fn tasks_board_section_honors_who_filters_and_ask_consult_recovery() {
    let mut t = with_section_requests();
    let owner = t.v.owner_person().0;
    let member = t.member("Mira");
    let agent = t.v.let_in_agent("Pip", Some(project()));
    // This group starts with only Mira. The reader's tasks are on the wider board.
    let team = t.v.start_project("Planting", project().world);
    let Axis::One(group) = team.project else {
        panic!("expected a project")
    };
    t.v.revise_project(team, |revision| revision.seats.board = vec![member.person]);
    let human = t.create(None, &given("weed", &member));
    let mut agents = ["plant", "water", "prune"].map(|line| t.create(None, &given(line, &agent)));
    agents.sort_by_key(|id| id.to_stored());
    let unassigned = t.create(None, &open("mulch"));
    let mut request = SectionRequest {
        part: Part::State,
        message: None,
        budget_tokens: 2048,
        rows_max: 10,
        after: None,
        layout: SectionLayoutState::default(),
    };
    let rows = |t: &mut Tasks, req: &SectionRequest| {
        let answer: SectionAnswer = t.call(None, FRAME_PEEK, req);
        assert_eq!(answer.total, 5);
        answer.rows.into_iter().map(|r| r.key).collect::<Vec<_>>()
    };
    request.layout.who = Some(WhoFilter::Group(group));
    assert_eq!(rows(&mut t, &request), [key(human)]);
    t.v.set_project_seats(team, &[agent.person], None);
    let mut members = vec![key(human)];
    members.extend(agents.map(key));
    members.sort_by(|a, b| a.key.cmp(&b.key));
    assert_eq!(rows(&mut t, &request), members);
    // A room uses Scope, not project seats. The reader belongs too, so all
    // five tasks match, including the one without an assignee.
    let room = t.v.make_room(project(), &[member.person, agent.person]);
    request.layout.who = Some(WhoFilter::Group(room));
    members.push(key(unassigned));
    members.sort_by(|a, b| a.key.cmp(&b.key));
    assert_eq!(rows(&mut t, &request), members);
    request.layout.who = Some(WhoFilter::Class(ActorClass::Agent));
    assert_eq!(rows(&mut t, &request), agents.map(key));
    request.layout.who = Some(WhoFilter::Class(ActorClass::Human));
    request.layout.status = vec!["open".into()];
    assert_eq!(rows(&mut t, &request), [key(unassigned)]);
    request.layout.who = Some(WhoFilter::Actor(who(&agent)));
    request.layout.status = vec!["assigned".into()];
    request.layout.folded = true;
    request.layout.keep = vec![key(agents[0]), key(agents[2])];
    request.after = Some(key(agents[0]));
    assert_eq!(rows(&mut t, &request), [key(agents[2])]);

    t.v.put_setting(keys::ASK_REMIND_AFTER, Value::Int(HOUR as i64));
    t.v.put_setting(
        keys::CONSULT_EXPIRY_RECOVERY,
        Value::List(vec![Value::Text("try_peer".into())]),
    );
    let spec = question(&["yes"], &[owner], Some(Decide::First), None);
    let asked: Asked = t.call(Some(&member), verbs::ASK, &AskArgs { task: None, spec });
    let due = Moment(t.v.now() + HOUR);
    let consult = ConsultArgs {
        task: None,
        what: "Is it time?".into(),
        context: vec![],
        who: who(&agent),
        until: Some(due),
    };
    let consulted: Asked = t.call(None, verbs::CONSULT, &consult);
    request.layout = SectionLayoutState {
        who: Some(WhoFilter::Mine),
        ..Default::default()
    };
    request.after = None;
    let notice = |t: &mut Tasks, task: Id, label: &str| {
        let section: SectionAnswer = t.call(None, FRAME_PEEK, &request);
        let row = section
            .rows
            .iter()
            .find(|row| row.key == key(task))
            .unwrap();
        row.cells
            .iter()
            .find(|cell| cell.label == label)
            .map(|cell| cell.value.clone())
    };
    assert_eq!(notice(&mut t, asked.ask, "remind_after"), None);
    assert_eq!(notice(&mut t, consulted.ask, "expiry_recovery"), None);
    t.v.tick_after(HOUR);
    assert_eq!(
        notice(&mut t, asked.ask, "remind_after"),
        Some(CellValue::At(due))
    );
    assert_eq!(t.state(asked.ask), TaskState::Asked);
    assert_eq!(
        notice(&mut t, consulted.ask, "expiry_recovery"),
        Some(CellValue::Text("try_peer".into()))
    );
    let _: Answered = t.call(None, verbs::ANSWER, &says(asked.ask, "yes", vec![], None));
    let section: SectionAnswer = t.call(None, FRAME_PEEK, &request);
    assert!(!section.rows.iter().any(|row| row.key == key(asked.ask)));
}
