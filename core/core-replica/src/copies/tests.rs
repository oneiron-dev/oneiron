//! Tests of the copies part, named after the invariants and the moves they show.

use super::rows::{TABLE_COMPARE_WITH_HOME, TABLE_HOME_HANDOVER, TABLE_LEGAL_COPY, TABLE_RETAINED, retained_rows};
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
    assert_eq!(KindOfCopy::SealedCopyForLegalOrder.way_back_in(), WayBackIn::None);
    assert_eq!(KindOfCopy::VaultArchive.way_back_in(), WayBackIn::Import);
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

#[test]
fn the_owners_export_names_what_is_missing_and_is_never_held_back() {
    let s = source();
    let lost = core_rows::store::BlobHash::of(b"lost");
    let archive = take(&s, Fullness::NotProved("the copy holds three months".into()), &[Attached { hash: lost, bytes: None, rows: Vec::new() }]);
    let manifest: serde_json::Value = serde_json::from_slice(&archive.files()["manifest.json"]).expect("the manifest is JSON");
    let missing = manifest["missing"].to_string();
    assert!(missing.contains("gone.pack_row"), "a kind no declaration names");
    assert!(missing.contains(&lost.to_hex()), "an attached file not here");
    assert!(missing.contains("three months"), "not proved full");
    assert!(!missing.contains("old.pack_row"), "a removed pack's kind is declared by its kept declaration");
    assert!(archive.files()[FILE_CATALOGUE_NAME].windows(12).any(|w| w == b"old.pack_row"), "the catalogue carries it");
}

const FILE_CATALOGUE_NAME: &str = "catalogue.jsonl";

fn image_of(store: &Store, key: &FileKey) -> SavedImage {
    seal_image(&store.snapshot(), ImageForm::Backup, &kinds_here(), key, None, Moment(3)).expect("an image")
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
fn a_restore_over_a_live_vault_with_a_refuse_kind_that_differs_writes_nothing() {
    let (store, mut wh) = new_store("live");
    put(&mut wh, row(RULE, "r", &1u32));
    put(&mut wh, row(NOTE, "a", &"before".to_string()));
    let key = FileKey::generate();
    let image = image_of(&store, &key);
    put(&mut wh, row(RULE, "r", &2u32));
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds_here(), custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let seq = store.snapshot().seq();
    let refused = restore_over_live(&store.snapshot(), &image, &key, &facts).unwrap_err();
    assert_eq!(refused.word, words::RESTORE_REFUSED);
    assert_eq!(store.snapshot().seq(), seq, "nothing was written");
    put(&mut wh, row(RULE, "s", &3u32));
    put(&mut wh, row(RULE, "r", &1u32));
    assert_eq!(restore_over_live(&store.snapshot(), &image, &key, &facts).unwrap_err().word, words::RESTORE_REFUSED, "a row the image lacks differs too");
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
        i.sealed_mut()[0] ^= 1;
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

#[test]
fn rp_16_a_copy_landed_in_an_empty_place_brings_no_choice_of_one_install() {
    let s = source();
    let mut wh = s.wh;
    put(&mut wh, row(INSTALL_CHOICE, "c", &"this laptop only".to_string()));
    let key = FileKey::generate();
    let image = image_of(&s.store, &key);
    let (copy, _) = landed_copy("copy", &image, &key);
    let after = copy.snapshot();
    assert!(after.get(&RowKey::new(INSTALL_CHOICE, b"c".to_vec())).is_none(), "a choice of one install does not come back");
    assert!(after.get(&RowKey::new(NOTE, b"a".to_vec())).is_some());
    assert!(after.get(&RowKey::new(GONE, b"y".to_vec())).is_some(), "an unknown kind lands untouched");
    assert_eq!(core_rows::store::read_storage_id(&after), Some(id("copy")), "without this machine's old id");
    assert_eq!(core_vault::log::identity(&after).map(|i| i.vault), Some(s.vault), "the log came in through the frame");
    assert!(!copy_state(&after).joined, "until it has joined, every row is a bound");
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds_here(), custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    assert_eq!(land_into_empty(&after, &image, &key, &facts).unwrap_err().word, words::NOT_AN_EMPTY_PLACE);
}

#[test]
fn rp_12_a_restored_copy_that_has_not_joined_starts_no_work() {
    let s = source();
    let key = FileKey::generate();
    let (copy, _) = landed_copy("copy", &image_of(&s.store, &key), &key);
    let v = copy.snapshot();
    for w in [WorkOnCopy::Claim, WorkOnCopy::Send, WorkOnCopy::Hold] {
        assert_eq!(may_run(&v, w).unwrap_err().word, words::WAITS_FOR_JOIN, "{w:?} waits");
    }
    for w in [WorkOnCopy::Read, WorkOnCopy::Receive, WorkOnCopy::Pairing, WorkOnCopy::OwnersJoin, WorkOnCopy::DrainOwnMarkers] {
        assert!(may_run(&v, w).is_ok(), "{w:?} runs");
    }
    assert!(may_run(&s.store.snapshot(), WorkOnCopy::Send).is_ok(), "a vault made here is joined");
    assert!(copy_state(&s.store.snapshot()).joined);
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
struct SealFor<'a>(Vec<(MachineId, &'a FileKey)>);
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
struct OpenHere<'a>(&'a FileKey);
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

