use core_gate::core_body::part_a::memory::{
    self as memory, KindSelection, SearchHit, SearchQuery, SeenRow, TableSelection, TimeSelection,
};
use core_gate::core_body::part_a::project::{self as project, Nothing};
use core_memory::{EntityBody, EntityId, TABLE_ENTITY};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Moment, Place, Window};
use core_pack_api::rows::store::{Row, RowKey, Stamp};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_project::moves::root_id;
use core_project::read::{Child, history, in_force_key, revision_key};
use core_project::revision::{home_room_of, place_of};
use core_project::{
    GoalRecord, Handed, KIND_IN_FORCE, KIND_PROJECT, KIND_REVISION, ProjectId, Revision,
    RevisionKind, Seats, SignedRevision, Slice, project_kind, read_in_force, words,
};
use proofs_host::models::{Rows, encode, stamp};
use proofs_host::{Build, KeyHandle, Vault, decode, done, log_place, refused};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
struct Project {
    id: ProjectId,
    place: Place,
}
impl Project {
    fn root(v: &mut Vault) -> Self {
        Self {
            id: root_id(v.owner_person()),
            place: log_place(),
        }
    }

    fn at(place: Place) -> Self {
        let Axis::One(id) = place.project else {
            panic!("not a project: {place:?}")
        };
        Self {
            id: ProjectId(id),
            place,
        }
    }

    fn start(v: &mut Vault, name: &str) -> Self {
        Self::at(v.start_project(name, log_place().world))
    }

    fn key(self) -> RowKey {
        RowKey::by_id(TABLE_ENTITY, self.id.0)
    }

    #[track_caller]
    fn rename(self, v: &mut Vault, who: Option<KeyHandle>, label: &str) {
        let answer = v.rename_project(who, self.id, label, self.place);
        let (bytes, _) = done(answer, &project::RENAME);
        assert_eq!(decode::<ProjectId>(&bytes), self.id);
    }

    #[track_caller]
    fn entity(self, v: &mut Vault, who: Option<KeyHandle>) -> (Row, EntityBody) {
        let seen: Option<SeenRow> = v.done_by(who, memory::READ_ROW, &self.key(), log_place());
        let row = seen.expect("project visible").row;
        let body = row.read().expect("project entity body");
        (row, body)
    }

    #[track_caller]
    fn listed(self, v: &mut Vault, who: Option<KeyHandle>, parent: Project, name: &str) -> Child {
        let children: Vec<Child> = v.done_by(who, project::READ_CHILDREN, &parent.id, parent.place);
        let child = children
            .into_iter()
            .find(|c| c.project == self.id)
            .expect("project listed");
        assert_eq!(child.name.as_deref(), Some(name));
        child
    }

    fn search(self, v: &mut Vault, who: Option<KeyHandle>, words: &str) -> Option<String> {
        let query = SearchQuery {
            words: Some(words.into()),
            vector: None,
            tables: vec![TABLE_ENTITY],
            limit: 32,
            inside: Vec::new(),
        };
        let hits: Vec<SearchHit> = v.done_by(who, memory::SEARCH, &query, log_place());
        hits.into_iter()
            .find(|h| h.key == self.key())
            .map(|h| h.row.read::<EntityBody>().unwrap().label)
    }

    #[track_caller]
    fn indexed(self, v: &mut Vault, who: Option<KeyHandle>, name: &str, new: &str, old: &str) {
        let check = |rows: Vec<SeenRow>| {
            let row = rows
                .into_iter()
                .find(|r| r.key == self.key())
                .expect("project indexed");
            assert_eq!(row.row.read::<EntityBody>().unwrap().label, name);
        };
        let kind = KindSelection {
            kind: KIND_PROJECT,
            limit: 64,
        };
        check(v.done_by(who, memory::READ_BY_KIND, &kind, log_place()));
        let when = TimeSelection {
            table: TABLE_ENTITY,
            written: Window::ALWAYS,
            limit: 64,
        };
        check(v.done_by(who, memory::READ_BY_TIME, &when, log_place()));
        let rows = TableSelection {
            table: TABLE_ENTITY,
            limit: 64,
        };
        let frame = proofs_host::openings::at(self.place, &rows);
        let answer = v.call(who, memory::READ_BY_PLACE, frame, self.place);
        check(decode(&done(answer, &memory::READ_BY_PLACE).0));
        assert_eq!(self.search(v, who, new).as_deref(), Some(name));
        assert_eq!(self.search(v, who, old), None);
    }
}

