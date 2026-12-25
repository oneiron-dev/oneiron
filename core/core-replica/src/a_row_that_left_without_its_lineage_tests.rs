//! Proofs for row `a-row-at-the-logs-place-leaves-as-the-row-it-is` (turning the finding tests of
//! `a-row-that-left-without-its-lineage-is-found`).
//!
//! What this file proves on in-memory machines (zero house data, zero network), using rows of the
//! five lossy kinds from the house (`memory.document_edit`, `tasks.task`, `plan.plan`,
//! `plan.mark`, `agentdef.form`) and of `codemode.call`:
//!
//! - At both ordinary world places (`row.place != log_place()`) and `core_vault::log::log_place()`,
//!   EVERY path keeps a row's lineage, kind rule, marks, and versions beside: the full pass
//!   (`units_for_peer`), the pass by changed keys (`units_for_rows`), the versions-beside path
//!   (`BothStand` concurrent writes), saved image restore (`seal_image` -> `land_into_empty` /
//!   `restore_over_live`), fresh-state replacement (`fresh_state_for` -> `take_replacement`),
//!   single-row fetches (`row_unit_for_peer` / `row_unit_if_admitted`), and vault archive import
//!   (`take_out` -> `bring_in` / `approve_retained`).
//! - On a receiving machine B, a reader who may not read a row's source does not read the row
//!   (L1), and an erase statement of the source on B reaches the row (L2).
//! - WHO is offered a row, its companions, and its marks at `log_place()` stays unchanged: every
//!   machine that is sent anything (`sends_to`), including narrow-carriage and `Level::Shallow`
//!   machines, while `Level::Thin` and revoked (`Carriage::nothing()`) machines are sent nothing.

use crate::behind::{
    Level, PeerWants, fresh_state_for, holding_digest, move_copy, row_unit_for_peer,
    row_unit_if_admitted, take_replacement, units_for_peer, units_for_rows,
};
use crate::copies::{
    BringIn, BringInStep, Fullness, ImageForm, KeyCustody, NoOpenForms, RestoreFacts, TakeOut,
    approve_retained, bring_in, land_into_empty, restore_over_live, seal_image, take_out,
};
use crate::holding::{Carriage, EraseConfirmation, Holding, record_holding};
use crate::life::{BehindMove, BehindState};
use crate::merge::{MergeRule, mark_delete};
use crate::tests::{Copy, Vault, id, mid, pack_kinds, world};
use crate::unit::Unit;
use crate::versions_beside::{
    VersionId, for_local_commit, read_beside, read_seen, version_beside_key,
};
use core_base::register::{Name, Register, RegisterBuilder};
use core_memory::shapes::{KIND_DOCUMENT_EDIT, KIND_RECORD, TABLE_DOCUMENT};
use core_memory::{
    DeleteCause, Held, Mark, NewEntity, NewRecord, SideRows, Source, admits, delete, document_rows,
    entity_key, erase_begin, erase_statement, holders_key, lineage_held, lineage_key, lineage_of,
    mark_key_of, mark_of, plain_row_shown_to, purge, put_entity_with_document, put_record,
    put_table_row, record_key, redact,
};
use core_rows::memory::{
    KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass,
};
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::{
    Batch, Change, DocumentForm, Draft, Indexed, KindDecl, ReaderRule, RowKey, Shape, View,
};
use core_scope::{ScopeValue, Sight};
use core_secret::{FileKey, Keystore, PublicKey};
use core_store::Store;
use core_vault::log::log_place;
use std::collections::{BTreeMap, BTreeSet};

const TASKS_TASK: Name = Name::new("tasks.task");
const PLAN_PLAN: Name = Name::new("plan.plan");
const PLAN_MARK: Name = Name::new("plan.mark");
const AGENTDEF_FORM: Name = Name::new("agentdef.form");
const CODEMODE_CALL: Name = Name::new("codemode.call");
const HELD_NOTE: Name = Name::new("held.note");

fn task_decl() -> KindDecl {
    let mut k = KindDecl::new(
        TASKS_TASK,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .both_stand();
    k.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    k.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    k
}

fn plan_decl() -> KindDecl {
    let mut k = KindDecl::new(PLAN_PLAN, TABLE_RECORD, Shape::Record);
    k.erased_with = vec![PLAN_MARK, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    k
}

fn plan_mark_decl() -> KindDecl {
    KindDecl::new(PLAN_MARK, PLAN_MARK, Shape::Table)
        .read_by(ReaderRule::ReadersOfSources)
        .both_stand()
}

fn agentdef_form_decl() -> KindDecl {
    KindDecl::new(AGENTDEF_FORM, AGENTDEF_FORM, Shape::Table).both_stand()
}

fn codemode_call_decl() -> KindDecl {
    KindDecl::new(CODEMODE_CALL, CODEMODE_CALL, Shape::Table).read_by(ReaderRule::ReadersOfSources)
}

fn held_note_decl() -> KindDecl {
    KindDecl::new(HELD_NOTE, TABLE_RECORD, Shape::Record).read_by(ReaderRule::Holders)
}

fn memory_record_decl() -> KindDecl {
    core_memory::kinds()
        .into_iter()
        .find(|k| k.name == KIND_RECORD)
        .expect("memory.record kind")
}

fn house_kind_list() -> Vec<KindDecl> {
    let mut ks = Vec::new();
    ks.extend(core_rows::store::kinds());
    ks.extend(core_vault::kinds());
    ks.extend(core_memory::kinds());
    ks.extend(core_schedule::kinds());
    ks.extend(core_grant::kinds());
    ks.extend(crate::notion::kinds());
    ks.extend(pack_kinds());
    ks.push(task_decl());
    ks.push(plan_decl());
    ks.push(plan_mark_decl());
    ks.push(agentdef_form_decl());
    ks.push(codemode_call_decl());
    ks.push(held_note_decl());
    ks
}

fn house_kinds_register() -> Register<KindDecl> {
    let mut b = RegisterBuilder::new("kind");
    let lists: Vec<(&str, Vec<KindDecl>)> = vec![
        ("store", core_rows::store::kinds()),
        ("vault", core_vault::kinds()),
        ("memory", core_memory::kinds()),
        ("schedule", core_schedule::kinds()),
        ("grant", core_grant::kinds()),
        ("replica", crate::notion::kinds()),
        ("notes", pack_kinds()),
        ("tasks", vec![task_decl()]),
        ("plan", vec![plan_decl(), plan_mark_decl()]),
        ("agentdef", vec![agentdef_form_decl()]),
        ("codemode", vec![codemode_call_decl()]),
        ("held", vec![held_note_decl()]),
    ];
    for (owner, kinds) in lists {
        for k in kinds {
            b.declare(&Name::new(owner), k.name.clone(), k)
                .expect("a kind declared once");
        }
    }
    b.close()
}

fn copy_with_house_kinds(name: &str) -> Copy {
    let (store, mut handle) = Store::open_in_memory();
    let kinds = house_kinds_register();
    handle.set_kinds(&kinds).expect("kinds set");
    let mut copy = Copy {
        me: mid(name),
        store,
        handle,
        kinds,
        clock: 0,
    };
    copy.write(
        0,
        Batch::new().put(core_rows::store::storage_id_draft(
            id(&format!("storage of {name}")),
            world("w1"),
        )),
    );
    copy
}

fn owner_cx(at: u64) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: id("owner"),
            class: WriterClass::Human,
        },
        at: Moment(at),
    }
}

/// Applies a local batch with `versions_beside::for_local_commit`, matching `Gate::commit`.
fn write_local(c: &mut Copy, at: u64, batch: Batch) {
    let stamp = c.stamp(at);
    let view = c.view();
    let extra = for_local_commit(&view, &c.kinds, &batch, &[], false, &stamp);
    c.handle
        .apply(Change::from_batch(batch.and(extra), &stamp))
        .expect("the local batch applies");
}

/// One invented suite of all five lossy house kinds plus `codemode.call`, all derived from one
/// `RESTRICTED` source record at `place`.
struct SampleRows {
    source: RowKey,
    plan: RowKey,
    plan_mark: RowKey,
    task: RowKey,
    document_edit: RowKey,
    agentdef_form: RowKey,
    codemode_call: RowKey,
}

