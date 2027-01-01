use core_gate::core_body::part_b::people::WhoIsIn;
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::rows::store::View;
use core_people::invitation::{Invitation, InvitationState, TABLE_INVITATION};
use core_project::moves::root_id;
use core_project::read::history;
use core_project::{GoalRecord, ProjectId, Revision, Seats, normalized};
use proofs_host::program::{Home, Seat, output, read, text, wait_for};
use proofs_host::projects::Projects;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::process::Output;

type Ran = (Option<i32>, String, String);

const BIND: &str = "people.bind_companion";
const NOVA: [&str; 2] = ["--name", "Nova"];
const REVISE: &str = "held: project.revise";

fn ran(run: Output) -> Ran {
    let [out, err] = [run.stdout, run.stderr].map(|v| String::from_utf8(v).unwrap());
    let word = err
        .split_once(" waits for a yes")
        .or_else(|| err.split_once(": "));
    (
        run.status.code(),
        out,
        word.map_or(&*err, |(word, _)| word).to_owned(),
    )
}

fn step<const N: usize>(home: &Home, who: &Seat, wanted: [&str; N]) -> Ran {
    ran(home.run_as(who, [&["companion"][..], &wanted].concat()))
}

// stdout is a single line with fixed field order, including when the step stops partway.
const CREATED: [bool; 3] = [true, true, true];
const SEATED_AND_BOUND: [bool; 3] = [false, true, true];
const SEATED: [bool; 3] = [false, true, false];
const BOUND: [bool; 3] = [false, false, true];
const STANDS: [bool; 3] = [false, false, false];

fn line(
    companion: Option<PersonId>,
    behind: Option<PersonId>,
    [admitted, seated, bound]: [bool; 3],
) -> String {
    let [companion, behind] = [companion, behind].map(|id| json!(id));
    format!(
        r#"{{"companion":{companion},"admitted":{admitted},"seated":{seated},"behind":{behind},"bound":{bound}}}
"#
    )
}

fn did(agent: PersonId, behind: PersonId, changes: [bool; 3]) -> Ran {
    (
        Some(0),
        line(Some(agent), Some(behind), changes),
        String::new(),
    )
}

fn stopped(agent: Option<PersonId>, admitted: bool, word: &str) -> Ran {
    let progress = line(agent, None, [admitted, false, false]);
    (Some(1), progress, word.to_owned())
}

fn unbound(agent: PersonId, seated: bool, word: &str) -> Ran {
    let progress = line(Some(agent), None, [false, seated, false]);
    (Some(1), progress, word.to_owned())
}

fn seen<T: DeserializeOwned>(home: &Home, verb: &str, args: Value) -> T {
    read(&home.owner_at(&Value::Null, verb, args))
}

fn who_is_in(home: &Home) -> WhoIsIn {
    seen(home, "people.read", Value::Null)
}

fn bound(home: &Home) -> BTreeMap<PersonId, PersonId> {
    who_is_in(home).companion_of.into_iter().collect()
}

fn binds(home: &Home) -> usize {
    home.receipts()
        .into_iter()
        .filter(|one| one["verb"] == BIND && one["end"] == "Applied")
        .count()
}

fn root(home: &Home) -> ProjectId {
    root_id(read(home.first_person()))
}

fn root_lead(home: &Home) -> Option<PersonId> {
    seen(home, "project.read_root_lead", Value::Null)
}

fn root_seats(home: &Home) -> Seats {
    let seats: Option<Seats> = seen(home, "project.read_seats", json!(root(home)));
    seats.expect("the seats of the root project")
}

fn agents(who: &WhoIsIn) -> BTreeMap<PersonId, String> {
    let agents = who
        .people
        .iter()
        .filter(|(_, kind)| *kind == PersonKind::Agent);
    let labels: BTreeMap<_, _> = who.labels.iter().cloned().collect();
    agents.map(|(id, _)| (*id, labels[id].clone())).collect()
}

