//! The sentences of the gate (brief clipboard, section 6) that the core as it stands can carry.

use core_gate::CallAnswer;
use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_grant::Reach;
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_setting::SettingPlace;
use pack_clipboard::forms::{CaptureArgs, ClipSeen, ListArgs, RemoveArgs, Removed};
use pack_clipboard::{body, declaration, keys, verbs};
use proofs_host::{Build, Vault, holds, refused};

pub const TEST: Purpose = Purpose::new("pack_clipboard.tests");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a person's clipboard"]))
}

pub fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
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
    let mut vault = installed();
    // The copying machine's clock runs backwards here: the list's order must not follow it.
    for (text, at) in [("first heron copy", 3_000), ("sandpiper on the jetty", 2_000), ("third heron copy", 1_000)] {
        assert!(matches!(capture(&mut vault, text, at, &[]), CallAnswer::Done { .. }), "{text} is captured");
    }
    vault
}

/// The receipts of the clean-up's own runs in one report: one run leaves several receipts, so the pack's are counted.
pub fn clean_ups(report: &core_gate::tick::TickReport) -> Vec<&core_gate::Receipt> {
    report.receipts.iter().filter(|r| r.verb == verbs::CLEANUP && r.actor.kind == HolderKind::Pack).collect()
}

/// Sentence 3. The cadence passes AFTER the three captures, so the job fires with the three clips in the store: once
/// before the close, and once after the reopen though three cadences passed while the vault was closed (a late
/// firing runs once). The limit of this proof is the core's: the job's view holds no sealed clip (CLIP-N4), so
/// "removed nothing" is said of a job that was given none of the three.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_three_clips_are_there_and_the_clean_up_ran_once_and_removed_nothing() {
    let mut vault = three_captured();
    let before = vault.tick_after(61_000);
    assert_eq!(clean_ups(&before).iter().map(|r| r.end).collect::<Vec<_>>(), [core_gate::ReceiptEnd::Applied], "one run over the three clips, applied, not held: {:?}", before.receipts);
    vault.close();
    vault.reopen();
    let after = vault.tick_after(200_000);
    assert_eq!(clean_ups(&after).iter().map(|r| r.end).collect::<Vec<_>>(), [core_gate::ReceiptEnd::Applied], "three cadences late, it ran once: {:?}", after.receipts);
    assert!(clean_ups(&vault.tick_after(1_000)).is_empty(), "and nothing more of it is owed a second later");
    let deletes = before.receipts.iter().chain(&after.receipts).filter(|r| r.verb == core_pack_api::decls::grant::powers::DELETE).count();
    assert_eq!(deletes, 0, "no delete was called");
    assert!(vault.open_asks().is_empty(), "nothing waits on the Owner");
    let clips = list(&mut vault);
    assert_eq!(texts(&clips), ["third heron copy", "sandpiper on the jetty", "first heron copy"], "newest first by the recording clock of the applying machine");
    assert_eq!(clips.iter().map(|c| c.copied_at_ms).collect::<Vec<_>>(), [1_000, 2_000, 3_000], "the copying machine's time is shown as it said");
}

/// A holder with a Grant of the Owner's over the WHOLE vault: the core's read and the pack's list and find. She
/// stands for the agent of sentences 1 and 6: the set-up lets in no person of the agent kind, and what a holder is
/// given is decided by the Grant's reach and the row's band, which are the same for both.
fn over_the_whole_vault(vault: &mut Vault) -> proofs_host::LetIn {
    let ada = vault.let_in("Ada", None);
    vault.give(Holder::person(ada.person), None, &[core_pack_api::decls::grant::powers::READ, verbs::LIST, verbs::FIND], Reach::Vault);
    ada
}

/// Sentence 1, for the Owner's own clips: the Owner lists the three newest first, and a holder whose Grant reaches
/// the whole vault finds none of them by the core's search or by the pack's find, at the clips' own place.
#[test]
fn three_clips_are_listed_newest_first_and_an_agent_with_a_grant_over_the_whole_vault_finds_none() {
    use core_gate::core_body::part_a::memory::{self as memory_verbs, SearchHit, SearchQuery};
    let mut vault = three_captured();
    let ada = over_the_whole_vault(&mut vault);
    let search = SearchQuery { words: Some("heron".into()), vector: None, tables: vec![core_pack_api::rows::memory::TABLE_RECORD], limit: 0 };
    let find = pack_clipboard::forms::FindArgs { words: "heron".into(), limit: 10 };
    assert_eq!(texts(&list(&mut vault)), ["third heron copy", "sandpiper on the jetty", "first heron copy"], "the Owner lists three, newest first");
    assert_eq!(vault.owner::<_, Vec<SearchHit>>(memory_verbs::SEARCH, &search, home()).len(), 2, "what is looked for is there");
    assert!(vault.done_by::<_, Vec<SearchHit>>(Some(ada.key), memory_verbs::SEARCH, &search, home()).is_empty(), "the core's search finds her none");
    assert!(vault.done_by::<_, Vec<pack_clipboard::forms::ClipFound>>(Some(ada.key), verbs::FIND, &find, home()).is_empty(), "nor does the pack's find");
}

