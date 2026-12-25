//! Archiving and restoring a Project (`project.archive`, `project.restore`) at the real doors of
//! `oneiron`: only the Project's status changes on its entity; an archived Project stays a started
//! Project for every rule; who may matches `project.rename` verbatim; idempotent repeats write
//! nothing; children keep their own status; and out-of-reach readers learn nothing.

use core_memory::TABLE_ENTITY;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Window;
use core_pack_api::rows::store::RowKey;
use core_project::ProjectId;
use proofs_host::program::{Seat, output, read, text, word};
use proofs_host::projects::{Project, Projects};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const POST: &str = "talk.turn.post";

fn entity_key(project: &Project) -> Value {
    let id: ProjectId = read(&project.id);
    json!(RowKey::by_id(TABLE_ENTITY, id.0))
}

fn child_entry(home: &Projects, who: &Seat, place: &Value, parent: &Value, child: &Value) -> Value {
    let list = output(home.call_as(who, place, "project.read_children", parent.clone()));
    list.as_array()
        .expect("list of children")
        .iter()
        .find(|entry| entry["project"] == *child)
        .cloned()
        .expect("child present in project.read_children")
}

fn read_one(home: &Projects, who: &Seat, place: &Value, project: &Value) -> Value {
    output(home.call_as(who, place, "project.read", project.clone()))
}

fn turns_of(home: &Projects, project: &Project) -> Vec<Value> {
    let query = json!({"room": project.room, "after": null, "rows": 32});
    home.owner_at(&project.place, "talk.read.room", query)["turns"]
        .as_array()
        .expect("turns list")
        .clone()
}

fn roster_of(home: &Projects, place: &Value, room: &Value) -> Value {
    let query = json!({"of": room, "within": Window::ALWAYS, "labels": true});
    home.owner_at(place, "scope.read_roster", query)
}

#[test]
fn an_owner_archives_a_started_project_and_it_works_as_before_then_restores_it() {
    let mut home = Projects::with(&["talk"]);
    let [lead, outsider] = ["lead", "outsider"].map(|name| home.stand_in(name));
    let root = home.root();
    let p = home.starts("garden", "grow beans", &lead, &[&root]);
    let other = home.starts("workshop", "mend tools", &outsider, &[&root]);
    home.member_at(&lead, &p.place);
    home.member_at(&outsider, &other.place);
    home.enters(&p.room, &lead);

    // Before archiving: both reads say active; outsider sees nothing of `p` (Loss A2).
    assert_eq!(
        child_entry(&home, &home.device, &home.place, &root, &p.id)["status"],
        "active"
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "active"
    );
    let no_project = json!(proofs_host::seats::id("no such project"));
    assert_eq!(
        read_one(&home, &outsider, &other.place, &p.id),
        read_one(&home, &outsider, &other.place, &no_project),
    );
    assert!(read_one(&home, &outsider, &other.place, &p.id).is_null());

    let seats_before = home.owner_at(&p.place, "project.read_seats", p.id.clone());
    home.says(&home.device, &p, POST, "Plant the seeds.", &[]);
    assert_eq!(turns_of(&home, &p).len(), 1);

    // Owner archives `p` through `project.archive`.
    let archived = output(home.call_as(&home.device, &p.place, "project.archive", p.id.clone()));
    assert_eq!(archived, p.id);
    assert_eq!(
        child_entry(&home, &home.device, &home.place, &root, &p.id)["status"],
        "archived"
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "archived"
    );

    // Loss A2: archiving reveals nothing to a reader whose reach covers only `other`.
    assert_eq!(
        read_one(&home, &outsider, &other.place, &p.id),
        read_one(&home, &outsider, &other.place, &no_project),
    );
    let outsiders_kids = output(home.call_as(
        &outsider,
        &other.place,
        "project.read_children",
        root.clone(),
    ));
    let outsider_ids: Vec<&str> = outsiders_kids
        .as_array()
        .expect("list")
        .iter()
        .map(|entry| text(&entry["project"]))
        .collect();
    assert_eq!(outsider_ids, vec![text(&other.id)]);

    // While archived, `p` stays a started project for every rule: seats read, rename works and
    // keeps status archived, and posting in its home room works as before.
    assert_eq!(
        home.owner_at(&p.place, "project.read_seats", p.id.clone()),
        seats_before
    );
    let renamed = output(home.call_as(
        &lead,
        &p.place,
        "project.rename",
        json!({"project": p.id, "name": "winter garden"}),
    ));
    assert_eq!(renamed, p.id);
    let entry_after_rename = child_entry(&home, &home.device, &home.place, &root, &p.id);
    assert_eq!(entry_after_rename["name"], "winter garden");
    assert_eq!(entry_after_rename["status"], "archived");
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["name"],
        "winter garden"
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "archived"
    );

    home.says(&lead, &p, POST, "Mulch the beds.", &[]);
    assert_eq!(turns_of(&home, &p).len(), 2);

    // Persists across restart of the program.
    home.restart();
    assert_eq!(
        child_entry(&home, &home.device, &home.place, &root, &p.id)["status"],
        "archived"
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "archived"
    );

    // Owner restores `p`; status becomes active while the renamed name and home-room turns stay.
    let restored = output(home.call_as(&home.device, &p.place, "project.restore", p.id.clone()));
    assert_eq!(restored, p.id);
    let entry_restored = child_entry(&home, &home.device, &home.place, &root, &p.id);
    assert_eq!(entry_restored["name"], "winter garden");
    assert_eq!(entry_restored["status"], "active");
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "active"
    );
    assert_eq!(turns_of(&home, &p).len(), 2);
}

