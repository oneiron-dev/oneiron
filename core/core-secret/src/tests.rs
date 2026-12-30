use super::*;
use crate::acts::*;
use crate::broker::*;
use crate::custody::*;
use crate::scan::{
    AWS_ACCESS_KEY_ID, FoundInBytes, GITHUB_TOKEN, GOOGLE_API_KEY, LiftAsk, OPENAI_KEY,
    PRIVATE_KEY_BLOCK, RECOVERY_PHRASE, SCAN_WINDOW_BYTES, SCAN_WINDOW_OVERLAP_BYTES,
    SENSITIVE_ASSIGNMENT, SLACK_TOKEN, STRIPE_LIVE_KEY, find, find_bytes, find_bytes_with_handles,
    first_pattern_in, first_pattern_in_stored, lift, phrase_of, refused_for_pattern,
};
use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::{Moment, Place};
use std::collections::BTreeSet;

const A: Purpose = Purpose::new("test.sign.a");
const B: Purpose = Purpose::new("test.sign.b");
const T: Purpose = Purpose::new("test.secret");

fn id(s: &str) -> Id {
    Id::of(T, &[s.as_bytes()])
}

fn world_place() -> Place {
    Place::whole_world(id("world"))
}

fn binding() -> Binding {
    Binding {
        account: id("account"),
        destination: Destination { host: "api.example.com".into(), subdomains: false },
        purpose: Name::new("mail.message.send"),
    }
}

/// A made-up value of the OpenAI key shape: a fixture, never a real key.
fn fake_openai_key(seed: char) -> String {
    format!("sk-{}", format!("Ab3{seed}").repeat(12))
}

fn keep(ks: &mut Keystore, value: &str, paid: bool) -> CustodyRecord {
    let ask = PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid, by: PutBy::Owner(id("owner")), now: Moment(10) };
    put(ks, SecretValue::from_text(value), ask).unwrap().record
}

fn lend_ask(until: u64) -> LendAsk {
    LendAsk { holder: id("sandbox-holder"), target: LendTarget::Sandbox(id("sandbox")), until: Moment(until), now: Moment(20), basis: Some(LendBasis::FurtherGrant(id("grant"))), hold: None }
}


fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// The second pass's tests (NOTES.md, "Second pass").
mod second_pass;
use second_pass::{RecordingRecipient, RecordingSandbox, WitnessingWriter, digest};
/// Card T27: the two phases of every move, called apart.
mod two_phases;
/// What the keystore's own file holds after an erase and after a dropped deposit.
mod keystore_file;
/// The second reader's lines on custody that need a test of their own.
mod second_reading;
/// The broker's outside request, a port the host fills.
mod broker_port;
/// A caller's basis never says that a guard is relaxed; the guards in force are handed in apart.
mod caller_basis;
/// A login that renews itself: the kept value to its issuer only, the short-lived one placed.
mod renewed_login;
/// A login that renews itself for a client: the client's id and secret, renewal ahead of expiry, a replaced kept value, an ended login.
mod renewal_client;

mod second_mend;
/// The third mend (the reading of the second mend).
mod third_mend;

/// The fourth mend's tests (the reading of the third mend).
mod fourth_mend;

/// The fifth mend's tests (the reading of the fourth mend).
mod fifth_mend;

/// The sixth mend's tests (the reading of the fifth mend).
mod sixth_mend;

// ---- the fixed surface --------------------------------------------------------------------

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

// ---- the tables and the lists -------------------------------------------------------------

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

// ---- the keystore on disk -----------------------------------------------------------------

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

// ---- the invariants -----------------------------------------------------------------------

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

// ---- the scan -----------------------------------------------------------------------------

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
fn raw_binary_scan_reports_exact_raw_spans_and_existing_handles_without_lifting() {
    let mut ks = Keystore::in_memory();
    let known = format!("AKIA{}", "Z9Q2".repeat(4));
    let unknown = fake_openai_key('R');
    let kept = keep(&mut ks, &known, false);
    let known_handle = Handle(kept.id);

    // ELF-like binary header + invalid UTF-8 sequences that `from_utf8_lossy` would expand from 1
    // byte to 3 bytes each, shifting offsets if used.
    let mut binary = vec![
        0x7f, b'E', b'L', b'F', 0xff, 0xfe, 0x80, 0xc3, 0x28, 0xe2, 0x80, 0x00,
    ];
    let known_start = binary.len();
    binary.extend_from_slice(known.as_bytes());
    let known_end = binary.len();
    binary.extend_from_slice(&[0xff, 0xfe, 0x00, 0xc3, 0x28, 0x80]);
    let unknown_start = binary.len();
    binary.extend_from_slice(unknown.as_bytes());
    let unknown_end = binary.len();
    binary.extend_from_slice(&[0xfe, 0x80, 0xff]);
    let unknown_second_start = binary.len();
    binary.extend_from_slice(unknown.as_bytes());
    let unknown_second_end = binary.len();
    binary.extend_from_slice(&[0xff, 0x80]);

    // Confirm lossy UTF-8 would have shifted the offsets.
    let lossy = String::from_utf8_lossy(&binary);
    assert_ne!(
        lossy.find(&known).unwrap(),
        known_start,
        "lossy UTF-8 shifts offsets on invalid bytes"
    );
    assert_ne!(
        lossy.find(&unknown).unwrap(),
        unknown_start,
        "lossy UTF-8 shifts offsets on invalid bytes"
    );

    let found = find_bytes_with_handles(&ks, &binary);
    assert_eq!(
        found,
        vec![
            FoundInBytes {
                start: known_start,
                end: known_end,
                pattern: AWS_ACCESS_KEY_ID,
                handle: Some(known_handle),
            },
            FoundInBytes {
                start: unknown_start,
                end: unknown_end,
                pattern: OPENAI_KEY,
                handle: None,
            },
            FoundInBytes {
                start: unknown_second_start,
                end: unknown_second_end,
                pattern: OPENAI_KEY,
                handle: None,
            },
        ]
    );
    assert_eq!(&binary[found[0].range()], known.as_bytes());
    assert_eq!(&binary[found[1].range()], unknown.as_bytes());
    assert_eq!(&binary[found[2].range()], unknown.as_bytes());

    // No copy goes into custody, and no secret bytes appear in the returned values or Debug output.
    assert!(
        ks.known_secret_of(unknown.as_bytes()).is_none(),
        "unknown key was never deposited"
    );
    assert_eq!(
        ks.mask_known_values(&unknown),
        unknown,
        "keystore still does not know the unknown key"
    );
    let debug = format!("{found:?}");
    assert!(
        !debug.contains(&known) && !debug.contains(&unknown),
        "returned spans never expose raw secret bytes"
    );

    // Ordinary text `lift` remains unchanged.
    let ask = LiftAsk {
        place: world_place(),
        now: Moment(15),
    };
    let lifted = lift(&mut ks, &format!("known={known} new={unknown}"), ask).unwrap();
    assert_eq!(lifted.known, vec![known_handle]);
    assert_eq!(lifted.kept.len(), 1);
    assert!(matches!(
        lifted.kept[0].receipt,
        CustodyReceipt::Put { by: PutBy::Scan, .. }
    ));
    assert_eq!(
        lifted.text,
        format!("known={} new={}", known_handle.text(), lifted.kept[0].handle.text())
    );

    // Pack put refusal remains unchanged: pattern name only, never a span or matched bytes.
    assert_eq!(first_pattern_in(&binary, None), Some(AWS_ACCESS_KEY_ID));
    assert_eq!(
        first_pattern_in_stored(&binary, None),
        Some(AWS_ACCESS_KEY_ID)
    );
    let refusal = refused_for_pattern(&AWS_ACCESS_KEY_ID, "blob 0");
    let refused_text = format!("{refusal:?}");
    assert!(refused_text.contains(AWS_ACCESS_KEY_ID.as_str()));
    assert!(!refused_text.contains(&known) && !refused_text.contains(&unknown));
    assert!(!refused_text.contains(&format!("{known_start}..{known_end}")));
}

