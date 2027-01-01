use super::*;
use crate::acts::*;
use crate::broker::*;
use crate::custody::*;
use crate::scan::{
    LiftAsk, OPENAI_KEY, SCAN_WINDOW_BYTES, SENSITIVE_ASSIGNMENT, find,
    first_pattern_in, first_pattern_in_stored, lift,
};
use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::Moment;
use std::collections::BTreeSet;

const A: Purpose = Purpose::new("test.sign.a");
const B: Purpose = Purpose::new("test.sign.b");
const T: Purpose = Purpose::new("test.secret");

#[path = "../tests/support/records.rs"]
mod records;
use records::{binding, id, kept_as, put_ask, world_place};

/// A made-up value of the OpenAI key shape: a fixture, never a real key.
fn fake_openai_key(seed: char) -> String {
    format!("sk-{}", format!("Ab3{seed}").repeat(12))
}

fn keep(ks: &mut Keystore, value: &str, paid: bool) -> CustodyRecord {
    put(ks, SecretValue::from_text(value), PutAsk { paid, ..put_ask() }).unwrap().record
}

fn request(method: &str, path: &str) -> UseAsk {
    UseAsk {
        granted: Some(binding()),
        request: OutsideRequest {
            host: binding().destination.host,
            method: method.into(),
            path: path.into(),
        },
        hold: None,
    }
}

pub(super) fn placed_request(value: &[u8]) -> PlacedRequest {
    let mut ks = Keystore::in_memory();
    let record = put(&mut ks, SecretValue::new(value.to_vec()), put_ask()).unwrap().record;
    place(&ks, &record, admitted(&record)).unwrap()
}

fn admitted(record: &CustodyRecord) -> AdmittedUse {
    admit_use(record, request("GET", "/messages"), &RequestTable::default()).unwrap()
}

fn issuer() -> Destination {
    Destination { host: "issuer.example".into(), subdomains: false }
}

fn lend_ask(until: u64) -> LendAsk {
    LendAsk { holder: id("sandbox-holder"), target: LendTarget::Sandbox(id("sandbox")), until: Moment(until), now: Moment(20), basis: Some(LendBasis::FurtherGrant(id("grant"))), hold: None }
}

#[track_caller]
fn assert_refused<T>(answer: Result<T, core_base::register::Refusal>, word: Name) {
    let Err(refusal) = answer else { panic!("expected {word}") };
    assert_eq!(refusal.word, word, "{refusal}");
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

mod broker_port;
mod caller_basis;
mod fifth_mend;
mod fourth_mend;
mod keystore_file;
mod renewal_client;
mod renewed_login;
mod second_mend;
mod second_pass;
mod second_reading;
mod sixth_mend;
mod third_mend;
mod two_phases;

use second_pass::{RecordingRecipient, RecordingSandbox, WitnessingWriter, digest};

#[test]
fn a_signature_verifies_only_for_its_key_purpose_and_message() {
    let mut ks = Keystore::in_memory();
    let h = ks.generate();
    let other = ks.generate();
    let pk = ks.public(&h).unwrap();
    let sig = ks.sign(&h, A, b"hello").unwrap();
    assert!(verify(&pk, A, b"hello", &sig));
    assert!(!verify(&pk, B, b"hello", &sig), "another purpose");
    assert!(!verify(&pk, A, b"hellp", &sig), "another message");
    assert!(!verify(&ks.public(&other).unwrap(), A, b"hello", &sig), "another key");
    assert!(ks.sign(&KeyHandle(Id::of(A, &[b"none"])), A, b"x").is_none());
}

#[test]
fn a_sealed_piece_opens_only_with_its_key_and_its_number() {
    let k = FileKey::generate();
    let sealed = k.seal(7, b"rows");
    assert_eq!(k.open(7, &sealed).as_deref(), Some(&b"rows"[..]));
    assert!(k.open(8, &sealed).is_none(), "another piece");
    assert!(FileKey::generate().open(7, &sealed).is_none(), "another key");
    let mut changed = sealed.clone();
    *changed.last_mut().unwrap() ^= 1;
    assert!(k.open(7, &changed).is_none(), "changed bytes");
    assert_eq!(sealed[0], FILE_SEAL_FORMAT);
    assert_eq!(format!("{k:?}"), "FileKey(..)");
}

#[test]
fn the_two_lives_have_no_faults() {
    assert!(KEPT_VALUE_LIFE.faults(INVARIANTS).is_empty(), "{:?}", KEPT_VALUE_LIFE.faults(INVARIANTS));
    assert!(LEND_LIFE.faults(INVARIANTS).is_empty(), "{:?}", LEND_LIFE.faults(INVARIANTS));
    assert!(KEPT_VALUE_LIFE.is_end(ValueState::Erased));
    assert!(LEND_LIFE.is_end(LendState::Ended));
    assert!(!KEPT_VALUE_LIFE.allows(ValueState::TakenBack, ValueMove::Use));
}

#[test]
fn words_kinds_purposes_and_act_kinds_are_declared_once_under_secret() {
    let all = words();
    let distinct: BTreeSet<_> = all.iter().collect();
    assert_eq!(distinct.len(), all.len());
    let secret = Name::new("secret");
    assert!(all.iter().chain(ACT_KINDS).all(|w| w.is_under(&secret)));
    for k in kinds() {
        assert!(k.name.is_under(&secret) && k.table.is_under(&secret));
    }
    let owned: Vec<(&str, Purpose)> = purposes().into_iter().map(|p| ("secret", p)).collect();
    assert!(core_base::fingerprint::check_purposes_distinct(&owned).is_ok());
    assert_eq!(INVARIANTS.len(), 10);
}

#[test]
fn a_keystore_in_a_folder_keeps_its_keys_across_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let store = id("store");
    let (h, sealed) = {
        let mut ks = Keystore::open(dir.path()).unwrap();
        assert!(ks.is_on_disk());
        let h = ks.generate();
        assert!(ks.is_saved());
        let fk = ks.file_key(store).unwrap();
        (h, fk.seal(1, b"page"))
    };
    let mut ks = Keystore::open(dir.path()).unwrap();
    let sig = ks.sign(&h, A, b"m").unwrap();
    assert!(verify(&ks.public(&h).unwrap(), A, b"m", &sig));
    assert_eq!(ks.file_key(store).unwrap().open(1, &sealed).as_deref(), Some(&b"page"[..]), "the same file key");
    assert!(ks.file_key(id("other store")).unwrap().open(1, &sealed).is_none());
}

