//! Grant-level sub-place read narrowing (`core-gate-read-sub-place-read-narrowing`):
//! narrowing `memory.read` away at a child sub-place or world must strictly block that narrowed
//! place (and everything nested under it, including child projects and derived rows) while
//! keeping unnarrowed parent, sibling, and other-world places visible across core Memory reads
//! and pack `NarrowedView` reads.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::register::Name;
use core_decls::grant::{GrantId, Reach, powers};
use core_gate::core_body::part_a::memory::{
    KindSelection, PUT_ENTITY, PutEntityInput, READ_BY_KIND, READ_BY_PLACE, READ_ROW, SEARCH,
    SearchHit, SearchQuery, SeenRow, TableSelection,
};
use core_gate::open::vault_place;
use core_grant::fold::{Narrow, act_kinds};
use core_rows::memory::{EntityBody, TABLE_ENTITY};
use core_rows::scope::{Axis, Place, level};
use core_rows::store::{KindDecl, RowKey, Shape};
use core_vault::{Verdict, log};
use laboratory::*;
use std::collections::{BTreeMap, BTreeSet};

const PROBE_PACK: Name = Name::new("narrow_probe");
const PROBE_NOTE: Name = Name::new("narrow_probe.note");
const PROBE_LIST: Name = Name::new("narrow_probe.list");

fn probe_pack() -> Pack {
    let mut d = declared(PROBE_PACK, &[PROBE_LIST]);
    let mut note = KindDecl::new(PROBE_NOTE, TABLE_ENTITY, Shape::Entity { document: None });
    note.indexed.words = true;
    d.kinds = vec![note];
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
