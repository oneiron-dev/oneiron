//! A Project's lead or board renames it (`project.rename`): only the Project entity's
//! label changes; seats, place, home room, goal, slice and every signed revision stay
//! untouched; a member or stranger is refused and nothing is written.

use core_gate::core_body::part_a::memory::{
    self as memory_verbs, KindSelection, SearchHit, SearchQuery, SeenRow, TableSelection,
    TimeSelection,
};
use core_gate::core_body::part_a::project::{self as project_verbs, Nothing};
use core_gate::types::CallAnswer;
use core_memory::{EntityBody, EntityId, TABLE_ENTITY};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Moment, Place, Window};
use core_pack_api::rows::store::{Row, RowKey, Stamp, View};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_project::moves::root_id;
use core_project::read::{Child, history};
use core_project::revision::{home_room_of, place_of};
use core_project::{
    GoalRecord, Handed, KIND_IN_FORCE, KIND_PROJECT, KIND_REVISION, ProjectId, Revision,
    RevisionKind, Seats, SignedRevision, Slice, project_kind, read_in_force, words,
};
use proofs_host::{Build, KeyHandle, Vault, decode, done, log_place};
use std::collections::{BTreeMap, BTreeSet};

fn project_id_of(place: Place) -> ProjectId {
    let Axis::One(id) = place.project else {
        panic!("expected a project place: {place:?}");
    };
    ProjectId(id)
}

fn entity_key(project: ProjectId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, project.0)
}

fn read_entity_via_verb(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    project: ProjectId,
    place: Place,
) -> (Row, EntityBody) {
    let seen: Option<SeenRow> =
        vault.done_by(who, memory_verbs::READ_ROW, &entity_key(project), place);
    let seen = seen.expect("project entity row is readable");
    let body: EntityBody = seen.row.read().expect("project entity body decodes");
    (seen.row, body)
}

fn read_children_via_verb(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    parent: ProjectId,
    place: Place,
) -> Vec<Child> {
    vault.done_by(who, project_verbs::READ_CHILDREN, &parent, place)
}

fn read_by_kind_label(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    project: ProjectId,
    place: Place,
) -> Option<String> {
    let rows: Vec<SeenRow> = vault.done_by(
        who,
        memory_verbs::READ_BY_KIND,
        &KindSelection {
            kind: KIND_PROJECT,
            limit: 64,
        },
        place,
    );
    let key = entity_key(project);
    rows.into_iter()
        .find(|r| r.key == key)
        .and_then(|r| r.row.read::<EntityBody>())
        .map(|b| b.label)
}

fn read_by_place_label(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    project: ProjectId,
    place: Place,
) -> Option<String> {
    let args = TableSelection {
        table: TABLE_ENTITY,
        limit: 64,
    };
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&args).expect("encode table selection"),
        ..ActInput::default()
    };
    let (bytes, _) = done(
        vault.call(who, memory_verbs::READ_BY_PLACE, frame, place),
        &memory_verbs::READ_BY_PLACE,
    );
    let rows: Vec<SeenRow> = decode(&bytes);
    let key = entity_key(project);
    rows.into_iter()
        .find(|r| r.key == key)
        .and_then(|r| r.row.read::<EntityBody>())
        .map(|b| b.label)
}

fn read_by_time_label(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    project: ProjectId,
    place: Place,
) -> Option<String> {
    let rows: Vec<SeenRow> = vault.done_by(
        who,
        memory_verbs::READ_BY_TIME,
        &TimeSelection {
            table: TABLE_ENTITY,
            written: Window::ALWAYS,
            limit: 64,
        },
        place,
    );
    let key = entity_key(project);
    rows.into_iter()
        .find(|r| r.key == key)
        .and_then(|r| r.row.read::<EntityBody>())
        .map(|b| b.label)
}

