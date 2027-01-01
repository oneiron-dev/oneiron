//! Tests of the copies part, named after the invariants and the moves they show.

use super::rows::{TABLE_LEGAL_COPY, TABLE_RETAINED, retained_rows};
use super::*;

mod backup_policy;
use core_base::fingerprint::{Id, Purpose};
use core_machine::{MachineClass, MachineId, MachinePart, MachineRecord, MachineStanding, Residence};
use core_rows::memory::{Writer, WriterClass};
use core_memory::shapes::{EdgeBody, KIND_EDGE, edge_key};
use core_rows::memory::{EntityBody, EntityId, entity_draft};
use core_memory::KIND_CONTACT;
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_secret::{FileKey, KeyHandle, Keystore, PublicKey};
use core_rows::store::{Batch, Change, Draft, FromOwnArchive, KindDecl, OverLive, RowKey, Shape, Stamp, View, Want};
use core_store::{Store, WriteHandle};
use core_vault::{ActBody, Ancestry, SignedAct, VaultId};
use std::collections::{BTreeMap, BTreeSet};

mod act_layout;
mod handover_orders;
mod personal_export;
mod readers;

const P: Purpose = Purpose::new("test.replica_copies");
const NOTE: Name = Name::new("test.note");
const MONEY: Name = Name::new("test.money");
const RULE: Name = Name::new("test.rule");
const LIVE_RULE: Name = Name::new("test.live_rule");
const INSTALL_CHOICE: Name = Name::new("test.install_choice");
/// A kind of a pack that was removed from the exporting machine; its declaration is kept there.
const OLD: Name = Name::new("old.pack_row");
/// A kind no machine declares.
const GONE: Name = Name::new("gone.pack_row");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn place() -> Place {
    Place::whole_world(id("world"))
}
fn stamp() -> Stamp {
    Stamp { who: id("owner"), when: Moment(1), basis: id("act"), machine: id("machine") }
}
/// Lands a batch under the stamp a machine gives it.
pub(super) fn land(wh: &mut WriteHandle, b: Batch, stamp: &Stamp) {
    wh.apply(Change::from_batch(b, stamp)).expect("the batch lands");
}
fn apply(wh: &mut WriteHandle, b: Batch) {
    land(wh, b, &stamp());
}
fn new_store(name: &str) -> (Store, WriteHandle) {
    let (s, mut wh) = Store::open_in_memory();
    apply(&mut wh, Batch::new().put(core_rows::store::storage_id_draft(id(name), place())));
    (s, wh)
}
fn row<T: serde::Serialize>(kind: Name, key: &str, body: &T) -> Draft {
    Draft::of(RowKey::new(kind.clone(), key.as_bytes().to_vec()), kind, place(), body)
}
fn put(wh: &mut WriteHandle, d: Draft) {
    apply(wh, Batch::new().put(d));
}

fn kinds_here() -> Vec<KindDecl> {
    let mut k = Vec::new();
    k.extend(core_rows::store::kinds());
    k.extend(core_vault::kinds());
    k.extend(core_memory::kinds());
    k.extend(core_schedule::kinds());
    k.extend(core_grant::kinds());
    k.extend(super::kinds());
    k.push(KindDecl::new(NOTE, NOTE, Shape::Table));
    let mut money = KindDecl::new(MONEY, MONEY, Shape::Table);
    money.from_own_archive = FromOwnArchive::RetainedNotLive;
    k.push(money);
    let mut rule = KindDecl::new(RULE, RULE, Shape::Table);
    rule.over_live = OverLive::Refuse;
    k.push(rule);
    let mut live = KindDecl::new(LIVE_RULE, LIVE_RULE, Shape::Table);
    live.over_live = OverLive::Live;
    k.push(live);
    k.push(KindDecl::new(INSTALL_CHOICE, INSTALL_CHOICE, Shape::Table).stays_on_one_machine("a choice about this machine"));
    let mut custody = KindDecl::new(core_secret::custody::KIND_CUSTODY_RECORD, core_secret::custody::TABLE_CUSTODY, Shape::Table)
        .stays_on_one_machine("custody rows stay out of replication");
    custody.over_live = OverLive::Content;
    k.push(custody);
    k
}

fn kinds_there() -> Vec<KindDecl> {
    let mut k = kinds_here();
    k.push(KindDecl::new(OLD, OLD, Shape::Table));
    k
}

struct NoteForm;
impl OpenForms for NoteForm {
    fn open_form(&self, kind: &Name, body: &[u8]) -> Option<String> {
        if kind != &NOTE {
            return None;
        }
        let text: String = postcard::from_bytes(body).ok()?;
        serde_json::to_string(&text).ok()
    }
}

fn writer() -> Writer {
    Writer { id: id("owner"), class: WriterClass::Human }
}

/// A source vault with a log, rows of known kinds, a removed pack's kind, an unknown kind, two
/// entities and two edges (one of them to an entity that is not there) and one due row.
struct Source {
    store: Store,
    wh: WriteHandle,
    ks: Keystore,
    owner: KeyHandle,
    vault: VaultId,
}

fn source() -> Source {
    let (store, mut wh) = new_store("source");
    let mut ks = Keystore::in_memory();
    let owner = ks.generate();
    let chain = core_vault::start::start_a(&ks, &owner, [7; 32], Moment(1)).expect("start A");
    let vault = chain.vault();
    apply(&mut wh, chain.rooting_batch(&store.snapshot()).expect("the rooting batch"));
    put(&mut wh, row(NOTE, "a", &"first note".to_string()));
    put(&mut wh, row(NOTE, "b", &"second note".to_string()));
    put(&mut wh, row(MONEY, "bill", &42u64));
    put(&mut wh, row(OLD, "x", &vec![1u8, 2, 3]));
    put(&mut wh, row(GONE, "y", &vec![9u8; 5]));
    let (ea, eb) = (EntityId::of(&[b"ann"]), EntityId::of(&[b"bob"]));
    put(&mut wh, entity_draft(ea, place(), &EntityBody::new(KIND_CONTACT, "Ann")));
    put(&mut wh, entity_draft(eb, place(), &EntityBody::new(KIND_CONTACT, "Bob")));
    let edge = |to: EntityId| EdgeBody { from: ea, to, relation: Name::new("test.knows"), weight: 1.0, level: 0, writer: writer() };
    put(&mut wh, Draft::of(edge_key(ea, eb, &Name::new("test.knows")), KIND_EDGE, place(), &edge(eb)));
    let nobody = EntityId::of(&[b"nobody"]);
    put(&mut wh, Draft::of(edge_key(ea, nobody, &Name::new("test.knows")), KIND_EDGE, place(), &edge(nobody)));
    let job = core_decls::schedule::JobDecl::new(Name::new("test.job"), core_decls::schedule::When::Every { period_ms: 1_000 });
    let arming = core_schedule::Arming { now: Moment(0), place: place(), this_copy: id("source"), armed_by: None };
    let armed = core_schedule::arm(&store.snapshot(), &job, None, None, &BTreeMap::new(), &arming).expect("arm");
    apply(&mut wh, armed);
    Source { store, wh, ks, owner, vault }
}

fn take(s: &Source, fullness: Fullness, attached: &[Attached]) -> VaultArchive {
    let kinds = kinds_there();
    let out = TakeOut {
        kinds: &kinds,
        open_forms: &NoteForm,
        secrets: &[CarriedSecret::new(id("api-key"), "the mail key", b"not-a-real-value".to_vec())],
        secrets_not_opened: &[],
        attached,
        fullness,
        at: Moment(5),
        by: id("owner"),
    };
    take_out(&s.store.snapshot(), &out, &s.ks, &s.owner).expect("the owner's export is never held back").0
}

fn owner_keys(s: &Source) -> BTreeSet<PublicKey> {
    [s.ks.public(&s.owner).expect("the owner's key")].into_iter().collect()
}

fn same(a: &core_rows::store::Row, b: &core_rows::store::Row) -> bool {
    a.kind == b.kind && a.place == b.place && a.body == b.body
}

#[test]
fn the_tables_have_no_faults_and_the_names_are_declared_once() {
    assert!(COPY_BACK_LIFE.faults(INVARIANTS).is_empty());
    assert!(ARCHIVE_OUT_LIFE.faults(INVARIANTS).is_empty());
    assert!(HOME_LIFE.faults(INVARIANTS).is_empty());
    let w = words();
    assert_eq!(w.iter().collect::<BTreeSet<_>>().len(), w.len());
    assert!(w.iter().all(|n| n.as_str().starts_with("replica.")));
    let k = kinds();
    assert!(k.iter().all(|d| d.name.as_str().starts_with("replica.") && d.table.as_str().starts_with("replica.")));
    let mut purposes: Vec<(&str, Purpose)> = purposes().into_iter().map(|p| ("replica", p)).collect();
    purposes.push(("replica", core_vault::checkpoint::PURPOSE_CHECKPOINT_IMAGE));
    assert!(core_base::fingerprint::check_purposes_distinct(&purposes).is_ok());
}

#[test]
fn an_archive_taken_out_and_brought_into_an_empty_store_gives_the_same_rows() {
    let s = source();
    let archive = take(&s, Fullness::ProvedFull, &[]);
    assert!(archive.files().contains_key("kinds/gone.pack_row.jsonl"), "a kind no machine declares goes out");
    let note_file = String::from_utf8(archive.files()["kinds/test.note.jsonl"].clone()).expect("open text");
    assert!(note_file.contains("\"first note\""), "a body this machine reads is in its open form");
    let gone_file = String::from_utf8(archive.files()["kinds/gone.pack_row.jsonl"].clone()).expect("open text");
    assert!(gone_file.contains(NOTE_BODY_NOT_READ));

    let (target, mut twh) = new_store("target");
    let kinds = kinds_here();
    let keys = owner_keys(&s);
    let cx = BringIn { kinds: &kinds, owner_keys: &keys, now: Moment(10_000), by: id("owner") };
    let brought = bring_in(&target.snapshot(), &archive, &cx).expect("the owner's own archive comes in");
    assert!(brought.report.own);
    assert_eq!(brought.secrets.len(), 1, "his secrets come back as a value for Secret's put");
    let order: Vec<BringInStep> = brought.steps.iter().map(|(s, _)| *s).collect();
    assert_eq!(
        order,
        [
            BringInStep::AuthorityLogAndStandingGrants,
            BringInStep::Rows,
            BringInStep::PlainLinks,
            BringInStep::LinksWithBothEnds,
            BringInStep::IndexMarkers,
            BringInStep::Schedules,
            BringInStep::Record,
        ]
    );
    apply(&mut twh, brought.batch());

    let after = target.snapshot();
    let there: BTreeMap<RowKey, core_rows::store::Row> = after.every_row().into_iter().collect();
    let nobody_edge = edge_key(EntityId::of(&[b"ann"]), EntityId::of(&[b"nobody"]), &Name::new("test.knows"));
    let mut compared = 0;
    for (key, r) in s.store.snapshot().every_row() {
        let t = key.table.as_str();
        if t == "store.copy" || t.starts_with("schedule.") || t.starts_with("memory.index") {
            continue;
        }
        if r.kind == MONEY || key == nobody_edge {
            assert!(!there.contains_key(&key), "{t}: retained, not live");
            continue;
        }
        let back = there.get(&key).unwrap_or_else(|| panic!("{t} came back"));
        assert!(same(&r, back), "{t} came back the same");
        compared += 1;
    }
    assert!(compared >= 10, "the log, the notes, the removed pack's row, the unknown kind's row, the entities and an edge");
    assert!(there.contains_key(&RowKey::new(GONE, b"y".to_vec())), "a kind unknown to both machines came back untouched");
    assert!(there.contains_key(&RowKey::new(OLD, b"x".to_vec())), "a removed pack's kind came back by its carried declaration");
    let retained = retained_rows(&after, brought.report.brought_back);
    assert_eq!(retained.len(), 2, "the money row and the edge without both ends");
    let due: Vec<_> = after.scan(&core_schedule::TABLE_DUE, b"");
    assert_eq!(due.len(), 1);
    let due_row = core_schedule::DueRow::from_row(&due[0].1).expect("a due row");
    assert!(due_row.due_at() > Moment(10_000), "the schedule counts on from now");
    assert!(!after.markers(&WORK_INDEX_OWED).is_empty(), "the indexes are owed for what came back");
    assert!(!copy_state(&after).joined, "restored, not joined");
}

#[test]
fn a_changed_byte_in_any_file_lands_nothing() {
    let s = source();
    let archive = take(&s, Fullness::ProvedFull, &[Attached { hash: core_rows::store::BlobHash::of(b"file"), bytes: Some(b"file".to_vec()), rows: Vec::new() }]);
    let (target, _) = new_store("target");
    let kinds = kinds_here();
    let keys = owner_keys(&s);
    let cx = BringIn { kinds: &kinds, owner_keys: &keys, now: Moment(10_000), by: id("owner") };
    assert!(bring_in(&target.snapshot(), &archive, &cx).is_ok());
    for name in archive.files().keys() {
        let mut files = archive.files().clone();
        let bytes = files.get_mut(name).expect("the file");
        let at = bytes.len() / 2;
        bytes[at] ^= 0x01;
        let changed = VaultArchive::from_files(files);
        assert!(bring_in(&target.snapshot(), &changed, &cx).is_err(), "a changed byte in {name} lands nothing");
        let mut files = archive.files().clone();
        files.remove(name);
        assert!(bring_in(&target.snapshot(), &VaultArchive::from_files(files), &cx).is_err(), "{name} missing lands nothing");
    }
    let mut files = archive.files().clone();
    files.insert("kinds/extra.jsonl".to_string(), b"{}\n".to_vec());
    assert_eq!(
        bring_in(&target.snapshot(), &VaultArchive::from_files(files), &cx).unwrap_err().word,
        words::ARCHIVE_UNREADABLE
    );
}

#[test]
fn an_archive_from_someone_else_is_retained_until_the_owner_approves() {
    let s = source();
    let archive = take(&s, Fullness::ProvedFull, &[]);
    let kinds = kinds_here();
    let nobody = BTreeSet::new();
    let cx = BringIn { kinds: &kinds, owner_keys: &nobody, now: Moment(10_000), by: id("owner") };
    let note_a = RowKey::new(NOTE, b"a".to_vec());

    let (target, mut twh) = new_store("target");
    put(&mut twh, row(NOTE, "live", &"a live note".to_string()));
    let brought = bring_in(&target.snapshot(), &archive, &cx).expect("someone else's archive is retained");
    assert!(!brought.report.own);
    apply(&mut twh, brought.batch());
    let id = brought.report.brought_back;
    assert!(target.snapshot().get(&note_a).is_none(), "nothing is in force");
    assert!(copy_state(&target.snapshot()).joined, "the live vault is not a restored copy");
    assert!(!retained_rows(&target.snapshot(), id).is_empty());
    apply(&mut twh, approve_retained(&target.snapshot(), id, &kinds).expect("approve").batch);
    let after = target.snapshot();
    assert!(after.get(&note_a).is_some(), "approved: in force");
    assert!(after.scan(&core_vault::log::TABLE_ACT, b"").is_empty(), "another vault's acts never come into force as rows");
    assert!(retained_rows(&after, id).is_empty());
    assert_eq!(approve_retained(&after, id, &kinds).unwrap_err().word, words::NOTHING_RETAINED);

    let (other, mut owh) = new_store("other");
    put(&mut owh, row(NOTE, "live", &"a live note".to_string()));
    let brought = bring_in(&other.snapshot(), &archive, &cx).expect("retained");
    apply(&mut owh, brought.batch());
    apply(&mut owh, drop_retained(&other.snapshot(), brought.report.brought_back).expect("drop"));
    assert!(other.snapshot().scan(&TABLE_RETAINED, b"").is_empty(), "dropped: gone");
    assert!(other.snapshot().get(&note_a).is_none());
}

fn image_of(store: &Store, key: &FileKey) -> SavedImage {
    seal_image(&store.snapshot(), ImageForm::Backup, &kinds_here(), key, None, Moment(3)).expect("an image")
}

fn commit_image(store: &Store, wh: &mut WriteHandle, restored: &Restored) {
    let existing = store
        .blobs_in_use()
        .into_iter()
        .map(|(hash, _)| hash)
        .collect();
    for (hash, bytes) in &restored.blobs {
        assert_eq!(wh.stage_blob(bytes).unwrap(), *hash);
    }
    wh.apply(restored.into_change_with_blobs(&stamp(), &existing))
        .unwrap();
}

