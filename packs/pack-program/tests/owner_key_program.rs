//! The Owner, and whom he opens it to, hands in work somebody else holds and lands a run no fence held; a closed call
//! names the key to ask for, and no opening makes a run or a landing the Owner's own.

use core_grant::{Holder, Reach};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{owner_open_key, powers, roles};
use core_pack_api::rows::scope::{Axis, Place};
use pack_program::forms::{
    HandInArgs, HandInReply, LandArgs, LandState, LandingSeen, ProcessAnswer, ProcessRequest,
    RunArgs, Tree,
};
use pack_program::{HOST, LAND_SCRIPT, PATH, body, declaration, verbs, words};
use pack_tasks::forms::{Brief, CreateArgs, Created, Moved, TaskRef};
use pack_tasks::verbs as tasks;
use proofs_host::openings::{Openings, Proved, plain};
use proofs_host::{Answer, LetIn, Route, Service, Vault, decode, done, refused, setting_key_power};
use std::sync::{Arc, Mutex};

const COMMAND: &str = "check-required";
const EXPECT: &str = "ok-required";

type Requests = Arc<Mutex<Vec<ProcessRequest>>>;

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("program.owner_key_test"), &[b"world"]))
}

/// The process port: a run is on the head its worktree is named by, behind a fence unless it is the Owner's; a landing lands.
fn process_port() -> (Service, Requests) {
    let requests = Requests::default();
    let kept = requests.clone();
    let route = Route::new("POST", PATH, move |seen| {
        let asked: ProcessRequest = serde_json::from_slice(&seen.body).unwrap();
        let lands = asked.command == LAND_SCRIPT;
        let line = if lands {
            "LAND landed merged | ran before the push: 0 hits"
        } else {
            EXPECT
        };
        let reply = ProcessAnswer {
            exit: Some(0),
            millis: 1,
            out: vec![line.into()],
            err: Vec::new(),
            tree: (!lands).then(|| Tree {
                commit: asked.worktree.trim_start_matches("/wt/").into(),
                changed: false,
            }),
            fence: (!lands && !asked.owners).then(|| "host.fence.linux_landlock_run".into()),
            refused: None,
            admitted: None,
            fence_proved: false,
        };
        kept.lock().unwrap().push(asked);
        Answer::new(200, serde_json::to_vec(&reply).unwrap())
    });
    (Service::start(vec![route]), requests)
}

fn task_at(v: &mut Vault, line: &str, at: Place) -> Id {
    let mut args = CreateArgs::line(line);
    args.open_to_take = Some(true);
    args.brief = Brief {
        done_means: vec![COMMAND.into(), EXPECT.into()],
        ..Brief::default()
    };
    v.owner::<_, Created>(tasks::CREATE, &args, at).task
}

fn hand_in(task: Id, head: &str) -> HandInArgs {
    HandInArgs {
        work: task.to_hex(),
        repo: "/repo".into(),
        branch: format!("row/{head}"),
        head: head.into(),
        route: None,
    }
}

fn land(task: Id) -> LandArgs {
    LandArgs {
        work: task.to_hex(),
        target: "main".into(),
        remote: "origin".into(),
        private: String::new(),
    }
}

/// A task handed in by the Owner at `head`, and one passed run of `command` at that head by `runner`.
fn handed_in(v: &mut Vault, head: &str, command: &str, runner: Option<LetIn>) -> Id {
    let task = task_at(v, head, place());
    let _: HandInReply = v.owner(verbs::HAND_IN, &hand_in(task, head), place());
    run(v, task, head, command, runner);
    task
}

fn run(v: &mut Vault, task: Id, head: &str, command: &str, runner: Option<LetIn>) {
    let args = RunArgs {
        work: task.to_hex(),
        worktree: format!("/wt/{head}"),
        command: command.into(),
        expect: EXPECT.into(),
        env: Vec::new(),
    };
    let key = runner.map(|r| r.key);
    done(v.call(key, verbs::RUN, plain(&args), place()), &verbs::RUN);
    v.ticks(8);
}

fn openings(service: &Service, requests: &Requests) -> Openings {
    let requests = requests.clone();
    Openings::of(declaration(), body())
        .beside(pack_tasks::declaration(), pack_tasks::body())
        .built(|build| build.reaching(HOST, service))
        .role(roles::MEMBER)
        .ordinary(
            &[
                powers::READ,
                tasks::GET,
                tasks::TAKE,
                verbs::RUN,
                verbs::LANDING,
            ],
            place(),
        )
        .verb(verbs::HAND_IN, words::NOT_THE_HOLDER, |v, n| {
            plain(&hand_in(task_at(v, "a task", place()), &format!("{n:08x}")))
        })
        .signals()
        .open(|_, _, output| assert_eq!(decode::<HandInReply>(output).attempt, None))
        .verb(verbs::LAND, words::RUN_NOT_FENCED, |v, n| {
            plain(&land(handed_in(v, &format!("{n:08x}"), COMMAND, None)))
        })
        .signals()
        .open(move |v, frame, _| {
            v.ticks(8);
            let asked: LandArgs = decode(&frame.args);
            let seen: LandingSeen = v.owner(verbs::LANDING, &asked.work, place());
            assert_eq!(seen.state, LandState::Landed);
            // The host is told whose act it is: an opened one is never the Owner's.
            let owner = v.owner_person().0.to_hex();
            let last = requests.lock().unwrap().last().cloned().unwrap();
            assert_eq!(last.command, LAND_SCRIPT);
            assert_eq!(last.owners, last.actor == owner);
        })
}

