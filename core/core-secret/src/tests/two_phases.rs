//! Card T27: every move of custody has two phases in one order. Each test calls the two phases
//! apart and stops between them. Cards T26 (sealed for a machine) and the joins (one binary, one
//! id rule) are at the end.

use super::second_pass::{WitnessingWriter, digest};
use super::*;
use crate::custody::{resume_retires, retire_after, CarriedCustody, CustodySection, ExportAsk, ExportBasis, deposit, deposit_travelled, seal_value_for_custody, import_kept_value, prepare_export, put_deposited, rotate_deposited, sweep_deposits, write_custody_handles, write_custody_section};
use core_base::register::Refusal;

fn put_ask() -> PutAsk {
    PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) }
}

fn no_record(_: &SecretId) -> Result<Option<CustodyRecord>, Refusal> {
    Ok(None)
}

// ---- a move that adds: saved first as pending, named by the commit after ---------------------

#[test]
fn t27_a_held_put_that_is_refused_leaves_no_row_and_no_key() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let value = fake_openai_key('p');
    // Phase one, before `call`: the host deposits; the act's input carries the handle alone.
    let pending = deposit(&mut ks, SecretValue::from_text(&value), None).unwrap();
    let act_input = postcard::to_allocvec(&pending).unwrap();
    assert!(!contains(&act_input, value.as_bytes()), "a held put holds a handle, never the value");
    assert!(ks.is_saved() && ks.holds_wrapping_key(&pending.0), "the key is saved before any row names it");
    assert_eq!(ks.mask_known_values(&value), Handle(pending.secret_of_put()).text(), "masked from the deposit on");

    // The put is held for an ask: the deposit waits for as long as an open act names it.
    let held: BTreeSet<_> = [pending].into();
    assert_eq!(sweep_deposits(&mut ks, &held, &no_record).unwrap().waiting, 1);
    assert!(ks.holds_wrapping_key(&pending.0));
    // A failed read of the Store drops nothing.
    let unreadable = |_: &SecretId| Err(Refusal::new(words::KEYSTORE_IO, "the store cannot be read now"));
    assert!(sweep_deposits(&mut ks, &BTreeSet::new(), &unreadable).is_err());
    assert!(ks.holds_wrapping_key(&pending.0));

    // The ask is refused: no commit, so no row; no open act names the deposit any more.
    let swept = sweep_deposits(&mut ks, &BTreeSet::new(), &no_record).unwrap();
    assert_eq!((swept.dropped, swept.kept, swept.waiting), (1, 0, 0));
    assert!(!ks.holds_wrapping_key(&pending.0), "no key");
    assert!(ks.pending_deposits().is_empty());
    assert_eq!(ks.known_value_count(&pending.secret_of_put()), 0, "no fingerprint");
    assert_eq!(ks.mask_known_values(&value), value);
    assert_eq!(put_deposited(&ks, pending, put_ask()).unwrap_err().word, words::NO_DEPOSIT, "a put tried again after the sweep is refused");
    drop(ks);
    let again = Keystore::open(folder.path()).unwrap();
    assert!(!again.holds_wrapping_key(&pending.0) && again.pending_deposits().is_empty(), "also on disk");
}

#[test]
fn t27_a_put_cut_after_its_commit_is_kept_at_the_next_open() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let value = fake_openai_key('q');
    let pending = deposit(&mut ks, SecretValue::from_text(&value), None).unwrap();
    // Phase two is pure: the body reads the deposit and gives the rows; the keystore is not written.
    let kept = put_deposited(&ks, pending, put_ask()).unwrap();
    assert!(ks.is_saved());
    assert_eq!(kept.record.id, pending.secret_of_put(), "one deposit, one id: a put tried again names the same row");
    assert_eq!(put_deposited(&ks, pending, put_ask()).unwrap().record, kept.record);
    // The commit lands, and the process stops before anything else.
    drop(ks);

    let mut ks = Keystore::open(folder.path()).unwrap();
    assert_eq!(ks.pending_deposits().len(), 1);
    let committed = kept.record.clone();
    let read = move |secret: &SecretId| Ok((*secret == committed.id).then(|| committed.clone()));
    let swept = sweep_deposits(&mut ks, &BTreeSet::new(), &read).unwrap();
    assert_eq!((swept.kept, swept.dropped), (1, 0), "no open act names it, and a committed record does: it is kept");
    assert!(ks.pending_deposits().is_empty() && ks.holds_wrapping_key(&pending.0));
    assert_eq!(sweep_deposits(&mut ks, &BTreeSet::new(), &no_record).unwrap(), Default::default(), "a later sweep with a short answer cannot touch a kept key");
    assert!(ks.holds_wrapping_key(&pending.0));

    let mut writer = WitnessingWriter::open(&mut ks);
    let shown = reveal(&kept.record, RevealAsk { to: id("owner"), why: "check".into(), basis: Some(RevealBasis::OwnerYes(id("yes"))) }).unwrap();
    let commit = writer.commit(&[digest(&shown.record)]);
    let mut recipient = Taken::default();
    hand_reveal_to(&mut recipient, &ks, &shown.record, shown.pending, &commit).unwrap();
    assert_eq!(recipient.0[0].2.as_deref(), Some(value.as_bytes()), "the value opens");
}