#[test]
fn image_with_blobs_roundtrip_and_zero_blob_format_parity() {
    use core_rows::readers::Readers;
    use core_rows::store::BlobHash;
    use core_vault::checkpoint::PURPOSE_CHECKPOINT_IMAGE;

    let (store, mut wh) = new_store("source");
    let key = FileKey::generate();
    let kinds = kinds_here();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &KeyCustody::default(),
        now: Moment(9),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let seal = |blobs: &[(BlobHash, Vec<u8>)], bindings: &[(RowKey, BlobHash)]| {
        seal_image_with_blobs(
            &store.snapshot(),
            ImageForm::Backup,
            &kinds,
            blobs,
            bindings,
            &key,
            None,
            Moment(3),
        )
    };
    let note = row(NOTE, "a", &"words");
    let a = note.key.clone();
    put(&mut wh, note);
    // FileKey seals with fresh randomness: compare the exact plaintext on both legacy paths.
    for readers in [false, true] {
        if readers {
            put(
                &mut wh,
                row(NOTE, "b", &"held").with_readers(Some(Readers::named([id("ann")]))),
            );
        }
        let old = key.open(0, &image_of(&store, &key).sealed).unwrap();
        assert_eq!(
            old[0],
            if readers {
                image::IMAGE_FORMAT_NAMES_READERS
            } else {
                33
            }
        );
        assert_eq!(key.open(0, &seal(&[], &[]).unwrap().sealed).unwrap(), old);
    }
    let bound = BlobHash::of(b"bound");
    let free = BlobHash::of(b"free");
    let files = [(bound, b"bound".to_vec()), (free, b"free".to_vec())];
    let bindings = [(a.clone(), bound)];
    let image = seal(&files, &bindings).unwrap();
    let plain = key.open(0, &image.sealed).unwrap();
    assert_eq!(plain[0], IMAGE_FORMAT_WITH_BLOBS);
    let local = core_rows::store::storage_id_draft(id("source"), place()).key;
    let same = seal(
        &[files[1].clone(), files[0].clone(), files[1].clone()],
        &[(local, free), bindings[0].clone(), bindings[0].clone()],
    )
    .unwrap();
    assert_eq!(key.open(0, &same.sealed).unwrap(), plain);

    for live in [false, true] {
        let (target, mut writer) = new_store("target");
        let view = target.snapshot();
        let restored = if live {
            put(&mut writer, row(NOTE, "a", &"lost"));
            restore_over_live(&target.snapshot(), &image, &key, &facts)
        } else {
            land_into_empty(&view, &image, &key, &facts)
        }
        .unwrap();
        commit_image(&target, &mut writer, &restored);
        assert_eq!(
            target.snapshot().scan(&NOTE, b""),
            store.snapshot().scan(&NOTE, b"")
        );
        assert_eq!(target.blobs_of_row(&a), vec![bound]);
        for (hash, bytes) in &files {
            assert_eq!(target.blob(hash).unwrap().as_ref(), Some(bytes));
            assert_eq!(target.blob_uses(hash), 1);
        }
    }

    let wrong = [(bound, b"wrong".to_vec())];
    assert_eq!(
        seal(&wrong, &bindings).unwrap_err().word,
        words::IMAGE_UNREADABLE
    );
    assert_eq!(
        seal(&files[1..], &bindings).unwrap_err().word,
        words::IMAGE_UNREADABLE
    );

    // Seal malformed payloads under the right key and fingerprint, so it is the decoder
    // that must refuse, not just the envelope or the content check.
    type Header = (Id, u64, Vec<(RowKey, crate::unit::RowWithReaders)>);
    let (header, _) = postcard::take_from_bytes::<Header>(&plain[1..]).unwrap();
    let unreadable = |blobs: &[(BlobHash, Vec<u8>)], attached: &[(RowKey, BlobHash)]| {
        let plain = postcard::to_extend(&(&header, blobs, attached), vec![IMAGE_FORMAT_WITH_BLOBS])
            .unwrap();
        let mut bad = image.clone();
        bad.sealed = key.seal(0, &plain);
        bad.content = Id::of(PURPOSE_CHECKPOINT_IMAGE, &[&bad.sealed]);
        let err = restore_over_live(&store.snapshot(), &bad, &key, &facts).unwrap_err();
        assert_eq!(err.word, words::IMAGE_UNREADABLE);
    };
    unreadable(&wrong, &bindings);
    unreadable(&files[1..], &bindings);
    unreadable(&[files[0].clone(), files[0].clone()], &bindings);
    unreadable(&[], &[]);
}

#[test]
fn image_with_blobs_respects_erase_and_delete_marks() {
    use core_memory::{Mark, entity_key, mark_key_of};
    use core_rows::store::BlobHash;

    let (source, mut wh) = new_store("source");
    let deleted = row(NOTE, "deleted", &"deleted");
    let gone = deleted.key.clone();
    put(&mut wh, deleted);
    put(
        &mut wh,
        Draft::of(
            mark_key_of(&gone),
            core_memory::shapes::KIND_DELETE_MARK,
            place(),
            &Mark::Deleted {
                at: Moment(2),
                by_retention: false,
                parts: Vec::new(),
                kind: Some(NOTE),
            },
        ),
    );
    let ann = EntityId::of(&[b"ann"]);
    let entity = entity_draft(ann, place(), &EntityBody::new(KIND_CONTACT, "Ann"));
    put(&mut wh, entity.clone());
    let kept = row(NOTE, "kept", &"survives");
    let here = kept.key.clone();
    put(&mut wh, kept);
    let files = [b"deleted".as_slice(), b"erased", b"kept", b"unbound"]
        .map(|b| (BlobHash::of(b), b.to_vec()));
    let bindings = [
        (gone.clone(), files[0].0),
        (entity_key(ann), files[1].0),
        (here.clone(), files[2].0),
        (gone.clone(), files[2].0),
    ];
    let key = FileKey::generate();
    let mut facts = RestoreFacts {
        kinds: &kinds_here(),
        custody: &KeyCustody::default(),
        now: Moment(9),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let image = seal_image_with_blobs(
        &source.snapshot(),
        ImageForm::Backup,
        facts.kinds,
        &files,
        &bindings,
        &key,
        None,
        Moment(3),
    )
    .unwrap();
    let (empty, mut writer) = new_store("empty");
    let restored = land_into_empty(&empty.snapshot(), &image, &key, &facts).unwrap();
    commit_image(&empty, &mut writer, &restored);
    assert!(empty.snapshot().get(&gone).is_none());
    assert_eq!(empty.blob(&files[0].0).unwrap(), None);
    assert_eq!(empty.blobs_of_row(&here), vec![files[2].0]);

    let (live, mut writer) = new_store("live");
    put(&mut writer, entity);
    let cx = core_rows::memory::WriteContext {
        writer: self::writer(),
        at: Moment(4),
    };
    let (_, erase) = core_memory::erase_taken(&live.snapshot(), &cx, &entity_key(ann)).unwrap();
    apply(&mut writer, erase);
    for now in [Moment(9), Moment(10)] {
        facts.now = now;
        let restored = restore_over_live(&live.snapshot(), &image, &key, &facts).unwrap();
        commit_image(&live, &mut writer, &restored);
        assert!(live.snapshot().get(&entity_key(ann)).is_none());
        assert_eq!(live.blob(&files[1].0).unwrap(), None);
        assert_eq!(live.blobs_of_row(&here), vec![files[2].0]);
        assert_eq!(live.blob_uses(&files[3].0), 1);
    }
}

/// The join with Schedule: a restore hands the zone rules this machine knows to Schedule's rebase.
/// A stored wall time whose zone is not among them refuses the whole restore with Schedule's word,
/// and nothing is written; with its zone the same restore lands.
#[test]
fn a_restore_hands_the_known_zones_to_schedules_rebase_and_an_unknown_zone_refuses_the_whole() {
    const SUNDAY_0900_JST: u64 = 1_794_700_800_000;
    let (store, mut wh) = new_store("live");
    let zones = core_schedule::KnownZones(BTreeMap::from([("Asia/Tokyo".to_owned(), core_schedule::ZoneOffsets::fixed(9 * 3_600))]));
    let job = core_schedule::JobDecl::new(Name::new("core.morning"), core_schedule::When::PerArming);
    let arming = core_schedule::Arming { now: Moment(SUNDAY_0900_JST), place: place(), this_copy: id("live"), armed_by: None };
    let morning = core_schedule::Trigger::Civil { hour: 9, minute: 0, zone: "Asia/Tokyo".to_owned(), days: Vec::new() };
    let armed = core_schedule::arm_with_zones(&store.snapshot(), &job, None, Some(morning), &core_schedule::InForce::new(), &arming, &zones);
    apply(&mut wh, armed.expect("armed with its zone"));
    put(&mut wh, row(NOTE, "a", &"before".to_string()));
    let key = FileKey::generate();
    let image = image_of(&store, &key);
    let custody = KeyCustody::default();
    let later = Moment(SUNDAY_0900_JST + 3 * core_decls::schedule::DAY_MS + 5_000);
    let unknown = RestoreFacts { kinds: &kinds_here(), custody: &custody, now: later, by: id("owner"), zones: &core_schedule::NO_ZONE };
    let seq = store.snapshot().seq();
    assert_eq!(restore_over_live(&store.snapshot(), &image, &key, &unknown).unwrap_err().word, core_schedule::words::ZONE_NOT_KNOWN);
    assert_eq!(store.snapshot().seq(), seq, "nothing was written");
    let known = RestoreFacts { zones: &zones, ..unknown };
    let restored = restore_over_live(&store.snapshot(), &image, &key, &known).expect("with its zone the restore lands");
    let here = core_schedule::ThisCopy { id: id("live"), joined: true };
    assert_eq!(core_schedule::due(&store.snapshot(), later, &here).len(), 1, "before the restore the morning job is overdue");
    apply(&mut wh, restored.batch());
    let thursday_0900 = Moment(SUNDAY_0900_JST + 4 * core_decls::schedule::DAY_MS);
    assert!(core_schedule::due(&store.snapshot(), later, &here).is_empty(), "rebased past the restore's moment");
    assert_eq!(core_schedule::due(&store.snapshot(), thursday_0900, &here).len(), 1, "due again at the next 09:00 in its zone");
}

#[test]
fn a_restore_over_a_live_vault_takes_content_keeps_live_and_never_brings_back_an_erased_row() {
    let (store, mut wh) = new_store("live");
    put(&mut wh, row(NOTE, "a", &"from the image".to_string()));
    put(&mut wh, row(LIVE_RULE, "l", &1u32));
    let ann = EntityId::of(&[b"ann"]);
    put(&mut wh, entity_draft(ann, place(), &EntityBody::new(KIND_CONTACT, "Ann")));
    let key = FileKey::generate();
    let image = image_of(&store, &key);
    put(&mut wh, row(NOTE, "a", &"changed live".to_string()));
    put(&mut wh, row(LIVE_RULE, "l", &2u32));
    let cx = core_rows::memory::WriteContext { writer: writer(), at: Moment(4) };
    let (_, erase) = core_memory::erase_begin(&store.snapshot(), &cx, &core_memory::shapes::entity_key(ann)).expect("erase begins");
    apply(&mut wh, erase);
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds_here(), custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let restored = restore_over_live(&store.snapshot(), &image, &key, &facts).expect("restore");
    apply(&mut wh, restored.batch());
    let after = store.snapshot();
    assert_eq!(after.get(&RowKey::new(NOTE, b"a".to_vec())).and_then(|r| r.read::<String>()).as_deref(), Some("from the image"));
    assert_eq!(after.get(&RowKey::new(LIVE_RULE, b"l".to_vec())).and_then(|r| r.read::<u32>()), Some(2), "the live row stands");
    assert_eq!(restored.report.erased_since.get(&KIND_CONTACT), Some(&1), "an erased row never comes back");
    let changed = {
        let mut i = image.clone();
        i.sealed[0] ^= 1;
        i
    };
    assert_eq!(restore_over_live(&after, &changed, &key, &facts).unwrap_err().word, words::IMAGE_UNREADABLE);
    assert_eq!(restore_over_live(&after, &image, &FileKey::generate(), &facts).unwrap_err().word, words::IMAGE_UNREADABLE);
}

/// Piece 6 of the held row's mend: a restore over live puts back no holders list that names a person whose erase
/// stands here. The image holds two held pages' lists naming two people; one of them is erased after the image, and
/// the erase takes them off both live lists (as the Gate's erase does, `core_memory::holders_without`). After the
/// restore neither list names the erased person.
#[test]
fn a_restore_over_live_puts_back_no_holders_list_naming_a_person_erased_here() {
    use core_rows::memory::{Holder, Holders, KIND_HOLDERS};
    let (store, mut wh) = new_store("live");
    let (ann, bo) = (EntityId::of(&[b"person-one"]), EntityId::of(&[b"person-two"]));
    put(&mut wh, entity_draft(ann, place(), &EntityBody::new(KIND_CONTACT, "person one")));
    let (page, other) = (core_memory::shapes::entity_key(EntityId::of(&[b"a-page"])), core_memory::shapes::entity_key(EntityId::of(&[b"another-page"])));
    let both = Holders { named: vec![Holder::Person(ann.0), Holder::Person(bo.0)] };
    for row in [&page, &other] {
        put(&mut wh, core_memory::stored::draft(core_memory::holders_key(row), KIND_HOLDERS, place(), &both));
    }
    let key = FileKey::generate();
    let image = image_of(&store, &key);
    let cx = core_rows::memory::WriteContext { writer: writer(), at: Moment(4) };
    let (_, erase) = core_memory::erase_begin(&store.snapshot(), &cx, &core_memory::shapes::entity_key(ann)).expect("erase begins");
    apply(&mut wh, erase);
    assert!(crate::receive::erased_here(&store.snapshot(), &Holder::Person(ann.0)), "the person's erase stands here");
    apply(&mut wh, core_memory::holders_without(&store.snapshot(), ann.0));
    let bo_alone = Holders { named: vec![Holder::Person(bo.0)] };
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds_here(), custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let restored = restore_over_live(&store.snapshot(), &image, &key, &facts).expect("restore");
    apply(&mut wh, restored.batch());
    let list = |row: &RowKey| core_memory::Body::body::<Holders>(&store.snapshot().get(&core_memory::holders_key(row)).expect("a list"));
    assert_eq!((list(&page), list(&other)), (Some(bo_alone.clone()), Some(bo_alone)), "no restored list names the erased person");
}

#[test]
fn a_restore_fails_closed_when_the_custody_of_a_key_is_missing() {
    let (store, mut wh) = new_store("live");
    let mut ks = Keystore::in_memory();
    let ask = core_secret::custody::PutAsk {
        place: place(),
        bindings: Vec::new(),
        placement: core_secret::broker::Placement::BearerHeader,
        paid: false,
        by: core_secret::custody::PutBy::Owner(id("owner")),
        now: Moment(1),
    };
    let kept = core_secret::custody::put(&mut ks, core_secret::SecretValue::from_text("a value"), ask).expect("kept");
    let custody_key = RowKey::by_id(core_secret::custody::TABLE_CUSTODY, kept.record.id.0);
    let draft = |r: &core_secret::CustodyRecord| Draft::of(custody_key.clone(), core_secret::custody::KIND_CUSTODY_RECORD, place(), r);
    put(&mut wh, draft(&kept.record));
    let key = FileKey::generate();
    let image = image_of(&store, &key);
    let mut later = kept.record.clone();
    later.reveals += 1;
    put(&mut wh, draft(&later));
    let wrap = kept.record.versions[0].wrap;
    let kinds = kinds_here();
    let missing = KeyCustody::default();
    let facts = |c| RestoreFacts { kinds: &kinds, custody: c, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    assert_eq!(restore_over_live(&store.snapshot(), &image, &key, &facts(&missing)).unwrap_err().word, words::CUSTODY_MISSING);
    let retired = KeyCustody { held: BTreeSet::new(), retired: [wrap].into_iter().collect() };
    let r = restore_over_live(&store.snapshot(), &image, &key, &facts(&retired)).expect("a retired key's row stays out");
    assert_eq!(r.report.custody_retired, 1);
    assert!(r.batch().wants.iter().all(|w| !matches!(w, Want::Put(d) if d.key == custody_key)));
    let held = KeyCustody { held: [wrap].into_iter().collect(), retired: BTreeSet::new() };
    let r = restore_over_live(&store.snapshot(), &image, &key, &facts(&held)).expect("held: it comes back");
    assert!(r.batch().wants.iter().any(|w| matches!(w, Want::Put(d) if d.key == custody_key)));
}

fn landed_copy(name: &str, image: &SavedImage, key: &FileKey) -> (Store, WriteHandle) {
    let (store, mut wh) = new_store(name);
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds_here(), custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let landed = land_into_empty(&store.snapshot(), image, key, &facts).expect("lands");
    apply(&mut wh, landed.batch());
    (store, wh)
}

fn act(ks: &Keystore, key: &KeyHandle, kind: Name, payload: Vec<u8>, parents: Vec<core_vault::ActId>) -> SignedAct {
    let mut parents = parents;
    parents.sort();
    let body = ActBody {
        vault: Some(VaultId(id("vault"))),
        kind,
        payload,
        signer: ks.public(key).expect("held"),
        seq: 1,
        parents,
        at: Moment(5),
        actor: None,
    };
    SignedAct::sign(body, ks, key).expect("signed")
}

#[test]
fn rp_15_two_copies_of_one_image_cannot_join_each_other() {
    let s = source();
    let key = FileKey::generate();
    let image = image_of(&s.store, &key);
    let (x, mut xwh) = landed_copy("x", &image, &key);
    let (y, _) = landed_copy("y", &image, &key);
    let mut ks = Keystore::in_memory();
    let (owner, twin, other, joined_machine) = (ks.generate(), ks.generate(), ks.generate(), ks.generate());
    let enrolment = act(&ks, &owner, Name::new("machine.enrolled"), vec![1], vec![]);
    apply(&mut xwh, record_own_enrolment(&x.snapshot(), enrolment.id()).expect("pairing is the join's own work"));
    let by = |k: &KeyHandle, parents| act(&ks, k, Name::new("machine.vouch"), vec![2], parents);
    let from_twin = by(&twin, vec![enrolment.id()]);
    let from_other = by(&other, vec![enrolment.id()]);
    let from_joined = by(&joined_machine, vec![enrolment.id()]);
    let unrelated = by(&joined_machine, vec![]);
    let ancestry = Ancestry::of([&enrolment, &from_twin, &from_other, &from_joined, &unrelated]);
    let pk = |k: &KeyHandle| ks.public(k).expect("held");
    let own: BTreeSet<PublicKey> = [pk(&twin)].into_iter().collect();
    let joined: BTreeSet<PublicKey> = [pk(&joined_machine)].into_iter().collect();
    let try_join = |a: &SignedAct| join_through_joined_machine(&x.snapshot(), &ancestry, a, &joined, &own).map(|_| ()).map_err(|r| r.word);
    assert_eq!(try_join(&from_twin), Err(words::SIGNER_IS_THIS_COPY), "a copy of the same image holds the same keys");
    assert_eq!(try_join(&from_other), Err(words::SIGNER_NOT_JOINED));
    assert_eq!(try_join(&unrelated), Err(words::ENROLMENT_NOT_AN_ANCESTOR));
    assert!(!may_vouch(&y.snapshot()), "a copy that has not joined vouches for no other");
    let joins = join_through_joined_machine(&x.snapshot(), &ancestry, &from_joined, &joined, &own).expect("joins");
    apply(&mut xwh, joins);
    assert!(copy_state(&x.snapshot()).joined);
    assert!(may_vouch(&x.snapshot()));
    assert!(!x.snapshot().markers(&WORK_MADE_CURRENT).is_empty(), "every row is made current once");
    assert_eq!(try_join(&from_joined), Err(words::NOT_RESTORED_UNJOINED), "joined once");
    assert_eq!(
        join_through_joined_machine(&y.snapshot(), &ancestry, &from_joined, &joined, &own).unwrap_err().word,
        words::NO_OWN_ENROLMENT,
        "x's enrolment does not join y"
    );
}

#[test]
fn a_restored_copy_joins_on_the_owners_word_that_no_other_machine_is_left() {
    let s = source();
    let key = FileKey::generate();
    let (copy, mut wh) = landed_copy("copy", &image_of(&s.store, &key), &key);
    let mut ks = Keystore::in_memory();
    let (owner, stranger) = (ks.generate(), ks.generate());
    let owners: BTreeSet<PublicKey> = [ks.public(&owner).expect("held")].into_iter().collect();
    let word = |k: &KeyHandle, storage: Id| {
        let payload = postcard::to_allocvec(&NoOtherMachineLeft { storage, vault: VaultId(id("vault")) }).expect("encodes");
        act(&ks, k, KIND_ACT_NO_OTHER_MACHINE_LEFT, payload, vec![])
    };
    let v = copy.snapshot();
    assert_eq!(join_on_owners_word(&v, &word(&stranger, id("copy")), &owners).unwrap_err().word, words::NOT_OWNERS_WORD);
    assert_eq!(join_on_owners_word(&v, &word(&owner, id("another")), &owners).unwrap_err().word, words::NOT_OWNERS_WORD);
    let said = word(&owner, id("copy"));
    apply(&mut wh, join_on_owners_word(&v, &said, &owners).expect("joins as the vault"));
    assert!(copy_state(&copy.snapshot()).joined);
    let mut part = CopiesPart::default();
    fold_act(&mut part, &said, &owners).expect("folds");
    assert_eq!(part.joined_on_owners_word.get(&id("copy")), Some(&said.id()));
    assert!(fold_act(&mut part, &word(&stranger, id("copy")), &owners).is_err());
}

struct Two {
    a: Store,
    awh: WriteHandle,
    b: Store,
    bwh: WriteHandle,
    ks: Keystore,
    ka: KeyHandle,
    kb: KeyHandle,
    machines: MachinePart,
    ma: MachineId,
    mb: MachineId,
    /// Stand-ins of each machine's key to receive what is sealed for it (card T26).
    ea: FileKey,
    eb: FileKey,
}

fn two_machines() -> Two {
    let (a, mut awh) = new_store("a");
    let (b, mut bwh) = new_store("b");
    for wh in [&mut awh, &mut bwh] {
        put(wh, row(NOTE, "a", &"shared".to_string()));
        put(wh, row(RULE, "r", &1u32));
    }
    put(&mut awh, row(INSTALL_CHOICE, "c", &"only a".to_string()));
    let mut ks = Keystore::in_memory();
    let (ka, kb) = (ks.generate(), ks.generate());
    let (ma, mb) = (MachineId::of(&[b"a"]), MachineId::of(&[b"b"]));
    let mut machines = MachinePart::default();
    for (m, k) in [(ma, &ka), (mb, &kb)] {
        machines.admit(MachineRecord {
            id: m,
            key: ks.public(k).expect("held"),
            class: MachineClass::Yours,
            residence: Residence(6),
            standing: MachineStanding::In,
        });
    }
    machines.set_home(ma);
    Two { a, awh, b, bwh, ks, ka, kb, machines, ma, mb, ea: FileKey::generate(), eb: FileKey::generate() }
}

/// A stand-in of Secret's seal for a machine's key and of its open with that machine's keystore.
// TRIAL[join-secret-seal]: Secret's key-agreement suite replaces this stand-in.
pub(super) struct SealFor<'a>(pub(super) Vec<(MachineId, &'a FileKey)>);
impl SealForMachine for SealFor<'_> {
    fn seal_for(&self, to: MachineId, binding: &[u8], plain: &[u8]) -> Result<Vec<u8>, core_base::register::Refusal> {
        let key = self.0.iter().find(|(m, _)| *m == to).map(|(_, k)| *k);
        key.map(|k| k.seal_for(core_secret::SealPurpose::Image, binding, plain))
            .ok_or_else(|| core_base::register::Refusal::new(Name::new("test.no_key_for"), "no key to receive for that machine"))
    }
}
/// A stand-in of Secret's seal for the Owner's receiving key (the key here is the Owner's alone).
// TRIAL[join-secret-seal]: as `SealFor`.
pub(super) struct SealForTheOwner<'a>(pub(super) &'a FileKey);
impl SealForOwner for SealForTheOwner<'_> {
    fn seal_for_owner(&self, binding: &[u8], plain: &[u8]) -> Result<Vec<u8>, core_base::register::Refusal> {
        Ok(self.0.seal_for(core_secret::SealPurpose::Image, binding, plain))
    }
}
pub(super) struct OpenHere<'a>(pub(super) &'a FileKey);
impl OpenSealedHere for OpenHere<'_> {
    fn open_sealed(&self, binding: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        self.0.open_for(core_secret::SealPurpose::Image, binding, sealed)
    }
}

