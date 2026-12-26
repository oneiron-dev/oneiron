//! The directions of a project: sub-projects, each with a lead and a home room of its own. The project's lead proposes
//! one, reads them all in one program of its own, and gives one a share of its lane; an existing project becomes one by
//! a link. "Direction" is the owner's word: the core knows projects and their parents.
use core_pack_api::base::fingerprint::Id;
use pack_lane_economy::forms::{Nothing, PeriodSeen, ProposeArgs, SeatArgs, SeatOutcome};
use pack_lane_economy::policy::Track;
use pack_lane_economy::{keys, verbs};
use proofs_host::program::{Seat, note, output, read, tagged, task, text, with, word};
use proofs_host::projects::{Project, Projects};
use proofs_host::seats::raw;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const POST: &str = "talk.turn.post";
const JOB_END: &str = "talk.turn.job_end";

/// A list of projects by their ids: a read gives them in the order of the ids, which no test chooses.
fn by_id(listed: &Value) -> BTreeMap<String, Value> {
    let listed = listed.as_array().expect("a list of projects").iter();
    listed
        .map(|one| (text(&one["project"]).to_owned(), one.clone()))
        .collect()
}

/// What `who` reads of the direct children of `of`, asked in `place`.
fn children(home: &Projects, who: &Seat, place: &Value, of: &Value) -> BTreeMap<String, Value> {
    by_id(&output(home.call_as(
        who,
        place,
        "project.read_children",
        of.clone(),
    )))
}

/// A project as its parent's read gives it: what its card stated, and its home room.
fn held(project: &Project) -> Value {
    let card = &project.card;
    json!({
        "project": project.id, "name": card["name"], "goal": card["goal"], "lead": card["lead"],
        "home_room": project.room, "status": "active", "symbol": null, "face": null,
    })
}

/// The parents in force of a project.
fn parents(home: &Projects, project: &Project) -> BTreeSet<String> {
    let seats = home.owner_at(&project.place, "project.read_seats", project.id.clone());
    read(&seats["parents"])
}

fn ids(of: &[&Value]) -> BTreeSet<String> {
    of.iter().map(|id| text(id).to_owned()).collect()
}

/// The door's answer to `who` giving the project this goal: a change its board may make and its lead may not.
fn restates(home: &Projects, who: &Seat, project: &Project, goal: &str) -> Value {
    home.revises(who, project, |next| {
        next.goal = read(&json!({"goal": goal, "why": null}));
    })
}

#[test]
fn the_owner_confirms_a_direction_its_lead_proposed_and_its_lead_is_woken_by_its_home_room_not_the_parents()
 {
    let home = Projects::with(&["talk", "tasks"]);
    let [lead, builder] = ["lead", "builder"].map(|name| home.stand_in(name));
    let p = home.starts("the house", "a house to live in", &lead, &[&home.root()]);
    for seat in [&lead, &builder] {
        home.member_at(seat, &p.place);
    }

    // P's lead proposes it to the Owner; a resident who leads no parent of the card may not. The card gives nothing.
    let card = home.card("the roof", "keep the rain out", &builder, &[&p.id]);
    let not_asked = home.proposes(&builder, &p.place, &card);
    assert_eq!(word(&not_asked), "project.proposer_not_asked");
    let proposed = home.proposes(&lead, &p.place, &card);
    let read_by_the_lead = || children(&home, &lead, &p.place, &p.id);
    assert_eq!(read_by_the_lead(), BTreeMap::new());
    let c = home.confirms(&card, proposed);
    assert_eq!(read_by_the_lead(), by_id(&json!([held(&c)])));

    // P's lead sits on its board, with no word of it on the card.
    let by_its_own_lead = restates(&home, &builder, &c, "a flat roof");
    assert_eq!(word(&by_its_own_lead), "project.lead_may_only_remove");
    output(restates(&home, &lead, &c, "keep the snow out too"));

    // Each lead is in the home room of its project, and C's lead writes in P's too.
    for (project, seat) in [(&p, &lead), (&p, &builder), (&c, &builder)] {
        home.enters(&project.room, seat);
    }
    for seat in [&lead, &builder] {
        home.member_at(seat, &c.place);
    }
    home.give_at(&p.place, builder.holder(), &[JOB_END], json!("Ordinary"));
    home.clocks(&[&p, &c]);
    let wake = |project: &Project, lead: &Seat| home.wake_of(project, lead)["line"].take();

    // New turns in C's home room wake C's lead. P's has no clock in that room, and nothing is due to it in its own.
    home.says(&home.device, &c, POST, "Begin on the south side.", &[]);
    assert_eq!(wake(&c, &builder), "due now: an answer in the room");
    home.says(&builder, &c, POST, "The south side is measured.", &[]);
    assert_eq!(home.wake_of(&c, &lead)["clock"], Value::Null);
    assert_eq!(wake(&p, &lead), "nothing due");

    // What C's lead addresses to it wakes it, and so does the end of a task that it gave him.
    home.says(&builder, &p, POST, "Slate or tiles?", &[&lead]);
    assert_eq!(wake(&p, &lead), "due now: an answer in the room");
    let given = with(
        &task("Measure the rafters"),
        json!({"assignee": builder.id}),
    );
    let given = output(home.call_as(&lead, &c.place, "tasks.create", given))["task"].take();
    let does = |verb: &str, args: Value| output(home.call_as(&builder, &c.place, verb, args));
    does("tasks.accept", json!({"task": given}));
    let result = json!({"result": "six metres", "attempt": null, "behind": null, "judged": null});
    does("tasks.finish", with(&result, json!({"task": given})));
    home.says(
        &builder,
        &p,
        JOB_END,
        "The rafters are six metres long.",
        &[&lead],
    );
    assert_eq!(wake(&p, &lead), "due now: a job's end in the room");
}

