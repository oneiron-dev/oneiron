//! The second pass: the erase in two phases, the witness of a commit, the ports for lent and
//! revealed bytes, the owner's export, the seals of an image and an archive, the draw of random
//! bytes, the file key's name, the bound use.

use super::*;
use crate::custody::{
    ArchiveKey, ExportAsk, ExportBasis, ImportAsk, KeysRetired, NoRecipient, NoSandbox, RevealRecipient, Sandbox, SealedValues,
    cleanup_seen_by, export_values, finish_erase, hand_over_to, hand_reveal_to, import_values, prepare_erase, prepare_export, resume_erases,
};
use core_base::register::Refusal;
use serde::Serialize;

/// The trial's stand-in for a store's writer that took this keystore's witness key at open: what
/// the Store's three lines give (NOTES.md, "Second pass").
pub(super) struct WitnessingWriter {
    key: CommitWitnessKey,
    seq: u64,
}

impl WitnessingWriter {
    pub(super) fn open(ks: &mut Keystore) -> WitnessingWriter {
        WitnessingWriter { key: ks.commit_witness_key(id("store")).unwrap(), seq: 0 }
    }
    /// One commit that put rows with these body digests.
    pub(super) fn commit(&mut self, bodies: &[Id]) -> WitnessedTestCommit {
        self.seq += 1;
        let bodies: BTreeSet<Id> = bodies.iter().copied().collect();
        WitnessedTestCommit { witness: self.key.witness(self.seq, &bodies), bodies }
    }
}

/// The digest of a row body, as the Store lists it.
pub(super) fn digest<T: Serialize>(body: &T) -> Id {
    committed_body_digest(&postcard::to_allocvec(body).unwrap())
}

pub(super) struct WitnessedTestCommit {
    bodies: BTreeSet<Id>,
    witness: CommitWitness,
}

impl CommitProof for WitnessedTestCommit {
    fn holds_body(&self, digest: &Id) -> bool {
        self.bodies.contains(digest)
    }
    fn witness(&self) -> Option<&CommitWitness> {
        Some(&self.witness)
    }
}

/// A liar without the witness key: it says yes to every body (store-15).
pub(super) struct SaysYes;

impl CommitProof for SaysYes {
    fn holds_body(&self, _digest: &Id) -> bool {
        true
    }
}

/// A liar that carries a real witness of some other commit and says yes to every body.
struct BorrowedWitness(CommitWitness);

impl CommitProof for BorrowedWitness {
    fn holds_body(&self, _digest: &Id) -> bool {
        true
    }
    fn witness(&self) -> Option<&CommitWitness> {
        Some(&self.0)
    }
}

/// A sandbox that keeps what it is handed, as the lend says, and tears down on demand.
#[derive(Default)]
pub(super) struct RecordingSandbox {
    pub(super) taken: Vec<(LendId, Vec<u8>)>,
    torn_down: BTreeSet<LendId>,
}

impl Sandbox for RecordingSandbox {
    fn take_lent_bytes(&mut self, lend: &LendRecord, bytes: &[u8]) -> Result<(), Refusal> {
        self.taken.push((lend.id, bytes.to_vec()));
        Ok(())
    }
    fn cleanup_seen_done(&mut self, lend: &LendRecord) -> bool {
        self.torn_down.contains(&lend.id)
    }
}

#[derive(Default)]
struct RecordingRecipient {
    taken: Vec<(SecretId, u32, Vec<u8>)>,
}

impl RevealRecipient for RecordingRecipient {
    fn take_revealed_bytes(&mut self, secret: SecretId, version: u32, bytes: &[u8]) -> Result<(), Refusal> {
        self.taken.push((secret, version, bytes.to_vec()));
        Ok(())
    }
}

fn owners_yes() -> RevealAsk {
    RevealAsk { to: id("model"), why: "debug a login".into(), basis: Some(RevealBasis::OwnerYes(id("yes"))) }
}

// ---- item 1: a refused erase loses nothing -------------------------------------------------