#[test]
fn one_who_may_not_rename_gets_the_renames_word_and_the_lead_and_owner_are_taken() {
    let home = Projects::with(&[]);
    let [lead, member, stranger, board_mate, child_lead] =
        ["lead", "member", "stranger", "board", "child_lead"].map(|name| home.stand_in(name));
    let root = home.root();
    let p = home.starts("garden", "grow beans", &lead, &[&root]);
    let other = home.starts("workshop", "mend tools", &stranger, &[&root]);
    let child = home.starts("beds", "sow peas", &child_lead, &[&p.id]);

    output(home.revises(&home.device, &p, |next| {
        next.seats.board = vec![read(&board_mate.id)];
        next.seats.members.push(read(&member.id));
    }));
    for seat in [&lead, &member, &stranger, &board_mate] {
        home.member_at(seat, &p.place);
    }
    home.member_at(&lead, &child.place);

    let row_before = home.owner("memory.read_row", entity_key(&p));

    // Loss A1: neither a member nor a stranger may rename, archive or restore, and each gets the
    // exact same refusal word as `project.rename`.
    for actor in [&member, &stranger] {
        let rename_refusal = home.call_as(
            actor,
            &p.place,
            "project.rename",
            json!({"project": p.id, "name": "taken over"}),
        );
        let archive_refusal = home.call_as(actor, &p.place, "project.archive", p.id.clone());
        let restore_refusal = home.call_as(actor, &p.place, "project.restore", p.id.clone());
        assert_eq!(word(&rename_refusal), "project.rename_lead_or_board_only");
        assert_eq!(word(&archive_refusal), word(&rename_refusal));
        assert_eq!(word(&restore_refusal), word(&rename_refusal));
    }
    assert_eq!(home.owner("memory.read_row", entity_key(&p)), row_before);

    // Calling outside the project's place is refused just as `project.rename` is.
    let wrong_place_rename = home.call_as(
        &home.device,
        &other.place,
        "project.rename",
        json!({"project": p.id, "name": "wrong place"}),
    );
    let wrong_place_archive =
        home.call_as(&home.device, &other.place, "project.archive", p.id.clone());
    assert_eq!(word(&wrong_place_archive), word(&wrong_place_rename));

    // Lead archives and restores `p` with only its ordinary Member Grant at `p.place`.
    assert_eq!(
        output(home.call_as(&lead, &p.place, "project.archive", p.id.clone())),
        p.id
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "archived"
    );

    // Even when already archived, an unauthorized member is still refused with rename's word
    // (never silently admitted as a no-op).
    let member_archive_while_archived =
        home.call_as(&member, &p.place, "project.archive", p.id.clone());
    let member_restore_while_archived =
        home.call_as(&member, &p.place, "project.restore", p.id.clone());
    assert_eq!(
        word(&member_archive_while_archived),
        "project.rename_lead_or_board_only"
    );
    assert_eq!(
        word(&member_restore_while_archived),
        "project.rename_lead_or_board_only"
    );

    assert_eq!(
        output(home.call_as(&lead, &p.place, "project.restore", p.id.clone())),
        p.id
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "active"
    );

    // Owner (even though removed from `p`'s own `seats.board` list above) is admitted through
    // root/Owner board rank.
    assert_eq!(
        output(home.call_as(&home.device, &p.place, "project.archive", p.id.clone())),
        p.id
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "archived"
    );
    assert_eq!(
        output(home.call_as(&home.device, &p.place, "project.restore", p.id.clone())),
        p.id
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "active"
    );

    // Parent's lead sits on the child's board through the parent and may archive/restore the child.
    assert_eq!(
        output(home.call_as(&lead, &child.place, "project.archive", child.id.clone())),
        child.id
    );
    assert_eq!(
        child_entry(&home, &home.device, &home.place, &p.id, &child.id)["status"],
        "archived"
    );
    assert_eq!(
        output(home.call_as(&lead, &child.place, "project.restore", child.id.clone())),
        child.id
    );
    assert_eq!(
        child_entry(&home, &home.device, &home.place, &p.id, &child.id)["status"],
        "active"
    );
}

