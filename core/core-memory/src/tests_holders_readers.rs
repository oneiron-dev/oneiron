//! The served floor, run 1's short mend, piece 3: the erase of a person writes every holders list that names them
//! again without them; the list written again keeps the readers of the list it replaces.

use crate::holders::{holders_key, holders_without};
use core_base::fingerprint::{Id, Purpose};
use core_rows::memory::{Holder, Holders, KIND_HOLDERS};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, RowKey, Stamp, Want};
use core_store::Store;

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.memory.holders"), &[s.as_bytes()])
}

#[test]
fn servedfloor_a_holders_list_written_again_without_an_erased_person_keeps_its_readers() {
    let (store, mut w) = Store::open_in_memory();
    let place = Place::whole_world(id("w"));
    let row = RowKey::by_id(core_base::register::Name::new("test.held"), id("row"));
    let readers = Readers::named([id("member-a")]);
    let list = Holders { named: vec![Holder::Person(id("member-a")), Holder::Person(id("member-b"))] };
    let draft = crate::stored::draft(holders_key(&row), KIND_HOLDERS, place, &list).with_readers(Some(readers.clone()));
    let stamp = Stamp { who: id("owner"), when: Moment(1), basis: id("act"), machine: id("m") };
    w.apply(Change::from_batch(Batch::new().put(draft), &stamp)).expect("the list lands");
    let batch = holders_without(&store.snapshot(), id("member-b"));
    let written: Vec<_> = batch.wants.iter().filter_map(|w| match w {
        Want::Put(d) => Some(d.readers.clone()),
        _ => None,
    }).collect();
    assert_eq!(written, vec![Some(readers)], "the list written again keeps the readers of the list it replaces");
}


struct Kinded<'a> {
    inner: &'a dyn core_rows::store::View,
    kinds: std::collections::BTreeMap<core_base::register::Name, core_rows::store::ReaderRule>,
}

impl core_rows::store::View for Kinded<'_> {
    fn get(&self, key: &RowKey) -> Option<core_rows::store::Row> {
        self.inner.get(key)
    }

    fn scan(
        &self,
        table: &core_base::register::Name,
        prefix: &[u8],
    ) -> Vec<(Vec<u8>, core_rows::store::Row)> {
        self.inner.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn kind_of(&self, kind: &core_base::register::Name) -> Option<core_rows::store::ReaderRule> {
        self.kinds.get(kind).copied()
    }
}

