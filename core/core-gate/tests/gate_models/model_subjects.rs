//! Model citations use the row's own key layout and the axes of its place.
//! An ambiguous relationship must wait until its target can be resolved.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::Gate;
use core_gate::tables::{build_tables, core_decl};
use core_pack::Tables;
use core_pack_api::{Citation, Declaration, Version};
use core_people::person::KIND_PERSON;
use core_project::revision::home_room_of;
use core_project::{KIND_PROJECT, ProjectId};
use core_rows::conversation::{
    ConversationId, MessageId, SessionId, TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION,
    TABLE_TURN, TurnId, conversation_key, message_key, session_key, turn_key,
};
use core_rows::memory::{
    ClaimId, EntityId, RecordId, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, claim_key, record_key,
};
use core_rows::scope::{Axis, Place};
use core_rows::store::{KindDecl, RowKey, Shape};
use core_run::{KIND_WORK, WorkId, work_key};
use core_scope::{KIND_ROOM_ROSTER, KIND_THREAD_AUDIENCE, TABLE_ROOM, TABLE_THREAD};
use core_store::Store;
use proofs_harness::proptest::array::uniform3;
use proofs_harness::proptest::option;
use proofs_harness::{Held, claim, hold};
use std::collections::BTreeSet;

const NOTE: Name = Name::new("notes.note");
const PRIVATE_NOTE: Name = Name::new("notes.private_note");
const TASK: Name = Name::new("tasks.task");
const CODE_RUN: Name = Name::new("codemode.run");

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.model_subjects"), &[name.as_bytes()])
}

/// The tables of a program with the packs of these kinds, each of which says the letters its kinds are cited by.
fn tables() -> Tables {
    let entity = Shape::Entity { document: None };
    let says = [
        (
            "notes",
            TABLE_ENTITY,
            entity,
            "no",
            vec![NOTE, PRIVATE_NOTE],
        ),
        ("tasks", TABLE_ENTITY, entity, "tk", vec![TASK]),
        (
            "codemode",
            TABLE_RECORD,
            Shape::Record,
            "rn",
            vec![CODE_RUN],
        ),
    ];
    let packs = says.map(|(pack, table, shape, letters, kinds)| {
        let mut d = Declaration::new(Name::new(pack), Version::new(1, 0, 0));
        for kind in kinds {
            d.kinds
                .push(KindDecl::new(kind.clone(), table.clone(), shape));
            d.cited.push((kind, Citation::As(letters.into())));
        }
        d
    });
    let (nothing_installed, _) = Store::open_in_memory();
    let core = core_decl().unwrap();
    build_tables(&core, &packs, &nothing_installed.snapshot()).unwrap()
}

fn entity(own: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, own)
}

// Keep the composite-key prefixes constant while varying the final subject.
fn subjects(own: Id) -> Vec<(Name, RowKey, &'static str)> {
    let conversation = ConversationId(id("conversation"));
    let turn = TurnId(id("turn"));
    let session = session_key(conversation, SessionId(own));
    let message = message_key(conversation, turn, MessageId(own));
    let claim = claim_key(EntityId(id("subject")), ClaimId(own));
    let record = record_key(RecordId(own));
    vec![
        (NOTE, entity(own), "no"),
        (PRIVATE_NOTE, entity(own), "no"),
        (KIND_PERSON, entity(own), "pr"),
        (TASK, entity(own), "tk"),
        (KIND_PROJECT, entity(own), "pj"),
        (KIND_ROOM_ROSTER, RowKey::by_id(TABLE_ROOM, own), "rm"),
        (KIND_THREAD_AUDIENCE, RowKey::by_id(TABLE_THREAD, own), "th"),
        (
            TABLE_CONVERSATION,
            conversation_key(ConversationId(own)),
            "cv",
        ),
        (TABLE_SESSION, session, "ss"),
        (TABLE_TURN, turn_key(conversation, TurnId(own)), "tn"),
        (TABLE_MESSAGE, message, "ms"),
        (CODE_RUN, record.clone(), "rn"),
        (KIND_WORK, work_key(WorkId(own)), "wk"),
        (Name::new("memory.contact"), entity(own), "en"),
        (Name::new("calendar.event"), entity(own), "en"),
        (Name::new("memory.record"), record.clone(), "rc"),
        (Name::new("mail.message"), record, "rc"),
        (Name::new("memory.claim"), claim.clone(), "cl"),
        (Name::new("crm.cadence"), claim, "cl"),
    ]
}

