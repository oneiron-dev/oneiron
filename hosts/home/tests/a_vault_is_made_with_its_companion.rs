//! A vault's companion is the agent that leads its root project, and it has a person behind it. `oneiron make` and
//! `oneiron host init` name one for the vault they make (`--companion <name>`), and `oneiron --as <folder> companion`
//! names one at any later time: the real program, each time on a vault in a private folder.

use core_gate::core_body::part_a::project::Nothing;
use core_gate::core_body::part_b::people::WhoIsIn;
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::rows::store::View;
use core_people::invitation::{Invitation, InvitationState, TABLE_INVITATION};
use core_project::moves::root_id;
use core_project::read::history;
use core_project::{GoalRecord, ProjectId, Revision, Seats, normalized};
use proofs_host::program::{Home, Seat, output, read, said, text, wait_for};
use proofs_host::projects::Projects;
use proofs_host::{Opening, decode, open, owner_call};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::process::Output;

/// How a run of the program ended: its exit code, what it printed, and the word its standard error begins with.
type Ran = (Option<i32>, String, String);

/// The act that puts a person behind an agent.
const BIND: &str = "people.bind_companion";

fn ran(run: Output) -> Ran {
    let [printed, why] = [run.stdout, run.stderr].map(|text| String::from_utf8(text).unwrap());
    // `<word>: <why>`, or `held: <verb> waits for a yes, ...`.
    let word = why
        .split_once(" waits for a yes")
        .or_else(|| why.split_once(": "));
    let word = word.map_or(why.clone(), |(word, _)| word.to_string());
    (run.status.code(), printed, word)
}

/// One run of the step by the one whose key is in the seat's folder.
fn step<const N: usize>(home: &Home, who: &Seat, wanted: [&str; N]) -> Ran {
    ran(home.run_as(who, [&["companion"][..], &wanted].concat()))
}

/// The one line that a run of the step prints.
fn line(
    companion: Option<PersonId>,
    admitted: bool,
    seated: bool,
    behind: Option<PersonId>,
    bound: bool,
) -> String {
    let [companion, behind] = [companion, behind].map(|person| json!(person));
    format!(
        "{{\"companion\":{companion},\"admitted\":{admitted},\"seated\":{seated},\
         \"behind\":{behind},\"bound\":{bound}}}\n"
    )
}

/// The step came to its end.
fn did(companion: PersonId, admitted: bool, seated: bool, behind: PersonId, bound: bool) -> Ran {
    (
        Some(0),
        line(Some(companion), admitted, seated, Some(behind), bound),
        String::new(),
    )
}

/// The step stopped before it seated the companion, at this word of the vault's.
fn stopped(companion: Option<PersonId>, admitted: bool, word: &str) -> Ran {
    let line = line(companion, admitted, false, None, false);
    (Some(1), line, word.to_string())
}

/// The step stopped at its bind, at this word of the vault's: the agent was in, and nobody is behind it.
fn unbound(companion: PersonId, seated: bool, word: &str) -> Ran {
    let line = line(Some(companion), false, seated, None, false);
    (Some(1), line, word.to_string())
}

/// What a read of the vault as a whole shows the Owner.
fn seen<T: DeserializeOwned>(home: &Home, verb: &str, args: Value) -> T {
    read(&home.owner_at(&Value::Null, verb, args))
}

fn who_is_in(home: &Home) -> WhoIsIn {
    seen(home, "people.read", Value::Null)
}

/// The agents that are bound, each with the person behind it.
fn bound(home: &Home) -> BTreeMap<PersonId, PersonId> {
    who_is_in(home).companion_of.into_iter().collect()
}