impl SampleRows {
    fn derived(&self) -> [(&'static str, &RowKey); 6] {
        [
            ("plan.plan", &self.plan),
            ("plan.mark", &self.plan_mark),
            ("tasks.task", &self.task),
            ("memory.document_edit", &self.document_edit),
            ("agentdef.form", &self.agentdef_form),
            ("codemode.call", &self.codemode_call),
        ]
    }
}

fn seed_six_kinds(c: &mut Copy, place: Place, tag: &str, base_at: u64) -> SampleRows {
    let rec_decl = memory_record_decl();
    let (src_id, src_batch) = put_record(
        &c.view(),
        &rec_decl,
        &owner_cx(base_at),
        NewRecord {
            place,
            text: format!("restricted source {tag}"),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::RESTRICTED,
            written_from: Vec::new(),
            origin: format!("src/{tag}").into_bytes(),
            occurred: None,
        },
    )
    .expect("source record");
    write_local(c, base_at, src_batch);
    let source = record_key(src_id);

    let (plan_id, plan_batch) = put_record(
        &c.view(),
        &plan_decl(),
        &owner_cx(base_at + 1),
        NewRecord {
            place,
            text: format!("plan {tag}"),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: vec![source.clone()],
            origin: format!("plan/{tag}").into_bytes(),
            occurred: None,
        },
    )
    .expect("plan.plan");
    write_local(c, base_at + 1, plan_batch);
    let plan = record_key(plan_id);

    let plan_mark = RowKey::new(PLAN_MARK, format!("mark/{tag}").into_bytes());
    let view = c.view();
    let mark_batch = put_table_row(
        &view,
        SideRows(&view),
        &|_| true,
        &plan_mark_decl(),
        &owner_cx(base_at + 2),
        Draft::of(
            plan_mark.clone(),
            PLAN_MARK,
            place,
            &format!("applied {tag}"),
        ),
        std::slice::from_ref(&source),
    )
    .expect("plan.mark");
    write_local(c, base_at + 2, mark_batch);

    let (task_id, task_batch) = put_entity_with_document(
        &c.view(),
        &|_| true,
        &task_decl(),
        &owner_cx(base_at + 3),
        NewEntity {
            origin: format!("task/{tag}").into_bytes(),
            place,
            label: format!("task {tag}"),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            document: Some(format!("brief {tag}")),
            source: Source::UserStated,
            written_from: vec![source.clone()],
        },
    )
    .expect("tasks.task with brief document");
    write_local(c, base_at + 3, task_batch);
    let task = entity_key(task_id);
    let docs = document_rows(&c.view(), task_id);
    assert_eq!(docs.len(), 1, "one memory.document_edit for the task brief");
    assert_eq!(docs[0].1.kind, KIND_DOCUMENT_EDIT);
    assert_eq!(docs[0].0.table, TABLE_DOCUMENT);
    let document_edit = docs[0].0.clone();

    let agentdef_form = RowKey::new(AGENTDEF_FORM, format!("form/{tag}").into_bytes());
    let view = c.view();
    let form_batch = put_table_row(
        &view,
        SideRows(&view),
        &|_| true,
        &agentdef_form_decl(),
        &owner_cx(base_at + 4),
        Draft::of(
            agentdef_form.clone(),
            AGENTDEF_FORM,
            place,
            &format!("form {tag}"),
        ),
        std::slice::from_ref(&source),
    )
    .expect("agentdef.form");
    write_local(c, base_at + 4, form_batch);

    let codemode_call = RowKey::new(CODEMODE_CALL, format!("call/{tag}").into_bytes());
    let view = c.view();
    let call_batch = put_table_row(
        &view,
        SideRows(&view),
        &|_| true,
        &codemode_call_decl(),
        &owner_cx(base_at + 5),
        Draft::of(
            codemode_call.clone(),
            CODEMODE_CALL,
            place,
            &format!("call {tag}"),
        ),
        std::slice::from_ref(&source),
    )
    .expect("codemode.call");
    write_local(c, base_at + 5, call_batch);

    let rows = SampleRows {
        source,
        plan,
        plan_mark,
        task,
        document_edit,
        agentdef_form,
        codemode_call,
    };
    let snap = c.view();
    for (label, key) in rows.derived() {
        assert!(snap.get(key).is_some(), "sender holds {label}");
        let lin =
            lineage_of(&snap, key).unwrap_or_else(|| panic!("sender holds lineage for {label}"));
        assert!(
            lin.sources.contains_key(&rows.source),
            "sender lineage for {label} names its source"
        );
    }
    rows
}

fn changed_since(c: &Copy, after: u64) -> BTreeSet<RowKey> {
    c.store
        .feed_since(after)
        .into_iter()
        .map(|entry| entry.key)
        .collect()
}

fn assert_all_kept(c: &Copy, rows: &SampleRows, where_said: &str) {
    let view = c.view();
    let reached = erase_statement(&view, &rows.source);
    for (label, key) in rows.derived() {
        assert!(view.get(key).is_some(), "{where_said}: row {label} arrived");
        let lin = lineage_of(&view, key)
            .unwrap_or_else(|| panic!("{where_said}: lineage for {label} arrived"));
        assert!(
            lin.sources.contains_key(&rows.source),
            "{where_said}: lineage for {label} names source"
        );
        assert!(
            reached.keys().contains(key),
            "{where_said}: erase of source reaches {label}"
        );
    }
}

#[test]
fn the_full_pass_and_a_rows_lineage() {
    let v = Vault::of(&["a", "b"]);
    let mut a = copy_with_house_kinds("a");
    let mut b = copy_with_house_kinds("b");

    let at_world = seed_six_kinds(&mut a, world("w1"), "full-w1", 10);
    let at_log = seed_six_kinds(&mut a, log_place(), "full-log", 30);

    let units = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    for (label, key) in at_log.derived() {
        let unit = units
            .iter()
            .find_map(|u| match u {
                Unit::Row(c) if &c.key == key => Some(c),
                _ => None,
            })
            .unwrap_or_else(|| panic!("full pass emitted unit for {label} at log_place()"));
        assert!(
            unit.with.iter().any(|(k, _)| *k == lineage_key(key)),
            "full pass carries lineage in `with` for {label} at log_place()"
        );
    }

    b.take_all(&v, mid("a"), &units);

    // At both world(w1) and log_place(): every row and its lineage arrive.
    assert_all_kept(&b, &at_world, "full pass at world(w1)");
    assert_all_kept(&b, &at_log, "full pass at log_place()");

    // Both sides hold every row and every lineage and compute the same holding_digest.
    let a_digest = holding_digest(&units_for_peer(
        &a.view(),
        &v.machines,
        &v.full(mid("b")),
        None,
    ));
    let b_digest = holding_digest(&units_for_peer(
        &b.view(),
        &v.machines,
        &v.full(mid("a")),
        None,
    ));
    assert_eq!(
        a_digest, b_digest,
        "A and B agree with all rows and lineages held on both sides"
    );
}

#[test]
fn the_pass_by_changed_keys_and_a_rows_lineage() {
    let v = Vault::of(&["a", "b"]);
    let mut a = copy_with_house_kinds("a");
    let mut b = copy_with_house_kinds("b");

    // Initial full pass so B is caught up to `after`.
    let base = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    b.take_all(&v, mid("a"), &base);

    // 1. World place: changed-keys pass carries every row and its lineage, and also re-sends a row
    // when only its lineage changes (redaction of its source).
    let after_world = a.view().seq();
    let at_world = seed_six_kinds(&mut a, world("w1"), "chg-w1", 10);
    let changed = changed_since(&a, after_world);
    for (_, key) in at_world.derived() {
        assert!(changed.contains(key));
        assert!(changed.contains(&lineage_key(key)));
    }
    let (units, _) = units_for_rows(&a.view(), &v.machines, &v.full(mid("b")), None, &changed);
    b.take_all(&v, mid("a"), &units);
    assert_all_kept(&b, &at_world, "changed-keys pass at world(w1)");

    let after_redact = a.view().seq();
    let red = redact(
        &a.view(),
        &memory_record_decl(),
        &owner_cx(25),
        &at_world.source,
        "[redacted]".into(),
    )
    .expect("redaction at world(w1)");
    write_local(&mut a, 25, red);
    let changed = changed_since(&a, after_redact);
    let (units, _) = units_for_rows(&a.view(), &v.machines, &v.full(mid("b")), None, &changed);
    b.take_all(&v, mid("a"), &units);
    for (label, key) in at_world.derived() {
        let lin = lineage_of(&b.view(), key).expect("sealed lineage on B");
        assert!(
            lin.sealed.is_some(),
            "changed-keys pass at world(w1) propagated sealed lineage for {label}"
        );
    }

    // 2. log_place(): changed-keys pass carries every row and its lineage, and propagates a
    // subsequent lineage-only change (redaction of its source) just as at a world place.
    let after_log = a.view().seq();
    let at_log = seed_six_kinds(&mut a, log_place(), "chg-log", 40);
    let changed = changed_since(&a, after_log);
    for (_, key) in at_log.derived() {
        assert!(changed.contains(key));
        assert!(changed.contains(&lineage_key(key)));
    }
    let (units, _) = units_for_rows(&a.view(), &v.machines, &v.full(mid("b")), None, &changed);
    b.take_all(&v, mid("a"), &units);
    assert_all_kept(&b, &at_log, "changed-keys pass at log_place()");

    let after_log_redact = a.view().seq();
    let red_log = redact(
        &a.view(),
        &memory_record_decl(),
        &owner_cx(60),
        &at_log.source,
        "[redacted]".into(),
    )
    .expect("redaction at log_place()");
    write_local(&mut a, 60, red_log);
    let changed = changed_since(&a, after_log_redact);
    assert!(
        changed.contains(&lineage_key(&at_log.plan)),
        "feed recorded the lineage update at log_place()"
    );
    let (units, _) = units_for_rows(&a.view(), &v.machines, &v.full(mid("b")), None, &changed);
    b.take_all(&v, mid("a"), &units);
    for (label, key) in at_log.derived() {
        let lin = lineage_of(&b.view(), key).expect("sealed lineage on B at log_place()");
        assert!(
            lin.sealed.is_some(),
            "changed-keys pass at log_place() propagated sealed lineage for {label}"
        );
    }
}

/// Writes concurrent versions of the four `BothStand` house kinds (`tasks.task`,
/// `memory.document_edit`, `plan.mark`, `agentdef.form`) on `c` at `place` under the same keys
/// (same origin and same human actor) so two machines produce true `version_beside` conflicts.
fn seed_both_stand_side(
    c: &mut Copy,
    place: Place,
    shared_tag: &str,
    side_tag: &str,
    at: u64,
) -> (RowKey, [(&'static str, RowKey); 4]) {
    let (src_id, src_batch) = put_record(
        &c.view(),
        &memory_record_decl(),
        &owner_cx(at),
        NewRecord {
            place,
            text: format!("source {shared_tag} {side_tag}"),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::RESTRICTED,
            written_from: Vec::new(),
            origin: format!("bs-src/{shared_tag}/{side_tag}").into_bytes(),
            occurred: None,
        },
    )
    .expect("both-stand source");
    write_local(c, at, src_batch);
    let src = record_key(src_id);

    let (task_id, task_batch) = put_entity_with_document(
        &c.view(),
        &|_| true,
        &task_decl(),
        &owner_cx(at + 1),
        NewEntity {
            origin: format!("bs-task/{shared_tag}").into_bytes(),
            place,
            label: format!("task {side_tag}"),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            document: Some(format!("brief {side_tag}")),
            source: Source::UserStated,
            written_from: vec![src.clone()],
        },
    )
    .expect("concurrent tasks.task");
    write_local(c, at + 1, task_batch);
    let task = entity_key(task_id);
    let docs = document_rows(&c.view(), task_id);
    assert_eq!(docs.len(), 1);
    let doc_edit = docs[0].0.clone();

    let mark = RowKey::new(PLAN_MARK, format!("bs-mark/{shared_tag}").into_bytes());
    let view = c.view();
    let mark_batch = put_table_row(
        &view,
        SideRows(&view),
        &|_| true,
        &plan_mark_decl(),
        &owner_cx(at + 2),
        Draft::of(mark.clone(), PLAN_MARK, place, &format!("mark {side_tag}")),
        std::slice::from_ref(&src),
    )
    .expect("concurrent plan.mark");
    write_local(c, at + 2, mark_batch);

    let form = RowKey::new(AGENTDEF_FORM, format!("bs-form/{shared_tag}").into_bytes());
    let view = c.view();
    let form_batch = put_table_row(
        &view,
        SideRows(&view),
        &|_| true,
        &agentdef_form_decl(),
        &owner_cx(at + 3),
        Draft::of(
            form.clone(),
            AGENTDEF_FORM,
            place,
            &format!("form {side_tag}"),
        ),
        std::slice::from_ref(&src),
    )
    .expect("concurrent agentdef.form");
    write_local(c, at + 3, form_batch);

    (
        src,
        [
            ("tasks.task", task),
            ("memory.document_edit", doc_edit),
            ("plan.mark", mark),
            ("agentdef.form", form),
        ],
    )
}

#[test]
fn the_versions_beside_way_and_a_rows_lineage() {
    let v = Vault::of(&["a", "b", "c"]);

    // 1. At a world place: concurrent BothStand writes keep BOTH the winning version's lineage and
    // each version_beside's lineage across A <-> B and when forwarded from B to a third copy C.
    {
        let mut a = copy_with_house_kinds("a");
        let mut b = copy_with_house_kinds("b");
        let mut c = copy_with_house_kinds("c");

        let (src_a, keys_a) = seed_both_stand_side(&mut a, world("w1"), "w1", "from-a", 10);
        let (src_b, keys_b) = seed_both_stand_side(&mut b, world("w1"), "w1", "from-b", 20);
        assert_eq!(
            keys_a, keys_b,
            "both machines wrote the same four BothStand keys"
        );

        let a_ids: Vec<VersionId> = keys_a
            .iter()
            .map(|(_, k)| VersionId::of_row(&a.view().get(k).unwrap()))
            .collect();

        let from_a = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
        b.take_all(&v, mid("a"), &from_a);
        let from_b = units_for_peer(&b.view(), &v.machines, &v.full(mid("a")), None);
        a.take_all(&v, mid("b"), &from_b);
        let to_c = units_for_peer(&b.view(), &v.machines, &v.full(mid("c")), None);
        c.take_all(&v, mid("b"), &to_c);

        for (machine_name, copy) in [("A", &a), ("B", &b), ("C", &c)] {
            let view = copy.view();
            for ((label, key), a_vid) in keys_a.iter().zip(&a_ids) {
                let live_lin = lineage_of(&view, key).unwrap_or_else(|| {
                    panic!("{machine_name} at world(w1): live winner {label} kept lineage")
                });
                assert!(
                    live_lin.sources.contains_key(&src_b),
                    "{machine_name} at world(w1): live winner {label} lineage names B's source"
                );
                let beside = read_beside(&view, key);
                assert_eq!(
                    beside.len(),
                    1,
                    "{machine_name} at world(w1): {label} keeps A's losing version beside"
                );
                let vb_key = version_beside_key(key, *a_vid);
                let vb_lin = lineage_of(&view, &vb_key).unwrap_or_else(|| {
                    panic!("{machine_name} at world(w1): version_beside {label} kept lineage")
                });
                assert!(
                    vb_lin.sources.contains_key(&src_a),
                    "{machine_name} at world(w1): version_beside {label} lineage names A's source"
                );
                assert!(read_seen(&view, key).is_some());
            }
        }
    }

    // 2. At log_place(): concurrent BothStand writes keep MergeRule::BothStand, BOTH the winning
    // version's lineage and each version_beside's lineage, and versions_seen across A <-> B -> C.
    {
        let mut a = copy_with_house_kinds("a");
        let mut b = copy_with_house_kinds("b");
        let mut c = copy_with_house_kinds("c");

        let (src_a, keys_a) = seed_both_stand_side(&mut a, log_place(), "lp", "from-a", 10);
        let (src_b, keys_b) = seed_both_stand_side(&mut b, log_place(), "lp", "from-b", 20);
        assert_eq!(keys_a, keys_b);

        let a_ids: Vec<VersionId> = keys_a
            .iter()
            .map(|(_, k)| VersionId::of_row(&a.view().get(k).unwrap()))
            .collect();

        let from_a = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
        for (label, key) in &keys_a {
            let unit = from_a
                .iter()
                .find_map(|u| match u {
                    Unit::Row(cr) if &cr.key == key => Some(cr),
                    _ => None,
                })
                .expect("unit for BothStand row at log_place()");
            assert_eq!(
                unit.merge,
                MergeRule::BothStand,
                "BothStand {label} at log_place() leaves with MergeRule::BothStand"
            );
            assert!(
                unit.with.iter().any(|(k, _)| *k == lineage_key(key)),
                "BothStand {label} at log_place() carries its lineage"
            );
        }

        b.take_all(&v, mid("a"), &from_a);
        let from_b = units_for_peer(&b.view(), &v.machines, &v.full(mid("a")), None);
        a.take_all(&v, mid("b"), &from_b);
        let to_c = units_for_peer(&b.view(), &v.machines, &v.full(mid("c")), None);
        c.take_all(&v, mid("b"), &to_c);

        for (machine_name, copy) in [("A", &a), ("B", &b), ("C", &c)] {
            let view = copy.view();
            for ((label, key), a_vid) in keys_a.iter().zip(&a_ids) {
                let live_lin = lineage_of(&view, key).unwrap_or_else(|| {
                    panic!("{machine_name} at log_place(): live winner {label} kept lineage")
                });
                assert!(
                    live_lin.sources.contains_key(&src_b),
                    "{machine_name} at log_place(): live winner {label} lineage names B's source"
                );
                let beside = read_beside(&view, key);
                assert_eq!(
                    beside.len(),
                    1,
                    "{machine_name} at log_place(): {label} keeps A's losing version beside"
                );
                let vb_key = version_beside_key(key, *a_vid);
                let vb_lin = lineage_of(&view, &vb_key).unwrap_or_else(|| {
                    panic!("{machine_name} at log_place(): version_beside {label} kept lineage")
                });
                assert!(
                    vb_lin.sources.contains_key(&src_a),
                    "{machine_name} at log_place(): version_beside {label} lineage names A's source"
                );
                assert!(read_seen(&view, key).is_some());
            }
        }
    }
}

#[test]
fn a_copy_or_restore_of_a_store_and_a_rows_lineage() {
    let kinds = house_kind_list();
    let mut a = copy_with_house_kinds("a");
    let at_world = seed_six_kinds(&mut a, world("w1"), "img-w1", 10);
    let at_log = seed_six_kinds(&mut a, log_place(), "img-log", 30);

    // 1. Saved image -> land_into_empty: copies view.every_row(), keeps lineage at BOTH places.
    let file_key = FileKey::generate();
    let image = seal_image(
        &a.view(),
        ImageForm::Backup,
        &kinds,
        &file_key,
        None,
        Moment(50),
    )
    .expect("seal image");
    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &custody,
        now: Moment(60),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };

    let mut empty = copy_with_house_kinds("b-empty");
    let landed =
        land_into_empty(&empty.view(), &image, &file_key, &facts).expect("land into empty");
    let stamp = empty.stamp(60);
    empty
        .handle
        .apply(landed.into_change(&stamp))
        .expect("land_into_empty applies");
    assert_all_kept(&empty, &at_world, "land_into_empty at world(w1)");
    assert_all_kept(&empty, &at_log, "land_into_empty at log_place()");

    // 2. Saved image -> restore_over_live: keeps lineage at BOTH places (including over an
    // existing live store).
    let mut live = copy_with_house_kinds("b-live");
    live.write(
        5,
        Batch::new().put(Draft::of(
            crate::tests::note_key("preexisting"),
            crate::tests::NOTE,
            world("w1"),
            &"live note".to_string(),
        )),
    );
    let restored =
        restore_over_live(&live.view(), &image, &file_key, &facts).expect("restore over live");
    let stamp = live.stamp(61);
    live.handle
        .apply(restored.into_change(&stamp))
        .expect("restore_over_live applies");
    assert_all_kept(&live, &at_world, "restore_over_live at world(w1)");
    assert_all_kept(&live, &at_log, "restore_over_live at log_place()");

    // 3. Fresh-state copy for a machine behind an erase (`fresh_state_for` -> `take_replacement`):
    // keeps lineage at BOTH world(w1) and log_place().
    let mut v = Vault::of(&["a", "b"]);
    v.machines.set_home(mid("a"));
    let mut b_rep = copy_with_house_kinds("b");
    for (at, by, to) in [
        (2, BehindMove::Fill, BehindState::Behind),
        (3, BehindMove::FallBehindErase, BehindState::BehindErase),
    ] {
        let moved = move_copy(&b_rep.view(), mid("a"), by, to, None).expect("behind erase");
        b_rep.write(at, moved);
    }
    let fresh = fresh_state_for(&a.view(), mid("a"), &v.machines, &v.full(mid("b")), None)
        .expect("fresh state from home");
    let taken = take_replacement(
        &b_rep.view(),
        mid("a"),
        &Carriage::whole_vault(),
        &fresh,
        &BTreeSet::new(),
    )
    .expect("take_replacement");
    let stamp = b_rep.stamp(70);
    b_rep
        .handle
        .apply(taken.into_change(&stamp))
        .expect("replacement applies");
    assert_all_kept(&b_rep, &at_world, "take_replacement at world(w1)");
    assert_all_kept(&b_rep, &at_log, "take_replacement at log_place()");

    // 4. Single-row on-demand fetches (`row_unit_for_peer` and `row_unit_if_admitted`): both carry
    // lineage at BOTH world(w1) and log_place().
    for (label, key) in at_world.derived() {
        let u1 = row_unit_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None, key)
            .expect("row_unit_for_peer at world(w1)");
        let u2 = row_unit_if_admitted(&a.view(), &v.machines, &v.full(mid("b")), None, key)
            .expect("row_unit_if_admitted at world(w1)");
        for (fn_name, u) in [("row_unit_for_peer", u1), ("row_unit_if_admitted", u2)] {
            assert!(
                matches!(u, Unit::Row(c) if c.with.iter().any(|(k, _)| *k == lineage_key(key))),
                "{fn_name} at world(w1) carries lineage for {label}"
            );
        }
    }
    for (label, key) in at_log.derived() {
        let u1 = row_unit_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None, key)
            .expect("row_unit_for_peer at log_place()");
        let u2 = row_unit_if_admitted(&a.view(), &v.machines, &v.full(mid("b")), None, key)
            .expect("row_unit_if_admitted at log_place()");
        for (fn_name, u) in [("row_unit_for_peer", u1), ("row_unit_if_admitted", u2)] {
            assert!(
                matches!(u, Unit::Row(c) if c.with.iter().any(|(k, _)| *k == lineage_key(key))),
                "{fn_name} at log_place() carries lineage for {label}"
            );
        }
    }
}

