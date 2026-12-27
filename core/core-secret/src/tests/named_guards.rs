//! Guards of the Five-Loss Guard List (NOTES.md) whose guarantee no other test asks. Each is small and named by what
//! it holds. The three fixed values were made by an earlier build and are never made again to fit a change.

use super::keystore_file::keystore_file_contents;
use super::*;
use crate::broker::release;
use crate::envelope::{Secret32, open_with};
use crate::renewal::{RenewalAnswer, read_renewal_answer};
use crate::session_evidence::{locate_spans, open_span, seal_span};
use core_rows::store::{Row, RowKey, Stamp};

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn an_envelope_an_earlier_build_sealed_still_opens() {
    let sealed = unhex(
        "02c1aced8510c3875be460721e687617099e0000004f4e45560001000101001400000000000000010b636f72652d7365637265740b636f72652d7365637265740b636f72652d736563726574017cfd859c602f68f917b060168252ee55884dc610f665cd8a52a0122f277467fb7ef31e51b3a3e4cfad859bb7be1a7467ead7bf24916ff58a0000002ab98f065481eb55684e1b732009f058a930d1ddb892c2b7e13b7410a2d0191ab00b01700da21f1608ca56",
    );
    let opened = open_with(&[7; 32], T, b"the binding", &sealed);
    assert_eq!(opened.as_deref(), Some(&b"sealed by an earlier build"[..]));
}

/// A printed kit gives the keys it gave when it was printed, and a kept seed the post-quantum keys a vault has pinned.
#[test]
fn a_kit_and_a_kept_seed_give_the_keys_an_earlier_build_made_of_them() {
    let mut ks = Keystore::in_memory();
    let (authority, second) = ks.hold_kit(&[7; 32]);
    assert_eq!(
        authority.0.to_stored()[..],
        unhex("01bfb1168fbc79a86369a1bb244304bf699c0fa37f2f534b5e271a1d6e4b17a3e9")
    );
    assert_eq!(
        second.0.to_stored()[..],
        unhex("01a89ee61af7c07708593750cf037d137e330b09e523fdd18baae7e3325ae9ba38")
    );
    let keys = ks.signer_keys(&authority).unwrap();
    let text = |key: &Option<Vec<u8>>| {
        key.as_ref()
            .map(|key| key.iter().map(|b| format!("{b:02x}")).collect::<String>())
    };
    let pinned = Id::of(
        T,
        &[format!("{:?}", (text(&keys.lattice), text(&keys.hash_based))).as_bytes()],
    );
    assert_eq!(
        pinned.to_stored()[..],
        unhex("018ebf16b6339c74b5249e643c0237c34bb7fdf76fcfd6374de4de62105261988c")
    );
}

#[test]
fn a_recovery_kit_is_in_no_file_and_signs_nothing_once_it_is_let_go() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let (authority, second) = ks.hold_kit(&[7; 32]);
    ks.save().unwrap();
    let file = keystore_file_contents(folder.path());
    assert!(
        [authority, second]
            .iter()
            .all(|key| ks.sign(key, A, b"m").is_some() && !contains(&file, &key.0.to_stored()))
    );
    ks.let_kit_go();
    assert!(
        [authority, second]
            .iter()
            .all(|key| ks.sign(key, A, b"m").is_none())
    );
}

#[test]
fn a_lend_that_ended_before_the_hand_over_hands_over_no_byte() {
    let mut ks = Keystore::in_memory();
    let mut writer = WitnessingWriter::open(&mut ks);
    let record = keep(&mut ks, &fake_openai_key('E'), false);
    let opened = lend(&record, lend_ask(100)).unwrap();
    let commit = writer.commit(&[digest(&opened.lend), digest(&opened.record)]);
    let (ended, _, _) = end(&opened.record, &opened.lend, EndReason::WorkEnded).unwrap();
    let mut sandbox = RecordingSandbox::default();
    let refused = hand_over_to(
        &mut sandbox,
        &ks,
        &ended,
        &opened.lend,
        opened.pending,
        &commit,
    )
    .unwrap_err();
    assert_eq!(
        (refused.word, sandbox.taken.len()),
        (words::LEND_NOT_OPEN, 0)
    );
}

#[test]
fn of_two_kept_values_that_begin_alike_the_longer_is_masked_to_its_end() {
    let mut ks = Keystore::in_memory();
    let (short, tail) = (fake_openai_key('L'), "tail-0001");
    let long = format!("{short}{tail}");
    keep(&mut ks, &short, false);
    let kept = keep(&mut ks, &long, false);
    assert_eq!(ks.mask_known_values(&long), Handle(kept.id).text());
    assert!(!contains(
        &release(&ks, None, long.as_bytes()),
        tail.as_bytes()
    ));
}

#[test]
fn the_key_of_a_sealed_session_span_is_on_disk_when_the_seal_returns() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let sealed = seal_span(
        &mut ks,
        id("span"),
        world_place(),
        id("seat"),
        b"raw",
        b"decoded",
        None,
    )
    .unwrap();
    drop(ks);
    let ks = Keystore::open(folder.path()).unwrap();
    assert_eq!(
        open_span(&ks, &sealed, id("seat"), false)
            .unwrap()
            .raw
            .as_slice(),
        b"raw"
    );
}