#[test]
fn raw_binary_scan_locates_all_declared_patterns_with_exact_raw_offsets() {
    let mut ks = Keystore::in_memory();
    let aws = format!("AKIA{}", "D4F6".repeat(4));
    let ghp = format!("ghp_{}", "A1b2".repeat(9));
    let google = format!("AIza{}", "C3d4-".repeat(7));
    let openai = format!("sk-proj-{}", "E5f6_".repeat(8));
    let slack = format!("xoxb-{}", "G7h8-".repeat(6));
    let stripe = format!("sk_live_{}", "J9k0".repeat(6));
    let pem = format!(
        "-----{} PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----",
        "BEGIN", "MIIBVQIBADANBgkqhkiG9w0BAQEFAASCAT8wggE7",
    );
    let assign_nul_val = format!("{}7391{}", "Qr", "Zx");
    let assign_bin_val = format!("{}4826{}", "Mn", "Vp");
    let phrase = phrase_of(&[0; 16]);

    let h_aws = Handle(keep(&mut ks, &aws, false).id);
    let h_pem = Handle(keep(&mut ks, &pem, false).id);
    let h_assign_nul = Handle(keep(&mut ks, &assign_nul_val, false).id);
    let h_phrase = Handle(keep(&mut ks, &phrase, false).id);

    let mut binary = Vec::new();
    let mut expected = Vec::new();
    let mut push_raw = |sep: &[u8],
                        prefix: &[u8],
                        secret: &str,
                        suffix: &[u8],
                        pattern: Name,
                        handle: Option<Handle>| {
        binary.extend_from_slice(sep);
        binary.extend_from_slice(prefix);
        let start = binary.len();
        binary.extend_from_slice(secret.as_bytes());
        let end = binary.len();
        binary.extend_from_slice(suffix);
        expected.push(FoundInBytes {
            start,
            end,
            pattern,
            handle,
        });
    };

    push_raw(&[0xff, 0xfe, 0x00], b"", &aws, &[0x80], AWS_ACCESS_KEY_ID, Some(h_aws));
    push_raw(&[0xc3, 0x28], b"", &ghp, &[0xff], GITHUB_TOKEN, None);
    push_raw(&[0xe2, 0x80, 0x00], b"", &google, &[0xfe], GOOGLE_API_KEY, None);
    push_raw(&[0xff], b"", &openai, &[0x80], OPENAI_KEY, None);
    push_raw(&[0xfe, 0xff], b"", &slack, &[0x00], SLACK_TOKEN, None);
    push_raw(&[0x80, 0x81], b"", &stripe, &[0xff], STRIPE_LIVE_KEY, None);
    push_raw(&[0x00, 0xff, 0xfe], b"", &pem, &[0x00, 0xff], PRIVATE_KEY_BLOCK, Some(h_pem));
    // NUL-terminated .rodata-style assignment and invalid-UTF-8-bounded assignment.
    push_raw(
        &[0x00],
        b"api_key=",
        &assign_nul_val,
        &[0x00],
        SENSITIVE_ASSIGNMENT,
        Some(h_assign_nul),
    );
    push_raw(
        &[0xff, 0xfe],
        b"password=",
        &assign_bin_val,
        &[0xfe, 0xff],
        SENSITIVE_ASSIGNMENT,
        None,
    );
    push_raw(&[0xff, 0x00, 0xfe], b"", &phrase, &[0x00, 0xff], RECOVERY_PHRASE, Some(h_phrase));

    let found = find_bytes_with_handles(&ks, &binary);
    assert_eq!(found, expected);
    for item in &found {
        assert_eq!(ks.known_secret_of(&binary[item.range()]).map(Handle), item.handle);
    }
    for unknown in [&ghp, &google, &openai, &slack, &stripe, &assign_bin_val] {
        assert!(
            ks.known_secret_of(unknown.as_bytes()).is_none(),
            "no unknown secret is deposited"
        );
    }
}

