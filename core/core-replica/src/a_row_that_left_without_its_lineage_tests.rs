//! A row travels with its lineage even at the vault's log place (ARCH-0099 C4).
//! L1 keeps readers of a derivative within the source's scope. L2 makes an
//! erase of the source reach the derivative on every receiving machine.

use crate::behind::{
    Level, PeerWants, fresh_state_for, holding_digest, row_unit_for_peer,
    row_unit_if_admitted, units_for_peer, units_for_rows,
};
use crate::copies::{
    BringIn, BringInStep, ImageForm, KeyCustody, RestoreFacts, approve_retained, bring_in,
    land_into_empty, restore_over_live, seal_image,
};
use crate::holding::{Carriage, Holding, confirm_here, record_holding};
use crate::merge::{MergeRule, mark_delete};
use crate::tests::{Copy, NOTE, Owner, Vault, id, mid, note_key, pack_kinds, registered, world};
use crate::unit::{CarriedRow, Unit};
use crate::versions_beside::{
    VersionId, for_local_commit, read_beside, read_seen, version_beside_key,
};
use core_base::register::Name;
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
    Batch, DocumentForm, Draft, Indexed, KindDecl, ReaderRule, RowKey, Shape, View, Want,
};
use core_scope::{ScopeValue, Sight};
use core_secret::FileKey;
use core_vault::log::log_place;
use std::collections::BTreeSet;

const TASK: Name = Name::new("tasks.task");
const PLAN: Name = Name::new("plan.plan");
const MARK: Name = Name::new("plan.mark");
const FORM: Name = Name::new("agentdef.form");
const CALL: Name = Name::new("codemode.call");
const HELD: Name = Name::new("held.note");

fn packs() -> [(&'static str, Vec<KindDecl>); 8] {
    let text = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    let mut task = KindDecl::new(TASK, TABLE_ENTITY, text).both_stand();
    task.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    task.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let mut plan = KindDecl::new(PLAN, TABLE_RECORD, Shape::Record);
    plan.erased_with = vec![MARK, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let table = |name: Name| KindDecl::new(name.clone(), name, Shape::Table);
    let mark = table(MARK)
        .read_by(ReaderRule::ReadersOfSources)
        .both_stand();
    let call = table(CALL).read_by(ReaderRule::ReadersOfSources);
    let held = KindDecl::new(HELD, TABLE_RECORD, Shape::Record).read_by(ReaderRule::Holders);
    [
        ("schedule", core_schedule::kinds()),
        ("grant", core_grant::kinds()),
        ("notes", pack_kinds()),
        ("tasks", vec![task]),
        ("plan", vec![plan, mark]),
        ("agentdef", vec![table(FORM).both_stand()]),
        ("codemode", vec![call]),
        ("held", vec![held]),
    ]
}

fn machine(name: &str) -> Copy {
    Copy::with_kinds(name, registered(true, packs()))
}

fn owner(at: u64) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: id("owner"),
            class: WriterClass::Human,
        },
        at: Moment(at),
    }
}

// Local commits record the versions observed at the time of writing.
fn commit(c: &mut Copy, at: u64, batch: Batch) {
    let extra = for_local_commit(&c.view(), &c.kinds, &batch, &[], false, &c.stamp(at));
    c.write(at, batch.and(extra));
}

fn redaction(c: &mut Copy, at: u64, source: &RowKey) {
    let kind = c.kinds.get(&KIND_RECORD).unwrap();
    let batch = redact(&c.view(), kind, &owner(at), source, "[redacted]".into()).unwrap();
    commit(c, at, batch);
}

fn record(place: Place, at: u64, text: &str, level: u8, source: Option<&RowKey>) -> NewRecord {
    NewRecord {
        place,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level,
        written_from: source.into_iter().cloned().collect(),
        origin: format!("record/{at}").into_bytes(),
        occurred: None,
    }
}

struct Writes<'a> {
    copy: &'a mut Copy,
    place: Place,
}

