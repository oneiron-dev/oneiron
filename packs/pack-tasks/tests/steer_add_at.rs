//! Placement through the installed tasks pack and the in-process Gate.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_tasks::forms::{
    AskArgs, AskOption, AskSpec, Asked, Brief, BriefRef, BriefSeen, Decide, DefaultBranch,
    ListArgs, Placing, ReviseArgs, Revised, Role, SteerArgs, SteerChange, SteerRow, Steered,
    TaskRef, TaskSeen, TaskState, TasksSeen,
};
use pack_tasks::{body, declaration, verbs, words};
use proofs_host::{Build, Vault, refused};

fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("tasks.tests"), &[b"project"]))
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn row(line: &str) -> SteerRow {
    SteerRow {
        line: line.into(),
        brief: Brief::default(),
        waits_on: Vec::new(),
        open_to_take: true,
    }
}

fn add_at(line: &str, to: Placing) -> SteerArgs {
    SteerArgs::AddAt { row: row(line), to }
}

fn steer(vault: &mut Vault, args: SteerArgs) -> Steered {
    vault.owner(verbs::STEER, &args, project())
}

fn question(vault: &mut Vault) -> Id {
    let spec = AskSpec {
        what: "When should we plant?".into(),
        options: vec![AskOption {
            id: "now".into(),
            then: "Plant today".into(),
        }],
        rec: None,
        who: vec![vault.owner_person().into()],
        need: 0,
        decide: Some(Decide::First),
        until: None,
        default: DefaultBranch::Hold,
        consult: false,
        about: None,
    };
    let asked: Asked = vault.owner(verbs::ASK, &AskArgs { task: None, spec }, project());
    assert_eq!(asked.state, TaskState::Asked);
    asked.ask
}

// The list gives the order but not the numbers. Read those through tasks.brief.
fn snapshot(vault: &mut Vault, ready_only: bool) -> (TasksSeen, Vec<(Id, Option<u8>)>) {
    let args = ListArgs {
        ready_only,
        ..ListArgs::default()
    };
    let list: TasksSeen = vault.owner(verbs::LIST, &args, project());
    assert!(!list.more);
    assert_eq!(list.unreadable, 0);
    let priorities = list
        .tasks
        .iter()
        .filter(|(_, seen)| !matches!(seen.role, Role::Ask | Role::Checkin))
        .map(|(_, seen)| {
            let args = BriefRef {
                task: seen.task,
                revision: 0,
            };
            let brief: BriefSeen = vault.owner(verbs::BRIEF, &args, project());
            (seen.task, brief.priority)
        })
        .collect();
    (list, priorities)
}

fn assert_ready(vault: &mut Vault, ids: &[Id]) {
    let expected: Vec<_> = ids
        .iter()
        .zip(1u8..)
        .map(|(&id, n)| (id, Some(n)))
        .collect();
    assert_eq!(snapshot(vault, true).1, expected);
}

#[test]
fn postcard_appends_add_at_after_the_six_published_variants() {
    let task = Id::of(Purpose::new("tasks.tests"), &[b"anchor"]);
    let forms = [
        SteerArgs::Add(row("plant")),
        SteerArgs::Change(SteerChange {
            task,
            line: Some("plant peas".into()),
            objective: None,
            done_means: None,
            waits_on: None,
            open_to_take: None,
        }),
        SteerArgs::Order {
            task,
            to: Placing::First,
        },
        SteerArgs::Close {
            task,
            reason: "done".into(),
        },
        SteerArgs::Reopen {
            task,
            left: "water".into(),
        },
        SteerArgs::Answer {
            ask: task,
            text: "today".into(),
        },
        add_at("dig", Placing::Before(task)),
    ];
    for (index, form) in forms.iter().enumerate() {
        let bytes = postcard::to_allocvec(form).unwrap();
        assert_eq!(usize::from(bytes[0]), index);
        assert_eq!(&postcard::from_bytes::<SteerArgs>(&bytes).unwrap(), form);
    }
}