#[test]
fn t27_a_refused_rotation_leaves_the_record_and_its_value_as_they_were() {
    let mut ks = Keystore::in_memory();
    let (old, new) = (fake_openai_key('r'), fake_openai_key('s'));
    let record = keep(&mut ks, &old, false);
    let record_now = record.clone();
    let read = move |_: &SecretId| Ok(Some(record_now.clone()));
    sweep_deposits(&mut ks, &BTreeSet::new(), &read).unwrap();

    let pending = deposit(&mut ks, SecretValue::from_text(&new), Some(record.id)).unwrap();
    assert_eq!(put_deposited(&ks, pending, put_ask()).unwrap_err().word, words::WRONG_SECRET, "a deposit for a rotation is no put");
    let (rotated, receipt) = rotate_deposited(&ks, &record, pending, id("owner"), Moment(30)).unwrap();
    assert!(matches!(receipt, CustodyReceipt::Rotated { from: 1, to: 2, .. }));
    assert_eq!(rotate_deposited(&ks, &rotated, pending, id("owner"), Moment(31)).unwrap_err().word, words::DEPOSIT_ALREADY_NAMED);
    // The rotation's commit is refused: the committed record is still the old one.
    assert_eq!(sweep_deposits(&mut ks, &BTreeSet::new(), &read).unwrap().dropped, 1);
    assert!(!ks.holds_wrapping_key(&pending.0) && ks.holds_wrapping_key(&record.versions[0].wrap));
    assert_eq!(ks.mask_known_values(&old), record.handle().text(), "the old value is kept and masked");
    assert_eq!(ks.mask_known_values(&new), new, "the refused value left no fingerprint");
    assert_eq!(open_version(&ks, &record, 1).unwrap(), old.as_bytes());
}