#[track_caller]
fn nova_leads(home: &Home) -> PersonId {
    let nova = root_lead(home).expect("the root project has a lead");
    let who = who_is_in(home);
    assert_eq!(agents(&who), BTreeMap::from([(nova, "Nova".to_string())]));
    assert_eq!(who.people.len(), 2, "{who:?}");
    let ann: PersonId = read(home.first_person());
    let seats = Seats {
        lead: Some(nova),
        board: vec![ann],
        members: vec![ann, nova],
        parents: vec![],
    };
    assert_eq!(root_seats(home), normalized(&seats));
    nova
}

fn a_goal() -> GoalRecord {
    GoalRecord {
        goal: "a house to live in".to_string(),
        why: None,
    }
}

fn two_owners(effects: &[&str]) -> (Home, Seat, Seat) {
    let home = Home::with(&[]);
    let (device, bea) = (home.owner_key("device"), home.person("Bea"));
    home.owner("grant.make_owner", bea.holder());
    for effect in effects {
        home.always_ask_about(effect);
    }
    (home, device, bea)
}

fn role(home: &Home, name: &str) -> Seat {
    let person = home.person(name);
    home.owner(
        "grant.give_role",
        json!({"holder":person.holder(),"role":name,"reach":"Vault"}),
    );
    person
}

fn single_ask(home: &Home, bea: &Seat, beside: &[Value]) -> Value {
    let (prior, new): (Vec<_>, Vec<_>) = home
        .asks_of(bea)
        .into_iter()
        .partition(|a| beside.contains(a));
    assert_eq!(prior, beside);
    let [ask]: [_; 1] = new.try_into().expect("exactly one new ask");
    ask
}

#[test]
fn a_vault_made_with_a_companion_name_has_that_agent_lead_its_root() {
    let (home, made) = Home::of_a_making(&["--companion", "Nova"]);
    let nova = nova_leads(&home);
    let ann = read(home.first_person());
    let (vault, below) = made.split_once('\n').unwrap();
    assert!(vault.starts_with("made vault "), "{made}");
    assert_eq!(below, did(nova, ann, CREATED).1);
    assert_eq!(bound(&home), BTreeMap::from([(nova, ann)]));
    let device = home.owner_key("device");
    let current = || seen::<Revision>(&home, "project.draft_revision", json!(root(&home))).follows;
    let before = current();
    for wanted in [NOVA, ["--agent", &nova.0.to_hex()]] {
        assert_eq!(step(&home, &device, wanted), did(nova, ann, STANDS));
    }
    assert_eq!((nova_leads(&home), current()), (nova, before));
}

// host init on macOS installs a launchd job in the user's real session.
#[cfg(not(target_os = "macos"))]
#[test]
fn host_init_seats_the_companion_once() {
    use core_gate::core_body::part_a::project::Nothing;
    use proofs_host::{Opening, decode, open, owner_call, program::said};

    let home = Home::with(&[]);
    let init = |name| home.run(["host", "init", "--companion", name]);
    let made = said(init("Vera"));
    let vault = home.file("home/.oneiron/default");
    let mut host = open(Opening::on_this_machine(
        vault.join("data"),
        vault.join("keys"),
    ));
    let (lead, _) = owner_call(&mut host, "lead", "project.read_root_lead", &Nothing);
    let (who, _) = owner_call(&mut host, "who", "people.read", &());
    let first = host.gate().first_person();
    host.close();
    let vera = decode::<Option<PersonId>>(&lead).expect("the root project has a lead");
    assert_eq!(
        agents(&decode(&who)),
        BTreeMap::from([(vera, "Vera".to_string())])
    );
    let mut lines = made
        .split_inclusive('\n')
        .skip_while(|line| !line.starts_with("made vault "));
    let told = did(vera, first.unwrap(), CREATED).1;
    assert_eq!(lines.nth(1), Some(&*told));

    let (code, _, word) = ran(init("Nova"));
    assert_eq!((code, &*word), (Some(2), "companion.usage"));
}

