use super::*;
use crate::test_vault::*;
use crate::view::{Reader, run_sight::RunSight};
use core_memory::{
    Mark, entity_key,
    index::{encode_row_key, order_prefix},
    life::PresenceState,
    shapes::KIND_ERASE_MARK,
};
use core_rows::memory::{EntityBody, Newest};
use core_rows::scope::{Axis, Moment, level};
use core_rows::store::LOOKED_AT_PAST_DEADLINE;
use core_rows::time::{Step, StepObserver};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

#[test]
fn a_walk_of_the_graph_is_timed_as_a_walk() {
    let readings = AtomicU64::new(0);
    let call =
        StepObserver::new(Arc::new(move || readings.fetch_add(1, Ordering::Relaxed))).line_read();
    let v = vault();
    let mut state = read(&v);
    state.snapshot.carry_steps(call.clone());
    let act = NarrowedView::new(&state, BodyOf::Pack(NOTES), owner(), vec![]);
    for step in Step::ALL {
        call.begin(step);
        if step == Step::PackBody {
            act.memory().graph_walk(&act, &[id("node")], 2);
        }
    }
    call.end();
    let times = call.profile_times().unwrap();
    let [rows, words, vector, time, walk] = times.by_kind;
    assert!(walk > 0 && times.reads > 0, "{times:?}");
    assert_eq!([rows, words, vector, time], [0; 4], "{times:?}");
}

#[test]
fn a_pack_body_writes_no_kind_another_pack_declared() {
    let v = vault();
    let act = view(&v, owner());
    let write = |kind| {
        let decl = v.tables.kinds.get(&kind).unwrap();
        let draft = Draft::of(
            RowKey::by_id(decl.table.clone(), id("row")),
            kind,
            world("a"),
            &"row".to_string(),
        );
        act.memory()
            .put_table_row(&act, decl, &context(1), draft, &[])
    };
    write(PLAIN_UNDECL).unwrap();
    for other in [FOREIGN_TABLE, FILE_VERSION] {
        assert_eq!(write(other).unwrap_err().word, words::WRONG_SHAPE);
    }
}

fn newest(place: Place) -> Newest {
    Newest {
        place,
        facet: String::new(),
        edited: false,
    }
}

fn cursor(at: &Newest, key: &RowKey, when: u64) -> Vec<u8> {
    let mut bytes = order_prefix(&at.place, at.edited, &at.facet);
    bytes.extend((u64::MAX - when).to_be_bytes());
    bytes.extend(encode_row_key(key));
    bytes
}

fn erased(v: &mut Vault, name: &str, place: Place, when: u64) -> RowKey {
    let key = RowKey::by_id(FILE_VERSION, id(name));
    let mark = Mark::Erased {
        at: Moment(when),
        case: key.clone(),
        stage: PresenceState::ErasedCompleteOnMachine,
        detail: None,
        kind: Some(FILE_VERSION),
    };
    let row = Draft::of(
        core_memory::mark_key_of(&key),
        KIND_ERASE_MARK,
        place,
        &mark,
    );
    v.apply(Batch::new().put(row), when);
    key
}

