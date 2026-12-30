//! A frame at a project whose room holds a vault-wide caller and a member let in at the project alone (the live refusal
//! of 29 Dec 2026, `scope.audience_wider` on `board.frame.build` and `board.frame.peek` at a project): the frame shows
//! only what everyone in the room may read, and of the rest no line, word, id or count.

use crate::set_up::{home, note, step, vault};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{Frame, FrameSection, Part, RoomPin, RoomPinPutArgs};
use pack_context_board::verbs;
use proofs_host::Vault;

#[track_caller]
fn pins(frame: &Frame) -> Option<&FrameSection> {
    frame.sections.iter().find(|section| section.key == "pins")
}

/// The short handle a line names its row by.
fn handle(row: &RowKey) -> String {
    let purpose = core_pack_api::base::fingerprint::Purpose::new("board.row.handle");
    Id::of(purpose, &[row.table.as_str().as_bytes(), &row.key]).short()
}

/// Everything a frame holds, as one text: its sections, both parts and its counts.
fn all_of(frame: &Frame) -> String {
    format!("{frame:?}")
}

struct Room {
    project: Place,
    room: Id,
    /// A vault-wide agent (a resident such as the Orchestrator) and a vault-wide person.
    agent: proofs_host::LetIn,
    person: proofs_host::LetIn,
    shown: RowKey,
    hidden: Vec<RowKey>,
    hidden_rooms: Vec<Id>,
}

/// The project's room holds the Owner, a vault-wide agent, a vault-wide person and an agent let in at the project
/// alone. Beside it the vault holds a room and a note at the whole world, and a second project's room and note, that
/// the project's agent may not see; the room pins those notes beside one of the project's.
fn mixed_room(vault: &mut Vault) -> Room {
    let project = vault.start_project("Oneiron App", home().world);
    let other = vault.start_project("Second Lab", home().world);
    let agent = vault.let_in_agent("lead_a", Some(home()));
    let person = vault.let_in("ada", Some(home()));
    let local = vault.let_in_agent("helper_a", Some(project));
    let room = vault.make_room(project, &[agent.person, person.person, local.person]);
    let hidden_rooms = vec![
        vault.make_room(home(), &[agent.person, person.person]),
        vault.make_room(other, &[agent.person, person.person]),
    ];

    let shown = note(vault, "the project's gate stays shut", project);
    let hidden = vec![
        note(vault, "the vault keeps the heron's nest", home()),
        note(vault, "another project keeps the bittern", other),
    ];
    // The Owner pins the rows for the room (an agent's own pin waits for his confirm).
    for (row, reason) in [
        (&shown, "goats"),
        (&hidden[0], "zinnias"),
        (&hidden[1], "alders"),
    ] {
        let args = RoomPinPutArgs {
            room,
            row: row.clone(),
            reason: reason.into(),
        };
        let _: RoomPin = vault.owner(verbs::ROOM_PIN_PUT, &args, project);
    }
    Room {
        project,
        room,
        agent,
        person,
        shown,
        hidden,
        hidden_rooms,
    }
}

#[track_caller]
fn holds_only_what_the_room_may_read(frame: &Frame, room: &Room) {
    let text = all_of(frame);
    let pins = pins(frame).expect("the frame has pins");
    assert!(
        pins.lines
            .iter()
            .any(|line| line.row.as_ref() == Some(&room.shown)),
        "the pin every reader may read has its line: {text}"
    );
    assert!(
        pins.lines
            .iter()
            .all(|line| line.row.as_ref() == Some(&room.shown)),
        "no other pin has a line: {text}"
    );
    assert_eq!(
        pins.total,
        pins.lines.len() as u64,
        "no count of what is left out: {text}"
    );
    for word in ["heron", "bittern", "zinnias", "alders"] {
        assert!(!text.contains(word), "{word}: {text}");
    }
    for row in &room.hidden {
        assert!(!text.contains(&handle(row)), "{row:?}: {text}");
    }
    for hidden in &room.hidden_rooms {
        assert!(!text.contains(&hidden.short()), "{hidden}: {text}");
    }
    assert!(!frame.none, "{text}");
    assert_ne!(room.room, room.hidden_rooms[0]);
}

