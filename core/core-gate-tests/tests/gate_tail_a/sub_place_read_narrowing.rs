//! Every reader must agree on the visible rows after a grant loses a subtree.

use crate::laboratory::*;
use core_base::register::Name;
use core_decls::grant::{GrantId, Reach, powers};
use core_gate::core_body::part_a::memory::{
    DocumentReadForm, EDIT_DOCUMENT, EditDocumentInput, KindSelection, PUT_ENTITY, PutEntityInput,
    READ_BY_KIND, READ_BY_PLACE, READ_DOCUMENT, READ_DOCUMENT_AT, READ_ROW, SEARCH, STATE_CLAIM,
    SearchHit, SeenRow, Slice, StateClaimInput, TableSelection,
};
use core_gate::open::vault_place;
use core_grant::fold::{Narrow, act_kinds};
use core_rows::document::DocumentId;
use core_rows::memory::{EntityBody, Source, Stake, TABLE_ENTITY};
use core_rows::scope::{Axis, Place, Window, level};
use core_rows::store::{DocumentForm, KindDecl, RowKey, Shape};
use core_vault::{Verdict, log};
use std::collections::BTreeSet;

const PROBE_PACK: Name = Name::new("narrow_probe");
const PROBE_NOTE: Name = Name::new("narrow_probe.note");
const PROBE_DOC: Name = Name::new("narrow_probe.doc");
const PROBE_LIST: Name = Name::new("narrow_probe.list");

fn probe_pack() -> Pack {
    let mut d = declared(PROBE_PACK, &[PROBE_LIST]);
    let indexed = |name, document| {
        let mut kind = KindDecl::new(name, TABLE_ENTITY, Shape::Entity { document });
        kind.indexed.words = true;
        kind
    };
    d.kinds = vec![
        indexed(PROBE_NOTE, None),
        indexed(PROBE_DOC, Some(DocumentForm::Text)),
    ];
    d.grant_asked.powers.extend([powers::WORK, powers::READ]);
    pack_of(d, |run| {
        let mut keys: Vec<RowKey> = run
            .view
            .scan(&TABLE_ENTITY, b"")
            .into_iter()
            .filter(|(_, row)| row.kind == PROBE_NOTE)
            .map(|(k, _)| RowKey::new(TABLE_ENTITY, k))
            .collect();
        keys.sort();
        Ok(says(&keys))
    })
}

fn narrow_grant_read(lab: &mut Lab, grant: GrantId, hidden: Place) {
    let act = lab.owner_signs(
        act_kinds::NARROW,
        &Narrow {
            grant,
            at: Reach::At(hidden),
            removes: [powers::READ].into(),
            lower_maxima: Default::default(),
        },
    );
    assert_eq!(log::verdict(&lab.rows(), &act), Some(Verdict::Proved));
}

fn facet(place: Place, name: &str) -> Place {
    Place {
        facet: Axis::One(id(name)),
        ..place
    }
}

fn row(lab: &mut Lab, member: &Device, at: Place, key: &RowKey) -> Option<SeenRow> {
    lab.read_at(member, READ_ROW, key, at)
}

fn at_place(lab: &mut Lab, member: &Device, at: Place, kind: Name) -> BTreeSet<RowKey> {
    let table = TableSelection {
        table: TABLE_ENTITY,
        limit: 0,
    };
    let placed: Vec<SeenRow> = lab.read_at(member, READ_BY_PLACE, &table, at);
    placed
        .into_iter()
        .filter(|s| s.row.kind == kind)
        .map(|s| s.key)
        .collect()
}

fn by_kind(lab: &mut Lab, member: &Device, at: Place, kind: Name) -> BTreeSet<RowKey> {
    let of_kind = KindSelection { kind, limit: 0 };
    let rows: Vec<SeenRow> = lab.read_at(member, READ_BY_KIND, &of_kind, at);
    rows.into_iter().map(|s| s.key).collect()
}

fn search(lab: &mut Lab, member: &Device, at: Place, words: &str) -> BTreeSet<RowKey> {
    let query = word_query(TABLE_ENTITY, words);
    let hits: Vec<SearchHit> = lab.read_at(member, SEARCH, &query, at);
    hits.into_iter().map(|h| h.key).collect()
}