fn search_label(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    project: ProjectId,
    words_query: &str,
    place: Place,
) -> Option<String> {
    let hits: Vec<SearchHit> = vault.done_by(
        who,
        memory_verbs::SEARCH,
        &SearchQuery {
            words: Some(words_query.to_string()),
            vector: None,
            tables: vec![TABLE_ENTITY],
            limit: 32,
            inside: Vec::new(),
        },
        place,
    );
    let key = entity_key(project);
    hits.into_iter()
        .find(|h| h.key == key)
        .and_then(|h| h.row.read::<EntityBody>())
        .map(|b| b.label)
}

fn assert_done_no_ask(answer: CallAnswer, expected: ProjectId) {
    match answer {
        CallAnswer::Done { output, .. } => {
            let returned: ProjectId = decode(&output);
            assert_eq!(returned, expected);
        }
        CallAnswer::Held { .. } => panic!("project.rename must ask nobody, got Held"),
        CallAnswer::Refused { refusal, .. } => {
            panic!("expected project.rename to succeed, got refusal: {refusal}")
        }
    }
}

fn assert_refused_word(answer: CallAnswer, expected_word: Name) -> String {
    match answer {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, expected_word, "refusal: {refusal}");
            refusal.why
        }
        other => panic!("expected refusal {expected_word}, got {other:?}"),
    }
}