#[test]
fn a_vault_made_with_no_name_stands_as_today_and_the_step_later_gives_the_same_state() {
    let (home, made) = Home::of_a_making(&[]);
    assert!(
        made.starts_with("made vault ") && made.lines().count() == 1,
        "{made}"
    );
    let ann: PersonId = read(home.first_person());
    assert_eq!(who_is_in(&home).people, [(ann, PersonKind::Human)]);
    let alone = Seats {
        board: vec![ann],
        members: vec![ann],
        ..Seats::default()
    };
    assert_eq!((root_lead(&home), root_seats(&home)), (None, alone));

    let later = step(&home, &home.owner_key("device"), NOVA);
    assert_eq!(later, did(nova_leads(&home), ann, CREATED));
}

#[test]
fn the_step_naming_a_child_projects_member_seats_it_at_the_root_and_keeps_its_seat_below() {
    let home = Projects::with(&[]);
    let [lead, agent] = ["lead", "Nova"].map(|name| home.stand_in(name));
    let nova: PersonId = read(&agent.id);
    let child = home.starts("the house", "a house to live in", &lead, &[&home.root()]);
    output(home.revises(&home.device, &child, |next| next.seats.members.push(nova)));
    let below = || home.owner_at(&child.place, "project.read_seats", child.id.clone());
    let before = below();
    assert!(
        before["members"].as_array().unwrap().contains(&agent.id),
        "{before}"
    );

    let ran = step(&home, &home.device, ["--agent", text(&agent.id)]);
    let ann: PersonId = read(home.first_person());
    assert_eq!(ran, did(nova, ann, SEATED_AND_BOUND));
    assert_eq!(root_lead(&home), Some(nova));
    assert!(root_seats(&home).members.contains(&nova));
    assert_eq!(below(), before);
}

#[test]
fn the_step_with_another_agent_changes_the_lead_and_keeps_the_old_one_whole() {
    let mut home = Home::with(&["notes"]);
    let (old, device) = (home.seat("Nova"), home.owner_key("device"));
    home.member(&old);
    home.note_by(&old, "observation", "the kettle", "It is blue.", &[]);
    let written = home.by(&old, "notes.list", json!({}));
    assert_eq!(written.as_array().unwrap().len(), 1, "{written}");

    let nova: PersonId = read(&old.id);
    let ann: PersonId = read(home.first_person());
    assert_eq!(step(&home, &device, NOVA), did(nova, ann, SEATED_AND_BOUND));
    assert_eq!(nova_leads(&home), nova);
    let changed = step(&home, &device, ["--name", "Vera"]);
    let vera = root_lead(&home).unwrap();
    assert_eq!(changed, did(vera, ann, CREATED));

    let both = [(nova, "Nova"), (vera, "Vera")].map(|(id, name)| (id, name.to_string()));
    assert_eq!(agents(&who_is_in(&home)), BTreeMap::from(both));
    assert!(root_seats(&home).members.contains(&nova));
    assert_eq!(home.by(&old, "notes.list", json!({})), written);

    home.stop();
    let rows = home.machine.closed_store();
    let told = history(&rows.snapshot(), root(&home));
    let led_by = |agent| {
        told.iter()
            .find(|one| one.body.seats.lead == Some(agent))
            .unwrap()
    };
    assert_eq!(led_by(vera).body.follows, Some(led_by(nova).id()));
}

#[test]
fn a_caller_outside_the_board_is_held_or_refused_and_nothing_half_done_is_left() {
    let mut home = Home::with(&[]);
    let agent = home.seat("Nova");
    let nova: PersonId = read(&agent.id);
    let [member, admin] = ["member", "admin"].map(|name| role(&home, name));
    let before = (who_is_in(&home), root_seats(&home));

    let by_id = ["--agent", text(&agent.id)];
    let run = || step(&home, &member, by_id);
    let held = stopped(Some(nova), false, "held: project.revise");
    assert_eq!([run(), run()], [held.clone(), held]);
    home.answer_as(&admin, "Deny");

    let refused = stopped(Some(nova), false, "project.holds_no_seat");
    assert_eq!(step(&home, &admin, by_id), refused);

    for caller in [&member, &admin] {
        let refused = stopped(None, false, "grant.missing_power");
        assert_eq!(step(&home, caller, ["--name", "Vera"]), refused);
    }
    assert_eq!((who_is_in(&home), root_seats(&home)), before);

    home.stop();
    let rows = home.machine.closed_store();
    let invited = rows.snapshot().scan(&TABLE_INVITATION, b"");
    let states = invited
        .iter()
        .map(|(_, row)| row.read_in_form::<Invitation>().unwrap().state);
    let not_in: Vec<_> = states
        .filter(|state| *state != InvitationState::Accepted)
        .collect();
    assert_eq!(not_in, [InvitationState::Withdrawn]);
}