impl Two {
    fn seal(&self) -> SealFor<'_> {
        SealFor(vec![(self.ma, &self.ea), (self.mb, &self.eb)])
    }
    fn key_of(&self, m: MachineId) -> &KeyHandle {
        if m == self.ma { &self.ka } else { &self.kb }
    }
    /// The compare of RP-11 between `home`, frozen, and `copy`, signed by both.
    fn compare(&self, home: (&Store, MachineId), copy: (&Store, MachineId), at: u64) -> CompareRecord {
        let kinds = kinds_here();
        let point = point_at_home(&home.0.snapshot(), &kinds, home.1, Moment(at));
        let signed = compare_with_home(&copy.0.snapshot(), &kinds, &point, copy.1, &self.ks, self.key_of(copy.1)).expect("the copy holds what the home held");
        countersign_compare(&point, &signed, &self.machines, &self.ks, self.key_of(home.1)).expect("the home signs too")
    }
}

/// Every row of a kind that travels that `from` holds and `to` lacks, taken in: the two meet.
fn meet(from: &Store, to: &Store, to_wh: &mut WriteHandle) {
    let kinds = kinds_here();
    for (key, r) in from.snapshot().every_row() {
        let travels = !kinds.iter().any(|k| k.name == r.kind && !k.travels());
        if travels && to.snapshot().get(&key).is_none_or(|here| here.version() != r.version()) {
            put(to_wh, Draft { key, kind: r.kind.clone(), place: r.place, body: r.body.clone(), readers: None });
        }
    }
}

#[test]
fn rp_9_the_old_home_freezes_before_anything_is_sent_and_the_new_one_waits_for_adoption() {
    let mut t = two_machines();
    let kinds = kinds_here();
    assert!(home_work_allowed(&t.a.snapshot(), &t.machines, t.ma));
    let record = t.compare((&t.a, t.ma), (&t.b, t.mb), 5);
    let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.ma, to: t.mb, compare: &record };
    let handed = hand_over_on_compare(&t.a.snapshot(), &facts, &t.seal(), &t.ks, &t.ka, Moment(7)).expect("hand over");
    apply(&mut t.awh, handed.batch.clone());
    assert!(!home_work_allowed(&t.a.snapshot(), &t.machines, t.ma), "a is frozen before the image is sent");
    assert_eq!(hand_over_on_compare(&t.a.snapshot(), &facts, &t.seal(), &t.ks, &t.ka, Moment(8)).unwrap_err().word, words::HANDOVER_STATE);
    apply(&mut t.bwh, handed.batch.clone());
    assert!(!home_work_allowed(&t.b.snapshot(), &t.machines, t.mb), "b waits until it has adopted");
    let (offer, left) = offer_leaves(&t.a.snapshot(), &handed.record, &t.ks, &t.ka).expect("a signs that the offer leaves, before it is sent");
    apply(&mut t.awh, left.clone());
    apply(&mut t.bwh, left);
    let custody = KeyCustody::default();
    let rf = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let adopt_b = |view: &Store, record: &rows::HandOverRecord, opener: &dyn OpenSealedHere| {
        adopt(&view.snapshot(), record, &handed.image, opener, &rf, &t.machines, t.mb, &t.ks, &t.kb)
    };
    assert_eq!(adopt_b(&t.b, &handed.record, &OpenHere(&t.eb)).unwrap_err().word, words::HANDOVER_STATE, "an offer without a's word that it left");
    assert_eq!(adopt_b(&t.b, &offer, &OpenHere(&t.ea)).unwrap_err().word, words::IMAGE_UNREADABLE, "sealed for b's key alone");
    let (adopted, restored) = adopt_b(&t.b, &offer, &OpenHere(&t.eb)).expect("adopt");
    assert_eq!(adopted.state, HomeState::HomeIsB);
    apply(&mut t.bwh, restored.batch());
    assert!(home_work_allowed(&t.b.snapshot(), &t.machines, t.mb), "b serves once it has adopted");
    assert!(t.b.snapshot().get(&RowKey::new(INSTALL_CHOICE, b"c".to_vec())).is_none(), "a's own choices stay with a");
    let record_on_a = restored.steps.last().expect("the record").1.clone();
    apply(&mut t.awh, record_on_a);
    assert!(!home_work_allowed(&t.a.snapshot(), &t.machines, t.ma), "a keeps its history and acts as home no more");
    assert_eq!(adopt_b(&t.b, &adopted, &OpenHere(&t.eb)).unwrap_err().word, words::HANDOVER_STATE);

    let mut u = two_machines();
    let record = u.compare((&u.a, u.ma), (&u.b, u.mb), 5);
    let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &u.machines, me: u.ma, to: u.mb, compare: &record };
    let handed = hand_over_on_compare(&u.a.snapshot(), &facts, &u.seal(), &u.ks, &u.ka, Moment(7)).expect("hand over");
    apply(&mut u.awh, handed.batch.clone());
    apply(&mut u.bwh, handed.batch);
    let cancel = cancel_handover(&u.a.snapshot(), &handed.record).expect("cancel");
    apply(&mut u.awh, cancel.clone());
    apply(&mut u.bwh, cancel);
    assert!(home_work_allowed(&u.a.snapshot(), &u.machines, u.ma), "a serves again");
    assert!(!home_work_allowed(&u.b.snapshot(), &u.machines, u.mb), "b is shut out");

    let picked = pick_another(&u.b.snapshot(), &HandOverOnCompare { kinds: &kinds, local: &[], machines: &u.machines, me: u.mb, to: u.mb, compare: &record }, u.ma, Moment(20), &u.ks, &u.kb)
        .expect("the owner picks b while a is away");
    apply(&mut u.bwh, picked.1);
    assert!(home_work_allowed(&u.b.snapshot(), &u.machines, u.mb), "b is home");
    assert!(home_work_allowed(&u.a.snapshot(), &u.machines, u.ma), "and a too, by its own copy, until they meet");
}

/// Card T26, its tests: the home goes from A to B and back; each move seals for the next home's key
/// alone and the next home adopts in one write.
#[test]
fn the_home_goes_from_a_to_b_and_back() {
    let mut t = two_machines();
    let kinds = kinds_here();
    let custody = KeyCustody::default();
    for (n, (from, to)) in [(t.ma, t.mb), (t.mb, t.ma)].into_iter().enumerate() {
        let at = 10 * (n as u64 + 1);
        t.machines.set_home(from);
        let (home, copy) = if from == t.ma { (&t.a, &t.b) } else { (&t.b, &t.a) };
        let record = t.compare((home, from), (copy, to), at);
        let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: from, to, compare: &record };
        let handed = hand_over_on_compare(&home.snapshot(), &facts, &t.seal(), &t.ks, t.key_of(from), Moment(at + 1)).expect("hand over");
        apply(&mut t.awh, handed.batch.clone());
        apply(&mut t.bwh, handed.batch.clone());
        let home = if from == t.ma { &t.a } else { &t.b };
        let (offer, left) = offer_leaves(&home.snapshot(), &handed.record, &t.ks, t.key_of(from)).expect("the offer leaves");
        apply(&mut t.awh, left.clone());
        apply(&mut t.bwh, left);
        let (home, copy) = if from == t.ma { (&t.a, &t.b) } else { (&t.b, &t.a) };
        let rf = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(at + 2), by: id("owner"), zones: &core_schedule::NO_ZONE };
        let opener = OpenHere(if to == t.ma { &t.ea } else { &t.eb });
        let (adopted, restored) = adopt(&copy.snapshot(), &offer, &handed.image, &opener, &rf, &t.machines, to, &t.ks, t.key_of(to)).expect("adopts");
        assert_eq!(adopted.state, HomeState::HomeIsB);
        let choice = RowKey::new(INSTALL_CHOICE, b"c".to_vec());
        let takes_a_choice = restored.steps.iter().any(|(_, b)| b.wants.iter().any(|w| matches!(w, Want::Put(d) if d.key == choice)));
        assert!(!takes_a_choice, "the next home takes no choice of the old home's install (RP12)");
        let record_row = restored.steps.last().expect("the record").1.clone();
        let (home_wh, copy_wh) = if from == t.ma { (&mut t.awh, &mut t.bwh) } else { (&mut t.bwh, &mut t.awh) };
        apply(copy_wh, restored.batch());
        apply(home_wh, record_row);
        assert!(!home_work_allowed(&home.snapshot(), &t.machines, from), "the old home acts as home no more");
        assert!(home_work_allowed(&copy.snapshot(), &t.machines, to), "the new home serves");
        let (home_now, home_wh) = if from == t.ma { (&t.a, &mut t.awh) } else { (&t.b, &mut t.bwh) };
        meet(if to == t.ma { &t.a } else { &t.b }, home_now, home_wh);
    }
    assert!(home_work_allowed(&t.a.snapshot(), &t.machines, t.ma), "a is home again");
    assert!(!home_work_allowed(&t.b.snapshot(), &t.machines, t.mb));
}

/// Card T26, its tests: a cancel before the adopt. B is shut out and cannot adopt what was sealed
/// for it; A serves again, on B's signed word and never on its own once the offer left, and may
/// hand over anew. Property RP28 of brief 16: the freeze pauses home work and discards no queued work.
#[test]
fn a_cancel_before_the_adopt_shuts_b_out_and_a_serves_again() {
    let mut t = two_machines();
    let kinds = kinds_here();
    let queued = Name::new("test.queued_work");
    apply(&mut t.awh, Batch::new().owe(queued.clone(), b"owed before the freeze".to_vec()));
    let record = t.compare((&t.a, t.ma), (&t.b, t.mb), 5);
    let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.ma, to: t.mb, compare: &record };
    let handed = hand_over_on_compare(&t.a.snapshot(), &facts, &t.seal(), &t.ks, &t.ka, Moment(7)).expect("hand over");
    apply(&mut t.awh, handed.batch.clone());
    let (offer, left) = offer_leaves(&t.a.snapshot(), &handed.record, &t.ks, &t.ka).expect("the offer leaves");
    apply(&mut t.awh, left);
    assert_eq!(cancel_handover(&t.a.snapshot(), &offer).unwrap_err().word, words::HANDOVER_STATE, "a alone cancels no offer that left");
    let (taken, on_b) = take_cancel(&t.b.snapshot(), &offer, t.mb, &t.ks, &t.kb).expect("b takes the cancel");
    assert!(!home_work_allowed(&t.a.snapshot(), &t.machines, t.ma), "a stays frozen until it holds b's word");
    apply(&mut t.bwh, on_b);
    let custody = KeyCustody::default();
    let rf = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    assert_eq!(offer.state, HomeState::SealedNotYetAdopted, "the first offer still says it waits");
    assert_eq!(
        adopt(&t.b.snapshot(), &offer, &handed.image, &OpenHere(&t.eb), &rf, &t.machines, t.mb, &t.ks, &t.kb).unwrap_err().word,
        words::HANDOVER_STATE,
        "b refuses the original sealed offer once it holds the cancel"
    );
    let not_by_b = rows::HandOverRecord { cancel_taken_by_to: offer.left_by_from.clone(), ..taken.clone() };
    assert_eq!(cancel_taken(&t.a.snapshot(), &not_by_b, &t.machines).unwrap_err().word, words::HANDOVER_STATE, "only b's signature frees a");
    apply(&mut t.awh, cancel_taken(&t.a.snapshot(), &taken, &t.machines).expect("b's word frees a"));
    assert_eq!(cancel_handover(&t.a.snapshot(), &handed.record).unwrap_err().word, words::HANDOVER_STATE, "a cancelled offer is not cancelled twice");
    assert!(home_work_allowed(&t.a.snapshot(), &t.machines, t.ma), "a serves again");
    assert!(!home_work_allowed(&t.b.snapshot(), &t.machines, t.mb));
    assert_eq!(t.a.markers(&queued).len(), 1, "the work queued before the freeze is still owed");
    let again = t.compare((&t.a, t.ma), (&t.b, t.mb), 10);
    let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.ma, to: t.mb, compare: &again };
    hand_over_on_compare(&t.a.snapshot(), &facts, &t.seal(), &t.ks, &t.ka, Moment(11)).expect("a may hand over anew");
}

/// Card T26, its tests: a pick while A is away is full as of B's last compare with A; what A wrote
/// after it stays on A, and joins B when the two meet; then A acts as home no more.
#[test]
fn a_pick_while_a_is_away_is_full_as_of_the_last_compare_and_then_the_two_meet() {
    let mut t = two_machines();
    let kinds = kinds_here();
    let record = t.compare((&t.a, t.ma), (&t.b, t.mb), 5);
    apply(&mut t.bwh, keep_compare(&record));
    put(&mut t.awh, row(NOTE, "written by a while away", &"later".to_string()));
    let kept = last_compare(&t.b.snapshot(), t.mb, t.ma).expect("b keeps its proof");
    let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.mb, to: t.mb, compare: &kept };
    let (picked, batch) = pick_another(&t.b.snapshot(), &facts, t.ma, Moment(20), &t.ks, &t.kb).expect("the owner picks b while a is away");
    assert_eq!(picked.compare, record.id(), "full as of that compare");
    apply(&mut t.bwh, batch);
    let later = RowKey::new(NOTE, b"written by a while away".to_vec());
    assert!(t.b.snapshot().get(&later).is_none(), "a's later row stays on a");
    assert!(home_work_allowed(&t.b.snapshot(), &t.machines, t.mb) && home_work_allowed(&t.a.snapshot(), &t.machines, t.ma));
    meet(&t.a, &t.b, &mut t.bwh);
    meet(&t.b, &t.a, &mut t.awh);
    assert!(t.b.snapshot().get(&later).is_some(), "a's later row joins b when they meet");
    assert!(home_work_allowed(&t.b.snapshot(), &t.machines, t.mb), "b is home");
    assert!(!home_work_allowed(&t.a.snapshot(), &t.machines, t.ma), "a, having met b, acts as home no more");
}