#[test]
fn known_memory_kinds_in_wrong_table_name_nothing() {
    let tables = tables();
    let own = id("own");
    for (kind, key, prefix) in subjects(own) {
        assert_eq!(
            Gate::model_subject(&tables, &kind, &key),
            Some((prefix, own)),
            "{kind}"
        );
    }
    let subject = id("subject");
    let claim = claim_key(EntityId(subject), ClaimId(own));
    let keys = [entity(own), record_key(RecordId(own)), claim];
    for (valid, kind) in ["memory.contact", "memory.record", "memory.claim"]
        .into_iter()
        .enumerate()
    {
        for (i, key) in keys.iter().enumerate() {
            if i != valid {
                assert_eq!(
                    Gate::model_subject(&tables, &Name::new(kind), key),
                    None,
                    "{kind}"
                );
            }
        }
    }
    for malformed in [entity(subject), RowKey::by_id(TABLE_CLAIM, own)] {
        assert_eq!(
            Gate::model_subject(&tables, &Name::new("memory.claim"), &malformed),
            None
        );
    }
}

#[test]
fn a_place_gives_each_part_it_holds_and_a_whole_axis_gives_nothing() {
    let tables = tables();
    let [note, world, facet, project, room] = ["note", "world", "facet", "project", "room"].map(id);
    let whole = Place::whole_world(world);
    let named = |place| Gate::model_subjects(&tables, &NOTE, &entity(note), place);
    let base = [("no", note), ("wd", world)];
    assert_eq!(named(whole), base);
    let at_facet = Place {
        facet: Axis::One(facet),
        ..whole
    };
    let at_project = Place {
        project: Axis::One(project),
        ..whole
    };
    assert_eq!(
        named(at_facet),
        [("no", note), ("wd", world), ("fc", facet)]
    );
    assert_eq!(
        named(at_project),
        [("no", note), ("wd", world), ("pj", project)]
    );

    // Only a roster or a matching project identifies a relationship as a room.
    let holding = |relationship| Place {
        relationship: Axis::One(relationship),
        ..whole
    };
    let home = home_room_of(ProjectId(project));
    let relationship = id("relationship");
    for unresolved in [room, relationship, home] {
        assert_eq!(named(holding(unresolved)), base);
    }
    let roster = RowKey::by_id(TABLE_ROOM, room);
    assert_eq!(
        Gate::model_subjects(&tables, &KIND_ROOM_ROSTER, &roster, holding(room)),
        [("rm", room), ("wd", world)]
    );
    let in_project = Place {
        relationship: Axis::One(home),
        ..at_project
    };
    assert_eq!(
        named(in_project),
        [("no", note), ("wd", world), ("pj", project), ("rm", home)]
    );

    let kind = Name::new("grant.grant");
    let grant = RowKey::by_id(kind.clone(), id("grant"));
    let all = Place {
        facet: at_facet.facet,
        project: at_project.project,
        ..holding(relationship)
    };
    let parts = Gate::model_subjects(&tables, &kind, &grant, all);
    assert_eq!(parts, [("wd", world), ("fc", facet), ("pj", project)]);
}

// The small pool deliberately aliases row ids, place axes and home rooms.
#[test]
fn each_id_is_named_once_and_a_reference_never_hides_what_is_known() -> Held {
    let tables = tables();
    let homes = ["a", "b"].map(|name| home_room_of(ProjectId(id(name))));
    let pool = [id("a"), id("b"), id("c"), id("d"), homes[0], homes[1]];
    let kinds = pool.map(subjects);
    let any = 0..pool.len();
    let cases = (
        0..kinds[0].len(),
        any.clone(),
        any.clone(),
        uniform3(option::of(any)),
    );
    hold("model_subjects", cases, |(kind, own, world, axes)| {
        let (kind, key, prefix) = &kinds[own][kind];
        let (own, world) = (pool[own], pool[world]);
        let [facet, relationship, project] = axes.map(|index| index.map(|i| pool[i]));
        let axis = |id: Option<Id>| id.map_or(Axis::Whole, Axis::One);
        let place = Place {
            world,
            facet: axis(facet),
            relationship: axis(relationship),
            project: axis(project),
        };
        let named = Gate::model_subjects(&tables, kind, key, place);
        claim(
            named.first() == Some(&(*prefix, own)),
            "the row's own answer comes first",
        )?;
        let ids: BTreeSet<Id> = named.iter().map(|(_, id)| *id).collect();
        claim(ids.len() == named.len(), "an id has two prefixes")?;

        let own_home = (*prefix == "pj").then(|| home_room_of(ProjectId(own)));
        let place_home = project
            .map(|id| home_room_of(ProjectId(id)))
            .filter(|home| relationship == Some(*home));
        let parts = [
            ("wd", Some(world)),
            ("fc", facet),
            ("pj", project),
            ("rm", own_home),
            ("rm", place_home),
        ];
        let mut known = BTreeSet::from([own]);
        known.extend(parts.iter().filter_map(|(_, id)| *id));
        claim(
            ids == known,
            "expected exactly the row and its resolved place ids",
        )?;
        for &(prefix, id) in &named[1..] {
            claim(
                parts.contains(&(prefix, Some(id))),
                "a prefix is not true of its id",
            )?;
        }
        Ok(())
    })
}