#[test]
fn rerunning_resumes_the_invitation_acceptance_seating_and_binding() {
    let (home, device, bea) = two_owners(&["people.roster", "project.seats"]);
    let run = || step(&home, &device, NOVA);
    let held = stopped(None, false, "held: people.invite");
    assert_eq!([run(), run()], [held.clone(), held]);
    home.answer_as(&bea, "ApproveOnce");
    let after = wait_for("the invitation", || {
        Some(run()).filter(|r| r.2 != "held: people.invite")
    });
    assert_eq!(after, stopped(None, false, "held: people.accept"));
    assert!(agents(&who_is_in(&home)).is_empty());
    let lift = |effect: &str| {
        let about = read(&json!({"Effect":effect}));
        home.mode(about, read(&json!("Everyone")), read(&json!("NeverAsk")));
    };
    lift("people.roster");
    let attempts = [run(), run()];
    let people = agents(&who_is_in(&home));
    let nova = *people.keys().next().unwrap();
    assert_eq!(people, BTreeMap::from([(nova, "Nova".into())]));
    assert_eq!(
        attempts,
        [true, false].map(|new| stopped(Some(nova), new, REVISE))
    );
    assert_eq!(root_lead(&home), None);
    lift("project.seats");
    let ann = read(home.first_person());
    assert_eq!(
        [run(), run()],
        [SEATED_AND_BOUND, STANDS].map(|change| did(nova, ann, change))
    );
    assert_eq!(
        (agents(&who_is_in(&home)), root_lead(&home)),
        (people, Some(nova))
    );
    assert!(home.asks_of(&bea).is_empty());
}

#[test]
fn rerunning_protects_other_held_revisions_even_after_a_denial() {
    for deny in [false, true] {
        let (home, device, bea) = two_owners(&["project.seats"]);
        let told = home.revises(&device, &home.root_project(), |next| {
            next.goal = Some(a_goal())
        });
        assert_eq!(told["result"]["answer"], "held", "{told}");
        let goal = [single_ask(&home, &bea, &[])];
        let seating = |beside: &[Value]| {
            let (code, _, word) = step(&home, &device, NOVA);
            assert_eq!((code, &*word), (Some(1), REVISE));
            single_ask(&home, &bea, beside)
        };
        if deny {
            home.answer_ask_as(&bea, &seating(&goal), "Deny");
            assert_eq!(home.asks_of(&bea), goal);
            seating(&goal);
            continue;
        }
        for _ in 0..3 {
            seating(&goal);
        }
        home.answer_ask_as(&bea, &goal[0], "ApproveOnce");
        let revision = || seen::<Revision>(&home, "project.draft_revision", json!(root(&home)));
        wait_for("the goal", || revision().goal);
        home.answer_ask_as(&bea, &seating(&[]), "ApproveOnce");
        let nova = wait_for("the companion's seat", || root_lead(&home));
        assert_eq!(
            agents(&who_is_in(&home)),
            BTreeMap::from([(nova, "Nova".into())])
        );
        assert_eq!(revision().goal, Some(a_goal()));
    }
}