/// Card T26, a pick that arrives at another copy: taken only with the picked machine's signed word
/// on its two machines, its moment and its compare, so a peer cannot move a pick's moment (which
/// decides which hand-over is the latest for `home_work_allowed`) or the compare it stands on.
#[test]
fn a_pick_that_arrives_is_taken_only_with_the_picked_machines_word_on_its_moment_and_compare() {
    let mut t = two_machines();
    let kinds = kinds_here();
    let record = t.compare((&t.a, t.ma), (&t.b, t.mb), 5);
    apply(&mut t.bwh, keep_compare(&record));
    let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.mb, to: t.mb, compare: &record };
    let not_bs_key = pick_another(&t.b.snapshot(), &facts, t.ma, Moment(20), &t.ks, &t.ka).unwrap_err();
    assert_eq!(not_bs_key.word, words::SIGNER_KEY_NOT_HERE, "only the picked machine signs its pick");
    let (picked, batch) = pick_another(&t.b.snapshot(), &facts, t.ma, Moment(20), &t.ks, &t.kb).expect("the owner picks b while a is away");
    apply(&mut t.bwh, batch);
    let key = rows::handover_key(picked.id);
    let row = t.b.snapshot().get(&key).expect("b holds its pick");
    let mut after = t.machines.clone();
    after.set_home(t.mb);
    let judge = |r: &rows::HandOverRecord| {
        let arriving = core_rows::store::Row { body: rows::handover_draft(r).body, ..row.clone() };
        arriving_handover_holds(&rows::handover_key(r.id), &arriving, None, &after)
    };
    judge(&picked).expect("a signed pick that Machine's part names is taken");
    let a_word = t.ks.sign(&t.ka, super::home::PURPOSE_PICKED, &[picked.id.to_stored(), picked.compare.to_stored()].concat());
    let other_compare = Id::of(Purpose::new("test.replica_other_compare"), &[b"x"]);
    let at_later = Moment(9_000);
    let forged = [
        rows::HandOverRecord { picked_by_to: None, ..picked.clone() },
        rows::HandOverRecord { picked_by_to: a_word, ..picked.clone() },
        rows::HandOverRecord { compare: other_compare, ..picked.clone() },
        rows::HandOverRecord { id: Id::of(super::home::PURPOSE_HANDOVER, &[&t.ma.0.to_stored(), &t.mb.0.to_stored(), &at_later.0.to_le_bytes()]), at: at_later, ..picked.clone() },
    ];
    for f in &forged {
        assert_eq!(judge(f).unwrap_err().word, words::HANDOVER_STATE, "a pick whose word does not bind it: {f:?}");
    }
}

#[test]
fn a_sealed_copy_for_a_legal_order_holds_exactly_what_the_order_covers() {
    let s = source();
    let other_place = Place::whole_world(id("another world"));
    let mut wh = s.wh;
    put(&mut wh, Draft::of(RowKey::new(NOTE, b"elsewhere".to_vec()), NOTE, other_place, &"held".to_string()));
    put(&mut wh, Draft::of(RowKey::new(NOTE, b"elsewhere2".to_vec()), NOTE, other_place, &"held too".to_string()));
    let order = LegalOrder { order: id("order 1"), rows: [RowKey::new(NOTE, b"a".to_vec())].into_iter().collect(), places: vec![other_place] };
    let owner = FileKey::generate();
    let (copy, batch) = make_sealed_copy(&s.store.snapshot(), &order, &SealForTheOwner(&owner), Moment(8)).expect("made");
    assert_eq!(copy.rows(), 3, "one row by key and the two rows of the ordered place");
    assert!(batch.wants.iter().all(|w| matches!(w, Want::Put(d) if d.key.table == TABLE_LEGAL_COPY)), "only the record, never the content");
    let nothing = LegalOrder { order: id("order 2"), rows: BTreeSet::new(), places: vec![Place::whole_world(id("no such world"))] };
    assert_eq!(make_sealed_copy(&s.store.snapshot(), &nothing, &SealForTheOwner(&owner), Moment(8)).unwrap_err().word, words::ORDER_COVERS_NOTHING);
}

/// Finding 6: `restore_opened` must respect `OverLive::Live`, `OverLive::Refuse`, and
/// `OverLive::NotImaged` on `BothStand` kinds, emit deletes for superseded live `version_beside`
/// rows (and their companion lineage/holders) and for `live`'s target row when `winner.is_none()`,
/// and never panic when `live`/`imaged` lack `target` and `sk`.
#[test]
fn restore_opened_respects_over_live_deletes_superseded_beside_and_never_panics() {
    use crate::versions_beside::{
        VersionId, VersionsSeen, read_beside, read_seen, seen_draft, seen_key, version_beside_row,
    };
    use core_memory::shapes::KIND_LINEAGE;
    use core_memory::{Lineage, holders_key, lineage_key};
    use core_rows::memory::{Holder, Holders, KIND_HOLDERS};
    use core_rows::store::Row;

    const BS_CONTENT: Name = Name::new("test.bs_content");
    const BS_LIVE: Name = Name::new("test.bs_live");
    const BS_REFUSE: Name = Name::new("test.bs_refuse");
    const BS_NOT_IMAGED: Name = Name::new("test.bs_not_imaged");

    let mut kinds = kinds_here();
    kinds.extend(crate::kinds());
    kinds.push(KindDecl::new(BS_CONTENT, BS_CONTENT, Shape::Table).both_stand());
    let mut bs_live = KindDecl::new(BS_LIVE, BS_LIVE, Shape::Table).both_stand();
    bs_live.over_live = OverLive::Live;
    kinds.push(bs_live);
    let mut bs_refuse = KindDecl::new(BS_REFUSE, BS_REFUSE, Shape::Table).both_stand();
    bs_refuse.over_live = OverLive::Refuse;
    kinds.push(bs_refuse);
    let mut bs_not_imaged = KindDecl::new(BS_NOT_IMAGED, BS_NOT_IMAGED, Shape::Table).both_stand();
    bs_not_imaged.over_live = OverLive::NotImaged;
    kinds.push(bs_not_imaged);

    let mk_stamp = |m: &str, when: u64| Stamp {
        who: id("owner"),
        when: Moment(when),
        basis: id(&format!("act-{m}-{when}")),
        machine: id(m),
    };
    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &custody,
        now: Moment(100),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let fkey = FileKey::generate();

    // --- 6a. OverLive::Refuse must refuse when live and image differ on a BothStand row ---
    {
        let (img_store, mut iwh) = new_store("refuse-img");
        let k = RowKey::new(BS_REFUSE, b"r1".to_vec());
        land(
            &mut iwh,
            Batch::new().put(Draft::new(k.clone(), BS_REFUSE, place(), b"img".to_vec())),
            &mk_stamp("a", 10),
        );
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(11),
        )
        .expect("image");

        let (live_store, mut lwh) = new_store("refuse-live");
        land(
            &mut lwh,
            Batch::new().put(Draft::new(k, BS_REFUSE, place(), b"live".to_vec())),
            &mk_stamp("b", 20),
        );
        let err = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect_err("OverLive::Refuse BothStand kind must refuse restore");
        assert_eq!(err.word, words::RESTORE_REFUSED);
    }

    // --- 6b. OverLive::Live & OverLive::NotImaged must not pull imaged state ---
    {
        let (img_store, mut iwh) = new_store("ol-img");
        let kl = RowKey::new(BS_LIVE, b"l1".to_vec());
        let kn = RowKey::new(BS_NOT_IMAGED, b"n1".to_vec());
        let img_l_extra = Row::new(BS_LIVE, place(), mk_stamp("c", 5), b"img-beside".to_vec());
        let (vbl_key, vbl_outer) = version_beside_row(&kl, &img_l_extra);
        let mut vsl = VersionsSeen::default();
        vsl.record(id("a"), Moment(10));
        vsl.record(id("c"), Moment(5));
        land(
            &mut iwh,
            Batch::new()
                .put(Draft::new(
                    kl.clone(),
                    BS_LIVE,
                    place(),
                    b"img-live".to_vec(),
                ))
                .put(Draft::new(
                    vbl_key.clone(),
                    vbl_outer.kind,
                    vbl_outer.place,
                    vbl_outer.body,
                ))
                .put(seen_draft(&kl, place(), &vsl))
                .put(Draft::new(
                    kn.clone(),
                    BS_NOT_IMAGED,
                    place(),
                    b"img-ni".to_vec(),
                )),
            &mk_stamp("a", 10),
        );
        let mut seal_kinds = kinds.clone();
        for d in &mut seal_kinds {
            if d.name == BS_NOT_IMAGED {
                d.over_live = OverLive::Content;
            }
        }
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &seal_kinds,
            &fkey,
            None,
            Moment(11),
        )
        .expect("image");

        let (live_store, mut lwh) = new_store("ol-live");
        land(
            &mut lwh,
            Batch::new()
                .put(Draft::new(
                    kl.clone(),
                    BS_LIVE,
                    place(),
                    b"live-stands".to_vec(),
                ))
                .put(Draft::new(
                    kn.clone(),
                    BS_NOT_IMAGED,
                    place(),
                    b"live-ni".to_vec(),
                )),
            &mk_stamp("b", 20),
        );
        let restored = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect("restore succeeds");
        lwh.apply(restored.into_change(&mk_stamp("b", 30)))
            .expect("applies");
        let after = live_store.snapshot();
        assert_eq!(after.get(&kl).unwrap().body, b"live-stands");
        assert!(
            after.get(&vbl_key).is_none(),
            "OverLive::Live must not pull imaged version_beside"
        );
        assert!(
            after.get(&seen_key(&kl)).is_none(),
            "OverLive::Live must not pull imaged versions_seen"
        );
        assert_eq!(after.get(&kn).unwrap().body, b"live-ni");
        assert!(
            restored
                .report
                .made_again
                .get(&BS_NOT_IMAGED)
                .copied()
                .unwrap_or(0)
                >= 1
        );
    }

    // --- 6c. Superseded live version_beside deleted & live target deleted when winner is None ---
    {
        let k_sup = RowKey::new(BS_CONTENT, b"superseded-vb".to_vec());
        let k_del = RowKey::new(BS_CONTENT, b"deleted-target".to_vec());

        let (live_store, mut lwh) = new_store("sup-live");
        let v_old = Row::new(BS_CONTENT, place(), mk_stamp("c", 5), b"old-c".to_vec());
        let (vb_old_key, vb_old_outer) = version_beside_row(&k_sup, &v_old);
        let mut live_vs = VersionsSeen::default();
        live_vs.record(id("a"), Moment(10));
        live_vs.record(id("c"), Moment(5));
        land(
            &mut lwh,
            Batch::new()
                .put(Draft::new(k_sup.clone(), BS_CONTENT, place(), b"v1".to_vec()))
                .put(seen_draft(&k_sup, place(), &live_vs))
                .put(Draft::new(
                    k_del.clone(),
                    BS_CONTENT,
                    place(),
                    b"to-delete".to_vec(),
                )),
            &mk_stamp("a", 10),
        );
        land(
            &mut lwh,
            Batch::new()
                .put(Draft::new(
                    vb_old_key.clone(),
                    vb_old_outer.kind,
                    vb_old_outer.place,
                    vb_old_outer.body,
                ))
                .put(Draft::of(
                    lineage_key(&vb_old_key),
                    KIND_LINEAGE,
                    place(),
                    &Lineage::default(),
                ))
                .put(Draft::of(
                    holders_key(&vb_old_key),
                    KIND_HOLDERS,
                    place(),
                    &Holders {
                        named: vec![Holder::Person(id("owner"))],
                    },
                )),
            &mk_stamp("c", 5),
        );

        let (img_store, mut iwh) = new_store("sup-img");
        let mut img_sup_vs = VersionsSeen::default();
        img_sup_vs.record(id("a"), Moment(10));
        img_sup_vs.record(id("b"), Moment(20));
        img_sup_vs.record(id("c"), Moment(5));
        let mut img_del_vs = VersionsSeen::default();
        img_del_vs.record(id("a"), Moment(10));
        img_del_vs.record(id("b"), Moment(25));
        img_del_vs.deletes.insert(VersionId {
            machine: id("b"),
            moment: Moment(25),
        });
        land(
            &mut iwh,
            Batch::new()
                .put(Draft::new(
                    k_sup.clone(),
                    BS_CONTENT,
                    place(),
                    b"v2-settled".to_vec(),
                ))
                .put(seen_draft(&k_sup, place(), &img_sup_vs)),
            &mk_stamp("b", 20),
        );
        land(
            &mut iwh,
            Batch::new()
                .put(crate::draft_in_form(
                    crate::unit::mark_key_in(crate::TABLE_DELETE_MARK, &k_del),
                    crate::KIND_DELETE_MARK,
                    place(),
                    &crate::merge::DeleteMark {
                        at: Moment(25),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&k_del, place(), &img_del_vs)),
            &mk_stamp("b", 25),
        );
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(26),
        )
        .expect("image");

        let restored = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect("restore succeeds");
        lwh.apply(restored.into_change(&mk_stamp("b", 30)))
            .expect("applies");
        let after = live_store.snapshot();
        assert_eq!(after.get(&k_sup).unwrap().body, b"v2-settled");
        assert!(
            after.get(&vb_old_key).is_none(),
            "superseded live version_beside must be deleted"
        );
        assert!(
            after.get(&lineage_key(&vb_old_key)).is_none(),
            "superseded version_beside lineage must be deleted"
        );
        assert!(
            after.get(&holders_key(&vb_old_key)).is_none(),
            "superseded version_beside holders must be deleted"
        );
        assert!(
            after.get(&k_del).is_none(),
            "live target row must be deleted when winner is None"
        );
    }

    // --- 6d. No panic when live and imaged both lack target and sk ---
    {
        let k_np = RowKey::new(BS_CONTENT, b"no-panic".to_vec());
        let (live_store, mut lwh) = new_store("np-live");
        land(
            &mut lwh,
            Batch::new().put(crate::draft_in_form(
                crate::unit::mark_key_in(crate::TABLE_DELETE_MARK, &k_np),
                crate::KIND_DELETE_MARK,
                place(),
                &crate::merge::DeleteMark {
                    at: Moment(15),
                    by_stamp: true,
                },
            )),
            &mk_stamp("a", 15),
        );

        let (img_store, mut iwh) = new_store("np-img");
        let v_unseen = Row::new(
            BS_CONTENT,
            place(),
            mk_stamp("b", 12),
            b"unseen-edit".to_vec(),
        );
        let (vb_key, vb_outer) = version_beside_row(&k_np, &v_unseen);
        land(
            &mut iwh,
            Batch::new().put(Draft::new(
                vb_key.clone(),
                vb_outer.kind,
                vb_outer.place,
                vb_outer.body,
            )),
            &mk_stamp("b", 12),
        );
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(16),
        )
        .expect("image");

        let restored = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect("must not panic when target and sk are absent in both live and imaged");
        lwh.apply(restored.into_change(&mk_stamp("a", 30)))
            .expect("applies");
        let after = live_store.snapshot();
        assert!(after.get(&k_np).is_none());
        assert_eq!(read_beside(&after, &k_np).len(), 1);
        assert!(after.get(&vb_key).is_some());
        let vs = read_seen(&after, &k_np).expect("versions_seen written without panicking");
        assert!(vs.seen.contains_key(&id("a")));
        assert!(vs.seen.contains_key(&id("b")));
    }
}

/// Finding 7: `approve_retained` must include the archive's `versions_seen` and `version_beside`
/// rows when joining a live `BothStand` row, and skip emitting raw unmerged `put`s for handled
/// `KIND_VERSIONS_SEEN` / `TABLE_VERSION_BESIDE` entries so joined `versions_seen` is never
/// clobbered and superseded `version_beside` rows are never restored.
#[test]
fn approve_retained_joins_archive_versions_seen_and_drops_superseded_beside() {
    use crate::versions_beside::{
        VersionId, VersionsSeen, read_beside, read_seen, seen_draft, version_beside_row,
    };
    use core_rows::store::Row;

    const BS_ITEM: Name = Name::new("test.bs_arch_item");
    let mut kinds = kinds_here();
    kinds.extend(crate::kinds());
    kinds.push(KindDecl::new(BS_ITEM, BS_ITEM, Shape::Table).both_stand());

    let mk_stamp = |m: &str, when: u64| Stamp {
        who: id("owner"),
        when: Moment(when),
        basis: id(&format!("act-arch-{m}-{when}")),
        machine: id(m),
    };
    let key = RowKey::new(BS_ITEM, b"item-1".to_vec());

    let mut s = source();
    let v_a = Row::new(BS_ITEM, place(), mk_stamp("a", 20), b"arch-a".to_vec());
    let v_c = Row::new(
        BS_ITEM,
        place(),
        mk_stamp("c", 10),
        b"superseded-c".to_vec(),
    );
    let v_d = Row::new(
        BS_ITEM,
        place(),
        mk_stamp("d", 15),
        b"concurrent-d".to_vec(),
    );
    let (vbc_key, vbc_outer) = version_beside_row(&key, &v_c);
    let (vbd_key, vbd_outer) = version_beside_row(&key, &v_d);
    let mut arch_vs = VersionsSeen::default();
    arch_vs.record(id("a"), Moment(20));
    arch_vs.record(id("c"), Moment(10));
    arch_vs.record(id("d"), Moment(15));
    land(
        &mut s.wh,
        Batch::new()
            .put(Draft::new(key.clone(), BS_ITEM, place(), v_a.body.clone()))
            .put(seen_draft(&key, place(), &arch_vs)),
        &mk_stamp("a", 20),
    );
    land(
        &mut s.wh,
        Batch::new().put(Draft::new(
            vbc_key.clone(),
            vbc_outer.kind,
            vbc_outer.place,
            vbc_outer.body,
        )),
        &mk_stamp("c", 10),
    );
    land(
        &mut s.wh,
        Batch::new().put(Draft::new(
            vbd_key.clone(),
            vbd_outer.kind,
            vbd_outer.place,
            vbd_outer.body,
        )),
        &mk_stamp("d", 15),
    );

    let out = TakeOut {
        kinds: &kinds,
        open_forms: &NoteForm,
        secrets: &[],
        secrets_not_opened: &[],
        attached: &[],
        fullness: Fullness::ProvedFull,
        at: Moment(25),
        by: id("owner"),
    };
    let archive = take_out(&s.store.snapshot(), &out, &s.ks, &s.owner)
        .expect("archive exports")
        .0;

    let (target, mut twh) = new_store("arch-target");
    let mut live_vs = VersionsSeen::default();
    live_vs.record(id("b"), Moment(30));
    live_vs.record(id("c"), Moment(10));
    land(
        &mut twh,
        Batch::new()
            .put(Draft::new(key.clone(), BS_ITEM, place(), b"live-b".to_vec()))
            .put(seen_draft(&key, place(), &live_vs)),
        &mk_stamp("b", 30),
    );

    let nobody = BTreeSet::new();
    let cx = BringIn {
        kinds: &kinds,
        owner_keys: &nobody,
        now: Moment(40),
        by: id("owner"),
    };
    let brought = bring_in(&target.snapshot(), &archive, &cx).expect("retained");
    land(&mut twh, brought.batch(), &mk_stamp("b", 40));
    let approved = approve_retained(&target.snapshot(), brought.report.brought_back, &kinds)
        .expect("approve retained");
    twh.apply(approved.into_change(&mk_stamp("b", 41)))
        .expect("approved batch applies");

    let after = target.snapshot();
    assert_eq!(
        after.get(&key).unwrap().body,
        b"live-b",
        "later live version stands as winner"
    );
    let beside_ids: BTreeSet<VersionId> = read_beside(&after, &key)
        .into_iter()
        .map(|(_, vid, _)| vid)
        .collect();
    assert_eq!(
        beside_ids,
        BTreeSet::from([VersionId::of_row(&v_a), VersionId::of_row(&v_d)]),
        "must keep archive's v_a and unseen v_d, and drop superseded v_c: {beside_ids:?}"
    );
    assert!(
        after.get(&vbc_key).is_none(),
        "superseded archive version_beside v_c must NOT be restored"
    );
    assert!(
        after.get(&vbd_key).is_some(),
        "unseen archive version_beside v_d must be joined in"
    );
    let merged_vs = read_seen(&after, &key).expect("joined versions_seen must stand");
    assert_eq!(merged_vs.seen.get(&id("a")), Some(&Moment(20)));
    assert_eq!(merged_vs.seen.get(&id("b")), Some(&Moment(30)));
    assert_eq!(merged_vs.seen.get(&id("c")), Some(&Moment(10)));
    assert_eq!(merged_vs.seen.get(&id("d")), Some(&Moment(15)));
}