#[test]
fn a_lead_renames_its_project_and_only_its_label_changes() {
    let mut vault = Vault::open(Build::default());
    let world = log_place();
    let root = root_id(vault.owner_person());
    let p_place = vault.start_project("Old Garden", world.world);
    let p_id = project_id_of(p_place);

    let lead = vault.let_in("Lead", Some(p_place));
    let board_mate = vault.let_in("Board", Some(p_place));
    let member = vault.let_in("Member", Some(p_place));
    let machine = vault.host().gate().machine();

    let goal = GoalRecord {
        goal: "grow beans".to_string(),
        why: Some("winter store".to_string()),
    };
    let slice = Slice {
        places: None,
        powers: Some(BTreeSet::from([
            Name::new("memory.read"),
            Name::new("memory.write"),
        ])),
    };
    vault.revise_project(p_place, |rev| {
        rev.seats.lead = Some(lead.person);
        rev.seats.board.push(board_mate.person);
        rev.seats.members = vec![lead.person, board_mate.person, member.person];
        rev.goal = Some(goal.clone());
        rev.slice = slice.clone();
    });

    // Capture full state before rename.
    let before_draft: Revision = vault.owner(project_verbs::DRAFT_REVISION, &p_id, p_place);
    let before_seats: Option<Seats> = vault.owner(project_verbs::READ_SEATS, &p_id, p_place);
    let (before_chain, _) = done(
        vault.owner_answer(project_verbs::READ_PARENT_CHAIN, &p_id, p_place),
        &project_verbs::READ_PARENT_CHAIN,
    );
    let before_snap = vault.host().gate().store_snapshot();
    let before_in_force = read_in_force(&before_snap, p_id).expect("in force before");
    let before_history = history(&before_snap, p_id);
    let (before_row, before_entity) = read_entity_via_verb(&mut vault, None, p_id, world);
    assert_eq!(before_entity.label, "Old Garden");
    assert_eq!(
        search_label(&mut vault, None, p_id, "Garden", world).as_deref(),
        Some("Old Garden")
    );

    // Lead renames its Project using only its ordinary Member Grant at p_place; asks nobody.
    let answer = vault.rename_project(Some(lead.key), p_id, "Trace sale + RL", p_place);
    assert_done_no_ask(answer, p_id);
    assert!(vault.open_asks().is_empty(), "rename asks nobody");

    // Every Engine read showing a Project name now shows "Trace sale + RL".
    let children = read_children_via_verb(&mut vault, None, root, world);
    let child = children
        .iter()
        .find(|c| c.project == p_id)
        .expect("project still appears in parent read_children");
    assert_eq!(child.name.as_deref(), Some("Trace sale + RL"));
    assert_eq!(child.goal, Some(goal));
    assert_eq!(child.lead, Some(lead.person));
    assert_eq!(child.home_room, before_draft.home_room);

    let (after_row, after_entity) = read_entity_via_verb(&mut vault, None, p_id, world);
    assert_eq!(after_row.place, before_row.place);
    assert_eq!(after_entity.kind, KIND_PROJECT);
    assert_eq!(after_entity.label, "Trace sale + RL");
    assert_eq!(after_entity.fields, before_entity.fields);
    assert!(after_entity.fields.is_empty(), "no former-name list kept");
    assert_eq!(after_entity.level, before_entity.level);
    assert_eq!(
        read_by_kind_label(&mut vault, None, p_id, world).as_deref(),
        Some("Trace sale + RL")
    );
    assert_eq!(
        read_by_place_label(&mut vault, None, p_id, p_place).as_deref(),
        Some("Trace sale + RL")
    );
    assert_eq!(
        read_by_time_label(&mut vault, None, p_id, world).as_deref(),
        Some("Trace sale + RL")
    );
    assert_eq!(
        search_label(&mut vault, None, p_id, "Trace", world).as_deref(),
        Some("Trace sale + RL")
    );
    assert_eq!(search_label(&mut vault, None, p_id, "Garden", world), None);

    // Nothing else changed: same revision in force, same seats, place, home room, goal, slice.
    let after_draft: Revision = vault.owner(project_verbs::DRAFT_REVISION, &p_id, p_place);
    assert_eq!(after_draft.follows, before_draft.follows);
    assert_eq!(after_draft.seats, before_draft.seats);
    assert_eq!(after_draft.goal, before_draft.goal);
    assert_eq!(after_draft.home_room, before_draft.home_room);
    assert_eq!(after_draft.place, before_draft.place);
    assert_eq!(after_draft.slice, before_draft.slice);
    let after_seats: Option<Seats> = vault.owner(project_verbs::READ_SEATS, &p_id, p_place);
    assert_eq!(after_seats, before_seats);
    let (after_chain, _) = done(
        vault.owner_answer(project_verbs::READ_PARENT_CHAIN, &p_id, p_place),
        &project_verbs::READ_PARENT_CHAIN,
    );
    assert_eq!(after_chain, before_chain);
    let after_snap = vault.host().gate().store_snapshot();
    assert_eq!(read_in_force(&after_snap, p_id), Some(before_in_force));
    assert_eq!(history(&after_snap, p_id), before_history);

    // A non-Owner board member also renames it directly without asking.
    let by_board = vault.rename_project(Some(board_mate.key), p_id, "Board Name", p_place);
    assert_done_no_ask(by_board, p_id);
    assert_eq!(
        read_entity_via_verb(&mut vault, None, p_id, world).1.label,
        "Board Name"
    );

    // A parent lead seated through a parent (not on child's own board) renames the child,
    // and an agent lead renames its own child project with no ask.
    let parent_place = vault.start_project("Parent House", world.world);
    let parent_id = project_id_of(parent_place);
    let parent_lead = vault.let_in("ParentLead", Some(parent_place));
    vault.revise_project(parent_place, |rev| {
        rev.seats.lead = Some(parent_lead.person);
        rev.seats.members = vec![parent_lead.person];
    });
    let c_place = vault.start_child_project("Sub Seed", parent_place, world.world);
    let c_id = project_id_of(c_place);
    let sub_agent = vault.let_in_agent("SubAgentLead", Some(c_place));
    vault.name_agent_on(sub_agent.person, machine);
    vault.revise_project(c_place, |rev| {
        rev.seats.lead = Some(sub_agent.person);
        rev.seats.members = vec![sub_agent.person];
    });
    let by_parent_lead =
        vault.rename_project(Some(parent_lead.key), c_id, "Renamed By Parent", c_place);
    assert_done_no_ask(by_parent_lead, c_id);
    assert_eq!(
        read_children_via_verb(&mut vault, None, parent_id, parent_place)[0]
            .name
            .as_deref(),
        Some("Renamed By Parent")
    );
    let by_agent_lead = vault.rename_project(Some(sub_agent.key), c_id, "Agent Renamed", c_place);
    assert_done_no_ask(by_agent_lead, c_id);
    assert_eq!(
        read_children_via_verb(&mut vault, None, parent_id, parent_place)[0]
            .name
            .as_deref(),
        Some("Agent Renamed")
    );
}