#[test]
fn read_children_gives_the_direct_children_the_caller_may_read_with_lead_home_room_and_goal() {
    let home = Projects::with(&[]);
    let [lead, builder] = ["lead", "builder"].map(|name| home.stand_in(name));
    let p = home.starts("the house", "a house to live in", &lead, &[&home.root()]);
    let c = home.starts("the roof", "keep the rain out", &builder, &[&p.id]);
    let garden = home.starts("the garden", "grow beans", &lead, &[&p.id]);
    let gutters = home.starts("the gutters", "lead the rain away", &lead, &[&c.id]);
    home.member_at(&lead, &p.place);
    home.member_at(&builder, &c.place);

    // A Grant at P reaches what is under it: both children, and not the child of one of them.
    let of = |project: &Value| children(&home, &lead, &p.place, project);
    assert_eq!(of(&p.id), by_id(&json!([held(&c), held(&garden)])));
    assert_eq!(of(&c.id), by_id(&json!([held(&gutters)])));
    // A project with none and an id of no project are one answer.
    let no_project = json!(proofs_host::seats::id("no project"));
    assert_eq!(of(&gutters.id), BTreeMap::new());
    assert_eq!(of(&no_project), BTreeMap::new());
    // A Grant at one child alone shows that child.
    let of_his = children(&home, &builder, &c.place, &p.id);
    assert_eq!(of_his, by_id(&json!([held(&c)])));
}

/// A lead's own program, its input the id of a project: every direction under it, each with what the core holds of
/// it, how many of its tasks are live and the line of its newest result. It calls by the names of the verbs: whoever
/// holds `tasks.ask` and `tasks.ask.withdraw` is handed no functions of those names (`pack-code-mode`, NOTES.md).
const DIRECTIONS: &str = "
const call = globalThis.__callVerb;
const directionOf = async ({ key }) => (await call('memory.read_row', key)).row.place.project.One;
const live = {};
let after = null;
do {
  const page = await call('tasks.list', { live_only: true, after });
  for (const [, task] of page.tasks) {
    const id = await directionOf(task);
    live[id] = (live[id] || 0) + 1;
  }
  after = page.next;
} while (after);
const newest = {};
for (const note of await call('notes.list', { kind: 'result' })) {
  const id = await directionOf(note);
  if (!(id in newest)) newest[id] = note.title;
}
const directions = await call('project.read_children', input);
finish(JSON.stringify(directions.map((direction) => ({
  ...direction,
  live: live[direction.project] || 0,
  result: newest[direction.project] || null,
}))));
";

