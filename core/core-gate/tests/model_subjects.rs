//! What a model can cite, from a row's declared kind and key alone: the prefix of its alias and its
//! own long id. Every key here is written by its owner's own key function where the owner has one;
//! the kept turn and the note it cites are read back out of a store.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::Gate;
use core_people::person::KIND_PERSON;
use core_project::revision::{home_room_of, place_of};
use core_project::{KIND_PROJECT, ProjectId};
use core_rows::conversation::{
    ConversationId, MessageId, SessionId, TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION,
    TABLE_TURN, TurnBody, TurnId, conversation_key, message_key, session_key, turn_key,
};
use core_rows::memory::{
    ClaimId, EntityBody, EntityId, RecordId, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, claim_key,
    entity_draft, record_key,
};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, Change, Draft, RowKey, Stamp, View};
use core_run::{KIND_WORK, WorkId, work_key};
use core_scope::{KIND_ROOM_ROSTER, KIND_THREAD_AUDIENCE, TABLE_ROOM, TABLE_THREAD};
use proofs_harness::proptest::array::uniform3;
use proofs_harness::proptest::option;
use proofs_harness::{claim, hold};
use std::collections::{BTreeMap, BTreeSet};

const NOTE: Name = Name::new("notes.note");
const PRIVATE_NOTE: Name = Name::new("notes.private_note");
const TASK: Name = Name::new("tasks.task");
const CODE_RUN: Name = Name::new("codemode.run");

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.model_subjects"), &[name.as_bytes()])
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

/// MUST PROVE: one kept turn citing a note. The turn's key begins with its conversation, and the
/// note's table holds people and tasks too; the answers are the very turn and the very note, for
/// the puts before they are committed and for the rows read back.
#[test]
fn a_kept_turn_citing_a_note_gives_the_very_turn_and_the_very_note() {
    let note = EntityId(id("note"));
    let conversation = ConversationId(id("conversation"));
    let turn = TurnId(id("turn"));
    let place = Place::whole_world(id("world"));
    let said = TurnBody {
        conversation,
        session: SessionId(id("session")),
        author: id("author"),
        at: Moment(1),
        follows: None,
        thread: None,
        text: format!("The kettle is on: see {}", note.0.to_hex()),
        level: 0,
        kept: Vec::new(),
    };
    let puts = [
        entity_draft(note, place, &EntityBody::new(NOTE, "Kettle")),
        Draft::in_form(turn_key(conversation, turn), TABLE_TURN, place, &said).expect("a turn"),
    ];
    let named = puts
        .each_ref()
        .map(|put| Gate::model_subject(&put.kind, &put.key));
    assert_eq!(named, [Some(("no", note.0)), Some(("tn", turn.0))]);

    let (store, mut writer) = core_store::Store::open_in_memory();
    let batch = puts.into_iter().fold(Batch::new(), Batch::put);
    let who = id("writer");
    let stamp = Stamp {
        who,
        when: Moment(1),
        basis: id("act"),
        machine: id("machine"),
    };
    writer
        .apply(Change::from_batch(batch, &stamp))
        .expect("the turn and its note are kept");
    let view = store.snapshot();

    let kept = view.scan(&TABLE_TURN, b"");
    let [(key, row)] = kept.as_slice() else {
        panic!("one turn is kept: {kept:?}")
    };
    let subject = Gate::model_subject(&row.kind, &RowKey::new(TABLE_TURN, key.clone()));
    assert_eq!(subject, Some(("tn", turn.0)));
    assert_ne!(
        subject.map(|(_, own)| own),
        Some(conversation.0),
        "not the conversation"
    );

    let text = row.read_in_form::<TurnBody>().expect("the turn reads").text;
    let cited = text
        .split(' ')
        .find_map(core_base::hex::decode::<33>)
        .expect("a full id in it");
    let cited = entity(Id::from_stored(&cited).expect("a stored id"));
    let row = view.get(&cited).expect("the cited note stands");
    assert_eq!(Gate::model_subject(&row.kind, &cited), Some(("no", note.0)));
}

#[test]
fn every_kind_on_the_card_gives_its_prefix_and_its_own_id() {
    for (kind, key, prefix, own) in reserved().into_iter().chain(ordinary()) {
        assert_eq!(
            Gate::model_subject(&kind, &key),
            Some((prefix, own)),
            "{kind}"
        );
    }
}

/// One table, one key: the declared kind alone tells a note, a task, a person and a project apart,
/// and the two kinds of note are one sort of object.
#[test]
fn kinds_that_share_a_table_are_told_apart_by_kind() {
    let key = entity(id("own"));
    let prefix = |kind: Name| Gate::model_subject(&kind, &key).map(|(prefix, _)| prefix);
    assert_eq!(prefix(NOTE), Some("no"));
    assert_eq!(prefix(PRIVATE_NOTE), prefix(NOTE));
    assert_eq!(prefix(TASK), Some("tk"));
    assert_eq!(prefix(KIND_PERSON), Some("pr"));
    assert_eq!(prefix(KIND_PROJECT), Some("pj"));
}

