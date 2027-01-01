//! Removal cuts, protected rows and the terms of a full copy.

use crate::behind::{Level, exchanged, move_copy};
use crate::copies::{
    BringIn, CarriedSecret, Fullness, ImageForm, KeyCustody, NoOpenForms, RestoreFacts, TakeOut,
    attached_files, bring_in, export_fullness, restore_over_live_under, seal_image, take_out, verify_archive,
};
use crate::holding::Carriage;
use crate::life::{BehindMove, BehindState};
use crate::merge::mark_delete;
use crate::receive::{Handed, Outcome, RemovalCut, receive_with_cuts};
use crate::tests::*;
use crate::unit::{Unit, mark_key_in};
use crate::{DeletedSinceTheCopy, TABLE_DELETE_MARK, protected_tables, words};
use core_machine::MachineId;
use core_rows::memory::{EntityBody, EntityId};
use core_memory::{DeleteCause, KIND_CONTACT, PresenceState, delete, entity_key, mark_key_of, presence, put_entity};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::{KIND_CUSTODY_RECORD, PutAsk, PutBy, SecretValue, TABLE_CUSTODY};
use core_secret::{FileKey, Keystore};
use core_rows::store::{Batch, BlobHash, Change, Draft, KindDecl, Op, RowKey, Stamp, View};
use core_store::Store;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn memory_kind(name: Name) -> KindDecl {
    core_memory::kinds().into_iter().find(|k| k.name == name).expect("Memory declares the kind")
}

pub(crate) fn entity_at(c: &mut Copy, at: u64, name: &str, place: Place) -> (EntityId, RowKey) {
    let e = EntityId::of(&[b"an origin outside the content", name.as_bytes()]);
    let batch = put_entity(&c.view(), &memory_kind(KIND_CONTACT), &c.cx(at), e, place, &EntityBody::new(KIND_CONTACT, name), &[]).expect("the entity");
    c.write(at, batch);
    (e, entity_key(e))
}

pub(crate) fn write_as(c: &mut Copy, machine: MachineId, at: u64, batch: Batch) {
    let stamp = Stamp { who: machine.0, when: Moment(at), basis: id("act"), machine: machine.0 };
    c.handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}

fn take_cut(c: &Copy, v: &Vault, from: MachineId, unit: &Unit, cuts: &BTreeMap<MachineId, RemovalCut>) -> Result<Outcome, Refusal> {
    let view = c.view();
    let h = Handed {
        sweep_owed: crate::receive::sweep_owed_for(unit, |w, k| view.owes_for(w, k)),
        at: Moment(900),
        ..c.handed(v,from)
    };
    receive_with_cuts(&view, unit, &h, cuts).map(|t| t.outcome)
}

#[test]
fn a_delete_mark_from_another_machine_for_a_projects_revisions_is_refused() {
    let mut v = Vault::of(&["a", "b"]);
    v.protected = protected_tables();
    let mut b = Copy::new("b", true, true);
    let revision = RowKey::new(Name::new("project.revision"), b"rev-1".to_vec());
    b.write(1, Batch::new().put(Draft::of(revision.clone(), Name::new("project.revision"), world("w1"), &1u8)));
    assert_eq!(b.take(&v, mid("a"), &delete_mark_unit("a", 20, &revision, world("w1"))).unwrap().0, Outcome::KeptAsEvidence);
    assert!(b.view().get(&revision).is_some(), "the revision stays");
    assert!(b.view().get(&mark_key_in(TABLE_DELETE_MARK, &revision)).is_none(), "the mark is not in force");
}

#[test]
fn a_removed_machine_is_believed_only_for_a_row_whose_basis_the_remover_saw() {
    let mut v = Vault::of(&["a", "b", "x"]);
    v.machines.remove(&mid("x"));
    let a = Copy::new("a", true, true);
    let unit = note_unit("x", 50, "nx", "written by x");
    let unseen = BTreeMap::from([(mid("x"), RemovalCut::Seen(BTreeSet::from([id("other")])))]);
    assert_eq!(take_cut(&a, &v, mid("b"), &unit, &unseen).unwrap_err().word, words::WRITTEN_AFTER_REMOVAL, "the remover never saw its basis");
    let seen = BTreeMap::from([(mid("x"), RemovalCut::Seen(BTreeSet::from([id("act")])))]);
    assert_eq!(take_cut(&a, &v, mid("b"), &unit, &seen), Ok(Outcome::Applied), "its basis lies in the remover's past");
}