impl Writes<'_> {
    fn record(
        &mut self,
        at: u64,
        kind: Name,
        text: &str,
        level: u8,
        source: Option<&RowKey>,
    ) -> RowKey {
        let new = record(self.place, at, text, level, source);
        let decl = self.copy.kinds.get(&kind).unwrap();
        let (rid, batch) = put_record(&self.copy.view(), decl, &owner(at), new).unwrap();
        commit(self.copy, at, batch);
        record_key(rid)
    }

    fn task(&mut self, at: u64, tag: &str, body: &str, source: &RowKey) -> [RowKey; 2] {
        let new = NewEntity {
            origin: format!("task/{tag}").into_bytes(),
            place: self.place,
            label: format!("task {body}"),
            fields: Default::default(),
            level: level::PRIVATE,
            document: Some(format!("brief {body}")),
            source: Source::UserStated,
            written_from: vec![source.clone()],
        };
        let decl = self.copy.kinds.get(&TASK).unwrap();
        let made = put_entity_with_document(&self.copy.view(), &|_| true, decl, &owner(at), new);
        let (entity, batch) = made.unwrap();
        commit(self.copy, at, batch);
        let docs = document_rows(&self.copy.view(), entity);
        let [(key, row)] = docs.as_slice() else {
            panic!("one task brief")
        };
        assert_eq!(row.kind, KIND_DOCUMENT_EDIT);
        assert_eq!(key.table, TABLE_DOCUMENT);
        [entity_key(entity), key.clone()]
    }

    fn table(
        &mut self,
        at: u64,
        kind: Name,
        tag: &str,
        text: &str,
        source: Option<&RowKey>,
    ) -> RowKey {
        let key = RowKey::new(kind.clone(), tag.as_bytes().to_vec());
        let decl = self.copy.kinds.get(&kind).unwrap();
        let draft = Draft::of(key.clone(), kind, self.place, &text.to_owned());
        let view = self.copy.view();
        let from: Vec<_> = source.into_iter().cloned().collect();
        let put = put_table_row(
            &view,
            SideRows(&view),
            &|_| true,
            decl,
            &owner(at),
            draft,
            &from,
        );
        commit(self.copy, at, put.unwrap());
        key
    }
}

struct Sample {
    source: RowKey,
    task: RowKey,
    edit: RowKey,
    plan: RowKey,
    mark: RowKey,
    form: RowKey,
    call: RowKey,
}

fn sample(copy: &mut Copy, place: Place, tag: &str, at: u64) -> Sample {
    let mut w = Writes { copy, place };
    let source = w.record(
        at,
        KIND_RECORD,
        &format!("restricted source {tag}"),
        level::RESTRICTED,
        None,
    );
    let from = Some(&source);
    let plan = w.record(at + 1, PLAN, &format!("plan {tag}"), level::PRIVATE, from);
    let mark = w.table(at + 2, MARK, tag, &format!("applied {tag}"), from);
    let [task, edit] = w.task(at + 3, tag, tag, &source);
    let form = w.table(at + 4, FORM, tag, &format!("form {tag}"), from);
    let call = w.table(at + 5, CALL, tag, &format!("call {tag}"), from);
    let rows = Sample {
        source,
        task,
        edit,
        plan,
        mark,
        form,
        call,
    };
    rows.check(copy);
    rows
}

fn both_places(a: &mut Copy) -> [Sample; 2] {
    [
        sample(a, world("w1"), "world", 10),
        sample(a, log_place(), "log", 30),
    ]
}

fn assert_source(view: &dyn View, key: &RowKey, source: &RowKey) {
    assert!(view.get(key).is_some(), "missing {key:?}");
    assert!(
        lineage_of(view, key).unwrap().sources.contains_key(source),
        "{key:?}"
    );
}

impl Sample {
    fn derived(&self) -> [&RowKey; 6] {
        [
            &self.plan, &self.mark, &self.task, &self.edit, &self.form, &self.call,
        ]
    }