#[test]
fn a_keystore_is_opened_by_one_process_and_not_without_its_machine_key() {
    let dir = tempfile::tempdir().unwrap();
    let ks = Keystore::open(dir.path()).unwrap();
    assert_eq!(Keystore::open(dir.path()).unwrap_err().word, words::KEYSTORE_LOCKED);
    drop(ks);
    std::fs::remove_file(dir.path().join("machine.key")).unwrap();
    assert_eq!(Keystore::open(dir.path()).unwrap_err().word, words::MACHINE_KEY_MISSING);
    std::fs::write(dir.path().join("machine.key"), [7u8; 32]).unwrap();
    assert_eq!(Keystore::open(dir.path()).unwrap_err().word, words::KEYSTORE_DAMAGED, "another machine key");
}

/// The lock guards the folder's writer, not its readers: any number read and sign at once, beside the writer.
#[test]
fn a_keystore_is_read_by_any_number_at_once_beside_its_one_writer() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Keystore::read(dir.path()).unwrap_err().word, words::KEYSTORE_IO, "an empty folder holds nothing to read");
    assert!(!dir.path().join("machine.key").exists(), "a read makes nothing");
    let mut writer = Keystore::open(dir.path()).unwrap();
    let h = writer.generate();
    let public = writer.public(&h).unwrap();
    let (mut one, two) = (Keystore::read(dir.path()).unwrap(), Keystore::read(dir.path()).unwrap());
    for reader in [&one, &two] {
        assert!(!reader.is_on_disk());
        assert!(verify(&public, A, b"m", &reader.sign(&h, A, b"m").unwrap()));
    }
    assert_eq!(Keystore::open(dir.path()).unwrap_err().word, words::KEYSTORE_LOCKED, "still one writer");
    let only_in_memory = one.generate();
    drop(writer);
    assert!(Keystore::read(dir.path()).unwrap().public(&only_in_memory).is_none(), "a reader's change does not reach the folder");
    let again = Keystore::open(dir.path()).expect("readers keep no writer out");
    assert_eq!(again.public(&h), Some(public));
    drop(again);
    std::fs::write(dir.path().join("machine.key"), [7u8; 32]).unwrap();
    assert_eq!(Keystore::read(dir.path()).unwrap_err().word, words::KEYSTORE_DAMAGED, "another machine key");
}

/// A key folder is its holder's alone before the lock and the key are opened: an existing folder that others
/// could enter is made private, and the mode is read back.
#[cfg(unix)]
#[test]
fn an_existing_key_folder_is_made_private_when_it_is_opened() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    drop(Keystore::open(dir.path()).unwrap());
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    drop(Keystore::open(dir.path()).unwrap());
    assert_eq!(std::fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777, 0o700);
}

/// A look at the keystore's file that fails is no answer to "is it there": the open refuses, and no empty keystore is
/// written over the name. The error here is of a link that names itself; a failing disk gives another, on the same path.
#[cfg(unix)]
#[test]
fn a_keystore_file_that_cannot_be_looked_at_is_never_written_over() {
    let folder = tempfile::tempdir().unwrap();
    drop(Keystore::open(folder.path()).unwrap());
    let file = folder.path().join(crate::keystore::SEALED_FILE);
    std::fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(crate::keystore::SEALED_FILE, &file).unwrap();
    assert_eq!(Keystore::open(folder.path()).err().map(|refusal| refusal.word), Some(words::KEYSTORE_IO));
    assert!(std::fs::symlink_metadata(&file).unwrap().is_symlink(), "an empty keystore was written over the name");
}