#[test]
fn a_member_and_a_stranger_are_refused_a_rename_and_nothing_is_written() {
    let mut vault = Vault::open(Build::default());
    let world = log_place();
    let root = root_id(vault.owner_person());
    let p_place = vault.start_project("Steady Name", world.world);
    let p_id = project_id_of(p_place);
    let other_place = vault.start_project("Other Project", world.world);

    let lead = vault.let_in("Lead", Some(other_place));
    let member = vault.let_in("Member", Some(p_place));
    let stranger_with_write = vault.let_in("StrangerWrite", Some(p_place));
    let stranger_no_grant = vault.let_in("StrangerNone", None);
    vault.revise_project(p_place, |rev| {
        rev.seats.lead = Some(lead.person);
        rev.seats.members = vec![lead.person, member.person];
    });

    let (before_row, before_entity) = read_entity_via_verb(&mut vault, None, p_id, world);
    let before_version = before_row.version();
    assert_eq!(before_entity.label, "Steady Name");

    // Member with memory.write at p_place: refused with word naming who may; nothing written.
    let member_why = assert_refused_word(
        vault.rename_project(Some(member.key), p_id, "Hijacked By Member", p_place),
        words::RENAME_LEAD_OR_BOARD_ONLY,
    );
    assert!(
        member_why.contains("lead") && member_why.contains("board"),
        "refusal says who may: {member_why}"
    );

    // Stranger with memory.write at p_place: refused with same word; nothing written.
    let stranger_why = assert_refused_word(
        vault.rename_project(
            Some(stranger_with_write.key),
            p_id,
            "Hijacked By Stranger",
            p_place,
        ),
        words::RENAME_LEAD_OR_BOARD_ONLY,
    );
    assert!(
        stranger_why.contains("lead") && stranger_why.contains("board"),
        "refusal says who may: {stranger_why}"
    );

    // Stranger with no Grant at all: refused at power check; nothing written.
    assert_refused_word(
        vault.rename_project(Some(stranger_no_grant.key), p_id, "No Grant", p_place),
        Name::new("grant.missing_power"),
    );

    // Lead calling from another project's place (Grant covers other_place, not p_place): refused.
    assert_refused_word(
        vault.rename_project(Some(lead.key), p_id, "Wrong Place", other_place),
        Name::new("gate.outside_the_place"),
    );

    // Unknown project id: refused, nothing written.
    let missing = ProjectId::of(&[b"no such project"]);
    assert_refused_word(
        vault.rename_project(None, missing, "Ghost", world),
        words::UNKNOWN_PROJECT,
    );

    let (after_row, after_entity) = read_entity_via_verb(&mut vault, None, p_id, world);
    assert_eq!(after_row.version(), before_version, "entity row untouched");
    assert_eq!(after_entity, before_entity);
    let child = read_children_via_verb(&mut vault, None, root, world)
        .into_iter()
        .find(|c| c.project == p_id)
        .expect("project still present");
    assert_eq!(child.name.as_deref(), Some("Steady Name"));
}

#[test]
fn an_owner_on_no_board_of_the_project_renames_it_through_the_root() {
    let mut vault = Vault::open(Build::default());
    let world = log_place();
    let root = root_id(vault.owner_person());
    let first_owner = vault.owner_person();
    let second_owner = vault.let_in_owner("Bea");
    let p_place = vault.start_project("Isolated Board", world.world);
    let p_id = project_id_of(p_place);
    let local_board = vault.let_in("LocalBoard", Some(p_place));

    // Remove every Owner from the project's own board, lead and members.
    vault.revise_project(p_place, |rev| {
        rev.seats.lead = None;
        rev.seats.board = vec![local_board.person];
        rev.seats.members = vec![local_board.person];
    });
    let seats: Seats = vault
        .owner::<_, Option<Seats>>(project_verbs::READ_SEATS, &p_id, p_place)
        .expect("seats");
    assert!(!seats.board.contains(&first_owner));
    assert!(!seats.board.contains(&second_owner.person));
    assert_ne!(seats.lead, Some(first_owner));
    assert_ne!(seats.lead, Some(second_owner.person));

    // Second Owner (on neither the project's board nor the root's own board list) renames it.
    let by_second = vault.rename_project(Some(second_owner.key), p_id, "Owner Named", p_place);
    assert_done_no_ask(by_second, p_id);
    assert_eq!(
        read_children_via_verb(&mut vault, None, root, world)[0]
            .name
            .as_deref(),
        Some("Owner Named")
    );

    // First Owner (on the root's board, not on the project's own board) also renames it.
    let by_first = vault.rename_project(None, p_id, "Root Owner Named", p_place);
    assert_done_no_ask(by_first, p_id);
    assert_eq!(
        read_children_via_verb(&mut vault, None, root, world)[0]
            .name
            .as_deref(),
        Some("Root Owner Named")
    );
}