#[test]
fn one_program_of_the_lead_lists_every_direction_with_live_tasks_and_newest_result() {
    let home = Projects::with(&["tasks", "codemode"]);
    let [lead, builder] = ["lead", "builder"].map(|name| home.stand_in(name));
    let root = home.root();
    let p = home.starts("the house", "a house to live in", &lead, &[&root]);
    let c = home.starts("the roof", "keep the rain out", &builder, &[&p.id]);
    let e = home.starts("the garden", "grow beans", &builder, &[&root]);
    let elsewhere = home.starts("the shop", "sell the beans", &builder, &[&root]);
    output(home.revises(&home.device, &e, |next| {
        next.seats.parents.push(read(&p.id));
    }));
    home.member(&lead);

    for line in ["Water the beans", "Weed the beds"] {
        home.task(&e.place, line, None, json!({}));
    }
    home.task(&elsewhere.place, "Paint the sign", None, json!({}));
    let over = home.task(
        &e.place,
        "Dig the beds",
        None,
        json!({"open_to_take": true}),
    );
    home.owner_at(&e.place, "tasks.take", json!({"task": over}));
    let done =
        json!({"task": over, "attempt": null, "result": "dug", "behind": null, "judged": null});
    home.owner_at(&e.place, "tasks.finish", done);
    for (project, line) in [
        (&e, "The beds are dug"),
        (&e, "The beans are up"),
        (&elsewhere, "The sign is dry"),
    ] {
        let kind = json!({
            "kind": "result", "name": "Result", "level": "vault", "extraction": "allowed",
            "retention": "durable", "archive_after_days": null,
        });
        home.owner_at(&project.place, "notes.kind.register", kind);
        let result = note("result", line, "As the line says.", &[]);
        home.owner_at(&project.place, "notes.create", result);
    }

    let program = json!({
        "code": DIRECTIONS, "language": "javascript", "input": text(&p.id).as_bytes(),
        "imports": ["project.read_children", "tasks.list", "notes.list", "memory.read_row"],
        "source": "Vault", "framed": [],
    });
    let run = home.by(&lead, "codemode.execute", program);
    let told = String::from_utf8(read(&run["output"])).expect("a text");
    assert_eq!(run["state"], "Finished", "{told}");
    let told = serde_json::from_str(&told).expect("a list of directions");
    let wanted = json!([
        with(&held(&c), json!({"live": 0, "result": null})),
        with(&held(&e), json!({"live": 2, "result": "The beans are up"})),
    ]);
    assert_eq!(by_id(&told), by_id(&wanted));
}

#[test]
fn an_existing_project_is_linked_under_by_a_revision_and_keeps_its_rooms_and_tasks() {
    let home = Projects::with(&["talk", "tasks"]);
    let [lead, gardener] = ["lead", "gardener"].map(|name| home.stand_in(name));
    let root = home.root();
    let p = home.starts("the house", "a house to live in", &lead, &[&root]);
    let e = home.starts("the garden", "grow beans", &gardener, &[&root]);
    home.member(&lead);
    let task = home.task(&e.place, "Water the beans", Some(&gardener), json!({}));
    home.says(&home.device, &e, POST, "The beans are up.", &[]);
    let stands = || {
        let room = json!({"room": e.room, "after": null, "rows": 8});
        let turns = home.owner_at(&e.place, "talk.read.room", room)["turns"].take();
        (
            turns,
            home.owner_at(&e.place, "tasks.get", json!({"task": task})),
        )
    };
    let before = stands();
    assert_eq!(before.0.as_array().map(Vec::len), Some(1));

    // The link is E's board's to make: the Owner's, and not P's lead's, who holds no seat on E.
    let linked_by = |who: &Seat| home.revises(who, &e, |next| next.seats.parents.push(read(&p.id)));
    assert_eq!(word(&linked_by(&lead)), "project.holds_no_seat");
    output(linked_by(&home.device));

    assert_eq!(parents(&home, &e), ids(&[&root, &p.id]));
    let under_p = children(&home, &lead, &home.place, &p.id);
    assert_eq!(under_p, by_id(&json!([held(&e)])));
    assert_eq!(stands(), before);
}

#[test]
fn a_link_that_would_close_a_cycle_is_refused() {
    let home = Projects::with(&[]);
    let [lead, builder] = ["lead", "builder"].map(|name| home.stand_in(name));
    let root = home.root();
    let p = home.starts("the house", "a house to live in", &lead, &[&root]);
    let c = home.starts("the roof", "keep the rain out", &builder, &[&p.id]);
    let gutters = home.starts("the gutters", "lead the rain away", &builder, &[&c.id]);
    for above in [&p, &c, &gutters] {
        let link = home.revises(&home.device, &p, |next| {
            next.seats.parents.push(read(&above.id));
        });
        assert_eq!(word(&link), "project.cycle", "{}", above.card["name"]);
    }
    assert_eq!(parents(&home, &p), ids(&[&root]));
}