/// A key that is cut, longer, not made of stored ids, or a row that hangs under the object is not
/// the object, for every kind that has an answer.
#[test]
fn a_key_of_another_layout_names_nothing() {
    for (kind, key, ..) in reserved().into_iter().chain(ordinary()) {
        let whole = key.key;
        let mut others = vec![
            Vec::new(),
            whole[..whole.len() - 1].to_vec(),
            whole[33..].to_vec(),
            [&whole[..], &[0]].concat(),
            [&whole[..], b"/seal"].concat(),
            [&whole[..], &id("under").to_stored()].concat(),
            id("own").to_hex().into_bytes(),
        ];
        for at in (0..whole.len()).step_by(33) {
            let mut no_id = whole.clone();
            no_id[at] = 0;
            others.push(no_id);
        }
        for other in others {
            let key = RowKey::new(key.table.clone(), other);
            assert_eq!(Gate::model_subject(&kind, &key), None, "{kind} at {key:?}");
        }
    }
}

/// A kind with a prefix of its own never falls back to the ordinary answer of a shared table.
#[test]
fn a_reserved_kind_in_a_table_that_is_not_its_own_names_nothing() {
    let two = claim_key(EntityId(id("subject")), ClaimId(id("own"))).key;
    for (kind, own, ..) in reserved() {
        for table in [
            TABLE_ENTITY,
            TABLE_RECORD,
            TABLE_CLAIM,
            Name::new("test.other"),
        ] {
            if table == own.table {
                continue;
            }
            for bytes in [own.key.clone(), two.clone()] {
                let key = RowKey::new(table.clone(), bytes);
                assert_eq!(Gate::model_subject(&kind, &key), None, "{kind} in {table}");
            }
        }
    }
}

/// Memory's own kinds are ordinary things that are known: each answers in its own table and layout,
/// and in no other shared table does one pass for an ordinary thing of that table.
#[test]
fn known_memory_kinds_in_wrong_table_name_nothing() {
    let (own, subject) = (id("own"), id("subject"));
    let on_entity = entity(own);
    let on_record = record_key(RecordId(own));
    let on_claim = claim_key(EntityId(subject), ClaimId(own));

    let kind = Name::new("memory.claim");
    assert_eq!(Gate::model_subject(&kind, &on_claim), Some(("cl", own)));
    assert_eq!(Gate::model_subject(&kind, &entity(subject)), None);
    assert_eq!(Gate::model_subject(&kind, &on_entity), None);
    assert_eq!(Gate::model_subject(&kind, &on_record), None);
    let one_id = RowKey::by_id(TABLE_CLAIM, own);
    assert_eq!(Gate::model_subject(&kind, &one_id), None);

    let kind = Name::new("memory.record");
    assert_eq!(Gate::model_subject(&kind, &on_record), Some(("rc", own)));
    assert_eq!(Gate::model_subject(&kind, &on_entity), None);
    assert_eq!(Gate::model_subject(&kind, &on_claim), None);

    let kind = Name::new("memory.contact");
    assert_eq!(Gate::model_subject(&kind, &on_entity), Some(("en", own)));
    assert_eq!(Gate::model_subject(&kind, &on_record), None);
    assert_eq!(Gate::model_subject(&kind, &on_claim), None);
}

/// Every kind the core declares, at keys of one, two and three stored ids: only the objects on the
/// card answer, each at its own layout. Grants, acts, custody, revisions, tries, a room's
/// description and its project, and every other system row name nothing.
#[test]
fn of_the_cores_own_kinds_only_the_ones_a_model_cites_answer() {
    let cited: BTreeMap<&str, (usize, &str)> = BTreeMap::from([
        ("people.person", (1, "pr")),
        ("project.project", (1, "pj")),
        ("scope.room_roster", (1, "rm")),
        ("scope.thread_audience", (1, "th")),
        ("memory.conversation", (1, "cv")),
        ("memory.session", (2, "ss")),
        ("memory.turn", (2, "tn")),
        ("memory.message", (3, "ms")),
        ("run.work", (1, "wk")),
        ("memory.contact", (1, "en")),
        ("memory.record", (1, "rc")),
        ("memory.claim", (2, "cl")),
    ]);
    let core = core_gate::tables::core_decl().expect("the core's declaration is whole");
    let mut seen = BTreeSet::new();
    for kind in &core.kinds {
        for ids in 1..=3 {
            let own: Vec<Id> = (0..ids).map(|n| id(&n.to_string())).collect();
            let bytes: Vec<u8> = own.iter().flat_map(Id::to_stored).collect();
            let named = Gate::model_subject(&kind.name, &RowKey::new(kind.table.clone(), bytes));
            let expected = cited
                .get(kind.name.as_str())
                .filter(|(layout, _)| *layout == ids);
            assert_eq!(
                named,
                expected.map(|(_, prefix)| (*prefix, own[ids - 1])),
                "{}",
                kind.name
            );
        }
        seen.insert(kind.name.as_str().to_string());
    }
    assert!(
        cited.keys().all(|name| seen.contains(*name)),
        "the core declares each of them"
    );
}