#[test]
fn a_project_renamed_twice_back_reads_its_first_name() {
    let mut vault = Vault::open(Build::default());
    let world = log_place();
    let root = root_id(vault.owner_person());
    let p_place = vault.start_project("First Name", world.world);
    let p_id = project_id_of(p_place);
    let lead = vault.let_in("Lead", Some(p_place));
    vault.revise_project(p_place, |rev| {
        rev.seats.lead = Some(lead.person);
        rev.seats.members = vec![lead.person];
    });

    // Lead renames it; board (Owner) renames it back.
    assert_done_no_ask(
        vault.rename_project(Some(lead.key), p_id, "Second Name", p_place),
        p_id,
    );
    assert_eq!(
        read_children_via_verb(&mut vault, None, root, world)[0]
            .name
            .as_deref(),
        Some("Second Name")
    );
    assert_done_no_ask(
        vault.rename_project(None, p_id, "First Name", p_place),
        p_id,
    );

    assert_eq!(
        read_children_via_verb(&mut vault, None, root, world)[0]
            .name
            .as_deref(),
        Some("First Name")
    );
    let (_, entity) = read_entity_via_verb(&mut vault, None, p_id, world);
    assert_eq!(entity.label, "First Name");
    assert!(entity.fields.is_empty(), "no former names stored");
    assert_eq!(
        read_by_kind_label(&mut vault, None, p_id, world).as_deref(),
        Some("First Name")
    );
    assert_eq!(
        search_label(&mut vault, None, p_id, "First", world).as_deref(),
        Some("First Name")
    );
    assert_eq!(search_label(&mut vault, None, p_id, "Second", world), None);
}

#[test]
fn a_renamed_projects_new_name_is_read_on_a_second_machine() {
    let mut first = Vault::open(Build::default());
    let world = log_place();
    let root = root_id(first.owner_person());
    let p_place = first.start_project("Born Name", world.world);
    let p_id = project_id_of(p_place);
    let reader = first.let_in("Reader", Some(world));

    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);

    // Before rename: the birth's name travelled to the second machine.
    assert_eq!(
        read_children_via_verb(&mut second, Some(reader.key), root, world)[0]
            .name
            .as_deref(),
        Some("Born Name")
    );
    assert_eq!(
        read_entity_via_verb(&mut second, Some(reader.key), p_id, world)
            .1
            .label,
        "Born Name"
    );

    // Rename on the first machine and exchange under Replica's existing entity rule.
    assert_done_no_ask(
        first.rename_project(None, p_id, "Renamed Abroad", p_place),
        p_id,
    );
    first.exchange_with(&mut second);

    assert_eq!(
        read_children_via_verb(&mut second, Some(reader.key), root, world)[0]
            .name
            .as_deref(),
        Some("Renamed Abroad")
    );
    assert_eq!(
        read_entity_via_verb(&mut second, Some(reader.key), p_id, world)
            .1
            .label,
        "Renamed Abroad"
    );
    assert_eq!(
        read_by_kind_label(&mut second, Some(reader.key), p_id, world).as_deref(),
        Some("Renamed Abroad")
    );
    assert_eq!(
        search_label(&mut second, Some(reader.key), p_id, "Abroad", world).as_deref(),
        Some("Renamed Abroad")
    );
    assert_eq!(
        search_label(&mut second, Some(reader.key), p_id, "Born", world),
        None
    );
}