#[test]
fn the_moves_import_and_a_rows_lineage() {
    let kinds = house_kind_list();
    let mut a = copy_with_house_kinds("a");
    let mut ks = Keystore::in_memory();
    let owner = ks.generate();
    let chain = core_vault::start::start_a(&ks, &owner, [9; 32], Moment(1)).expect("start A");
    a.write(1, chain.rooting_batch(&a.view()).expect("rooting batch"));

    let at_world = seed_six_kinds(&mut a, world("w1"), "arc-w1", 10);
    let at_log = seed_six_kinds(&mut a, log_place(), "arc-log", 30);

    let out = TakeOut {
        kinds: &kinds,
        open_forms: &NoOpenForms,
        secrets: &[],
        secrets_not_opened: &[],
        attached: &[],
        fullness: Fullness::ProvedFull,
        at: Moment(50),
        by: id("owner"),
    };
    let (archive, _) = take_out(&a.view(), &out, &ks, &owner).expect("take_out archive");
    assert!(
        archive.files().contains_key("kinds/memory.lineage.jsonl"),
        "archive exports memory.lineage as its own file"
    );

    // 1. Owner's own archive brought into an empty store (`bring_in`).
    let mut target_empty = copy_with_house_kinds("b-empty");
    let owner_keys: BTreeSet<PublicKey> = [ks.public(&owner).expect("owner public key")]
        .into_iter()
        .collect();
    let cx_own = BringIn {
        kinds: &kinds,
        owner_keys: &owner_keys,
        now: Moment(60),
        by: id("owner"),
    };
    let brought = bring_in(&target_empty.view(), &archive, &cx_own).expect("own bring_in");
    assert!(brought.report.own);
    assert!(
        brought
            .steps
            .iter()
            .any(|(step, _)| *step == BringInStep::PlainLinks),
        "own bring_in runs PlainLinks for memory.lineage"
    );
    let stamp = target_empty.stamp(60);
    target_empty
        .handle
        .apply(brought.into_change(&stamp))
        .expect("own bring_in applies");
    assert_all_kept(
        &target_empty,
        &at_world,
        "own archive bring_in at world(w1)",
    );
    assert_all_kept(
        &target_empty,
        &at_log,
        "own archive bring_in at log_place()",
    );

    // 2. Archive from another signer retained in a live store and approved (`approve_retained`).
    let mut target_live = copy_with_house_kinds("b-live");
    let cx_other = BringIn {
        kinds: &kinds,
        owner_keys: &BTreeSet::new(),
        now: Moment(70),
        by: id("owner"),
    };
    let retained = bring_in(&target_live.view(), &archive, &cx_other).expect("other bring_in");
    assert!(!retained.report.own);
    let stamp = target_live.stamp(70);
    target_live
        .handle
        .apply(retained.into_change(&stamp))
        .expect("retain applies");
    let approved = approve_retained(&target_live.view(), retained.report.brought_back, &kinds)
        .expect("approve_retained");
    let stamp = target_live.stamp(71);
    target_live
        .handle
        .apply(approved.into_change(&stamp))
        .expect("approve_retained applies");
    assert_all_kept(
        &target_live,
        &at_world,
        "retained archive approve_retained at world(w1)",
    );
    assert_all_kept(
        &target_live,
        &at_log,
        "retained archive approve_retained at log_place()",
    );
}