#[test]
fn a_vault_wide_caller_builds_and_peeks_a_frame_at_a_project_whose_room_holds_a_project_member() {
    let mut vault = vault(&[]);
    let room = mixed_room(&mut vault);
    let project = room.project;
    for (who, label) in [(room.agent.key, "lead_a"), (room.person.key, "ada")] {
        let args = step(&format!("{label} peeks"), Part::State, None);
        let peek: Frame = vault.done_by(Some(who), verbs::FRAME_PEEK, &args, project);
        holds_only_what_the_room_may_read(&peek, &room);
        assert!(peek.frame.is_none(), "a peek keeps no frame");
    }
    // A build is a write: the agent's would wait for the Owner's confirm, so the vault-wide person builds.
    let args = step("ada builds", Part::State, None);
    let built: Frame = vault.done_by(Some(room.person.key), verbs::FRAME_BUILD, &args, project);
    holds_only_what_the_room_may_read(&built, &room);
    assert!(built.frame.is_some(), "the frame is kept");
}

/// H-6: two rooms in the same project where Room 2 is restricted by `row.readers` excluding the
/// project-only member. Even though the project-only member's place sight covers Room 2's place,
/// `BodyOf::Core` enforces `row.readers` across every reader so `board.frame.peek` and
/// `board.frame.build` succeed without `scope.audience_wider` and hide Room 2 completely.
#[test]
fn mixed_scope_room_hides_same_place_room_restricted_by_row_readers() {
    let mut vault = vault(&[]);
    let owner = vault.owner_person();
    let project = vault.start_project("Project H6", home().world);
    let agent = vault.let_in_agent("lead_a", Some(home()));
    let person = vault.let_in("ada", Some(home()));
    let local = vault.let_in_agent("helper_a", Some(project));

    let room1 = vault.make_room(project, &[agent.person, person.person, local.person]);
    let project_sub = Place {
        facet: Axis::One(person.person.0),
        ..project
    };
    let room2 = vault.make_room(project_sub, &[agent.person, person.person]);

    let shown = note(&mut vault, "project room one stays visible", project);
    let hidden_note = note(&mut vault, "restricted room two secret", project_sub);

    let _: RoomPin = vault.owner(
        verbs::ROOM_PIN_PUT,
        &RoomPinPutArgs {
            room: room1,
            row: shown.clone(),
            reason: "goats".into(),
        },
        project,
    );
    let _: RoomPin = vault.owner(
        verbs::ROOM_PIN_PUT,
        &RoomPinPutArgs {
            room: room2,
            row: hidden_note.clone(),
            reason: "velvet".into(),
        },
        project_sub,
    );

    // Restrict Room 2's `scope.room` row via `row.readers` excluding the project-only member `local`.
    let room2_key = RowKey::by_id(Name::new("scope.room"), room2);
    vault.hold_rows(
        &[room2_key],
        Readers::named([owner.0, agent.person.0, person.person.0]),
    );

    let check_frame = |frame: &Frame| {
        let text = all_of(frame);
        let section = pins(frame).expect("the frame has pins");
        assert_eq!(section.lines.len(), 1, "only Room 1's pin appears: {text}");
        assert_eq!(section.total, 1, "no hidden count leaks: {text}");
        assert_eq!(section.lines[0].row.as_ref(), Some(&shown), "{text}");
        for secret in [
            "velvet",
            "restricted room two",
            &handle(&hidden_note),
            &room2.short(),
        ] {
            assert!(!text.contains(secret), "leaked {secret}: {text}");
        }
        assert!(!frame.none, "{text}");
    };

    for (who, label) in [(agent.key, "lead_a"), (person.key, "ada")] {
        let args = step(&format!("{label} peeks"), Part::State, None);
        let peek: Frame = vault.done_by(Some(who), verbs::FRAME_PEEK, &args, project);
        check_frame(&peek);
        assert!(peek.frame.is_none());
    }
    let args = step("ada builds", Part::State, None);
    let built: Frame = vault.done_by(Some(person.key), verbs::FRAME_BUILD, &args, project);
    check_frame(&built);
    assert!(built.frame.is_some());
}