#[test]
fn has_other_held_dependency_checks_document_edit_lineage_and_sealed_sources() {
    use core_base::register::Name;
    use core_rows::memory::{NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
    use core_rows::store::{DocumentForm, KindDecl, ReaderRule, Shape};

    let (store, mut w) = Store::open_in_memory();
    let place = Place::whole_world(id("w"));
    let alice = id("alice");
    let held_kind = KindDecl::new(
        Name::new("notes.private"),
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .read_by(ReaderRule::Holders);
    let wcx = WriteContext {
        writer: Writer {
            id: alice,
            class: WriterClass::Human,
        },
        at: Moment(10),
    };
    let stamp = Stamp {
        who: alice,
        when: Moment(10),
        basis: id("act-1"),
        machine: id("m"),
    };
    let (h1, b1) = crate::put_entity_with_document(
        &store.snapshot(),
        &|_| true,
        &held_kind,
        &wcx,
        NewEntity {
            origin: b"h1".to_vec(),
            place,
            label: "H1".into(),
            fields: Default::default(),
            level: core_rows::scope::level::PRIVATE,
            document: Some("secret source".into()),
            source: Source::UserStated,
            written_from: Vec::new(),
        },
    )
    .expect("h1");
    w.apply(Change::from_batch(b1, &stamp)).expect("h1 lands");

    let (h2, b2) = crate::put_entity_with_document(
        &store.snapshot(),
        &|_| true,
        &held_kind,
        &wcx,
        NewEntity {
            origin: b"h2".to_vec(),
            place,
            label: "H2".into(),
            fields: Default::default(),
            level: core_rows::scope::level::PRIVATE,
            document: Some("draft".into()),
            source: Source::Imported,
            written_from: Vec::new(),
        },
    )
    .expect("h2");
    w.apply(Change::from_batch(b2, &stamp)).expect("h2 lands");

    let snap = store.snapshot();
    let view = Kinded {
        inner: &snap,
        kinds: [(held_kind.name.clone(), ReaderRule::Holders)]
            .into_iter()
            .collect(),
    };
    assert!(!crate::has_other_held_dependency(&view, &crate::entity_key(h2)));

    let edit_batch = crate::edit_document(
        &snap,
        &held_kind,
        &WriteContext {
            at: Moment(20),
            ..wcx
        },
        h2,
        crate::DocumentChange {
            offset: 5,
            remove: 0,
            insert: " copied from H1".into(),
            source: Source::UserStated,
            written_from: vec![crate::entity_key(h1)],
        },
    )
    .expect("edit_document");
    w.apply(Change::from_batch(
        edit_batch,
        &Stamp {
            when: Moment(20),
            basis: id("act-2"),
            ..stamp
        },
    ))
    .expect("edit lands");

    let snap2 = store.snapshot();
    let view2 = Kinded {
        inner: &snap2,
        kinds: [(held_kind.name.clone(), ReaderRule::Holders)]
            .into_iter()
            .collect(),
    };
    assert!(
        crate::has_other_held_dependency(&view2, &crate::entity_key(h2)),
        "entity whose document edit references another held row must be flagged"
    );

    // Self-references inside `opening` are ignored, while external dependencies are flagged.
    let self_set = std::collections::BTreeSet::from([crate::entity_key(h1), crate::entity_key(h2)]);
    let doc_key = crate::document_rows(&snap2, h2)
        .into_iter()
        .find(|(k, _)| crate::lineage_of(&snap2, k).is_some())
        .expect("doc edit with lineage")
        .0;
    assert!(
        !crate::has_other_held_dependency_outside(&view2, &doc_key, &self_set),
        "dependencies inside the opening set are ignored"
    );
}

#[test]
fn may_open_held_enforces_non_content_presence_seal_lineage_and_open_idempotency() {
    use core_base::register::Name;
    use core_rows::scope::{Sight, Window, level};
    use core_rows::store::{Draft, ReaderRule};
    use core_scope::reader::{Proved, reader_scope};

    let (store, mut w) = Store::open_in_memory();
    let world = id("w");
    let place = Place::whole_world(world);
    let alice = id("alice");
    let bob = id("bob");
    let owner = id("owner");
    let table = Name::new("mypack.items");
    let held_kind = Name::new("mypack.held_item");
    let open_kind = Name::new("mypack.open_item");
    let stamp = Stamp {
        who: alice,
        when: Moment(10),
        basis: id("act"),
        machine: id("m"),
    };

    let held_key = RowKey::by_id(table.clone(), id("held"));
    let open_key = RowKey::by_id(table.clone(), id("open"));
    let sealed_key = RowKey::by_id(table.clone(), id("sealed"));
    let redacted_key = RowKey::by_id(table.clone(), id("redacted"));

    let mut batch = Batch::new()
        .put(
            Draft::of(held_key.clone(), held_kind.clone(), place, &"held".to_string())
                .with_readers(Some(Readers::named([alice]))),
        )
        .put(
            crate::stored::draft(
                holders_key(&held_key),
                KIND_HOLDERS,
                place,
                &Holders::of_writer(alice),
            )
            .with_readers(Some(Readers::named([alice]))),
        )
        .put(Draft::of(
            open_key.clone(),
            open_kind.clone(),
            place,
            &"open".to_string(),
        ))
        .put(
            Draft::of(
                sealed_key.clone(),
                held_kind.clone(),
                place,
                &"sealed".to_string(),
            )
            .with_readers(Some(Readers::named([alice]))),
        )
        .put(
            crate::stored::draft(
                holders_key(&sealed_key),
                KIND_HOLDERS,
                place,
                &Holders::of_writer(alice),
            )
            .with_readers(Some(Readers::named([alice]))),
        )
        .put(crate::stored::draft(
            crate::lineage_key(&sealed_key),
            crate::shapes::KIND_LINEAGE,
            place,
            &crate::Lineage {
                sealed: Some(crate::SealCause::SourceRedacted),
                ..crate::Lineage::default()
            },
        ))
        .put(
            Draft::of(
                redacted_key.clone(),
                held_kind.clone(),
                place,
                &"redacted".to_string(),
            )
            .with_readers(Some(Readers::named([alice]))),
        )
        .put(
            crate::stored::draft(
                holders_key(&redacted_key),
                KIND_HOLDERS,
                place,
                &Holders::of_writer(alice),
            )
            .with_readers(Some(Readers::named([alice]))),
        )
        .put(crate::stored::draft(
            crate::mark_key_of(&redacted_key),
            crate::shapes::KIND_REDACTION_MARK,
            place,
            &crate::Mark::Redacted { at: Moment(11) },
        ));
    w.apply(Change::from_batch(std::mem::take(&mut batch), &stamp))
        .expect("rows land");

    let snap = store.snapshot();
    let view = Kinded {
        inner: &snap,
        kinds: [
            (held_kind, ReaderRule::Holders),
            (open_kind, ReaderRule::AnyoneInThePlace),
        ]
        .into_iter()
        .collect(),
    };
    let sight = [Sight {
        place,
        window: Window::ALWAYS,
        floor: level::RESTRICTED,
    }];
    let alice_scope = reader_scope(alice, Moment(20), Proved::Sights(&sight));
    let bob_scope = reader_scope(bob, Moment(20), Proved::Sights(&sight));
    let owner_scope = reader_scope(owner, Moment(20), Proved::Owner { worlds: &[world] });

    assert!(crate::may_open_held(&view, &alice_scope, &held_key));
    assert!(crate::may_open_held(&view, &owner_scope, &held_key));
    assert!(!crate::may_open_held(&view, &bob_scope, &held_key));

    // Already-open non-content row reaches idempotent `unchanged` for visible readers.
    assert!(crate::may_open_held(&view, &alice_scope, &open_key));
    assert!(crate::may_open_held(&view, &owner_scope, &open_key));

    // Sealed and redacted non-content `Holders` rows are refused even for holder and Owner.
    assert!(!crate::may_open_held(&view, &alice_scope, &sealed_key));
    assert!(!crate::may_open_held(&view, &owner_scope, &sealed_key));
    assert!(!crate::may_open_held(&view, &alice_scope, &redacted_key));
    assert!(!crate::may_open_held(&view, &owner_scope, &redacted_key));
}
