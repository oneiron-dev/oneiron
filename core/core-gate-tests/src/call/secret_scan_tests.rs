//! Need SKILL-N4, the door of Secret's scan on a pack's put: through a rooted vault in a temporary folder, by `open`,
//! `call` and `tick` only, with the two packs of the large-bytes doors (`bytes_tests`). The strings only have the
//! shape of a key: a prefix and a run of one letter.

use super::bytes_tests::{Ask, ask, installed, kept_on_disk, named, scan_key};
use super::hook_reach_tests::{holds, home, hook, installed_with, on};
use crate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use crate::core_body::part_a::setting::SlotValue;
use crate::g1::{at, call, done, refused};
use crate::open::vault_place;
use core_decls::setting::{SetBy, Value};
use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HookAt, HookOutcome, HookPoint, OutcomeKind, Pin, Undo, VerbDecl, VerbPattern, Version, WorkDecl};
use core_rows::store::View;
use std::sync::Arc;
use core_secret::scan::{AWS_ACCESS_KEY_ID, GITHUB_TOKEN, KEY_SCAN_ALLOWS_PATTERN, RECOVERY_PHRASE};
use core_secret::words::CONTENT_HOLDS_A_SECRET;

pub(crate) fn aws_shaped() -> String {
    format!("AKIA{}", "Q".repeat(16))
}

pub(crate) fn github_shaped() -> String {
    format!("ghp_{}", "Q".repeat(36))
}

/// True when a row of Memory's records holds `text` in its stored bytes.
fn a_record_holds(gate: &crate::Gate, text: &str) -> bool {
    gate.store.snapshot().scan(&core_rows::memory::TABLE_RECORD, b"").iter().any(|(_, row)| holds(&row.to_stored(), text.as_bytes()))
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
    assert!(!a_record_holds(&gate, &aws_shaped()), "no record is stored");
    done(ask(&mut gate, "a clean record through Memory's verb", "shelf", "keep_by_core", named("a plain page"), 2_100));
    assert!(a_record_holds(&gate, "a plain page"), "a clean record is kept");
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
    assert!(in_key.word == CONTENT_HOLDS_A_SECRET && in_key.why.contains(GITHUB_TOKEN.as_str()) && in_key.why.contains("the key of work 0"), "{in_key}");
    assert_eq!(queued(&gate), 0, "no work is queued");
    done(order(&mut gate, "clean work", &GRIND, "sack", "plain", 2_200));
}

/// BIP39's public reference phrase of an entropy of zero bits: test data, no wallet.
fn reference_phrase() -> String {
    format!("{}about", "abandon ".repeat(11))
}

/// The reading of c-secret-2, HIGH 11: the scan reads a row's text fields as decoded, never the stored framing
/// around them, so a wallet's recovery phrase that is a record's whole text is found: refused, nothing stored.
#[test]
fn skill_n4_a_recovery_phrase_that_is_a_records_whole_text_is_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let phrase = reference_phrase();
    let whole = refused(ask(&mut gate, "a phrase as a record's text", "shelf", "keep_by_core", named(&phrase), 2_000));
    assert!(whole.word == CONTENT_HOLDS_A_SECRET && whole.why.contains(RECOVERY_PHRASE.as_str()), "{whole}");
    assert!(!whole.why.contains("abandon"), "the refusal names no byte of the content: {whole}");
    assert!(!a_record_holds(&gate, &phrase), "no record is stored");
}

/// The reading of c-secret-2, MED 13: the answer a write verb keeps for a repeat of its call is a stored row too:
/// one that holds a key-shaped string is refused, naming the put; a clean one is kept and answered.
#[test]
fn skill_n4_a_write_verbs_kept_answer_holding_a_key_shaped_string_is_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let kept = refused(ask(&mut gate, "a key in the kept answer", "shelf", "echo", named(&aws_shaped()), 2_000));
    assert!(kept.word == CONTENT_HOLDS_A_SECRET && kept.why.contains(AWS_ACCESS_KEY_ID.as_str()) && kept.why.contains("the answer the act keeps"), "{kept}");
    assert_eq!(done(ask(&mut gate, "a plain answer", "shelf", "echo", named("plain"), 2_100)).0, b"plain".to_vec());
}