fn pack_scan(lab: &mut Lab, member: &Device, at: Place) -> BTreeSet<RowKey> {
    let keys: Vec<RowKey> = lab.read_at(member, PROBE_LIST, &(), at);
    keys.into_iter().collect()
}

fn check_visibility(
    lab: &mut Lab,
    member: &Device,
    at: Place,
    term: &str,
    visible: &[(&RowKey, &str)],
    hidden: &[&RowKey],
) {
    for &(key, label) in visible {
        let seen = row(lab, member, at, key).unwrap();
        assert_eq!(seen.row.read::<EntityBody>().unwrap().label, label);
    }
    for key in hidden {
        assert!(row(lab, member, at, key).is_none(), "{key:?} leaked");
    }
    let expected: BTreeSet<_> = visible.iter().map(|&(key, _)| key.clone()).collect();
    assert_eq!(at_place(lab, member, at, PROBE_NOTE), expected);
    assert_eq!(by_kind(lab, member, at, PROBE_NOTE), expected);
    assert_eq!(search(lab, member, at, term), expected);
    assert_eq!(pack_scan(lab, member, at), expected);
}

#[test]
fn narrowed_sub_place_read_grant_keeps_sibling_and_parent_visible_while_hiding_child() {
    let mut lab = Lab::with_packs(vec![probe_pack()]);
    let member = lab.let_in("Mina", &[]);
    let parent = vault_place();
    let (_, a) = lab.start_project("Project A", None);
    let (id_b, b) = lab.start_project("Project B", None);
    let (_, nested) = lab.start_project_under("Nested Sub Project B", id_b, None);
    let grant = lab.give_at(member.holder(), &[powers::READ, PROBE_LIST], parent);
    narrow_grant_read(&mut lab, grant, b);

    let top = lab.keep_entity(OWNER, PROBE_NOTE, "beacon parent", parent);
    let sibling = lab.keep_entity(OWNER, PROBE_NOTE, "beacon alpha", a);
    let secret = lab.keep_entity(OWNER, PROBE_NOTE, "beacon bravo", b);
    let part = lab.keep_entity(OWNER, PROBE_NOTE, "beacon facet", facet(b, "nested"));
    let child = lab.keep_entity(OWNER, PROBE_NOTE, "beacon child", nested);
    let derived = PutEntityInput {
        written_from: vec![secret.clone()],
        ..entity_input(PROBE_NOTE, "derived", "beacon derived", level::PUBLIC)
    };
    let copy = lab.read_at(OWNER, PUT_ENTITY, &derived, a);

    check_visibility(
        &mut lab,
        &member,
        parent,
        "beacon",
        &[(&top, "beacon parent"), (&sibling, "beacon alpha")],
        &[&secret, &part, &child, &copy],
    );
    assert_eq!(
        at_place(&mut lab, &member, a, PROBE_NOTE),
        BTreeSet::from([sibling.clone()])
    );
    assert_eq!(
        by_kind(&mut lab, &member, a, PROBE_NOTE),
        BTreeSet::from([top, sibling])
    );
    let err = refused(lab.call_at(&member, READ_ROW, &secret, b));
    assert_eq!(err.word, core_grant::words::MISSING_POWER);
}

#[test]
fn narrowed_vault_read_grant_hides_narrowed_world_and_keeps_other_worlds_visible() {
    let mut lab = Lab::with_packs(vec![probe_pack()]);
    let member = lab.let_in("Nora", &[]);
    let a = world("world-a");
    let b = world("world-b");
    let sub_b = facet(b, "facet-in-b");
    let grant = lab.give(member.holder(), &[powers::READ, PROBE_LIST]);
    narrow_grant_read(&mut lab, grant, b);

    let alpha = lab.keep_entity(OWNER, PROBE_NOTE, "harbour alpha", a);
    let inner = lab.keep_entity(OWNER, PROBE_NOTE, "harbour inner", facet(a, "facet-in-a"));
    let bravo = lab.keep_entity(OWNER, PROBE_NOTE, "harbour bravo", b);
    let child = lab.keep_entity(OWNER, PROBE_NOTE, "harbour child", sub_b);
    check_visibility(
        &mut lab,
        &member,
        a,
        "harbour",
        &[(&alpha, "harbour alpha"), (&inner, "harbour inner")],
        &[&bravo, &child],
    );
    let err = refused(lab.call_at(&member, READ_ROW, &bravo, b));
    assert_eq!(err.word, core_grant::words::MISSING_POWER);

    lab.give_at(member.holder(), &[powers::READ], sub_b);
    assert!(row(&mut lab, &member, sub_b, &child).is_some());
    assert!(row(&mut lab, &member, a, &bravo).is_none());
    assert_eq!(
        pack_scan(&mut lab, &member, a),
        BTreeSet::from([alpha, inner, child])
    );
}