#[test]
fn archive_twice_and_restore_of_one_never_archived_change_nothing_and_refuse_nothing() {
    let home = Projects::with(&[]);
    let lead = home.stand_in("lead");
    let root = home.root();
    let p = home.starts("garden", "grow beans", &lead, &[&root]);

    let initial_row = home.owner("memory.read_row", entity_key(&p));
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "active"
    );
    assert_eq!(
        child_entry(&home, &home.device, &home.place, &root, &p.id)["status"],
        "active"
    );

    // Restoring a project that was never archived refuses nothing and writes nothing.
    let restored_never =
        output(home.call_as(&home.device, &p.place, "project.restore", p.id.clone()));
    assert_eq!(restored_never, p.id);
    assert_eq!(home.owner("memory.read_row", entity_key(&p)), initial_row);
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "active"
    );

    // First archive writes the status change (stamp advances).
    let first_archive =
        output(home.call_as(&home.device, &p.place, "project.archive", p.id.clone()));
    assert_eq!(first_archive, p.id);
    let archived_row = home.owner("memory.read_row", entity_key(&p));
    assert_ne!(archived_row, initial_row);
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "archived"
    );

    // Second archive refuses nothing and writes nothing (exact same stamp and body).
    let second_archive =
        output(home.call_as(&home.device, &p.place, "project.archive", p.id.clone()));
    assert_eq!(second_archive, p.id);
    assert_eq!(home.owner("memory.read_row", entity_key(&p)), archived_row);
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "archived"
    );

    // First restore transitions back to active; second restore writes nothing.
    let first_restore =
        output(home.call_as(&home.device, &p.place, "project.restore", p.id.clone()));
    assert_eq!(first_restore, p.id);
    let restored_row = home.owner("memory.read_row", entity_key(&p));
    assert_ne!(restored_row, archived_row);
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "active"
    );

    let second_restore =
        output(home.call_as(&home.device, &p.place, "project.restore", p.id.clone()));
    assert_eq!(second_restore, p.id);
    assert_eq!(home.owner("memory.read_row", entity_key(&p)), restored_row);
}