/// Sentence 6, the agent's half, for the Owner's own clips: with a Grant over the whole vault and without the
/// person's own Grant, the agent reads no clip: not by its kind, not by its key, not by the pack's list.
#[test]
fn the_owners_own_agent_with_a_grant_over_the_whole_vault_reads_no_clip() {
    use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SeenRow};
    use core_pack_api::rows::memory::{RecordId, record_key};
    let mut vault = three_captured();
    let ada = over_the_whole_vault(&mut vault);
    let by_kind = KindSelection { kind: pack_clipboard::kinds::CLIP, limit: 0 };
    let a_clip = record_key(RecordId(list(&mut vault)[0].clip));
    let all = ListArgs { before: None, limit: 100 };
    assert_eq!(vault.owner::<_, Vec<SeenRow>>(memory_verbs::READ_BY_KIND, &by_kind, home()).len(), 3, "the Owner reads the three");
    assert!(vault.done_by::<_, Vec<SeenRow>>(Some(ada.key), memory_verbs::READ_BY_KIND, &by_kind, home()).is_empty(), "no clip by its kind");
    assert!(vault.done_by::<_, Option<SeenRow>>(Some(ada.key), memory_verbs::READ_ROW, &a_clip, home()).is_none(), "no clip by its key");
    assert!(vault.done_by::<_, Vec<ClipSeen>>(Some(ada.key), verbs::LIST, &all, home()).is_empty(), "the pack's list gives it none");
}

/// Ruling (e) of the brief: a clip is sealed from everyone else. Mia is a member AT the clips' place: the pack's
/// preset gives her list and find there, and the Owner gives her the core's read there. She reads the plain record
/// that stands beside the clips, and no clip: not by the core's search, its read by kind or by key, nor by the pack's
/// own list and find. The Owner, whose clips they are, reads all three.
#[test]
fn a_clip_is_sealed_from_a_member_who_reads_the_clips_place_through_the_cores_read_and_search_and_the_packs() {
    use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, PutRecordInput, SearchHit, SearchQuery, SeenRow};
    use core_pack_api::rows::memory::{RecordId, Source, TABLE_RECORD, record_key};
    let mut vault = three_captured();
    let plain = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: "a heron seen by everyone here".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: core_pack_api::rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: b"a plain record".to_vec(),
    };
    // The core's put reads its place from the input's frame.
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&plain).expect("plain data"), ..Default::default() };
    let put = vault.owner_frame(memory_verbs::PUT_RECORD, frame, home());
    vault.done_or_confirmed(put, &memory_verbs::PUT_RECORD);
    let mia = vault.let_in("Mia", Some(home()));
    vault.give(Holder::person(mia.person), None, &[core_pack_api::decls::grant::powers::READ], Reach::At(home()));
    let search = SearchQuery { words: Some("heron".into()), vector: None, tables: vec![TABLE_RECORD], limit: 0 };
    let by_kind = KindSelection { kind: pack_clipboard::kinds::CLIP, limit: 0 };
    let a_clip = record_key(RecordId(list(&mut vault)[0].clip));
    let all = ListArgs { before: None, limit: 100 };
    let find = pack_clipboard::forms::FindArgs { words: "heron".into(), limit: 10 };

    // What is looked for is there: the Owner reads the clips by every one of these reads.
    let hits: Vec<SearchHit> = vault.owner(memory_verbs::SEARCH, &search, home());
    assert_eq!(hits.iter().filter(|h| h.row.kind == pack_clipboard::kinds::CLIP).count(), 2, "the Owner's search finds the two heron clips");
    assert_eq!(vault.owner::<_, Vec<SeenRow>>(memory_verbs::READ_BY_KIND, &by_kind, home()).len(), 3);
    assert!(vault.owner::<_, Option<SeenRow>>(memory_verbs::READ_ROW, &a_clip, home()).is_some());

    let hits: Vec<SearchHit> = vault.done_by(Some(mia.key), memory_verbs::SEARCH, &search, home());
    assert_eq!(hits.iter().map(|h| h.row.kind.as_str()).collect::<Vec<_>>(), [core_memory::shapes::KIND_RECORD.as_str()], "her search reads the plain record at the place and no clip");
    assert_eq!(vault.done_by::<_, Vec<SeenRow>>(Some(mia.key), memory_verbs::READ_BY_KIND, &by_kind, home()), Vec::new(), "no clip by its kind");
    assert_eq!(vault.done_by::<_, Option<SeenRow>>(Some(mia.key), memory_verbs::READ_ROW, &a_clip, home()), None, "no clip by its key");
    assert_eq!(vault.done_by::<_, Vec<ClipSeen>>(Some(mia.key), verbs::LIST, &all, home()), Vec::new(), "the pack's list gives her none");
    assert!(vault.done_by::<_, Vec<pack_clipboard::forms::ClipFound>>(Some(mia.key), verbs::FIND, &find, home()).is_empty(), "nor does its find");
    assert_eq!(list(&mut vault).len(), 3, "the three clips stand, for the person whose they are");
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
    assert_eq!((removed.removed, removed.waiting), (vec![sandpiper], Vec::new()), "the one clip of the span, and none waits");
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
    let set = vault.call_signed(&mia.key, setting_verbs::SET, &normal, home());
    assert!(matches!(set, CallAnswer::Done { .. } | CallAnswer::Held { .. }), "her set of a normal key of hers is applied or asked, not refused: {set:?}");
    let empty = SlotValue { key: keys::PRIVATE_MARKS, place: at_mia, value: Value::List(Vec::new()) };
    let refusal = refused(vault.call_as(&mia.key, setting_verbs::SET, &empty, home()));
    assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER, "{}", refusal.why);
    let answer = capture(&mut vault, "hunter-three-password", 1_000, &["com.agilebits.onepassword"]);
    assert_eq!(refused(answer).word, pack_clipboard::words::PRIVATE_COPY, "the marks still hold");
}