#[test]
fn the_root_project_follows_the_rule_or_is_refused_with_a_word() {
    // Nothing at head finds the root Project by its label "vault" (it is found by `project.root`
    // and `root_id`), so the root Project follows the same lead-or-board rule.
    let mut vault = Vault::open(Build::default());
    let world = log_place();
    let root = root_id(vault.owner_person());

    assert_eq!(
        read_entity_via_verb(&mut vault, None, root, world).1.label,
        "vault"
    );

    let member = vault.let_in("RootMember", Some(world));
    let stranger = vault.let_in("RootStranger", Some(world));
    let companion = vault.let_in_agent("Companion", Some(world));
    let machine = vault.host().gate().machine();
    vault.name_agent_on(companion.person, machine);
    vault.revise_project_by_id(root, world, |rev| {
        rev.seats.lead = Some(companion.person);
        rev.seats.members.push(member.person);
        rev.seats.members.push(companion.person);
    });

    // Member and stranger on the root are refused, and its label stays "vault".
    assert_refused_word(
        vault.rename_project(Some(member.key), root, "Member Root", world),
        words::RENAME_LEAD_OR_BOARD_ONLY,
    );
    assert_refused_word(
        vault.rename_project(Some(stranger.key), root, "Stranger Root", world),
        words::RENAME_LEAD_OR_BOARD_ONLY,
    );
    assert_eq!(
        read_entity_via_verb(&mut vault, None, root, world).1.label,
        "vault"
    );

    // Owner (board) renames the root; then its lead (companion) renames it again.
    assert_done_no_ask(vault.rename_project(None, root, "House Main", world), root);
    assert_eq!(
        read_entity_via_verb(&mut vault, None, root, world).1.label,
        "House Main"
    );
    assert_eq!(
        read_by_kind_label(&mut vault, None, root, world).as_deref(),
        Some("House Main")
    );
    assert_eq!(
        read_by_place_label(&mut vault, None, root, world).as_deref(),
        Some("House Main")
    );
    assert_eq!(
        read_by_time_label(&mut vault, None, root, world).as_deref(),
        Some("House Main")
    );
    assert_eq!(
        search_label(&mut vault, None, root, "House", world).as_deref(),
        Some("House Main")
    );
    assert_eq!(search_label(&mut vault, None, root, "vault", world), None);

    assert_done_no_ask(
        vault.rename_project(Some(companion.key), root, "Studio", world),
        root,
    );
    assert_eq!(
        read_entity_via_verb(&mut vault, None, root, world).1.label,
        "Studio"
    );

    // Root reads and child creation under the renamed root still work without looking for "vault".
    let root_lead: Option<PersonId> = vault.owner(project_verbs::READ_ROOT_LEAD, &Nothing, world);
    assert_eq!(root_lead, Some(companion.person));
    let child_place = vault.start_project("Under Studio", world.world);
    let child_id = project_id_of(child_place);
    let kids = read_children_via_verb(&mut vault, None, root, world);
    assert_eq!(kids.len(), 1);
    assert_eq!(kids[0].project, child_id);
    assert_eq!(kids[0].name.as_deref(), Some("Under Studio"));
}