/// RP-3 and ME-9 differ on rows deleted after an image was sealed.
fn deleted_since_the_image() -> (Copy, crate::copies::SavedImage, FileKey, RowKey) {
    let mut b = Copy::new("b", true, true);
    let (m, batch) = memo(&b, 10, "m1", "a record");
    b.write(10, batch);
    b.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"a note".to_string())));
    let key = FileKey::generate();
    let image = seal_image(&b.view(), ImageForm::Backup, &b.declared_kinds(), &key, None, Moment(12)).expect("an image");
    let batch = mark_delete(&b.view(), &note_key("n1"), Moment(20)).expect("deleted");
    b.write(20, batch);
    let batch = delete(&b.view(), &b.cx(21), &m, DeleteCause::Asked).expect("deleted");
    b.write(21, batch);
    (b, image, key, m)
}

fn restore_under(b: &mut Copy, image: &crate::copies::SavedImage, key: &FileKey, reading: DeletedSinceTheCopy) -> u64 {
    let kinds = b.declared_kinds();
    let custody = KeyCustody::default();
    let facts = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(30), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let restored = restore_over_live_under(&b.view(), image, key, &facts, reading).expect("restores");
    let stood_out = restored.report.deleted_since.values().sum();
    let stamp = b.stamp(30);
    b.handle.apply(restored.into_change(&stamp)).expect("applies");
    stood_out
}

#[test]
fn replica_19_under_me_9_a_row_deleted_since_the_image_comes_back_and_its_mark_is_lifted() {
    let (mut b, image, key, m) = deleted_since_the_image();
    assert_eq!(restore_under(&mut b, &image, &key, DeletedSinceTheCopy::ComesBack), 0);
    let view = b.view();
    assert!(view.get(&m).is_some() && view.get(&note_key("n1")).is_some(), "both come back from the backup");
    assert_eq!(presence(&view, &m), Some(PresenceState::Shown), "and read again");
    assert!(view.get(&mark_key_of(&m)).is_none() && view.get(&mark_key_in(TABLE_DELETE_MARK, &note_key("n1"))).is_none(), "the marks here are lifted");
}

#[test]
fn whether_this_copy_may_give_a_whole_archive_is_judged_from_replicas_values() {
    let mut v = Vault::of(&["a", "b"]);
    let a = Copy::new("a", true, true);
    let mut b = Copy::new("b", true, true);
    let full = |c: &Copy, v: &Vault, level: Level, carries: &Carriage| export_fullness(&c.view(), &v.machines, c.me, level, carries);
    let whole = Carriage::whole_vault();
    assert!(matches!(full(&a, &v, Level::FullCopy, &whole), Fullness::NotProved(_)), "no home named, another machine in");
    assert_eq!(full(&a, &Vault::of(&["a"]), Level::Shallow, &whole), Fullness::ProvedFull, "the one machine of the vault");
    v.machines.set_home(a.me);
    assert_eq!(full(&a, &v, Level::Shallow, &whole), Fullness::ProvedFull, "only the home keeps everything");
    assert!(matches!(full(&b, &v, Level::Shallow, &whole), Fullness::NotProved(_)), "a shallow machine holds less");
    assert!(matches!(full(&b, &v, Level::FullCopy, &whole), Fullness::NotProved(_)), "not compared with the home");
    // A full copy requires both signatures on the same comparison.
    let fill = move_copy(&b.view(), a.me, BehindMove::Fill, BehindState::Behind, None).expect("filled");
    b.write(1, fill);
    let same = id("digest");
    let caught = exchanged(&b.view(), a.me, same, same, Moment(2)).expect("compared");
    b.write(2, caught);
    assert!(matches!(full(&b, &v, Level::FullCopy, &whole), Fullness::NotProved(_)), "caught up, and no record of the compare");
    let mut ks = Keystore::in_memory();
    let (ka, kb) = (ks.generate(), ks.generate());
    for (m, k) in [(a.me, &ka), (b.me, &kb)] {
        v.machines.admit(core_machine::MachineRecord { key: ks.public(k).expect("held"), ..crate::tests::record(m, 6) });
    }
    let point = crate::copies::point_at_home(&a.view(), &a.declared_kinds(), a.me, Moment(3));
    let signed = crate::copies::compare_with_home(&b.view(), &b.declared_kinds(), &point, b.me, &ks, &kb).expect("b holds what a held");
    let record = crate::copies::countersign_compare(&point, &signed, &v.machines, &ks, &ka).expect("a signs too");
    b.write(3, crate::copies::keep_compare(&record));
    assert_eq!(full(&b, &v, Level::FullCopy, &whole), Fullness::FullAsOf(record.compared.clone()), "a full copy, full as of its compare with the home");
    assert!(matches!(full(&b, &v, Level::FullCopy, &Carriage::at(&[world("w1")])), Fullness::NotProved(_)), "a Grant that is not the whole vault");
    let (unjoined, _) = Store::open_in_memory();
    assert!(matches!(export_fullness(&unjoined.snapshot(), &v.machines, a.me, Level::FullCopy, &whole), Fullness::NotProved(_)));
}

