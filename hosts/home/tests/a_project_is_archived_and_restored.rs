use crate::project::row;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Window;
use proofs_host::program::{Seat, output, read, word};
use proofs_host::projects::{Project, Projects};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const POST: &str = "talk.turn.post";
const ARCHIVE: &str = "project.archive";
const RESTORE: &str = "project.restore";

fn child_entry(home: &Projects, parent: &Value, p: &Project) -> Value {
    let list = output(home.call_as(
        &home.device,
        &home.place,
        "project.read_children",
        parent.clone(),
    ));
    list.as_array()
        .unwrap()
        .iter()
        .find(|v| v["project"] == p.id)
        .expect("project present in parent's list")
        .clone()
}

#[track_caller]
fn visible(home: &Projects, p: &Project, parent: &Value, name: &str, status: &str) {
    let direct = output(home.call_as(&home.device, &home.place, "project.read", p.id.clone()));
    for entry in [direct, child_entry(home, parent, p)] {
        assert_eq!(entry["name"], name);
        assert_eq!(entry["status"], status);
    }
}

#[track_caller]
fn change(home: &Projects, p: &Project, actor: &Seat, verb: &str) {
    let call = home.call_as(actor, &p.place, verb, p.id.clone());
    assert_eq!(output(call), p.id);
}

