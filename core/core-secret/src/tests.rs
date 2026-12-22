use super::*;
use crate::acts::*;
use crate::broker::*;
use crate::custody::*;
use crate::scan::{LiftAsk, find, lift};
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
/// The guards before a secret leaves, Secret's Settings.
mod leaving_guards;
/// The broker's outside request, a port the host fills.
mod broker_port;
/// A caller's basis never says that a guard is relaxed; the guards in force are handed in apart.
mod caller_basis;
/// Equal bytes of two kept values: one share of the index per id.
mod equal_bytes;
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

#[test]
fn debug_shows_no_key_bytes() {
    let mut ks = Keystore::in_memory();
    let h = ks.generate();
    let text = format!("{ks:?} {h:?} {:?}", ks.public(&h).unwrap());
    assert!(text.contains("Keystore(1 keys)"));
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
/// The encryption switch, piece 6, the part that lives in Secret: the algorithm id, the split of the receiving key, key handles.
mod part_keys;