#[test]
fn a_name_the_cards_confirm_would_not_take_is_refused_by_the_rename() {
    // Part 1: card confirm refuses no ordinary, empty, whitespace or punctuation name;
    // project.rename likewise accepts each of them and writes/reads it verbatim.
    let mut vault = Vault::open(Build::default());
    let world = log_place();
    let root = root_id(vault.owner_person());
    for candidate in ["", "   ", "Trace sale + RL", "two\nlines"] {
        let born_place = vault.start_project(candidate, world.world);
        let born_id = project_id_of(born_place);
        assert_eq!(
            read_entity_via_verb(&mut vault, None, born_id, world)
                .1
                .label,
            candidate
        );
        let renamed_place = vault.start_project("before", world.world);
        let renamed_id = project_id_of(renamed_place);
        assert_done_no_ask(
            vault.rename_project(None, renamed_id, candidate, renamed_place),
            renamed_id,
        );
        assert_eq!(
            read_entity_via_verb(&mut vault, None, renamed_id, world)
                .1
                .label,
            candidate
        );
        let found = read_children_via_verb(&mut vault, None, root, world)
            .into_iter()
            .find(|c| c.project == renamed_id)
            .expect("renamed project listed");
        assert_eq!(found.name.as_deref(), Some(candidate));
    }

    // Part 2: the one label check confirm runs through `core_memory::put_entity` is
    // `memory.id_from_content` (refusing an entity id equal to `entity_id(kind, label)`).
    // `core_project::moves::rename` calls `put_entity` and refuses that name the exact same way.
    struct MapView(BTreeMap<RowKey, Row>);
    impl View for MapView {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(key).cloned()
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.0
                .iter()
                .filter(|(k, _)| k.table == *table && k.key.starts_with(prefix))
                .map(|(k, r)| (k.key.clone(), r.clone()))
                .collect()
        }
        fn seq(&self) -> u64 {
            1
        }
    }

    let forbidden = "derived-from-name";
    let derived_entity = core_memory::entity_id(&KIND_PROJECT, forbidden.as_bytes());
    let project = ProjectId(derived_entity.0);
    let place = place_of(project, world.world);
    let owner = PersonId::of(&[b"owner-id-from-content"]);
    let mut people = PeoplePart::default();
    people.admit(owner, PersonKind::Human);
    let handed = Handed::new(&people, [owner], false);
    let rev = SignedRevision::unsigned(
        Revision {
            project,
            kind: RevisionKind::Birth,
            follows: None,
            seats: Seats {
                lead: Some(owner),
                board: vec![owner],
                members: vec![owner],
                parents: Vec::new(),
            },
            goal: None,
            home_room: home_room_of(project),
            place,
            slice: Slice::whole(),
            at: Moment(1),
        },
        owner,
    );
    let in_force =
        core_project::in_force(project, std::slice::from_ref(&rev), &handed).expect("in force");
    let stamp = Stamp {
        who: owner.0,
        when: Moment(1),
        basis: Id::of(
            core_pack_api::base::fingerprint::Purpose::new("test.rename.basis"),
            &[b"b"],
        ),
        machine: Id::of(
            core_pack_api::base::fingerprint::Purpose::new("test.rename.machine"),
            &[b"m"],
        ),
    };
    let mut rows = BTreeMap::new();
    let put = |rows: &mut BTreeMap<RowKey, Row>, key: RowKey, kind: Name, bytes: Vec<u8>| {
        rows.insert(key, Row::new(kind, place, stamp, bytes));
    };
    put(
        &mut rows,
        core_project::read::revision_key(project, rev.id()),
        KIND_REVISION,
        postcard::to_allocvec(&rev).expect("rev"),
    );
    put(
        &mut rows,
        core_project::read::in_force_key(project),
        KIND_IN_FORCE,
        postcard::to_allocvec(&in_force).expect("in_force"),
    );
    put(
        &mut rows,
        entity_key(project),
        KIND_PROJECT,
        postcard::to_allocvec(&EntityBody::new(KIND_PROJECT, "safe-start")).expect("entity"),
    );
    let view = MapView(rows);

    let wcx = core_pack_api::rows::memory::WriteContext {
        writer: core_pack_api::rows::memory::Writer {
            id: owner.0,
            class: core_pack_api::rows::memory::WriterClass::Human,
        },
        at: Moment(2),
    };
    let confirm_err = core_memory::put_entity(
        &view,
        &project_kind(),
        &wcx,
        EntityId(project.0),
        place,
        &EntityBody::new(KIND_PROJECT, forbidden),
        &[],
    )
    .unwrap_err();
    let rename_err =
        core_project::moves::rename(&view, project, forbidden, owner, &handed, Moment(2))
            .unwrap_err();
    assert_eq!(confirm_err.word, core_memory::words::ID_FROM_CONTENT);
    assert_eq!(rename_err.word, confirm_err.word);
}
