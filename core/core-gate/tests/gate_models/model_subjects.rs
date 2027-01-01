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
use proofs_harness::{claim, hold};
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
    let [world, facet, relationship, project] =
        ["world", "facet", "relationship", "project"].map(id);
    let (tables, note) = (tables(), id("note"));
    let whole = Place::whole_world(world);
    let named = |place| Gate::model_subjects(&tables, &NOTE, &entity(note), place);
    assert_eq!(named(whole), [("no", note), ("wd", world)]);
    let at_facet = Place {
        facet: Axis::One(facet),
        ..whole
    };
    assert_eq!(
        named(at_facet),
        [("no", note), ("wd", world), ("fc", facet)]
    );
    let at_project = Place {
        project: Axis::One(project),
        ..whole
    };
    assert_eq!(
        named(at_project),
        [("no", note), ("wd", world), ("pj", project)]
    );
    let at_relationship = Place {
        relationship: Axis::One(relationship),
        ..whole
    };
    // Nothing here says what the id on this axis is, so it is left out: no `rl` by a guess.
    assert_eq!(named(at_relationship), [("no", note), ("wd", world)]);

    // A row that is no object of its own still sits in a place that a model can cite.
    let grant = RowKey::by_id(Name::new("grant.grant"), id("grant"));
    let on_two = Place {
        project: Axis::One(project),
        ..at_facet
    };
    let on_all = Place {
        relationship: Axis::One(relationship),
        ..on_two
    };
    let parts = Gate::model_subjects(&tables, &Name::new("grant.grant"), &grant, on_all);
    assert_eq!(parts, [("wd", world), ("fc", facet), ("pj", project)]);
}

/// A room on the relationship axis that nothing in the call says is a room: a row that only refers
/// to it leaves it out, so it never stands as `rl` against the `rm` of the room's own row,
/// whichever of the two is read first. A project's home room is one too where the place does not
/// hold the project.
#[test]
fn unresolved_room_on_relationship_axis_is_deferred() {
    let tables = tables();
    let (note, room, world) = (id("note"), id("room"), id("world"));
    let project = ProjectId(id("project"));
    let home = home_room_of(project);
    let holding = |relationship| Place {
        relationship: Axis::One(relationship),
        ..Place::whole_world(world)
    };

    let named = Gate::model_subjects(&tables, &NOTE, &entity(note), holding(room));
    assert_eq!(named, [("no", note), ("wd", world)]);
    let row = RowKey::by_id(TABLE_ROOM, room);
    let named = Gate::model_subjects(&tables, &KIND_ROOM_ROSTER, &row, holding(room));
    assert_eq!(named, [("rm", room), ("wd", world)]);

    let named = Gate::model_subjects(&tables, &NOTE, &entity(note), holding(home));
    assert_eq!(named, [("no", note), ("wd", world)]);
    let in_project = Place {
        project: Axis::One(project.0),
        ..holding(home)
    };
    let named = Gate::model_subjects(&tables, &NOTE, &entity(note), in_project);
    assert_eq!(
        named,
        [("no", note), ("wd", world), ("pj", project.0), ("rm", home)]
    );
}

/// The law of the plural form, over any row and any place, with few enough ids that they meet: the
/// row's own answer first, each id once and under a prefix that is true of it, nothing added, and
/// nothing left out but an id on the relationship axis that nothing else explains: it is no `rl`.
#[test]
fn each_id_is_named_once_and_a_reference_never_hides_what_is_known() {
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
    let held = hold("model_subjects", cases, |(kind, own, world, axes)| {
        let (kind, key, prefix) = &kinds[own][kind];
        let (own, world) = (pool[own], pool[world]);
        let axis = |at: Option<usize>| at.map_or(Axis::Whole, |at| Axis::One(pool[at]));
        let [facet, relationship, project] = axes.map(axis);
        let place = Place {
            world,
            facet,
            relationship,
            project,
        };

        let named = Gate::model_subjects(&tables, kind, key, place);
        claim(
            named.first() == Some(&(*prefix, own)),
            "the row's own answer comes first",
        )?;
        let ids: BTreeSet<Id> = named.iter().map(|(_, id)| *id).collect();
        claim(ids.len() == named.len(), "an id has two prefixes")?;

        let one = |axis| match axis {
            Axis::One(id) => Some(id),
            Axis::Whole => None,
        };
        let own_home = (*prefix == "pj").then(|| home_room_of(ProjectId(own)));
        let place_home = one(project)
            .map(|project| home_room_of(ProjectId(project)))
            .filter(|home| relationship == Axis::One(*home));
        let known: BTreeSet<Id> = [own, world]
            .into_iter()
            .chain(own_home)
            .chain(one(facet))
            .chain(one(project))
            .chain(place_home)
            .collect();
        let deferred = one(relationship).filter(|id| !known.contains(id));
        claim(
            deferred.is_none_or(|id| !ids.contains(&id)),
            "an id on the relationship axis that nothing explains is not deferred",
        )?;
        claim(
            ids == known,
            "the ids are not those the row and its place explain",
        )?;

        for (prefix, id) in &named[1..] {
            let holds = match *prefix {
                "wd" => *id == world,
                "fc" => facet == Axis::One(*id),
                "pj" => project == Axis::One(*id),
                "rm" => own_home == Some(*id) || place_home == Some(*id),
                _ => false,
            };
            claim(holds, "a prefix is not true of its id")?;
        }
        Ok(())
    });
    if let Err(fault) = held {
        panic!("{fault}");
    }
}