#[test]
fn invalid_names_ids_and_conflicting_arguments_do_nothing() {
    let home = Home::with(&[]);
    let device = home.owner_key("device");
    let ann = text(home.first_person());
    let usage = |words: &[&str]| {
        let args = [&["companion"][..], words].concat();
        assert_eq!(
            ran(home.run_as(&device, args)),
            (Some(2), String::new(), "companion.usage".into()),
            "{words:?}"
        );
    };
    let before = who_is_in(&home);
    for words in [
        &["--behind", ann][..],
        &["--name", "Nova", "--behind"],
        &["--name", "Nova", "--behind", "Ann"],
        &["--name", "--behind", ann],
        &["--behind", ann, "--name", "Nova", "--behind", ann],
    ] {
        usage(words);
    }
    assert_eq!(who_is_in(&home), before);
    let [nova, other] = ["Nova", "Other"].map(|name| home.seat(name));
    home.owner("people.rename", json!({"person":other.id,"label":"Nova"}));
    let before = (who_is_in(&home), root_seats(&home));
    for words in [
        &[][..],
        &["--name", "Nova", "--agent", text(&nova.id)],
        &["--name"],
        &["--name", " "],
        &["--agent", "Nova"],
        &["--agent", ann],
    ] {
        usage(words);
    }
    let ambiguous = (Some(2), String::new(), "companion.name_not_one".into());
    assert_eq!(step(&home, &device, NOVA), ambiguous);
    assert_eq!((who_is_in(&home), root_seats(&home)), before);
    let [data, keys] = ["new/data", "new/keys"].map(|p| home.file(p).display().to_string());
    for more in [&["--companion"][..], &["--companion", "Nova", "--joining"]] {
        let words = [&["make", &data, &keys][..], more].concat();
        assert_eq!(
            ran(home.run(&words)),
            (Some(2), String::new(), "companion.usage".into())
        );
    }
    assert_eq!(
        home.run(["make", &data, &keys, "--companion", "Nova", "--behind", ann])
            .status
            .code(),
        Some(2)
    );
    assert!(!home.file("new").exists());
}
#[test]
fn the_step_binds_its_agent_to_the_caller_and_running_it_again_makes_no_second_call() {
    let mut home = Home::with(&[]);
    let (agent, device) = (home.seat("Nova"), home.owner_key("device"));
    let [nova, ann]: [PersonId; 2] = [&agent.id, home.first_person()].map(read);
    for change in [SEATED_AND_BOUND, STANDS] {
        let run = step(&home, &device, NOVA);
        assert_eq!(run, did(nova, ann, change));
    }
    assert_eq!(bound(&home), BTreeMap::from([(nova, ann)]));
    assert_eq!(binds(&home), 1);

    home.stop();
    let told = home.calls().into_iter().filter(|call| call.verb == BIND);
    assert_eq!(told.count(), 1);
}

#[test]
fn the_step_with_behind_binds_the_agent_to_the_person_named() {
    let home = Home::with(&[]);
    let (device, person) = (home.owner_key("device"), home.person("Bea"));
    let [ann, bea]: [PersonId; 2] = [home.first_person(), &person.id].map(read);
    let run = |behind: PersonId| {
        let behind = behind.0.to_hex();
        step(&home, &device, ["--behind", &behind, "--name", "Nova"])
    };
    let behind = ["--name", "Nova", "--behind", text(&person.id)];
    let first = step(&home, &device, behind);
    let nova = root_lead(&home).unwrap();
    assert_eq!(first, did(nova, bea, CREATED));
    assert_eq!(bound(&home), BTreeMap::from([(nova, bea)]));

    for (behind, changed) in [(ann, BOUND), (bea, BOUND), (bea, STANDS)] {
        assert_eq!(run(behind), did(nova, behind, changed));
        assert_eq!(bound(&home), BTreeMap::from([(nova, behind)]));
    }
    assert_eq!(binds(&home), 3);

    let changed = step(&home, &device, ["--name", "Vera"]);
    let vera = root_lead(&home).unwrap();
    assert_eq!(changed, did(vera, ann, CREATED));
    assert_eq!(bound(&home), BTreeMap::from([(nova, bea), (vera, ann)]));
}

#[test]
fn an_agent_bound_to_another_keeps_its_person_when_the_call_names_none() {
    let home = Home::with(&[]);
    let (agent, device) = (home.seat("Nova"), home.owner_key("device"));
    let (person, admin) = (home.person("Bea"), role(&home, "admin"));
    let [nova, bea]: [PersonId; 2] = [&agent.id, &person.id].map(read);
    home.owner(BIND, json!({"agent": agent.id, "behind": person.id}));

    let (code, printed, word) = step(&home, &admin, ["--agent", text(&agent.id)]);
    assert_eq!((code, &*word), (Some(1), "project.holds_no_seat"));
    assert_eq!(printed, did(nova, bea, STANDS).1);

    for change in [SEATED, STANDS] {
        let run = step(&home, &device, NOVA);
        assert_eq!(run, did(nova, bea, change));
    }
    assert_eq!(bound(&home), BTreeMap::from([(nova, bea)]));
    assert_eq!(binds(&home), 1);
}