#[test]
fn raw_binary_scan_deduplicates_and_keeps_exact_spans_across_windows() {
    let mut ks = Keystore::in_memory();
    let step = SCAN_WINDOW_BYTES - SCAN_WINDOW_OVERLAP_BYTES;

    let aws = format!("AKIA{}", "M2N4".repeat(4));
    let stripe = format!("sk_live_{}", "P6Q8".repeat(6));
    // Variable-length key (8 + 56 = 64 bytes) crossing win_end with >32 body bytes before the cut.
    let openai_proj = format!("sk-proj-{}", "K3m9_".repeat(11) + "Z");
    let ghp = format!("ghp_{}", "T5v7".repeat(9));
    // 20 KiB PEM block (> SCAN_WINDOW_OVERLAP_BYTES = 16 KiB) crossing win_start and win_end.
    let pem_line = format!("{}\n", "Q".repeat(63));
    let pem_body = pem_line.repeat(20 * 1024 / pem_line.len());
    let big_pem = format!(
        "-----{} RSA PRIVATE KEY-----\n{pem_body}-----END RSA PRIVATE KEY-----",
        "BEGIN"
    );
    let phrase = phrase_of(&[0xff; 32]);

    let h_aws = Handle(keep(&mut ks, &aws, false).id);
    let h_openai = Handle(keep(&mut ks, &openai_proj, false).id);
    let h_ghp = Handle(keep(&mut ks, &ghp, false).id);
    let h_pem = Handle(keep(&mut ks, &big_pem, false).id);

    // Fill 5 windows with invalid UTF-8 bytes so offsets would shift wildly under lossy UTF-8.
    let mut blob = vec![0xff_u8; 5 * SCAN_WINDOW_BYTES];
    let mut write_at = |at: usize, data: &[u8]| {
        blob[at..at + data.len()].copy_from_slice(data);
    };

    // 1. Window 0 early.
    let at_early = 1024;
    write_at(at_early, aws.as_bytes());
    // 2. Straddling win_start of window 1 (step = 48 KiB).
    let at_straddle_start = step - 10;
    write_at(at_straddle_start, stripe.as_bytes());
    // 3. Inside overlap [48 KiB .. 64 KiB] (seen by windows 0 and 1; must dedup to one match).
    let at_overlap = step + 4096;
    write_at(at_overlap, aws.as_bytes());
    // 4. Variable-length `sk-proj-` straddling win_end of window 0 (38 body bytes before cut).
    let at_straddle_end = SCAN_WINDOW_BYTES - 46;
    write_at(at_straddle_end, openai_proj.as_bytes());
    // 5. Prose lookalike with `sk-proj-` starting at win_start of window 2: must NOT match.
    let lookalike = format!("notakey_sk-proj-{}", "a".repeat(36));
    write_at(2 * step - "notakey_".len(), lookalike.as_bytes());
    // 6. `api_key=ghp_...` straddling win_end of window 1: full GITHUB_TOKEN, not assignment.
    let assign_ghp = format!("api_key={ghp}");
    let at_assign_ghp = step + SCAN_WINDOW_BYTES - 24;
    write_at(at_assign_ghp, assign_ghp.as_bytes());
    let at_ghp = at_assign_ghp + "api_key=".len();
    // 7. Non-ASCII `é` (0xc3 0xa9) straddling win_start of window 3 before `password=...`.
    let accented = format!("épassword={}7711{}", "Ab", "Cd");
    write_at(3 * step - 1, accented.as_bytes());
    // 8. 20 KiB PEM block (> overlap) starting before win_start of window 4.
    let at_big_pem = 4 * step - 2 * 1024;
    write_at(at_big_pem, big_pem.as_bytes());
    // 9. Recovery phrase straddling win_end of window 4 (4 * step + 64 KiB).
    let at_phrase = 4 * step + SCAN_WINDOW_BYTES - 20;
    write_at(at_phrase, phrase.as_bytes());

    let found = find_bytes_with_handles(&ks, &blob);
    let expected = vec![
        FoundInBytes {
            start: at_early,
            end: at_early + aws.len(),
            pattern: AWS_ACCESS_KEY_ID,
            handle: Some(h_aws),
        },
        FoundInBytes {
            start: at_straddle_start,
            end: at_straddle_start + stripe.len(),
            pattern: STRIPE_LIVE_KEY,
            handle: None,
        },
        FoundInBytes {
            start: at_overlap,
            end: at_overlap + aws.len(),
            pattern: AWS_ACCESS_KEY_ID,
            handle: Some(h_aws),
        },
        FoundInBytes {
            start: at_straddle_end,
            end: at_straddle_end + openai_proj.len(),
            pattern: OPENAI_KEY,
            handle: Some(h_openai),
        },
        FoundInBytes {
            start: at_ghp,
            end: at_ghp + ghp.len(),
            pattern: GITHUB_TOKEN,
            handle: Some(h_ghp),
        },
        FoundInBytes {
            start: at_big_pem,
            end: at_big_pem + big_pem.len(),
            pattern: PRIVATE_KEY_BLOCK,
            handle: Some(h_pem),
        },
        FoundInBytes {
            start: at_phrase,
            end: at_phrase + phrase.len(),
            pattern: RECOVERY_PHRASE,
            handle: None,
        },
    ];
    assert_eq!(found, expected);
    for item in &found {
        assert_eq!(ks.known_secret_of(&blob[item.range()]).map(Handle), item.handle);
    }

    // An unclosed PEM BEGIN running past SCAN_WINDOW_BYTES must NOT produce a truncated match.
    let mut unclosed = vec![0xff_u8; 1024];
    unclosed.extend_from_slice(format!("-----{} RSA PRIVATE KEY-----\n", "BEGIN").as_bytes());
    unclosed.extend_from_slice(pem_line.repeat(2 * SCAN_WINDOW_BYTES / pem_line.len()).as_bytes());
    assert!(
        find_bytes(&unclosed).is_empty(),
        "unclosed PEM block spanning windows is not a valid private key block"
    );
}

