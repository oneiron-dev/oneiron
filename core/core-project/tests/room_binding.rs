//! Public project edits and room binding, including reads through the parent.

use core_people::PersonKind;
use core_project as project;
use core_project::moves::*;
use core_project::read::{children, history};
use core_project::*;
use core_rows::memory::{EntityId, TABLE_ENTITY, entity_draft, read_entity};
use core_rows::scope::Moment;
use core_rows::store::{Batch, RowKey};
use core_store::Snapshot;
use proptest::prelude::*;

#[path = "../src/tests/fixture.rs"]
mod fixture;
use fixture::*;

#[test]
fn another_home_room_than_the_cards_is_refused() {
    let (v, mut m, root) = single();
    let ann = person("ann");
    let request = plan("sub", &[root], Some("lou"), &["ann"], &["ann", "lou"]);
    let (key, batch) = propose(&m.view(), request, ann, ann, false, &v.people, Moment(3)).unwrap();
    m.apply(batch);
    let row = card(&m.view(), key).unwrap();
    let submit = |m: &Machine, room| {
        let birth = v.sign(birth_of_with_home_room(&row, room), "ann");
        confirm(&m.view(), key, &birth, &v.start_values(), &v.handed())
    };
    let wrong = id("another room");
    assert_eq!(submit(&m, wrong).unwrap_err().word, words::BIRTH_NOT_CARD);
    let room = scope_home_room_of(&row, ann);
    m.apply(submit(&m, room).unwrap().batch);
    assert_eq!(submit(&m, wrong).unwrap_err().word, words::HOME_ROOM_FIXED);
    assert!(submit(&m, room).unwrap().batch.is_empty());
}