#[test]
fn se_1_secret_bytes_exist_only_in_custody_or_where_a_lend_or_a_reveal_put_them() {
    let dir = tempfile::tempdir().unwrap();
    let value = fake_openai_key('Q');
    let mut ks = Keystore::open(dir.path()).unwrap();
    let record = keep(&mut ks, &value, false);
    // Not in the row body, not in the keystore's file, not in any Debug text.
    let body = postcard::to_allocvec(&record).unwrap();
    assert!(!contains(&body, value.as_bytes()));
    let file = std::fs::read(dir.path().join("keystore.sealed")).unwrap();
    assert!(!contains(&file, value.as_bytes()));
    assert!(!format!("{record:?} {ks:?} {:?}", SecretValue::from_text(&value)).contains(&value));
    // A reveal gives the bytes only after its record is committed.
    let opened = reveal(&record, RevealAsk { to: id("model"), why: "debug a login".into(), basis: Some(RevealBasis::OwnerYes(id("yes"))) }).unwrap();
    assert_eq!(opened.record.reveals, 1);
    let commit = WitnessingWriter::open(&mut ks).commit(&[digest(&opened.record)]);
    let mut recipient = RecordingRecipient::default();
    let shown = hand_reveal_to(&mut recipient, &ks, &opened.record, opened.pending, &commit).unwrap();
    assert_eq!(recipient.taken, [(record.id, 1, value.as_bytes().to_vec())], "the bytes reach the recipient");
    assert!(!format!("{shown:?}").contains(&value));
    let no_basis = reveal(&record, RevealAsk { to: id("model"), why: String::new(), basis: None }).unwrap_err();
    assert_eq!(no_basis.word, words::REVEAL_WITHOUT_BASIS);
}

#[test]
fn se_2_custody_rows_stay_on_one_machine() {
    // The custody's two kinds stay; the one kind of Secret's that travels is a capsule's registration (the
    // encryption switch's inventory), which holds no key byte and no plain byte.
    let ks = kinds();
    let custody: Vec<_> = ks.iter().filter(|k| k.name != inventory::KIND_CAPSULE_REGISTRATION).collect();
    assert_eq!((ks.len(), custody.len()), (3, 2));
    assert!(custody.iter().all(|k| !k.stays_on_one_machine.is_empty()));
}

#[test]
fn se_3_every_use_is_judged_when_it_happens() {
    let mut ks = Keystore::in_memory();
    let value = fake_openai_key('R');
    let record = keep(&mut ks, &value, false);
    let table = RequestTable::default();
    let req = |host: &str| OutsideRequest { host: host.into(), method: "POST".into(), path: "/v1/send".into() };
    let ask = |granted: Option<Binding>, host: &str| UseAsk { granted, request: req(host), hold: None };

    assert_eq!(admit_use(&record, ask(None, "api.example.com"), &table).unwrap_err().word, words::NO_BINDING);
    let mut other = binding();
    other.purpose = Name::new("mail.message.read");
    assert_eq!(admit_use(&record, ask(Some(other), "api.example.com"), &table).unwrap_err().word, words::BINDING_NOT_ON_RECORD);
    assert_eq!(admit_use(&record, ask(Some(binding()), "evil.example.org"), &table).unwrap_err().word, words::WRONG_DESTINATION);

    let admitted = admit_use(&record, ask(Some(binding()), "api.example.com"), &table).unwrap();
    assert_eq!(admitted.class, Classified::Unlisted);
    assert!(!format!("{:?}", admitted.receipt).contains(&value));
    let placed = place(&ks, &record, admitted).unwrap();
    let (name, header) = placed.secret_header();
    assert_eq!(name, "authorization");
    assert_eq!(header, format!("Bearer {value}").as_bytes());
    assert!(!format!("{placed:?}").contains(&value));
    let answer = format!("{{\"echo\":\"{value}\"}}");
    assert_eq!(placed.strip_answer(answer.as_bytes()), b"{\"echo\":\"[redacted]\"}");

    // Judged against the record as it stands now: a taken-back value is used no more.
    let closed = take_back(&record, &[], id("owner")).unwrap();
    assert_eq!(admit_use(&closed.record, ask(Some(binding()), "api.example.com"), &table).unwrap_err().word, words::NOT_KEPT);

    // A paid use needs its hold (LN-4): a paid value, or a request the table sorts as "pay".
    let paid = keep(&mut ks, &fake_openai_key('S'), true);
    assert_eq!(admit_use(&paid, ask(Some(binding()), "api.example.com"), &table).unwrap_err().word, words::PAID_WITHOUT_HOLD);
    let held = UseAsk { granted: Some(binding()), request: req("api.example.com"), hold: Some(id("hold")) };
    assert!(admit_use(&paid, held, &table).is_ok());
    let pay_table = RequestTable { shapes: vec![RequestShape { host: "api.example.com".into(), method: "POST".into(), path: "/v1/*".into(), class: RequestClass::Pay }] };
    assert_eq!(admit_use(&record, ask(Some(binding()), "api.example.com"), &pay_table).unwrap_err().word, words::PAID_WITHOUT_HOLD);
}