/// Finding 1: `restore_opened` must resolve a deleted plain-table `BothStand` row standing with
/// `TABLE_DELETE_MARK` + `replica.versions_seen` (no live target row and no `version_beside`), as
/// well as a legacy `Mark::Deleted { kind: None, .. }`, via `facts.kinds` instead of spuriously
/// aborting with `RESTORE_REFUSED`, while keeping `OverLive::Refuse` and unknown kinds fail-closed.
#[test]
fn restore_opened_deleted_plain_table_both_stand_with_versions_seen() {
    use crate::merge::DeleteMark;
    use crate::unit::mark_key_in;
    use crate::versions_beside::{VersionId, VersionsSeen, read_seen, seen_draft};
    use core_memory::shapes::KIND_DELETE_MARK as MEM_KIND_DELETE_MARK;
    use core_memory::{Mark, entity_key, mark_key_of};
    use core_rows::memory::TABLE_ENTITY;

    const BS_PLAIN: Name = Name::new("test.bs_deleted_plain");
    const BS_REFUSE_PLAIN: Name = Name::new("test.bs_deleted_refuse");
    const BS_ENTITY: Name = Name::new("test.bs_deleted_entity");
    const UNKNOWN_TABLE: Name = Name::new("test.undeclared_unknown");

    let mut kinds = kinds_here();
    kinds.extend(crate::kinds());
    kinds.push(KindDecl::new(BS_PLAIN, BS_PLAIN, Shape::Table).both_stand());
    let mut bs_refuse = KindDecl::new(BS_REFUSE_PLAIN, BS_REFUSE_PLAIN, Shape::Table).both_stand();
    bs_refuse.over_live = OverLive::Refuse;
    kinds.push(bs_refuse);
    kinds.push(
        KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None }).both_stand(),
    );

    let mk_stamp = |m: &str, when: u64| Stamp {
        who: id("owner"),
        when: Moment(when),
        basis: id(&format!("act-f1-{m}-{when}")),
        machine: id(m),
    };
    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &custody,
        now: Moment(100),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let fkey = FileKey::generate();

    // --- 1a. Earlier backup (lacking the row) over live vault with deleted plain-table row ---
    {
        let k = RowKey::new(BS_PLAIN, b"del-in-live".to_vec());
        let rep_mk = mark_key_in(crate::TABLE_DELETE_MARK, &k);
        let (live_store, mut lwh) = new_store("f1-live-a");
        let mut vs_live = VersionsSeen::default();
        vs_live.record(id("a"), Moment(15));
        vs_live.deletes.insert(VersionId {
            machine: id("a"),
            moment: Moment(15),
        });
        land(
            &mut lwh,
            Batch::new()
                .put(crate::draft_in_form(
                    rep_mk.clone(),
                    crate::KIND_DELETE_MARK,
                    place(),
                    &DeleteMark {
                        at: Moment(15),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&k, place(), &vs_live)),
            &mk_stamp("a", 15),
        );

        let (img_store, _iwh) = new_store("f1-img-a");
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(10),
        )
        .expect("image");

        let restored = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect("earlier backup over live deleted plain-table BothStand row must succeed");
        lwh.apply(restored.into_change(&mk_stamp("a", 30)))
            .expect("applies");
        let after = live_store.snapshot();
        assert!(after.get(&k).is_none());
        assert!(after.get(&rep_mk).is_some(), "live delete mark stands");
        assert_eq!(
            read_seen(&after, &k),
            Some(vs_live),
            "live versions_seen stands intact"
        );
    }

    // --- 1b. Backup with deleted plain-table row over live vault lacking it ---
    {
        let k = RowKey::new(BS_PLAIN, b"del-in-img".to_vec());
        let rep_mk = mark_key_in(crate::TABLE_DELETE_MARK, &k);
        let (img_store, mut iwh) = new_store("f1-img-b");
        let mut vs_img = VersionsSeen::default();
        vs_img.record(id("a"), Moment(15));
        vs_img.deletes.insert(VersionId {
            machine: id("a"),
            moment: Moment(15),
        });
        land(
            &mut iwh,
            Batch::new()
                .put(crate::draft_in_form(
                    rep_mk.clone(),
                    crate::KIND_DELETE_MARK,
                    place(),
                    &DeleteMark {
                        at: Moment(15),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&k, place(), &vs_img)),
            &mk_stamp("a", 15),
        );
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(16),
        )
        .expect("image");

        let (live_store, mut lwh) = new_store("f1-live-b");
        let restored = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect("backup with deleted plain-table BothStand row over empty live must succeed");
        lwh.apply(restored.into_change(&mk_stamp("b", 30)))
            .expect("applies");
        let after = live_store.snapshot();
        assert!(after.get(&k).is_none());
        assert!(after.get(&rep_mk).is_some(), "delete mark restored");
        assert_eq!(
            read_seen(&after, &k),
            Some(vs_img),
            "versions_seen restored cleanly"
        );
    }

    // --- 1c. Both sides hold distinct deletes -> exact merged versions_seen & delete mark ---
    {
        let k = RowKey::new(BS_PLAIN, b"del-both".to_vec());
        let rep_mk = mark_key_in(crate::TABLE_DELETE_MARK, &k);
        let (img_store, mut iwh) = new_store("f1-img-c");
        let mut vs_img = VersionsSeen::default();
        vs_img.record(id("a"), Moment(15));
        vs_img.deletes.insert(VersionId {
            machine: id("a"),
            moment: Moment(15),
        });
        land(
            &mut iwh,
            Batch::new()
                .put(crate::draft_in_form(
                    rep_mk.clone(),
                    crate::KIND_DELETE_MARK,
                    place(),
                    &DeleteMark {
                        at: Moment(15),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&k, place(), &vs_img)),
            &mk_stamp("a", 15),
        );
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(16),
        )
        .expect("image");

        let (live_store, mut lwh) = new_store("f1-live-c");
        let mut vs_live = VersionsSeen::default();
        vs_live.record(id("b"), Moment(20));
        vs_live.deletes.insert(VersionId {
            machine: id("b"),
            moment: Moment(20),
        });
        land(
            &mut lwh,
            Batch::new()
                .put(crate::draft_in_form(
                    rep_mk.clone(),
                    crate::KIND_DELETE_MARK,
                    place(),
                    &DeleteMark {
                        at: Moment(20),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&k, place(), &vs_live)),
            &mk_stamp("b", 20),
        );

        let restored = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect("merged deletes must succeed");
        lwh.apply(restored.into_change(&mk_stamp("b", 30)))
            .expect("applies");
        let after = live_store.snapshot();
        assert!(after.get(&k).is_none());
        assert!(after.get(&rep_mk).is_some());
        let merged = read_seen(&after, &k).expect("merged versions_seen");
        assert_eq!(merged.seen.get(&id("a")), Some(&Moment(15)));
        assert_eq!(merged.seen.get(&id("b")), Some(&Moment(20)));
        assert_eq!(
            merged.deletes,
            BTreeSet::from([
                VersionId {
                    machine: id("a"),
                    moment: Moment(15),
                },
                VersionId {
                    machine: id("b"),
                    moment: Moment(20),
                },
            ])
        );
    }

    // --- 1d. Legacy Mark::Deleted { kind: None } on a BothStand Entity with versions_seen ---
    {
        let ekey = entity_key(EntityId::of(&[b"legacy-del-entity"]));
        let mem_mk = mark_key_of(&ekey);
        let (img_store, mut iwh) = new_store("f1-img-d");
        let mut vs_img = VersionsSeen::default();
        vs_img.record(id("a"), Moment(18));
        vs_img.deletes.insert(VersionId {
            machine: id("a"),
            moment: Moment(18),
        });
        land(
            &mut iwh,
            Batch::new()
                .put(Draft::of(
                    mem_mk.clone(),
                    MEM_KIND_DELETE_MARK,
                    place(),
                    &Mark::Deleted {
                        at: Moment(18),
                        by_retention: false,
                        parts: Vec::new(),
                        kind: None,
                    },
                ))
                .put(seen_draft(&ekey, place(), &vs_img)),
            &mk_stamp("a", 18),
        );
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(19),
        )
        .expect("image");

        let (live_store, mut lwh) = new_store("f1-live-d");
        let restored = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect("legacy Mark::Deleted with kept_kind == None must resolve via BothStand table");
        lwh.apply(restored.into_change(&mk_stamp("b", 30)))
            .expect("applies");
        let after = live_store.snapshot();
        assert!(after.get(&ekey).is_none());
        assert!(after.get(&mem_mk).is_some());
        assert_eq!(read_seen(&after, &ekey), Some(vs_img));
    }

    // --- 1e. OverLive::Refuse & unknown table MUST still refuse with RESTORE_REFUSED ---
    for table in [BS_REFUSE_PLAIN, UNKNOWN_TABLE] {
        let k = RowKey::new(table.clone(), b"must-refuse".to_vec());
        let rep_mk = mark_key_in(crate::TABLE_DELETE_MARK, &k);
        let (img_store, mut iwh) = new_store(&format!("f1-refuse-img-{}", table.as_str()));
        let mut vs_img = VersionsSeen::default();
        vs_img.record(id("a"), Moment(15));
        vs_img.deletes.insert(VersionId {
            machine: id("a"),
            moment: Moment(15),
        });
        land(
            &mut iwh,
            Batch::new()
                .put(crate::draft_in_form(
                    rep_mk,
                    crate::KIND_DELETE_MARK,
                    place(),
                    &DeleteMark {
                        at: Moment(15),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&k, place(), &vs_img)),
            &mk_stamp("a", 15),
        );
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(16),
        )
        .expect("image");
        let (live_store, _lwh) = new_store(&format!("f1-refuse-live-{}", table.as_str()));
        let err = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect_err("OverLive::Refuse / unknown kind must still refuse restore");
        assert_eq!(err.word, words::RESTORE_REFUSED);
    }
}

/// Finding 2: when a live vault already observed a delete and settled a `BothStand` row back
/// alive, restoring an older image or approving a retained archive holding the stale delete mark
/// MUST leave the live row alive with NO stale `Mark::Deleted` or `TABLE_DELETE_MARK` written
/// back, for both Entity/Claim and plain-table `BothStand` kinds, while genuine `Mark::Erased`
/// marks still erase the target, its `version_beside` rows, and its metadata.
#[test]
fn restore_and_approve_retained_skip_stale_both_stand_delete_marks_and_keep_erases() {
    use crate::merge::DeleteMark;
    use crate::unit::mark_key_in;
    use crate::versions_beside::{
        VersionId, VersionsSeen, read_beside, read_seen, seen_draft, seen_key, version_beside_row,
    };
    use core_memory::shapes::{
        KIND_DELETE_MARK as MEM_KIND_DELETE_MARK, KIND_ERASE_MARK, KIND_LINEAGE,
    };
    use core_memory::{
        Lineage, Mark, PresenceState, entity_key, holders_key, lineage_key, mark_key_of,
    };
    use core_rows::memory::{Holder, Holders, KIND_HOLDERS, TABLE_ENTITY};
    use core_rows::store::Row;

    const BS_PLAIN: Name = Name::new("test.bs_stale_plain");
    const BS_ENTITY: Name = Name::new("test.bs_stale_entity");

    let mut kinds = kinds_here();
    kinds.extend(crate::kinds());
    kinds.push(KindDecl::new(BS_PLAIN, BS_PLAIN, Shape::Table).both_stand());
    kinds.push(
        KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None }).both_stand(),
    );

    let mk_stamp = |m: &str, when: u64| Stamp {
        who: id("owner"),
        when: Moment(when),
        basis: id(&format!("act-f2-{m}-{when}")),
        machine: id(m),
    };
    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &custody,
        now: Moment(100),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let fkey = FileKey::generate();

    let ekey = entity_key(EntityId::of(&[b"settled-alive-entity"]));
    let emk = mark_key_of(&ekey);
    let pkey = RowKey::new(BS_PLAIN, b"settled-alive-plain".to_vec());
    let pmk = mark_key_in(crate::TABLE_DELETE_MARK, &pkey);
    let erased_key = entity_key(EntityId::of(&[b"genuinely-erased-entity"]));
    let erased_mk = mark_key_of(&erased_key);

    // Live settled-alive versions_seen: observed A's delete at 15, settled back alive on B.
    // Plain-table live row has stamp moment 12 < delete mark moment 15 so even a by_stamp mark
    // would delete it if mistakenly routed through `take_mark_of_copy`.
    let mut settled_vs_ent = VersionsSeen::default();
    settled_vs_ent.record(id("a"), Moment(15));
    settled_vs_ent.record(id("b"), Moment(30));
    let mut settled_vs_plain = VersionsSeen::default();
    settled_vs_plain.record(id("a"), Moment(15));
    settled_vs_plain.record(id("b"), Moment(12));

    let ent_alive_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "alive-again")).unwrap();
    let erased_body = postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "must-be-erased")).unwrap();
    let erased_beside_row = Row::new(
        BS_ENTITY,
        place(),
        mk_stamp("c", 8),
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "beside-must-go")).unwrap(),
    );
    let (erased_vb_key, erased_vb_outer) = version_beside_row(&erased_key, &erased_beside_row);
    let mut erased_vs = VersionsSeen::default();
    erased_vs.record(id("b"), Moment(10));
    erased_vs.record(id("c"), Moment(8));

    let mut del_vs = VersionsSeen::default();
    del_vs.record(id("a"), Moment(15));
    del_vs.deletes.insert(VersionId {
        machine: id("a"),
        moment: Moment(15),
    });

    let setup_live = |name: &str| {
        let (store, mut wh) = new_store(name);
        land(
            &mut wh,
            Batch::new()
                .put(Draft::new(
                    ekey.clone(),
                    BS_ENTITY,
                    place(),
                    ent_alive_body.clone(),
                ))
                .put(seen_draft(&ekey, place(), &settled_vs_ent)),
            &mk_stamp("b", 30),
        );
        land(
            &mut wh,
            Batch::new()
                .put(Draft::new(
                    pkey.clone(),
                    BS_PLAIN,
                    place(),
                    b"plain-settled-alive".to_vec(),
                ))
                .put(seen_draft(&pkey, place(), &settled_vs_plain)),
            &mk_stamp("b", 12),
        );
        land(
            &mut wh,
            Batch::new()
                .put(Draft::new(
                    erased_key.clone(),
                    BS_ENTITY,
                    place(),
                    erased_body.clone(),
                ))
                .put(seen_draft(&erased_key, place(), &erased_vs)),
            &mk_stamp("b", 10),
        );
        land(
            &mut wh,
            Batch::new()
                .put(Draft::new(
                    erased_vb_key.clone(),
                    erased_vb_outer.kind.clone(),
                    erased_vb_outer.place,
                    erased_vb_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&erased_vb_key),
                    KIND_LINEAGE,
                    place(),
                    &Lineage::default(),
                ))
                .put(Draft::of(
                    holders_key(&erased_vb_key),
                    KIND_HOLDERS,
                    place(),
                    &Holders {
                        named: vec![Holder::Person(id("owner"))],
                    },
                )),
            &mk_stamp("c", 8),
        );
        (store, wh)
    };

    let populate_older_copy = |wh: &mut WriteHandle| {
        land(
            wh,
            Batch::new()
                .put(Draft::of(
                    emk.clone(),
                    MEM_KIND_DELETE_MARK,
                    place(),
                    &Mark::Deleted {
                        at: Moment(15),
                        by_retention: false,
                        parts: Vec::new(),
                        kind: Some(BS_ENTITY),
                    },
                ))
                .put(seen_draft(&ekey, place(), &del_vs))
                .put(crate::draft_in_form(
                    pmk.clone(),
                    crate::KIND_DELETE_MARK,
                    place(),
                    &DeleteMark {
                        at: Moment(15),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&pkey, place(), &del_vs)),
            &mk_stamp("a", 15),
        );
        land(
            wh,
            Batch::new().put(Draft::of(
                erased_mk.clone(),
                KIND_ERASE_MARK,
                place(),
                &Mark::Erased {
                    at: Moment(40),
                    case: erased_key.clone(),
                    stage: PresenceState::ErasedCompleteOnMachine,
                    detail: None,
                    kind: Some(BS_ENTITY),
                },
            )),
            &mk_stamp("a", 40),
        );
    };

    // --- 2a. restore_over_live ---
    {
        let (live_store, mut lwh) = setup_live("f2-img-live");
        let (img_store, mut iwh) = new_store("f2-img-old");
        populate_older_copy(&mut iwh);
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(41),
        )
        .expect("image");

        let restored = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect("restore succeeds");
        lwh.apply(restored.into_change(&mk_stamp("b", 50)))
            .expect("restore applies");
        let after = live_store.snapshot();

        assert_eq!(
            after.get(&ekey).map(|r| r.body),
            Some(ent_alive_body.clone()),
            "restore: settled-alive BothStand Entity must stay alive"
        );
        assert!(
            after.get(&emk).is_none(),
            "restore: stale Mark::Deleted must NOT be written back"
        );
        assert_eq!(
            read_seen(&after, &ekey).map(|v| v.deletes),
            Some(BTreeSet::new())
        );

        assert_eq!(
            after.get(&pkey).map(|r| r.body),
            Some(b"plain-settled-alive".to_vec()),
            "restore: settled-alive plain-table BothStand row must stay alive"
        );
        assert!(
            after.get(&pmk).is_none(),
            "restore: stale TABLE_DELETE_MARK must NOT be written back"
        );
        assert_eq!(
            read_seen(&after, &pkey).map(|v| v.deletes),
            Some(BTreeSet::new())
        );

        assert!(
            after.get(&erased_key).is_none(),
            "restore: erase took target"
        );
        assert!(
            after.get(&erased_mk).is_some(),
            "restore: erase mark stands"
        );
        assert!(
            read_beside(&after, &erased_key).is_empty(),
            "restore: erase removed version_beside"
        );
        assert!(
            after.get(&lineage_key(&erased_vb_key)).is_none()
                && after.get(&holders_key(&erased_vb_key)).is_none(),
            "restore: erase removed version_beside companions"
        );
        assert!(
            after.get(&seen_key(&erased_key)).is_none(),
            "restore: erase removed versions_seen"
        );
    }

    // --- 2b. approve_retained ---
    {
        let (live_store, mut lwh) = setup_live("f2-arch-live");
        let mut s = source();
        populate_older_copy(&mut s.wh);
        let out = TakeOut {
            kinds: &kinds,
            open_forms: &NoteForm,
            secrets: &[],
            secrets_not_opened: &[],
            attached: &[],
            fullness: Fullness::ProvedFull,
            at: Moment(45),
            by: id("owner"),
        };
        let archive = take_out(&s.store.snapshot(), &out, &s.ks, &s.owner)
            .expect("archive exports")
            .0;

        let nobody = BTreeSet::new();
        let cx = BringIn {
            kinds: &kinds,
            owner_keys: &nobody,
            now: Moment(46),
            by: id("owner"),
        };
        let brought = bring_in(&live_store.snapshot(), &archive, &cx).expect("retained");
        land(&mut lwh, brought.batch(), &mk_stamp("b", 46));
        let approved =
            approve_retained(&live_store.snapshot(), brought.report.brought_back, &kinds)
                .expect("approve retained");
        lwh.apply(approved.into_change(&mk_stamp("b", 47)))
            .expect("approved applies");
        let after = live_store.snapshot();

        assert_eq!(
            after.get(&ekey).map(|r| r.body),
            Some(ent_alive_body),
            "approve_retained: settled-alive BothStand Entity must stay alive"
        );
        assert!(
            after.get(&emk).is_none(),
            "approve_retained: stale Mark::Deleted must NOT be written back"
        );
        assert_eq!(
            read_seen(&after, &ekey).map(|v| v.deletes),
            Some(BTreeSet::new())
        );

        assert_eq!(
            after.get(&pkey).map(|r| r.body),
            Some(b"plain-settled-alive".to_vec()),
            "approve_retained: settled-alive plain-table BothStand row must stay alive"
        );
        assert!(
            after.get(&pmk).is_none(),
            "approve_retained: stale TABLE_DELETE_MARK must NOT be written back"
        );
        assert_eq!(
            read_seen(&after, &pkey).map(|v| v.deletes),
            Some(BTreeSet::new())
        );

        assert!(
            after.get(&erased_key).is_none(),
            "approve_retained: erase took target"
        );
        assert!(
            after.get(&erased_mk).is_some(),
            "approve_retained: erase mark stands"
        );
        assert!(
            read_beside(&after, &erased_key).is_empty(),
            "approve_retained: erase removed version_beside"
        );
        assert!(
            after.get(&lineage_key(&erased_vb_key)).is_none()
                && after.get(&holders_key(&erased_vb_key)).is_none(),
            "approve_retained: erase removed version_beside companions"
        );
        assert!(
            after.get(&seen_key(&erased_key)).is_none(),
            "approve_retained: erase removed versions_seen"
        );
    }
}