#[test]
fn each_lossy_kind_of_the_house_and_its_lineage() {
    let mut v = Vault::of(&["a", "b"]);
    v.machines.set_home(mid("a"));
    let mut a = copy_with_house_kinds("a");

    // 1. Seed all five lossy house kinds AND codemode.call at log_place(), plus three
    // agentdef.form rows and one codemode.call at world places (reproducing the house's exact
    // 3-kept / 1-lost split on agentdef.form and proving codemode.call loses lineage too when
    // placed at log_place()).
    let at_log = seed_six_kinds(&mut a, log_place(), "house-log", 10);

    let mut world_forms = Vec::new();
    for (idx, wname) in [(1u64, "w1"), (2u64, "w2"), (3u64, "w3")] {
        let place = world(wname);
        let (src_id, src_batch) = put_record(
            &a.view(),
            &memory_record_decl(),
            &owner_cx(30 + idx * 2),
            NewRecord {
                place,
                text: format!("agentdef version source {wname}"),
                fields: BTreeMap::new(),
                source: Source::UserStated,
                level: level::RESTRICTED,
                written_from: Vec::new(),
                origin: format!("ad-src/{wname}").into_bytes(),
                occurred: None,
            },
        )
        .expect("world source");
        write_local(&mut a, 30 + idx * 2, src_batch);
        let src = record_key(src_id);

        let form_key = RowKey::new(AGENTDEF_FORM, format!("form/{wname}").into_bytes());
        let view = a.view();
        let form_batch = put_table_row(
            &view,
            SideRows(&view),
            &|_| true,
            &agentdef_form_decl(),
            &owner_cx(31 + idx * 2),
            Draft::of(
                form_key.clone(),
                AGENTDEF_FORM,
                place,
                &format!("form {wname}"),
            ),
            std::slice::from_ref(&src),
        )
        .expect("world agentdef.form");
        write_local(&mut a, 31 + idx * 2, form_batch);
        world_forms.push((form_key, src));
    }

    let world_call_place = world("w1");
    let world_call_key = RowKey::new(CODEMODE_CALL, b"call/world-w1".to_vec());
    let view = a.view();
    let call_batch = put_table_row(
        &view,
        SideRows(&view),
        &|_| true,
        &codemode_call_decl(),
        &owner_cx(45),
        Draft::of(
            world_call_key.clone(),
            CODEMODE_CALL,
            world_call_place,
            &"call at w1".to_string(),
        ),
        std::slice::from_ref(&world_forms[0].1),
    )
    .expect("world codemode.call");
    write_local(&mut a, 45, call_batch);

    // 2. Drive every losing way: full pass, pass by changed keys, and fresh-state replacement.
    let mut b_full = copy_with_house_kinds("b");
    let full_units = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    b_full.take_all(&v, mid("a"), &full_units);

    let mut b_changed = copy_with_house_kinds("b");
    let all_changed = changed_since(&a, 0);
    let (chg_units, _) = units_for_rows(
        &a.view(),
        &v.machines,
        &v.full(mid("b")),
        None,
        &all_changed,
    );
    b_changed.take_all(&v, mid("a"), &chg_units);

    let mut b_fresh = copy_with_house_kinds("b");
    for (at, by, to) in [
        (2, BehindMove::Fill, BehindState::Behind),
        (3, BehindMove::FallBehindErase, BehindState::BehindErase),
    ] {
        let moved = move_copy(&b_fresh.view(), mid("a"), by, to, None).expect("behind erase");
        b_fresh.write(at, moved);
    }
    let fresh_units = fresh_state_for(&a.view(), mid("a"), &v.machines, &v.full(mid("b")), None)
        .expect("fresh state");
    let taken = take_replacement(
        &b_fresh.view(),
        mid("a"),
        &Carriage::whole_vault(),
        &fresh_units,
        &BTreeSet::new(),
    )
    .expect("take_replacement");
    let stamp = b_fresh.stamp(90);
    b_fresh
        .handle
        .apply(taken.into_change(&stamp))
        .expect("replacement applies");

    // 3. Verify across all three ways:
    // - All 6 rows at log_place() (the 5 lossy house kinds AND codemode.call) KEEP their lineage;
    // - All 4 agentdef.form rows (3 world-placed + 1 at log_place()) AND both codemode.call rows
    //   keep their lineage;
    // - L1 (reader who may not read source is denied) and L2 (erase_statement on B reaches each
    //   derived row) hold on B for every row at log_place().
    let reader_at_log = ScopeValue {
        reader: id("member"),
        at: Moment(100),
        sights: vec![Sight {
            place: log_place(),
            window: Window::ALWAYS,
            floor: level::SENSITIVE,
        }],
    };
    let a_view = a.view();
    let a_reached = erase_statement(&a_view, &at_log.source);
    let mark_decl = plan_mark_decl();
    let call_decl = codemode_call_decl();

    for (way, b) in [
        ("full pass", &b_full),
        ("changed-keys pass", &b_changed),
        ("fresh-state replacement", &b_fresh),
    ] {
        assert_all_kept(b, &at_log, way);

        let b_view = b.view();
        let b_reached = erase_statement(&b_view, &at_log.source);
        // All 4 agentdef.form rows (3 world-placed + 1 at log_place()) keep their lineage on B:
        let kept_forms = world_forms
            .iter()
            .filter(|(k, src)| {
                b_view.get(k).is_some()
                    && lineage_of(&b_view, k).is_some_and(|l| l.sources.contains_key(src))
            })
            .count();
        assert_eq!(
            kept_forms, 3,
            "{way}: 3 world-placed agentdef.form rows kept lineage"
        );
        assert!(
            b_view.get(&at_log.agentdef_form).is_some()
                && lineage_of(&b_view, &at_log.agentdef_form)
                    .is_some_and(|l| l.sources.contains_key(&at_log.source)),
            "{way}: log_place() agentdef.form row kept lineage"
        );
        assert!(
            lineage_of(&b_view, &world_call_key)
                .is_some_and(|l| l.sources.contains_key(&world_forms[0].1)),
            "{way}: world-placed codemode.call kept lineage"
        );

        // L1 & L2 for every row at log_place():
        for (label, key) in at_log.derived() {
            let row_a = a_view.get(key).expect("row on A");
            let row_b = b_view.get(key).expect("row on B");
            assert!(
                !admits(
                    &reader_at_log,
                    &row_a,
                    level::PRIVATE,
                    &lineage_held(&a_view, key)
                ),
                "{way}: on A, restricted source lineage keeps SENSITIVE reader out of {label}"
            );
            assert!(
                matches!(
                    lineage_held(&b_view, key),
                    Held::Lineage(ref lin) if lin.sources.contains_key(&at_log.source)
                ),
                "{way}: L1 — {label} holds its source lineage on B"
            );
            assert!(
                !admits(
                    &reader_at_log,
                    &row_b,
                    level::PRIVATE,
                    &lineage_held(&b_view, key)
                ),
                "{way}: L1 — SENSITIVE reader who may not read source is denied {label} on B"
            );
            assert!(
                a_reached.keys().contains(key),
                "{way}: on A, erase of source reaches {label}"
            );
            assert!(
                b_reached.keys().contains(key),
                "{way}: L2 — on B, erase_statement of source reaches {label}"
            );
        }

        // Plain-table ReaderRule::ReadersOfSources check (plan.mark and codemode.call):
        // On both A and B, a SENSITIVE reader is denied and a RESTRICTED reader is admitted.
        let restricted_reader = ScopeValue {
            reader: id("member"),
            at: Moment(100),
            sights: vec![Sight {
                place: log_place(),
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }],
        };
        for (label, decl, key) in [
            ("plan.mark", &mark_decl, &at_log.plan_mark),
            ("codemode.call", &call_decl, &at_log.codemode_call),
        ] {
            let row_a = a_view.get(key).expect("row on A");
            let row_b = b_view.get(key).expect("row on B");
            assert!(
                !plain_row_shown_to(&a_view, decl, key, &row_a, [&reader_at_log]),
                "{way}: on A, plain_row_shown_to refuses SENSITIVE reader for {label}"
            );
            assert!(
                plain_row_shown_to(&a_view, decl, key, &row_a, [&restricted_reader]),
                "{way}: on A, plain_row_shown_to admits RESTRICTED reader for {label}"
            );
            assert!(
                !plain_row_shown_to(&b_view, decl, key, &row_b, [&reader_at_log]),
                "{way}: on B, plain_row_shown_to refuses SENSITIVE reader for {label}"
            );
            assert!(
                plain_row_shown_to(&b_view, decl, key, &row_b, [&restricted_reader]),
                "{way}: on B, plain_row_shown_to admits RESTRICTED reader for {label}"
            );
        }

        let da = holding_digest(&units_for_peer(
            &a.view(),
            &v.machines,
            &v.full(mid("b")),
            None,
        ));
        let db = holding_digest(&units_for_peer(
            &b.view(),
            &v.machines,
            &v.full(mid("a")),
            None,
        ));
        assert_eq!(da, db, "{way}: A and B agree on holding_digest");
    }
}