fn open_both(v: &mut Vault, person: LetIn) {
    let keys = [verbs::HAND_IN, verbs::LAND]
        .map(|verb| core_pack_api::act_power_name(verb.as_str()).unwrap());
    v.grant(Holder::person(person.person), None, &keys, Reach::Vault);
}

#[test]
fn owner_key_program() {
    let (service, requests) = process_port();
    let Proved {
        vault: mut v,
        person,
        base,
    } = openings(&service, &requests).hold();
    open_both(&mut v, person);

    // The holder's own hand-in, and the landing of a run a fence held, spend no opening; the newer run of the
    // Owner's own, which no fence held, does not stand in the way of a closed call.
    let task = task_at(&mut v, "own", place());
    let taken = v.call_as(&person.key, tasks::TAKE, &TaskRef { task }, place());
    let taken: Moved = decode(&done(taken, &tasks::TAKE).0);
    let args = hand_in(task, "aaaa0001");
    let answer = v.call_as(&person.key, verbs::HAND_IN, &args, place());
    let (output, receipt) = done(answer, &verbs::HAND_IN);
    assert_eq!(decode::<HandInReply>(&output).attempt, taken.attempt);
    assert_eq!(receipt.under, [base.0]);

    let fenced = handed_in(&mut v, "aaaa0002", COMMAND, Some(person));
    let answer = v.call_as(&person.key, verbs::LAND, &land(fenced), place());
    assert_eq!(done(answer, &verbs::LAND).1.under, [base.0]);
    v.ticks(8);
    let builder = v.let_in("Builder", Some(place()));
    let both = handed_in(&mut v, "aaaa0003", COMMAND, Some(builder));
    run(&mut v, both, "aaaa0003", COMMAND, None);
    done(
        v.call_as(&builder.key, verbs::LAND, &land(both), place()),
        &verbs::LAND,
    );
    v.ticks(8);
    for asked in requests.lock().unwrap().iter() {
        let owner = asked.actor == v.owner_person().0.to_hex();
        assert_eq!(asked.owners, owner);
        assert!(owner || asked.fenced || asked.command == LAND_SCRIPT);
    }
}

/// A refusal for another reason keeps its own word, whether the verb is open to the caller or not.
#[test]
fn opening_signal_program() {
    let (service, _requests) = process_port();
    let mut v = Vault::open(
        proofs_host::Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(declaration(), body())
            .reaching(HOST, &service),
    );
    v.install(&pack_tasks::declaration());
    v.install(&declaration());
    v.never_ask_for_reversible_work();
    let person = v.let_in("Coordinator", None);
    v.grant(
        Holder::person(person.person),
        Some(roles::MEMBER),
        &[powers::READ, tasks::GET, verbs::HAND_IN, verbs::LAND],
        Reach::Vault,
    );
    let inner = Place {
        facet: Axis::One(Id::of(Purpose::new("program.owner_key_test"), &[b"facet"])),
        ..place()
    };
    let elsewhere = task_at(&mut v, "elsewhere", inner);
    let never = task_at(&mut v, "never handed in", place());
    let other_test = handed_in(&mut v, "bbbb0001", "another-command", None);
    let other_head = handed_in(&mut v, "bbbb0002", COMMAND, None);
    let _: HandInReply = v.owner(verbs::HAND_IN, &hand_in(other_head, "bbbb0003"), place());
    let unreadable = ActInput {
        args: vec![0xff; 3],
        ..ActInput::default()
    };
    for open in [false, true] {
        if open {
            open_both(&mut v, person);
        }
        for (verb, frame, word) in [
            (
                verbs::HAND_IN,
                plain(&hand_in(elsewhere, "bbbb0004")),
                words::CLAIM_UNREAD,
            ),
            (verbs::HAND_IN, unreadable.clone(), words::INPUT_UNREADABLE),
            (verbs::LAND, unreadable.clone(), words::INPUT_UNREADABLE),
            (verbs::LAND, plain(&land(never)), words::NOT_HANDED_IN),
            (
                verbs::LAND,
                plain(&land(other_test)),
                words::NOT_THE_REQUIRED_TEST,
            ),
            (verbs::LAND, plain(&land(other_head)), words::NO_PASSED_RUN),
        ] {
            let answer = v.call(Some(person.key), verb, frame, place());
            assert_eq!(refused(answer).word, word);
        }
    }
}
