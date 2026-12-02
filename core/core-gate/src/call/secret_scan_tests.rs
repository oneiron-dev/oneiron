//! Need SKILL-N4, the door of Secret's scan on a pack's put: through a rooted vault in a temporary folder, by `open`,
//! `call` and `tick` only, with the two packs of the large-bytes doors (`bytes_tests`). The strings only have the
//! shape of a key: a prefix and a run of one letter.

use super::bytes_tests::{Ask, ask, installed, kept_on_disk, named, scan_key};
use crate::core_body::part_a::setting::SlotValue;
use crate::g1::{at, call, done, refused};
use crate::open::vault_place;
use core_decls::setting::{SetBy, Value};
use core_rows::store::View;
use core_secret::scan::{AWS_ACCESS_KEY_ID, GITHUB_TOKEN, KEY_SCAN_ALLOWS_PATTERN};
use core_secret::words::CONTENT_HOLDS_A_SECRET;

fn aws_shaped() -> String {
    format!("AKIA{}", "Q".repeat(16))
}

fn github_shaped() -> String {
    format!("ghp_{}", "Q".repeat(36))
}

/// The door: a pack's put whose row text, or whose staged bytes, hold a key-shaped string is refused with Secret's
/// word, naming the pattern and the Setting and no byte of the content, and nothing of it is stored: no row, no
/// file of the bytes. Clean content is kept.
#[test]
fn skill_n4_a_put_holding_a_key_shaped_string_in_its_text_or_its_bytes_is_refused_and_nothing_is_stored() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    // A record Memory keeps for the pack holds the scan's name in its text.
    let page = b"bytes of a scan".to_vec();
    let in_text = refused(ask(&mut gate, "a key in a row's text", "shelf", "keep_scan", Ask { bytes: page.clone(), ..named(&aws_shaped()) }, 2_000));
    assert_eq!(in_text.word, CONTENT_HOLDS_A_SECRET, "{in_text}");
    assert!(in_text.why.contains(AWS_ACCESS_KEY_ID.as_str()) && in_text.why.contains(KEY_SCAN_ALLOWS_PATTERN.as_str()), "{in_text}");
    assert!(!in_text.why.contains(&aws_shaped()), "the refusal names no byte of the content: {in_text}");
    assert!(in_text.why.contains("row 0") && in_text.why.contains(core_rows::memory::TABLE_RECORD.as_str()), "the refusal names which put held it: {in_text}");
    assert!(gate.store.snapshot().get(&scan_key("shelf", &aws_shaped())).is_none(), "no record is stored");
    assert!(!kept_on_disk(&dir, &page), "nor the bytes it staged");

    let blob = format!("settings of a tool\n{}\n", github_shaped()).into_bytes();
    let in_bytes = refused(ask(&mut gate, "a key in staged bytes", "shelf", "keep", Ask { bytes: blob.clone(), ..named("tool.conf") }, 2_100));
    assert_eq!(in_bytes.word, CONTENT_HOLDS_A_SECRET, "{in_bytes}");
    assert!(in_bytes.why.contains(GITHUB_TOKEN.as_str()) && in_bytes.why.contains(&core_rows::store::BlobHash::of(&blob).to_hex()), "the refusal names the staged bytes by their hash: {in_bytes}");
    assert!(!kept_on_disk(&dir, &blob) && gate.store.blobs_in_use().is_empty(), "no file of the bytes is kept");

    done(ask(&mut gate, "clean bytes", "shelf", "keep", Ask { bytes: b"a plain page".to_vec(), ..named("page") }, 2_200));
}

/// The Owner lets ONE named pattern through with the risky Setting: content of that pattern is kept, content of
/// another is still refused.
#[test]
fn skill_n4_the_owners_one_allowed_pattern_is_kept_and_another_is_still_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let decl = gate.tables.keys.get(&KEY_SCAN_ALLOWS_PATTERN).expect("the Gate declares the key");
    assert_eq!((decl.set_by, &decl.default), (SetBy::Risky, &Value::Name(core_secret::scan::SCAN_ALLOWS_NO_PATTERN)), "risky, and no pattern allowed by default");
    let allow = SlotValue { key: KEY_SCAN_ALLOWS_PATTERN, place: core_setting::SettingPlace::Vault, value: Value::Name(GITHUB_TOKEN) };
    done(call(&mut gate, "allow one pattern", "setting.set", &allow, vault_place(), at(1_500)));
    let allowed = format!("deploy {}", github_shaped()).into_bytes();
    done(ask(&mut gate, "the allowed pattern", "shelf", "keep", Ask { bytes: allowed.clone(), ..named("allowed") }, 2_000));
    assert!(kept_on_disk(&dir, &allowed), "the allowed pattern's bytes are kept");
    let other = refused(ask(&mut gate, "another pattern", "shelf", "keep", Ask { bytes: aws_shaped().into_bytes(), ..named("other") }, 2_100));
    assert!(other.word == CONTENT_HOLDS_A_SECRET && other.why.contains(AWS_ACCESS_KEY_ID.as_str()), "{other}");
}

/// The second reading's HIGH line: the scan is judged by who CAUSED the put. A pack's body that writes through the
/// core's own write verb (`memory.put_record`, by `call_verb`) is scanned as its own put is: refused, nothing stored.
#[test]
fn skill_n4_a_put_a_packs_body_makes_through_a_core_write_verb_is_scanned_too() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let through_core = refused(ask(&mut gate, "a key through Memory's verb", "shelf", "keep_by_core", named(&aws_shaped()), 2_000));
    assert!(through_core.word == CONTENT_HOLDS_A_SECRET && through_core.why.contains(AWS_ACCESS_KEY_ID.as_str()), "{through_core}");
    assert!(gate.store.snapshot().get(&scan_key("shelf", &aws_shaped())).is_none(), "no record is stored");
    done(ask(&mut gate, "a clean record through Memory's verb", "shelf", "keep_by_core", named("a plain page"), 2_100));
    assert!(gate.store.snapshot().get(&scan_key("shelf", "a plain page")).is_some(), "a clean record is kept");
}

/// MED 5 of the second reading: a pack's bytes that reach stored rows as work it enqueues (`Answer::enqueuing`, the
/// key and the bytes Run keeps) are scanned too: the act is refused and no work is queued.
#[test]
fn skill_n4_the_key_and_bytes_of_work_a_pack_enqueues_are_scanned_too() {
    use crate::tick::pack_work_tests::{GRIND, installed, order, queued};
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let in_bytes = refused(order(&mut gate, "a key in work's bytes", &GRIND, "sack", &aws_shaped(), 2_000));
    assert!(in_bytes.word == CONTENT_HOLDS_A_SECRET && in_bytes.why.contains(AWS_ACCESS_KEY_ID.as_str()) && in_bytes.why.contains("work 0"), "{in_bytes}");
    let in_key = refused(order(&mut gate, "a key in work's key", &GRIND, &github_shaped(), "plain", 2_100));
    assert!(in_key.word == CONTENT_HOLDS_A_SECRET && in_key.why.contains(GITHUB_TOKEN.as_str()), "{in_key}");
    assert_eq!(queued(&gate), 0, "no work is queued");
    done(order(&mut gate, "clean work", &GRIND, "sack", "plain", 2_200));
}