fn turns(home: &Projects, p: &Project) -> Vec<Value> {
    let query = json!({"room": p.room, "after": null, "rows": 32});
    home.owner_at(&p.place, "talk.read.room", query)["turns"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn archive_preserves_access_and_conversation_across_a_restart() {
    let mut home = Projects::with(&["talk"]);
    let [lead, outsider] = ["lead", "outsider"].map(|name| home.stand_in(name));
    let root = home.root();
    let p = home.starts("garden", "grow beans", &lead, &[&root]);
    let other = home.starts("workshop", "mend tools", &outsider, &[&root]);
    home.member_at(&lead, &p.place);
    home.member_at(&outsider, &other.place);
    home.enters(&p.room, &lead);
    let invisible = || {
        let read = |id| output(home.call_as(&outsider, &other.place, "project.read", id));
        let hidden = read(p.id.clone());
        assert_eq!(
            hidden,
            read(json!(proofs_host::seats::id("no such project")))
        );
        assert!(hidden.is_null());
    };
    visible(&home, &p, &root, "garden", "active");
    invisible();
    let seats = || home.owner_at(&p.place, "project.read_seats", p.id.clone());
    let before = seats();
    home.says(&home.device, &p, POST, "Plant the seeds.", &[]);
    assert_eq!(turns(&home, &p).len(), 1);
    change(&home, &p, &home.device, ARCHIVE);
    visible(&home, &p, &root, "garden", "archived");
    invisible();
    let kids = output(home.call_as(
        &outsider,
        &other.place,
        "project.read_children",
        root.clone(),
    ));
    let [only] = kids.as_array().unwrap().as_slice() else {
        panic!("{kids}")
    };
    assert_eq!(only["project"], other.id);
    assert_eq!(seats(), before);
    let args = json!({"project":p.id, "name":"winter garden"});
    assert_eq!(
        output(home.call_as(&lead, &p.place, "project.rename", args)),
        p.id
    );
    visible(&home, &p, &root, "winter garden", "archived");
    home.says(&lead, &p, POST, "Mulch the beds.", &[]);
    let conversation = turns(&home, &p);
    assert_eq!(conversation.len(), 2);
    home.restart();
    visible(&home, &p, &root, "winter garden", "archived");
    change(&home, &p, &home.device, RESTORE);
    visible(&home, &p, &root, "winter garden", "active");
    assert_eq!(turns(&home, &p), conversation);
}

#[test]
fn rename_archive_restore_and_display_changes_require_a_lead_or_board_member() {
    let home = Projects::with(&[]);
    let [lead, member, stranger, board, child_lead] =
        ["lead", "member", "stranger", "board", "child_lead"].map(|name| home.stand_in(name));
    let root = home.root();
    let p = home.starts("garden", "grow beans", &lead, &[&root]);
    let other = home.starts("workshop", "mend tools", &stranger, &[&root]);
    let beds = home.starts("beds", "sow peas", &child_lead, &[&p.id]);
    output(home.revises(&home.device, &p, |next| {
        next.seats.board = vec![read(&board.id)];
        next.seats.members.push(read(&member.id));
    }));
    for seat in [&lead, &member, &stranger, &board] {
        home.member_at(seat, &p.place);
    }
    home.member_at(&lead, &beds.place);
    let rename = json!({"project":p.id,"name":"taken over"});
    let denied = |actor: &Seat, verb: &str, args: Value| {
        let before = row(&home, &p);
        let answer = home.call_as(actor, &p.place, verb, args);
        assert_eq!(word(&answer), "project.rename_lead_or_board_only", "{verb}");
        assert_eq!(row(&home, &p), before, "{verb}");
    };
    let denied_status = |actor: &Seat| {
        for verb in [ARCHIVE, RESTORE] {
            denied(actor, verb, p.id.clone());
        }
    };
    for actor in [&member, &stranger] {
        denied(actor, "project.rename", rename.clone());
        denied_status(actor);
    }
    let wrong = |verb, args| home.call_as(&home.device, &other.place, verb, args);
    assert_eq!(
        word(&wrong(ARCHIVE, p.id.clone())),
        word(&wrong("project.rename", rename))
    );
    for (verb, args) in [
        ("project.set_symbol", json!({"project":p.id,"symbol":"S"})),
        ("project.set_face", json!({"project":p.id,"face":12})),
    ] {
        denied(&member, verb, args.clone());
        denied(&stranger, verb, args.clone());
        let before = row(&home, &p);
        assert_eq!(output(home.call_as(&lead, &p.place, verb, args)), p.id);
        assert_ne!(row(&home, &p), before);
    }
    for actor in [&lead, &home.device, &board] {
        change(&home, &p, actor, ARCHIVE);
        visible(&home, &p, &root, "garden", "archived");
        denied_status(&member);
        change(&home, &p, actor, RESTORE);
        visible(&home, &p, &root, "garden", "active");
    }
    for (verb, status) in [(ARCHIVE, "archived"), (RESTORE, "active")] {
        change(&home, &beds, &lead, verb);
        visible(&home, &beds, &p.id, "beds", status);
    }
}

#[test]
fn archive_and_restore_write_only_on_a_change() {
    let home = Projects::with(&[]);
    let root = home.root();
    let p = home.starts("garden", "grow beans", &home.stand_in("lead"), &[&root]);
    let mut previous = row(&home, &p);
    let mut status = "active";
    visible(&home, &p, &root, "garden", status);
    for (verb, next) in [
        (RESTORE, "active"),
        (ARCHIVE, "archived"),
        (ARCHIVE, "archived"),
        (RESTORE, "active"),
        (RESTORE, "active"),
    ] {
        change(&home, &p, &home.device, verb);
        let after = row(&home, &p);
        assert_eq!(after == previous, status == next, "{verb} when {status}");
        visible(&home, &p, &root, "garden", next);
        previous = after;
        status = next;
    }
}

#[test]
fn a_projects_status_is_independent_of_its_parent_and_root() {
    let home = Projects::with(&[]);
    let root = home.root_project();
    let parent = home.starts(
        "house",
        "build a house",
        &home.stand_in("parent"),
        &[&root.id],
    );
    let roof = home.starts(
        "roof",
        "keep rain out",
        &home.stand_in("child"),
        &[&parent.id],
    );
    for (p, verb, house_status, roof_status) in [
        (&parent, ARCHIVE, "archived", "active"),
        (&roof, ARCHIVE, "archived", "archived"),
        (&parent, RESTORE, "active", "archived"),
        (&root, ARCHIVE, "active", "archived"),
        (&root, RESTORE, "active", "archived"),
    ] {
        change(&home, p, &home.device, verb);
        visible(&home, &parent, &root.id, "house", house_status);
        visible(&home, &roof, &parent.id, "roof", roof_status);
        let seen = output(home.call_as(&home.device, &home.place, "project.read", root.id.clone()));
        assert_eq!(
            seen["status"],
            if p.id == root.id && verb == ARCHIVE {
                "archived"
            } else {
                "active"
            }
        );
    }
}

#[test]
fn archive_and_restore_leave_history_seats_and_rooms_the_same() {
    let mut home = Projects::with(&["talk"]);
    let [lead, member, child_lead] =
        ["lead", "member", "child_lead"].map(|name| home.stand_in(name));
    let root = home.root();
    let p = home.starts("garden", "grow beans", &lead, &[&root]);
    let child = home.starts("beds", "sow peas", &child_lead, &[&p.id]);

    output(home.revises(&home.device, &p, |next| {
        next.seats.members.push(read(&member.id));
        next.slice.powers = Some(BTreeSet::from([
            Name::new("memory.read"),
            Name::new("memory.write"),
        ]));
    }));
    home.enters(&p.room, &lead);
    home.enters(&p.room, &member);
    home.says(&home.device, &p, POST, "First note in the home room.", &[]);

    let extra_place = json!({
        "world": p.place["world"],
        "project": p.place["project"],
        "relationship": {"One": proofs_host::seats::id("extra room")},
        "facet": "Whole",
    });
    let extra_room = home.room_at(&extra_place, &[&lead]).id;
    home.owner_at(
        &p.place,
        "scope.link_room_project",
        json!({"room": extra_room, "project": p.id}),
    );
    home.owner_at(&extra_place, "scope.archive_room", extra_room.clone());

    let snapshot = |home: &mut Projects| {
        let history = home.history(&p);
        let project = |verb| home.owner_at(&p.place, verb, p.id.clone());
        let roster = |place: &Value, room: &Value| {
            let query = json!({"of":room,"within":Window::ALWAYS,"labels":true});
            home.owner_at(place, "scope.read_roster", query)
        };
        let mut draft = project("project.draft_revision");
        draft["at"] = Value::Null;
        let entity = row(home, &p);
        let related = json!({
            "history":history, "seats":project("project.read_seats"),
            "chain":project("project.read_parent_chain"), "draft":draft,
            "rooms":home.owner("scope.read_rooms",Value::Null),
            "roster":roster(&p.place,&p.room), "extra":roster(&extra_place,&extra_room),
            "turns":turns(home,&p), "kind":entity["row"]["kind"],
            "place":entity["row"]["place"], "child":child_entry(home,&p.id,&child)
        });
        (related, entity["row"]["body"].clone())
    };
    let (before, body) = snapshot(&mut home);
    for (verb, status) in [(ARCHIVE, "archived"), (RESTORE, "active")] {
        change(&home, &p, &home.device, verb);
        let (related, current) = snapshot(&mut home);
        assert_eq!(related, before, "{verb} changed related state");
        visible(&home, &p, &root, "garden", status);
        if verb == RESTORE {
            assert_eq!(current, body);
        }
    }
}