#[test]
fn sub_place_narrowing_hold_fixes_e2e_doc_claim_and_dual_grants() {
    let mut lab = Lab::with_packs(vec![probe_pack()]);
    let member = lab.let_in("Tessa", &[]);
    let parent = vault_place();
    let [a, b, c] = ["Project A", "Project B", "Project C"].map(|p| lab.start_project(p, None).1);
    let grant = lab.give_at(member.holder(), &[powers::READ], parent);
    narrow_grant_read(&mut lab, grant, b);
    let top = lab.keep_entity(OWNER, PROBE_NOTE, "parent anchor", parent);
    let alpha = lab.keep_entity(OWNER, PROBE_NOTE, "sibling alpha", a);
    let bravo = lab.keep_entity(OWNER, PROBE_NOTE, "secret bravo", b);

    let doc = lab.keep_entity(OWNER, PROBE_DOC, "lantern editable alpha", a);
    let entity = entity_of(&doc);
    for (offset, text, written_from) in [
        (0, "public intro", vec![]),
        (12, " + bravo", vec![bravo.clone()]),
    ] {
        let edit = EditDocumentInput {
            entity,
            offset,
            remove: 0,
            insert: text.into(),
            source: Source::UserStated,
            written_from,
        };
        done(lab.call_at(OWNER, EDIT_DOCUMENT, &edit, a));
    }
    assert!(row(&mut lab, &member, parent, &doc).is_some());
    assert!(at_place(&mut lab, &member, parent, PROBE_DOC).contains(&doc));
    assert!(by_kind(&mut lab, &member, parent, PROBE_DOC).contains(&doc));
    assert!(!search(&mut lab, &member, parent, "bravo").contains(&doc));
    let clean = lab.keep_entity(OWNER, PROBE_DOC, "lantern clean alpha", a);
    assert!(search(&mut lab, &member, parent, "lantern").contains(&clean));
    let owner: Option<String> = lab.read(OWNER, READ_DOCUMENT, &entity);
    assert_eq!(owner.as_deref(), Some("public intro + bravo"));
    let restricted: Option<String> = lab.read(&member, READ_DOCUMENT, &entity);
    assert_eq!(restricted, None);
    let form = DocumentReadForm {
        document: DocumentId::head(entity),
        at: None,
        slice: Slice::default(),
    };
    let err = refused(lab.call(&member, READ_DOCUMENT_AT, &form));
    assert_eq!(err.word, core_memory::words::NOT_SHOWN);

    for (subject, at, value, visible) in [
        (&bravo, parent, "secret-status", false),
        (&alpha, c, "open-status", true),
    ] {
        let claim = StateClaimInput {
            kind: core_memory::shapes::KIND_CLAIM,
            subject: entity_of(subject),
            predicate: Name::new("narrow_probe.state"),
            value: value.into(),
            holds: Window::ALWAYS,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: level::PUBLIC,
            written_from: Vec::new(),
            origin: lab.clock.to_le_bytes().to_vec(),
        };
        let key = lab.read_at(OWNER, STATE_CLAIM, &claim, at);
        let owner: Option<SeenRow> = lab.read(OWNER, READ_ROW, &key);
        assert!(owner.is_some());
        assert_eq!(
            row(&mut lab, &member, parent, &key).is_some(),
            visible,
            "{value}"
        );
    }
    lab.give_at(member.holder(), &[powers::READ], b);
    for key in [top, alpha, bravo] {
        assert!(row(&mut lab, &member, b, &key).is_some(), "{key:?}");
    }
}
