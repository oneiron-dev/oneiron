//! Tests of the copies part, named after the invariants and the moves they show.

use super::rows::{TABLE_HOME_HANDOVER, TABLE_LEGAL_COPY, TABLE_RETAINED, retained_rows};
use super::*;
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
fn apply(wh: &mut WriteHandle, b: Batch) {
    wh.apply(Change::from_batch(b, &stamp())).expect("the batch lands");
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
    let archive = take(&s, Fullness::ProvedFull, &[Attached { hash: core_rows::store::BlobHash::of(b"file"), bytes: Some(b"file".to_vec()) }]);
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
    apply(&mut twh, approve_retained(&target.snapshot(), id, &kinds).expect("approve"));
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
    let archive = take(&s, Fullness::NotProved("the copy holds three months".into()), &[Attached { hash: lost, bytes: None }]);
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

#[test]
fn a_restore_over_a_live_vault_with_a_refuse_kind_that_differs_writes_nothing() {
    let (store, mut wh) = new_store("live");
    put(&mut wh, row(RULE, "r", &1u32));
    put(&mut wh, row(NOTE, "a", &"before".to_string()));
    let key = FileKey::generate();
    let image = image_of(&store, &key);
    put(&mut wh, row(RULE, "r", &2u32));
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds_here(), custody: &custody, now: Moment(9), by: id("owner") };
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
    let facts = RestoreFacts { kinds: &kinds_here(), custody: &custody, now: Moment(9), by: id("owner") };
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
    let facts = |c| RestoreFacts { kinds: &kinds, custody: c, now: Moment(9), by: id("owner") };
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
    let facts = RestoreFacts { kinds: &kinds_here(), custody: &custody, now: Moment(9), by: id("owner") };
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
    let facts = RestoreFacts { kinds: &kinds_here(), custody: &custody, now: Moment(9), by: id("owner") };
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
    Two { a, awh, b, bwh, ks, ka, kb, machines, ma, mb }
}

#[test]
fn rp_8_only_a_full_copy_becomes_the_home_machine_and_no_key_moves() {
    let mut t = two_machines();
    let kinds = kinds_here();
    let mark = mark_full_copy(&t.b.snapshot(), &kinds, t.mb, &t.ks, &t.kb, Moment(5)).expect("mark");
    judge_full_copy(&t.a.snapshot(), &kinds, &t.machines, &mark).expect("b holds what a holds; a's own choice is no part of the vault");
    let forged = mark_full_copy(&t.b.snapshot(), &kinds, t.mb, &t.ks, &t.ka, Moment(5)).expect("signed by a's key");
    assert_eq!(judge_full_copy(&t.a.snapshot(), &kinds, &t.machines, &forged).unwrap_err().word, words::MARK_NOT_SIGNED);
    put(&mut t.awh, row(NOTE, "new", &"only on a".to_string()));
    assert_eq!(judge_full_copy(&t.a.snapshot(), &kinds, &t.machines, &mark).unwrap_err().word, words::NOT_A_FULL_COPY);
    put(&mut t.bwh, row(NOTE, "new", &"only on a".to_string()));
    let mark = mark_full_copy(&t.b.snapshot(), &kinds, t.mb, &t.ks, &t.kb, Moment(6)).expect("mark");
    let mut removed = t.machines.clone();
    removed.remove(&t.mb);
    assert_eq!(judge_full_copy(&t.a.snapshot(), &kinds, &removed, &mark).unwrap_err().word, words::MACHINE_NOT_IN);
    let facts = HandOverFacts { kinds: &kinds, machines: &t.machines, me: t.ma, to: t.mb, mark: &mark };
    let handed = hand_over(&t.a.snapshot(), &facts, &FileKey::generate(), &t.ks, &t.ka, Moment(7)).expect("hand over");
    let touched: BTreeSet<Name> = handed
        .batch
        .wants
        .iter()
        .map(|w| match w {
            Want::Put(d) => d.key.table.clone(),
            Want::Delete(k) => k.table.clone(),
            Want::Owe { work, .. } => work.clone(),
        })
        .collect();
    assert_eq!(touched, [TABLE_HOME_HANDOVER].into_iter().collect(), "no key, no root, no act of the log");
    let not_home = HandOverFacts { kinds: &kinds, machines: &t.machines, me: t.mb, to: t.ma, mark: &mark };
    assert_eq!(hand_over(&t.b.snapshot(), &not_home, &FileKey::generate(), &t.ks, &t.kb, Moment(7)).unwrap_err().word, words::NOT_THE_HOME);
}