/// A secret of an imported session is found outside JSON too: across the edge of two windows, and after bytes that are
/// no text.
#[test]
fn a_secret_of_a_session_is_found_across_an_edge_and_after_bytes_that_are_no_text() {
    let key = fake_openai_key('S');
    let found = |before: &[u8]| {
        let raw = [before, key.as_bytes(), b" "].concat();
        locate_spans(&raw)
            .iter()
            .map(|span| (span.start, span.end))
            .collect::<Vec<_>>()
            == [(before.len(), before.len() + key.len())]
    };
    assert!(
        found(&vec![b' '; SCAN_WINDOW_BYTES - 20]),
        "across a window's edge"
    );
    assert!(
        found(b"a broken byte \xff then "),
        "after a byte that is no text"
    );
}

#[test]
fn a_sealed_row_does_not_open_as_another_row_of_its_table() {
    let mut ks = Keystore::in_memory();
    let to = ks.receiving_key().unwrap();
    let policy = crate::PolicyRead::never_changed();
    let (mine, other) = (
        RowKey::by_id(Name::new("test.rows"), id("mine")),
        RowKey::by_id(Name::new("test.rows"), id("other")),
    );
    let stamp = Stamp {
        who: id("who"),
        when: Moment(1),
        basis: id("act"),
        machine: id("machine"),
    };
    let row = Row::new(
        Name::new("test.row"),
        world_place(),
        stamp,
        b"body".to_vec(),
    );
    let sealed = crate::seal_row_for_machine(&policy, &to, &mine, &row)
        .unwrap()
        .sealed()
        .unwrap()
        .into_parts()
        .0;
    assert_eq!(ks.open_sealed_row(&policy, &mine, &sealed).unwrap(), row);
    assert!(ks.open_sealed_row(&policy, &other, &sealed).is_err());
}

#[test]
fn custody_work_for_a_machine_that_may_not_hold_custody_is_refused() {
    let mut ks = Keystore::in_memory();
    let [machine, stranger, owner] =
        [ks.generate(), ks.generate(), ks.generate()].map(|key| ks.public(&key).unwrap());
    let may_hold = BTreeSet::from([machine]);
    let work = CustodyWork::TakeBack {
        secret: SecretId::of(&[b"s"]),
    };
    let payload = encode_payload(&CustodyWorkRequest {
        request: id("r"),
        work,
        executor: stranger,
    });
    let act = ActParts {
        kind: &CUSTODY_WORK_REQUEST,
        payload: &payload,
        signer: &owner,
    };
    let facts = ActFacts {
        signer: SignerStanding::LiveOwner,
        may_hold: &may_hold,
    };
    let mut part = SecretPart::default();
    assert_eq!(
        fold_act(&mut part, act, &facts).unwrap_err().word,
        words::RECIPIENT_MAY_NOT_HOLD
    );
    assert!(part.custody_work.is_empty());
}

#[test]
fn the_debug_text_of_an_archives_key_holds_no_byte_of_it() {
    assert_eq!(
        format!("{:?}", ArchiveKey::from_bytes([7; 32])),
        "ArchiveKey(..)"
    );
}

#[test]
fn a_dropped_key_is_overwritten() {
    let mut storage = std::mem::MaybeUninit::new(Secret32([0x5a; 32]));
    let key = storage.as_mut_ptr();
    // SAFETY: the slot was just initialized. It owns the key and will not drop it again.
    unsafe { key.drop_in_place() };
    // SAFETY: the field lies within the live slot. Form its address without borrowing a dropped key.
    let bytes = unsafe { &raw const (*key).0 };
    // SAFETY: Drop overwrites the byte array in place. Every bit pattern is valid for [u8; 32].
    let left = unsafe { bytes.read_volatile() };
    assert_eq!(left, [0; 32]);
}

/// Every byte of a put and of a paid read's answer is looked at: a key after the first window, and one across an edge.
#[test]
fn a_key_is_found_after_the_first_window_and_across_an_edge() {
    let key = fake_openai_key('W');
    for before in [SCAN_WINDOW_BYTES + 100, SCAN_WINDOW_BYTES - 20] {
        let content = [&vec![b' '; before][..], key.as_bytes(), &[b' '; 40][..]].concat();
        assert_eq!(
            first_pattern_in(&content, None),
            Some(OPENAI_KEY),
            "a put, {before}"
        );
        let mut answer = content;
        assert!(crate::scan::scrub_stored_in_place(&mut answer, None));
        assert!(!contains(&answer, key.as_bytes()), "an answer, {before}");
    }
}

#[test]
fn an_admission_for_one_kept_value_places_no_other() {
    let mut ks = Keystore::in_memory();
    let (one, other) = (
        keep(&mut ks, &fake_openai_key('1'), false),
        keep(&mut ks, &fake_openai_key('2'), false),
    );
    let request = OutsideRequest {
        host: binding().destination.host,
        method: "GET".into(),
        path: "/v1".into(),
    };
    let admitted = admit_use(
        &one,
        UseAsk {
            granted: Some(binding()),
            request,
            hold: None,
        },
        &RequestTable::default(),
    )
    .unwrap();
    assert!(place(&ks, &other, admitted).is_err());
}

#[test]
fn a_failing_gateway_that_says_invalid_grant_ends_no_login() {
    assert!(matches!(
        read_renewal_answer(502, br#"{"error": "invalid_grant"}"#),
        RenewalAnswer::NoAnswer
    ));
}

/// The byte that says a stored text's length is a letter for a text of 97 bytes: read together with the text it would
/// hide the name the text begins with.
#[test]
fn a_stored_text_is_scanned_without_the_length_before_it() {
    let stored = core_rows::form::encode(&format!("password=\"{}\"  ", "x7Kq".repeat(21))).unwrap();
    assert!(contains(&stored, b"apassword="), "97 is the letter a");
    assert_eq!(
        first_pattern_in_stored(&stored, None),
        Some(SENSITIVE_ASSIGNMENT)
    );
}