#[test]
fn an_archive_carries_the_files_handed_in_and_brings_them_back_and_each_secret_with_its_custody_record() {
    let mut src = Copy::new("src", true, true);
    src.write(1, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"with a file".to_string())));
    let mut ks = Keystore::in_memory();
    let signer = ks.generate();
    let binding = Binding { account: id("mail"), destination: Destination { host: "mail.example".into(), subdomains: false }, purpose: Name::new("mail.send") };
    let ask = PutAsk { place: world("w1"), bindings: vec![binding], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(2) };
    let kept = core_secret::custody::put(&mut ks, SecretValue::new(b"the value".to_vec()), ask).expect("kept");
    let secret = kept.record.id.0;
    src.write(2, Batch::new().put(Draft::of(RowKey::by_id(TABLE_CUSTODY, secret), KIND_CUSTODY_RECORD, world("w1"), &kept.record)));

    let good = b"the bytes of an attached file".to_vec();
    let files = BTreeMap::from([(BlobHash::of(&good), good.clone()), (BlobHash::of(b"other"), b"not those bytes".to_vec())]);
    let attached = attached_files(&files);
    assert_eq!(attached.iter().filter(|a| a.bytes.is_some()).count(), 1, "a pair whose bytes are not its file is not carried");
    let kinds = src.declared_kinds();
    let out = TakeOut {
        kinds: &kinds,
        open_forms: &NoOpenForms,
        secrets: &[CarriedSecret::new(secret, "the mail key", b"the value".to_vec())],
        secrets_not_opened: &[],
        attached: &attached,
        fullness: Fullness::ProvedFull,
        at: Moment(5),
        by: id("owner"),
    };
    let (archive, _) = take_out(&src.view(), &out, &ks, &signer).expect("the export");
    let maker = verify_archive(&archive).expect("the archive verifies");
    assert!(archive.files().contains_key(&format!("files/{}", BlobHash::of(&good).to_hex())));
    assert!(!archive.files().contains_key(&format!("files/{}", BlobHash::of(b"other").to_hex())));

    let mut target = Copy::new("target", true, true);
    let here = target.declared_kinds();
    let owners = BTreeSet::from([maker]);
    let cx = BringIn { kinds: &here, owner_keys: &owners, now: Moment(10), by: id("owner") };
    let brought = bring_in(&target.view(), &archive, &cx).expect("the owner's archive comes in");
    assert_eq!(brought.files_to_stage(), &[(BlobHash::of(&good), good.clone())]);
    assert_eq!(brought.custody.get(&secret).map(|r| r.bindings.clone()), Some(kept.record.bindings.clone()));
    assert_eq!(brought.secrets.len(), 1);
    let mut change = brought.into_change(&target.stamp(10));
    let uses = brought.files_to_stage().iter().map(|(hash, _)| Op::UseBlob { hash: *hash });
    change.ops.extend(uses);
    for (_, bytes) in brought.files_to_stage() {
        target.handle.stage_blob(bytes).expect("staged");
    }
    target.handle.apply(change).expect("the import lands with its file");
    assert_eq!(target.store.blob(&BlobHash::of(&good)).expect("reads"), Some(good));
    assert!(target.view().get(&note_key("n1")).is_some());
    assert!(target.view().get(&RowKey::by_id(TABLE_CUSTODY, secret)).is_none(), "a custody row never lands from an archive");

    let mut other = Copy::new("other", true, true);
    let nobody = BTreeSet::new();
    let cx = BringIn { kinds: &here, owner_keys: &nobody, now: Moment(10), by: id("owner") };
    let theirs = bring_in(&other.view(), &archive, &cx).expect("retained");
    assert!(!theirs.report.own && theirs.files_to_stage().is_empty());
    let change = theirs.into_change(&other.stamp(10));
    other.handle.apply(change).expect("retained rows land");
}
