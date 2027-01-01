//! A store commit must precede destructive erasure or transfer of bytes.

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
pub(super) struct RecordingRecipient {
    pub(super) taken: Vec<(SecretId, u32, Vec<u8>)>,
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


#[test]
fn se_6_a_finished_erase_cannot_be_opened() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let v1 = fake_openai_key('P');
    let v2 = fake_openai_key('Q');
    let record = keep(&mut ks, &v1, false);
    let (record, _) = rotate(
        &mut ks,
        &record,
        SecretValue::from_text(&v2),
        id("owner"),
        Moment(30),
    )
    .unwrap();
    let other = keep(&mut ks, &fake_openai_key('T'), false);

    let unrelated = writer.commit(&[digest(&other)]);
    let borrowed = BorrowedWitness(unrelated.witness.clone());
    let refusals: [(&dyn CommitProof, Name); 3] = [
        (&unrelated, words::NOT_COMMITTED),
        (&SaysYes, words::WITNESS_MISSING),
        (&borrowed, words::NOT_COMMITTED),
    ];
    for (proof, word) in refusals {
        let prepared = prepare_erase(&record, &[]).unwrap();
        assert_refused(finish_erase(&mut ks, prepared.ticket, proof), word);
        for version in &record.versions {
            assert!(ks.holds_wrapping_key(&version.wrap));
        }
    }

    let prepared = prepare_erase(&record, &[]).unwrap();
    let erased = &prepared.closed.record;
    let commit = writer.commit(&[digest(erased)]);
    let done = finish_erase(&mut ks, prepared.ticket, &commit).unwrap();
    assert_eq!(done, KeysRetired { secret: record.id, retired: 2 });
    assert_eq!(record.versions.len(), 2);
    for (index, version) in record.versions.iter().enumerate() {
        assert!(!ks.holds_wrapping_key(&version.wrap));
        assert_refused(open_version(&ks, &record, index as u32 + 1), words::CANNOT_OPEN);
    }
    assert_eq!(ks.known_value_count(&record.id), 0);
    assert_eq!(ks.mask_known_values(&v1), v1);
    assert_eq!(ks.known_value_count(&other.id), 1);
    assert_refused(lend(erased, lend_ask(100)), words::NOT_KEPT);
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


#[test]
fn se_7_store_15_only_the_holder_of_the_witness_key_proves_a_commit() {
    let mut ks = Keystore::in_memory();
    let value = fake_openai_key('W');
    let record = keep(&mut ks, &value, false);
    let mut sandbox = RecordingSandbox::default();

    let no_witness = |ks: &Keystore, sandbox: &mut RecordingSandbox| {
        let opened = lend(&record, lend_ask(100)).unwrap();
        assert_refused(deliver(ks, sandbox, opened, &SaysYes), words::WITNESS_MISSING);
        assert!(sandbox.taken.is_empty());
    };
    no_witness(&ks, &mut sandbox);
    let mut writer = WitnessingWriter::open(&mut ks);
    assert_eq!(ks.witnessed_store(), Some(id("store")));
    assert_refused(ks.commit_witness_key(id("another store")), words::WITNESS_ALREADY_GIVEN);
    no_witness(&ks, &mut sandbox);

    // Same store name, different keystore.
    let mut elsewhere = Keystore::in_memory();
    let mut forger = WitnessingWriter::open(&mut elsewhere);
    let opened = lend(&record, lend_ask(100)).unwrap();
    let forged = forger.commit(&[digest(&opened.lend)]);
    assert_refused(deliver(&ks, &mut sandbox, opened, &forged), words::WITNESS_INVALID);

    let opened = lend(&record, lend_ask(100)).unwrap();
    let borrowed = BorrowedWitness(writer.commit(&[digest(&record)]).witness);
    assert_refused(deliver(&ks, &mut sandbox, opened, &borrowed), words::NOT_COMMITTED);
    assert!(sandbox.taken.is_empty());

    let opened = lend(&record, lend_ask(100)).unwrap();
    let id_issued = opened.lend.id;
    let commit = writer.commit(&[digest(&opened.lend), digest(&opened.record)]);
    let handed = deliver(&ks, &mut sandbox, opened, &commit).unwrap();
    assert_eq!(handed.commit, WitnessedCommit { store: id("store"), seq: commit.witness.seq() });
    assert!(!format!("{:?} {:?}", commit.witness, writer.key).contains(&value));
    assert_eq!(sandbox.taken, [(id_issued, value.into_bytes())]);
}

fn deliver(
    ks: &Keystore,
    sandbox: &mut dyn Sandbox,
    opened: LendOpened,
    proof: &dyn CommitProof,
) -> Result<LendHandedOver, Refusal> {
    hand_over_to(sandbox, ks, &opened.record, &opened.lend, opened.pending, proof)
}

#[test]
fn se_7_a_lend_hands_its_bytes_to_a_sandbox_and_never_to_the_caller() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let value = fake_openai_key('X');
    let record = keep(&mut ks, &value, false);
    let mut sandbox = RecordingSandbox::default();
    let issue = || lend(&record, lend_ask(100)).unwrap();

