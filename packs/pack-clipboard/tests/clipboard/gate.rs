//! The sentences of the gate (brief clipboard, section 6) that the core as it stands can carry.

use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_grant::Reach;
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::rows::scope::Place;
use pack_clipboard::forms::{CaptureArgs, ClipSeen, ListArgs};
use pack_clipboard::{body, declaration, verbs};
use proofs_host::{Build, Vault};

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
        occurred: None,
    };
    // The core's put reads its place from the input's frame.
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&plain).expect("plain data"), ..Default::default() };
    let put = vault.owner_frame(memory_verbs::PUT_RECORD, frame, home());
    vault.done_or_confirmed(put, &memory_verbs::PUT_RECORD);
    let mia = vault.let_in("Mia", Some(home()));
    vault.give(Holder::person(mia.person), None, &[core_pack_api::decls::grant::powers::READ], Reach::At(home()));
    let search = SearchQuery {
        words: Some("heron".into()),
        vector: None,
        tables: vec![TABLE_RECORD],
        limit: 0,
        inside: Vec::new(),
    };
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

// Loss guarded: a concealed password copy is captured and kept as a clip.
#[test]
fn a_capture_with_a_private_mark_writes_no_clip() {
    let mut vault = installed();
    let refusal = proofs_host::refused(capture(&mut vault, "a stand-in secret copy", 1_000, &["org.nspasteboard.ConcealedType"]));
    assert_eq!(refusal.word, pack_clipboard::words::PRIVATE_COPY);
    assert!(holding(&mut vault, b"a stand-in secret copy").is_empty(), "no row holds the private copy");
    assert!(list(&mut vault).is_empty());
    assert!(matches!(capture(&mut vault, "an ordinary copy", 1_000, &[]), CallAnswer::Done { .. }), "an unmarked copy is captured");
    assert_eq!(texts(&list(&mut vault)), ["an ordinary copy"]);
}