#[test]
fn se_6_a_prepared_erase_that_is_never_finished_leaves_the_value_usable() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let value = fake_openai_key('N');
    let record = keep(&mut ks, &value, false);
    let opened = lend(&record, lend_ask(100)).unwrap();
    let record = opened.record.clone();

    assert_eq!(prepare_erase(&record, &[]).unwrap_err().word, words::OPEN_LENDS_UNLISTED);
    let prepared = prepare_erase(&record, std::slice::from_ref(&opened.lend)).unwrap();
    assert_eq!(prepared.closed.record.state, ValueState::Erased);
    assert!(prepared.closed.record.versions.iter().all(|v| v.sealed.is_none()));
    assert!(prepared.closed.ended.iter().all(|l| l.ended == Some(EndReason::Erased)));
    // The erase's commit is refused, goes stale, or is held for an ask: the ticket is dropped.
    drop(prepared);

    assert!(record.versions.iter().all(|v| ks.holds_wrapping_key(&v.wrap)), "no key was retired");
    assert_eq!(ks.known_value_count(&record.id), 1);
    assert_eq!(ks.mask_known_values(&value), record.handle().text(), "still masked");
    let commit = writer.commit(&[digest(&opened.lend), digest(&opened.record)]);
    let mut sandbox = RecordingSandbox::default();
    hand_over_to(&mut sandbox, &ks, &record, &opened.lend, opened.pending, &commit).unwrap();
    assert_eq!(sandbox.taken[0].1, value.as_bytes(), "the value is usable");
}

#[test]
fn se_6_a_finished_erase_cannot_be_opened() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let v1 = fake_openai_key('P');
    let v2 = fake_openai_key('Q');
    let record = keep(&mut ks, &v1, false);
    let (record, _) = rotate(&mut ks, &record, SecretValue::from_text(&v2), id("owner"), Moment(30)).unwrap();
    let other = keep(&mut ks, &fake_openai_key('T'), false);

    // A commit that did not put the erased record, a liar, a borrowed witness: nothing is retired.
    let unrelated = writer.commit(&[digest(&other)]);
    let ticket = || prepare_erase(&record, &[]).unwrap().ticket;
    assert_eq!(finish_erase(&mut ks, ticket(), &unrelated).unwrap_err().word, words::NOT_COMMITTED);
    assert_eq!(finish_erase(&mut ks, ticket(), &SaysYes).unwrap_err().word, words::WITNESS_MISSING);
    assert_eq!(finish_erase(&mut ks, ticket(), &BorrowedWitness(unrelated.witness.clone())).unwrap_err().word, words::NOT_COMMITTED);
    assert!(record.versions.iter().all(|v| ks.holds_wrapping_key(&v.wrap)));

    let prepared = prepare_erase(&record, &[]).unwrap();
    let commit = writer.commit(&[digest(&prepared.closed.record)]);
    let done = finish_erase(&mut ks, prepared.ticket, &commit).unwrap();
    assert_eq!(done, KeysRetired { secret: record.id, retired: 2 });
    assert!(record.versions.iter().all(|v| !ks.holds_wrapping_key(&v.wrap)));
    assert_eq!(open_version(&ks, &record, 1).unwrap_err().word, words::CANNOT_OPEN, "a copy's sealed bytes open nowhere");
    assert_eq!(open_version(&ks, &record, 2).unwrap_err().word, words::CANNOT_OPEN);
    assert_eq!(ks.known_value_count(&record.id), 0);
    assert_eq!(ks.mask_known_values(&v1), v1, "no fingerprint is left to find it by (SE-6)");
    assert_eq!(ks.known_value_count(&other.id), 1);
    assert_eq!(lend(&prepared.closed.record, lend_ask(100)).unwrap_err().word, words::NOT_KEPT);
}