#[test]
fn a_second_parent_sits_on_the_board_and_each_parent_is_no_wider_than_its_own() {
    let home = Projects::with(&[]);
    let [lead, second] = ["lead", "second"].map(|name| home.stand_in(name));
    // Both may write in the whole world: what stops one below is that it holds no seat.
    for seat in [&lead, &second] {
        home.member(seat);
    }
    let root = home.root();
    let p = home.starts("the house", "a house to live in", &lead, &[&root]);
    let c = home.starts("the shed", "keep the tools dry", &home.device, &[&p.id]);
    let slice = |powers: Value| json!({"places": null, "powers": powers});
    let narrow = json!({"slice": slice(json!(["memory.read", "memory.write"]))});
    let card = with(
        &home.card("the garden", "grow beans", &second, &[&root]),
        narrow,
    );
    let q = home.confirms(&card, home.proposes(&home.device, &home.place, &card));

    let before = restates(&home, &second, &c, "keep the seeds dry");
    assert_eq!(word(&before), "project.holds_no_seat");
    // Under Q too, C may have no wider a slice of authority than Q's own.
    let under_q = |powers: Value| {
        home.revises(&home.device, &c, |next| {
            next.seats.parents.push(read(&q.id));
            next.slice = read(&slice(powers));
        })
    };
    for wider in [json!(null), json!(["memory.read", "project.start"])] {
        assert_eq!(word(&under_q(wider)), "project.slice_wider");
    }
    output(under_q(json!(["memory.read"])));
    assert_eq!(word(&under_q(json!(null))), "project.slice_wider");

    assert_eq!(parents(&home, &c), ids(&[&p.id, &q.id]));
    for (who, goal) in [
        (&lead, "keep the tools oiled"),
        (&second, "keep the seeds dry"),
    ] {
        output(restates(&home, who, &c, goal));
    }
}

#[test]
fn a_share_for_a_direction_larger_than_the_parents_allowance_is_refused() {
    const ALLOWANCE: u64 = 100_000;
    let home = Projects::with(&["lane"]);
    let [lead, builder] = ["lead", "builder"].map(|name| home.stand_in(name));
    let p = home.starts("the house", "a house to live in", &lead, &[&home.root()]);
    let c = home.starts("the roof", "keep the rain out", &builder, &[&p.id]);
    for (key, value) in [
        (keys::PERIOD, json!(86_400)),
        (keys::ALLOWANCE, json!(ALLOWANCE)),
        (keys::RUNGS, json!([1_000, 4_000])),
        (keys::PINNED, json!(250)),
        (keys::FLOOR_ARMS, json!(2)),
        (keys::SEAT_CAP, json!(2)),
        (keys::RESERVE, json!(1)),
    ] {
        let place = json!({"Project": p.id});
        let set = json!({"key": key, "place": place, "value": tagged(&value)});
        home.owner_at(&p.place, "setting.set", set);
    }

    // C is a family of P's lane: what it may spend is a part of P's own allowance.
    let family: Id = read(&c.id);
    let (owner, track) = (&home.device, Track::Demand);
    let seat = SeatArgs { family, track };
    let _: SeatOutcome = home.typed(owner, &p.place, verbs::SEAT.as_str(), &seat);
    let next: PeriodSeen = home.typed(owner, &p.place, verbs::PREVIEW.as_str(), &Nothing {});
    let next = next.row.division;
    assert!(next.floor_of(&family) > 0 && next.balances(), "{next:?}");
    assert_eq!(next.policy.allowance_secs, ALLOWANCE);

    home.member_at(&lead, &p.place);
    home.give_at(
        &p.place,
        lead.holder(),
        &[verbs::PROPOSE.as_str()],
        json!("Ordinary"),
    );
    let gives = |secs: u64| {
        let share = ProposeArgs {
            ceilings: vec![(family, secs)],
        };
        let call = json!({"verb": verbs::PROPOSE, "place": p.place, "args_raw": raw(&share)});
        home.tell_as(&lead, call)
    };
    assert_eq!(word(&gives(ALLOWANCE + 1)), "lane.no_room");
    output(gives(ALLOWANCE));
}
