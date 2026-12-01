//! The sentences of the gate (brief clipboard, section 6) that the core as it stands can carry.

use core_gate::CallAnswer;
use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_grant::Reach;
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_setting::SettingPlace;
use pack_clipboard::forms::{CaptureArgs, Captured, Cleaned, ClipSeen, ListArgs, RemoveArgs, Removed};
use pack_clipboard::{body, declaration, keys, verbs};
use proofs_host::{Build, Vault, decode, holds, refused};

pub const TEST: Purpose = Purpose::new("pack_clipboard.tests");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a person's clipboard"]))
}

pub fn installed() -> Vault {
    installed_with_report().0
}

pub fn installed_with_report() -> (Vault, core_gate::tick::TickReport) {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let report = vault.install(&declaration());
    (vault, report)
}

/// The tables holding `value` after a close; the vault is open again after it.
pub fn holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let tables = vault.tables_holding(value);
    vault.reopen();
    tables
}

/// The tables under `memory.index` whose rows name the clip's id in their key or body, after a close; reopened.
pub fn index_rows_naming(vault: &mut Vault, clip: Id) -> Vec<String> {
    let id = clip.to_stored();
    let tables = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| key.table.as_str().starts_with("memory.index") && (holds(&key.key, &id) || holds(&row.body, &id)))
        .map(|(key, _)| key.table.as_str().to_owned())
        .collect();
    vault.reopen();
    tables
}

pub fn capture(vault: &mut Vault, text: &str, copied_at_ms: u64, marks: &[&str]) -> CallAnswer {
    let args = CaptureArgs { text: text.to_owned(), copied_at_ms, marks: marks.iter().map(|m| (*m).to_owned()).collect() };
    vault.owner_answer(verbs::CAPTURE, &args, home())
}

pub fn list(vault: &mut Vault) -> Vec<ClipSeen> {
    vault.owner(verbs::LIST, &ListArgs { before: None, limit: 100 }, home())
}

pub fn texts(clips: &[ClipSeen]) -> Vec<&str> {
    clips.iter().map(|c| c.text.as_str()).collect()
}

pub fn three_captured() -> Vault {
    three_captured_with_report().0
}

pub fn three_captured_with_report() -> (Vault, core_gate::tick::TickReport) {
    let (mut vault, report) = installed_with_report();
    // The copying machine's clock runs backwards here: the list's order must not follow it.
    for (text, at) in [("first heron copy", 3_000), ("sandpiper on the jetty", 2_000), ("third heron copy", 1_000)] {
        assert!(matches!(capture(&mut vault, text, at, &[]), CallAnswer::Done { .. }), "{text} is captured");
    }
    (vault, report)
}

/// Sentence 3.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_three_clips_are_there_and_the_clean_up_ran_once_and_removed_nothing() {
    let (mut vault, installed) = three_captured_with_report();
    vault.close();
    vault.reopen();
    let receipts = vault.ticks(2);
    // One run leaves several receipts: count the pack's own (guide part 9, mistake 12).
    let cleanups: Vec<_> = installed.receipts.iter().chain(&receipts).filter(|r| r.verb == verbs::CLEANUP && r.actor.kind == HolderKind::Pack).collect();
    assert_eq!(cleanups.len(), 1, "the clean-up ran once, at the first tick after the install: {receipts:?}");
    assert_eq!(cleanups[0].end, core_gate::ReceiptEnd::Applied, "it ran, it was not held: {:?}", cleanups[0]);
    assert!(vault.open_asks().is_empty(), "nothing waits on the Owner");
    let clips = list(&mut vault);
    assert_eq!(texts(&clips), ["third heron copy", "sandpiper on the jetty", "first heron copy"], "newest first by the core's order");
    assert_eq!(clips.iter().map(|c| c.copied_at_ms).collect::<Vec<_>>(), [1_000, 2_000, 3_000], "the copying machine's time is shown as it said");
}

/// Sentence 7.
#[test]
fn clipboard_remove_of_a_span_of_time_removes_those_clips_and_their_entries_in_the_words_index() {
    let mut vault = three_captured();
    let sandpiper = list(&mut vault).into_iter().find(|c| c.text.starts_with("sandpiper")).expect("captured").clip;
    let before = index_rows_naming(&mut vault, sandpiper);
    assert!(before.iter().any(|t| t == "memory.index.words.posting"), "the clip has postings in the words index before the remove: {before:?}");
    assert!(!holding(&mut vault, b"sandpiper").is_empty(), "its words sit in the store before the remove");
    let removed: Removed = vault.owner(verbs::REMOVE, &RemoveArgs::Span { from_ms: 1_500, before_ms: 3_000 }, home());
    assert_eq!(removed.removed.len(), 1);
    assert_eq!(texts(&list(&mut vault)), ["third heron copy", "first heron copy"]);
    let held = holding(&mut vault, b"sandpiper");
    assert!(held.is_empty(), "tables that still hold the removed clip's words: {held:?}");
    let left = index_rows_naming(&mut vault, sandpiper);
    assert!(left.is_empty(), "index rows left of the removed clip: {left:?}");
}

/// Sentence 8.
#[test]
fn a_capture_with_a_private_mark_writes_no_clip_and_a_member_who_is_not_the_owner_cannot_empty_clipboard_private_marks() {
    let mut vault = installed();
    let answer = capture(&mut vault, "hunter-two-password", 1_000, &["org.nspasteboard.ConcealedType"]);
    assert_eq!(refused(answer).word, pack_clipboard::words::PRIVATE_COPY);
    assert!(holding(&mut vault, b"hunter-two-password").is_empty(), "no row holds the private copy");
    assert!(list(&mut vault).is_empty());
    // Mia is a member who holds `setting.set` here, given by the Owner's own call: she changes a normal key of
    // hers, so a refusal of the risky one is the mark's and not a power she never had.
    let mia = vault.let_in("Mia", Some(home()));
    vault.give(Holder::person(mia.person), None, &[setting_verbs::SET], Reach::At(home()));
    let at_mia = SettingPlace::Person(mia.person.0);
    let normal = SlotValue { key: keys::CAPTURE, place: at_mia.clone(), value: Value::Bool(true) };
    let set = vault.call_as(&mia.key, setting_verbs::SET, &normal, home());
    assert!(matches!(set, CallAnswer::Done { .. } | CallAnswer::Held { .. }), "her set of a normal key of hers is applied or asked, not refused: {set:?}");
    let empty = SlotValue { key: keys::PRIVATE_MARKS, place: at_mia, value: Value::List(Vec::new()) };
    let refusal = refused(vault.call_as(&mia.key, setting_verbs::SET, &empty, home()));
    assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER, "{}", refusal.why);
    let answer = capture(&mut vault, "hunter-three-password", 1_000, &["com.agilebits.onepassword"]);
    assert_eq!(refused(answer).word, pack_clipboard::words::PRIVATE_COPY, "the marks still hold");
    let _ = (decode::<Cleaned>, std::marker::PhantomData::<Captured>);
}