/// Need WEB-N2, the one paid use with no hold: a request the pack's table sorts as `Pay`, asked as a paid read no line
/// covers. Every other check of a use stands for it (the state, the binding, the destination, the path), a paid
/// value in a request of any other class still needs its hold, and [`admit_use`] refuses the same paid read as before.
#[test]
fn se_3_only_a_request_sorted_as_pay_is_admitted_as_a_paid_read_no_line_covers() {
    let mut ks = Keystore::in_memory();
    let plain = keep(&mut ks, &fake_openai_key('T'), false);
    let paid = keep(&mut ks, &fake_openai_key('U'), true);
    let row = |path: &str, class| RequestShape {
        host: "api.example.com".into(),
        method: "POST".into(),
        path: path.into(),
        class,
    };
    let table = RequestTable {
        shapes: vec![
            row("/search", RequestClass::Pay),
            row("/status", RequestClass::Read),
            row("/v1/send", RequestClass::Send),
        ],
    };
    let ask = |granted: Option<Binding>, host: &str, path: &str| UseAsk {
        granted,
        request: OutsideRequest { host: host.into(), method: "POST".into(), path: path.into() },
        hold: None,
    };
    let bound = |host: &str, path: &str| ask(Some(binding()), host, path);
    let search = || bound("api.example.com", "/search");
    for record in [&plain, &paid] {
        let unheld = admit_use(record, search(), &table).unwrap_err().word;
        assert_eq!(unheld, words::PAID_WITHOUT_HOLD, "a use of the class pay needs its hold");
        let read = |ask: UseAsk| admit_uncovered_paid_read(record, ask, &table);
        let receipt = read(search()).expect("a paid read no line covers").receipt;
        let CustodyReceipt::Used { class, hold, .. } = receipt else { panic!("{receipt:?}") };
        assert_eq!((class, hold), (Some(RequestClass::Pay), None), "its receipt says so");
        let refused = |ask: UseAsk| read(ask).unwrap_err().word;
        for path in ["/status", "/v1/send", "/unlisted"] {
            let word = refused(bound("api.example.com", path));
            assert_eq!(word, words::PAID_WITHOUT_HOLD, "{path} is no paid read");
        }
        assert_eq!(refused(ask(None, "api.example.com", "/search")), words::NO_BINDING);
        assert_eq!(refused(bound("evil.example.org", "/search")), words::WRONG_DESTINATION);
        assert_eq!(refused(bound("api.example.com", "/%73earch")), words::PATH_NOT_PLAIN);
        let closed = take_back(record, &[], id("owner")).unwrap().record;
        let word = admit_uncovered_paid_read(&closed, search(), &table).unwrap_err().word;
        assert_eq!(word, words::NOT_KEPT);
    }
}

#[test]
fn se_4_a_rotated_or_taken_back_value_stays_masked_also_after_a_restore() {
    let dir = tempfile::tempdir().unwrap();
    let v1 = fake_openai_key('A');
    let v2 = fake_openai_key('B');
    let (handle, kept_id) = {
        let mut ks = Keystore::open(dir.path()).unwrap();
        let record = keep(&mut ks, &v1, false);
        let (rotated, receipt) = rotate(&mut ks, &record, SecretValue::from_text(&v2), id("owner"), Moment(30)).unwrap();
        assert_eq!(rotated.version(), 2);
        assert!(!format!("{receipt:?}").contains(&v2), "a receipt with no value in it");
        let closed = take_back(&rotated, &[], id("owner")).unwrap();
        assert_eq!(closed.record.state, ValueState::TakenBack);
        assert_eq!(rotate(&mut ks, &closed.record, SecretValue::from_text("x"), id("owner"), Moment(40)).unwrap_err().word, words::NOT_KEPT);
        (record.handle(), record.id)
    };
    // The Store is restored from an old copy; the keystore lives outside it and opens again.
    let ks = Keystore::open(dir.path()).unwrap();
    let old_text = format!("old key {v1}, newer key {v2}.");
    let masked = ks.mask_known_values(&old_text);
    assert_eq!(masked, format!("old key {}, newer key {}.", handle.text(), handle.text()));
    assert!(!masked.contains(&v1) && !masked.contains(&v2));
    assert_eq!(ks.known_value_count(&kept_id), 2);
}

#[test]
fn se_5_a_take_back_ends_every_open_lend_and_a_rotation_reaches_a_holder_only_on_renew() {
    let mut ks = Keystore::in_memory();
    let v1 = fake_openai_key('C');
    let v2 = fake_openai_key('D');
    let record = keep(&mut ks, &v1, false);
    let first = lend(&record, lend_ask(100)).unwrap();
    let second = lend(&first.record, lend_ask(100)).unwrap();
    let record = second.record.clone();
    assert_eq!(record.open_lends.len(), 2);

    let (record, _) = rotate(&mut ks, &record, SecretValue::from_text(&v2), id("owner"), Moment(30)).unwrap();
    let (mut writer, mut sandbox) = (WitnessingWriter::open(&mut ks), RecordingSandbox::default());
    let commit = writer.commit(&[digest(&first.lend)]);
    hand_over_to(&mut sandbox, &ks, &record, &first.lend, first.pending, &commit).unwrap();
    assert_eq!(sandbox.taken[0].1, v1.as_bytes(), "the holder keeps the old value until it renews");
    let renewed = renew(&record, &first.lend, Moment(200), Moment(50)).unwrap();
    let commit = writer.commit(&[digest(&renewed.lend)]);
    let lent = hand_over_to(&mut sandbox, &ks, &record, &renewed.lend, renewed.pending, &commit).unwrap();
    assert_eq!((lent.version, sandbox.taken[1].1.as_slice()), (2, v2.as_bytes()), "a renew hands the newest version");

    let unlisted = take_back(&record, std::slice::from_ref(&renewed.lend), id("owner")).unwrap_err();
    assert_eq!(unlisted.word, words::OPEN_LENDS_UNLISTED, "a take back cannot leave an open lend out");
    let closed = take_back(&record, &[renewed.lend.clone(), second.lend.clone()], id("owner")).unwrap();
    assert!(closed.ended.iter().all(|l| l.state == LendState::Ended && l.ended == Some(EndReason::TakenBack) && l.cleanup_owed()));
    assert!(closed.record.open_lends.is_empty());
    let commit = writer.commit(&[digest(&second.lend)]);
    assert_eq!(hand_over_to(&mut sandbox, &ks, &closed.record, &second.lend, second.pending, &commit).unwrap_err().word, words::NOT_KEPT);
    assert_eq!(sandbox.taken.len(), 2, "no byte left after the take back");
}