#[test]
fn a_lead_renames_its_project_and_only_its_label_changes() {
    let mut v = Vault::open(Build::default());
    let root = Project::root(&mut v);
    let p = Project::start(&mut v, "Old Garden");
    let [lead, board, member] = ["Lead", "Board", "Member"].map(|s| v.let_in(s, Some(p.place)));
    let goal = GoalRecord {
        goal: "grow beans".into(),
        why: Some("winter store".into()),
    };
    v.revise_project(p.place, |rev| {
        rev.seats.lead = Some(lead.person);
        rev.seats.board.push(board.person);
        rev.seats.members = vec![lead.person, board.person, member.person];
        rev.goal = Some(goal.clone());
        rev.slice.powers = Some(BTreeSet::from([
            Name::new("memory.read"),
            Name::new("memory.write"),
        ]));
    });
    let state = |v: &mut Vault| {
        let mut draft: Revision = v.owner(project::DRAFT_REVISION, &p.id, p.place);
        draft.at = Moment(0);
        let seats: Option<Seats> = v.owner(project::READ_SEATS, &p.id, p.place);
        let verb = project::READ_PARENT_CHAIN;
        let chain = done(v.owner_answer(verb.clone(), &p.id, p.place), &verb).0;
        let snap = v.host().gate().store_snapshot();
        let current = read_in_force(&snap, p.id).expect("revision in force");
        (draft, seats, chain, current, history(&snap, p.id))
    };
    let before = state(&mut v);
    let (row, mut expected) = p.entity(&mut v, None);
    assert_eq!(expected.label, "Old Garden");
    assert_eq!(
        p.search(&mut v, None, "Garden").as_deref(),
        Some("Old Garden")
    );
    let name = "Trace sale + RL";
    p.rename(&mut v, Some(lead.key), name);
    assert!(v.open_asks().is_empty());
    let child = p.listed(&mut v, None, root, name);
    assert_eq!(child.goal, Some(goal));
    assert_eq!(child.lead, Some(lead.person));
    assert_eq!(child.home_room, before.0.home_room);
    let (after, entity) = p.entity(&mut v, None);
    expected.label = name.into();
    assert_eq!(after.place, row.place);
    assert_eq!(entity.kind, KIND_PROJECT);
    assert!(entity.fields.is_empty());
    assert_eq!(entity, expected);
    p.indexed(&mut v, None, name, "Trace", "Garden");
    assert_eq!(state(&mut v), before);
    p.rename(&mut v, Some(board.key), "Board Name");
    assert_eq!(p.entity(&mut v, None).1.label, "Board Name");

    let parent = Project::start(&mut v, "Parent House");
    let parent_lead = v.let_in("ParentLead", Some(parent.place));
    v.revise_project(parent.place, |rev| {
        rev.seats.lead = Some(parent_lead.person);
        rev.seats.members = vec![parent_lead.person];
    });
    let child = Project::at(v.start_child_project("Sub Seed", parent.place, root.place.world));
    let agent = v.let_in_agent("SubAgentLead", Some(child.place));
    let machine = v.host().gate().machine();
    v.name_agent_on(agent.person, machine);
    v.revise_project(child.place, |rev| {
        rev.seats.lead = Some(agent.person);
        rev.seats.members = vec![agent.person];
    });
    for (key, name) in [
        (parent_lead.key, "Renamed By Parent"),
        (agent.key, "Agent Renamed"),
    ] {
        child.rename(&mut v, Some(key), name);
        child.listed(&mut v, None, parent, name);
    }
}

