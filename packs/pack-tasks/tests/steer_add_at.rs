//! Placement through the installed tasks pack and the in-process Gate.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_tasks::forms::{
    AskArgs, AskOption, AskSpec, Asked, Brief, BriefRef, BriefSeen, Decide, DefaultBranch,
    ListArgs, Placing, Role, SteerArgs, SteerRow, Steered, TaskState, TasksSeen,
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