#[test]
fn t27_a_value_that_must_travel_goes_sealed_for_the_machine_that_holds_custody() {
    let mut custody_machine = Keystore::in_memory();
    let to = custody_machine.receiving_key().unwrap();
    let value = fake_openai_key('w');
    // On the machine where the owner types it: sealed for the custody machine, bound to the act.
    let policy = crate::PolicyRead::never_changed();
    let travelling = seal_value_for_custody(&policy, &to, &SecretValue::from_text(&value), b"request 1").unwrap().sealed().unwrap().into_parts().0;
    assert!(!contains(&postcard::to_allocvec(&travelling).unwrap(), value.as_bytes()), "the act carries ciphertext");
    assert_eq!(seal_value_for_custody(&policy, &to, &SecretValue::new(Vec::new()), b"request 1").unwrap_err().word, words::EMPTY_VALUE);

    let mut another = Keystore::in_memory();
    another.receiving_key().unwrap();
    assert_eq!(deposit_travelled(&mut another, &policy, &travelling, b"request 1", None).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    assert_eq!(deposit_travelled(&mut custody_machine, &policy, &travelling, b"request 2", None).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    assert!(custody_machine.pending_deposits().is_empty() && another.pending_deposits().is_empty(), "a refused envelope deposits nothing");

    let pending = deposit_travelled(&mut custody_machine, &policy, &travelling, b"request 1", None).unwrap();
    let kept = put_deposited(&custody_machine, pending, put_ask()).unwrap();
    assert_eq!(open_version(&custody_machine, &kept.record, 1).unwrap(), value.as_bytes());
    assert_eq!(custody_machine.mask_known_values(&value), kept.handle.text());
}

// ---- a move that destroys: the intent commits first, the keys go after it -------------------------

#[test]
fn t27_a_take_back_retires_its_keys_only_after_its_commit_and_an_older_record_then_opens_nothing() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let value = fake_openai_key('x');
    let kept = keep(&mut ks, &value, false);
    let closed = take_back(&kept, &[], id("owner")).unwrap();
    // The take-back's commit is refused: nothing was destroyed, the value is usable.
    let other = writer.commit(&[digest(&kept)]);
    assert_eq!(retire_after(&mut ks, &closed.record, &other).unwrap_err().word, words::NOT_COMMITTED);
    assert_eq!(retire_after(&mut ks, &closed.record, &super::second_pass::SaysYes).unwrap_err().word, words::WITNESS_MISSING);
    assert_eq!(open_version(&ks, &kept, 1).unwrap(), value.as_bytes());

    // It commits; the keys go after it.
    let commit = writer.commit(&[digest(&closed.record)]);
    assert_eq!(retire_after(&mut ks, &closed.record, &commit).unwrap().retired, 1);
    assert_eq!(open_version(&ks, &kept, 1).unwrap_err().word, words::CANNOT_OPEN, "the record of an older image opens nothing");
    assert_eq!(ks.mask_known_values(&value), kept.handle().text(), "and the value stays masked (SE-4)");
    assert_eq!(retire_after(&mut ks, &closed.record, &commit).unwrap().retired, 0, "done once");
}

#[test]
fn t27_the_old_key_of_a_rotation_goes_after_its_commit_also_when_a_stop_cut_the_step() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let (old, new) = (fake_openai_key('y'), fake_openai_key('z'));
    let kept = keep(&mut ks, &old, false);
    let pending = deposit(&mut ks, SecretValue::from_text(&new), Some(kept.id)).unwrap();
    let (rotated, _) = rotate_deposited(&ks, &kept, pending, id("owner"), Moment(30)).unwrap();
    // The commit lands and the process stops before the step: the keystore is opened again.
    drop(ks);
    let mut ks = Keystore::open(folder.path()).unwrap();
    // Nothing is lost, the step is owed.
    assert_eq!(open_version(&ks, &kept, 1).unwrap(), old.as_bytes());
    // At the next open the record of an older image asks for no live key; the committed one retires the old key.
    assert_eq!(resume_retires(&mut ks, std::slice::from_ref(&kept)).unwrap()[0].retired, 0);
    assert_eq!(resume_retires(&mut ks, std::slice::from_ref(&rotated)).unwrap()[0].retired, 1);
    assert_eq!(open_version(&ks, &rotated, 2).unwrap(), new.as_bytes(), "the newest version opens");
    assert_eq!(open_version(&ks, &kept, 1).unwrap_err().word, words::CANNOT_OPEN, "no check-out of the old value through an old record");
    assert_eq!(ks.mask_known_values(&old), kept.handle().text(), "the rotated value stays masked (SE-4)");
    assert_eq!(resume_retires(&mut ks, std::slice::from_ref(&kept)).unwrap()[0].retired, 0, "an older record never retires the newest key");
    assert_eq!(open_version(&ks, &rotated, 2).unwrap(), new.as_bytes());
    drop(ks);
    let ks = Keystore::open(folder.path()).unwrap();
    assert_eq!(open_version(&ks, &kept, 1).unwrap_err().word, words::CANNOT_OPEN, "the retire is on disk");
    assert_eq!(open_version(&ks, &rotated, 2).unwrap(), new.as_bytes());
}

// ---- a move that lets bytes out: the Owner's archive --------------------------------------------

#[derive(Default)]
struct Taken(Vec<(Handle, Option<CarriedCustody>, Option<Vec<u8>>)>);

impl CustodySection for Taken {
    fn take_kept_value(&mut self, handle: Handle, custody: &CarriedCustody, value: Option<&[u8]>) -> Result<(), Refusal> {
        self.0.push((handle, Some(custody.clone()), value.map(<[u8]>::to_vec)));
        Ok(())
    }
}