#[test]
fn se_6_an_erased_secret_leaves_no_fingerprint() {
    let dir = tempfile::tempdir().unwrap();
    let v1 = fake_openai_key('E');
    let v2 = fake_openai_key('F');
    let mut ks = Keystore::open(dir.path()).unwrap();
    let record = keep(&mut ks, &v1, false);
    let (record, _) = rotate(&mut ks, &record, SecretValue::from_text(&v2), id("owner"), Moment(30)).unwrap();
    let other = keep(&mut ks, &fake_openai_key('G'), false);
    let opened = lend(&record, lend_ask(100)).unwrap();
    let before = opened.record.clone();

    assert_eq!(erase(&mut ks, &before, &[]).unwrap_err().word, words::OPEN_LENDS_UNLISTED);
    let closed = erase(&mut ks, &before, std::slice::from_ref(&opened.lend)).unwrap();
    assert_eq!(closed.record.state, ValueState::Erased);
    assert!(closed.ended.iter().all(|l| l.ended == Some(EndReason::Erased)));
    assert!(closed.record.versions.iter().all(|v| v.sealed.is_none() && !ks.holds_wrapping_key(&v.wrap)));
    assert_eq!(ks.known_value_count(&record.id), 0);
    assert_eq!(ks.known_value_count(&other.id), 1, "the shared index stays for the others");
    assert_eq!(ks.mask_known_values(&v1), v1, "no fingerprint is left to find it by");
    // The sealed bytes a copy may still hold open nowhere.
    assert_eq!(open_version(&ks, &before, 1).unwrap_err().word, words::CANNOT_OPEN);
    let body = postcard::to_allocvec(&closed.record).unwrap();
    assert!(!contains(&body, v1.as_bytes()) && !contains(&body, v2.as_bytes()));
    drop(ks);
    let ks = Keystore::open(dir.path()).unwrap();
    assert_eq!(ks.known_value_count(&record.id), 0);
    assert!(before.versions.iter().all(|v| !ks.holds_wrapping_key(&v.wrap)));
    assert_eq!(erase(&mut Keystore::in_memory(), &closed.record, &[]).unwrap_err().word, core_base::register::WORD_NO_SUCH_MOVE);
}

#[test]
fn se_7_the_lend_and_its_receipt_come_before_the_bytes() {
    let mut ks = Keystore::in_memory();
    let value = fake_openai_key('H');
    let record = keep(&mut ks, &value, false);
    let opened = lend(&record, lend_ask(100)).unwrap();
    assert!(matches!(&opened.receipt, CustodyReceipt::Lent { lend, .. } if *lend == opened.lend.id));
    assert!(!format!("{:?} {:?}", opened.receipt, opened.lend).contains(&value));
    let (mut writer, mut sandbox) = (WitnessingWriter::open(&mut ks), RecordingSandbox::default());
    let nothing_committed = writer.commit(&[]);
    // A refused hand over consumes the ticket; the Gate makes a new lend after a crash.
    assert_eq!(hand_over_to(&mut sandbox, &ks, &opened.record, &opened.lend, opened.pending, &nothing_committed).unwrap_err().word, words::NOT_COMMITTED);
    assert!(sandbox.taken.is_empty(), "no byte before the commit");

    let opened = lend(&opened.record, lend_ask(100)).unwrap();
    let commit = writer.commit(&[digest(&opened.lend), digest(&opened.record)]);
    hand_over_to(&mut sandbox, &ks, &opened.record, &opened.lend, opened.pending, &commit).unwrap();
    assert_eq!(sandbox.taken, [(opened.lend.id, value.as_bytes().to_vec())]);

    // A paid value is lent only against a hold; a lend needs a basis and a later end.
    let paid = keep(&mut ks, &fake_openai_key('J'), true);
    assert_eq!(lend(&paid, lend_ask(100)).unwrap_err().word, words::PAID_WITHOUT_HOLD);
    assert!(lend(&paid, LendAsk { hold: Some(id("hold")), ..lend_ask(100) }).is_ok());
    assert_eq!(lend(&record, LendAsk { basis: None, ..lend_ask(100) }).unwrap_err().word, words::LEND_WITHOUT_BASIS);
    assert_eq!(lend(&record, lend_ask(5)).unwrap_err().word, words::LEND_END_NOT_LATER);
}