#[test]
fn act_memory_newest_filters_hidden_rows_and_erase_recorded_rejects_stood_at_spoof() {
    let mut v = vault();
    let w = world("a");
    let project = |name| Place {
        project: Axis::One(id(name)),
        ..w
    };
    let visible = project("visible");
    let hidden = project("hidden");
    let remote = world("elsewhere");
    let mut put = |place, when: u64| {
        let entity = core_memory::entity_id(&SIMPLE_PAGE, &when.to_be_bytes());
        let body = EntityBody::new(SIMPLE_PAGE, when.to_string());
        v.put_entity(entity, body, place, when)
    };
    let old = put(visible, 10);
    put(hidden, 20);
    let new = put(visible, 30);
    for i in 0..LOOKED_AT_PAST_DEADLINE + 5 {
        put(hidden, 100 + i as u64);
        put(remote, 200 + i as u64);
    }
    let local = erased(&mut v, "local", w, 51);
    let elsewhere = erased(&mut v, "elsewhere", world("b"), 50);
    let mut state = read(&v);
    state.times.recording = Moment(500);
    state.times.authority = Moment(500);
    let act = |reader| NarrowedView::new(&state, BodyOf::Pack(NOTES), reader, vec![]);
    let narrowed = || {
        let mut scope = scope_for("reader", &[visible], level::RESTRICTED);
        scope.at = Moment(500);
        act(Reader::Value(scope))
    };
    let wide = || {
        act(Reader::Everything {
            reader: id("owner"),
            at: Moment(500),
        })
    };
    let run = wide().with_run_sight(RunSight {
        places: Some(BTreeSet::from([visible])),
        frozen_readers: vec![],
        incarnation: id("run"),
        case_sources: None,
    });
    let at = newest(w);
    let read = narrowed();
    let door = read.memory();
    let snap = &state.snapshot;
    let mut after = None;
    for (key, when) in [(&new, 30), (&old, 10)] {
        let (rows, next) = door.newest(snap, &at, after.as_deref(), 1).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, *key);
        assert_eq!(next, Some(cursor(&at, key, when)));
        after = next;
    }
    let (rows, next) = door.newest(snap, &at, after.as_deref(), 1).unwrap();
    assert!(rows.is_empty() && next.is_none());

    let entries = |view: &NarrowedView, handed: &dyn View, at: &Newest, limit| {
        let places = RefCell::new(vec![]);
        let (entries, next) = view
            .memory()
            .newest_entries(handed, at, None, limit, &|place| {
                places.borrow_mut().push(*place);
                true
            })
            .unwrap();
        assert_eq!(places.into_inner(), vec![visible; entries.len()]);
        (
            entries.into_iter().map(|e| e.seen.key).collect::<Vec<_>>(),
            next,
        )
    };
    for view in [&read, &run] {
        assert_eq!(
            entries(view, snap, &at, 10),
            (vec![new.clone(), old.clone()], None)
        );
    }
    let cut = narrowed();
    cut.end_reads_at(Arc::new(|| 1), 0);
    for (at, expected) in [
        (newest(remote), (vec![], None)),
        (at, (vec![new.clone()], Some(cursor(&newest(w), &new, 30)))),
    ] {
        let (rows, next) = cut.memory().newest(&cut, &at, None, 1).unwrap();
        let keys = rows.into_iter().map(|r| r.key).collect::<Vec<_>>();
        assert_eq!((keys, next), expected);
        assert_eq!(entries(&cut, &cut, &at, 1), expected);
    }

    let door = run.memory();
    for handed in [&run as &dyn View, snap] {
        assert!(!door.erase_recorded(handed, &elsewhere, Some(visible)));
    }
    assert!(!door.erase_recorded(&run, &elsewhere, None));
    assert!(door.erase_recorded(&run, &local, Some(visible)));
    assert!(!door.erase_recorded(&run, &local, Some(project("other"))));
    let full = wide();
    assert!(full.memory().erase_recorded(&full, &elsewhere, None));
    assert!(
        !full
            .memory()
            .erase_recorded(&full, &elsewhere, Some(visible))
    );
}

fn writer(when: u64) -> WriteContext {
    human_write(id("writer"), when)
}

fn seed(v: &mut Vault, kind: Name, name: &str, from: &[RowKey], when: u64) -> EntityId {
    let decl = v.tables.kinds.get(&kind).unwrap();
    let (entity, batch) = private_page(
        &v.store.snapshot(),
        decl,
        &writer(when),
        world("a"),
        name,
        from,
    );
    v.apply_as(id("writer"), batch, when);
    entity
}

fn archive(v: &mut Vault, entity: EntityId, when: u64) {
    let batch =
        core_memory::archive(&v.store.snapshot(), &writer(when), &entity_key(entity)).unwrap();
    v.apply_as(id("writer"), batch, when);
}

#[test]
fn act_memory_archived_row_and_document_honor_own_job_and_caller_and_never_cross_packs() {
    let mut v = vault();
    let [own, other] =
        [(HELD_PAGE, "ours", 10), (OTHER_HELD, "theirs", 20)].map(|(kind, name, when)| {
            let entity = seed(&mut v, kind.clone(), name, &[], when);
            let edit = first_edit(
                &v.store.snapshot(),
                v.tables.kinds.get(&kind).unwrap(),
                &writer(when + 1),
                entity,
                name,
            );
            v.apply_as(id("writer"), edit, when + 1);
            archive(&mut v, entity, when + 2);
            entity
        });
    for caller in [None, Some("writer"), Some("other")] {
        let act = v.notes_view(caller, level::PRIVATE);
        for entity in [own, other] {
            let allowed = entity == own && caller != Some("other");
            let door = act.memory();
            assert_eq!(
                door.read_archived_row(&act, &entity_key(entity)).is_some(),
                allowed
            );
            assert_eq!(
                door.read_archived_document(&act, entity).as_deref(),
                allowed.then_some("ours")
            );
        }
    }
}

#[test]
fn act_memory_rows_written_from_admits_own_archived_source_only_when_shown() {
    let mut v = vault();
    let private = seed(&mut v, HELD_PAGE, "private", &[], 10);
    let from_private = seed(&mut v, PAGE, "child", &[entity_key(private)], 12);
    let archived = seed(&mut v, PAGE, "archived child", &[entity_key(private)], 14);
    let open = seed(&mut v, PAGE, "open", &[], 20);
    let from_open = seed(&mut v, HELD_PAGE, "held child", &[entity_key(open)], 22);
    let foreign = [(OTHER_PAGE, 30), (OTHER_HELD, 40)].map(|(kind, when)| {
        let source = seed(&mut v, kind, "foreign", &[], when);
        seed(
            &mut v,
            PAGE,
            &format!("foreign-{when}"),
            &[entity_key(source)],
            when + 2,
        );
        source
    });
    for (i, entity) in [private, archived, open, foreign[0], foreign[1]]
        .into_iter()
        .enumerate()
    {
        archive(&mut v, entity, 50 + 2 * i as u64);
    }
    for caller in [None, Some("writer"), Some("other")] {
        for (source, child) in [(private, from_private), (open, from_open)] {
            let act = v.notes_view(caller, level::PRIVATE);
            let expected = if caller == Some("other") {
                vec![]
            } else {
                vec![entity_key(child)]
            };
            assert_eq!(
                act.memory().rows_written_from(&act, &entity_key(source)),
                expected
            );
            assert_eq!(act.served_floor().is_some(), !expected.is_empty());
        }
        let act = v.notes_view(caller, level::PRIVATE);
        for source in foreign {
            assert!(
                act.memory()
                    .rows_written_from(&act, &entity_key(source))
                    .is_empty()
            );
        }
        assert!(act.served_floor().is_none());
    }
}

