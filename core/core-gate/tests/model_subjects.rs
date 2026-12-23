//! What a model can cite, from a row's declared kind and key alone: the prefix of its alias and its
//! own long id. Every key here is written by its owner's own key function where the owner has one;
//! the kept turn and the note it cites are read back out of a store.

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

/// The kinds with a prefix of their own: kind, key, prefix and the object's own long id.
fn reserved() -> Vec<(Name, RowKey, &'static str, Id)> {
    let own = id("own");
    let conversation = ConversationId(id("conversation"));
    let turn = TurnId(id("turn"));
    vec![
        (NOTE, entity(own), "no", own),
        (PRIVATE_NOTE, entity(own), "no", own),
        (KIND_PERSON, entity(own), "pr", own),
        (TASK, entity(own), "tk", own),
        (KIND_PROJECT, entity(own), "pj", own),
        (KIND_ROOM_ROSTER, RowKey::by_id(TABLE_ROOM, own), "rm", own),
        (
            KIND_THREAD_AUDIENCE,
            RowKey::by_id(TABLE_THREAD, own),
            "th",
            own,
        ),
        (
            TABLE_CONVERSATION,
            conversation_key(ConversationId(own)),
            "cv",
            own,
        ),
        (
            TABLE_SESSION,
            session_key(conversation, SessionId(own)),
            "ss",
            own,
        ),
        (TABLE_TURN, turn_key(conversation, TurnId(own)), "tn", own),
        (
            TABLE_MESSAGE,
            message_key(conversation, turn, MessageId(own)),
            "ms",
            own,
        ),
        (CODE_RUN, record_key(RecordId(own)), "rn", own),
        (KIND_WORK, work_key(WorkId(own)), "wk", own),
    ]
}

/// Ordinary things of the core and of any pack, in Memory's shared tables.
fn ordinary() -> Vec<(Name, RowKey, &'static str, Id)> {
    let own = id("own");
    let on_claim = claim_key(EntityId(id("subject")), ClaimId(own));
    vec![
        (Name::new("memory.contact"), entity(own), "en", own),
        (Name::new("calendar.event"), entity(own), "en", own),
        (
            Name::new("memory.record"),
            record_key(RecordId(own)),
            "rc",
            own,
        ),
        (
            Name::new("mail.message"),
            record_key(RecordId(own)),
            "rc",
            own,
        ),
        (Name::new("memory.claim"), on_claim.clone(), "cl", own),
        (Name::new("crm.cadence"), on_claim, "cl", own),
    ]
}

/// Memory's own kinds are ordinary things that are known: each answers in its own table and layout,
/// and in no other shared table does one pass for an ordinary thing of that table.
#[test]
fn known_memory_kinds_in_wrong_table_name_nothing() {
    let tables = tables();
    let (own, subject) = (id("own"), id("subject"));
    let on_entity = entity(own);
    let on_record = record_key(RecordId(own));
    let on_claim = claim_key(EntityId(subject), ClaimId(own));

    let kind = Name::new("memory.claim");
    assert_eq!(
        Gate::model_subject(&tables, &kind, &on_claim),
        Some(("cl", own))
    );
    assert_eq!(Gate::model_subject(&tables, &kind, &entity(subject)), None);
    assert_eq!(Gate::model_subject(&tables, &kind, &on_entity), None);
    assert_eq!(Gate::model_subject(&tables, &kind, &on_record), None);
    let one_id = RowKey::by_id(TABLE_CLAIM, own);
    assert_eq!(Gate::model_subject(&tables, &kind, &one_id), None);

    let kind = Name::new("memory.record");
    assert_eq!(
        Gate::model_subject(&tables, &kind, &on_record),
        Some(("rc", own))
    );
    assert_eq!(Gate::model_subject(&tables, &kind, &on_entity), None);
    assert_eq!(Gate::model_subject(&tables, &kind, &on_claim), None);

    let kind = Name::new("memory.contact");
    assert_eq!(
        Gate::model_subject(&tables, &kind, &on_entity),
        Some(("en", own))
    );
    assert_eq!(Gate::model_subject(&tables, &kind, &on_record), None);
    assert_eq!(Gate::model_subject(&tables, &kind, &on_claim), None);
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
    let kinds = reserved().into_iter().chain(ordinary()).collect::<Vec<_>>();
    let any = 0..pool.len();
    let cases = (
        0..kinds.len(),
        any.clone(),
        any.clone(),
        uniform3(option::of(any)),
    );
    let held = hold("model_subjects", cases, |(kind, own, world, axes)| {
        let (kind, key, prefix, _) = &kinds[kind];
        let (own, world) = (pool[own], pool[world]);
        let mut key = key.clone();
        let hangs_on = key.key.len() - 33;
        key.key.splice(hangs_on.., own.to_stored());
        let axis = |at: Option<usize>| at.map_or(Axis::Whole, |at| Axis::One(pool[at]));
        let [facet, relationship, project] = axes.map(axis);
        let place = Place {
            world,
            facet,
            relationship,
            project,
        };

        let named = Gate::model_subjects(&tables, kind, &key, place);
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