#[test]
fn a_lend_ends_at_its_cutoff_and_its_clean_up_is_owed_until_seen_done() {
    let mut ks = Keystore::in_memory();
    let record = keep(&mut ks, &fake_openai_key('K'), false);
    let opened = lend(&record, LendAsk { target: LendTarget::File("/run/agent/token".into()), ..lend_ask(100) }).unwrap();
    assert!(!opened.lend.cutoff_passed(Moment(99)));
    assert!(opened.lend.cutoff_passed(Moment(100)));
    let (record, ended, receipt) = end(&opened.record, &opened.lend, EndReason::Cutoff).unwrap();
    assert!(record.open_lends.is_empty());
    assert_eq!(receipt, CustodyReceipt::Ended { lend: ended.id, why: EndReason::Cutoff });
    assert!(ended.cleanup_owed());
    assert_eq!(end(&record, &ended, EndReason::Cutoff).unwrap_err().word, words::LEND_NOT_OPEN);
    assert_eq!(renew(&record, &ended, Moment(300), Moment(150)).unwrap_err().word, words::LEND_NOT_OPEN);
    assert!(!cleanup_seen_done(&ended).unwrap().cleanup_owed());
}

#[test]
fn the_scan_finds_its_declared_patterns_and_leaves_prose_alone() {
    let key = fake_openai_key('L');
    let aws = "AKIA0123456789ABCDEF";
    let pem = "-----BEGIN PRIVATE KEY-----\nMIIBVQIBADANBgkqhkiG9w0BAQEFAASCAT8wggE7\n-----END PRIVATE KEY-----";
    let text = format!("use {key} and x{aws}; then {pem} done");
    let found = find(&text);
    let names: Vec<_> = found.iter().map(|f| f.pattern.as_str().to_string()).collect();
    assert_eq!(names, ["secret.scan.openai_key", "secret.scan.aws_access_key_id", "secret.scan.private_key_block"]);
    assert_eq!(&text[found[0].start..found[0].end], key);
    assert_eq!(&text[found[1].start..found[1].end], aws, "a key inside a token is read too");
    for prose in ["risk_live_and_learn_with_lots_of_words_here", "task-proj-alpha", "ask-me-anything about AKIA", "sk-short"] {
        assert!(find(prose).is_empty(), "{prose:?} is not a secret");
    }
}

#[test]
fn a_write_is_never_refused_for_a_secret_the_value_is_lifted_and_a_handle_left() {
    let mut ks = Keystore::in_memory();
    let key = fake_openai_key('M');
    let text = format!("first {key}, again {key}.");
    let ask = LiftAsk { place: world_place(), now: Moment(5) };
    let lifted = lift(&mut ks, &text, ask).unwrap();
    assert_eq!(lifted.kept.len(), 1, "the same value is kept once");
    let handle = lifted.kept[0].handle;
    assert_eq!(lifted.text, format!("first {}, again {}.", handle.text(), handle.text()));
    assert!(matches!(lifted.kept[0].receipt, CustodyReceipt::Put { by: PutBy::Scan, .. }));
    let again = lift(&mut ks, &format!("later {key}"), ask).unwrap();
    assert!(again.kept.is_empty());
    assert_eq!(again.known, vec![handle]);
    assert_eq!(lift(&mut ks, "no secret here", ask).unwrap().text, "no secret here");
}

#[test]
fn the_rules_of_secrets_signed_acts() {
    let mut ks = Keystore::in_memory();
    let handles = [ks.generate(), ks.generate(), ks.generate()];
    let [machine, other_machine, owner] = handles.map(|h| ks.public(&h).unwrap());
    let may_hold: BTreeSet<PublicKey> = [machine].into_iter().collect();
    let as_machine = ActFacts { signer: SignerStanding::AdmittedMachine, may_hold: &may_hold };
    let as_owner = ActFacts { signer: SignerStanding::LiveOwner, may_hold: &may_hold };
    let sealed = crate::envelope::seal_with(&[1; 32], T, b"wrap", b"world key");
    let wraps = |generation, recipient| encode_payload(&WorldKeyWraps { world: id("w"), generation, wraps: vec![KeyWrap { recipient, sealed: sealed.clone() }] });
    let mut part = SecretPart::default();

    let p = wraps(2, machine);
    assert!(fold_act(&mut part, ActParts { kind: &WORLD_KEY_WRAPS, payload: &p, signer: &machine }, &as_machine).is_ok());
    assert_eq!(fold_act(&mut part, ActParts { kind: &WORLD_KEY_WRAPS, payload: &p, signer: &owner }, &as_owner).unwrap_err().word, words::SIGNER_WITHOUT_STANDING);
    let to_stranger = wraps(3, other_machine);
    assert_eq!(fold_act(&mut part, ActParts { kind: &WORLD_KEY_WRAPS, payload: &to_stranger, signer: &machine }, &as_machine).unwrap_err().word, words::RECIPIENT_MAY_NOT_HOLD);
    let older = wraps(1, machine);
    assert_eq!(fold_act(&mut part, ActParts { kind: &WORLD_KEY_WRAPS, payload: &older, signer: &machine }, &as_machine).unwrap_err().word, words::ACT_STALE);
    assert_eq!(part.world_keys[&(id("w"), machine)].generation, 2, "a refused act changes nothing");

    let request = encode_payload(&CustodyWorkRequest { request: id("r1"), work: CustodyWork::TakeBack { secret: SecretId::of(&[b"s"]) }, executor: machine });
    let result = encode_payload(&CustodyWorkResult { request: id("r1"), outcome: WorkOutcome::Done });
    assert_eq!(fold_act(&mut part, ActParts { kind: &CUSTODY_WORK_RESULT, payload: &result, signer: &machine }, &as_machine).unwrap_err().word, words::ACT_WAITS_FOR_PROOF);
    assert_eq!(fold_act(&mut part, ActParts { kind: &CUSTODY_WORK_REQUEST, payload: &request, signer: &machine }, &as_machine).unwrap_err().word, words::SIGNER_WITHOUT_STANDING);
    assert!(fold_act(&mut part, ActParts { kind: &CUSTODY_WORK_REQUEST, payload: &request, signer: &owner }, &as_owner).is_ok());
    assert_eq!(fold_act(&mut part, ActParts { kind: &CUSTODY_WORK_REQUEST, payload: &request, signer: &owner }, &as_owner).unwrap_err().word, words::ACT_REPEATED);
    assert_eq!(fold_act(&mut part, ActParts { kind: &CUSTODY_WORK_RESULT, payload: &result, signer: &other_machine }, &as_machine).unwrap_err().word, words::SIGNER_WITHOUT_STANDING);
    assert!(fold_act(&mut part, ActParts { kind: &CUSTODY_WORK_RESULT, payload: &result, signer: &machine }, &as_machine).is_ok());
    assert_eq!(part.custody_work[&id("r1")].outcome, Some(WorkOutcome::Done));

    assert_eq!(fold_act(&mut part, ActParts { kind: &Name::new("grant.mint"), payload: &[], signer: &owner }, &as_owner).unwrap_err().word, words::ACT_KIND_UNKNOWN);
    assert_eq!(fold_act(&mut part, ActParts { kind: &WORLD_KEY_WRAPS, payload: &[9, 9], signer: &machine }, &as_machine).unwrap_err().word, words::ACT_UNREADABLE);
}