#[test]
fn raw_binary_scan_respects_custody_lifecycle_and_reopened_file_keystore() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();

    let v1 = fake_openai_key('A');
    let v2 = fake_openai_key('B');
    let v3 = format!("AKIA{}", "C1D2".repeat(4));
    let v4 = format!("ghp_{}", "E3f4".repeat(9));
    let v5_unknown = format!("AIza{}", "G5h6-".repeat(7));
    let mut near_miss = v1.clone();
    near_miss.pop();
    near_miss.push('Z');

    let rec12 = keep(&mut ks, &v1, false);
    let (rec12, _) =
        rotate(&mut ks, &rec12, SecretValue::from_text(&v2), id("owner"), Moment(11)).unwrap();
    let h12 = Handle(rec12.id);

    let rec3 = keep(&mut ks, &v3, false);
    let _ = take_back(&rec3, &[], id("owner")).unwrap();
    let h3 = Handle(rec3.id);

    let rec4 = keep(&mut ks, &v4, false);
    let _ = erase(&mut ks, &rec4, &[]).unwrap();

    drop(ks);
    let before_disk = keystore_file::keystore_file_contents(folder.path());
    let ks = Keystore::open(folder.path()).unwrap();

    let mut binary = Vec::new();
    let mut push = |secret: &str| {
        binary.extend_from_slice(&[0xff, 0x00, 0xfe]);
        let s = binary.len();
        binary.extend_from_slice(secret.as_bytes());
        let e = binary.len();
        binary.extend_from_slice(&[0x80, 0xc3, 0x28]);
        (s, e)
    };
    let s1 = push(&v1);
    let s2 = push(&v2);
    let s3 = push(&v3);
    let s4 = push(&v4);
    let s_near = push(&near_miss);
    let s5 = push(&v5_unknown);

    let found = find_bytes_with_handles(&ks, &binary);
    assert_eq!(
        found,
        vec![
            FoundInBytes {
                start: s1.0,
                end: s1.1,
                pattern: OPENAI_KEY,
                handle: Some(h12),
            },
            FoundInBytes {
                start: s2.0,
                end: s2.1,
                pattern: OPENAI_KEY,
                handle: Some(h12),
            },
            FoundInBytes {
                start: s3.0,
                end: s3.1,
                pattern: AWS_ACCESS_KEY_ID,
                handle: Some(h3),
            },
            FoundInBytes {
                start: s4.0,
                end: s4.1,
                pattern: GITHUB_TOKEN,
                handle: None,
            },
            FoundInBytes {
                start: s_near.0,
                end: s_near.1,
                pattern: OPENAI_KEY,
                handle: None,
            },
            FoundInBytes {
                start: s5.0,
                end: s5.1,
                pattern: GOOGLE_API_KEY,
                handle: None,
            },
        ]
    );

    let after_disk = keystore_file::keystore_file_contents(folder.path());
    assert_eq!(
        before_disk, after_disk,
        "raw binary scan writes nothing to the keystore on disk"
    );
}

#[test]
fn raw_binary_scan_handles_adversarial_unclosed_pem_and_long_runs_linearly() {
    let mut input = Vec::new();
    let begin = format!("-----{} PRIVATE KEY-----", "BEGIN");
    for _ in 0..2000 {
        input.extend_from_slice(begin.as_bytes());
    }
    input.push(b'!');
    input.extend_from_slice(b"-----END PRIVATE KEY-----\n");
    assert!(find_bytes(&input).is_empty());

    // Long single token/segment (> 3 windows) followed by a real key at the end.
    let mut big = vec![b'a'; 3 * SCAN_WINDOW_BYTES];
    big.extend_from_slice(&[0xff, 0x00]);
    let aws = format!("AKIA{}", "W9X8".repeat(4));
    let at = big.len();
    big.extend_from_slice(aws.as_bytes());
    big.push(0xfe);
    let found = find_bytes(&big);
    assert_eq!(
        found,
        vec![crate::scan::Found {
            start: at,
            end: at + aws.len(),
            pattern: AWS_ACCESS_KEY_ID,
        }]
    );
}