/// A pack's own bookkeeping and handles, at a key that is one whole stored id.
#[test]
fn a_packs_bookkeeping_and_handles_name_nothing() {
    let own = id("own");
    for (kind, table) in [
        ("channels.thread", TABLE_RECORD),
        ("channels.binding", Name::new("channels.binding")),
        ("skills.load", TABLE_RECORD),
        ("persona.unadmitted", TABLE_RECORD),
        ("persona.subject", TABLE_ENTITY),
        ("tasks.result", Name::new("tasks.result")),
        ("esign.request", Name::new("esign.request")),
    ] {
        let key = RowKey::by_id(table, own);
        assert_eq!(Gate::model_subject(&Name::new(kind), &key), None, "{kind}");
    }
}

#[test]
fn a_place_gives_each_part_it_holds_and_a_whole_axis_gives_nothing() {
    let [world, facet, relationship, project] =
        ["world", "facet", "relationship", "project"].map(id);
    let note = id("note");
    let whole = Place::whole_world(world);
    let named = |place| Gate::model_subjects(&NOTE, &entity(note), place);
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
    let parts = Gate::model_subjects(&Name::new("grant.grant"), &grant, on_all);
    assert_eq!(parts, [("wd", world), ("fc", facet), ("pj", project)]);
}

/// A project's own row sits in its own place: one `pj`, and its home room as a room.
#[test]
fn a_project_gives_itself_once_and_its_home_room() {
    let (project, world) = (ProjectId(id("project")), id("world"));
    let named = Gate::model_subjects(&KIND_PROJECT, &entity(project.0), place_of(project, world));
    assert_eq!(
        named,
        [
            ("pj", project.0),
            ("rm", home_room_of(project)),
            ("wd", world)
        ]
    );
}

/// What an id really is wins over a reference to it on the relationship axis: the room's own row,
/// the home room of the place's project, the world.
#[test]
fn a_room_on_the_relationship_axis_is_a_room_and_no_relationship() {
    let (room, world, project) = (id("room"), id("world"), ProjectId(id("project")));
    let whole = Place::whole_world(world);
    let holding = |relationship| Place {
        relationship: Axis::One(relationship),
        ..whole
    };

    let row = RowKey::by_id(TABLE_ROOM, room);
    let named = Gate::model_subjects(&KIND_ROOM_ROSTER, &row, holding(room));
    assert_eq!(named, [("rm", room), ("wd", world)]);

    let home = home_room_of(project);
    let row = RowKey::by_id(TABLE_ROOM, home);
    let in_project = Place {
        project: Axis::One(project.0),
        ..holding(home)
    };
    let named = Gate::model_subjects(&KIND_ROOM_ROSTER, &row, in_project);
    assert_eq!(named, [("rm", home), ("wd", world), ("pj", project.0)]);

    let note = id("note");
    let named = Gate::model_subjects(&NOTE, &entity(note), in_project);
    assert_eq!(
        named,
        [("no", note), ("wd", world), ("pj", project.0), ("rm", home)]
    );
    let named = Gate::model_subjects(&NOTE, &entity(note), holding(world));
    assert_eq!(named, [("no", note), ("wd", world)]);
}

/// A room on the relationship axis that nothing in the call says is a room: a row that only refers
/// to it leaves it out, so it never stands as `rl` against the `rm` of the room's own row,
/// whichever of the two is read first. A project's home room is one too where the place does not
/// hold the project.
#[test]
fn unresolved_room_on_relationship_axis_is_deferred() {
    let (note, room, world) = (id("note"), id("room"), id("world"));
    let project = ProjectId(id("project"));
    let home = home_room_of(project);
    let holding = |relationship| Place {
        relationship: Axis::One(relationship),
        ..Place::whole_world(world)
    };

    let named = Gate::model_subjects(&NOTE, &entity(note), holding(room));
    assert_eq!(named, [("no", note), ("wd", world)]);
    let row = RowKey::by_id(TABLE_ROOM, room);
    let named = Gate::model_subjects(&KIND_ROOM_ROSTER, &row, holding(room));
    assert_eq!(named, [("rm", room), ("wd", world)]);

    let named = Gate::model_subjects(&NOTE, &entity(note), holding(home));
    assert_eq!(named, [("no", note), ("wd", world)]);
    let in_project = Place {
        project: Axis::One(project.0),
        ..holding(home)
    };
    let named = Gate::model_subjects(&NOTE, &entity(note), in_project);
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

        let named = Gate::model_subjects(kind, &key, place);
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