#[path = "../tests/support/encoding.rs"]
pub(super) mod test_encoding;

mod blob_taint {
    use super::*;
    use BlobTaint::{Clean, TaintedLive as Live, TaintedStale as Stale};

    fn encode_b64_standard(bytes: &[u8]) -> String {
        String::from_utf8(test_encoding::base64(bytes, test_encoding::STD, true)).unwrap()
    }

    fn forms(value: &str) -> [String; 3] {
        let encoded = encode_b64_standard(value.as_bytes());
        let (left, right) = encoded.split_at(12);
        let wrapped = format!("wrap:{left}\n {right} ");
        [value.to_owned(), encoded, wrapped]
    }

    fn rotated(ks: &mut Keystore, old: &CustodyRecord, value: &str, at: u64) -> CustodyRecord {
        rotate(
            ks,
            old,
            SecretValue::from_text(value),
            id("owner"),
            Moment(at),
        )
        .unwrap()
        .0
    }

    fn revoked(old: &CustodyRecord) -> CustodyRecord {
        take_back(old, &[], id("owner")).unwrap().record
    }

    #[test]
    fn a_live_value_or_pattern_dominates_a_stale_value_in_either_order() {
        let mut ks = Keystore::in_memory();
        let old = "custodied-old-alpha-0123456789abcdef";
        let new = "custodied-live-bravo-9876543210fedcba";
        let back = "taken-back-gamma-1122334455667788";
        let pending = "pending-deposit-zeta-4455667788990011";
        let first = keep(&mut ks, old, false);
        let taken = keep(&mut ks, back, false);
        let before = [first.clone(), taken.clone()];
        for spelling in forms(old) {
            assert_eq!(
                ks.classify_blob_taint(spelling.as_bytes(), &before, None),
                Live
            );
        }
        let embedded = format!("prefix-{old}-suffix");
        assert_eq!(
            ks.classify_blob_taint(embedded.as_bytes(), &before, None),
            Live
        );
        assert_eq!(ks.classify_blob_taint(embedded.as_bytes(), &[], None), Live);

        let current = rotated(&mut ks, &first, new, 20);
        let _pending = deposit(&mut ks, SecretValue::from_text(pending), None).unwrap();
        let custody = [current.clone(), revoked(&taken)];
        let classify =
            |value: &str, allowed| ks.classify_blob_taint(value.as_bytes(), &custody, allowed);
        assert_eq!(classify("plain document bytes", None), Clean);
        assert_eq!(classify(pending, None), Live);
        assert_eq!(classify(&format!("cur:{new}"), None), Live);
        assert_eq!(classify(&format!("old:{old}"), None), Stale);
        assert_eq!(classify(back, None), Stale);
        assert_eq!(classify(&format!("tb:{back}"), None), Stale);
        let openai = fake_openai_key('p');
        let allowed_pattern = OPENAI_KEY;
        let aws = format!("AKIA{}", "D4F6".repeat(4));
        let github = format!("ghp_{}", "A1b2".repeat(9));
        assert_eq!(classify(&openai, Some(&allowed_pattern)), Clean);
        for stale in forms(old) {
            assert_eq!(classify(&stale, None), Stale);
            assert_eq!(ks.classify_blob_taint(stale.as_bytes(), &[], None), Live);
            assert_eq!(
                classify(&format!("{stale} and {openai}"), Some(&allowed_pattern)),
                Stale
            );
            for live in forms(new).iter().chain([&openai, &aws, &github]) {
                assert_eq!(classify(live, None), Live);
                assert_eq!(classify(&format!("{stale} then {live}"), None), Live);
                assert_eq!(classify(&format!("{live} then {stale}"), None), Live);
            }
        }
        let mut unreadable = current.clone();
        unreadable.versions.last_mut().unwrap().sealed = None;
        let mut empty = current;
        empty.versions.clear();
        for record in [unreadable, empty] {
            let missing = std::slice::from_ref(&record);
            for spelling in forms(old).into_iter().chain(forms(new)) {
                assert_eq!(
                    ks.classify_blob_taint(spelling.as_bytes(), missing, None),
                    Live
                );
            }
        }
    }