// ---- Secret's kinds of signed act ----------------------------------------------------------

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
#[test]
fn listed_secret_projects_every_placement_kind_and_never_carries_value_or_key_bytes() {
    use crate::renewal::RenewalClient;

    let mut ks = Keystore::in_memory();
    let other_secret = SecretId::of(&[b"confidential-client-secret"]);
    let issuer = Destination {
        host: "issuer.example.test".into(),
        subdomains: false,
    };
    let cases = [
        (Placement::BearerHeader, PlacementKind::BearerHeader),
        (
            Placement::Header("x-custom-secret-header".into()),
            PlacementKind::Header,
        ),
        (
            Placement::BearerRenewed {
                issuer: issuer.clone(),
                path: "/oauth/secret-token-path".into(),
            },
            PlacementKind::BearerRenewed,
        ),
        (
            Placement::BearerRenewedByClient {
                issuer: issuer.clone(),
                path: "/oauth/client-token-path".into(),
                client: RenewalClient::Confidential {
                    id: "confidential-client-id-marker".into(),
                    secret: Handle(other_secret),
                },
            },
            PlacementKind::BearerRenewedByClient,
        ),
        (
            Placement::ClientSecret {
                issuer: issuer.clone(),
            },
            PlacementKind::ClientSecret,
        ),
    ];

    for (idx, (placement, expected_kind)) in cases.into_iter().enumerate() {
        let secret_bytes = Keystore::random(32);
        let ask = PutAsk {
            place: world_place(),
            bindings: vec![binding()],
            placement,
            paid: idx % 2 == 1,
            by: PutBy::Owner(id("owner")),
            now: Moment(10 + idx as u64),
        };
        let kept = put(&mut ks, SecretValue::new(secret_bytes.clone()), ask).expect("put");
        let rotated_bytes = Keystore::random(32);
        let (record, _) = rotate(
            &mut ks,
            &kept.record,
            SecretValue::new(rotated_bytes.clone()),
            id("owner"),
            Moment(20 + idx as u64),
        )
        .expect("rotate");
        let revealed = reveal(
            &record,
            RevealAsk {
                to: id("owner"),
                why: "audit".into(),
                basis: Some(RevealBasis::OwnerYes(id("yes"))),
            },
        )
        .expect("reveal");
        let lent = if !revealed.record.paid {
            Some(lend(&revealed.record, lend_ask(10_000)).expect("lend"))
        } else {
            None
        };
        let current = lent.as_ref().map_or(&revealed.record, |l| &l.record);

        let listed = ListedSecret::from(current);
        assert_eq!(listed.secret, current.id);
        assert_eq!(listed.handle, kept.handle.text());
        assert_eq!(listed.state, ValueState::Kept);
        assert_eq!(listed.place, world_place());
        assert_eq!(listed.bindings, vec![binding()]);
        assert_eq!(listed.placement, expected_kind);
        assert_eq!(listed.paid, idx % 2 == 1);
        assert_eq!(listed.version, 2);
        assert_eq!(listed.open_lends, u32::from(lent.is_some()));
        assert_eq!(listed.reveals, 1);

        let encoded = postcard::to_allocvec(&listed).expect("encode listed");
        let debug = format!("{listed:?}");
        let other_stored = other_secret.0.to_stored();
        let other_hex = other_secret.0.to_hex();
        for forbidden in [
            secret_bytes.as_slice(),
            &secret_bytes[..8],
            rotated_bytes.as_slice(),
            &rotated_bytes[..8],
            b"x-custom-secret-header".as_slice(),
            b"/oauth/secret-token-path".as_slice(),
            b"/oauth/client-token-path".as_slice(),
            b"confidential-client-id-marker".as_slice(),
            other_stored.as_slice(),
            other_hex.as_bytes(),
        ] {
            assert!(!contains(&encoded, forbidden), "postcard leaked bytes");
            assert!(!contains(debug.as_bytes(), forbidden), "Debug leaked bytes");
        }
        for version in &current.versions {
            assert!(!contains(&encoded, &version.wrap.0.to_stored()));
            assert!(!contains(
                debug.as_bytes(),
                version.wrap.0.to_hex().as_bytes()
            ));
            if let Some(env) = &version.sealed {
                assert!(!contains(&encoded, env.as_bytes()));
                assert!(!contains(&encoded, &env.as_bytes()[..8]));
            }
        }
        for lend_id in &current.open_lends {
            assert!(!contains(&encoded, &lend_id.0.to_stored()));
            assert!(!contains(debug.as_bytes(), lend_id.0.to_hex().as_bytes()));
        }
    }

    let mut record = keep(&mut ks, "state-check-value-0123456789abcd", false);
    let closed = take_back(&record, &[], id("owner")).expect("take back");
    let listed_tb = ListedSecret::from(&closed.record);
    assert_eq!(listed_tb.state, ValueState::TakenBack);
    assert_eq!(listed_tb.open_lends, 0);

    let prepared = prepare_erase(&closed.record, &[]).expect("prepare erase");
    let listed_erased = ListedSecret::from(&prepared.closed.record);
    assert_eq!(listed_erased.state, ValueState::Erased);
    assert_eq!(listed_erased.open_lends, 0);

    record.versions.clear();
    assert_eq!(ListedSecret::from(&record).version, 0);
}