    let opened = issue();
    let commit = writer.commit(&[digest(&opened.lend), digest(&opened.record)]);
    assert_refused(deliver(&ks, &mut NoSandbox, opened, &commit), words::NO_SANDBOX);
    let before = writer.commit(&[digest(&record)]);
    assert_refused(deliver(&ks, &mut sandbox, issue(), &before), words::NOT_COMMITTED);

    let mut changed = issue();
    let commit = writer.commit(&[digest(&changed.lend)]);
    changed.lend.until = Moment(999);
    assert_refused(deliver(&ks, &mut sandbox, changed, &commit), words::NOT_COMMITTED);
    assert!(sandbox.taken.is_empty());

    let target = LendTarget::File("/run/agent/token".into());
    let opened = lend(&record, LendAsk { target, ..lend_ask(100) }).unwrap();
    let commit = writer.commit(&[digest(&opened.lend), digest(&opened.record)]);
    let handed = hand_over_to(
        &mut sandbox, &ks, &opened.record, &opened.lend, opened.pending, &commit,
    ).unwrap();
    assert_eq!((handed.lend, handed.version), (opened.lend.id, 1));
    assert!(!format!("{handed:?}").contains(&value));
    assert_eq!(sandbox.taken, [(opened.lend.id, value.into_bytes())]);

    let (_, ended, _) = end(&opened.record, &opened.lend, EndReason::WorkEnded).unwrap();
    assert_refused(cleanup_seen_by(&mut sandbox, &ended), words::CLEANUP_NOT_SEEN);
    assert_refused(cleanup_seen_by(&mut NoSandbox, &ended), words::CLEANUP_NOT_SEEN);
    sandbox.torn_down.insert(ended.id);
    assert!(!cleanup_seen_by(&mut sandbox, &ended).unwrap().cleanup_owed());
    assert_refused(cleanup_seen_by(&mut sandbox, &opened.lend), words::LEND_NOT_OPEN);
}

#[test]
fn se_1_a_reveal_hands_its_bytes_to_a_recipient_only_after_its_counted_record_is_committed() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let value = fake_openai_key('a');
    let record = keep(&mut ks, &value, false);
    let mut recipient = RecordingRecipient::default();
    let issue = || reveal(&record, owners_yes()).unwrap();

    let opened = issue();
    let commit = writer.commit(&[digest(&opened.record)]);
    let missing = hand_reveal_to(&mut NoRecipient, &ks, &opened.record, opened.pending, &commit);
    assert_refused(missing, words::NO_RECIPIENT);

    let opened = issue();
    let commit = writer.commit(&[digest(&opened.record)]);
    let uncounted = hand_reveal_to(&mut recipient, &ks, &record, opened.pending, &commit);
    assert_refused(uncounted, words::NOT_COMMITTED);

    let opened = issue();
    let claimed = hand_reveal_to(&mut recipient, &ks, &opened.record, opened.pending, &SaysYes);
    assert_refused(claimed, words::WITNESS_MISSING);
    assert!(recipient.taken.is_empty());

    let opened = issue();
    let commit = writer.commit(&[digest(&opened.record)]);
    let handed = hand_reveal_to(&mut recipient, &ks, &opened.record, opened.pending, &commit).unwrap();
    assert_eq!((handed.secret, handed.version), (record.id, 1));
    assert_eq!(recipient.taken, [(record.id, 1, value.into_bytes())]);
}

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

#[test]
fn sealed_image_fix_hold_keystore_lists_file_key_names() {
    let keys = tempfile::tempdir().unwrap();
    let expected = {
        let mut ks = Keystore::open(keys.path()).unwrap();
        assert!(ks.file_key_names().is_empty());
        let (a, _) = ks.new_file_key().unwrap();
        let (b, _) = ks.new_file_key().unwrap();
        let (c, _) = ks.new_file_key().unwrap();
        let mut expected = vec![a, b, c];
        expected.sort();
        assert_eq!(ks.file_key_names(), expected);
        expected
    };
    let reopened = Keystore::open(keys.path()).unwrap();
    assert_eq!(reopened.file_key_names(), expected);
    for name in &expected {
        assert!(reopened.file_key_named(name).is_ok());
    }
    let read_only = Keystore::read(keys.path()).unwrap();
    assert_eq!(read_only.file_key_names(), expected);
}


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