#[test]
fn a_member_and_a_stranger_are_refused_a_rename_and_nothing_is_written() {
    let mut v = Vault::open(Build::default());
    let root = Project::root(&mut v);
    let p = Project::start(&mut v, "Steady Name");
    let other = Project::start(&mut v, "Other Project");
    let lead = v.let_in("Lead", Some(other.place));
    let member = v.let_in("Member", Some(p.place));
    let stranger = v.let_in("StrangerWrite", Some(p.place));
    let ungranted = v.let_in("StrangerNone", None);
    v.revise_project(p.place, |rev| {
        rev.seats.lead = Some(lead.person);
        rev.seats.members = vec![lead.person, member.person];
    });
    let (row, entity) = p.entity(&mut v, None);
    assert_eq!(entity.label, "Steady Name");
    for actor in [member.key, stranger.key] {
        let denied = refused(v.rename_project(Some(actor), p.id, "Hijacked", p.place));
        assert_eq!(denied.word, words::RENAME_LEAD_OR_BOARD_ONLY);
        assert!(denied.why.contains("lead") && denied.why.contains("board"));
    }
    let missing = ProjectId::of(&[b"no such project"]);
    for (key, id, place, word) in [
        (
            Some(ungranted.key),
            p.id,
            p.place,
            Name::new("grant.missing_power"),
        ),
        (
            Some(lead.key),
            p.id,
            other.place,
            Name::new("gate.outside_the_place"),
        ),
        (None, missing, root.place, words::UNKNOWN_PROJECT),
    ] {
        assert_eq!(
            refused(v.rename_project(key, id, "Hijacked", place)).word,
            word
        );
    }
    let (after, body) = p.entity(&mut v, None);
    assert_eq!(after.version(), row.version());
    assert_eq!(body, entity);
    p.listed(&mut v, None, root, "Steady Name");
}

#[test]
fn an_owner_on_no_board_of_the_project_renames_it_through_the_root() {
    let mut v = Vault::open(Build::default());
    let root = Project::root(&mut v);
    let second = v.let_in_owner("Bea");
    let p = Project::start(&mut v, "Isolated Board");
    let local = v.let_in("LocalBoard", Some(p.place));
    v.revise_project(p.place, |rev| {
        rev.seats.lead = None;
        rev.seats.board = vec![local.person];
        rev.seats.members = vec![local.person];
    });
    let seats = v
        .owner::<_, Option<Seats>>(project::READ_SEATS, &p.id, p.place)
        .unwrap();
    for owner in [v.owner_person(), second.person] {
        assert!(!seats.board.contains(&owner));
        assert_ne!(seats.lead, Some(owner));
    }
    for (who, name) in [
        (Some(second.key), "Owner Named"),
        (None, "Root Owner Named"),
    ] {
        p.rename(&mut v, who, name);
        p.listed(&mut v, None, root, name);
    }
}

#[test]
fn a_project_renamed_twice_back_reads_its_first_name() {
    let mut v = Vault::open(Build::default());
    let root = Project::root(&mut v);
    let p = Project::start(&mut v, "First Name");
    let lead = v.let_in("Lead", Some(p.place));
    v.revise_project(p.place, |rev| {
        rev.seats.lead = Some(lead.person);
        rev.seats.members = vec![lead.person];
    });
    for (who, name) in [(Some(lead.key), "Second Name"), (None, "First Name")] {
        p.rename(&mut v, who, name);
        p.listed(&mut v, None, root, name);
    }
    let (_, entity) = p.entity(&mut v, None);
    assert!(entity.fields.is_empty());
    assert_eq!(entity.label, "First Name");
    p.indexed(&mut v, None, "First Name", "First", "Second");
}