    fn check(&self, c: &Copy) {
        let view = c.view();
        let reached = erase_statement(&view, &self.source);
        for key in self.derived() {
            assert_source(&view, key, &self.source);
            assert!(reached.keys().contains(key), "erase must reach {key:?}");
        }
    }

    fn check_scope(&self, c: &Copy) {
        let view = c.view();
        let reader = |floor| ScopeValue {
            reader: id("member"),
            at: Moment(100),
            sights: vec![Sight {
                place: log_place(),
                window: Window::ALWAYS,
                floor,
            }],
        };
        let limited = reader(level::SENSITIVE);
        let full = reader(level::RESTRICTED);
        for key in self.derived() {
            let row = view.get(key).unwrap();
            let held = lineage_held(&view, key);
            assert!(matches!(&held, Held::Lineage(l) if l.sources.contains_key(&self.source)));
            assert!(!admits(&limited, &row, level::PRIVATE, &held), "{key:?}");
        }
        for (kind, key) in [(MARK, &self.mark), (CALL, &self.call)] {
            let decl = c.kinds.get(&kind).unwrap();
            let row = view.get(key).unwrap();
            assert!(!plain_row_shown_to(&view, decl, key, &row, [&limited]));
            assert!(plain_row_shown_to(&view, decl, key, &row, [&full]));
        }
    }

    fn check_fetch(&self, a: &Copy, v: &Vault, peer: &PeerWants, admitted: bool) {
        let view = a.view();
        for key in self.derived() {
            let offered = row_unit_for_peer(&view, &v.machines, peer, None, key);
            let allowed = row_unit_if_admitted(&view, &v.machines, peer, None, key);
            for result in [offered, allowed] {
                if admitted {
                    let unit = result.unwrap();
                    carried(&[unit], key);
                } else {
                    assert!(result.is_none(), "unexpected row {key:?}");
                }
            }
        }
    }
}

fn row<'a>(units: &'a [Unit], key: &RowKey) -> Option<&'a CarriedRow> {
    units.iter().find_map(|u| match u {
        Unit::Row(r) if &r.key == key => Some(r),
        _ => None,
    })
}

fn carried<'a>(units: &'a [Unit], key: &RowKey) -> &'a CarriedRow {
    let r = row(units, key).unwrap_or_else(|| panic!("missing {key:?}"));
    assert!(
        r.with.iter().any(|(k, _)| *k == lineage_key(key)),
        "missing lineage {key:?}"
    );
    r
}

fn changes(c: &Copy, after: u64) -> BTreeSet<RowKey> {
    c.store
        .feed_since(after)
        .into_iter()
        .map(|e| e.key)
        .collect()
}

fn full(a: &Copy, v: &Vault, b: &Copy) -> Vec<Unit> {
    units_for_peer(&a.view(), &v.machines, &v.full(b.me), None)
}

fn replacement(a: &Copy, v: &Vault, at: u64) -> Copy {
    let mut b = machine("b");
    let state = fresh_state_for(&a.view(), a.me, &v.machines, &v.full(b.me), None).unwrap();
    b.replace_from(a.me,&state,at);
    b
}

#[test]
fn the_full_pass_and_a_rows_lineage() {
    let v = Vault::of(&["a", "b"]);
    let mut a = machine("a");
    let mut b = machine("b");
    let rows = both_places(&mut a);
    let units = full(&a, &v, &b);
    for sample in &rows {
        for key in sample.derived() {
            carried(&units, key);
        }
    }
    b.take_all(&v, a.me, &units);
    for sample in &rows {
        sample.check(&b);
    }
    assert_eq!(holding_digest(&units), holding_digest(&full(&b, &v, &a)));
}