#[test]
fn board_roles_are_snapshot_local_and_survive_archive_without_changing_project_bytes() {
    use ProjectRole::{Corpus, Workspace};
    let (v, mut m, root) = single();
    let card = plan("Math", &[root], Some("bob"), &["cat"], &["mia"]);
    let child = start(&v, &mut [&mut m], card);
    let set = |view: &Snapshot, p, role, who| {
        set_project_role(view, p, role, person(who), &v.handed(), Moment(5))
    };
    for by in ["bob", "mia", "eve"] {
        for role in [Corpus, Workspace] {
            assert_eq!(set(&m.view(), child, role, by).unwrap_err().word, words::LEAD_MAY_ONLY_REMOVE);
        }
    }
    let missing = ProjectId::of(&[b"missing"]);
    assert_eq!(set(&m.view(), missing, Corpus, "ann").unwrap_err().word, words::UNKNOWN_PROJECT);
    assert_eq!(read_project_role(&m.view(), missing), None);

    for (p, by) in [(root, "ann"), (child, "cat")] {
        let bytes = |view: &Snapshot| postcard::to_allocvec(&read_project(view, p).unwrap()).unwrap();
        let first = m.view();
        m.apply(set(&first, p, Corpus, by).unwrap());
        let corpus = m.view();
        assert!(set(&corpus, p, Corpus, by).unwrap().is_empty());
        assert_eq!(bytes(&corpus), bytes(&first));
        for status in [ProjectStatus::Archived, ProjectStatus::Active] {
            let batch = set_status(&m.view(), p, status, person(by), &v.handed(), Moment(6));
            m.apply(batch.unwrap());
            assert_eq!(read_project(&m.view(), p).unwrap().status, status);
            assert_eq!(read_project_role(&m.view(), p), Some(Corpus));
        }
        m.apply(set(&m.view(), p, Workspace, by).unwrap());
        assert_eq!(read_project_role(&first, p), Some(Workspace));
        assert_eq!(read_project_role(&corpus, p), Some(Corpus));
        assert_eq!(read_project_role(&m.view(), p), Some(Workspace));
        assert_eq!(history(&m.view(), p), history(&first, p));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn project_edits_check_standing_first_and_only_change_the_requested_field(
        seated in any::<[bool; 7]>(),
        agent in any::<bool>(),
        absent in any::<bool>(),
        initially_archived in any::<bool>(),
        target_archived in any::<bool>(),
        new_name in ".{0,48}",
        symbol in ".{1,16}",
        version in 1u64..,
    ) {
        let [is_in, owner, parent_lead, parent_board, lead, board, member] = seated;
        let mut v = Vault::new();
        let mut m = Machine::new("p");
        let ann = person("ann");
        let who = if agent { "lou" } else { "mia" };
        let actor = person(who);
        let (root, batch) = first_commit(&m.view(), ann, PersonKind::Human, vault_place(), Moment(1)).unwrap();
        m.apply(batch);
        let mut add = |name, parent, lead, board, member| {
            let seats = |include| if include { vec!["bob", who] } else { vec!["bob"] };
            let by = if lead { who } else { "cat" };
            let mut request = plan(name, &[parent], Some(by), &seats(board), &seats(member));
            request.goal = Some(GoalRecord { goal: "g".into(), why: None });
            let (key, batch) = propose(&m.view(), request, ann, ann, false, &v.people, Moment(3)).unwrap();
            m.apply(batch);
            let birth = SignedRevision::unsigned(birth_of(&card(&m.view(), key).unwrap()), ann);
            let handed = Handed::new(&v.people, [ann], false);
            let done = confirm(&m.view(), key, &birth, &v.start_values(), &handed).unwrap();
            m.apply(done.batch);
            done.project
        };
        let parent = add("Parent", root, parent_lead, parent_board, false);
        let p = add("Child", parent, lead, board, member);
        let entity = EntityId(p.0);
        let (row, body) = read_entity(&m.view(), &entity).unwrap();
        m.apply(Batch::new().put(entity_draft(entity, row.place, &body.with("custom", "kept"))));
        if !is_in && !absent {
            v.people.put_out(&actor);
        }
        let actor = if !is_in && absent { person("out") } else { actor };
        let owners = [Some(ann), (owner && is_in).then_some(actor)];
        let handed = Handed::new(&v.people, owners.into_iter().flatten(), false);
        if initially_archived {
            m.apply(archive(&m.view(), p, ann, &handed, Moment(5)).unwrap());
        }

        let denied = if !is_in {
            Some(words::NOT_IN_VAULT)
        } else if owner || parent_lead || parent_board || lead || board {
            None
        } else {
            Some(words::RENAME_LEAD_OR_BOARD_ONLY)
        };
        let view = m.view();
        let at = Moment(6);
        let picture = Face::File { file: id("tile"), version };
        let face = set_face(&view, p, Some(picture), actor, &handed, at, |_, _| {
            assert!(denied.is_none(), "file probe before authorization");
            Ok(Batch::new())
        });
        let text = set_symbol(&view, p, Some(symbol), actor, &handed, at, || {
            assert!(denied.is_none(), "limit read before authorization");
            Ok(0)
        });
        prop_assert_eq!(face.err().map(|r| r.word), denied.clone());
        prop_assert_eq!(text.unwrap_err().word, denied.clone().unwrap_or(words::SYMBOL_TOO_LONG));

        let status = if target_archived { archive } else { restore };
        let rename = rename(&view, p, &new_name, actor, &handed, at);
        if let Some(word) = denied {
            prop_assert_eq!(rename.unwrap_err().word, word.clone());
            prop_assert_eq!(status(&view, p, actor, &handed, at).unwrap_err().word, word);
            return Ok(());
        }

        let (row, mut expected) = read_entity(&view, &entity).unwrap();
        let check = |after: Snapshot, body: &core_rows::memory::EntityBody, state| {
            let (stored, actual) = read_entity(&after, &entity).unwrap();
            assert_eq!(stored.place, row.place);
            assert_eq!(&actual, body);
            assert_eq!(read_in_force(&after, p), read_in_force(&view, p));
            assert_eq!(history(&after, p), history(&view, p));
            assert_eq!(roster(&after, p), roster(&view, p));
            assert_eq!(parent_chain(&after, p).unwrap(), parent_chain(&view, p).unwrap());
            assert!(!core_memory::is_archived(&after, &RowKey::by_id(TABLE_ENTITY, p.0)));
            let shown = read_project(&after, p).unwrap();
            assert_eq!(shown.name.as_deref(), Some(new_name.as_str()));
            assert_eq!(shown.status, state);
            assert_eq!(children(&after, parent), [shown]);
            assert_eq!(read_project(&after, parent).unwrap().status, ProjectStatus::Active);
        };
        m.apply(rename.unwrap());
        expected.label = new_name.clone();
        let state = |archived| if archived { ProjectStatus::Archived } else { ProjectStatus::Active };
        check(m.view(), &expected, state(initially_archived));
        let batch = status(&m.view(), p, actor, &handed, at).unwrap();
        prop_assert_eq!(batch.is_empty(), initially_archived == target_archived);
        m.apply(batch);
        if target_archived {
            expected.fields.insert("status".into(), "archived".into());
        } else {
            expected.fields.remove("status");
        }
        check(m.view(), &expected, state(target_archived));
    }
}