#[test]
fn a_bind_the_caller_may_not_make_is_told_by_the_landed_word_and_the_seat_stands() {
    let home = Home::with(&[]);
    let (agent, device) = (home.seat("Nova"), home.owner_key("device"));
    let (person, admin) = (home.person("Bea"), role(&home, "admin"));
    let [nova, bea, caller]: [PersonId; 3] = [&agent, &person, &admin].map(|seat| read(&seat.id));

    output(home.revises(&device, &home.root_project(), |next| {
        next.seats.board.push(caller)
    }));

    let run = || step(&home, &admin, ["--agent", text(&agent.id)]);
    let refused = |seated| unbound(nova, seated, "people.may_not_bind_companion");
    assert_eq!([run(), run()], [refused(true), refused(false)]);
    assert_eq!(root_lead(&home), Some(nova));
    assert_eq!(bound(&home), BTreeMap::new());

    let power = json!({
        "holder": admin.holder(), "role": null, "powers": [BIND], "reach": "Vault",
        "kind": "Ordinary", "line_maxima": {}, "widens": null,
    });
    home.owner("grant.give", power);
    assert_eq!(run(), did(nova, caller, BOUND));
    let to_bea = ["--agent", text(&agent.id), "--behind", text(&person.id)];
    let named = step(&home, &admin, to_bea);
    assert_eq!(named, did(nova, bea, BOUND));
}

#[test]
fn a_step_stopped_before_its_bind_is_finished_by_running_it_again() {
    let (home, device, bea) = two_owners(&["project.seats"]);
    let run = || step(&home, &device, NOVA);

    let first = run();
    home.answer_as(&bea, "ApproveOnce");
    let nova = wait_for("the companion's seat", || root_lead(&home));
    assert_eq!(first, stopped(Some(nova), true, "held: project.revise"));
    assert_eq!(bound(&home), BTreeMap::new());

    let ann: PersonId = read(home.first_person());
    let finished = [BOUND, STANDS].map(|what| did(nova, ann, what));
    assert_eq!([run(), run()], finished);
    assert_eq!(bound(&home), BTreeMap::from([(nova, ann)]));
}

#[test]
fn running_the_step_again_with_a_held_bind_leaves_one_ask_and_withdraws_nothing_else() {
    let home = Home::with(&[]);
    let (agent, device) = (home.seat("Nova"), home.owner_key("device"));
    let person = home.person("Bea");
    let [nova, bea]: [PersonId; 2] = [&agent.id, &person.id].map(read);
    home.owner("grant.make_owner", person.holder());
    home.always_ask_about("people.roster");

    let own = json!({"agent": agent.id, "behind": person.id});
    let told = home.call_as(&device, &Value::Null, BIND, own);
    assert_eq!(told["result"]["answer"], "held", "{told}");
    let own: [Value; 1] = home.asks_of(&person).try_into().expect("one ask");
    let the_steps = || single_ask(&home, &person, &own);
    let run = || step(&home, &device, NOVA);
    let held = |seated| unbound(nova, seated, "held: people.bind_companion");
    for seated in [true, false, false] {
        assert_eq!(run(), held(seated));
        the_steps();
    }

    home.answer_ask_as(&person, &the_steps(), "Deny");
    assert_eq!(home.asks_of(&person), own);
    assert_eq!(run(), held(false));
    the_steps();

    let to_bea = ["--name", "Nova", "--behind", text(&person.id)];
    assert_eq!(step(&home, &device, to_bea), held(false));
    home.answer_ask_as(&person, &the_steps(), "ApproveOnce");
    let behind = wait_for("who is behind it", || bound(&home).get(&nova).copied());
    assert_eq!(behind, bea);
    let done = did(nova, bea, STANDS);
    assert_eq!(step(&home, &device, to_bea), done);
    assert_eq!(home.asks_of(&person), own);
}
