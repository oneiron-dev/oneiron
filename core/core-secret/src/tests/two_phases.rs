//! Card T27: every move of custody has two phases in one order. Each test calls the two phases
//! apart and stops between them. Cards T26 (sealed for a machine) and the joins (one binary, one
//! id rule) are at the end.

use super::second_pass::{WitnessingWriter, digest};
use super::*;
use crate::custody::{retire_after, CarriedCustody, CustodySection, ExportAsk, ExportBasis, import_kept_value, prepare_export, write_custody_handles, write_custody_section};
use core_base::register::Refusal;

fn put_ask() -> PutAsk {
    PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) }
}

// ---- a move that adds: saved first as pending, named by the commit after ---------------------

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