/// How many binds the vault's record has. A call told again is given its first answer and leaves no other.
fn binds(home: &Home) -> usize {
    let ever = json!({"from": 0, "to": 9_999_999_999_999_u64, "after": null});
    let page: Value = seen(home, "vault.receipts", ever);
    assert!(page["next"].is_null(), "one page has them all");
    let receipts = page["receipts"].as_array().unwrap().iter();
    receipts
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

/// The agents in, each with its name.
fn agents(who: &WhoIsIn) -> BTreeMap<PersonId, String> {
    let agents = who
        .people
        .iter()
        .filter(|(_, kind)| *kind == PersonKind::Agent);
    let labels: BTreeMap<_, _> = who.labels.iter().cloned().collect();
    agents.map(|(id, _)| (*id, labels[id].clone())).collect()
}

/// The vault has its companion: beside Ann an agent named Nova is in, and nobody else. It leads the root project as a
/// member, and the other seats are as the vault's making left them.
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

/// A vault whose two Owners are each asked before the other revises the root project. A revision of Ann's that is no
/// part of the step waits for Bea: it gives the project [`a_goal`]. Ann's device, Bea, and that ask.
fn a_goal_waits_for_bea() -> (Home, Seat, Seat, [Value; 1]) {
    let home = Home::with(&[]);
    let (device, bea) = (home.owner_key("device"), home.person("Bea"));
    home.owner("grant.make_owner", bea.holder());
    home.always_ask_about("project.seats");
    let told = home.revises(&device, &home.root_project(), |next| {
        next.goal = Some(a_goal())
    });
    assert_eq!(told["result"]["answer"], "held", "{told}");
    let goal: [Value; 1] = home.asks_of(&bea).try_into().expect("one ask");
    (home, device, bea, goal)
}

/// Ann runs the step, and it is held. What waits for Bea then is every ask `beside` the step's own, as it was, and one
/// ask for the seating: this one.
#[track_caller]
fn asks_for_the_seating(home: &Home, ann: &Seat, bea: &Seat, beside: &[Value]) -> Value {
    let (_, _, word) = step(home, ann, ["--name", "Nova"]);
    assert_eq!(word, "held: project.revise");
    let asks = home.asks_of(bea).into_iter();
    let (stand, seating): (Vec<_>, Vec<_>) = asks.partition(|ask| beside.contains(ask));
    assert_eq!(stand, beside, "beside {seating:?}");
    let [seating]: [Value; 1] = seating.try_into().expect("one ask for the seating");
    seating
}

#[test]
fn a_vault_made_with_a_companion_name_has_that_agent_lead_its_root() {
    let (home, made) = Home::of_a_making(&["--companion", "Nova"]);
    let nova = nova_leads(&home);
    let ann: PersonId = read(home.first_person());
    let (vault, below) = made.split_once('\n').unwrap();
    assert!(vault.starts_with("made vault "), "{made}");
    assert_eq!(below, line(Some(nova), true, true, Some(ann), true));

    // On macOS `host init` hands the vault's job to the launchd of whoever runs it, which no test may do.
    if cfg!(target_os = "macos") {
        return;
    }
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
    let told = line(Some(vera), true, true, first, true);
    assert_eq!(lines.nth(1), Some(&*told));
    // Run again it keeps that vault and makes none: it says that it named no companion.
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

    let later = step(&home, &home.owner_key("device"), ["--name", "Nova"]);
    assert_eq!(later, did(nova_leads(&home), true, true, ann, true));
}

#[test]
fn the_step_naming_the_agent_that_already_leads_does_only_what_is_missing() {
    let (home, _) = Home::of_a_making(&["--companion", "Nova"]);
    let (nova, device) = (nova_leads(&home), home.owner_key("device"));
    let ann: PersonId = read(home.first_person());
    let in_force = || -> Value {
        let next: Value = seen(&home, "project.draft_revision", json!(root(&home)));
        next["follows"].clone()
    };
    let before = in_force();
    for wanted in [["--name", "Nova"], ["--agent", &nova.0.to_hex()]] {
        let done = did(nova, false, false, ann, false);
        assert_eq!(step(&home, &device, wanted), done);
    }
    assert_eq!((nova_leads(&home), in_force()), (nova, before));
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
    assert_eq!(ran, did(nova, false, true, ann, true));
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
    assert_eq!(
        step(&home, &device, ["--name", "Nova"]),
        did(nova, false, true, ann, true)
    );
    assert_eq!(nova_leads(&home), nova);
    let changed = step(&home, &device, ["--name", "Vera"]);
    let vera = root_lead(&home).unwrap();
    assert_eq!(changed, did(vera, true, true, ann, true));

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
    let [member, admin] = ["member", "admin"].map(|role| {
        let person = home.person(role);
        let given = json!({"holder": person.holder(), "role": role, "reach": "Vault"});
        home.owner("grant.give_role", given);
        person
    });
    let before = (who_is_in(&home), root_seats(&home));

    // An admin is asked before a member's change of these seats, once for both runs, and says no.
    let by_id = ["--agent", text(&agent.id)];
    let run = || step(&home, &member, by_id);
    let held = stopped(Some(nova), false, "held: project.revise");
    assert_eq!([run(), run()], [held.clone(), held]);
    home.answer_as(&admin, "Deny");
    // Nobody is asked before the admin's own, but an admin is not on the board.
    let refused = stopped(Some(nova), false, "project.holds_no_seat");
    assert_eq!(step(&home, &admin, by_id), refused);
    // A member may invite nobody. An admin may, but not accept for the one invited.
    for caller in [&member, &admin] {
        let refused = stopped(None, false, "grant.missing_power");
        assert_eq!(step(&home, caller, ["--name", "Vera"]), refused);
    }
    assert_eq!((who_is_in(&home), root_seats(&home)), before);

    // The invitation the admin made is taken back.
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
fn a_step_stopped_between_its_parts_is_told_truly_and_finished_by_running_it_again() {
    let home = Home::with(&[]);
    let (device, bea) = (home.owner_key("device"), home.person("Bea"));
    home.owner("grant.make_owner", bea.holder());
    let run = || step(&home, &device, ["--name", "Nova"]);
    let [invite, accept, revise] =
        ["people.invite", "people.accept", "project.revise"].map(|verb| format!("held: {verb}"));

    // Each Owner's act of these two effects waits for the other's yes. One ask of Ann's stands, however often she runs
    // the command.
    let rules = ["people.roster", "project.seats"];
    rules
        .iter()
        .for_each(|effect| home.always_ask_about(effect));
    let held = stopped(None, false, &invite);
    assert_eq!([run(), run()], [held.clone(), held]);
    home.answer_as(&bea, "ApproveOnce");
    let after_the_yes = wait_for("the invitation", || {
        Some(run()).filter(|(_, _, word)| *word != invite)
    });
    assert_eq!(after_the_yes, stopped(None, false, &accept));
    assert_eq!(agents(&who_is_in(&home)), BTreeMap::new());

    // Ann lifts the first rule while Bea is still asked. The agent is let in and has no seat yet: the reads say so,
    // and no run lets in another.
    let lifts = |effect: &str| {
        let [about, whom, mode] = [
            json!({"Effect": effect}),
            json!("Everyone"),
            json!("NeverAsk"),
        ];
        home.mode(read(&about), read(&whom), read(&mode));
    };
    lifts(rules[0]);
    let runs = [run(), run()];
    let in_it = agents(&who_is_in(&home));
    let nova = *in_it.keys().next().expect("an agent is in");
    assert_eq!(in_it, BTreeMap::from([(nova, "Nova".to_string())]));
    assert_eq!(
        runs,
        [true, false].map(|admitted| stopped(Some(nova), admitted, &revise))
    );
    assert_eq!(root_lead(&home), None);

    // The second rule lifted, the same command seats the agent, and then has nothing left to do. Nobody is asked any
    // more.
    lifts(rules[1]);
    let ann: PersonId = read(home.first_person());
    assert_eq!(
        [run(), run()],
        [true, false].map(|first| did(nova, false, first, ann, first))
    );
    assert_eq!(
        (agents(&who_is_in(&home)), root_lead(&home)),
        (in_it, Some(nova))
    );
    let asks = home.call_as(&bea, &Value::Null, "checkin.open_asks", Value::Null);
    assert_eq!(output(asks), json!([]));
}

#[test]
fn running_the_step_again_leaves_the_callers_other_held_revision_of_the_root_standing() {
    let (home, device, bea, goal) = a_goal_waits_for_bea();
    for _ in 0..3 {
        asks_for_the_seating(&home, &device, &bea, &goal);
    }

    // Bea's yes to the goal revises the project, and the seating that waits follows the revision before. The next run
    // asks for it on the one in force, in place of its own ask: Bea's yes to that seats Nova and keeps the goal.
    home.answer_ask_as(&bea, &goal[0], "ApproveOnce");
    let in_force = || seen::<Revision>(&home, "project.draft_revision", json!(root(&home)));
    wait_for("the goal", || in_force().goal);
    let seating = asks_for_the_seating(&home, &device, &bea, &[]);
    home.answer_ask_as(&bea, &seating, "ApproveOnce");
    let nova = wait_for("the companion's seat", || root_lead(&home));
    let in_it = BTreeMap::from([(nova, "Nova".to_string())]);
    assert_eq!(agents(&who_is_in(&home)), in_it);
    assert_eq!(in_force().goal, Some(a_goal()));
}

#[test]
fn after_a_denied_seating_running_the_step_again_withdraws_nothing_of_the_callers() {
    let (home, device, bea, goal) = a_goal_waits_for_bea();
    let denied = asks_for_the_seating(&home, &device, &bea, &goal);
    home.answer_ask_as(&bea, &denied, "Deny");
    assert_eq!(home.asks_of(&bea), goal);
    asks_for_the_seating(&home, &device, &bea, &goal);
}

#[test]
fn a_call_that_names_not_one_companion_ends_in_the_commands_own_words_and_does_nothing() {
    let home = Home::with(&[]);
    let device = home.owner_key("device");
    let [nova, other] = ["Nova", "Other"].map(|name| home.seat(name));
    home.owner(
        "people.rename",
        json!({"person": other.id, "label": "Nova"}),
    );
    let before = (who_is_in(&home), root_seats(&home));
    let own = |word: &str| (Some(2), String::new(), word.to_string());

    let (nova, ann) = (text(&nova.id), text(home.first_person()));
    let not_one: [&[&str]; 6] = [
        &[],
        &["--name", "Nova", "--agent", nova],
        &["--name"],
        &["--name", " "],
        &["--agent", "Nova"],
        &["--agent", ann],
    ];
    for words in not_one {
        let words = [&["companion"][..], words].concat();
        assert_eq!(
            ran(home.run_as(&device, &words)),
            own("companion.usage"),
            "{words:?}"
        );
    }
    assert_eq!(
        step(&home, &device, ["--name", "Nova"]),
        own("companion.name_not_one")
    );
    assert_eq!((who_is_in(&home), root_seats(&home)), before);

    // A making told no name makes nothing, nor does one of a copy that joins a vault, which has no root of its own.
    let [data, keys] = ["new/data", "new/keys"].map(|at| home.file(at).display().to_string());
    for more in [&["--companion"][..], &["--companion", "Nova", "--joining"]] {
        let words = [&["make", &data, &keys][..], more].concat();
        assert_eq!(ran(home.run(&words)), own("companion.usage"), "{words:?}");
    }
    assert!(!home.file("new").exists());
}

#[test]
fn a_vault_made_with_a_companion_name_has_its_first_owner_behind_the_agent() {
    let (home, _) = Home::of_a_making(&["--companion", "Nova"]);
    let (nova, ann) = (nova_leads(&home), read(home.first_person()));
    assert_eq!(bound(&home), BTreeMap::from([(nova, ann)]));
}

#[test]
fn the_step_binds_its_agent_to_the_caller_and_running_it_again_makes_no_second_call() {
    let mut home = Home::with(&[]);
    let (agent, device) = (home.seat("Nova"), home.owner_key("device"));
    let [nova, ann]: [PersonId; 2] = [&agent.id, home.first_person()].map(read);
    for first in [true, false] {
        let run = step(&home, &device, ["--name", "Nova"]);
        assert_eq!(run, did(nova, false, first, ann, first));
    }
    assert_eq!(bound(&home), BTreeMap::from([(nova, ann)]));
    assert_eq!(binds(&home), 1);

    // The second run did not tell the first one's call again either.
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
    let first = run(bea);
    let nova = root_lead(&home).unwrap();
    assert_eq!(first, did(nova, true, true, bea, true));
    assert_eq!(bound(&home), BTreeMap::from([(nova, bea)]));

    // To the caller, and back to Bea: a bind of its own each time, though the first run made that one before.
    for (behind, changed) in [(ann, true), (bea, true), (bea, false)] {
        assert_eq!(run(behind), did(nova, false, false, behind, changed));
        assert_eq!(bound(&home), BTreeMap::from([(nova, behind)]));
    }
    assert_eq!(binds(&home), 3);
}

#[test]
fn an_agent_bound_to_another_keeps_its_person_when_the_call_names_none() {
    let home = Home::with(&[]);
    let (agent, device) = (home.seat("Nova"), home.owner_key("device"));
    let [person, admin] = ["Bea", "admin"].map(|name| home.person(name));
    let [nova, bea]: [PersonId; 2] = [&agent.id, &person.id].map(read);
    home.owner(BIND, json!({"agent": agent.id, "behind": person.id}));

    // The line says who is behind the agent also where the step stops before its bind.
    let given = json!({"holder": admin.holder(), "role": "admin", "reach": "Vault"});
    home.owner("grant.give_role", given);
    let (code, printed, word) = step(&home, &admin, ["--agent", text(&agent.id)]);
    assert_eq!((code, &*word), (Some(1), "project.holds_no_seat"));
    assert_eq!(printed, line(Some(nova), false, false, Some(bea), false));

    for seated in [true, false] {
        let run = step(&home, &device, ["--name", "Nova"]);
        assert_eq!(run, did(nova, false, seated, bea, false));
    }
    assert_eq!(bound(&home), BTreeMap::from([(nova, bea)]));
    assert_eq!(binds(&home), 1);
}

#[test]
fn the_step_with_another_agent_binds_the_new_one_and_the_old_one_keeps_its_person() {
    let home = Home::with(&[]);
    let (device, person) = (home.owner_key("device"), home.person("Bea"));
    let [ann, bea]: [PersonId; 2] = [home.first_person(), &person.id].map(read);
    let behind = ["--name", "Nova", "--behind", text(&person.id)];
    let first = step(&home, &device, behind);
    let nova = root_lead(&home).unwrap();
    assert_eq!(first, did(nova, true, true, bea, true));

    let changed = step(&home, &device, ["--name", "Vera"]);
    let vera = root_lead(&home).unwrap();
    assert_eq!(changed, did(vera, true, true, ann, true));
    assert_eq!(bound(&home), BTreeMap::from([(nova, bea), (vera, ann)]));
}

#[test]
fn a_bind_the_caller_may_not_make_is_told_by_the_landed_word_and_the_seat_stands() {
    let home = Home::with(&[]);
    let (agent, device) = (home.seat("Nova"), home.owner_key("device"));
    let [person, admin] = ["Bea", "admin"].map(|name| home.person(name));
    let [nova, bea, caller]: [PersonId; 3] = [&agent, &person, &admin].map(|seat| read(&seat.id));
    let given = json!({"holder": admin.holder(), "role": "admin", "reach": "Vault"});
    home.owner("grant.give_role", given);
    output(home.revises(&device, &home.root_project(), |next| {
        next.seats.board.push(caller)
    }));

    // An admin on the root's board seats the agent. Ann brought it in, so the bind is not the admin's to make.
    let run = || step(&home, &admin, ["--agent", text(&agent.id)]);
    let refused = |seated| unbound(nova, seated, "people.may_not_bind_companion");
    assert_eq!([run(), run()], [refused(true), refused(false)]);
    assert_eq!(root_lead(&home), Some(nova));
    assert_eq!(bound(&home), BTreeMap::new());

    // Given the power, the admin is the caller who may: the same command binds it, and to another who is named.
    let power = json!({
        "holder": admin.holder(), "role": null, "powers": [BIND], "reach": "Vault",
        "kind": "Ordinary", "line_maxima": {}, "widens": null,
    });
    home.owner("grant.give", power);
    assert_eq!(run(), did(nova, false, false, caller, true));
    let to_bea = ["--agent", text(&agent.id), "--behind", text(&person.id)];
    let named = step(&home, &admin, to_bea);
    assert_eq!(named, did(nova, false, false, bea, true));
}

#[test]
fn a_step_stopped_before_its_bind_is_finished_by_running_it_again() {
    let home = Home::with(&[]);
    let (device, bea) = (home.owner_key("device"), home.person("Bea"));
    home.owner("grant.make_owner", bea.holder());
    home.always_ask_about("project.seats");
    let run = || step(&home, &device, ["--name", "Nova"]);

    // The seating waits for Bea. Her yes seats the agent, and nobody is behind it yet.
    let first = run();
    home.answer_as(&bea, "ApproveOnce");
    let nova = wait_for("the companion's seat", || root_lead(&home));
    assert_eq!(first, stopped(Some(nova), true, "held: project.revise"));
    assert_eq!(bound(&home), BTreeMap::new());

    let ann: PersonId = read(home.first_person());
    let finished = [true, false].map(|bound| did(nova, false, false, ann, bound));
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
    // A bind of Ann's own, of the same agent, waits for Bea too: no run of the step may take it back.
    let own = json!({"agent": agent.id, "behind": person.id});
    let told = home.call_as(&device, &Value::Null, BIND, own);
    assert_eq!(told["result"]["answer"], "held", "{told}");
    let own: [Value; 1] = home.asks_of(&person).try_into().expect("one ask");
    let the_steps = || {
        let asks = home.asks_of(&person).into_iter();
        let (stands, steps): (Vec<_>, Vec<_>) = asks.partition(|ask| own.contains(ask));
        assert_eq!(stands, own, "beside {steps:?}");
        let [ask]: [Value; 1] = steps.try_into().expect("one ask of the step's");
        ask
    };

    let run = || step(&home, &device, ["--name", "Nova"]);
    let held = |seated| unbound(nova, seated, "held: people.bind_companion");
    for seated in [true, false, false] {
        assert_eq!(run(), held(seated));
        the_steps();
    }
    // After a no the next run asks anew.
    home.answer_ask_as(&person, &the_steps(), "Deny");
    assert_eq!(home.asks_of(&person), own);
    assert_eq!(run(), held(false));
    the_steps();

    // A run that names another person asks about that one, in place of the ask before.
    let to_bea = ["--name", "Nova", "--behind", text(&person.id)];
    assert_eq!(step(&home, &device, to_bea), held(false));
    home.answer_ask_as(&person, &the_steps(), "ApproveOnce");
    let behind = wait_for("who is behind it", || bound(&home).get(&nova).copied());
    assert_eq!(behind, bea);
    let done = did(nova, false, false, bea, false);
    assert_eq!(step(&home, &device, to_bea), done);
    assert_eq!(home.asks_of(&person), own);
}

#[test]
fn a_call_that_names_not_one_person_behind_ends_in_the_commands_own_words_and_does_nothing() {
    let home = Home::with(&[]);
    let (device, ann) = (home.owner_key("device"), text(home.first_person()));
    let before = who_is_in(&home);
    let not_one: [&[&str]; 5] = [
        &["--behind", ann],
        &["--name", "Nova", "--behind"],
        &["--name", "Nova", "--behind", "Ann"],
        &["--name", "--behind", ann],
        &["--behind", ann, "--name", "Nova", "--behind", ann],
    ];
    for words in not_one {
        let words = [&["companion"][..], words].concat();
        let (code, printed, word) = ran(home.run_as(&device, &words));
        let ended = (code, &*printed, &*word);
        assert_eq!(ended, (Some(2), "", "companion.usage"), "{words:?}");
    }
    assert_eq!(who_is_in(&home), before);

    // A making has no such word: its first Owner is behind the agent.
    let [data, keys] = ["new/data", "new/keys"].map(|at| home.file(at).display().to_string());
    let words = ["make", &data, &keys, "--companion", "Nova", "--behind", ann];
    let (code, _, _) = ran(home.run(words));
    assert_eq!(code, Some(2));
    assert!(!home.file("new").exists());
}