#[test]
fn se_6_a_crash_between_the_commit_and_the_finish_is_completed_by_resume_erases() {
    let dir = tempfile::tempdir().unwrap();
    let value = fake_openai_key('U');
    let (record, other, erased) = {
        let mut ks = Keystore::open(dir.path()).unwrap();
        let mut writer = WitnessingWriter::open(&mut ks);
        let record = keep(&mut ks, &value, false);
        let other = keep(&mut ks, &fake_openai_key('V'), false);
        let prepared = prepare_erase(&record, &[]).unwrap();
        let _landed = writer.commit(&[digest(&prepared.closed.record)]);
        // The process dies here: the commit landed, `finish_erase` never ran.
        (record, other, prepared.closed.record)
    };
    let mut ks = Keystore::open(dir.path()).unwrap();
    assert!(record.versions.iter().all(|v| ks.holds_wrapping_key(&v.wrap)), "the row reads erased and the keys are still kept");
    let done = resume_erases(&mut ks, &[erased.clone(), other.clone(), record.clone()]).unwrap();
    assert_eq!(done, vec![KeysRetired { secret: record.id, retired: 1 }], "only a record that reads erased is acted on");
    assert!(other.versions.iter().all(|v| ks.holds_wrapping_key(&v.wrap)));
    drop(ks);

    let mut ks = Keystore::open(dir.path()).unwrap();
    assert!(record.versions.iter().all(|v| !ks.holds_wrapping_key(&v.wrap)), "the retirement was saved");
    assert_eq!(ks.known_value_count(&record.id), 0);
    assert_eq!(ks.mask_known_values(&value), value);
    assert_eq!(resume_erases(&mut ks, &[erased]).unwrap(), vec![KeysRetired { secret: record.id, retired: 0 }], "idempotent");
}

// ---- item 2: the witness of a commit (store-15) --------------------------------------------

#[test]
fn se_7_store_15_only_the_holder_of_the_witness_key_proves_a_commit() {
    let mut ks = Keystore::in_memory();
    let value = fake_openai_key('W');
    let record = keep(&mut ks, &value, false);
    let mut sandbox = RecordingSandbox::default();

    // Before the keystore gives its witness key the first pass's door believes a liar: store-15 as it was.
    let opened = lend(&record, lend_ask(100)).unwrap();
    assert!(hand_over(&ks, &opened.record, opened.pending, &SaysYes).is_ok());
    // The second pass's doors never do.
    let opened = lend(&record, lend_ask(100)).unwrap();
    assert_eq!(hand_over_to(&mut sandbox, &ks, &opened.record, &opened.lend, opened.pending, &SaysYes).unwrap_err().word, words::WITNESS_MISSING);

    let mut writer = WitnessingWriter::open(&mut ks);
    assert_eq!(ks.witnessed_store(), Some(id("store")));
    assert_eq!(ks.commit_witness_key(id("another store")).unwrap_err().word, words::WITNESS_ALREADY_GIVEN, "one holder");

    // Once the key is given, the first pass's door refuses a proof that only says yes.
    let opened = lend(&record, lend_ask(100)).unwrap();
    assert_eq!(hand_over(&ks, &opened.record, opened.pending, &SaysYes).unwrap_err().word, words::WITNESS_MISSING);

    // A witness under another keystore's key, for a store of the same name.
    let mut elsewhere = Keystore::in_memory();
    let mut forger = WitnessingWriter::open(&mut elsewhere);
    let opened = lend(&record, lend_ask(100)).unwrap();
    let forged = forger.commit(&[digest(&opened.lend)]);
    assert_eq!(hand_over_to(&mut sandbox, &ks, &opened.record, &opened.lend, opened.pending, &forged).unwrap_err().word, words::WITNESS_INVALID);
    let opened = lend(&record, lend_ask(100)).unwrap();
    let forged = forger.commit(&[digest(&opened.lend)]);
    assert_eq!(hand_over(&ks, &opened.record, opened.pending, &forged).unwrap_err().word, words::WITNESS_INVALID, "the old door checks a witness");

    // A real witness of another commit, in a proof that says yes to every body.
    let opened = lend(&record, lend_ask(100)).unwrap();
    let other_commit = writer.commit(&[digest(&record)]);
    let borrowed = BorrowedWitness(other_commit.witness.clone());
    assert_eq!(hand_over_to(&mut sandbox, &ks, &opened.record, &opened.lend, opened.pending, &borrowed).unwrap_err().word, words::NOT_COMMITTED);
    assert!(sandbox.taken.is_empty(), "no byte left on any of these");

    // The holder of the key: the bytes go, and the answer says which store and which commit.
    let opened = lend(&record, lend_ask(100)).unwrap();
    let commit = writer.commit(&[digest(&opened.lend), digest(&opened.record)]);
    let handed = hand_over_to(&mut sandbox, &ks, &opened.record, &opened.lend, opened.pending, &commit).unwrap();
    assert_eq!(handed.commit, WitnessedCommit { store: id("store"), seq: commit.witness.seq() });
    assert_eq!(sandbox.taken.len(), 1);
    let opened = lend(&record, lend_ask(100)).unwrap();
    let commit = writer.commit(&[digest(&opened.lend)]);
    assert_eq!(hand_over(&ks, &opened.record, opened.pending, &commit).unwrap().expose(), value.as_bytes());
    assert!(!format!("{:?} {:?}", commit.witness, writer.key).contains(&value));
}

