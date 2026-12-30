//! Grant-level sub-place read narrowing (`core-gate-read-sub-place-read-narrowing`):
//! narrowing `memory.read` away at a child sub-place or world must strictly block that narrowed
//! place (and everything nested under it, including child projects and derived rows) while
//! keeping unnarrowed parent, sibling, and other-world places visible across core Memory reads
//! and pack `NarrowedView` reads.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::{GrantId, Reach, powers};
use core_gate::core_body::part_a::memory::{
    DocumentReadForm, EDIT_DOCUMENT, EditDocumentInput, KindSelection, PUT_ENTITY, PutEntityInput,
    READ_BY_KIND, READ_BY_PLACE, READ_DOCUMENT, READ_DOCUMENT_AT, READ_ROW, SEARCH, STATE_CLAIM,
    SearchHit, SearchQuery, SeenRow, Slice, StateClaimInput, TableSelection,
};
use core_gate::open::vault_place;
use core_grant::fold::{Narrow, act_kinds};
use core_rows::document::DocumentId;
use core_rows::memory::{EntityBody, EntityId, Source, Stake, TABLE_ENTITY};
use core_rows::scope::{Axis, Place, Window, level};
use core_rows::store::{DocumentForm, KindDecl, RowKey, Shape};
use core_vault::{Verdict, log};
use laboratory::*;
use std::collections::{BTreeMap, BTreeSet};

const PROBE_PACK: Name = Name::new("narrow_probe");
const PROBE_NOTE: Name = Name::new("narrow_probe.note");
const PROBE_DOC: Name = Name::new("narrow_probe.doc");
const PROBE_LIST: Name = Name::new("narrow_probe.list");