/// Finding 3 (SECURITY): `restore_opened` and `approve_retained` must isolate and migrate
/// `lineage_key` and `holders_key` with the specific `BothStand` version they belong to — never
/// unsealing a sealed version, leaking a seal onto an unsealed version, or swapping holders lists
/// across concurrent versions, in both winner directions and when a winning version has no
/// companions of its own.
#[test]
fn restore_and_approve_retained_isolate_and_migrate_both_stand_lineage_and_holders() {
    use crate::versions_beside::{VersionId, version_beside_key};
    use core_memory::shapes::KIND_LINEAGE;
    use core_memory::{Body, Lineage, SealCause, SourceMark, holders_key, lineage_key};
    use core_rows::memory::{Holder, Holders, KIND_HOLDERS, TABLE_RECORD};
    use core_rows::readers::Readers;

    const BS_DOC: Name = Name::new("test.bs_companion_doc");

    let mut kinds = kinds_here();
    kinds.extend(crate::kinds());
    kinds.push(KindDecl::new(BS_DOC, BS_DOC, Shape::Table).both_stand());

    let mk_stamp = |m: &str, who: &str, when: u64| Stamp {
        who: id(who),
        when: Moment(when),
        basis: id(&format!("act-f3-{m}-{who}-{when}")),
        machine: id(m),
    };
    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &custody,
        now: Moment(100),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let fkey = FileKey::generate();

    let secret_src = RowKey::by_id(TABLE_RECORD, id("secret-src"));
    let sealed_lin = Lineage {
        written_from: BTreeSet::from([secret_src.clone()]),
        sources: BTreeMap::from([(secret_src, SourceMark::Unknown)]),
        sealed: Some(SealCause::SourceRedacted),
        kept_levels: BTreeMap::new(),
    };
    let sealed_readers = Some(Readers::named([id("alice")]));
    let unsealed_lin = Lineage::default();
    let holders_alice = Holders {
        named: vec![Holder::Person(id("alice"))],
    };
    let holders_bob = Holders {
        named: vec![Holder::Person(id("bob"))],
    };

    let k_live_wins = RowKey::new(BS_DOC, b"live-wins".to_vec());
    let k_remote_wins = RowKey::new(BS_DOC, b"remote-wins".to_vec());
    let k_remote_clean_wins = RowKey::new(BS_DOC, b"remote-clean-wins".to_vec());

    let populate_live = |wh: &mut WriteHandle| {
        land(
            wh,
            Batch::new()
                .put(Draft::new(
                    k_live_wins.clone(),
                    BS_DOC,
                    place(),
                    b"live-sealed-a".to_vec(),
                ))
                .put(
                    Draft::of(
                        lineage_key(&k_live_wins),
                        KIND_LINEAGE,
                        place(),
                        &sealed_lin,
                    )
                    .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&k_live_wins),
                    KIND_HOLDERS,
                    place(),
                    &holders_alice,
                )),
            &mk_stamp("a", "alice", 30),
        );
        land(
            wh,
            Batch::new()
                .put(Draft::new(
                    k_remote_wins.clone(),
                    BS_DOC,
                    place(),
                    b"live-sealed-a2".to_vec(),
                ))
                .put(
                    Draft::of(
                        lineage_key(&k_remote_wins),
                        KIND_LINEAGE,
                        place(),
                        &sealed_lin,
                    )
                    .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&k_remote_wins),
                    KIND_HOLDERS,
                    place(),
                    &holders_alice,
                )),
            &mk_stamp("a", "alice", 10),
        );
        land(
            wh,
            Batch::new()
                .put(Draft::new(
                    k_remote_clean_wins.clone(),
                    BS_DOC,
                    place(),
                    b"live-sealed-a3".to_vec(),
                ))
                .put(
                    Draft::of(
                        lineage_key(&k_remote_clean_wins),
                        KIND_LINEAGE,
                        place(),
                        &sealed_lin,
                    )
                    .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&k_remote_clean_wins),
                    KIND_HOLDERS,
                    place(),
                    &holders_alice,
                )),
            &mk_stamp("a", "alice", 10),
        );
    };

    let populate_remote = |wh: &mut WriteHandle| {
        land(
            wh,
            Batch::new()
                .put(Draft::new(
                    k_live_wins.clone(),
                    BS_DOC,
                    place(),
                    b"remote-unsealed-b".to_vec(),
                ))
                .put(Draft::of(
                    lineage_key(&k_live_wins),
                    KIND_LINEAGE,
                    place(),
                    &unsealed_lin,
                ))
                .put(Draft::of(
                    holders_key(&k_live_wins),
                    KIND_HOLDERS,
                    place(),
                    &holders_bob,
                )),
            &mk_stamp("b", "bob", 20),
        );
        land(
            wh,
            Batch::new()
                .put(Draft::new(
                    k_remote_wins.clone(),
                    BS_DOC,
                    place(),
                    b"remote-unsealed-b2".to_vec(),
                ))
                .put(Draft::of(
                    lineage_key(&k_remote_wins),
                    KIND_LINEAGE,
                    place(),
                    &unsealed_lin,
                ))
                .put(Draft::of(
                    holders_key(&k_remote_wins),
                    KIND_HOLDERS,
                    place(),
                    &holders_bob,
                )),
            &mk_stamp("b", "bob", 25),
        );
        land(
            wh,
            Batch::new().put(Draft::new(
                k_remote_clean_wins.clone(),
                BS_DOC,
                place(),
                b"remote-bare-b3".to_vec(),
            )),
            &mk_stamp("b", "bob", 25),
        );
    };

    let assert_isolated = |label: &str, after: &dyn View| {
        assert_eq!(
            after.get(&k_live_wins).unwrap().body,
            b"live-sealed-a",
            "{label}: live wins at k_live_wins"
        );
        let lw_lin = after
            .get(&lineage_key(&k_live_wins))
            .expect("live winner keeps lineage");
        assert_eq!(
            lw_lin.read::<Lineage>(),
            Some(sealed_lin.clone()),
            "{label}: live winner MUST keep its exact sealed lineage"
        );
        assert_eq!(
            lw_lin.readers, sealed_readers,
            "{label}: live winner MUST keep its lineage readers floor"
        );
        assert_eq!(
            after
                .get(&holders_key(&k_live_wins))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_alice.clone()),
            "{label}: live winner MUST keep alice's holders list"
        );
        let vb_b = version_beside_key(
            &k_live_wins,
            VersionId {
                machine: id("b"),
                moment: Moment(20),
            },
        );
        assert!(after.get(&vb_b).is_some(), "{label}: remote moved to vb_b");
        let vb_b_lin = after
            .get(&lineage_key(&vb_b))
            .expect("migrated remote vb_b keeps its lineage");
        assert_eq!(
            vb_b_lin.read::<Lineage>(),
            Some(unsealed_lin.clone()),
            "{label}: remote vb_b keeps its unsealed lineage"
        );
        assert_eq!(vb_b_lin.readers, None);
        assert_eq!(
            after
                .get(&holders_key(&vb_b))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_bob.clone()),
            "{label}: remote vb_b keeps bob's holders list"
        );

        assert_eq!(
            after.get(&k_remote_wins).unwrap().body,
            b"remote-unsealed-b2",
            "{label}: remote wins at k_remote_wins"
        );
        let rw_lin = after
            .get(&lineage_key(&k_remote_wins))
            .expect("remote winner keeps its lineage");
        assert_eq!(
            rw_lin.read::<Lineage>(),
            Some(unsealed_lin.clone()),
            "{label}: remote winner keeps its unsealed lineage (no seal leak)"
        );
        assert_eq!(rw_lin.readers, None);
        assert_eq!(
            after
                .get(&holders_key(&k_remote_wins))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_bob.clone()),
            "{label}: remote winner keeps bob's holders list"
        );
        let vb_a = version_beside_key(
            &k_remote_wins,
            VersionId {
                machine: id("a"),
                moment: Moment(10),
            },
        );
        assert!(after.get(&vb_a).is_some(), "{label}: live moved to vb_a");
        let vb_a_lin = after
            .get(&lineage_key(&vb_a))
            .expect("migrated live vb_a MUST keep its sealed lineage");
        assert_eq!(
            vb_a_lin.read::<Lineage>(),
            Some(sealed_lin.clone()),
            "{label}: migrated live vb_a MUST stay sealed"
        );
        assert_eq!(
            vb_a_lin.readers, sealed_readers,
            "{label}: migrated live vb_a MUST keep its readers floor"
        );
        assert_eq!(
            after
                .get(&holders_key(&vb_a))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_alice.clone()),
            "{label}: migrated live vb_a MUST keep alice's holders list"
        );

        assert_eq!(
            after.get(&k_remote_clean_wins).unwrap().body,
            b"remote-bare-b3"
        );
        assert!(
            after.get(&lineage_key(&k_remote_clean_wins)).is_none(),
            "{label}: bare winner must NOT inherit old target's lineage"
        );
        assert!(
            after.get(&holders_key(&k_remote_clean_wins)).is_none(),
            "{label}: bare winner must NOT inherit old target's holders"
        );
        let vb_a3 = version_beside_key(
            &k_remote_clean_wins,
            VersionId {
                machine: id("a"),
                moment: Moment(10),
            },
        );
        let vb_a3_lin = after
            .get(&lineage_key(&vb_a3))
            .expect("migrated live vb_a3 MUST keep its sealed lineage");
        assert_eq!(vb_a3_lin.read::<Lineage>(), Some(sealed_lin.clone()));
        assert_eq!(vb_a3_lin.readers, sealed_readers);
        assert_eq!(
            after
                .get(&holders_key(&vb_a3))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_alice.clone())
        );
    };

    // --- 3a. restore_over_live ---
    {
        let (live_store, mut lwh) = new_store("f3-img-live");
        populate_live(&mut lwh);
        let (img_store, mut iwh) = new_store("f3-img-remote");
        populate_remote(&mut iwh);
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(40),
        )
        .expect("image");

        let restored = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect("restore succeeds");
        lwh.apply(restored.into_change(&mk_stamp("a", "owner", 50)))
            .expect("restore applies");
        assert_isolated("restore_over_live", &live_store.snapshot());
    }

    // --- 3b. approve_retained ---
    {
        let (live_store, mut lwh) = new_store("f3-arch-live");
        populate_live(&mut lwh);
        let mut s = source();
        populate_remote(&mut s.wh);
        let out = TakeOut {
            kinds: &kinds,
            open_forms: &NoteForm,
            secrets: &[],
            secrets_not_opened: &[],
            attached: &[],
            fullness: Fullness::ProvedFull,
            at: Moment(40),
            by: id("owner"),
        };
        let archive = take_out(&s.store.snapshot(), &out, &s.ks, &s.owner)
            .expect("archive exports")
            .0;

        let nobody = BTreeSet::new();
        let cx = BringIn {
            kinds: &kinds,
            owner_keys: &nobody,
            now: Moment(45),
            by: id("owner"),
        };
        let brought = bring_in(&live_store.snapshot(), &archive, &cx).expect("retained");
        land(&mut lwh, brought.batch(), &mk_stamp("a", "owner", 45));
        let approved =
            approve_retained(&live_store.snapshot(), brought.report.brought_back, &kinds)
                .expect("approve retained");
        lwh.apply(approved.into_change(&mk_stamp("a", "owner", 46)))
            .expect("approved applies");
        assert_isolated("approve_retained", &live_store.snapshot());
    }
}