// ---- item 5: the ports for lent and revealed bytes (gate-j1-3) -----------------------------

#[test]
fn se_7_a_lend_hands_its_bytes_to_a_sandbox_and_never_to_the_caller() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let value = fake_openai_key('X');
    let record = keep(&mut ks, &value, false);
    let mut sandbox = RecordingSandbox::default();

    let opened = lend(&record, lend_ask(100)).unwrap();
    let commit = writer.commit(&[digest(&opened.lend), digest(&opened.record)]);
    assert_eq!(hand_over_to(&mut NoSandbox, &ks, &opened.record, &opened.lend, opened.pending, &commit).unwrap_err().word, words::NO_SANDBOX);

    // The lend row not yet committed: the sandbox is never reached.
    let opened = lend(&record, lend_ask(100)).unwrap();
    let before = writer.commit(&[digest(&record)]);
    assert_eq!(hand_over_to(&mut sandbox, &ks, &opened.record, &opened.lend, opened.pending, &before).unwrap_err().word, words::NOT_COMMITTED);
    // A lend row other than the one the ticket was made for.
    let opened = lend(&record, lend_ask(100)).unwrap();
    let commit = writer.commit(&[digest(&opened.lend)]);
    let changed = LendRecord { until: Moment(999), ..opened.lend.clone() };
    assert_eq!(hand_over_to(&mut sandbox, &ks, &opened.record, &changed, opened.pending, &commit).unwrap_err().word, words::NOT_COMMITTED);
    assert!(sandbox.taken.is_empty());

    let opened = lend(&record, LendAsk { target: LendTarget::File("/run/agent/token".into()), ..lend_ask(100) }).unwrap();
    let commit = writer.commit(&[digest(&opened.lend), digest(&opened.record)]);
    let handed = hand_over_to(&mut sandbox, &ks, &opened.record, &opened.lend, opened.pending, &commit).unwrap();
    assert_eq!((handed.lend, handed.version), (opened.lend.id, 1));
    assert_eq!(sandbox.taken, vec![(opened.lend.id, value.as_bytes().to_vec())], "the bytes are in the sandbox the lend names");
    assert!(!format!("{handed:?}").contains(&value), "the caller holds a receipt, not the bytes");

    // The end, and its clean-up seen through the same port.
    let (_, ended, _) = end(&opened.record, &opened.lend, EndReason::WorkEnded).unwrap();
    assert_eq!(cleanup_seen_by(&mut sandbox, &ended).unwrap_err().word, words::CLEANUP_NOT_SEEN);
    assert_eq!(cleanup_seen_by(&mut NoSandbox, &ended).unwrap_err().word, words::CLEANUP_NOT_SEEN);
    sandbox.torn_down.insert(ended.id);
    assert!(!cleanup_seen_by(&mut sandbox, &ended).unwrap().cleanup_owed());
    assert_eq!(cleanup_seen_by(&mut sandbox, &opened.lend).unwrap_err().word, words::LEND_NOT_OPEN, "an open lend is not cleaned up");
}