#[test]
fn rp_9_the_old_home_freezes_before_anything_is_sent_and_the_new_one_waits_for_adoption() {
    let mut t = two_machines();
    let kinds = kinds_here();
    assert!(home_work_allowed(&t.a.snapshot(), &t.machines, t.ma));
    let mark = mark_full_copy(&t.b.snapshot(), &kinds, t.mb, &t.ks, &t.kb, Moment(5)).expect("mark");
    let facts = HandOverFacts { kinds: &kinds, machines: &t.machines, me: t.ma, to: t.mb, mark: &mark };
    let image_key = FileKey::generate();
    let handed = hand_over(&t.a.snapshot(), &facts, &image_key, &t.ks, &t.ka, Moment(7)).expect("hand over");
    apply(&mut t.awh, handed.batch.clone());
    assert!(!home_work_allowed(&t.a.snapshot(), &t.machines, t.ma), "a is frozen before the image is sent");
    assert_eq!(hand_over(&t.a.snapshot(), &facts, &image_key, &t.ks, &t.ka, Moment(8)).unwrap_err().word, words::HANDOVER_STATE);
    apply(&mut t.bwh, handed.batch.clone());
    assert!(!home_work_allowed(&t.b.snapshot(), &t.machines, t.mb), "b waits until it has adopted");
    let custody = KeyCustody::default();
    let rf = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(9), by: id("owner") };
    let (adopted, restored) =
        adopt(&t.b.snapshot(), &handed.record, &handed.image, &image_key, &rf, &t.machines, t.mb, &t.ks, &t.kb).expect("adopt");
    assert_eq!(adopted.state, HomeState::HomeIsB);
    apply(&mut t.bwh, restored.batch());
    assert!(home_work_allowed(&t.b.snapshot(), &t.machines, t.mb), "b serves once it has adopted");
    assert!(t.b.snapshot().get(&RowKey::new(INSTALL_CHOICE, b"c".to_vec())).is_none(), "a's own choices stay with a");
    let record_on_a = restored.steps.last().expect("the record").1.clone();
    apply(&mut t.awh, record_on_a);
    assert!(!home_work_allowed(&t.a.snapshot(), &t.machines, t.ma), "a keeps its history and acts as home no more");
    assert_eq!(
        adopt(&t.b.snapshot(), &adopted, &handed.image, &image_key, &rf, &t.machines, t.mb, &t.ks, &t.kb).unwrap_err().word,
        words::HANDOVER_STATE
    );

    let mut u = two_machines();
    let mark = mark_full_copy(&u.b.snapshot(), &kinds, u.mb, &u.ks, &u.kb, Moment(5)).expect("mark");
    let facts = HandOverFacts { kinds: &kinds, machines: &u.machines, me: u.ma, to: u.mb, mark: &mark };
    let handed = hand_over(&u.a.snapshot(), &facts, &image_key, &u.ks, &u.ka, Moment(7)).expect("hand over");
    apply(&mut u.awh, handed.batch.clone());
    apply(&mut u.bwh, handed.batch);
    let cancel = cancel_handover(&u.a.snapshot(), &handed.record).expect("cancel");
    apply(&mut u.awh, cancel.clone());
    apply(&mut u.bwh, cancel);
    assert!(home_work_allowed(&u.a.snapshot(), &u.machines, u.ma), "a serves again");
    assert!(!home_work_allowed(&u.b.snapshot(), &u.machines, u.mb), "b is shut out");

    let picked = pick_another(&u.b.snapshot(), &HandOverFacts { kinds: &kinds, machines: &u.machines, me: u.mb, to: u.mb, mark: &mark }, u.ma, Moment(20))
        .expect("the owner picks b while a is away");
    apply(&mut u.bwh, picked.1);
    assert!(home_work_allowed(&u.b.snapshot(), &u.machines, u.mb), "b is home");
    assert!(home_work_allowed(&u.a.snapshot(), &u.machines, u.ma), "and a too, by its own copy, until they meet");
}

#[test]
fn a_sealed_copy_for_a_legal_order_holds_exactly_what_the_order_covers() {
    let s = source();
    let other_place = Place::whole_world(id("another world"));
    let mut wh = s.wh;
    put(&mut wh, Draft::of(RowKey::new(NOTE, b"elsewhere".to_vec()), NOTE, other_place, &"held".to_string()));
    put(&mut wh, Draft::of(RowKey::new(NOTE, b"elsewhere2".to_vec()), NOTE, other_place, &"held too".to_string()));
    let order = LegalOrder { order: id("order 1"), rows: [RowKey::new(NOTE, b"a".to_vec())].into_iter().collect(), places: vec![other_place] };
    let (copy, batch) = make_sealed_copy(&s.store.snapshot(), &order, &FileKey::generate(), Moment(8)).expect("made");
    assert_eq!(copy.rows(), 3, "one row by key and the two rows of the ordered place");
    assert!(batch.wants.iter().all(|w| matches!(w, Want::Put(d) if d.key.table == TABLE_LEGAL_COPY)), "only the record, never the content");
    let nothing = LegalOrder { order: id("order 2"), rows: BTreeSet::new(), places: vec![Place::whole_world(id("no such world"))] };
    assert_eq!(make_sealed_copy(&s.store.snapshot(), &nothing, &FileKey::generate(), Moment(8)).unwrap_err().word, words::ORDER_COVERS_NOTHING);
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