#[test]
fn a_renamed_projects_new_name_is_read_on_a_second_machine() {
    let mut first = Vault::open(Build::default());
    let root = Project::root(&mut first);
    let p = Project::start(&mut first, "Born Name");
    let who = Some(first.let_in("Reader", Some(root.place)).key);
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let seen = |v: &mut Vault, name: &str| {
        p.listed(v, who, root, name);
        assert_eq!(p.entity(v, who).1.label, name);
    };
    seen(&mut second, "Born Name");
    p.rename(&mut first, None, "Renamed Abroad");
    first.exchange_with(&mut second);
    seen(&mut second, "Renamed Abroad");
    p.indexed(&mut second, who, "Renamed Abroad", "Abroad", "Born");
}

#[test]
fn the_root_project_follows_the_rule_or_is_refused_with_a_word() {
    let mut v = Vault::open(Build::default());
    let p = Project::root(&mut v);
    assert_eq!(p.entity(&mut v, None).1.label, "vault");
    let member = v.let_in("RootMember", Some(p.place));
    let stranger = v.let_in("RootStranger", Some(p.place));
    let lead = v.let_in_agent("Companion", Some(p.place));
    let machine = v.host().gate().machine();
    v.name_agent_on(lead.person, machine);
    v.revise_project_by_id(p.id, p.place, |rev| {
        rev.seats.lead = Some(lead.person);
        rev.seats.members.extend([member.person, lead.person]);
    });
    for key in [member.key, stranger.key] {
        let denial = refused(v.rename_project(Some(key), p.id, "Root", p.place));
        assert_eq!(denial.word, words::RENAME_LEAD_OR_BOARD_ONLY);
    }
    assert_eq!(p.entity(&mut v, None).1.label, "vault");
    p.rename(&mut v, None, "House Main");
    assert_eq!(p.entity(&mut v, None).1.label, "House Main");
    p.indexed(&mut v, None, "House Main", "House", "vault");
    p.rename(&mut v, Some(lead.key), "Studio");
    assert_eq!(p.entity(&mut v, None).1.label, "Studio");
    let root_lead: Option<PersonId> = v.owner(project::READ_ROOT_LEAD, &Nothing, p.place);
    assert_eq!(root_lead, Some(lead.person));
    let child = Project::start(&mut v, "Under Studio");
    let children: Vec<Child> = v.owner(project::READ_CHILDREN, &p.id, p.place);
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].project, child.id);
    assert_eq!(children[0].name.as_deref(), Some("Under Studio"));
}

#[test]
fn names_accepted_at_start_and_rename_round_trip_verbatim() {
    let mut v = Vault::open(Build::default());
    let root = Project::root(&mut v);
    for candidate in ["", "   ", "Trace sale + RL", "two\nlines"] {
        let born = Project::start(&mut v, candidate);
        assert_eq!(born.entity(&mut v, None).1.label, candidate);
        let p = Project::start(&mut v, "before");
        p.rename(&mut v, None, candidate);
        assert_eq!(p.entity(&mut v, None).1.label, candidate);
        p.listed(&mut v, None, root, candidate);
    }
}

#[test]
fn a_name_the_cards_confirm_would_not_take_is_refused_by_the_rename() {
    let world = log_place();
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
        ..stamp("rename")
    };
    let row = |kind, bytes| Row::new(kind, place, stamp, bytes);
    let initial = EntityBody::new(KIND_PROJECT, "safe-start");
    let view = Rows(
        [
            (
                revision_key(project, rev.id()),
                row(KIND_REVISION, encode(&rev)),
            ),
            (in_force_key(project), row(KIND_IN_FORCE, encode(&in_force))),
            (
                RowKey::by_id(TABLE_ENTITY, project.0),
                row(KIND_PROJECT, encode(&initial)),
            ),
        ]
        .into(),
    );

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