/// A page of the pack's open kind whose whole text `who` wrote, as its rows say it: the class and the label are what
/// the writing body handed Memory, which reads no People.
fn page_written_as(v: &mut Vault, when: u64, who: &str, class: WriterClass, source: Source) -> EntityId {
    let kind = v.tables.kinds.get(&PAGE).unwrap().clone();
    let writer = Writer { id: id(who), class };
    let cx = |when| WriteContext { writer, at: Moment(when) };
    let (entity, batch) = private_page(&v.store.snapshot(), &kind, &cx(when), world("a"), who, &[]);
    v.apply_as(writer.id, batch, when);
    let edit = core_memory::DocumentChange {
        offset: 0,
        remove: 0,
        insert: "Mira rows on Sundays.".into(),
        source,
        written_from: vec![],
    };
    let batch =
        core_memory::edit_document(&v.store.snapshot(), &kind, &cx(when + 1), entity, edit).unwrap();
    v.apply_as(writer.id, batch, when + 1);
    entity
}

/// Child 2 §8.6, phase 2: the door answers who wrote a document only in the class the vault's People hold for that
/// person. A stored body that names its writer a person makes no person's statement of words a person did not write.
#[test]
fn a_documents_writer_is_answered_only_in_the_class_the_vaults_people_hold() {
    use core_people::{PersonId, PersonKind};
    let mut v = vault();
    let (human, agent) = (WriterClass::Human, WriterClass::Agent);
    let a_persons = page_written_as(&mut v, 10, "ann", human, Source::UserStated);
    let an_agents = page_written_as(&mut v, 20, "scribe", agent, Source::Generated);
    // The agent's rows name it a person (rows another machine made, or a body the door did not stand before).
    let raised = page_written_as(&mut v, 30, "scribe", human, Source::UserStated);
    // Someone the vault's People do not know, named a person by their own rows.
    let a_strangers = page_written_as(&mut v, 40, "stranger", human, Source::UserStated);
    // A model's output that a person's act landed as an agent's: the person did not state it, and no agent wrote it.
    let landed = page_written_as(&mut v, 50, "ann", agent, Source::Generated);
    // A tool's output brought in by a connector outside the vault's people.
    let fetched = page_written_as(&mut v, 60, "stranger", WriterClass::Outside, Source::ToolOutput);

    let mut state = read(&v);
    let mut folded = crate::folded::Folded::empty();
    folded.people.admit(PersonId(id("ann")), PersonKind::Human);
    folded.people.admit(PersonId(id("scribe")), PersonKind::Agent);
    state.folded = Arc::new(folded);
    let act = NarrowedView::new(&state, BodyOf::Pack(NOTES), owner(), vec![]);
    let door = act.memory();
    let of = |who: &str, class| Writer { id: id(who), class };
    assert_eq!(door.document_authorship(&act, a_persons), Some((of("ann", human), Source::UserStated)));
    assert_eq!(door.document_authorship(&act, an_agents), Some((of("scribe", agent), Source::Generated)));
    assert_eq!(
        door.document_authorship(&act, fetched),
        Some((of("stranger", WriterClass::Outside), Source::ToolOutput))
    );
    for (entity, why) in [
        (raised, "an agent its own rows name a person"),
        (a_strangers, "a stranger their own rows name a person"),
        (landed, "a person whose rows name an agent"),
    ] {
        // Memory's own read answers what the rows say: the proof of the class is this door's.
        let rows = core_memory::text_ops::document_authorship_scanned(&v.store.snapshot(), entity, None);
        assert!(rows.is_some(), "{why}: the rows prove themselves");
        assert_eq!(door.document_authorship(&act, entity), None, "{why}");
    }

    // A reader who is not given the document is told nothing of who wrote it, and the view handed in changes nothing.
    let elsewhere = NarrowedView::new(
        &state,
        BodyOf::Pack(NOTES),
        person("bea", &[world("b")], level::PRIVATE),
        vec![],
    );
    assert_eq!(elsewhere.memory().read_document(&elsewhere, a_persons), None);
    assert_eq!(elsewhere.memory().document_authorship(&elsewhere, a_persons), None);
    assert_eq!(elsewhere.memory().document_authorship(&act, a_persons), None);

    // People who hold nobody: every writer is from outside them, and no stored class is believed.
    let nobody = view(&v, owner());
    for entity in [a_persons, an_agents, raised] {
        assert_eq!(nobody.memory().document_authorship(&nobody, entity), None);
    }
}