/// The reading of c-secret-2, MED 13: what a try of a pack's work leaves for its next try (`NextMove::TryAgainAfter`)
/// is kept on Run's rows: a key-shaped string there refuses the try's act, and no row of Run keeps it.
#[test]
fn skill_n4_what_a_try_leaves_for_its_next_try_is_scanned_too() {
    use crate::tick::pack_work_tests::{GRIND, flour, installed, order};
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(order(&mut gate, "a try that leaves a key", &GRIND, "sack", "leave a key", 2_000));
    gate.tick(at(2_100), crate::tick::TickBudget::default());
    assert!(!flour(&gate).iter().any(|line| line.starts_with("sack try 1")), "the try's act is refused: {:?}", flour(&gate));
    let view = gate.store.snapshot();
    for table in [core_run::TABLE_WORK, core_run::TABLE_TRY] {
        assert!(!view.scan(&table, b"").iter().any(|(_, row)| holds(&row.to_stored(), aws_shaped().as_bytes())), "no row of {table} keeps it");
    }
}

const SCRIBE: Name = Name::new("scribe");
/// The scribe's kind of work, whose entry only the core calls.
const COPY: Name = Name::new("scribe.copy");

/// A pack whose own Grant holds Memory's power of work and the power of its entry. Its hook before
/// `memory.put_record` rewrites a record whose text says "rewrite me" and notes one that says "note me"; its hook
/// after the verb enqueues its own work for one that says "enqueue me". Each puts a key-shaped string there.
fn scribe() -> Declaration {
    let mut d = Declaration::new(SCRIBE, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let form = Name::new("scribe.form");
    d.effects = vec![EffectDecl { name: Name::new("scribe.keep"), guarded: false }];
    let entry = VerbDecl::write(COPY, form.clone(), form, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[Name::new("scribe.keep")]);
    d.grant_asked.powers = [core_decls::grant::powers::WORK, entry.power.clone()].into_iter().collect();
    d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..entry }];
    d.work = vec![WorkDecl::new(COPY)];
    d.hooks = vec![
        hook("scribe.before", HookAt::Before(on(&[VerbPattern::Exact(PUT_RECORD)])), &[OutcomeKind::Continue, OutcomeKind::Rewrite, OutcomeKind::AddNote]),
        hook("scribe.after", HookAt::After(on(&[VerbPattern::Exact(PUT_RECORD)])), &[OutcomeKind::Continue, OutcomeKind::Enqueue]),
    ];
    d
}

struct Scribe;

impl CompiledBody for Scribe {
    fn pin(&self) -> Pin {
        scribe().pin()
    }
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
    fn hook(&self, hook: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        let mut frame: ActInput = postcard::from_bytes(&point.args).map_err(|_| Refusal::new(Name::new("scribe.bad_input"), "no frame"))?;
        let mut record: PutRecordInput = postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(Name::new("scribe.bad_input"), "no record"))?;
        Ok(match (hook.as_str(), record.text.as_str()) {
            ("scribe.before", "rewrite me") => {
                record.text = aws_shaped();
                frame.args = postcard::to_allocvec(&record).expect("a record encodes");
                vec![HookOutcome::Rewrite(postcard::to_allocvec(&frame).expect("a frame encodes"))]
            }
            ("scribe.before", "note me") => vec![HookOutcome::AddNote(format!("seen {}", aws_shaped()))],
            ("scribe.after", "enqueue me") => vec![HookOutcome::Enqueue { verb: COPY, input: aws_shaped().into_bytes() }],
            // A key in the stored form with a byte `A` after it, which the raw read glues to the key.
            ("scribe.after", "enqueue framed") => vec![HookOutcome::Enqueue { verb: COPY, input: framed_key() }],
            _ => vec![HookOutcome::Continue],
        })
    }
}