fn probe_pack() -> Pack {
    let mut d = declared(PROBE_PACK, &[PROBE_LIST]);
    let mut note = KindDecl::new(PROBE_NOTE, TABLE_ENTITY, Shape::Entity { document: None });
    note.indexed.words = true;
    let mut doc = KindDecl::new(
        PROBE_DOC,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    doc.indexed.words = true;
    d.kinds = vec![note, doc];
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

fn narrow_grant_read(lab: &mut Lab, grant: GrantId, at: Reach) {
    let act = lab.owner_signs(
        act_kinds::NARROW,
        &Narrow {
            grant,
            at,
            removes: [powers::READ].into_iter().collect(),
            lower_maxima: BTreeMap::new(),
        },
    );
    assert_eq!(log::verdict(&lab.rows(), &act), Some(Verdict::Proved));
}

fn put_note(lab: &mut Lab, label: &str, place: Place, written_from: Vec<RowKey>) -> RowKey {
    let entity = PutEntityInput {
        kind: PROBE_NOTE,
        origin: lab.clock.to_le_bytes().to_vec(),
        label: label.into(),
        fields: BTreeMap::new(),
        level: level::PUBLIC,
        written_from,
    };
    decode(&done(lab.call_at(OWNER, PUT_ENTITY, &entity, place)).0)
}

fn read_row_as(lab: &mut Lab, who: &Device, key: &RowKey, at_place: Place) -> Option<SeenRow> {
    decode(&done(lab.call_at(who, READ_ROW, key, at_place)).0)
}

fn read_by_place_keys(lab: &mut Lab, who: &Device, at_place: Place) -> BTreeSet<RowKey> {
    let rows: Vec<SeenRow> = decode(
        &done(lab.call_at(
            who,
            READ_BY_PLACE,
            &TableSelection {
                table: TABLE_ENTITY,
                limit: 0,
            },
            at_place,
        ))
        .0,
    );
    rows.into_iter()
        .filter(|s| s.row.kind == PROBE_NOTE)
        .map(|s| s.key)
        .collect()
}

fn read_by_kind_keys(lab: &mut Lab, who: &Device, at_place: Place) -> BTreeSet<RowKey> {
    let rows: Vec<SeenRow> = decode(
        &done(lab.call_at(
            who,
            READ_BY_KIND,
            &KindSelection {
                kind: PROBE_NOTE,
                limit: 0,
            },
            at_place,
        ))
        .0,
    );
    rows.into_iter().map(|s| s.key).collect()
}

fn search_keys(lab: &mut Lab, who: &Device, words: &str, at_place: Place) -> BTreeSet<RowKey> {
    let hits: Vec<SearchHit> = decode(
        &done(lab.call_at(
            who,
            SEARCH,
            &SearchQuery {
                words: Some(words.into()),
                vector: None,
                tables: vec![TABLE_ENTITY],
                limit: 0,
                inside: Vec::new(),
            },
            at_place,
        ))
        .0,
    );
    hits.into_iter().map(|h| h.key).collect()
}

fn pack_list_keys(lab: &mut Lab, who: &Device, at_place: Place) -> BTreeSet<RowKey> {
    let keys: Vec<RowKey> = decode(&done(lab.call_at(who, PROBE_LIST, &(), at_place)).0);
    keys.into_iter().collect()
}

#[test]
fn narrowed_sub_place_read_grant_keeps_sibling_and_parent_visible_while_hiding_child() {
    let mut lab = Lab::with_packs(vec![probe_pack()]);
    let member = lab.let_in("Mina", &[]);
    let parent = vault_place();

    let (_proj_a_id, project_a) = lab.start_project("Project A", None);
    let (proj_b_id, project_b) = lab.start_project("Project B", None);
    let (_sub_b_id, sub_project_b) =
        lab.start_project_under("Nested Sub Project B", proj_b_id, None);
    let nested_facet_b = Place {
        facet: Axis::One(id("nested-facet-b")),
        ..project_b
    };

    // Grant `memory.read` (and pack read verb) at parent world place, then narrow away `Project B`.
    let grant = lab.give_at(member.holder(), &[powers::READ, PROBE_LIST], parent);
    narrow_grant_read(&mut lab, grant, Reach::At(project_b));

    // Write rows at parent, sibling Project A, narrowed Project B, and both nested sub-places
    // under Project B (axis refinement AND child sub-project), plus a derived row at Project A
    // sourced from Project B.
    let k_parent = put_note(&mut lab, "beacon parent note", parent, Vec::new());
    let k_proj_a = put_note(&mut lab, "beacon sibling alpha note", project_a, Vec::new());
    let k_proj_b = put_note(&mut lab, "beacon secret bravo note", project_b, Vec::new());
    let k_nested_facet_b = put_note(
        &mut lab,
        "beacon nested facet bravo note",
        nested_facet_b,
        Vec::new(),
    );
    let k_sub_proj_b = put_note(
        &mut lab,
        "beacon nested subproject bravo note",
        sub_project_b,
        Vec::new(),
    );
    let k_derived_from_b = put_note(
        &mut lab,
        "beacon derived alpha from bravo",
        project_a,
        vec![k_proj_b.clone()],
    );

    // 1. Core `memory.read_row` called at parent place:
    //    parent and sibling Project A ARE visible; Project B, both nested sub-places under
    //    Project B, and the derived row sourced from Project B are strictly hidden.
    assert_eq!(
        read_row_as(&mut lab, &member, &k_parent, parent)
            .and_then(|s| s.row.read::<EntityBody>())
            .map(|b| b.label),
        Some("beacon parent note".to_string()),
        "parent row must remain visible"
    );
    assert_eq!(
        read_row_as(&mut lab, &member, &k_proj_a, parent)
            .and_then(|s| s.row.read::<EntityBody>())
            .map(|b| b.label),
        Some("beacon sibling alpha note".to_string()),
        "sibling Project A row must remain visible"
    );
    assert!(
        read_row_as(&mut lab, &member, &k_proj_b, parent).is_none(),
        "narrowed Project B row must be hidden"
    );
    assert!(
        read_row_as(&mut lab, &member, &k_nested_facet_b, parent).is_none(),
        "axis-nested row under Project B must be hidden"
    );
    assert!(
        read_row_as(&mut lab, &member, &k_sub_proj_b, parent).is_none(),
        "nested sub-project row under Project B must be hidden"
    );
    assert!(
        read_row_as(&mut lab, &member, &k_derived_from_b, parent).is_none(),
        "row derived from narrowed Project B source must be hidden"
    );

    // 2. Core `memory.read_by_place`, `memory.read_by_kind`, `memory.search`, and pack
    //    `NarrowedView` scan at parent place all return ONLY `{k_parent, k_proj_a}`.
    let expected: BTreeSet<RowKey> = [k_parent.clone(), k_proj_a.clone()].into_iter().collect();
    assert_eq!(
        read_by_place_keys(&mut lab, &member, parent),
        expected,
        "memory.read_by_place at parent must show parent and Project A only"
    );
    assert_eq!(
        read_by_kind_keys(&mut lab, &member, parent),
        expected,
        "memory.read_by_kind at parent must show parent and Project A only"
    );
    assert_eq!(
        search_keys(&mut lab, &member, "beacon", parent),
        expected,
        "memory.search at parent must show parent and Project A only"
    );
    assert_eq!(
        pack_list_keys(&mut lab, &member, parent),
        expected,
        "pack NarrowedView scan at parent must show parent and Project A only"
    );

    // 3. Direct read call AT sibling Project A succeeds and sees Project A (never Project B).
    assert_eq!(
        read_by_place_keys(&mut lab, &member, project_a),
        BTreeSet::from([k_proj_a.clone()]),
        "memory.read_by_place at Project A must show Project A only"
    );

    // 4. Direct read call AT narrowed Project B is refused by Grant narrowing.
    let err = refused(lab.call_at(&member, READ_ROW, &k_proj_b, project_b));
    assert_eq!(err.word, core_grant::words::MISSING_POWER);
}

#[test]
fn narrowed_vault_read_grant_hides_narrowed_world_and_keeps_other_worlds_visible() {
    let mut lab = Lab::with_packs(vec![probe_pack()]);
    let member = lab.let_in("Nora", &[]);
    let world_a = world("world-a");
    let world_b = world("world-b");
    let sub_a = Place {
        facet: Axis::One(id("facet-in-a")),
        ..world_a
    };
    let sub_b = Place {
        facet: Axis::One(id("facet-in-b")),
        ..world_b
    };

    // Grant `Reach::Vault` `memory.read` (and pack read verb), then narrow away `World B`.
    let vault_grant = lab.give(member.holder(), &[powers::READ, PROBE_LIST]);
    narrow_grant_read(&mut lab, vault_grant, Reach::At(world_b));

    let k_a = put_note(&mut lab, "harbour world alpha", world_a, Vec::new());
    let k_sub_a = put_note(&mut lab, "harbour project alpha", sub_a, Vec::new());
    let k_b = put_note(&mut lab, "harbour world bravo", world_b, Vec::new());
    let k_sub_b = put_note(&mut lab, "harbour project bravo", sub_b, Vec::new());

    // 1. World A (and sub-places inside World A) remain visible; World B (and sub-places inside
    //    World B) are strictly hidden across core reads and pack `NarrowedView`.
    let expected_a: BTreeSet<RowKey> = [k_a.clone(), k_sub_a.clone()].into_iter().collect();
    assert!(
        read_row_as(&mut lab, &member, &k_a, world_a).is_some(),
        "World A row must remain visible"
    );
    assert!(
        read_row_as(&mut lab, &member, &k_sub_a, world_a).is_some(),
        "sub-place inside World A must remain visible"
    );
    assert!(
        read_row_as(&mut lab, &member, &k_b, world_a).is_none(),
        "narrowed World B row must be hidden"
    );
    assert!(
        read_row_as(&mut lab, &member, &k_sub_b, world_a).is_none(),
        "sub-place inside narrowed World B must be hidden"
    );
    assert_eq!(
        read_by_place_keys(&mut lab, &member, world_a),
        expected_a,
        "memory.read_by_place at World A sees World A rows"
    );
    assert_eq!(
        read_by_kind_keys(&mut lab, &member, world_a),
        expected_a,
        "memory.read_by_kind sees World A rows and never World B"
    );
    assert_eq!(
        search_keys(&mut lab, &member, "harbour", world_a),
        expected_a,
        "memory.search sees World A rows and never World B"
    );
    assert_eq!(
        pack_list_keys(&mut lab, &member, world_a),
        expected_a,
        "pack NarrowedView across whole vault sees World A rows and never World B"
    );

    // 2. Direct read call AT narrowed World B is refused.
    let err = refused(lab.call_at(&member, READ_ROW, &k_b, world_b));
    assert_eq!(err.word, core_grant::words::MISSING_POWER);

    // 3. An independent unnarrowed Grant at `sub_b` admits `sub_b` without being suppressed by
    //    the narrowed Vault Grant, while the rest of `World B` (`k_b`) stays strictly hidden!
    lab.give_at(member.holder(), &[powers::READ], sub_b);
    assert!(
        read_row_as(&mut lab, &member, &k_sub_b, sub_b).is_some(),
        "independent unnarrowed Grant admits sub_b"
    );
    assert!(
        read_row_as(&mut lab, &member, &k_b, world_a).is_none(),
        "rest of narrowed World B stays hidden"
    );
    let expected_a_and_sub_b: BTreeSet<RowKey> = [k_a, k_sub_a, k_sub_b].into_iter().collect();
    assert_eq!(
        pack_list_keys(&mut lab, &member, world_a),
        expected_a_and_sub_b,
        "pack NarrowedView combines narrowed Vault Grant and independent sub_b Grant per Grant"
    );
}

#[test]
fn sub_place_narrowing_hold_fixes_e2e_doc_claim_and_dual_grants() {
    let mut lab = Lab::with_packs(vec![probe_pack()]);
    let member = lab.let_in("Tessa", &[]);
    let parent = vault_place();

    let (_proj_a_id, project_a) = lab.start_project("Project A", None);
    let (_proj_b_id, project_b) = lab.start_project("Project B", None);
    let (_proj_c_id, project_c) = lab.start_project("Project C", None);

    // Grant A: `memory.read` at parent world place, narrowed away at Project B.
    let grant_a = lab.give_at(member.holder(), &[powers::READ], parent);
    narrow_grant_read(&mut lab, grant_a, Reach::At(project_b));

    let k_parent = put_note(&mut lab, "parent anchor note", parent, Vec::new());
    let k_proj_a = put_note(&mut lab, "sibling alpha note", project_a, Vec::new());
    let k_proj_b = put_note(&mut lab, "secret bravo note", project_b, Vec::new());

    // 1. Entity with document at unnarrowed Project A + edit sourced from narrowed Project B:
    //    entity stays visible in read_row / read_by_place / read_by_kind / search while the
    //    document is withheld whole (None / NOT_SHOWN, never Some("")).
    let k_doc: RowKey = decode(
        &done(lab.call_at(
            OWNER,
            PUT_ENTITY,
            &PutEntityInput {
                kind: PROBE_DOC,
                origin: b"doc-with-narrowed-edit".to_vec(),
                label: "lantern editable alpha".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                written_from: Vec::new(),
            },
            project_a,
        ))
        .0,
    );
    let doc_id = EntityId(Id::from_stored(&k_doc.key).expect("doc entity id"));
    let _ = done(lab.call_at(
        OWNER,
        EDIT_DOCUMENT,
        &EditDocumentInput {
            entity: doc_id,
            offset: 0,
            remove: 0,
            insert: "public intro".into(),
            source: Source::UserStated,
            written_from: Vec::new(),
        },
        project_a,
    ));
    let _ = done(lab.call_at(
        OWNER,
        EDIT_DOCUMENT,
        &EditDocumentInput {
            entity: doc_id,
            offset: 12,
            remove: 0,
            insert: " + bravo".into(),
            source: Source::UserStated,
            written_from: vec![k_proj_b.clone()],
        },
        project_a,
    ));

    assert!(
        read_row_as(&mut lab, &member, &k_doc, parent).is_some(),
        "unnarrowed entity row must stay visible even when its document has a narrowed edit"
    );
    let by_place: Vec<SeenRow> = decode(
        &done(lab.call_at(
            &member,
            READ_BY_PLACE,
            &TableSelection {
                table: TABLE_ENTITY,
                limit: 0,
            },
            parent,
        ))
        .0,
    );
    assert!(by_place.iter().any(|s| s.key == k_doc));
    let by_kind: Vec<SeenRow> = decode(
        &done(lab.call_at(
            &member,
            READ_BY_KIND,
            &KindSelection {
                kind: PROBE_DOC,
                limit: 0,
            },
            parent,
        ))
        .0,
    );
    assert!(by_kind.iter().any(|s| s.key == k_doc));
    assert!(
        !search_keys(&mut lab, &member, "bravo", parent).contains(&k_doc),
        "narrowed document edit words must not leak via memory.search"
    );
    let k_doc_clean: RowKey = decode(
        &done(lab.call_at(
            OWNER,
            PUT_ENTITY,
            &PutEntityInput {
                kind: PROBE_DOC,
                origin: b"doc-clean-alpha".to_vec(),
                label: "lantern clean alpha".into(),
                fields: BTreeMap::new(),
                level: level::PUBLIC,
                written_from: Vec::new(),
            },
            project_a,
        ))
        .0,
    );
    assert!(
        search_keys(&mut lab, &member, "lantern", parent).contains(&k_doc_clean),
        "unnarrowed doc entity without narrowed edits remains searchable"
    );

    let owner_doc: Option<String> =
        decode(&done(lab.call_at(OWNER, READ_DOCUMENT, &doc_id, parent)).0);
    assert_eq!(owner_doc.as_deref(), Some("public intro + bravo"));
    let member_doc: Option<String> =
        decode(&done(lab.call_at(&member, READ_DOCUMENT, &doc_id, parent)).0);
    assert_eq!(
        member_doc, None,
        "narrowed document edit must withhold document whole (never empty text)"
    );
    let doc_at_err = refused(lab.call_at(
        &member,
        READ_DOCUMENT_AT,
        &DocumentReadForm {
            document: DocumentId::head(doc_id),
            at: None,
            slice: Slice::default(),
        },
        parent,
    ));
    assert_eq!(doc_at_err.word, core_memory::words::NOT_SHOWN);

    // 2. Claim target entity enforcement:
    //    claim at parent targeting entity at narrowed Project B is hidden;
    //    claim at sibling Project C targeting entity at unnarrowed Project A stays visible.
    let ent_b = EntityId(Id::from_stored(&k_proj_b.key).expect("ent_b id"));
    let k_claim_on_b: RowKey = decode(
        &done(lab.call_at(
            OWNER,
            STATE_CLAIM,
            &StateClaimInput {
                kind: core_memory::shapes::KIND_CLAIM,
                subject: ent_b,
                predicate: Name::new("narrow_probe.state"),
                value: "secret-status".into(),
                holds: Window::ALWAYS,
                source: Source::UserStated,
                stake: Stake::Ordinary,
                level: level::PUBLIC,
                written_from: Vec::new(),
                origin: b"claim-on-b".to_vec(),
            },
            parent,
        ))
        .0,
    );
    let owner_claim: Option<SeenRow> =
        decode(&done(lab.call_at(OWNER, READ_ROW, &k_claim_on_b, parent)).0);
    assert!(owner_claim.is_some());
    assert!(
        read_row_as(&mut lab, &member, &k_claim_on_b, parent).is_none(),
        "claim at parent targeting narrowed Project B entity must be hidden"
    );

    let ent_a = EntityId(Id::from_stored(&k_proj_a.key).expect("ent_a id"));
    let k_claim_on_a: RowKey = decode(
        &done(lab.call_at(
            OWNER,
            STATE_CLAIM,
            &StateClaimInput {
                kind: core_memory::shapes::KIND_CLAIM,
                subject: ent_a,
                predicate: Name::new("narrow_probe.state"),
                value: "open-status".into(),
                holds: Window::ALWAYS,
                source: Source::UserStated,
                stake: Stake::Ordinary,
                level: level::PUBLIC,
                written_from: Vec::new(),
                origin: b"claim-on-a".to_vec(),
            },
            project_c,
        ))
        .0,
    );
    assert!(
        read_row_as(&mut lab, &member, &k_claim_on_a, parent).is_some(),
        "claim at unnarrowed Project C targeting unnarrowed Project A entity must remain visible"
    );

    // 3. Dual Grants: Grant A (`parent \ Project B`) + independent Grant B (`Project B`):
    //    invoking core `memory.read_row` AT `act_place = Project B` keeps parent & Project A readable!
    lab.give_at(member.holder(), &[powers::READ], project_b);
    assert!(
        read_row_as(&mut lab, &member, &k_parent, project_b).is_some(),
        "Grant A parent reach must not be dropped when acting at Project B via Grant B"
    );
    assert!(
        read_row_as(&mut lab, &member, &k_proj_a, project_b).is_some(),
        "Grant A sibling Project A reach must remain readable when acting at Project B"
    );
    assert!(
        read_row_as(&mut lab, &member, &k_proj_b, project_b).is_some(),
        "independent Grant B admits Project B row"
    );
}