fn encode_b64_standard(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

#[test]
fn classify_blob_taint_distinguishes_clean_live_base64_pattern_and_stale() {
    let mut ks = Keystore::in_memory();
    let v1 = "custodied-secret-v1-alpha-0123456789";
    let v2 = "custodied-secret-v2-bravo-9876543210";
    let taken_val = "taken-back-secret-gamma-112233445566";
    let rec = keep(&mut ks, v1, false);
    let rec_taken = keep(&mut ks, taken_val, false);
    let custody = vec![rec.clone(), rec_taken.clone()];

    // Clean bytes.
    assert_eq!(ks.classify_blob_taint(b"plain document bytes", &custody, None), BlobTaint::Clean);

    // Current kept secret: verbatim, base64 core, and blank-wrapped base64 core -> TaintedLive.
    let verbatim = format!("prefix-{v1}-suffix");
    assert_eq!(ks.classify_blob_taint(verbatim.as_bytes(), &custody, None), BlobTaint::TaintedLive);
    let b64 = encode_b64_standard(v1.as_bytes());
    let wrapped = format!("wrap:{}\n {} ", &b64[..12], &b64[12..]);
    assert_eq!(ks.classify_blob_taint(b64.as_bytes(), &custody, None), BlobTaint::TaintedLive);
    assert_eq!(ks.classify_blob_taint(wrapped.as_bytes(), &custody, None), BlobTaint::TaintedLive);

    // Raw secret pattern respects allowed_pattern.
    let pat = fake_openai_key('q');
    assert_eq!(ks.classify_blob_taint(pat.as_bytes(), &custody, None), BlobTaint::TaintedLive);
    assert_eq!(
        ks.classify_blob_taint(pat.as_bytes(), &custody, Some(&OPENAI_KEY)),
        BlobTaint::Clean,
    );

    // Missing custody record fails closed to TaintedLive.
    assert_eq!(ks.classify_blob_taint(verbatim.as_bytes(), &[], None), BlobTaint::TaintedLive);

    // Rotate rec from v1 -> v2: v2 is TaintedLive, v1 (verbatim and base64) is TaintedStale.
    let (rotated, _) =
        rotate(&mut ks, &rec, SecretValue::from_text(v2), id("owner"), Moment(20))
            .expect("rotate");
    let closed = take_back(&rec_taken, &[], id("owner")).expect("take back");
    let custody = vec![rotated.clone(), closed.record.clone()];

    let cur = format!("cur:{v2}");
    let old = format!("old:{v1}");
    let tb = format!("tb:{taken_val}");
    assert_eq!(ks.classify_blob_taint(cur.as_bytes(), &custody, None), BlobTaint::TaintedLive);
    assert_eq!(ks.classify_blob_taint(old.as_bytes(), &custody, None), BlobTaint::TaintedStale);
    assert_eq!(ks.classify_blob_taint(wrapped.as_bytes(), &custody, None), BlobTaint::TaintedStale);
    assert_eq!(ks.classify_blob_taint(tb.as_bytes(), &custody, None), BlobTaint::TaintedStale);

    // Severity order: TaintedLive > TaintedStale > Clean, regardless of order or raw pattern.
    let live_then_stale = format!("{v2} then {v1}");
    let stale_then_live = format!("{v1} then {v2}");
    let pat_and_stale = format!("{pat} and {v1}");
    assert_eq!(
        ks.classify_blob_taint(live_then_stale.as_bytes(), &custody, None),
        BlobTaint::TaintedLive,
    );
    assert_eq!(
        ks.classify_blob_taint(stale_then_live.as_bytes(), &custody, None),
        BlobTaint::TaintedLive,
    );
    assert_eq!(
        ks.classify_blob_taint(pat_and_stale.as_bytes(), &custody, None),
        BlobTaint::TaintedLive,
    );

    // Unopenable current version on a rotated secret fails closed to TaintedLive.
    let mut unopenable = rotated.clone();
    unopenable.versions.last_mut().expect("v2").sealed = None;
    assert_eq!(
        ks.classify_blob_taint(cur.as_bytes(), &[unopenable], None),
        BlobTaint::TaintedLive,
    );
}

#[test]
fn classify_blob_taint_live_dominates_stale_shared_and_unopenable() {
    let mut ks = Keystore::in_memory();
    let wrap_b64 = |raw: &str| {
        let b64 = encode_b64_standard(raw.as_bytes());
        format!("blk:{}\n {} ", &b64[..12], &b64[12..])
    };

    let v1 = "custodied-old-alpha-0123456789abcdef";
    let v2 = "custodied-live-bravo-9876543210fedcba";
    let taken_val = "taken-back-gamma-1122334455667788";
    let shared_tb_val = "shared-taken-delta-2233445566778899";
    let shared_rot_val = "shared-rotated-epsilon-3344556677889900";
    let pending_val = "pending-deposit-zeta-4455667788990011";

    let rec = keep(&mut ks, v1, false);
    let (rotated, _) =
        rotate(&mut ks, &rec, SecretValue::from_text(v2), id("owner"), Moment(20))
            .expect("rotate");
    let rec_taken = keep(&mut ks, taken_val, false);
    let closed_taken = take_back(&rec_taken, &[], id("owner")).expect("take back");

    let shared_tb_a = keep(&mut ks, shared_tb_val, false);
    let shared_tb_b = keep(&mut ks, shared_tb_val, false);
    assert_ne!(shared_tb_a.id, shared_tb_b.id);
    let closed_tb_a = take_back(&shared_tb_a, &[], id("owner")).expect("take back shared a");
    let closed_tb_b = take_back(&shared_tb_b, &[], id("owner")).expect("take back shared b");

    let shared_rot_a = keep(&mut ks, shared_rot_val, false);
    let shared_rot_b = keep(&mut ks, shared_rot_val, false);
    assert_ne!(shared_rot_a.id, shared_rot_b.id);
    let (rot_a, _) = rotate(
        &mut ks,
        &shared_rot_a,
        SecretValue::from_text("shared-rot-next-a-5566778899001122"),
        id("owner"),
        Moment(21),
    )
    .expect("rotate shared a");
    let (rot_b, _) = rotate(
        &mut ks,
        &shared_rot_b,
        SecretValue::from_text("shared-rot-next-b-6677889900112233"),
        id("owner"),
        Moment(22),
    )
    .expect("rotate shared b");

    let _pending = deposit(&mut ks, SecretValue::from_text(pending_val), None).expect("deposit");

    let base_custody = vec![rotated.clone(), closed_taken.record.clone()];
    let v1_b64 = encode_b64_standard(v1.as_bytes());
    let v2_b64 = encode_b64_standard(v2.as_bytes());
    let v1_wrapped = wrap_b64(v1);
    let v2_wrapped = wrap_b64(v2);

    // 1. Mixed stale + live secret in both orders (verbatim, base64 core, wrapped base64 core).
    for mixed in [
        format!("{v1} then {v2}"),
        format!("{v2} then {v1}"),
        format!("{v1} then {v2_b64}"),
        format!("{v1} then {v2_wrapped}"),
        format!("{v2_wrapped} then {v1}"),
        format!("{v1_b64} then {v2_b64}"),
        format!("{v2_b64} then {v1_b64}"),
        format!("{v1_b64} then {v2_wrapped}"),
        format!("{v1_wrapped} then {v2_wrapped}"),
        format!("{v2_wrapped} then {v1_wrapped}"),
    ] {
        assert_eq!(
            ks.classify_blob_taint(mixed.as_bytes(), &base_custody, None),
            BlobTaint::TaintedLive,
        );
    }

    // 2. Mixed stale secret + raw secret pattern (OpenAI, AWS, GitHub).
    let openai_pat = fake_openai_key('p');
    let aws_pat = format!("AKIA{}", "D4F6".repeat(4));
    let gh_pat = format!("ghp_{}", "A1b2".repeat(9));
    for mixed in [
        format!("{v1} and {openai_pat}"),
        format!("{openai_pat} and {v1}"),
        format!("{v1_wrapped} and {openai_pat}"),
        format!("{v1} and {aws_pat}"),
        format!("{v1} and {gh_pat}"),
    ] {
        assert_eq!(
            ks.classify_blob_taint(mixed.as_bytes(), &base_custody, None),
            BlobTaint::TaintedLive,
        );
    }
    assert_eq!(
        ks.classify_blob_taint(
            format!("{v1} and {openai_pat}").as_bytes(),
            &base_custody,
            Some(&OPENAI_KEY),
        ),
        BlobTaint::TaintedStale,
    );

    // 3. Shared-value secret: live Kept holder dominates TakenBack / rotated-away in both orders.
    let shared_tb_wrapped = wrap_b64(shared_tb_val);
    let shared_rot_wrapped = wrap_b64(shared_rot_val);
    for live_dominates_custody in [
        vec![closed_tb_a.record.clone(), shared_tb_b.clone()],
        vec![shared_tb_a.clone(), closed_tb_b.record.clone()],
    ] {
        assert_eq!(
            ks.classify_blob_taint(shared_tb_val.as_bytes(), &live_dominates_custody, None),
            BlobTaint::TaintedLive,
        );
        assert_eq!(
            ks.classify_blob_taint(shared_tb_wrapped.as_bytes(), &live_dominates_custody, None),
            BlobTaint::TaintedLive,
        );
    }
    assert_eq!(
        ks.classify_blob_taint(
            shared_tb_val.as_bytes(),
            &[closed_tb_a.record.clone(), closed_tb_b.record.clone()],
            None,
        ),
        BlobTaint::TaintedStale,
    );
    for live_dominates_custody in [
        vec![rot_a.clone(), shared_rot_b.clone()],
        vec![shared_rot_a.clone(), rot_b.clone()],
    ] {
        assert_eq!(
            ks.classify_blob_taint(shared_rot_val.as_bytes(), &live_dominates_custody, None),
            BlobTaint::TaintedLive,
        );
        assert_eq!(
            ks.classify_blob_taint(shared_rot_wrapped.as_bytes(), &live_dominates_custody, None),
            BlobTaint::TaintedLive,
        );
    }
    assert_eq!(
        ks.classify_blob_taint(shared_rot_val.as_bytes(), &[rot_a, rot_b], None),
        BlobTaint::TaintedStale,
    );

    // 4. Missing custody holder (empty slice, partial shared custody, unsettled pending deposit).
    assert_eq!(ks.classify_blob_taint(v1.as_bytes(), &[], None), BlobTaint::TaintedLive);
    assert_eq!(ks.classify_blob_taint(v1_wrapped.as_bytes(), &[], None), BlobTaint::TaintedLive);
    assert_eq!(
        ks.classify_blob_taint(shared_tb_val.as_bytes(), &[closed_tb_a.record.clone()], None),
        BlobTaint::TaintedLive,
    );
    assert_eq!(
        ks.classify_blob_taint(shared_tb_val.as_bytes(), &[closed_tb_b.record.clone()], None),
        BlobTaint::TaintedLive,
    );
    assert_eq!(
        ks.classify_blob_taint(pending_val.as_bytes(), &base_custody, None),
        BlobTaint::TaintedLive,
    );

    // 5. Unopenable current version (sealed = None) or empty versions on a Kept record.
    let mut unopenable = rotated.clone();
    unopenable.versions.last_mut().expect("v2").sealed = None;
    for blob in [v2.as_bytes(), v1.as_bytes(), v1_wrapped.as_bytes()] {
        assert_eq!(
            ks.classify_blob_taint(blob, std::slice::from_ref(&unopenable), None),
            BlobTaint::TaintedLive,
        );
    }
    let mut empty_versions = rotated;
    empty_versions.versions.clear();
    assert_eq!(
        ks.classify_blob_taint(v1.as_bytes(), &[empty_versions], None),
        BlobTaint::TaintedLive,
    );

    // 6. Stale-only blobs stay TaintedStale and clean bytes stay Clean.
    for stale in [v1.as_bytes(), v1_b64.as_bytes(), v1_wrapped.as_bytes(), taken_val.as_bytes()] {
        assert_eq!(
            ks.classify_blob_taint(stale, &base_custody, None),
            BlobTaint::TaintedStale,
        );
    }
    assert_eq!(
        ks.classify_blob_taint(b"plain benign document bytes", &base_custody, None),
        BlobTaint::Clean,
    );
}

#[test]
fn classify_blob_taint_catches_rehydrated_base64_and_json_percent_layers() {
    let json_escape_bytes = |bytes: &[u8]| -> String {
        let mut out = String::with_capacity(bytes.len() * 6);
        for &b in bytes {
            out.push_str(&format!("\\u00{b:02x}"));
        }
        out
    };
    let percent_encode_bytes = |bytes: &[u8]| -> String {
        let mut out = String::with_capacity(bytes.len() * 3);
        for &b in bytes {
            out.push_str(&format!("%{b:02X}"));
        }
        out
    };
    let utf8_per_byte = |bytes: &[u8]| -> Vec<u8> {
        let mut out = Vec::with_capacity(bytes.len() * 2);
        for &b in bytes {
            if b < 0x80 {
                out.push(b);
            } else {
                out.push(0xc0 | (b >> 6));
                out.push(0x80 | (b & 0x3f));
            }
        }
        out
    };

    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();

    let v1 = "rehydrate-secret-old-alpha-0123456789";
    let v2 = "rehydrate-secret-live-bravo-9876543210";
    let taken_val = "rehydrate-secret-taken-gamma-1122334455";
    let bin_val: &[u8] = b"\x80\x81\xfe\xffrehydrate-bin-secret-998877";

    let rec = keep(&mut ks, v1, false);
    let (rotated, _) =
        rotate(&mut ks, &rec, SecretValue::from_text(v2), id("owner"), Moment(20))
            .expect("rotate");
    let rec_taken = keep(&mut ks, taken_val, false);
    let closed_taken = take_back(&rec_taken, &[], id("owner")).expect("take back");
    let bin_rec = put(
        &mut ks,
        SecretValue::new(bin_val.to_vec()),
        PutAsk {
            place: world_place(),
            bindings: vec![binding()],
            placement: Placement::BearerHeader,
            paid: false,
            by: PutBy::Owner(id("owner")),
            now: Moment(15),
        },
    )
    .expect("put binary secret")
    .record;

    let custody = vec![rotated.clone(), closed_taken.record.clone(), bin_rec.clone()];
    let record_of = |sid: &SecretId| Ok(custody.iter().find(|r| r.id == *sid).cloned());
    let swept = sweep_deposits(&mut ks, &BTreeSet::new(), &record_of).expect("sweep settled");
    assert_eq!(swept.kept, 4);
    assert!(ks.pending_deposits().is_empty());
    drop(ks);

    // Reopen after process restart: settled secrets start whole-only until rehydrated.
    let mut ks = Keystore::open(folder.path()).unwrap();
    assert!(!ks.lengths_known_whole_only().is_empty());

    let v1_b64 = encode_b64_standard(v1.as_bytes());
    let v2_b64 = encode_b64_standard(v2.as_bytes());
    let taken_b64 = encode_b64_standard(taken_val.as_bytes());
    let v2_b64_wrapped = format!("wrap:{}\n {} ", &v2_b64[..12], &v2_b64[12..]);
    let v1_b64_wrapped = format!("wrap:{}\n {} ", &v1_b64[..12], &v1_b64[12..]);

    // Before explicit rehydration, on-the-fly fallback_cores still classify base64 accurately.
    assert_eq!(ks.classify_blob_taint(v2_b64.as_bytes(), &custody, None), BlobTaint::TaintedLive);
    assert_eq!(
        ks.classify_blob_taint(v2_b64_wrapped.as_bytes(), &custody, None),
        BlobTaint::TaintedLive,
    );
    assert_eq!(ks.classify_blob_taint(v1_b64.as_bytes(), &custody, None), BlobTaint::TaintedStale);
    assert_eq!(
        ks.classify_blob_taint(taken_b64.as_bytes(), &custody, None),
        BlobTaint::TaintedStale,
    );

    // (a) Explicit rehydrate_known_prefixes populates in-memory prefixes for every settled record.
    ks.rehydrate_known_prefixes(&custody);
    assert!(ks.lengths_known_whole_only().is_empty());
    assert_eq!(ks.classify_blob_taint(v2_b64.as_bytes(), &custody, None), BlobTaint::TaintedLive);
    assert_eq!(
        ks.classify_blob_taint(v2_b64_wrapped.as_bytes(), &custody, None),
        BlobTaint::TaintedLive,
    );
    assert_eq!(ks.classify_blob_taint(v2_b64.as_bytes(), &[], None), BlobTaint::TaintedLive);
    assert_eq!(ks.classify_blob_taint(v1_b64.as_bytes(), &custody, None), BlobTaint::TaintedStale);
    assert_eq!(
        ks.classify_blob_taint(v1_b64_wrapped.as_bytes(), &custody, None),
        BlobTaint::TaintedStale,
    );
    assert_eq!(
        ks.classify_blob_taint(taken_b64.as_bytes(), &custody, None),
        BlobTaint::TaintedStale,
    );

    // (b) JSON-escaped, percent-encoded, nested, and per-byte UTF-8 layers (raw & base64).
    let v2_json = json_escape_bytes(v2.as_bytes());
    let v2_b64_json = json_escape_bytes(v2_b64.as_bytes());
    let v1_json = json_escape_bytes(v1.as_bytes());
    let v1_b64_json = json_escape_bytes(v1_b64.as_bytes());
    let v2_pct = percent_encode_bytes(v2.as_bytes());
    let v2_b64_pct = percent_encode_bytes(v2_b64.as_bytes());
    let v1_pct = percent_encode_bytes(v1.as_bytes());
    let v1_b64_pct = percent_encode_bytes(v1_b64.as_bytes());
    let nested_pct_json_b64 = percent_encode_bytes(v2_b64_json.as_bytes());
    let bin_per_byte = utf8_per_byte(bin_val);
    let bin_json = json_escape_bytes(bin_val);
    let stale_raw_and_live_pct = format!("old:{v1} next:{v2_pct}");

    for live_blob in [
        v2_json.as_bytes(),
        v2_b64_json.as_bytes(),
        v2_pct.as_bytes(),
        v2_b64_pct.as_bytes(),
        nested_pct_json_b64.as_bytes(),
        bin_per_byte.as_slice(),
        bin_json.as_bytes(),
        stale_raw_and_live_pct.as_bytes(),
    ] {
        assert_eq!(
            ks.classify_blob_taint(live_blob, &custody, None),
            BlobTaint::TaintedLive,
        );
    }
    for stale_blob in [
        v1_json.as_bytes(),
        v1_b64_json.as_bytes(),
        v1_pct.as_bytes(),
        v1_b64_pct.as_bytes(),
    ] {
        assert_eq!(
            ks.classify_blob_taint(stale_blob, &custody, None),
            BlobTaint::TaintedStale,
        );
    }

    // (c) Clean text (including benign escapes and UTF-8) stays Clean.
    for clean in [
        b"plain benign document text".as_slice(),
        b"benign json \\u0041\\n and percent %20%42",
        "benign utf-8 caf\u{00e9} text".as_bytes(),
    ] {
        assert_eq!(ks.classify_blob_taint(clean, &custody, None), BlobTaint::Clean);
    }
}

/// The encryption switch, piece 6, the part that lives in Secret: the algorithm id, the split of the receiving key, key handles.
mod part_keys;
/// The small guards of the Five-Loss Guard List that stand nowhere else.
mod named_guards;