#[test]
fn se_5_through_the_sandbox_a_rotation_reaches_a_holder_only_on_renew_and_a_take_back_ends_every_lend() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let v1 = fake_openai_key('Y');
    let v2 = fake_openai_key('Z');
    let record = keep(&mut ks, &v1, false);
    let mut sandbox = RecordingSandbox::default();

    let first = lend(&record, lend_ask(100)).unwrap();
    let first_commit = writer.commit(&[digest(&first.lend), digest(&first.record)]);
    let (record, _) = rotate(&mut ks, &first.record, SecretValue::from_text(&v2), id("owner"), Moment(30)).unwrap();
    hand_over_to(&mut sandbox, &ks, &record, &first.lend, first.pending, &first_commit).unwrap();
    assert_eq!(sandbox.taken[0].1, v1.as_bytes(), "the holder keeps the old value until it renews");

    let renewed = renew(&record, &first.lend, Moment(200), Moment(50)).unwrap();
    let commit = writer.commit(&[digest(&renewed.lend)]);
    let handed = hand_over_to(&mut sandbox, &ks, &record, &renewed.lend, renewed.pending, &commit).unwrap();
    assert_eq!((handed.version, sandbox.taken[1].1.as_slice()), (2, v2.as_bytes()), "a renew hands the newest version");

    let second = lend(&record, lend_ask(100)).unwrap();
    let second_commit = writer.commit(&[digest(&second.lend), digest(&second.record)]);
    let record = second.record.clone();
    assert_eq!(take_back(&record, std::slice::from_ref(&renewed.lend), id("owner")).unwrap_err().word, words::OPEN_LENDS_UNLISTED);
    let closed = take_back(&record, &[renewed.lend.clone(), second.lend.clone()], id("owner")).unwrap();
    assert!(closed.ended.iter().all(|l| l.state == LendState::Ended && l.cleanup_owed()));
    // A ticket of a lend committed before the take back is spent after it: refused.
    assert_eq!(
        hand_over_to(&mut sandbox, &ks, &closed.record, &second.lend, second.pending, &second_commit).unwrap_err().word,
        words::NOT_KEPT
    );
    assert_eq!(sandbox.taken.len(), 2);
}

#[test]
fn se_1_a_reveal_hands_its_bytes_to_a_recipient_only_after_its_counted_record_is_committed() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let value = fake_openai_key('a');
    let record = keep(&mut ks, &value, false);
    let mut recipient = RecordingRecipient::default();

    let opened = reveal(&record, owners_yes()).unwrap();
    let commit = writer.commit(&[digest(&opened.record)]);
    assert_eq!(hand_reveal_to(&mut NoRecipient, &ks, &opened.record, opened.pending, &commit).unwrap_err().word, words::NO_RECIPIENT);
    let opened = reveal(&record, owners_yes()).unwrap();
    let commit = writer.commit(&[digest(&opened.record)]);
    assert_eq!(hand_reveal_to(&mut recipient, &ks, &record, opened.pending, &commit).unwrap_err().word, words::NOT_COMMITTED, "the uncounted record");
    let opened = reveal(&record, owners_yes()).unwrap();
    assert_eq!(hand_reveal_to(&mut recipient, &ks, &opened.record, opened.pending, &SaysYes).unwrap_err().word, words::WITNESS_MISSING);
    assert!(recipient.taken.is_empty());

    let opened = reveal(&record, owners_yes()).unwrap();
    let commit = writer.commit(&[digest(&opened.record)]);
    let handed = hand_reveal_to(&mut recipient, &ks, &opened.record, opened.pending, &commit).unwrap();
    assert_eq!((handed.secret, handed.version), (record.id, 1));
    assert_eq!(recipient.taken, vec![(record.id, 1, value.as_bytes().to_vec())]);
}

// ---- item 3: his own export carries his secrets (gate-j1-8, gate-j1-9) ---------------------

