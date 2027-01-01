//! A detached job bound to a native host (`host_node::native_job`) on its way through the lead's ticket, the carrier,
//! the two loops and the machine's unit: it waits for its win, runs once, and only as it was bound.

use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use host_home::linked::linked;
use host_node::native_job::{self, BindRequest, Error, WinAuthority};
use host_node::outside::local_scope::{LocalScope, UnitSpec};
use proofs_host::program::{note, read, text, with};
use proofs_host::seats::{Company, id};
use serde_json::{Value, json};

const ENTRY: &str = "bin/worker";

fn company() -> Company {
    let c = Company::open(linked);
    c.ample();
    c
}

/// The machine's scope as the company's own port has it.
fn scope(c: &Company) -> LocalScope {
    LocalScope {
        machine: read(&c.status["machine"]),
        place: read(&c.place),
        room: read(&c.team.room),
        lead: read(&c.team.lead.id),
        mirror: c.file("mirror"),
        state: c.file("state"),
        scratch: c.file("scratch"),
        account: "worker-acct".into(),
        line: read(&c.line),
        unit: Name::new("second"),
    }
}

/// The Owner's word on the wakes in a place: the revision a win must name.
fn word(c: &Company, place: &Value, word: &str) -> (Place, Id) {
    c.machine.later(10);
    let said = c.owner_at(
        place,
        "notes.create",
        note(
            "observation",
            word,
            "the word of the Owner",
            &["wake-pause"],
        ),
    );
    (read(place), read(&said["note"]))
}

struct Job {
    ticket: Value,
    order: Value,
    key: Id,
    control: Option<Place>,
}

/// A job authorized by the lead, bound to its native host, and placed by the carrier; not armed.
fn bound(c: &Company, label: &str, stops: &[(Place, Id)]) -> Job {
    let dispatch = c.dispatch(&c.team, label, "Result", json!({}));
    let ticket = c.chosen(&c.team, &dispatch);
    let selection = native_job::decode_selection(text(&ticket["rule"])).unwrap();
    let hash = |name: &str| ContentHash::of(&std::fs::read(c.file("mirror").join(name)).unwrap());
    let inputs = vec![("data/in.txt".to_string(), hash("data/in.txt"))];
    let key = native_job::attempt_key_for(native_job::order_id_for_ticket(&read(&ticket)), 1);
    let control = stops.get(1).map(|(place, _)| *place);
    let request = BindRequest {
        dispatch: read(&dispatch),
        selection,
        ticket: read(&ticket),
        spec: UnitSpec {
            entry: ENTRY.into(),
            pin: hash(ENTRY),
            inputs,
            tasks: 16,
            grace_ms: 1_000,
        },
        key,
        control_place: control,
        stop_revisions: stops.to_vec(),
    };
    let mut other = request.clone();
    other.spec.entry = "bin//worker".into();
    assert_eq!(
        native_job::bind(&scope(c), &other),
        Err(Error::Invalid),
        "only one spelling is bound"
    );
    native_job::bind(&scope(c), &request).unwrap();
    let order = c.placed(&c.team, &ticket);
    assert_eq!(
        order,
        json!(native_job::order_id_for_ticket(&read(&ticket)))
    );
    Job {
        ticket,
        order,
        key,
        control,
    }
}

/// The clock's win for the job, over these words of the Owner's.
fn arm(c: &Company, job: &Job, stops: &[(Place, Id)]) {
    let win = WinAuthority {
        win_id: id("a win"),
        place: read(&c.place),
        control_place: job.control,
        ordering_person: read(&c.team.lead.id),
        carrier: read(&c.team.carrier.id),
        stop_revisions: stops.to_vec(),
        active: true,
    };
    native_job::arm(&scope(c), job.key, win).unwrap();
}

fn launches(c: &Company, key: Id) -> usize {
    c.unit
        .launches()
        .iter()
        .filter(|plan| plan.request.key == key)
        .count()
}

/// Some passes later nothing of the order was tried, and nothing is held or spent for it.
fn waits(c: &Company, job: &Job) {
    c.passes(5);
    assert_eq!(
        (c.read(&job.order)["attempts"].clone(), launches(c, job.key)),
        (json!([]), 0)
    );
}

/// The order ends for this reason, and nothing was launched for it.
fn given_up(c: &Company, order: &Value, key: Id, why: &str) {
    let state = c.until("the order's end", || {
        let state = c.read(order)["state"]["state"].clone();
        (!state["GivenUp"].is_null()).then_some(state)
    });
    assert_eq!(
        (&state["GivenUp"]["why"], launches(c, key)),
        (&json!(why), 0)
    );
}