    #[test]
    fn a_shared_value_is_stale_only_when_every_holder_is_known_and_retired() {
        let mut ks = Keystore::in_memory();
        let shared = "shared-value-epsilon-3344556677889900";
        let a = keep(&mut ks, shared, false);
        let b = keep(&mut ks, shared, false);
        assert_ne!(a.id, b.id);
        for [left, right] in [
            [revoked(&a), revoked(&b)],
            [
                rotated(&mut ks, &a, "next-a-5566778899001122", 21),
                rotated(&mut ks, &b, "next-b-6677889900112233", 22),
            ],
        ] {
            for spelling in forms(shared) {
                let classify = |rows: &[CustodyRecord]| {
                    ks.classify_blob_taint(spelling.as_bytes(), rows, None)
                };
                assert_eq!(classify(&[left.clone(), b.clone()]), Live);
                assert_eq!(classify(&[a.clone(), right.clone()]), Live);
                assert_eq!(classify(std::slice::from_ref(&left)), Live);
                assert_eq!(classify(std::slice::from_ref(&right)), Live);
                assert_eq!(classify(&[left.clone(), right.clone()]), Stale);
            }
        }
    }

    #[test]
    fn reopened_classification_agrees_before_and_after_prefix_rehydration() {
        let folder = tempfile::tempdir().unwrap();
        let mut ks = Keystore::open(folder.path()).unwrap();
        let old = "rehydrate-secret-old-alpha-0123456789";
        let new = "rehydrate-secret-live-bravo-9876543210";
        let back = "rehydrate-secret-taken-gamma-1122334455";
        let binary = b"\x80\x81\xfe\xffrehydrate-bin-secret-998877";
        let first = keep(&mut ks, old, false);
        let current = rotated(&mut ks, &first, new, 20);
        let taken = revoked(&keep(&mut ks, back, false));
        let ask = PutAsk {
            place: world_place(),
            bindings: vec![binding()],
            placement: Placement::BearerHeader,
            paid: false,
            by: PutBy::Owner(id("owner")),
            now: Moment(15),
        };
        let raw = put(&mut ks, SecretValue::new(binary.to_vec()), ask)
            .unwrap()
            .record;
        let custody = [current, taken, raw];
        let lookup = |sid: &SecretId| Ok(custody.iter().find(|r| r.id == *sid).cloned());
        let sweep = sweep_deposits(&mut ks, &BTreeSet::new(), &lookup).unwrap();
        assert_eq!(sweep.kept, 4);
        assert!(ks.pending_deposits().is_empty());
        drop(ks);

        let mut ks = Keystore::open(folder.path()).unwrap();
        let check = |ks: &Keystore| {
            for (value, expected) in [(old, Stale), (new, Live), (back, Stale)] {
                for form in forms(value) {
                    assert_eq!(
                        ks.classify_blob_taint(form.as_bytes(), &custody, None),
                        expected
                    );
                }
            }
        };
        assert!(!ks.lengths_known_whole_only().is_empty());
        check(&ks);
        ks.rehydrate_known_prefixes(&custody);
        assert!(ks.lengths_known_whole_only().is_empty());
        check(&ks);
        let encoded = encode_b64_standard(new.as_bytes());
        assert_eq!(ks.classify_blob_taint(encoded.as_bytes(), &[], None), Live);
        let classify = |s: &str| ks.classify_blob_taint(s.as_bytes(), &custody, None);
        let json = |bytes: &[u8]| {
            bytes
                .iter()
                .map(|b| format!("\\u00{b:02x}"))
                .collect::<String>()
        };
        let percent = |s: &str| s.bytes().map(|b| format!("%{b:02X}")).collect::<String>();
        for (value, expected) in [(old, Stale), (new, Live)] {
            for form in [value.to_owned(), encode_b64_standard(value.as_bytes())] {
                assert_eq!(classify(&json(form.as_bytes())), expected);
                assert_eq!(classify(&percent(&form)), expected);
            }
        }
        assert_eq!(classify(&percent(&json(encoded.as_bytes()))), Live);
        assert_eq!(classify(&format!("old:{old} next:{}", percent(new))), Live);
        assert_eq!(classify(&json(binary)), Live);
        let per_byte: String = binary.iter().copied().map(char::from).collect();
        assert_eq!(classify(&per_byte), Live);
        for benign in [
            "plain benign document text",
            r"benign json \u0041\n and percent %20%42",
            "café",
        ] {
            assert_eq!(classify(benign), Clean);
        }
    }
}

/// The encryption switch, piece 6, the part that lives in Secret: the algorithm id, the split of the receiving key, key handles.
mod part_keys;
/// The small guards of the Five-Loss Guard List that stand nowhere else.
mod named_guards;