impl crate::custody::RevealRecipient for Taken {
    fn take_revealed_bytes(&mut self, secret: SecretId, _version: u32, bytes: &[u8]) -> Result<(), Refusal> {
        self.0.push((Handle(secret), None, Some(bytes.to_vec())));
        Ok(())
    }
}

#[test]
fn t27_an_archive_taken_out_and_brought_back_keeps_every_binding() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let (va, vb) = (fake_openai_key('t'), fake_openai_key('u'));
    let a = keep(&mut ks, &va, false);
    let b = keep(&mut ks, &vb, true);
    let all = [a.clone(), b.clone()];
    let ask = ExportAsk { basis: ExportBasis::OwnersOwn { owner: id("owner"), act: id("export act") }, archive: id("archive") };

    // Phase one: the counted records and their receipts. A stop here lets nothing out.
    let opened = prepare_export(&all, ask).unwrap();
    let mut section = Taken::default();
    let uncounted = writer.commit(&[digest(&a), digest(&b)]);
    assert_eq!(write_custody_section(&mut section, &ks, &opened.records, opened.pending, &uncounted).unwrap_err().word, words::NOT_COMMITTED);
    assert!(section.0.is_empty(), "a refused commit lets nothing out");

    // Phase two, after the commit: Secret itself writes the section.
    let opened = prepare_export(&all, ask).unwrap();
    let commit = writer.commit(&opened.records.iter().map(digest).collect::<Vec<_>>());
    assert_eq!(write_custody_section(&mut section, &ks, &opened.records, opened.pending, &commit).unwrap(), 2);
    assert_eq!(section.0[0].2.as_deref(), Some(va.as_bytes()));

    // Brought back on another machine: the same handles, every binding, the placement, the paid mark.
    let mut there = Keystore::in_memory();
    for (handle, custody, value) in section.0 {
        let kept = import_kept_value(&mut there, handle, custody.unwrap(), SecretValue::new(value.unwrap()), id("owner"), Moment(90)).unwrap();
        let was = all.iter().find(|r| r.handle() == handle).unwrap();
        assert_eq!((kept.record.id, &kept.record.bindings, &kept.record.placement, kept.record.paid, kept.record.place), (was.id, &was.bindings, &was.placement, was.paid, was.place));
        assert!(kept.record.state == ValueState::Kept && there.is_saved(), "the key is saved before its row is given");
    }
    assert_eq!(there.mask_known_values(&vb), b.handle().text());

    // The box unticked: handles, bindings and placement, and no value; nothing is counted as shown.
    let mut handles = Taken::default();
    assert_eq!(write_custody_handles(&mut handles, &all).unwrap(), 2);
    assert!(handles.0.iter().all(|(_, custody, value)| custody.is_some() && value.is_none()));
}

// ---- card T26: what leaves a machine is sealed for its reader ----------------------------------