/// Unarmed it waits and costs nothing; armed it runs once, and its result counts when it names the very model that was
/// chosen. A launch whose answer was lost is never told again.
#[test]
fn native_job() {
    let c = company();
    let stops = [word(&c, &c.place, "resumed")];
    let job = bound(&c, "a native job", &stops);
    waits(&c, &job);
    assert_eq!(c.line(), (0, 0));
    arm(&c, &job, &stops);
    assert_eq!(c.running(&job.order), job.key);
    c.passes(4);
    assert_eq!(launches(&c, job.key), 1);
    c.hands_in(job.key, &job.ticket, "the product", "passed");
    let complete = c.file("scratch").join(job.key.to_hex()).join("COMPLETE");
    let said: Value = serde_json::from_slice(&std::fs::read(&complete).unwrap()).unwrap();
    std::fs::write(
        &complete,
        with(&said, json!({"reported_model": "fam/alpha-1"})).to_string(),
    )
    .unwrap();
    c.finish(job.key, 0, 5_000);
    let result = c.result(&job.order);
    assert_eq!(
        (&result["result"]["state"], &result["result"]["verdict"]),
        (&json!("Done"), &json!("passed"))
    );
    assert_eq!(c.line(), (0, 5));

    let job = bound(&c, "another model answers", &stops);
    arm(&c, &job, &stops);
    c.running(&job.order);
    c.hands_in(job.key, &job.ticket, "the product", "passed");
    c.finish(job.key, 0, 1_000);
    let state = c.until("the refusal", || {
        let state = c.read(&job.order)["state"]["state"].clone();
        (!state["GivenUp"].is_null()).then_some(state)
    });
    assert_eq!(state["GivenUp"]["why"], "gpu.output_mismatch");

    let job = bound(&c, "a lost answer", &stops);
    c.unit.loses_the_next_answer();
    arm(&c, &job, &stops);
    c.until("the launch", || (launches(&c, job.key) > 0).then_some(()));
    c.machine.later(15_000);
    c.passes(6);
    assert_eq!(launches(&c, job.key), 1);
    assert!(c.by(&c.team.lead, "gpu.result.read", json!({"order": job.order}))["result"].is_null());
}

/// The Owner's pause in either place holds the job; his going on is a new word, which the old win does not know; a
/// pause while it runs stops it.
#[test]
fn a_pause_holds_and_stops_a_native_job() {
    let c = company();
    let control = proofs_host::program::world();
    let (here, there) = (word(&c, &c.place, "resumed"), word(&c, &control, "resumed"));
    let job = bound(&c, "a job under two words", &[here, there]);
    // The host ticks between calls. Commit the pause before publishing the old
    // win, so there is no interval in which a launch is actually authorized.
    word(&c, &control, "paused");
    arm(&c, &job, &[here, there]);
    waits(&c, &job);
    let there = word(&c, &control, "resumed");
    waits(&c, &job);
    word(&c, &c.place, "paused");
    arm(&c, &job, &[here, there]);
    waits(&c, &job);
    let here = word(&c, &c.place, "resumed");
    arm(&c, &job, &[here, there]);
    assert_eq!(c.running(&job.order), job.key);
    assert_eq!(c.unit.stops(job.key), 0);
    word(&c, &control, "paused");
    c.passes(3);
    assert!(c.unit.stops(job.key) > 0);
}

/// What the job was bound to must still stand when it is launched: its files, its brief, the note that asked for it,
/// and the lead's place in the room.
#[test]
fn a_native_job_runs_only_as_it_was_bound() {
    let c = company();
    let stops = [word(&c, &c.place, "resumed")];
    let revised = |job: &Job| {
        let task = &job.ticket["target"]["task"];
        drop(c.owner(
            "tasks.revise",
            json!({"task": task, "objective": "another one"}),
        ));
    };
    let archived = |job: &Job| {
        drop(c.by(
            &c.team.lead,
            "notes.archive",
            json!({"note": job.ticket["target"]["request"]}),
        ))
    };
    let input = c.file("mirror/data/in.txt");
    let changed = |_: &Job| std::fs::write(&input, "other input\n").unwrap();
    let left = |_: &Job| {
        drop(c.owner(
            "scope.remove_from_room",
            json!({"room": c.team.room, "who": c.team.lead.id}),
        ))
    };
    let cases: [(&str, &dyn Fn(&Job)); 4] = [
        ("a new brief", &revised),
        ("no request", &archived),
        ("other input", &changed),
        ("no lead", &left),
    ];
    for (label, change) in cases {
        let kept = std::fs::read(&input).unwrap();
        let job = bound(&c, label, &stops);
        waits(&c, &job);
        change(&job);
        arm(&c, &job, &stops);
        given_up(&c, &job.order, job.key, "gpu.invalid_binding");
        std::fs::write(&input, kept).unwrap();
    }
}

/// A program bound to a native host is nobody else's to run, however its path is spelled; another program is.
#[test]
fn non_canonical_pin_spelling_isolated() {
    let c = company();
    bound(&c, "the native one", &[word(&c, &c.place, "resumed")]);
    let of = |name: &str| native_job::is_native_pin(&scope(&c), name).unwrap();
    let ordinary = |entry: &str| {
        let bytes =
            std::fs::read(c.file("mirror").join(entry.trim_end_matches(['/', '.']))).unwrap();
        let mut ticket = c.ticket(&c.team, entry, 6_000, |pin, _| {
            let mut spec: UnitSpec = proofs_host::decode(&read::<Vec<u8>>(&pin["spec"]));
            (spec.entry, spec.pin) = (entry.into(), ContentHash::of(&bytes));
            pin["spec"] = json!(postcard::to_allocvec(&spec).unwrap());
            pin["args"][0] = json!(entry);
        });
        ticket["entry"] = json!(entry);
        let key = native_job::attempt_key_for(native_job::order_id_for_ticket(&read(&ticket)), 1);
        (c.order_of(&c.team, &ticket), key)
    };
    for entry in [
        ENTRY,
        "bin//worker",
        "bin/./worker",
        "bin/worker/",
        "bin/worker/.",
    ] {
        assert!(of(entry), "{entry}");
        let (order, key) = ordinary(entry);
        given_up(&c, &order, key, "gpu.invalid_binding");
    }
    for entry in ["/bin/worker", "../bin/worker", "./bin/worker", ""] {
        assert!(!of(entry), "{entry}");
    }
    assert_eq!(c.line(), (0, 0));
    std::fs::write(c.file("mirror/bin/other"), "#!/bin/sh\n").unwrap();
    let (order, key) = ordinary("bin/other");
    assert_eq!(c.running(&order), key);
}