#[test]
fn the_pass_by_changed_keys_and_a_rows_lineage() {
    let v = Vault::of(&["a", "b"]);
    let mut a = machine("a");
    let mut b = machine("b");
    let peer = v.full(b.me);
    b.take_all(&v, a.me, &full(&a, &v, &b));
    let send = |a: &Copy, b: &mut Copy, keys: &BTreeSet<RowKey>| {
        let (units, _) = units_for_rows(&a.view(), &v.machines, &peer, None, keys);
        b.take_all(&v, a.me, &units);
    };
    for (place, tag, start, redact_at) in
        [(world("w1"), "world", 10, 25), (log_place(), "log", 40, 60)]
    {
        let before = a.view().seq();
        let rows = sample(&mut a, place, tag, start);
        let keys = changes(&a, before);
        for k in rows.derived() {
            assert!(keys.contains(k) && keys.contains(&lineage_key(k)));
        }
        send(&a, &mut b, &keys);
        rows.check(&b);
        let before = a.view().seq();
        redaction(&mut a, redact_at, &rows.source);
        let keys = changes(&a, before);
        assert!(keys.contains(&lineage_key(&rows.plan)));
        send(&a, &mut b, &keys);
        for k in rows.derived() {
            assert!(
                lineage_of(&b.view(), k).unwrap().sealed.is_some(),
                "{place:?}: {k:?}"
            );
        }
    }
}

fn competing(copy: &mut Copy, place: Place, at: u64, side: &str) -> (RowKey, [RowKey; 4]) {
    let mut w = Writes { copy, place };
    let source = w.record(
        at,
        KIND_RECORD,
        &format!("source {side}"),
        level::RESTRICTED,
        None,
    );
    let [task, edit] = w.task(at + 1, "shared", side, &source);
    let mark = w.table(
        at + 2,
        MARK,
        "shared",
        &format!("mark {side}"),
        Some(&source),
    );
    let form = w.table(
        at + 3,
        FORM,
        "shared",
        &format!("form {side}"),
        Some(&source),
    );
    (source, [task, edit, mark, form])
}

#[test]
fn the_versions_beside_way_and_a_rows_lineage() {
    let v = Vault::of(&["a", "b", "c"]);
    for place in [world("w1"), log_place()] {
        let [mut a, mut b, mut c] = ["a", "b", "c"].map(machine);
        let (source_a, keys) = competing(&mut a, place, 10, "from-a");
        let (source_b, other) = competing(&mut b, place, 20, "from-b");
        assert_eq!(keys, other);
        assert_ne!(source_a, source_b);
        let offered = full(&a, &v, &b);
        let versions = keys.each_ref().map(|key| {
            let r = carried(&offered, key);
            assert_eq!(r.merge, MergeRule::BothStand);
            VersionId::of_row(&a.view().get(key).unwrap())
        });
        b.take_all(&v, a.me, &offered);
        a.take_all(&v, b.me, &full(&b, &v, &a));
        c.take_all(&v, b.me, &full(&b, &v, &c));
        for copy in [&a, &b, &c] {
            let view = copy.view();
            for (key, version) in keys.iter().zip(versions) {
                assert_source(&view, key, &source_b);
                let beside = read_beside(&view, key);
                assert_eq!(beside.len(), 1);
                let sibling = version_beside_key(key, version);
                assert_eq!(beside[0].0, sibling);
                assert_source(&view, &sibling, &source_a);
                assert!(read_seen(&view, key).unwrap().covers(version));
            }
        }
    }
}

#[test]
fn a_copy_or_restore_of_a_store_and_a_rows_lineage() {
    let mut a = machine("a");
    let kinds = a.declared_kinds();
    let rows = both_places(&mut a);
    let key = FileKey::generate();
    let image = seal_image(&a.view(), ImageForm::Backup, &kinds, &key, None, Moment(50)).unwrap();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &KeyCustody::default(),
        now: Moment(60),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let mut empty = machine("b-empty");
    let landed = land_into_empty(&empty.view(), &image, &key, &facts).unwrap();
    empty
        .handle
        .apply(landed.into_change(&empty.stamp(60)))
        .unwrap();
    let mut live = machine("b-live");
    let note = Draft::of(
        note_key("preexisting"),
        NOTE,
        world("w1"),
        &"live note".to_owned(),
    );
    live.write(5, Batch::new().put(note));
    let restored = restore_over_live(&live.view(), &image, &key, &facts).unwrap();
    live.handle
        .apply(restored.into_change(&live.stamp(61)))
        .unwrap();

    let mut v = Vault::of(&["a", "b"]);
    v.machines.set_home(a.me);
    let replaced = replacement(&a, &v, 70);
    for sample in &rows {
        for copy in [&empty, &live, &replaced] {
            sample.check(copy);
        }
        sample.check_fetch(&a, &v, &v.full(replaced.me), true);
    }
}