fn tables_touched(batch: &Batch) -> BTreeSet<Name> {
    batch
        .wants
        .iter()
        .map(|w| match w {
            Want::Put(d) => d.key.table.clone(),
            Want::Delete(k) => k.table.clone(),
            Want::Owe { work, .. } => work.clone(),
        })
        .collect()
}

#[test]
fn rp_8_only_a_full_copy_becomes_the_home_machine_and_no_key_moves() {
    let mut t = two_machines();
    let kinds = kinds_here();
    let record = t.compare((&t.a, t.ma), (&t.b, t.mb), 5);
    judge_compare(&t.a.snapshot(), &t.machines, &record).expect("b holds what a holds; a's own choice is no part of the vault");
    let point = point_at_home(&t.a.snapshot(), &kinds, t.ma, Moment(5));
    let forged = compare_with_home(&t.b.snapshot(), &kinds, &point, t.mb, &t.ks, &t.ka).expect("signed by a's key");
    assert_eq!(countersign_compare(&point, &forged, &t.machines, &t.ks, &t.ka).unwrap_err().word, words::COMPARE_NOT_SIGNED);
    let one_side = CompareRecord { by_home: None, ..record.clone() };
    assert_eq!(judge_compare(&t.a.snapshot(), &t.machines, &one_side).unwrap_err().word, words::COMPARE_NOT_SIGNED, "both sign");
    put(&mut t.awh, row(NOTE, "new", &"only on a".to_string()));
    let point = point_at_home(&t.a.snapshot(), &kinds, t.ma, Moment(6));
    assert_eq!(compare_with_home(&t.b.snapshot(), &kinds, &point, t.mb, &t.ks, &t.kb).unwrap_err().word, words::NOT_A_FULL_COPY);
    let stale = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.ma, to: t.mb, compare: &record };
    assert_eq!(
        hand_over_on_compare(&t.a.snapshot(), &stale, &t.seal(), &t.ks, &t.ka, Moment(7)).unwrap_err().word,
        words::NOT_A_FULL_COPY,
        "the home holds more than at the compare"
    );
    put(&mut t.bwh, row(NOTE, "new", &"only on a".to_string()));
    let record = t.compare((&t.a, t.ma), (&t.b, t.mb), 7);
    let mut removed = t.machines.clone();
    removed.remove(&t.mb);
    assert_eq!(judge_compare(&t.a.snapshot(), &removed, &record).unwrap_err().word, words::MACHINE_NOT_IN);
    let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.ma, to: t.mb, compare: &record };
    let handed = hand_over_on_compare(&t.a.snapshot(), &facts, &t.seal(), &t.ks, &t.ka, Moment(8)).expect("hand over");
    assert_eq!(
        tables_touched(&handed.batch),
        [TABLE_HOME_HANDOVER, TABLE_COMPARE_WITH_HOME].into_iter().collect(),
        "no key, no root, no act of the log"
    );
    let not_home = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.mb, to: t.ma, compare: &record };
    assert_eq!(hand_over_on_compare(&t.b.snapshot(), &not_home, &t.seal(), &t.ks, &t.kb, Moment(8)).unwrap_err().word, words::NOT_THE_HOME);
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

/// Card T26, its tests: two copies in step are each full after both took rows in. A row that stays
/// on one machine (here a choice of one install; in the Gate a receipt of an arrival, card T21) is
/// no part of the compare, so each copy is full against the other as home.
#[test]
fn two_copies_in_step_are_each_full_after_both_took_rows_in() {
    let mut t = two_machines();
    put(&mut t.bwh, row(INSTALL_CHOICE, "arrival on b", &"only b".to_string()));
    for wh in [&mut t.awh, &mut t.bwh] {
        put(wh, row(NOTE, "taken in by both", &"arrived".to_string()));
    }
    let b_full = t.compare((&t.a, t.ma), (&t.b, t.mb), 5);
    let a_full = t.compare((&t.b, t.mb), (&t.a, t.ma), 5);
    assert_eq!(b_full.compared.listing, a_full.compared.listing, "the same rows of the kinds that travel, by id and version");
    put(&mut t.bwh, row(NOTE, "only b took this", &"more".to_string()));
    t.compare((&t.a, t.ma), (&t.b, t.mb), 6);
    let point = point_at_home(&t.b.snapshot(), &kinds_here(), t.mb, Moment(6));
    assert_eq!(
        compare_with_home(&t.a.snapshot(), &kinds_here(), &point, t.ma, &t.ks, &t.ka).unwrap_err().word,
        words::NOT_A_FULL_COPY,
        "a copy may hold more than the home, never less"
    );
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

#[test]
fn a_saved_image_of_a_rooted_vault_carries_vaults_checkpoint_header() {
    let s = source();
    let key = FileKey::generate();
    let quorum = core_vault::checkpoint::QuorumPolicy::owner_roots([s.ks.public(&s.owner).expect("held")]);
    let image = seal_image(&s.store.snapshot(), ImageForm::Checkpoint, &kinds_here(), &key, Some(quorum), Moment(3)).expect("sealed");
    let header = image.covers.clone().expect("a rooted vault's image names what it covers");
    assert_eq!(header.vault, s.vault);
    assert_eq!(header.content, image.content);
    assert_eq!(header.count, image.covered.len() as u64);
    let bytes = image.to_bytes();
    assert_eq!(SavedImage::from_bytes(&bytes), Some(image));
}