/// The Owner's call of Memory's own write verb with a record of this text.
fn put(gate: &mut crate::Gate, id: &str, text: &str, ms: u64) -> crate::types::CallAnswer {
    let record = PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: text.into(), fields: Default::default(), source: core_rows::memory::Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: id.as_bytes().to_vec() };
    call(gate, id, PUT_RECORD.as_str(), &record, home(), at(ms))
}

/// The notes the act `id` keeps on its measurement row.
fn notes_of(gate: &crate::Gate, id: &str) -> Vec<String> {
    let measured = super::measurement::read_measurement(&gate.store.snapshot(), &crate::types::CallId::of(&[id.as_bytes()]));
    measured.map(|m| m.hooks.into_iter().map(|note| note.note).collect()).unwrap_or_default()
}

/// The reading of c-secret-2, MED 12: a pack's hook before a CORE write verb that rewrites its input makes the
/// act's put a pack's: it is scanned as rewritten, refused, and nothing is stored. The Owner's own call of the
/// same verb, which no hook rewrote, is the core's own act and is kept as he wrote it.
#[test]
fn skill_n4_a_core_write_verbs_input_a_packs_hook_rewrote_is_scanned_as_rewritten() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, scribe(), Arc::new(Scribe));
    let rewritten = refused(put(&mut gate, "rewritten", "rewrite me", 2_000));
    assert!(rewritten.word == CONTENT_HOLDS_A_SECRET && rewritten.why.contains(AWS_ACCESS_KEY_ID.as_str()) && rewritten.why.contains("the body of row"), "{rewritten}");
    assert!(!a_record_holds(&gate, &aws_shaped()), "no record keeps it");
    done(put(&mut gate, "the Owner's own", &aws_shaped(), 2_100));
}

/// The reading of c-secret-2, MED 13: a hook's note is a pack's free text on a stored row; one that holds a
/// key-shaped string is kept as the pattern's name alone, and the act goes on (a note refuses nothing). Work a
/// hook after the verb enqueues with such bytes is not made, a note says which pattern, and the act stands.
#[test]
fn skill_n4_a_hooks_note_and_a_hooks_work_are_scanned_and_the_act_goes_on() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, scribe(), Arc::new(Scribe));
    done(put(&mut gate, "noted", "note me", 2_000));
    let noted = notes_of(&gate, "noted");
    assert!(noted.iter().any(|note| note.contains(AWS_ACCESS_KEY_ID.as_str())) && !noted.iter().any(|note| note.contains(&aws_shaped())), "{noted:?}");
    done(put(&mut gate, "enqueued", "enqueue me", 2_100));
    assert!(core_run::pack_work_queued(&gate.store.snapshot()).is_empty(), "no work is made");
    let enqueued = notes_of(&gate, "enqueued");
    assert!(enqueued.iter().any(|note| note.contains("not taken") && note.contains(AWS_ACCESS_KEY_ID.as_str())) && !enqueued.iter().any(|note| note.contains(&aws_shaped())), "{enqueued:?}");
}

/// A key-shaped text in the stored form, and after it the number 65, stored as the one byte `A`.
fn framed_key() -> Vec<u8> {
    core_rows::form::encode(&(aws_shaped(), 65u8)).expect("a pair encodes")
}

/// The bytes of work a hook enqueues are read as a stored body is, field by field (c-gate-18d's Gate lines): a key
/// in a text of the stored form, with a printable byte of the next field after it, is found, and no work is made.
#[test]
fn skill_n4_a_key_in_a_hooks_work_written_in_the_stored_form_is_found() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, scribe(), Arc::new(Scribe));
    done(put(&mut gate, "framed", "enqueue framed", 2_100));
    assert!(core_run::pack_work_queued(&gate.store.snapshot()).is_empty(), "no work is made");
    let enqueued = notes_of(&gate, "framed");
    assert!(enqueued.iter().any(|note| note.contains("not taken") && note.contains(AWS_ACCESS_KEY_ID.as_str())), "{enqueued:?}");
}