#[test]
fn a_child_of_an_archived_parent_reads_active() {
    let home = Projects::with(&[]);
    let [parent_lead, child_lead] = ["parent_lead", "child_lead"].map(|name| home.stand_in(name));
    let root = home.root_project();
    let parent = home.starts("house", "build a house", &parent_lead, &[&root.id]);
    let child = home.starts("roof", "keep rain out", &child_lead, &[&parent.id]);

    // Archive parent; child has its own status and still reads active.
    output(home.call_as(
        &home.device,
        &parent.place,
        "project.archive",
        parent.id.clone(),
    ));
    assert_eq!(
        child_entry(&home, &home.device, &home.place, &root.id, &parent.id)["status"],
        "archived",
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &parent.id)["status"],
        "archived"
    );
    assert_eq!(
        child_entry(&home, &home.device, &home.place, &parent.id, &child.id)["status"],
        "active",
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &child.id)["status"],
        "active"
    );

    // Archiving child and restoring parent leaves each with its own independent status.
    output(home.call_as(
        &home.device,
        &child.place,
        "project.archive",
        child.id.clone(),
    ));
    output(home.call_as(
        &home.device,
        &parent.place,
        "project.restore",
        parent.id.clone(),
    ));
    assert_eq!(
        read_one(&home, &home.device, &home.place, &parent.id)["status"],
        "active"
    );
    assert_eq!(
        child_entry(&home, &home.device, &home.place, &parent.id, &child.id)["status"],
        "archived",
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &child.id)["status"],
        "archived"
    );

    // Archiving the root project leaves its children with their own status too.
    output(home.call_as(
        &home.device,
        &root.place,
        "project.archive",
        root.id.clone(),
    ));
    assert_eq!(
        read_one(&home, &home.device, &home.place, &root.id)["status"],
        "archived"
    );
    assert_eq!(
        child_entry(&home, &home.device, &home.place, &root.id, &parent.id)["status"],
        "active",
    );
    output(home.call_as(
        &home.device,
        &root.place,
        "project.restore",
        root.id.clone(),
    ));
    assert_eq!(
        read_one(&home, &home.device, &home.place, &root.id)["status"],
        "active"
    );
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

    // Make an extra room linked to `p` and archive THAT room so we also verify a project's
    // archive/restore does not touch its rooms' own status.
    let extra_place = json!({
        "world": p.place["world"],
        "project": p.place["project"],
        "relationship": {"One": proofs_host::seats::id("extra room")},
        "facet": "Whole",
    });
    let extra_room = home.room_at(&extra_place, &[&lead]).id;
    home.owner_at(
        &extra_place,
        "scope.link_room_project",
        json!({"room": extra_room, "project": p.id}),
    );
    home.owner_at(&extra_place, "scope.archive_room", extra_room.clone());

    let draft_fields = |home: &Projects| -> Value {
        let mut draft = home.owner_at(&p.place, "project.draft_revision", p.id.clone());
        // `at` is the call timestamp; everything else is the revision in force.
        draft["at"] = Value::Null;
        draft
    };
    let snapshot_state = |home: &mut Projects| {
        let history = home.history(&p);
        let seats = home.owner_at(&p.place, "project.read_seats", p.id.clone());
        let chain = home.owner_at(&p.place, "project.read_parent_chain", p.id.clone());
        let draft = draft_fields(home);
        let rooms = home.owner("scope.read_rooms", Value::Null);
        let home_roster = roster_of(home, &p.place, &p.room);
        let extra_roster = roster_of(home, &extra_place, &extra_room);
        let turns = turns_of(home, &p);
        let entity = home.owner("memory.read_row", entity_key(&p));
        let child_seen = child_entry(home, &home.device, &home.place, &p.id, &child.id);
        (
            history,
            seats,
            chain,
            draft,
            rooms,
            home_roster,
            extra_roster,
            turns,
            entity,
            child_seen,
        )
    };

    let before = snapshot_state(&mut home);

    // Archive `p`: history, seats, parent chain, draft revision, rooms (and extra room's archived
    // status), rosters, turns, entity label/place and child stay identical.
    output(home.call_as(&home.device, &p.place, "project.archive", p.id.clone()));
    let while_archived = snapshot_state(&mut home);
    assert_eq!(
        while_archived.0, before.0,
        "signed revision history unchanged"
    );
    assert_eq!(while_archived.1, before.1, "seats unchanged");
    assert_eq!(while_archived.2, before.2, "parent chain unchanged");
    assert_eq!(while_archived.3, before.3, "revision in force unchanged");
    assert_eq!(
        while_archived.4, before.4,
        "rooms and their own statuses unchanged"
    );
    assert_eq!(while_archived.5, before.5, "home room roster unchanged");
    assert_eq!(while_archived.6, before.6, "extra room roster unchanged");
    assert_eq!(while_archived.7, before.7, "home room turns unchanged");
    assert_eq!(while_archived.8["row"]["kind"], before.8["row"]["kind"]);
    assert_eq!(while_archived.8["row"]["place"], before.8["row"]["place"]);
    assert_eq!(
        while_archived.9, before.9,
        "child unchanged and still active"
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "archived"
    );
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["name"],
        "garden"
    );

    // Restore `p`: history, seats, rooms (extra room still archived!), rosters, turns and entity
    // body are back to their exact original state.
    output(home.call_as(&home.device, &p.place, "project.restore", p.id.clone()));
    let after_restore = snapshot_state(&mut home);
    assert_eq!(
        after_restore.0, before.0,
        "signed revision history unchanged after restore"
    );
    assert_eq!(after_restore.1, before.1, "seats unchanged after restore");
    assert_eq!(
        after_restore.2, before.2,
        "parent chain unchanged after restore"
    );
    assert_eq!(
        after_restore.3, before.3,
        "revision in force unchanged after restore"
    );
    assert_eq!(
        after_restore.4, before.4,
        "rooms and extra room status unchanged after restore"
    );
    assert_eq!(
        after_restore.5, before.5,
        "home room roster unchanged after restore"
    );
    assert_eq!(
        after_restore.6, before.6,
        "extra room roster unchanged after restore"
    );
    assert_eq!(
        after_restore.7, before.7,
        "home room turns unchanged after restore"
    );
    assert_eq!(
        after_restore.8["row"]["body"], before.8["row"]["body"],
        "entity body restored verbatim"
    );
    assert_eq!(after_restore.9, before.9, "child unchanged after restore");
    assert_eq!(
        read_one(&home, &home.device, &home.place, &p.id)["status"],
        "active"
    );
}