#[test]
fn t26_what_is_sealed_for_a_machine_opens_only_in_that_machines_keystore() {
    let folder = tempfile::tempdir().unwrap();
    let mut b = Keystore::open(folder.path()).unwrap();
    let to_b = b.receiving_key().unwrap();
    assert_eq!(b.receiving_key().unwrap(), to_b, "one receiving key for the machine's life");
    let profile = postcard::to_allocvec(&to_b).unwrap();
    let to_b: ReceivingKey = postcard::from_bytes(&profile).unwrap();
    let sealed = seal_for_machine(&crate::PolicyRead::never_changed(), &to_b, PURPOSE_IMAGE_SEAL, b"hand-over 1", b"the rows B lacks").unwrap().sealed().unwrap().into_parts().0;
    assert!(!contains(sealed.as_bytes(), b"the rows B lacks"));
    drop(b);
    let b = Keystore::open(folder.path()).unwrap();
    assert_eq!(b.open_sealed_for_this_machine(&crate::PolicyRead::never_changed(), PURPOSE_IMAGE_SEAL, b"hand-over 1", &sealed).unwrap(), b"the rows B lacks");
    assert_eq!(b.open_sealed_for_this_machine(&crate::PolicyRead::never_changed(), PURPOSE_IMAGE_SEAL, b"hand-over 2", &sealed).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    assert_eq!(b.open_sealed_for_this_machine(&crate::PolicyRead::never_changed(), PURPOSE_ARCHIVE_SEAL, b"hand-over 1", &sealed).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    let mut c = Keystore::in_memory();
    assert_eq!(c.open_sealed_for_this_machine(&crate::PolicyRead::never_changed(), PURPOSE_IMAGE_SEAL, b"hand-over 1", &sealed).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    c.receiving_key().unwrap();
    assert_eq!(c.open_sealed_for_this_machine(&crate::PolicyRead::never_changed(), PURPOSE_IMAGE_SEAL, b"hand-over 1", &sealed).unwrap_err().word, words::NOT_SEALED_FOR_THIS_MACHINE);
    assert!(ReceivingKey::from_bytes(&[7; 40]).is_none());
}

// ---- the joins: one binary in a stored row, one id rule for a public key ------------------------

#[test]
fn a_public_key_a_signature_and_an_envelope_write_themselves_as_one_binary() {
    let mut ks = Keystore::in_memory();
    let h = ks.try_generate().unwrap();
    let key = ks.public(&h).unwrap();
    assert_eq!(h, KeyHandle(key.id()), "the one id rule: a key's handle is its public key's id");

    let stored = postcard::to_allocvec(&key).unwrap();
    assert_eq!((stored.len(), stored[0], stored[1]), (34, 33, SIGNATURE_FORMAT), "one binary of 33 bytes: the format, then the key");
    assert_eq!(&stored[2..], key.as_bytes());
    assert_eq!(postcard::from_bytes::<PublicKey>(&stored).unwrap(), key);
    assert!(postcard::from_bytes::<PublicKey>(&stored[..33]).is_err() && PublicKey::from_stored(&[9; 33]).is_none());

    let signature = ks.sign(&h, A, b"message").unwrap();
    let stored = postcard::to_allocvec(&signature).unwrap();
    let back: Signature = postcard::from_bytes(&stored).unwrap();
    assert!(back == signature && verify(&key, A, b"message", &back));
    assert!(contains(&stored, &signature.to_stored()), "one binary, not a list of numbers");

    let sealed = FileKey::generate().seal(3, b"a piece");
    let envelope = Envelope::from_bytes(sealed.clone()).unwrap();
    let stored = postcard::to_allocvec(&envelope).unwrap();
    assert!(stored.ends_with(&sealed) && postcard::from_bytes::<Envelope>(&stored).unwrap() == envelope);
    // In the stored form of a row, one binary token (bin 8: 0xc4, its length, the bytes), never an
    // array of numbers, which a derived wrapper of `Vec<u8>` would write.
    let in_form = core_rows::form::encode(&envelope).unwrap();
    let mut token = vec![0xc4, u8::try_from(sealed.len()).unwrap()];
    token.extend_from_slice(&sealed);
    assert!(in_form.ends_with(&token), "one binary token in the stored form");
    assert_eq!(core_rows::form::decode::<Envelope>(&in_form).unwrap(), envelope);
}

#[test]
fn a_custody_record_and_a_lend_are_stored_in_the_stored_form_and_read_by_one_reader_each() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let value = fake_openai_key('v');
    let record = keep(&mut ks, &value, true);
    let body = row_body(&record);
    assert_eq!(body[0], core_rows::form::FORM_V1);
    assert_eq!(read_custody_record(&body).unwrap(), record);
    assert!(contains(&body, b"bindings") && contains(&body, b"open_lends"), "fields by name");
    assert!(contains(&body, record.versions[0].sealed.as_ref().unwrap().as_bytes()), "the sealed bytes as one binary");
    assert_eq!(read_lend_record(&body).unwrap_err().word, words::ROW_UNREADABLE);
    assert_eq!(read_custody_record(&body[1..]).unwrap_err().word, words::ROW_UNREADABLE);

    // A commit that put the lend's row in the stored form proves the lend.
    let opened = lend(&record, LendAsk { hold: Some(id("hold")), ..lend_ask(100) }).unwrap();
    let lend_body = row_body(&opened.lend);
    assert_eq!(read_lend_record(&lend_body).unwrap(), opened.lend);
    let commit = writer.commit(&[committed_body_digest(&lend_body), committed_body_digest(&row_body(&opened.record))]);
    let mut sandbox = super::second_pass::RecordingSandbox::default();
    hand_over_to(&mut sandbox, &ks, &opened.record, &opened.lend, opened.pending, &commit).unwrap();
    assert_eq!(sandbox.taken[0].1, value.as_bytes());
}