/// Finding 1 (HOLD-3): `restore_opened` must gate writing the `BothStand` winner at `target` on
/// full `Row` inequality (`Some(win_row) != live.get(target)`), not `differs` (which ignores
/// `readers` and `stamp`), for both differing `readers` and differing `stamp` with identical body.
#[test]
fn restore_opened_uses_full_row_inequality_for_readers_and_stamp() {
    use crate::versions_beside::{
        VersionBeside, VersionId, read_beside, read_seen, version_beside_key,
    };
    use core_memory::shapes::KIND_LINEAGE;
    use core_memory::{Body, Lineage, SealCause, SourceMark, holders_key, lineage_key};
    use core_rows::memory::{Holder, Holders, KIND_HOLDERS, TABLE_RECORD};
    use core_rows::readers::Readers;

    const BS_ITEM: Name = Name::new("test.bs_full_row_eq");

    let mut kinds = kinds_here();
    kinds.extend(crate::kinds());
    kinds.push(KindDecl::new(BS_ITEM, BS_ITEM, Shape::Table).both_stand());

    let mk_stamp = |m: &str, who: &str, when: u64| Stamp {
        who: id(who),
        when: Moment(when),
        basis: id(&format!("act-h3-f1-{m}-{who}-{when}")),
        machine: id(m),
    };
    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &custody,
        now: Moment(100),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let fkey = FileKey::generate();

    let secret_src = RowKey::by_id(TABLE_RECORD, id("h3-f1-secret-src"));
    let sealed_lin = Lineage {
        written_from: BTreeSet::from([secret_src.clone()]),
        sources: BTreeMap::from([(secret_src, SourceMark::Unknown)]),
        sealed: Some(SealCause::SourceRedacted),
        kept_levels: BTreeMap::new(),
    };
    let unsealed_lin = Lineage::default();
    let holders_alice = Holders {
        named: vec![Holder::Person(id("alice"))],
    };
    let holders_bob = Holders {
        named: vec![Holder::Person(id("bob"))],
    };
    let readers_alice = Some(Readers::named([id("alice")]));
    let readers_bob = Some(Readers::named([id("bob")]));

    let k_readers = RowKey::new(BS_ITEM, b"same-body-diff-readers".to_vec());
    let k_stamp = RowKey::new(BS_ITEM, b"same-body-diff-stamp".to_vec());

    let stamp_a10 = mk_stamp("a", "alice", 10);
    let stamp_b20 = mk_stamp("b", "bob", 20);

    let (live_store, mut lwh) = new_store("h3-f1-live");
    land(
        &mut lwh,
        Batch::new()
            .put(Draft::new(
                k_readers.clone(),
                BS_ITEM,
                place(),
                b"shared-body".to_vec(),
            ))
            .put(Draft::of(
                lineage_key(&k_readers),
                KIND_LINEAGE,
                place(),
                &unsealed_lin,
            ))
            .put(Draft::of(
                holders_key(&k_readers),
                KIND_HOLDERS,
                place(),
                &holders_alice,
            ))
            .put(
                Draft::new(k_stamp.clone(), BS_ITEM, place(), b"dedup-body".to_vec())
                    .with_readers(readers_alice.clone()),
            )
            .put(Draft::of(
                lineage_key(&k_stamp),
                KIND_LINEAGE,
                place(),
                &unsealed_lin,
            ))
            .put(Draft::of(
                holders_key(&k_stamp),
                KIND_HOLDERS,
                place(),
                &holders_alice,
            )),
        &stamp_a10,
    );

    let (img_store, mut iwh) = new_store("h3-f1-img");
    land(
        &mut iwh,
        Batch::new()
            .put(
                Draft::new(k_readers.clone(), BS_ITEM, place(), b"shared-body".to_vec())
                    .with_readers(readers_bob.clone()),
            )
            .put(
                Draft::of(lineage_key(&k_readers), KIND_LINEAGE, place(), &sealed_lin)
                    .with_readers(readers_bob.clone()),
            )
            .put(Draft::of(
                holders_key(&k_readers),
                KIND_HOLDERS,
                place(),
                &holders_bob,
            ))
            .put(
                Draft::new(k_stamp.clone(), BS_ITEM, place(), b"dedup-body".to_vec())
                    .with_readers(readers_alice.clone()),
            )
            .put(
                Draft::of(lineage_key(&k_stamp), KIND_LINEAGE, place(), &sealed_lin)
                    .with_readers(readers_alice.clone()),
            )
            .put(Draft::of(
                holders_key(&k_stamp),
                KIND_HOLDERS,
                place(),
                &holders_bob,
            )),
        &stamp_b20,
    );

    let image = seal_image(
        &img_store.snapshot(),
        ImageForm::Backup,
        &kinds,
        &fkey,
        None,
        Moment(25),
    )
    .expect("image seals");

    let restored =
        restore_over_live(&live_store.snapshot(), &image, &fkey, &facts).expect("restore succeeds");
    lwh.apply(restored.into_change(&mk_stamp("a", "owner", 30)))
        .expect("restore applies");
    let after = live_store.snapshot();

    // (a) Differing readers: winner (b, 20) with readers=Some(bob) stands at target with b's
    //     sealed lineage & holders_bob; open (a, 10) moves cleanly into version_beside with a's
    //     unsealed lineage & holders_alice.
    let win_readers = after.get(&k_readers).expect("target stands");
    assert_eq!(win_readers.stamp, stamp_b20);
    assert_eq!(win_readers.readers, readers_bob);
    assert_eq!(win_readers.body, b"shared-body");
    let win_lin = after
        .get(&lineage_key(&k_readers))
        .expect("winner lineage stands");
    assert_eq!(win_lin.read::<Lineage>(), Some(sealed_lin.clone()));
    assert_eq!(win_lin.readers, readers_bob);
    assert_eq!(
        after
            .get(&holders_key(&k_readers))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_bob.clone())
    );

    let vb_a = version_beside_key(&k_readers, VersionId::of_stamp(&stamp_a10));
    let vb_a_outer = after
        .get(&vb_a)
        .expect("(a, 10) preserved in version_beside");
    assert_eq!(vb_a_outer.readers, None);
    let vb_a_body: VersionBeside = vb_a_outer.read_in_form().expect("version_beside decodes");
    assert_eq!(vb_a_body.row.stamp, stamp_a10);
    assert_eq!(vb_a_body.row.readers, None);
    assert_eq!(vb_a_body.row.body, b"shared-body");
    let vb_a_lin = after
        .get(&lineage_key(&vb_a))
        .expect("vb_a keeps a's unsealed lineage");
    assert_eq!(vb_a_lin.read::<Lineage>(), Some(unsealed_lin));
    assert_eq!(vb_a_lin.readers, None);
    assert_eq!(
        after
            .get(&holders_key(&vb_a))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_alice)
    );
    let vs_r = read_seen(&after, &k_readers).expect("versions_seen stands");
    assert_eq!(vs_r.seen.get(&id("a")), Some(&Moment(10)));
    assert_eq!(vs_r.seen.get(&id("b")), Some(&Moment(20)));

    // (b) Identical (kind, place, body, readers) with differing stamp: deduplicated to (b, 20),
    //     target holds exact stamp (b, 20) with b's sealed lineage & holders_bob, and no beside.
    assert!(
        read_beside(&after, &k_stamp).is_empty(),
        "identical content + readers deduplicates to one winner"
    );
    let win_stamp = after.get(&k_stamp).expect("dedup winner stands");
    assert_eq!(win_stamp.stamp, stamp_b20);
    assert_eq!(win_stamp.readers, readers_alice);
    assert_eq!(win_stamp.body, b"dedup-body");
    let win_stamp_lin = after
        .get(&lineage_key(&k_stamp))
        .expect("dedup winner lineage stands");
    assert_eq!(win_stamp_lin.read::<Lineage>(), Some(sealed_lin));
    assert_eq!(win_stamp_lin.readers, readers_alice);
    assert_eq!(
        after
            .get(&holders_key(&k_stamp))
            .and_then(|r| r.body::<Holders>()),
        Some(holders_bob)
    );
    let vs_s = read_seen(&after, &k_stamp).expect("versions_seen stands");
    assert_eq!(vs_s.seen.get(&id("a")), Some(&Moment(10)));
    assert_eq!(vs_s.seen.get(&id("b")), Some(&Moment(20)));
}

/// Finding 2 (HOLD-3): `restore_opened` and `approve_retained` must handle `BothStand` delete marks
/// symmetrically across `target`, `version_beside`, and `versions_seen` — never dropping `target`
/// via live `kept` while still absorbing `versions_seen` and older `version_beside` rows.
#[test]
fn restore_and_approve_retained_join_both_stand_deletes_symmetrically() {
    use crate::merge::DeleteMark;
    use crate::unit::mark_key_in;
    use crate::versions_beside::{
        VersionId, VersionsSeen, read_beside, read_seen, seen_draft, version_beside_key,
        version_beside_row,
    };
    use core_memory::shapes::{KIND_DELETE_MARK as MEM_KIND_DELETE_MARK, KIND_LINEAGE};
    use core_memory::{
        Body, Lineage, Mark, SealCause, SourceMark, entity_key, holders_key, lineage_key,
        mark_key_of,
    };
    use core_rows::memory::{Holder, Holders, KIND_HOLDERS, TABLE_ENTITY, TABLE_RECORD};
    use core_rows::readers::Readers;
    use core_rows::store::Row;

    const BS_ENTITY: Name = Name::new("test.bs_sym_entity");
    const BS_PLAIN: Name = Name::new("test.bs_sym_plain");

    let mut kinds = kinds_here();
    kinds.extend(crate::kinds());
    kinds.push(
        KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None }).both_stand(),
    );
    kinds.push(KindDecl::new(BS_PLAIN, BS_PLAIN, Shape::Table).both_stand());

    let mk_stamp = |m: &str, who: &str, when: u64| Stamp {
        who: id(who),
        when: Moment(when),
        basis: id(&format!("act-h3-f2-{m}-{who}-{when}")),
        machine: id(m),
    };
    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &custody,
        now: Moment(100),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let fkey = FileKey::generate();

    let secret_src = RowKey::by_id(TABLE_RECORD, id("h3-f2-secret"));
    let sealed_lin = Lineage {
        written_from: BTreeSet::from([secret_src.clone()]),
        sources: BTreeMap::from([(secret_src, SourceMark::Unknown)]),
        sealed: Some(SealCause::SourceRedacted),
        kept_levels: BTreeMap::new(),
    };
    let unsealed_lin = Lineage::default();
    let sealed_readers = Some(Readers::named([id("alice")]));
    let holders_alice = Holders {
        named: vec![Holder::Person(id("alice"))],
    };
    let holders_carol = Holders {
        named: vec![Holder::Person(id("carol"))],
    };

    let ekey_solo = entity_key(EntityId::of(&[b"h3-f2-ent-solo"]));
    let ekey_with_vb = entity_key(EntityId::of(&[b"h3-f2-ent-with-vb"]));
    let pkey_del = RowKey::new(BS_PLAIN, b"h3-f2-plain-del".to_vec());

    let s_b15 = mk_stamp("b", "owner", 15);
    let s_b20 = mk_stamp("b", "owner", 20);
    let s_a30 = mk_stamp("a", "alice", 30);
    let s_c25 = mk_stamp("c", "carol", 25);
    let s_a15 = mk_stamp("a", "alice", 15);
    let s_c10 = mk_stamp("c", "carol", 10);

    let ent_solo_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "settled-alive-solo")).unwrap();
    let ent_win_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "settled-alive-winner")).unwrap();
    let ent_vb_body =
        postcard::to_allocvec(&EntityBody::new(BS_ENTITY, "concurrent-older-c")).unwrap();

    let v_ent_c25 = Row::new(BS_ENTITY, place(), s_c25, ent_vb_body);
    let (vb_ent_c25_key, vb_ent_c25_outer) = version_beside_row(&ekey_with_vb, &v_ent_c25);

    let v_plain_c10 = Row::new(BS_PLAIN, place(), s_c10, b"older-plain-c10".to_vec());
    let (vb_plain_c10_key, vb_plain_c10_outer) = version_beside_row(&pkey_del, &v_plain_c10);

    let populate_live = |wh: &mut WriteHandle| {
        let mut del_b15 = VersionsSeen::default();
        del_b15.record(id("b"), Moment(15));
        del_b15.deletes.insert(VersionId::of_stamp(&s_b15));
        land(
            wh,
            Batch::new()
                .put(Draft::of(
                    mark_key_of(&ekey_solo),
                    MEM_KIND_DELETE_MARK,
                    place(),
                    &Mark::Deleted {
                        at: Moment(15),
                        by_retention: false,
                        parts: Vec::new(),
                        kind: Some(BS_ENTITY),
                    },
                ))
                .put(seen_draft(&ekey_solo, place(), &del_b15))
                .put(Draft::of(
                    mark_key_of(&ekey_with_vb),
                    MEM_KIND_DELETE_MARK,
                    place(),
                    &Mark::Deleted {
                        at: Moment(15),
                        by_retention: false,
                        parts: Vec::new(),
                        kind: Some(BS_ENTITY),
                    },
                ))
                .put(seen_draft(&ekey_with_vb, place(), &del_b15)),
            &s_b15,
        );

        let mut del_b20 = VersionsSeen::default();
        del_b20.record(id("b"), Moment(20));
        del_b20.deletes.insert(VersionId::of_stamp(&s_b20));
        land(
            wh,
            Batch::new()
                .put(crate::draft_in_form(
                    mark_key_in(crate::TABLE_DELETE_MARK, &pkey_del),
                    crate::KIND_DELETE_MARK,
                    place(),
                    &DeleteMark {
                        at: Moment(20),
                        by_stamp: true,
                    },
                ))
                .put(seen_draft(&pkey_del, place(), &del_b20)),
            &s_b20,
        );
    };

    let populate_copy = |wh: &mut WriteHandle| {
        // (1) ekey_solo: settled alive at (a, 30) after seeing (b, 15), no version_beside.
        let mut vs_solo = VersionsSeen::default();
        vs_solo.record(id("a"), Moment(30));
        vs_solo.record(id("b"), Moment(15));

        // (2) ekey_with_vb: settled alive at (a, 30) after seeing (b, 15), plus older concurrent
        //     version_beside (c, 25).
        let mut vs_with_vb = VersionsSeen::default();
        vs_with_vb.record(id("a"), Moment(30));
        vs_with_vb.record(id("b"), Moment(15));
        vs_with_vb.record(id("c"), Moment(25));

        land(
            wh,
            Batch::new()
                .put(Draft::new(
                    ekey_solo.clone(),
                    BS_ENTITY,
                    place(),
                    ent_solo_body.clone(),
                ))
                .put(
                    Draft::of(lineage_key(&ekey_solo), KIND_LINEAGE, place(), &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&ekey_solo),
                    KIND_HOLDERS,
                    place(),
                    &holders_alice,
                ))
                .put(seen_draft(&ekey_solo, place(), &vs_solo))
                .put(Draft::new(
                    ekey_with_vb.clone(),
                    BS_ENTITY,
                    place(),
                    ent_win_body.clone(),
                ))
                .put(
                    Draft::of(
                        lineage_key(&ekey_with_vb),
                        KIND_LINEAGE,
                        place(),
                        &sealed_lin,
                    )
                    .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&ekey_with_vb),
                    KIND_HOLDERS,
                    place(),
                    &holders_alice,
                ))
                .put(seen_draft(&ekey_with_vb, place(), &vs_with_vb)),
            &s_a30,
        );
        land(
            wh,
            Batch::new()
                .put(Draft::new(
                    vb_ent_c25_key.clone(),
                    vb_ent_c25_outer.kind.clone(),
                    vb_ent_c25_outer.place,
                    vb_ent_c25_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&vb_ent_c25_key),
                    KIND_LINEAGE,
                    place(),
                    &unsealed_lin,
                ))
                .put(Draft::of(
                    holders_key(&vb_ent_c25_key),
                    KIND_HOLDERS,
                    place(),
                    &holders_carol,
                )),
            &s_c25,
        );

        // (3) pkey_del: unseen concurrent (a, 15) at target + older (c, 10) in version_beside.
        let mut vs_plain = VersionsSeen::default();
        vs_plain.record(id("a"), Moment(15));
        vs_plain.record(id("c"), Moment(10));
        land(
            wh,
            Batch::new()
                .put(Draft::new(
                    pkey_del.clone(),
                    BS_PLAIN,
                    place(),
                    b"concurrent-plain-a15".to_vec(),
                ))
                .put(
                    Draft::of(lineage_key(&pkey_del), KIND_LINEAGE, place(), &sealed_lin)
                        .with_readers(sealed_readers.clone()),
                )
                .put(Draft::of(
                    holders_key(&pkey_del),
                    KIND_HOLDERS,
                    place(),
                    &holders_alice,
                ))
                .put(seen_draft(&pkey_del, place(), &vs_plain)),
            &s_a15,
        );
        land(
            wh,
            Batch::new()
                .put(Draft::new(
                    vb_plain_c10_key.clone(),
                    vb_plain_c10_outer.kind.clone(),
                    vb_plain_c10_outer.place,
                    vb_plain_c10_outer.body.clone(),
                ))
                .put(Draft::of(
                    lineage_key(&vb_plain_c10_key),
                    KIND_LINEAGE,
                    place(),
                    &unsealed_lin,
                ))
                .put(Draft::of(
                    holders_key(&vb_plain_c10_key),
                    KIND_HOLDERS,
                    place(),
                    &holders_carol,
                )),
            &s_c10,
        );
    };

    let assert_converged = |label: &str, after: &dyn View| {
        // (1) ekey_solo: settled-alive (a, 30) stands cleanly, Mark::Deleted lifted, no contradiction.
        let solo = after
            .get(&ekey_solo)
            .unwrap_or_else(|| panic!("{label}: settled-alive solo entity must stand"));
        assert_eq!(solo.stamp, s_a30, "{label}: solo stamp");
        assert_eq!(solo.body, ent_solo_body, "{label}: solo body");
        assert!(
            after.get(&mark_key_of(&ekey_solo)).is_none(),
            "{label}: stale Mark::Deleted must be lifted for solo entity"
        );
        assert!(
            read_beside(after, &ekey_solo).is_empty(),
            "{label}: no beside for solo entity"
        );
        let solo_lin = after
            .get(&lineage_key(&ekey_solo))
            .expect("solo lineage stands");
        assert_eq!(solo_lin.read::<Lineage>(), Some(sealed_lin.clone()));
        assert_eq!(solo_lin.readers, sealed_readers);
        assert_eq!(
            after
                .get(&holders_key(&ekey_solo))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_alice.clone())
        );
        let solo_vs = read_seen(after, &ekey_solo).expect("solo versions_seen stands");
        assert_eq!(solo_vs.seen.get(&id("a")), Some(&Moment(30)));
        assert_eq!(solo_vs.seen.get(&id("b")), Some(&Moment(15)));
        assert!(solo_vs.deletes.is_empty());

        // (2) ekey_with_vb: true winner (a, 30) stands at target (NOT loser (c, 25)),
        //     Mark::Deleted lifted, and (c, 25) remains in version_beside with its own companions.
        let win = after
            .get(&ekey_with_vb)
            .unwrap_or_else(|| panic!("{label}: settled-alive winner must stand"));
        assert_eq!(
            win.stamp, s_a30,
            "{label}: winner (a, 30) must stand, not loser (c, 25)"
        );
        assert_eq!(win.body, ent_win_body, "{label}: winner body");
        assert!(
            after.get(&mark_key_of(&ekey_with_vb)).is_none(),
            "{label}: stale Mark::Deleted must be lifted for entity with beside"
        );
        let win_lin = after
            .get(&lineage_key(&ekey_with_vb))
            .expect("winner lineage stands");
        assert_eq!(win_lin.read::<Lineage>(), Some(sealed_lin.clone()));
        assert_eq!(win_lin.readers, sealed_readers);
        assert_eq!(
            after
                .get(&holders_key(&ekey_with_vb))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_alice.clone())
        );
        let beside_ent = read_beside(after, &ekey_with_vb);
        assert_eq!(beside_ent.len(), 1, "{label}: only (c, 25) stands beside");
        assert_eq!(beside_ent[0].1, VersionId::of_stamp(&s_c25));
        assert_eq!(
            after
                .get(&lineage_key(&vb_ent_c25_key))
                .and_then(|r| r.read::<Lineage>()),
            Some(unsealed_lin.clone())
        );
        assert_eq!(
            after
                .get(&holders_key(&vb_ent_c25_key))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_carol.clone())
        );
        let with_vb_vs = read_seen(after, &ekey_with_vb).expect("versions_seen stands");
        assert_eq!(with_vb_vs.seen.get(&id("a")), Some(&Moment(30)));
        assert_eq!(with_vb_vs.seen.get(&id("b")), Some(&Moment(15)));
        assert_eq!(with_vb_vs.seen.get(&id("c")), Some(&Moment(25)));
        assert!(with_vb_vs.deletes.is_empty());

        // (3) pkey_del: TABLE_DELETE_MARK at t=20 still outranks (target absent), while BOTH
        //     unseen concurrent (a, 15) and (c, 10) stand symmetrically in version_beside with
        //     their isolated companions and matching versions_seen.
        assert!(
            after.get(&pkey_del).is_none(),
            "{label}: TABLE_DELETE_MARK at t=20 keeps plain target deleted"
        );
        assert!(
            after
                .get(&mark_key_in(crate::TABLE_DELETE_MARK, &pkey_del))
                .is_some(),
            "{label}: TABLE_DELETE_MARK stands"
        );
        let beside_plain = read_beside(after, &pkey_del);
        let beside_ids: BTreeSet<VersionId> = beside_plain.iter().map(|(_, vid, _)| *vid).collect();
        assert_eq!(
            beside_ids,
            BTreeSet::from([VersionId::of_stamp(&s_a15), VersionId::of_stamp(&s_c10)]),
            "{label}: BOTH unseen concurrent (a, 15) and (c, 10) must stand symmetrically beside delete"
        );
        let vb_plain_a15_key = version_beside_key(&pkey_del, VersionId::of_stamp(&s_a15));
        let vb_a15_lin = after
            .get(&lineage_key(&vb_plain_a15_key))
            .expect("migrated (a, 15) keeps sealed lineage");
        assert_eq!(vb_a15_lin.read::<Lineage>(), Some(sealed_lin.clone()));
        assert_eq!(vb_a15_lin.readers, sealed_readers);
        assert_eq!(
            after
                .get(&holders_key(&vb_plain_a15_key))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_alice.clone())
        );
        assert_eq!(
            after
                .get(&lineage_key(&vb_plain_c10_key))
                .and_then(|r| r.read::<Lineage>()),
            Some(unsealed_lin.clone())
        );
        assert_eq!(
            after
                .get(&holders_key(&vb_plain_c10_key))
                .and_then(|r| r.body::<Holders>()),
            Some(holders_carol.clone())
        );
        let plain_vs = read_seen(after, &pkey_del).expect("plain versions_seen stands");
        assert_eq!(plain_vs.seen.get(&id("a")), Some(&Moment(15)));
        assert_eq!(plain_vs.seen.get(&id("b")), Some(&Moment(20)));
        assert_eq!(plain_vs.seen.get(&id("c")), Some(&Moment(10)));
        assert_eq!(
            plain_vs.deletes,
            BTreeSet::from([VersionId::of_stamp(&s_b20)])
        );
    };

    // --- 2a. restore_over_live ---
    {
        let (live_store, mut lwh) = new_store("h3-f2-img-live");
        populate_live(&mut lwh);
        let (img_store, mut iwh) = new_store("h3-f2-img-copy");
        populate_copy(&mut iwh);
        let image = seal_image(
            &img_store.snapshot(),
            ImageForm::Backup,
            &kinds,
            &fkey,
            None,
            Moment(40),
        )
        .expect("image seals");
        let restored = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
            .expect("restore succeeds");
        lwh.apply(restored.into_change(&mk_stamp("b", "owner", 50)))
            .expect("restore applies");
        assert_converged("restore_over_live", &live_store.snapshot());
    }

    // --- 2b. approve_retained ---
    {
        let (live_store, mut lwh) = new_store("h3-f2-arch-live");
        populate_live(&mut lwh);
        let mut s = source();
        populate_copy(&mut s.wh);
        let out = TakeOut {
            kinds: &kinds,
            open_forms: &NoteForm,
            secrets: &[],
            secrets_not_opened: &[],
            attached: &[],
            fullness: Fullness::ProvedFull,
            at: Moment(40),
            by: id("owner"),
        };
        let archive = take_out(&s.store.snapshot(), &out, &s.ks, &s.owner)
            .expect("archive exports")
            .0;
        let nobody = BTreeSet::new();
        let cx = BringIn {
            kinds: &kinds,
            owner_keys: &nobody,
            now: Moment(45),
            by: id("owner"),
        };
        let brought = bring_in(&live_store.snapshot(), &archive, &cx).expect("retained");
        land(&mut lwh, brought.batch(), &mk_stamp("b", "owner", 45));
        let approved =
            approve_retained(&live_store.snapshot(), brought.report.brought_back, &kinds)
                .expect("approve_retained succeeds");
        lwh.apply(approved.into_change(&mk_stamp("b", "owner", 46)))
            .expect("approved applies");
        assert_converged("approve_retained", &live_store.snapshot());
    }
}