#[test]
fn the_moves_import_and_a_rows_lineage() {
    let mut a = machine("a");
    let kinds = a.declared_kinds();
    let owner = Owner::root(&mut a);
    let rows = both_places(&mut a);
    let (archive, signer) = owner.export(&a, &kinds, 50);
    assert!(archive.files().contains_key("kinds/memory.lineage.jsonl"));
    let owners = BTreeSet::from([signer]);
    for (name, keys, at) in [("b-empty", owners, 60), ("b-live", BTreeSet::new(), 70)] {
        let mut b = machine(name);
        let cx = BringIn {
            kinds: &kinds,
            owner_keys: &keys,
            now: Moment(at),
            by: id("owner"),
        };
        let brought = bring_in(&b.view(), &archive, &cx).unwrap();
        assert_eq!(brought.report.own, !keys.is_empty());
        if brought.report.own {
            assert!(
                brought
                    .steps
                    .iter()
                    .any(|(s, _)| *s == BringInStep::PlainLinks)
            );
        }
        let ticket = brought.report.brought_back;
        b.handle.apply(brought.into_change(&b.stamp(at))).unwrap();
        if keys.is_empty() {
            let approve = approve_retained(&b.view(), ticket, &kinds).unwrap();
            b.handle
                .apply(approve.into_change(&b.stamp(at + 1)))
                .unwrap();
        }
        for sample in &rows {
            sample.check(&b);
        }
    }
}

#[test]
fn each_lossy_kind_of_the_house_and_its_lineage() {
    let mut v = Vault::of(&["a", "b"]);
    let mut a = machine("a");
    v.machines.set_home(a.me);
    let log = sample(&mut a, log_place(), "house-log", 10);
    let mut forms = Vec::new();
    for (at, name) in [(32, "w1"), (34, "w2"), (36, "w3")] {
        let mut w = Writes {
            copy: &mut a,
            place: world(name),
        };
        let src = w.record(
            at,
            KIND_RECORD,
            &format!("world source {name}"),
            level::RESTRICTED,
            None,
        );
        let form = w.table(at + 1, FORM, name, &format!("form {name}"), Some(&src));
        forms.push((form, src));
    }
    let mut w = Writes {
        copy: &mut a,
        place: world("w1"),
    };
    let call = w.table(45, CALL, "world-w1", "call at w1", Some(&forms[0].1));
    log.check_scope(&a);

    let mut initial = machine("b");
    let all = full(&a, &v, &initial);
    initial.take_all(&v, a.me, &all);
    let mut updated = machine("b");
    let peer = v.full(updated.me);
    let (units, _) = units_for_rows(&a.view(), &v.machines, &peer, None, &changes(&a, 0));
    updated.take_all(&v, a.me, &units);
    let replaced = replacement(&a, &v, 90);
    for b in [&initial, &updated, &replaced] {
        log.check(b);
        log.check_scope(b);
        for (key, src) in &forms {
            assert_source(&b.view(), key, src);
        }
        assert_source(&b.view(), &call, &forms[0].1);
        assert_eq!(holding_digest(&all), holding_digest(&full(b, &v, &a)));
    }
}