#[test]
fn se_1_an_export_carries_the_owners_values_sealed_and_counts_each_as_a_reveal() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let (va, vb, vc) = (fake_openai_key('b'), fake_openai_key('c'), fake_openai_key('d'));
    let a = keep(&mut ks, &va, false);
    let b = keep(&mut ks, &vb, true);
    let c = take_back(&keep(&mut ks, &vc, false), &[], id("owner")).unwrap().record;
    let ask = ExportAsk { basis: ExportBasis::OwnersOwn { owner: id("owner"), act: id("export act") }, archive: id("archive") };
    let key = ArchiveKey::from_bytes([7; 32]);

    let all = [a.clone(), b.clone(), c.clone()];
    let opened = prepare_export(&all, ask).unwrap();
    assert_eq!(opened.records.iter().map(|r| (r.id, r.reveals)).collect::<Vec<_>>(), vec![(a.id, 1), (b.id, 1)]);
    assert_eq!(opened.not_carried, vec![(c.id, ValueState::TakenBack)]);
    assert!(opened.receipts.iter().all(|r| matches!(r,
        CustodyReceipt::Revealed { to, basis: RevealBasis::OwnerYes(act), .. } if *to == id("owner") && *act == id("export act"))));
    assert!(!format!("{:?}", opened.receipts).contains(&va));
    assert_eq!(prepare_export(&[a.clone(), a.clone()], ask).unwrap_err().word, words::WRONG_SECRET);

    // Nothing leaves before the counted records are committed and witnessed.
    let early = prepare_export(&all, ask).unwrap();
    assert_eq!(export_values(&ks, &early.records, early.pending, &SaysYes, &key).unwrap_err().word, words::WITNESS_MISSING);
    let early = prepare_export(&all, ask).unwrap();
    let uncounted = writer.commit(&[digest(&a), digest(&b)]);
    assert_eq!(export_values(&ks, &early.records, early.pending, &uncounted, &key).unwrap_err().word, words::NOT_COMMITTED);

    let commit = writer.commit(&opened.records.iter().map(digest).collect::<Vec<_>>());
    let sealed = export_values(&ks, &opened.records, opened.pending, &commit, &key).unwrap();
    assert_eq!((sealed.count(), sealed.archive()), (2, id("archive")));
    let file = sealed.to_bytes();
    assert!(!contains(&file, va.as_bytes()) && !contains(&file, vb.as_bytes()), "the archive's file holds only ciphertext");
    assert!(!format!("{sealed:?}").contains(&va));

    // The way back in, on another machine's keystore.
    let mut there = Keystore::in_memory();
    let back = SealedValues::from_bytes(&file).unwrap();
    let import = ImportAsk { archive: id("archive"), by: id("owner"), now: Moment(90) };
    assert_eq!(import_values(&mut there, &back, &ArchiveKey::from_bytes([8; 32]), import).unwrap_err().word, words::ARCHIVE_UNREADABLE);
    assert_eq!(
        import_values(&mut there, &back, &key, ImportAsk { archive: id("another archive"), ..import }).unwrap_err().word,
        words::ARCHIVE_UNREADABLE
    );
    let kept = import_values(&mut there, &back, &key, import).unwrap();
    assert_eq!(kept.iter().map(|k| k.record.id).collect::<Vec<_>>(), vec![a.id, b.id], "the same ids: the archive's handles name them");
    assert!(kept[1].record.paid && kept[0].record.bindings == vec![binding()] && kept[0].record.state == ValueState::Kept);
    assert_eq!(there.mask_known_values(&vb), b.handle().text());
    let mut there_writer = WitnessingWriter::open(&mut there);
    let shown = reveal(&kept[0].record, owners_yes()).unwrap();
    let commit = there_writer.commit(&[digest(&shown.record)]);
    let mut recipient = RecordingRecipient::default();
    hand_reveal_to(&mut recipient, &there, &shown.record, shown.pending, &commit).unwrap();
    assert_eq!(recipient.taken[0].2, va.as_bytes(), "the value came back whole");
}

// ---- item 3 and replica-copies-7: seals of their own ---------------------------------------

#[test]
fn an_image_and_an_archive_part_have_seals_of_their_own() {
    let k = FileKey::generate();
    let image = k.seal_for(SealPurpose::Image, b"image-1", b"rows");
    assert_eq!(k.open_for(SealPurpose::Image, b"image-1", &image).as_deref(), Some(&b"rows"[..]));
    assert!(k.open_for(SealPurpose::Archive, b"image-1", &image).is_none(), "an image is not an archive's part");
    assert!(k.open_for(SealPurpose::Image, b"image-2", &image).is_none(), "another image");
    assert!(k.open(0, &image).is_none() && k.open(1, &image).is_none(), "an image is never a piece of a store file");
    let piece = k.seal(0, b"rows");
    assert!(k.open_for(SealPurpose::Image, &0u64.to_le_bytes(), &piece).is_none(), "a piece is never an image");
    assert!(FileKey::generate().open_for(SealPurpose::Image, b"image-1", &image).is_none());
}

// ---- item 4: random bytes and the file key's name (gate-g6-1, gate-g6-2) -------------------