/// Finding 3 (HOLD-3): `resolve_both_stand_decl` must inspect `imaged` and `live` `Mark::Deleted`
/// `kept_kind()` independently and fail closed (`None`) whenever `live` names an `OverLive::Refuse`,
/// non-`BothStand`, unknown, or conflicting kind — never letting an imaged `Mark::Deleted { kind: None }`
/// mask `live`'s explicit kind and fall through to `bs_decls`.
#[test]
fn resolve_both_stand_decl_never_lets_imaged_none_kind_mask_live_refuse_kind() {
    use crate::versions_beside::{VersionId, VersionsSeen, seen_draft};
    use core_memory::shapes::KIND_DELETE_MARK as MEM_KIND_DELETE_MARK;
    use core_memory::{Mark, entity_key, mark_key_of};
    use core_rows::memory::TABLE_ENTITY;
    use core_rows::store::Row;

    const BS_ENTITY: Name = Name::new("test.bs_shared_ent");
    const BS_ENTITY_2: Name = Name::new("test.bs_shared_ent_2");
    const REFUSE_ENTITY: Name = Name::new("test.refuse_shared_ent");
    const BS_REFUSE_ENTITY: Name = Name::new("test.bs_refuse_shared_ent");
    const UNKNOWN_ENTITY: Name = Name::new("test.unknown_shared_ent");

    let mut kinds = kinds_here();
    kinds.extend(crate::kinds());
    kinds.push(
        KindDecl::new(BS_ENTITY, TABLE_ENTITY, Shape::Entity { document: None }).both_stand(),
    );
    let mut refuse_ent = KindDecl::new(
        REFUSE_ENTITY,
        TABLE_ENTITY,
        Shape::Entity { document: None },
    );
    refuse_ent.over_live = OverLive::Refuse;
    kinds.push(refuse_ent);

    let ekey = entity_key(EntityId::of(&[b"h3-f3-masked-entity"]));
    let mem_mk = mark_key_of(&ekey);
    let mk_stamp = |m: &str, when: u64| Stamp {
        who: id("owner"),
        when: Moment(when),
        basis: id(&format!("act-h3-f3-{m}-{when}")),
        machine: id(m),
    };
    let mark_row = |kind: Option<Name>, s: Stamp| {
        let d = Draft::of(
            mem_mk.clone(),
            MEM_KIND_DELETE_MARK,
            place(),
            &Mark::Deleted {
                at: s.when,
                by_retention: false,
                parts: Vec::new(),
                kind,
            },
        );
        Row::new(d.kind, d.place, s, d.body)
    };

    // Direct unit checks on `resolve_both_stand_decl`:
    let empty_vb: BTreeSet<RowKey> = BTreeSet::new();
    let imaged = BTreeMap::from([(mem_mk.clone(), mark_row(None, mk_stamp("a", 15)))]);

    // 1. Live has explicit OverLive::Refuse (non-BothStand) kind on shared TABLE_ENTITY alongside
    //    BS_ENTITY (BothStand, OverLive::Content): MUST fail closed to None.
    let live_refuse = BTreeMap::from([(
        mem_mk.clone(),
        mark_row(Some(REFUSE_ENTITY), mk_stamp("b", 20)),
    )]);
    assert_eq!(
        super::image::resolve_both_stand_decl(
            &kinds,
            &ekey,
            &live_refuse,
            &imaged,
            &empty_vb,
            &mem_mk,
        ),
        (None, None),
        "imaged Mark::Deleted {{ kind: None }} MUST NOT mask live OverLive::Refuse kind"
    );

    // 2. Live has explicit unknown kind: MUST fail closed to None.
    let live_unknown = BTreeMap::from([(
        mem_mk.clone(),
        mark_row(Some(UNKNOWN_ENTITY), mk_stamp("b", 20)),
    )]);
    assert_eq!(
        super::image::resolve_both_stand_decl(
            &kinds,
            &ekey,
            &live_unknown,
            &imaged,
            &empty_vb,
            &mem_mk,
        ),
        (None, None),
        "imaged Mark::Deleted {{ kind: None }} MUST NOT mask live unknown kind"
    );

    // 3. Live has explicit BothStand + OverLive::Refuse kind: MUST fail closed to None.
    let mut kinds_with_bs_refuse = kinds.clone();
    let mut bs_refuse = KindDecl::new(
        BS_REFUSE_ENTITY,
        TABLE_ENTITY,
        Shape::Entity { document: None },
    )
    .both_stand();
    bs_refuse.over_live = OverLive::Refuse;
    kinds_with_bs_refuse.push(bs_refuse);
    let live_bs_refuse = BTreeMap::from([(
        mem_mk.clone(),
        mark_row(Some(BS_REFUSE_ENTITY), mk_stamp("b", 20)),
    )]);
    assert_eq!(
        super::image::resolve_both_stand_decl(
            &kinds_with_bs_refuse,
            &ekey,
            &live_bs_refuse,
            &imaged,
            &empty_vb,
            &mem_mk,
        ),
        (None, None),
        "imaged Mark::Deleted {{ kind: None }} MUST NOT mask live BothStand OverLive::Refuse kind"
    );

    // 4. Imaged and live both carry explicit kinds that disagree: MUST fail closed to None.
    let mut kinds_two_bs = kinds.clone();
    kinds_two_bs.push(
        KindDecl::new(BS_ENTITY_2, TABLE_ENTITY, Shape::Entity { document: None }).both_stand(),
    );
    let imaged_k1 =
        BTreeMap::from([(mem_mk.clone(), mark_row(Some(BS_ENTITY), mk_stamp("a", 15)))]);
    let live_k2 = BTreeMap::from([(
        mem_mk.clone(),
        mark_row(Some(BS_ENTITY_2), mk_stamp("b", 20)),
    )]);
    assert_eq!(
        super::image::resolve_both_stand_decl(
            &kinds_two_bs,
            &ekey,
            &live_k2,
            &imaged_k1,
            &empty_vb,
            &mem_mk,
        ),
        (None, None),
        "disagreeing explicit mark kinds MUST fail closed"
    );

    // End-to-end check: `restore_over_live` refuses with RESTORE_REFUSED rather than bypassing
    // `OverLive::Refuse` when imaged has `Mark::Deleted { kind: None }` + `versions_seen` over a
    // live `Mark::Deleted { kind: Some(REFUSE_ENTITY) }`.
    let fkey = FileKey::generate();
    let custody = KeyCustody::default();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &custody,
        now: Moment(100),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let (live_store, mut lwh) = new_store("h3-f3-live");
    land(
        &mut lwh,
        Batch::new().put(Draft::of(
            mem_mk.clone(),
            MEM_KIND_DELETE_MARK,
            place(),
            &Mark::Deleted {
                at: Moment(20),
                by_retention: false,
                parts: Vec::new(),
                kind: Some(REFUSE_ENTITY),
            },
        )),
        &mk_stamp("b", 20),
    );
    let (img_store, mut iwh) = new_store("h3-f3-img");
    let mut vs_img = VersionsSeen::default();
    vs_img.record(id("a"), Moment(15));
    vs_img.deletes.insert(VersionId {
        machine: id("a"),
        moment: Moment(15),
    });
    land(
        &mut iwh,
        Batch::new()
            .put(Draft::of(
                mem_mk,
                MEM_KIND_DELETE_MARK,
                place(),
                &Mark::Deleted {
                    at: Moment(15),
                    by_retention: false,
                    parts: Vec::new(),
                    kind: None,
                },
            ))
            .put(seen_draft(&ekey, place(), &vs_img)),
        &mk_stamp("a", 15),
    );
    let image = seal_image(
        &img_store.snapshot(),
        ImageForm::Backup,
        &kinds,
        &fkey,
        None,
        Moment(25),
    )
    .expect("image seals");
    let err = restore_over_live(&live_store.snapshot(), &image, &fkey, &facts)
        .expect_err("restore MUST fail closed honoring live OverLive::Refuse mark");
    assert_eq!(err.word, words::RESTORE_REFUSED);
}

// Guards against an unjoined copy claiming work and writing holds beside the live vault.
#[test]
fn on_a_copy_that_has_not_joined_no_work_is_claimed_sent_or_held() {
    let (store, mut wh) = new_store("unjoined");
    let state = super::rows::CopyStateRow { storage: id("copy"), joined: false, image_of: id("source"), brought_back: id("image"), enrolment: None, joined_by: None };
    apply(&mut wh, Batch::new().put(super::rows::copy_state_draft(&state)));
    let view = store.snapshot();
    assert!(!copy_state(&view).joined, "control: this copy has not joined");
    for work in [WorkOnCopy::Claim, WorkOnCopy::Send, WorkOnCopy::Hold] {
        assert_eq!(may_run(&view, work).unwrap_err().word, words::WAITS_FOR_JOIN, "{work:?} waits");
    }
    assert!(may_run(&view, WorkOnCopy::Read).is_ok(), "a read still runs");
}

// Guards: another install's choice governing this machine after landing in an empty place.
#[test]
fn a_copy_landed_in_an_empty_place_brings_no_choice_of_one_install() {
    let (store, mut wh) = new_store("source");
    put(&mut wh, row(NOTE, "a", &"first note".to_string()));
    put(&mut wh, row(INSTALL_CHOICE, "c", &"this laptop only".to_string()));
    let key = FileKey::generate();
    let image = image_of(&store, &key);
    let (copy, _) = landed_copy("copy", &image, &key);
    let after = copy.snapshot();
    assert!(after.get(&RowKey::new(INSTALL_CHOICE, b"c".to_vec())).is_none(), "a choice of one install does not come back");
    assert!(after.get(&RowKey::new(NOTE, b"a".to_vec())).is_some(), "an ordinary travelling row does land");
}

// Guards against a saved image overwriting a live vault.
#[test]
fn an_image_lands_into_an_empty_place_only() {
    let (store, mut wh) = new_store("live");
    put(&mut wh, row(NOTE, "a", &"stale".to_string()));
    let key = FileKey::generate();
    let image = image_of(&store, &key);
    put(&mut wh, row(NOTE, "a", &"live".to_string()));
    let kinds = kinds_here();
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    assert_eq!(land_into_empty(&store.snapshot(), &image, &key, &facts).unwrap_err().word, words::NOT_AN_EMPTY_PLACE);
}

// Guards against the next home adopting an image the old home did not seal.
#[test]
fn the_next_home_adopts_only_the_image_the_old_home_sealed() {
    let mut t = two_machines();
    let kinds = kinds_here();
    let record = t.compare((&t.a, t.ma), (&t.b, t.mb), 5);
    let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.ma, to: t.mb, compare: &record };
    let handed = hand_over_on_compare(&t.a.snapshot(), &facts, &t.seal(), &t.ks, &t.ka, Moment(7)).expect("hand over");
    apply(&mut t.awh, handed.batch.clone());
    apply(&mut t.bwh, handed.batch.clone());
    let (offer, left) = offer_leaves(&t.a.snapshot(), &handed.record, &t.ks, &t.ka).expect("the offer leaves");
    apply(&mut t.awh, left.clone());
    apply(&mut t.bwh, left);
    let custody = KeyCustody::default();
    let rf = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let other_image = rows::HandOverRecord { image: Some(Id::of(Purpose::new("test.replica_other_image"), &[b"other"])), ..offer.clone() };
    let statement = super::home::sealed_statement(offer.id, offer.compare, handed.image.content);
    let not_froms = t.ks.sign(&t.kb, super::home::PURPOSE_HANDOVER_SEALED, &statement).expect("b signs");
    let not_sealed_by_from = rows::HandOverRecord { sealed_by_from: Some(not_froms), ..offer.clone() };
    for forged in [&other_image, &not_sealed_by_from] {
        assert_eq!(
            adopt(&t.b.snapshot(), forged, &handed.image, &OpenHere(&t.eb), &rf, &t.machines, t.mb, &t.ks, &t.kb).unwrap_err().word,
            words::HANDOVER_STATE,
            "an image the old home did not seal for this hand-over"
        );
    }
    let (adopted, _) = adopt(&t.b.snapshot(), &offer, &handed.image, &OpenHere(&t.eb), &rf, &t.machines, t.mb, &t.ks, &t.kb).expect("the image the old home sealed");
    assert_eq!(adopted.state, HomeState::HomeIsB);
}

// Guards against a forged archive landing live as the owner's own.
#[test]
fn an_archive_is_the_owners_only_when_its_manifest_signature_verifies() {
    let s = source();
    let archive = take(&s, Fullness::ProvedFull, &[]);
    let mut files = archive.files().clone();
    let mut manifest: super::open_form::Manifest = serde_json::from_slice(&files["manifest.json"]).expect("the manifest reads");
    manifest.signature = None;
    let unsigned = serde_json::to_vec(&manifest).expect("a manifest encodes");
    let mut attacker = Keystore::in_memory();
    let forged_key = attacker.generate();
    manifest.signature = Some(attacker.sign(&forged_key, super::archive::PURPOSE_ARCHIVE_MANIFEST, &unsigned).expect("the attacker signs"));
    files.insert("manifest.json".to_string(), serde_json::to_vec_pretty(&manifest).expect("a manifest encodes"));
    let forged = VaultArchive::from_files(files);
    let (target, _) = new_store("target");
    let kinds = kinds_here();
    let keys = owner_keys(&s);
    let cx = BringIn { kinds: &kinds, owner_keys: &keys, now: Moment(10_000), by: id("owner") };
    assert_eq!(bring_in(&target.snapshot(), &forged, &cx).unwrap_err().word, words::ARCHIVE_NOT_SIGNED);
    assert!(bring_in(&target.snapshot(), &archive, &cx).expect("the owner's archive").report.own, "the owner's own archive verifies");
}