fn peers() -> (Vault, [(&'static str, PeerWants); 5]) {
    let mut v = Vault::of(&[
        "a",
        "narrow",
        "shallow",
        "narrow_shallow",
        "thin",
        "revoked",
    ]);
    let narrow = Carriage::at(&[world("w1")]);
    assert!(!narrow.admits(&log_place()));
    v.carries.insert(mid("narrow"), narrow.clone());
    v.carries.insert(mid("narrow_shallow"), narrow);
    v.carries.insert(mid("revoked"), Carriage::nothing());
    let wants = [
        ("narrow", Level::FullCopy),
        ("shallow", Level::Shallow),
        ("narrow_shallow", Level::Shallow),
        ("thin", Level::Thin),
        ("revoked", Level::FullCopy),
    ]
    .map(|(name, level)| {
        (
            name,
            PeerWants {
                level,
                ..v.full(mid(name))
            },
        )
    });
    (v, wants)
}

fn holding(compared_at: Option<Moment>) -> Holding {
    Holding {
        machine: mid("a"),
        level: core_machine::Residence(6),
        carriage: Carriage::whole_vault(),
        compared_at,
    }
}

#[test]
fn a_narrow_carriage_and_a_shallow_machine_still_get_a_row_at_the_logs_place_and_a_thin_machine_nothing()
 {
    let (v, peers) = peers();
    let mut a = machine("a");
    let log = sample(&mut a, log_place(), "log", 10);
    let w2 = sample(&mut a, world("w2"), "w2", 30);
    a.write(50, record_holding(&a.view(), &holding(Some(Moment(50)))));
    let key = RowKey::by_id(crate::TABLE_HOLDING, a.me.0);
    let changed = changes(&a, 0);
    let view = a.view();
    for (name, wants) in peers {
        let all = units_for_peer(&view, &v.machines, &wants, None);
        let (delta, _) = units_for_rows(&view, &v.machines, &wants, None, &changed);
        let excluded = matches!(name, "thin" | "revoked");
        log.check_fetch(&a, &v, &wants, !excluded);
        if excluded {
            assert!(all.is_empty() && delta.is_empty(), "{name}");
            assert!(row_unit_for_peer(&view, &v.machines, &wants, None, &key).is_none());
            continue;
        }
        for pass in [&all, &delta] {
            assert!(row(pass, &key).is_some(), "{name}");
            assert!(row(pass, &crate::thin_index_key(&log.task)).is_none());
            assert!(row(pass, &w2.source).is_none());
            for k in log.derived() {
                carried(pass, k);
            }
        }
        let mut b = machine(name);
        b.take_all(&v, a.me, &all);
        log.check(&b);
    }
}

#[test]
fn a_mark_at_the_logs_place_reaches_every_machine_its_row_reaches() {
    let (v, peers) = peers();
    let mut a = machine("a");
    let place = log_place();
    let mut w = Writes {
        copy: &mut a,
        place,
    };
    let src = w.record(10, KIND_RECORD, "source to redact", level::PRIVATE, None);
    let child = w.record(
        11,
        KIND_RECORD,
        "derived at log",
        level::PRIVATE,
        Some(&src),
    );
    let held = record(place, 12, "held at log", level::PRIVATE, None);
    let decl = a.kinds.get(&HELD).unwrap();
    let (rid, batch) = put_record(&a.view(), decl, &a.cx(12), held).unwrap();
    let held = record_key(rid);
    a.write(12, batch);

    let mut w = Writes {
        copy: &mut a,
        place,
    };
    let memory = w.record(
        13,
        KIND_RECORD,
        "to delete via memory",
        level::PRIVATE,
        None,
    );
    let replica = note_key("rep-del-at-log");
    let note = Draft::of(
        replica.clone(),
        NOTE,
        place,
        &"to delete via replica".to_owned(),
    );
    a.write(14, Batch::new().put(note));
    let mut w = Writes {
        copy: &mut a,
        place,
    };
    let erased = w.record(15, KIND_RECORD, "to erase at log", level::PRIVATE, None);

    let mut admitted = Vec::new();
    for (name, wants) in &peers {
        if matches!(*name, "thin" | "revoked") {
            continue;
        }
        let units = units_for_peer(&a.view(), &v.machines, wants, None);
        let sent = row(&units, &held).unwrap();
        assert!(sent.with.iter().any(|(k, _)| *k == holders_key(&held)));
        let mut b = machine(name);
        b.take_all(&v, a.me, &units);
        let view = b.view();
        assert_source(&view, &child, &src);
        for key in [&holders_key(&held), &memory, &replica, &erased] {
            assert!(view.get(key).is_some(), "{name}: {key:?}");
        }
        admitted.push((b, wants));
    }

    redaction(&mut a, 20, &src);
    let batch = delete(&a.view(), &owner(21), &memory, DeleteCause::Asked).unwrap();
    commit(&mut a, 21, batch);
    a.write(22, mark_delete(&a.view(), &replica, Moment(22)).unwrap());
    let (_, batch) = erase_begin(&a.view(), &owner(23), &erased).unwrap();
    commit(&mut a, 23, batch);

    let check_erase = |units: &[Unit]| {
        assert!(row(units, &erased).is_none());
        assert!(
            units
                .iter()
                .any(|u| matches!(u, Unit::EraseMark(m) if m.marked().as_ref() == Some(&erased)))
        );
    };
    for (_, wants) in &admitted {
        check_erase(&units_for_peer(&a.view(), &v.machines, wants, None));
    }
    let batch = purge(&a.view(), &owner(24), &erased).unwrap();
    commit(&mut a, 24, batch);
    for (name, wants) in &peers {
        if matches!(*name, "thin" | "revoked") {
            assert!(units_for_peer(&a.view(), &v.machines, wants, None).is_empty());
        }
    }
    for (mut b, wants) in admitted {
        let units = units_for_peer(&a.view(), &v.machines, wants, None);
        check_erase(&units);
        assert_eq!(
            row(&units, &mark_key_of(&src)).unwrap().merge,
            MergeRule::StrongerMark
        );
        for key in [&memory, &replica] {
            assert!(
                units
                    .iter()
                    .any(|u| matches!(u, Unit::DeleteMark(m) if m.marked().as_ref() == Some(key)))
            );
        }
        b.take_all(&v, a.me, &units);
        let view = b.view();
        assert!(lineage_of(&view, &child).unwrap().sealed.is_some());
        for key in [&memory, &replica, &erased] {
            assert!(view.get(key).is_none());
        }
        assert!(matches!(
            mark_of(&view, &memory),
            Some(Mark::Deleted { .. })
        ));
        assert!(matches!(mark_of(&view, &erased), Some(Mark::Erased { .. })));
    }
}

mod row_law_property {
    use super::*;
    use proptest::prelude::*;

    fn shape(
        units: &[Unit],
        key: &RowKey,
    ) -> Option<(&'static str, Option<MergeRule>, BTreeSet<RowKey>)> {
        units.iter().find_map(|unit| match unit {
            Unit::Row(r) if &r.key == key => Some((
                "row",
                Some(r.merge),
                r.with.iter().map(|(k, _)| k.clone()).collect(),
            )),
            Unit::DeleteMark(m) if &m.key == key => Some((
                "delete",
                None,
                m.with.iter().map(|(k, _)| k.clone()).collect(),
            )),
            Unit::EraseMark(m) if &m.key == key => Some(("erase", None, BTreeSet::new())),
            _ => None,
        })
    }

    fn draft(batch: &Batch, table: Name) -> Draft {
        batch
            .wants
            .iter()
            .find_map(|want| match want {
                Want::Put(row) if row.key.table == table => Some(row.clone()),
                _ => None,
            })
            .unwrap()
    }

    #[derive(Clone, Copy, Debug)]
    enum Kind {
        Record,
        Form,
        Confirmation,
        Holding,
        Unknown,
    }

    #[derive(Clone, Copy, Debug)]
    enum Action {
        Keep,
        Redact,
        Delete,
        Erase,
    }

    fn prepare(kind: Kind, place: Place, derived: bool, action: Action) -> (Copy, Vec<RowKey>) {
        let mut c = machine("a");
        let mut w = Writes {
            copy: &mut c,
            place,
        };
        let source = derived.then(|| w.record(5, KIND_RECORD, "src", level::RESTRICTED, None));
        let key = match kind {
            Kind::Record => w.record(10, KIND_RECORD, "rec", level::PRIVATE, source.as_ref()),
            Kind::Form => w.table(10, FORM, "prop/form", "form", source.as_ref()),
            Kind::Confirmation | Kind::Holding | Kind::Unknown => {
                let mut row = match kind {
                    Kind::Confirmation => {
                        let confirm = confirm_here(&c.view(), &note_key("asked"), c.me, Moment(10));
                        draft(&confirm, crate::TABLE_ERASE_CONFIRMATION)
                    }
                    Kind::Holding => draft(
                        &record_holding(&c.view(), &holding(None)),
                        crate::TABLE_HOLDING,
                    ),
                    _ => {
                        let kind = Name::new("unknown.kind");
                        Draft::of(
                            RowKey::new(kind.clone(), b"prop/unk".to_vec()),
                            kind,
                            place,
                            &"raw".to_owned(),
                        )
                    }
                };
                row.place = place;
                let key = row.key.clone();
                c.write(10, Batch::new().put(row));
                key
            }
        };
        let mark = match (kind, action) {
            (Kind::Record, Action::Redact) => {
                redaction(&mut c, 20, &key);
                Some(mark_key_of(&key))
            }
            (Kind::Form, Action::Delete) => {
                let batch = mark_delete(&c.view(), &key, Moment(20)).unwrap();
                let marker = draft(&batch, crate::TABLE_DELETE_MARK).key;
                c.write(20, batch);
                Some(marker)
            }
            (Kind::Record, Action::Delete) => {
                let batch = delete(&c.view(), &owner(20), &key, DeleteCause::Asked).unwrap();
                commit(&mut c, 20, batch);
                Some(mark_key_of(&key))
            }
            (Kind::Record | Kind::Form, Action::Erase) => {
                let (_, batch) = erase_begin(&c.view(), &owner(20), &key).unwrap();
                commit(&mut c, 20, batch);
                Some(mark_key_of(&key))
            }
            _ => None,
        };
        let mut keys = vec![key];
        keys.extend(mark);
        (c, keys)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn place_decides_who_carries_and_kind_decides_what_leaves(
            kind in prop::sample::select(vec![
                Kind::Record, Kind::Form, Kind::Confirmation, Kind::Holding, Kind::Unknown
            ]),
            derived in any::<bool>(),
            action in prop::sample::select(vec![Action::Keep, Action::Redact, Action::Delete, Action::Erase]),
            level in prop::sample::select(vec![
                Level::Thin, Level::Shallow, Level::FollowWorlds,
                Level::RecentMonths, Level::Predicted, Level::FullCopy,
            ]),
            carriage in prop::sample::select(vec![
                Carriage::nothing(), Carriage::at(&[world("w1")]), Carriage::whole_vault(),
            ]),
        ) {
            let v = Vault::of(&["a", "b"]);
            let peer = v.full(mid("b"));
            let (log, here) = prepare(kind, log_place(), derived, action);
            let (ordinary, there) = prepare(kind, world("w1"), derived, action);
            let at_log = units_for_peer(&log.view(), &v.machines, &peer, None);
            let at_world = units_for_peer(&ordinary.view(), &v.machines, &peer, None);
            let denied = level == Level::Thin || carriage == Carriage::nothing();
            let wants = PeerWants {
                level,
                carriage,
                ..peer
            };
            let sent = units_for_peer(&log.view(), &v.machines, &wants, None);
            if denied {
                prop_assert!(sent.is_empty());
            }
            prop_assert_eq!(here.len(), there.len());
            for (key, other) in here.iter().zip(&there) {
                let expected = shape(&at_log, key);
                prop_assert_eq!(shape(&at_world, other), expected.clone());
                if !denied {
                    prop_assert_eq!(shape(&sent, key), expected);
                }
            }
        }
    }
}