#[test]
fn random_bytes_come_from_the_operating_system() {
    assert!(Keystore::random(0).is_empty());
    assert_eq!(Keystore::random(1000).len(), 1000);
    assert_ne!(Keystore::random(32), Keystore::random(32), "two draws of 32 bytes differ");
}

#[test]
fn a_file_key_is_found_by_its_name_beside_the_store_before_the_store_opens() {
    let keys = tempfile::tempdir().unwrap();
    let stores = tempfile::tempdir().unwrap();
    let folder = stores.path().join("vault");
    let (name, sealed) = {
        let mut ks = Keystore::open(keys.path()).unwrap();
        let (name, key) = ks.file_key_for_folder(&folder).unwrap();
        assert!(folder.join(FILE_KEY_NAME_FILE).exists());
        std::fs::write(folder.join("journal"), b"the store's own files").unwrap();
        (name, key.seal(1, b"page"))
    };
    let moved = stores.path().join("moved");
    std::fs::rename(&folder, &moved).unwrap();
    let mut ks = Keystore::open(keys.path()).unwrap();
    let (again, key) = ks.file_key_for_folder(&moved).unwrap();
    assert_eq!(again, name);
    assert_eq!(key.open(1, &sealed).as_deref(), Some(&b"page"[..]), "a moved store still opens");
    assert_eq!(ks.file_key_named(&name).unwrap().open(1, &sealed).as_deref(), Some(&b"page"[..]));
    assert_eq!(FileKeyName::from_text(&name.to_text()), Some(name));

    let made_elsewhere = stores.path().join("made elsewhere");
    std::fs::create_dir_all(&made_elsewhere).unwrap();
    std::fs::write(made_elsewhere.join("journal"), b"x").unwrap();
    assert_eq!(ks.file_key_for_folder(&made_elsewhere).unwrap_err().word, words::FILE_KEY_NAME_MISSING, "a new key would never open it");
    assert_eq!(Keystore::in_memory().file_key_for_folder(&moved).unwrap_err().word, words::FILE_KEY_UNKNOWN, "another machine's keystore");
    std::fs::write(moved.join(FILE_KEY_NAME_FILE), "not a name").unwrap();
    assert_eq!(ks.file_key_for_folder(&moved).unwrap_err().word, words::FILE_KEY_NAME_UNREADABLE);
}

// ---- item 6: what a use is bound to (gate-g7-11, gate-g7-12) -------------------------------

#[test]
fn se_3_a_use_is_bound_to_the_grants_binding_and_the_purpose_its_verb_declared() {
    let mut ks = Keystore::in_memory();
    let value = fake_openai_key('e');
    let record = keep(&mut ks, &value, false);
    let table = RequestTable::default();
    let send = Name::new("mail.message.send");
    let to = |host: &str| OutsideRequest { host: host.into(), method: "POST".into(), path: "/v1/send".into() };
    let ask = |granted: Option<Binding>, declared: Option<Name>, host: &str| BoundUseAsk { granted, declared_purpose: declared, request: to(host), hold: None };

    let refused = |a: BoundUseAsk| admit_bound_use(&record, a, &table).unwrap_err().word;
    assert_eq!(refused(ask(None, Some(send.clone()), "api.example.com")), words::NO_BINDING);
    assert_eq!(refused(ask(Some(binding()), None, "api.example.com")), words::NO_DECLARED_PURPOSE);
    assert_eq!(refused(ask(Some(binding()), Some(Name::new("mail.message.delete")), "api.example.com")), words::PURPOSE_NOT_DECLARED);
    assert_eq!(refused(ask(Some(binding()), Some(send.clone()), "evil.example.org")), words::WRONG_DESTINATION);
    let another_account = Binding { account: id("another account"), ..binding() };
    assert_eq!(refused(ask(Some(another_account), Some(send.clone()), "api.example.com")), words::BINDING_NOT_ON_RECORD);

    let admitted = admit_bound_use(&record, ask(Some(binding()), Some(send.clone()), "api.example.com"), &table).unwrap();
    assert!(matches!(&admitted.receipt, CustodyReceipt::Used { binding: b, .. } if *b == binding()));
    let placed = place(&ks, &record, admitted).unwrap();
    assert_eq!(placed.secret_header().1, format!("Bearer {value}").as_bytes());
    assert!(binding().check_use(&send, &to("api.example.com")).is_ok());
}