#[test]
fn a_narrow_carriage_and_a_shallow_machine_still_get_a_row_at_the_logs_place_and_a_thin_machine_nothing()
 {
    let mut v = Vault::of(&[
        "a",
        "narrow",
        "shallow",
        "narrow_shallow",
        "thin",
        "revoked",
    ]);
    let narrow_carriage = Carriage::at(&[world("w1")]);
    assert!(
        !narrow_carriage.admits(&log_place()),
        "narrow carriage must not admit log_place() directly"
    );
    v.carries.insert(mid("narrow"), narrow_carriage.clone());
    v.carries
        .insert(mid("narrow_shallow"), narrow_carriage.clone());
    v.carries.insert(mid("revoked"), Carriage::nothing());

    let mut a = copy_with_house_kinds("a");
    let at_log = seed_six_kinds(&mut a, log_place(), "f1-log", 10);
    let at_w2 = seed_six_kinds(&mut a, world("w2"), "f1-w2", 30);
    let holding_batch = record_holding(
        &a.view(),
        &Holding {
            machine: mid("a"),
            level: core_machine::Residence(6),
            carriage: Carriage::whole_vault(),
            compared_at: Some(Moment(50)),
        },
    );
    a.write(50, holding_batch);
    let holding_key = RowKey::by_id(crate::TABLE_HOLDING, mid("a").0);

    let wants_narrow = v.full(mid("narrow"));
    let wants_shallow = PeerWants {
        level: Level::Shallow,
        ..v.full(mid("shallow"))
    };
    let wants_narrow_shallow = PeerWants {
        level: Level::Shallow,
        ..v.full(mid("narrow_shallow"))
    };
    let wants_thin = PeerWants {
        level: Level::Thin,
        ..v.full(mid("thin"))
    };
    let wants_revoked = v.full(mid("revoked"));

    let all_changed = changed_since(&a, 0);

    // Narrow carriage, Shallow, and Narrow+Shallow all receive every row at log_place() with its
    // lineage (never dropped and never downgraded to thin_index), while respecting RP-6 & level for w2.
    for (name, wants) in [
        ("narrow", &wants_narrow),
        ("shallow", &wants_shallow),
        ("narrow_shallow", &wants_narrow_shallow),
    ] {
        let full = units_for_peer(&a.view(), &v.machines, wants, None);
        let (chg, _) = units_for_rows(&a.view(), &v.machines, wants, None, &all_changed);

        assert!(
            full.iter()
                .any(|u| matches!(u, Unit::Row(c) if c.key == holding_key)),
            "{name}: receives vault-wide replica.holding at log_place()"
        );
        assert!(
            !full
                .iter()
                .any(|u| matches!(u, Unit::Row(c) if c.key == crate::thin_index_key(&at_log.task))),
            "{name}: entity at log_place() is sent whole, not downgraded to thin_index"
        );
        assert!(
            !full
                .iter()
                .any(|u| matches!(u, Unit::Row(c) if c.key == at_w2.source)),
            "{name}: unopened/unadmitted world(w2) record is not sent"
        );

        for (label, key) in at_log.derived() {
            for (pass_name, list) in [("full pass", &full), ("changed-keys", &chg)] {
                let unit = list
                    .iter()
                    .find_map(|u| match u {
                        Unit::Row(c) if &c.key == key => Some(c),
                        _ => None,
                    })
                    .unwrap_or_else(|| {
                        panic!("{name} ({pass_name}): missing {label} at log_place()")
                    });
                assert!(
                    unit.with.iter().any(|(k, _)| *k == lineage_key(key)),
                    "{name} ({pass_name}): {label} at log_place() carries its lineage"
                );
            }
            let u1 = row_unit_for_peer(&a.view(), &v.machines, wants, None, key)
                .unwrap_or_else(|| panic!("{name}: row_unit_for_peer missing {label}"));
            let u2 = row_unit_if_admitted(&a.view(), &v.machines, wants, None, key)
                .unwrap_or_else(|| panic!("{name}: row_unit_if_admitted missing {label}"));
            for (fn_name, u) in [("row_unit_for_peer", u1), ("row_unit_if_admitted", u2)] {
                assert!(
                    matches!(u, Unit::Row(c) if c.with.iter().any(|(k, _)| *k == lineage_key(key))),
                    "{name}: {fn_name} carries lineage for {label} at log_place()"
                );
            }
        }

        let mut peer_copy = copy_with_house_kinds(name);
        peer_copy.take_all(&v, mid("a"), &full);
        assert_all_kept(&peer_copy, &at_log, name);
    }

    // Thin and revoked machines are sent NOTHING at all (not even at log_place()).
    for (name, wants) in [("thin", &wants_thin), ("revoked", &wants_revoked)] {
        assert!(
            units_for_peer(&a.view(), &v.machines, wants, None).is_empty(),
            "{name}: units_for_peer sends nothing"
        );
        assert!(
            units_for_rows(&a.view(), &v.machines, wants, None, &all_changed)
                .0
                .is_empty(),
            "{name}: units_for_rows sends nothing"
        );
        for (_, key) in at_log.derived() {
            assert!(
                row_unit_for_peer(&a.view(), &v.machines, wants, None, key).is_none(),
                "{name}: row_unit_for_peer sends nothing"
            );
            assert!(
                row_unit_if_admitted(&a.view(), &v.machines, wants, None, key).is_none(),
                "{name}: row_unit_if_admitted sends nothing"
            );
        }
        assert!(
            row_unit_for_peer(&a.view(), &v.machines, wants, None, &holding_key).is_none(),
            "{name}: row_unit_for_peer sends nothing for replica.holding"
        );
    }
}