#[test]
fn ordinary_add_order_close_reopen_and_answer_still_work() {
    let mut vault = installed();
    let plant = steer(&mut vault, SteerArgs::Add(row("plant")));
    assert_eq!(plant.state, TaskState::Open);
    assert!(plant.ordered.is_empty());
    assert_eq!(snapshot(&mut vault, false).1, [(plant.task, None)]);
    let dig = steer(&mut vault, SteerArgs::Add(row("dig"))).task;
    let order = SteerArgs::Order {
        task: dig,
        to: Placing::Before(plant.task),
    };
    let ordered = steer(&mut vault, order);
    assert_eq!(ordered.ordered, [(dig, Some(1)), (plant.task, Some(2))]);
    assert_ready(&mut vault, &[dig, plant.task]);

    let close = SteerArgs::Close {
        task: plant.task,
        reason: "done".into(),
    };
    assert_eq!(steer(&mut vault, close).state, TaskState::Done);
    assert_ready(&mut vault, &[dig]);
    let reopen = SteerArgs::Reopen {
        task: plant.task,
        left: "water".into(),
    };
    assert_eq!(steer(&mut vault, reopen).state, TaskState::Open);
    assert_ready(&mut vault, &[dig, plant.task]);

    let ask = question(&mut vault);
    let answer = SteerArgs::Answer {
        ask,
        text: "today".into(),
    };
    assert_eq!(steer(&mut vault, answer).state, TaskState::Settled);
    let seen: TaskSeen = vault.owner(verbs::GET, &TaskRef { task: ask }, project());
    assert_eq!(seen.result.unwrap().text, "today");
}

#[test]
fn each_placement_returns_only_its_writes_and_immediately_orders_the_ready_list() {
    let mut vault = installed();
    let plant = steer(&mut vault, SteerArgs::Add(row("plant"))).task;
    let last = steer(&mut vault, add_at("harvest", Placing::Last));
    let harvest = last.task;
    assert_eq!(last.state, TaskState::Open);
    assert_eq!(last.ordered, [(plant, Some(1)), (harvest, Some(2))]);
    assert_ready(&mut vault, &[plant, harvest]);

    let first = steer(&mut vault, add_at("dig", Placing::First));
    let dig = first.task;
    assert_eq!(
        first.ordered,
        [(dig, Some(1)), (plant, Some(2)), (harvest, Some(3))]
    );
    assert_ready(&mut vault, &[dig, plant, harvest]);

    let before = steer(&mut vault, add_at("rake", Placing::Before(plant)));
    let rake = before.task;
    assert_eq!(
        before.ordered,
        [(rake, Some(2)), (plant, Some(3)), (harvest, Some(4))]
    );
    assert_ready(&mut vault, &[dig, rake, plant, harvest]);

    let after = steer(&mut vault, add_at("water", Placing::After(plant)));
    let water = after.task;
    assert_eq!(after.ordered, [(water, Some(4)), (harvest, Some(5))]);
    assert_ready(&mut vault, &[dig, rake, plant, water, harvest]);

    // A no-op revise reads the edit count. Creation is not a subsequent priority edit.
    for (task, edits) in [(dig, 0), (rake, 0), (plant, 3), (water, 0), (harvest, 3)] {
        let read: Revised = vault.owner(verbs::REVISE, &ReviseArgs::of(task), project());
        assert_eq!(read.edits, edits);
    }
}

#[test]
fn invalid_anchors_and_blank_rows_leave_the_whole_table_unchanged() {
    let mut vault = installed();
    let active = steer(&mut vault, add_at("plant", Placing::First)).task;
    let closed = steer(&mut vault, add_at("water", Placing::Last)).task;
    let close = SteerArgs::Close {
        task: closed,
        reason: "rain".into(),
    };
    assert_eq!(steer(&mut vault, close).state, TaskState::Done);
    let ask = question(&mut vault);
    let unknown = Id::of(Purpose::new("tasks.tests"), &[b"unknown"]);
    let before = snapshot(&mut vault, false);
    assert_eq!(before.0.tasks.len(), 3);
    for args in [
        add_at("dig", Placing::Before(unknown)),
        add_at("dig", Placing::After(closed)),
        add_at("dig", Placing::Before(ask)),
        add_at("  \t", Placing::Before(active)),
    ] {
        let refusal = refused(vault.owner_answer(verbs::STEER, &args, project()));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{args:?}");
        assert_eq!(snapshot(&mut vault, false), before, "{args:?}");
    }
}

#[test]
fn a_member_without_dispatch_cannot_add_at() {
    let mut vault = installed();
    let member = vault.let_in("Cal", Some(project()));
    let anchor = steer(&mut vault, add_at("plant", Placing::Last)).task;
    let before = snapshot(&mut vault, false);
    let args = add_at("dig", Placing::Before(anchor));
    let refusal = refused(vault.call_as(&member.key, verbs::STEER, &args, project()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
    assert_eq!(snapshot(&mut vault, false), before);
}