#[test]
fn a_mark_at_the_logs_place_reaches_every_machine_its_row_reaches() {
    let mut v = Vault::of(&["a", "narrow", "shallow", "narrow_shallow", "thin"]);
    let narrow_carriage = Carriage::at(&[world("w1")]);
    v.carries.insert(mid("narrow"), narrow_carriage.clone());
    v.carries.insert(mid("narrow_shallow"), narrow_carriage);

    let mut a = copy_with_house_kinds("a");
    let rec_decl = memory_record_decl();

    // 1. A row at log_place() with BOTH lineage and a holders list riding beside it.
    let (src_id, src_batch) = put_record(
        &a.view(),
        &rec_decl,
        &owner_cx(10),
        NewRecord {
            place: log_place(),
            text: "source to redact".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: b"f2/src".to_vec(),
            occurred: None,
        },
    )
    .expect("source");
    write_local(&mut a, 10, src_batch);
    let src_key = record_key(src_id);

    let (derived_id, derived_batch) = put_record(
        &a.view(),
        &rec_decl,
        &owner_cx(11),
        NewRecord {
            place: log_place(),
            text: "derived at log".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: vec![src_key.clone()],
            origin: b"f2/derived".to_vec(),
            occurred: None,
        },
    )
    .expect("derived");
    write_local(&mut a, 11, derived_batch);
    let derived_key = record_key(derived_id);

    // Held row with a memory.holders companion at log_place():
    let (held_id, held_batch) = put_record(
        &a.view(),
        &held_note_decl(),
        &a.cx(12),
        NewRecord {
            place: log_place(),
            text: "held at log".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: b"f2/held".to_vec(),
            occurred: None,
        },
    )
    .expect("held record");
    let held_key = record_key(held_id);
    a.write(12, held_batch);

    // 2. Rows at log_place() to delete (Memory delete + Replica delete) and to erase.
    let (mem_del_id, mem_del_batch) = put_record(
        &a.view(),
        &rec_decl,
        &owner_cx(13),
        NewRecord {
            place: log_place(),
            text: "to delete via memory".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: b"f2/mem-del".to_vec(),
            occurred: None,
        },
    )
    .expect("mem_del");
    write_local(&mut a, 13, mem_del_batch);
    let mem_del_key = record_key(mem_del_id);

    let rep_del_key = crate::tests::note_key("rep-del-at-log");
    a.write(
        14,
        Batch::new().put(Draft::of(
            rep_del_key.clone(),
            crate::tests::NOTE,
            log_place(),
            &"to delete via replica".to_string(),
        )),
    );

    let (erased_id, erased_batch) = put_record(
        &a.view(),
        &rec_decl,
        &owner_cx(15),
        NewRecord {
            place: log_place(),
            text: "to erase at log".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: b"f2/erased".to_vec(),
            occurred: None,
        },
    )
    .expect("erased");
    write_local(&mut a, 15, erased_batch);
    let erased_key = record_key(erased_id);

    let mut peer_narrow = copy_with_house_kinds("narrow");
    let mut peer_shallow = copy_with_house_kinds("shallow");
    let mut peer_narrow_shallow = copy_with_house_kinds("narrow_shallow");
    let wants_narrow = v.full(mid("narrow"));
    let wants_shallow = PeerWants {
        level: Level::Shallow,
        ..v.full(mid("shallow"))
    };
    let wants_narrow_shallow = PeerWants {
        level: Level::Shallow,
        ..v.full(mid("narrow_shallow"))
    };
    let wants_thin = PeerWants {
        level: Level::Thin,
        ..v.full(mid("thin"))
    };

    // Initial sync: rows + companions (lineage & holders) reach narrow, shallow, and narrow_shallow.
    for (name, peer, wants) in [
        ("narrow", &mut peer_narrow, &wants_narrow),
        ("shallow", &mut peer_shallow, &wants_shallow),
        (
            "narrow_shallow",
            &mut peer_narrow_shallow,
            &wants_narrow_shallow,
        ),
    ] {
        let units = units_for_peer(&a.view(), &v.machines, wants, None);
        let held_unit = units
            .iter()
            .find_map(|u| match u {
                Unit::Row(c) if c.key == held_key => Some(c),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{name}: missing held row at log_place()"));
        assert!(
            held_unit
                .with
                .iter()
                .any(|(k, _)| *k == holders_key(&held_key)),
            "{name}: holders list rides beside held row at log_place()"
        );
        peer.take_all(&v, mid("a"), &units);
        assert!(peer.view().get(&derived_key).is_some());
        assert!(lineage_of(&peer.view(), &derived_key).is_some());
        assert!(peer.view().get(&holders_key(&held_key)).is_some());
        assert!(peer.view().get(&mem_del_key).is_some());
        assert!(peer.view().get(&rep_del_key).is_some());
        assert!(peer.view().get(&erased_key).is_some());
    }

    // Now write all three mark kinds at log_place(): redaction, delete (Memory + Replica), and erase.
    let red = redact(
        &a.view(),
        &rec_decl,
        &owner_cx(20),
        &src_key,
        "[redacted]".into(),
    )
    .expect("redact");
    write_local(&mut a, 20, red);

    let mdel = delete(&a.view(), &owner_cx(21), &mem_del_key, DeleteCause::Asked).expect("delete");
    write_local(&mut a, 21, mdel);

    let rdel = mark_delete(&a.view(), &rep_del_key, Moment(22)).expect("mark_delete");
    a.write(22, rdel);

    let (_, eb) = erase_begin(&a.view(), &owner_cx(23), &erased_key).expect("erase_begin");
    write_local(&mut a, 23, eb);

    // Even before purge, erased_key is kept out (RP-4) and its erase mark leaves as Unit::EraseMark!
    for (name, wants) in [
        ("narrow", &wants_narrow),
        ("shallow", &wants_shallow),
        ("narrow_shallow", &wants_narrow_shallow),
    ] {
        let pre_purge = units_for_peer(&a.view(), &v.machines, wants, None);
        assert!(
            !pre_purge
                .iter()
                .any(|u| matches!(u, Unit::Row(c) if c.key == erased_key)),
            "{name}: row in an erase does not leave at log_place() before purge"
        );
        assert!(
            pre_purge.iter().any(
                |u| matches!(u, Unit::EraseMark(m) if m.marked().as_ref() == Some(&erased_key))
            ),
            "{name}: erase mark at log_place() leaves as Unit::EraseMark"
        );
    }

    let pg = purge(&a.view(), &owner_cx(24), &erased_key).expect("purge");
    write_local(&mut a, 24, pg);

    // Thin machine receives none of the marks or rows.
    assert!(
        units_for_peer(&a.view(), &v.machines, &wants_thin, None).is_empty(),
        "thin machine receives no row and no mark at log_place()"
    );

    // Narrow, Shallow, and Narrow+Shallow receive every mark at log_place() as its mark unit.
    let red_mark_key = mark_key_of(&src_key);
    for (name, peer, wants) in [
        ("narrow", &mut peer_narrow, &wants_narrow),
        ("shallow", &mut peer_shallow, &wants_shallow),
        (
            "narrow_shallow",
            &mut peer_narrow_shallow,
            &wants_narrow_shallow,
        ),
    ] {
        let units = units_for_peer(&a.view(), &v.machines, wants, None);
        assert!(
            units.iter().any(|u| matches!(
                u,
                Unit::Row(c) if c.key == red_mark_key && c.merge == MergeRule::StrongerMark
            )),
            "{name}: redaction mark at log_place() leaves with MergeRule::StrongerMark"
        );
        assert!(
            units.iter().any(
                |u| matches!(u, Unit::DeleteMark(m) if m.marked().as_ref() == Some(&mem_del_key))
            ),
            "{name}: Memory delete mark at log_place() leaves as Unit::DeleteMark"
        );
        assert!(
            units.iter().any(
                |u| matches!(u, Unit::DeleteMark(m) if m.marked().as_ref() == Some(&rep_del_key))
            ),
            "{name}: Replica delete mark at log_place() leaves as Unit::DeleteMark"
        );
        assert!(
            units.iter().any(
                |u| matches!(u, Unit::EraseMark(m) if m.marked().as_ref() == Some(&erased_key))
            ),
            "{name}: erase mark at log_place() leaves as Unit::EraseMark"
        );

        peer.take_all(&v, mid("a"), &units);
        let view = peer.view();
        assert!(
            lineage_of(&view, &derived_key).is_some_and(|l| l.sealed.is_some()),
            "{name}: redaction at log_place() sealed derived row"
        );
        assert!(
            view.get(&mem_del_key).is_none()
                && matches!(mark_of(&view, &mem_del_key), Some(Mark::Deleted { .. })),
            "{name}: Memory delete mark removed row at log_place()"
        );
        assert!(
            view.get(&rep_del_key).is_none(),
            "{name}: Replica delete mark removed row at log_place()"
        );
        assert!(
            view.get(&erased_key).is_none()
                && matches!(mark_of(&view, &erased_key), Some(Mark::Erased { .. })),
            "{name}: erase mark destroyed row at log_place()"
        );
    }
}

mod row_law_property {
    use super::*;
    use proptest::prelude::*;

    fn level_of(idx: u8) -> Level {
        match idx % 6 {
            0 => Level::Thin,
            1 => Level::Shallow,
            2 => Level::FollowWorlds,
            3 => Level::RecentMonths,
            4 => Level::Predicted,
            _ => Level::FullCopy,
        }
    }

    fn carriage_of(idx: u8) -> Carriage {
        match idx % 3 {
            0 => Carriage::nothing(),
            1 => Carriage::at(&[world("w1")]),
            _ => Carriage::whole_vault(),
        }
    }

    /// Signature of WHAT a unit carries (unit variant, merge rule, and companion key set),
    /// independent of the row's place.
    fn unit_shape(u: &Unit) -> (&'static str, Option<MergeRule>, BTreeSet<RowKey>) {
        match u {
            Unit::Row(c) => (
                "row",
                Some(c.merge),
                c.with.iter().map(|(k, _)| k.clone()).collect(),
            ),
            Unit::DeleteMark(m) => (
                "delete_mark",
                None,
                m.with.iter().map(|(k, _)| k.clone()).collect(),
            ),
            Unit::EraseMark(_) => ("erase_mark", None, BTreeSet::new()),
            Unit::Catalogue(_) => ("catalogue", None, BTreeSet::new()),
            Unit::Act(_) => ("act", None, BTreeSet::new()),
        }
    }

    fn seed_one(
        kind_choice: u8,
        place: Place,
        with_lineage: bool,
        mark_kind: u8,
    ) -> (Copy, RowKey, Option<RowKey>) {
        let mut c = copy_with_house_kinds("a");
        let rec_decl = memory_record_decl();
        let src_key = if with_lineage {
            let (sid, sb) = put_record(
                &c.view(),
                &rec_decl,
                &owner_cx(5),
                NewRecord {
                    place,
                    text: "src".into(),
                    fields: BTreeMap::new(),
                    source: Source::UserStated,
                    level: level::RESTRICTED,
                    written_from: Vec::new(),
                    origin: b"prop/src".to_vec(),
                    occurred: None,
                },
            )
            .unwrap();
            write_local(&mut c, 5, sb);
            Some(record_key(sid))
        } else {
            None
        };
        let wf: Vec<RowKey> = src_key.clone().into_iter().collect();

        let key = match kind_choice % 5 {
            0 => {
                // memory.record (LaterStamp on TABLE_RECORD)
                let (rid, rb) = put_record(
                    &c.view(),
                    &rec_decl,
                    &owner_cx(10),
                    NewRecord {
                        place,
                        text: "rec".into(),
                        fields: BTreeMap::new(),
                        source: Source::UserStated,
                        level: level::PRIVATE,
                        written_from: wf,
                        origin: b"prop/rec".to_vec(),
                        occurred: None,
                    },
                )
                .unwrap();
                write_local(&mut c, 10, rb);
                record_key(rid)
            }
            1 => {
                // agentdef.form (BothStand table)
                let k = RowKey::new(AGENTDEF_FORM, b"prop/form".to_vec());
                let view = c.view();
                let batch = put_table_row(
                    &view,
                    SideRows(&view),
                    &|_| true,
                    &agentdef_form_decl(),
                    &owner_cx(10),
                    Draft::of(k.clone(), AGENTDEF_FORM, place, &"form".to_string()),
                    &wf,
                )
                .unwrap();
                write_local(&mut c, 10, batch);
                k
            }
            2 => {
                // replica.erase_confirmation (Shape::Record -> ByIdentity)
                let conf = EraseConfirmation {
                    asked: crate::tests::note_key("asked"),
                    machine: mid("a"),
                    at: Moment(10),
                };
                let k = crate::holding::confirmation_key(&conf.asked, conf.machine);
                let mut d =
                    crate::draft_in_form(k.clone(), crate::KIND_ERASE_CONFIRMATION, place, &conf);
                d.place = place;
                c.write(10, Batch::new().put(d));
                k
            }
            3 => {
                // replica.holding (Shape::Table -> LaterStamp)
                let h = Holding {
                    machine: mid("a"),
                    level: core_machine::Residence(6),
                    carriage: Carriage::whole_vault(),
                    compared_at: None,
                };
                let k = RowKey::by_id(crate::TABLE_HOLDING, mid("a").0);
                c.write(
                    10,
                    Batch::new().put(crate::draft_in_form(
                        k.clone(),
                        crate::KIND_HOLDING,
                        place,
                        &h,
                    )),
                );
                k
            }
            _ => {
                // Unknown / undeclared kind (CONDITION NOT READ)
                let unk = Name::new("unknown.kind");
                let k = RowKey::new(unk.clone(), b"prop/unk".to_vec());
                c.write(
                    10,
                    Batch::new().put(Draft::of(k.clone(), unk, place, &"raw".to_string())),
                );
                k
            }
        };

        // Apply optional mark (only on memory.record / agentdef.form which accept marks).
        let mark_key = if (kind_choice % 5) <= 1 {
            match mark_kind % 4 {
                1 if (kind_choice % 5) == 0 => {
                    let red = redact(
                        &c.view(),
                        &rec_decl,
                        &owner_cx(20),
                        &key,
                        "[redacted]".into(),
                    )
                    .unwrap();
                    write_local(&mut c, 20, red);
                    Some(mark_key_of(&key))
                }
                2 => {
                    if (kind_choice % 5) == 0 {
                        let del =
                            delete(&c.view(), &owner_cx(20), &key, DeleteCause::Asked).unwrap();
                        write_local(&mut c, 20, del);
                        Some(mark_key_of(&key))
                    } else {
                        let del = mark_delete(&c.view(), &key, Moment(20)).unwrap();
                        c.write(20, del);
                        Some(crate::unit::mark_key_in(crate::TABLE_DELETE_MARK, &key))
                    }
                }
                3 => {
                    let (_, eb) = erase_begin(&c.view(), &owner_cx(20), &key).unwrap();
                    write_local(&mut c, 20, eb);
                    Some(mark_key_of(&key))
                }
                _ => None,
            }
        } else {
            None
        };

        (c, key, mark_key)
    }

    fn find_unit<'a>(units: &'a [Unit], k: &RowKey) -> Option<&'a Unit> {
        units.iter().find(|u| match u {
            Unit::Row(c) => &c.key == k,
            Unit::DeleteMark(m) | Unit::EraseMark(m) => &m.key == k,
            _ => false,
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn place_decides_who_carries_and_kind_decides_what_leaves(
            kind_choice in 0u8..5,
            with_lineage in any::<bool>(),
            mark_kind in 0u8..4,
            level_idx in 0u8..6,
            carriage_idx in 0u8..3,
        ) {
            let v = Vault::of(&["a", "b"]);
            let (at_log, key_log, mk_log) =
                seed_one(kind_choice, log_place(), with_lineage, mark_kind);
            let (at_w1, key_w1, mk_w1) =
                seed_one(kind_choice, world("w1"), with_lineage, mark_kind);

            // Law 1 (WHAT): for an admitted full peer, log_place() and world("w1") emit the exact
            // same unit shape, MergeRule, and companion key set for both the row and any mark.
            let full_b = v.full(mid("b"));
            let units_log = units_for_peer(&at_log.view(), &v.machines, &full_b, None);
            let units_w1 = units_for_peer(&at_w1.view(), &v.machines, &full_b, None);
            prop_assert_eq!(
                find_unit(&units_log, &key_log).map(unit_shape),
                find_unit(&units_w1, &key_w1).map(unit_shape)
            );
            if let (Some(ml), Some(mw)) = (&mk_log, &mk_w1) {
                prop_assert_eq!(
                    find_unit(&units_log, ml).map(unit_shape),
                    find_unit(&units_w1, mw).map(unit_shape)
                );
            }

            // Law 2 (WHO): at log_place(), a peer receives the row/mark iff level != Thin and
            // !carriage.is_nothing(), with the exact same unit shape as a FullCopy whole-vault peer.
            let level = level_of(level_idx);
            let carriage = carriage_of(carriage_idx);
            let wants = PeerWants {
                level,
                carriage: carriage.clone(),
                ..v.full(mid("b"))
            };
            let peer_units = units_for_peer(&at_log.view(), &v.machines, &wants, None);
            let expected_sends = level != Level::Thin && !carriage.is_nothing();
            if expected_sends {
                prop_assert_eq!(
                    find_unit(&peer_units, &key_log).map(unit_shape),
                    find_unit(&units_log, &key_log).map(unit_shape)
                );
                if let Some(ml) = &mk_log {
                    prop_assert_eq!(
                        find_unit(&peer_units, ml).map(unit_shape),
                        find_unit(&units_log, ml).map(unit_shape)
                    );
                }
            } else {
                prop_assert!(peer_units.is_empty());
            }
        }
    }
}
