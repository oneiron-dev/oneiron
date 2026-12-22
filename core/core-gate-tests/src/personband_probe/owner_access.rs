//! The third run of the row only its named holders read (Sun 6 Dec 2026), through the real Gate: the second reading's
//! lines (a raw put or an archive mark over a held row, a receipt line of the commit that deleted one) and the Owner's
//! access record (the owner's ruling PERSONBAND-OWNER-READ, its second half: "you can open and read but access gets
//! logged", "they can see the access log if they want to").
//!
//! Since the row `owner-reads-write-no-access-record` the Gate writes no such record, on no read and on no write: a
//! test that held one record an act holds none, under the name it had, and the Owner is given and writes the same
//! rows. What holds of the log itself (who reads it, that no body writes it) is held on a record that stood before
//! ([`a_record_stood`]), as a standing vault keeps its own.

use super::*;
use crate::core_body::part_a::memory::{PutRecordInput, SeenRow, StateClaimInput};
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_rows::memory::{
    ApprovalState, BeliefState, ClaimBody, EntityBody, OwnerAccess, OwnerAct, RecordBody,
};
use core_rows::scope::{Moment, Window};
use core_rows::store::RowKey;

fn a_page() -> RowKey {
    core_memory::shapes::entity_key(page("a-diary"))
}

/// Every access record the store holds, read through the Store's own view.
fn records(gate: &Gate) -> Vec<OwnerAccess> {
    core_memory::owner_access_of(&gate.store.snapshot(), None)
}

/// The records the act of `receipt` left.
fn left_by(gate: &Gate, receipt: &crate::types::Receipt) -> Vec<OwnerAccess> {
    records(gate).into_iter().filter(|record| record.call == receipt.call.0).collect()
}

fn the_record(act: OwnerAct, ms: u64, receipt: &crate::types::Receipt) -> Vec<OwnerAccess> {
    vec![OwnerAccess { row: a_page(), act, at: Moment(ms), call: receipt.call.0 }]
}

/// The row an answer of `memory.read_row` gives.
fn row_given(output: &[u8]) -> SeenRow {
    let given: Option<SeenRow> = postcard::from_bytes(output).expect("an answer of read_row");
    given.expect("the row is given")
}

/// `seen` is the row at `key` as A wrote it: of its `kind`, at home, in A's name, holding `body`.
fn assert_as_a_wrote<T>(seen: &SeenRow, a: &Member, key: &RowKey, kind: Name, body: T)
where
    T: std::fmt::Debug + PartialEq + serde::de::DeserializeOwned,
{
    assert_eq!(seen.key, *key, "the row of this key is given");
    assert_eq!(seen.row.kind, kind, "a row of its kind is given");
    assert_eq!(seen.row.place, home(), "the row is given at its place");
    assert_eq!(seen.row.stamp.who, a.person, "A wrote it");
    let given = seen.row.read::<T>();
    assert_eq!(given, Some(body), "the row is given as A wrote it");
}

/// What the row of A's diary page holds (the page's words are its document's).
fn as_put_by_a() -> EntityBody {
    let mut body = EntityBody::new(PAGE, "a page");
    body.level = core_rows::scope::level::PRIVATE;
    body
}

/// A as the writer a claim or a record of A's names.
fn a_as_writer(a: &Member) -> Writer {
    Writer {
        id: a.person,
        class: WriterClass::Human,
    }
}

/// What the claim holds that A states with `said` at `ms`: A's own word, believed from then on.
fn as_stated_by(a: &Member, said: StateClaimInput, ms: u64) -> ClaimBody {
    ClaimBody {
        subject: said.subject,
        predicate: said.predicate,
        value: said.value,
        holds: said.holds,
        believed: Window {
            from: Some(Moment(ms)),
            until: None,
        },
        writer: a_as_writer(a),
        source: said.source,
        level: said.level,
        belief: BeliefState::Believed,
        approval: ApprovalState::Approved,
        supersedes: None,
        replaced_by: None,
    }
}

/// What the record holds that A puts with `put`.
fn as_recorded_by(a: &Member, put: PutRecordInput) -> RecordBody {
    RecordBody {
        text: put.text,
        fields: put.fields,
        writer: a_as_writer(a),
        source: put.source,
        level: put.level,
    }
}

/// The Owner's call of a pack's verb at home.
fn as_owner<T: Serialize>(gate: &mut Gate, name: &str, verb: &Name, form: &T, ms: u64) -> CallAnswer {
    let frame = ActInput { args: postcard::to_allocvec(form).expect("a test form encodes"), ..ActInput::default() };
    call_framed(gate, name, verb, frame, home(), at(ms))
}

/// The Owner's call of a core write whose frame names its place.
fn as_owner_at<T: Serialize>(gate: &mut Gate, name: &str, verb: &Name, form: &T, ms: u64) -> CallAnswer {
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(form).expect("a test form encodes"), ..ActInput::default() };
    call_framed(gate, name, verb, frame, home(), at(ms))
}

/// Reading 0.1 (the second reading's HIGH): a pack body's raw put over A's held page, and its raw archive mark on
/// it, from B's act at the shared place, are refused with the word and the line of a raw draft where no page stands,
/// and A's page reads as A wrote it.
#[test]
fn bs_raw_put_or_archive_mark_over_as_held_page_is_refused_as_a_raw_draft_where_no_page_stands() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let refusal = |answer: CallAnswer| match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("B's raw step landed: {other:?}"),
    };
    let absent = refusal(as_member(&mut gate, &b, "B's raw page where none stands", &CHANGE, &("a-diary".to_string(), Move::RawPage), 5_000));
    let over = refusal(as_member(&mut gate, &b, "B's raw put over A's page", &CHANGE, &("a-diary".to_string(), Move::RawOver), 5_100));
    assert_eq!(over, absent, "the put over A's held page is told what a raw draft where no page stands is told");
    let mark = refusal(as_member(&mut gate, &b, "B's raw archive mark on A's page", &CHANGE, &("a-diary".to_string(), Move::RawArchive), 5_200));
    assert_eq!(mark.word, crate::words::NOT_YOUR_TABLE, "the raw archive mark is refused by word");
    let mark_where_none = as_member(&mut gate, &b, "B's raw archive mark where no page stands", &CHANGE, &("never-written".to_string(), Move::RawArchive), 5_300);
    assert_eq!(refusal_word(&mark_where_none), Some(mark.word.clone()), "a raw archive mark where no page stands is told the same word: {mark_where_none:?}");
    assert_eq!(a_reads(&mut gate, &a), as_a_wrote_it(), "A's page reads as A wrote it");
}

/// Reading 0.3 (the second reading's MED 4, and the second machine's HIGH of 06:25): a receipt line of the commit
/// that DELETED A's held page (its holders row went with it), and a line of A's earlier put of it, read while the
/// page does not stand (as a second machine reads a line that came before its row), are handed to A, whose acts
/// they are, and to no other member: a line is judged by its own kind, not by a list standing here.
#[test]
fn b_is_handed_no_receipt_line_of_as_held_page_once_it_does_not_stand() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = two_members(&dir);
    let (_, put) = done(as_member(&mut gate, &a, "A writes its page", &PUT, &"a-diary".to_string(), 2_000));
    let (_, deleted) = done(as_member(&mut gate, &a, "A deletes its page", &CHANGE, &("a-diary".to_string(), Move::DeleteOwnKind), 5_000));
    assert!(gate.store.snapshot().get(&core_memory::holders_key(&a_page())).is_none(), "the page's holders row went with it");
    let read = gate.read_state(at(6_000));
    let holder = |m: &Member| core_decls::grant::Holder { kind: core_decls::grant::HolderKind::Person, id: m.person };
    let seen = |m: &Member, receipt: &crate::types::Receipt| crate::commit::receipt_as_seen(&read.snapshot, &receipt.id, &crate::judge::reader_at(&read, &holder(m), &home()).expect("a member reads at home")).expect("the receipt's head").changed;
    let memorys = |keys: Vec<RowKey>| keys.into_iter().filter(|key| key.table.is_under(&core_rows::memory::MEMORY)).collect::<Vec<_>>();
    for (receipt, what) in [(&deleted, "the delete"), (&put, "the put")] {
        assert!(memorys(seen(&a, receipt)).contains(&a_page()), "A is handed the line of its page in {what}");
        assert_eq!(memorys(seen(&b, receipt)), Vec::new(), "B is handed no key of a row of A's held page in {what}");
    }
}

/// PERSONBAND-OWNER-READ: the Owner reads A's held page by every read path of the probe that gives it (a pack body's
/// doors, `memory.read_document`, `read_by_kind`, `read_row`) and is given it; no act leaves a record (each left
/// exactly one before), and neither does a search, whether or not it gives the page.
#[test]
fn the_owner_reads_as_held_page_on_each_path_and_one_record_names_row_act_and_time() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, _b) = a_wrote_a_page(&dir);
    assert_eq!(records(&gate), Vec::new(), "no record before the Owner's first read");
    let (output, receipt) = done(as_owner(&mut gate, "the Owner peeks", &PEEK, &"a-diary".to_string(), 5_000));
    let peek: Peek = postcard::from_bytes(&output).expect("a peek");
    assert_eq!(peek, as_a_wrote_it(), "a pack body in the Owner's act is given A's page by every door");
    assert_eq!(left_by(&gate, &receipt), Vec::new(), "the body's read leaves no record");
    let (output, receipt) = done(call(&mut gate, "the Owner reads the document", "memory.read_document", &page("a-diary"), home(), at(5_100)));
    assert_eq!(postcard::from_bytes::<Option<String>>(&output).expect("a text"), Some(WORDS.into()));
    assert_eq!(left_by(&gate, &receipt), Vec::new(), "nor does the document's");
    let kind = crate::core_body::part_a::memory::KindSelection { kind: PAGE, limit: 0 };
    let (output, receipt) = done(call(&mut gate, "the Owner lists pages", "memory.read_by_kind", &kind, home(), at(5_200)));
    assert!(output.len() > 40, "the Owner's list holds A's page");
    let listed: Vec<SeenRow> = postcard::from_bytes(&output).expect("a list of rows");
    assert_eq!(listed.len(), 1, "the list is A's page and no other row");
    assert_as_a_wrote(&listed[0], &a, &a_page(), PAGE, as_put_by_a());
    assert_eq!(left_by(&gate, &receipt), Vec::new(), "nor does the list");
    let (output, receipt) = done(call(&mut gate, "the Owner reads the row", "memory.read_row", &a_page(), home(), at(5_300)));
    assert!(output.len() > 40, "the Owner is given A's page");
    assert_as_a_wrote(&row_given(&output), &a, &a_page(), PAGE, as_put_by_a());
    assert_eq!(left_by(&gate, &receipt), Vec::new(), "nor does the row's");
    let query = crate::core_body::part_a::memory::SearchQuery { words: Some("harbour".into()), vector: None, tables: vec![core_rows::memory::TABLE_ENTITY], limit: 0 };
    let (output, receipt) = done(call(&mut gate, "the Owner searches", "memory.search", &query, home(), at(5_400)));
    let hits: Vec<crate::core_body::part_a::memory::SearchHit> = postcard::from_bytes(&output).expect("hits");
    let found = hits.iter().any(|hit| hit.key == a_page());
    assert_eq!(left_by(&gate, &receipt).len(), 0, "nor does a search (page given: {found})");
    assert_eq!(records(&gate).len(), 0, "the log is as empty as before the first read");
}

/// The Owner's edit and archive of A's held page land, and neither leaves a record. Of an edit and an archive
/// recorded before, each by its word: A reads the log and sees them, and so does A's own act's body (a body in the
/// holder's act); B reads the log and is given nothing.
#[test]
fn the_owners_edit_and_archive_are_recorded_and_as_log_shows_them_and_bs_shows_nothing() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page("a-diary"), offset: 0, remove: 0, insert: "Seen. ".into(), source: Source::UserStated, written_from: Vec::new() };
    let (_, edited) = done(as_owner_at(&mut gate, "the Owner edits A's page", &Name::new("memory.edit_document"), &edit, 5_000));
    assert_eq!(a_reads(&mut gate, &a).read_at, Some(format!("Seen. {WORDS}")), "the Owner's edit lands");
    assert_eq!(left_by(&gate, &edited), Vec::new(), "the edit leaves no record");
    let (_, archived) = done(as_owner_at(&mut gate, "the Owner archives A's page", &Name::new("memory.archive"), &a_page(), 5_100));
    assert_eq!(left_by(&gate, &archived), Vec::new(), "the archive leaves no record");
    assert_eq!(records(&gate), Vec::new(), "no act so far left one");
    let edit_before = a_record_stood(&mut gate, "an edit before", a_page(), OwnerAct::Edit, 5_200);
    let its_record = the_record(OwnerAct::Edit, 5_200, &edit_before);
    assert_eq!(left_by(&gate, &edit_before), its_record, "an edit recorded before stands");
    let (name, act) = ("an archive before", OwnerAct::Archive);
    let archive_before = a_record_stood(&mut gate, name, a_page(), act, 5_300);
    let its_record = the_record(act, 5_300, &archive_before);
    assert_eq!(left_by(&gate, &archive_before), its_record, "and an archive recorded before");
    let all = records(&gate);
    assert_eq!(all.len(), 2);
    let log = |answer: CallAnswer| postcard::from_bytes::<Vec<OwnerAccess>>(&done(answer).0).expect("records");
    let mut by_a = log(as_member(&mut gate, &a, "A reads the log", &Name::new("memory.owner_access"), &None::<RowKey>, 6_000));
    by_a.sort_by_key(|record| record.at);
    let mut sorted = all.clone();
    sorted.sort_by_key(|record| record.at);
    assert_eq!(by_a, sorted, "A reads every record of its page");
    let mut of_the_page = log(as_member(&mut gate, &a, "A reads its page's log", &Name::new("memory.owner_access"), &Some(a_page()), 6_010));
    of_the_page.sort_by_key(|record| record.at);
    assert_eq!(of_the_page, sorted, "A reads its page's records");
    let mut by_as_body = log(as_member(&mut gate, &a, "A's body reads the log", &CHANGE, &("a-diary".to_string(), Move::ReadLog(false)), 6_020));
    by_as_body.sort_by_key(|record| record.at);
    assert_eq!(by_as_body, sorted, "a body in A's act reads them too");
    assert_eq!(log(as_member(&mut gate, &b, "B reads the log", &Name::new("memory.owner_access"), &None::<RowKey>, 6_100)), Vec::new(), "B is given no record");
    assert_eq!(log(as_member(&mut gate, &b, "B reads A's page's log", &Name::new("memory.owner_access"), &Some(a_page()), 6_110)), Vec::new(), "B is given no record of A's page");
    assert_eq!(log(as_member(&mut gate, &b, "B's body reads A's page's log", &CHANGE, &("a-diary".to_string(), Move::ReadLog(true)), 6_120)), Vec::new(), "nor is a body in B's act");
    // The receipt of an edit recorded before names its access record's key, which holds the row's key: B is handed no
    // such line, A is. The receipt of the Owner's edit here names no record.
    let read = gate.read_state(at(7_000));
    let holder = |m: &Member| core_decls::grant::Holder { kind: core_decls::grant::HolderKind::Person, id: m.person };
    let seen = |m: &Member, receipt: &crate::types::Receipt| {
        let reader = crate::judge::reader_at(&read, &holder(m), &home());
        let reader = reader.expect("a member reads at home");
        let shown = crate::commit::receipt_as_seen(&read.snapshot, &receipt.id, &reader);
        shown.expect("the receipt's head").changed
    };
    let records_named = |keys: Vec<RowKey>| keys.into_iter().filter(|key| key.table == core_rows::memory::TABLE_OWNER_ACCESS).count();
    let (of_a, of_b) = (seen(&a, &edit_before), seen(&b, &edit_before));
    assert_eq!(records_named(of_a), 1, "A is handed the line of the record of its page");
    assert_eq!(records_named(of_b), 0, "B is handed no line of a record of A's page");
    assert_eq!(records_named(seen(&a, &edited)), 0, "the Owner's edit here names no record");
}

/// No body writes, rewrites or deletes an access record, not even a body in the Owner's own act: each is refused by
/// word, and the log stands as the Gate wrote it before (the Owner's read here leaves no record).
#[test]
fn a_body_in_the_owners_act_cannot_write_rewrite_or_delete_an_access_record() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, _b) = a_wrote_a_page(&dir);
    let (output, read) = done(call(
        &mut gate,
        "the Owner reads the document",
        "memory.read_document",
        &page("a-diary"),
        home(),
        at(5_000),
    ));
    let words: Option<String> = postcard::from_bytes(&output).expect("a text");
    assert_eq!(words.as_deref(), Some(WORDS), "the Owner reads A's words");
    assert_eq!(left_by(&gate, &read), Vec::new(), "the Owner's read leaves no record");
    // From here on `read` is a read recorded before: the steps below forge beside its record, rewrite and delete it.
    let read = a_record_stood(&mut gate, "a read before", a_page(), OwnerAct::Read, 5_050);
    let before = records(&gate);
    assert_eq!(before.len(), 1);
    let forged = Id::of(Purpose::new("test.gate.personband"), &[b"a call that never was"]);
    for (step, ms) in [(Move::ForgeRecord(forged), 5_100), (Move::ForgeRecord(read.call.0), 5_200), (Move::DeleteRecord(read.call.0), 5_300)] {
        let answer = as_owner(&mut gate, &format!("the Owner's body {step:?}"), &CHANGE, &("a-diary".to_string(), step), ms);
        assert_eq!(refusal_word(&answer), Some(crate::words::NOT_YOUR_TABLE), "{step:?}: {answer:?}");
    }
    // Nor a core verb of the Owner's: Memory's delete, own delete, archive and erase of a record's key.
    let record = core_memory::owner_access_key(&a_page(), read.call.0, OwnerAct::Read);
    for (verb, ms) in [("memory.delete", 5_400), ("memory.delete_own", 5_500), ("memory.archive", 5_600)] {
        let answer = as_owner_at(&mut gate, &format!("the Owner's {verb} of a record"), &Name::new(verb), &record, ms);
        assert!(matches!(answer, CallAnswer::Refused { .. }), "{verb} of an access record: {answer:?}");
    }
    // An erase waits for the Owner's own confirm; confirmed, it takes no record either.
    if let CallAnswer::Held { receipt, .. } = as_owner_at(&mut gate, "the Owner erases a record", &Name::new("memory.erase"), &record, 5_700) {
        let (row, _) = crate::call::read_held(&gate.store.snapshot(), &crate::judge::held_of(receipt.call)).expect("the held erase is a row");
        let go = crate::core_body::part_b::checkin::AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
        let _ = call(&mut gate, "the Owner confirms the erase of a record", "checkin.answer", &go, vault_place(), at(5_800));
        gate.tick(at(90_000_000), crate::tick::TickBudget::default());
    }
    assert_eq!(records(&gate), before, "the log stands as the Gate wrote it");
}

/// The Owner's OWN held page (he wrote it, he holds it) is no access of another member's row: no record.
#[test]
fn the_owner_reads_his_own_held_page_and_no_record_stands() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, _b) = two_members(&dir);
    done(as_owner(&mut gate, "the Owner writes his page", &PUT, &"o-diary".to_string(), 2_000));
    let text: Option<String> = output(call(&mut gate, "the Owner reads his page", "memory.read_document", &page("o-diary"), home(), at(3_000)));
    assert_eq!(text.as_deref(), Some(WORDS), "the Owner reads his own page");
    assert_eq!(records(&gate), Vec::new(), "no record of the Owner's own row");
}

/// The Owner's call of a core write ACTING FOR `for_whom` (a member): the act runs under both, the Owner first.
fn owner_acting_for<T: Serialize>(gate: &mut Gate, name: &str, verb: &str, form: &T, for_whom: &Member, ms: u64) -> CallAnswer {
    let call = crate::types::CallId::of(&[name.as_bytes()]);
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(form).expect("a test form encodes"), ..ActInput::default() };
    let presented = gate.present_signing_key(call, at(ms)).expect("this machine keeps the key that signs for the Owner");
    let for_whom = Some(core_decls::grant::Holder { kind: core_decls::grant::HolderKind::Person, id: for_whom.person });
    let verb = Name::parse(verb).expect("a verb name");
    gate.call(crate::types::CallReq { call, verb, input: frame.encode(), presented, for_whom, place: home() }, at(ms))
}

/// Reading 0.2 (the second reading's MED 1): a core verb's write is judged by every PERSON on the act's way, not by
/// its first reader alone. The Owner, whose sight is the widest there is, acting for B, cannot edit, archive or
/// delete A's held page, which B is not shown: each is refused, and A's page reads as A wrote it.
#[test]
fn the_owner_acting_for_b_cannot_edit_archive_or_delete_a_page_b_is_not_shown() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page("a-diary"), offset: 0, remove: 0, insert: "For B. ".into(), source: Source::UserStated, written_from: Vec::new() };
    let tries = [
        owner_acting_for(&mut gate, "the Owner for B edits A's page", "memory.edit_document", &edit, &b, 5_000),
        owner_acting_for(&mut gate, "the Owner for B archives A's page", "memory.archive", &a_page(), &b, 5_100),
        owner_acting_for(&mut gate, "the Owner for B deletes A's page", "memory.delete_own", &a_page(), &b, 5_200),
    ];
    for answer in tries {
        assert!(matches!(answer, CallAnswer::Refused { .. }), "the Owner acting for B wrote A's page: {answer:?}");
    }
    assert_eq!(a_reads(&mut gate, &a), as_a_wrote_it(), "A's page reads as A wrote it");
    assert_eq!(records(&gate), Vec::new(), "nothing was given or written, so nothing is recorded");
}

/// Reading 0.4 (the second reading's LOW): the claim move reads the person's word through `ClaimsShownToCaller`,
/// which leaves out every claim the caller is not shown. A claim X both members see, superseded by A with a claim Y
/// at the sealed band (B is not shown Y): B's supersede of X is REFUSED by X's own state (it reads `Replaced`, and
/// Memory's belief register has no move from there), so the chain does NOT fork: X keeps one successor. B learns
/// only what X's own state, which B is shown, already says; B is given nothing of Y.
#[test]
fn bs_supersede_of_a_claim_a_superseded_out_of_bs_sight_is_refused_and_the_chain_does_not_fork() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = two_members(&dir);
    let input = crate::core_body::part_a::memory::PutEntityInput { kind: core_memory::contact::KIND_CONTACT, origin: b"a shared subject".to_vec(), label: "the harbour".into(), fields: Default::default(), level: 0, written_from: Vec::new() };
    let subject: RowKey = output(as_member_at(&mut gate, &b, "B writes a shared subject", &Name::new("memory.put_entity"), &input, 2_000));
    let entity = EntityId(Id::from_stored(&subject.key).expect("an entity's id"));
    let claim = |origin: &[u8], level: u8| crate::core_body::part_a::memory::StateClaimInput { level, origin: origin.to_vec(), ..claim_about(entity) };
    let x: RowKey = output(as_member_at(&mut gate, &b, "B states X", &Name::new("memory.state_claim"), &claim(b"x", 0), 2_100));
    let (_, x_id) = core_rows::memory::claim_of_key(&x).expect("a claim's key");
    let to_y = crate::core_body::part_a::memory::SupersedeClaimInput { old: x_id, claim: claim(b"y", core_rows::scope::level::SEALED) };
    let y: RowKey = output(as_member_at(&mut gate, &a, "A supersedes X with a sealed Y", &Name::new("memory.supersede_claim"), &to_y, 2_200));
    let to_z = crate::core_body::part_a::memory::SupersedeClaimInput { old: x_id, claim: claim(b"z", 0) };
    let z = as_member_at(&mut gate, &b, "B supersedes X with Z", &Name::new("memory.supersede_claim"), &to_z, 2_300);
    assert_eq!(refusal_word(&z), Some(Name::new("register.no_such_move")), "B's supersede of the replaced X is refused by X's state: {z:?}");
    assert!(gate.store.snapshot().get(&y).is_some(), "Y stands: X keeps its one successor");
}

/// Piece G (the first run's NEED-NOW 3): a write's kept answer is given again at a repeat of its call. One made over
/// A's held page (the Owner's edit of it) is NOT served again: the repeat is told its answer is not at hand (no
/// output), so no giving passes without today's judge. Before the run the repeat was handed the kept answer. The page
/// is edited once, and neither the edit nor its repeat leaves a record.
#[test]
fn a_kept_answer_made_over_a_held_page_is_not_served_again() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, _b) = a_wrote_a_page(&dir);
    let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page("a-diary"), offset: 0, remove: 0, insert: "Seen. ".into(), source: Source::UserStated, written_from: Vec::new() };
    let (first, _) = done(as_owner_at(&mut gate, "the Owner edits A's page once", &Name::new("memory.edit_document"), &edit, 5_000));
    assert!(!first.is_empty(), "the edit answers the page's key");
    let (again, _) = done(as_owner_at(&mut gate, "the Owner edits A's page once", &Name::new("memory.edit_document"), &edit, 5_100));
    assert_eq!(again, Vec::<u8>::new(), "the repeat is handed no kept answer made over A's held page");
    let text = a_reads(&mut gate, &a).read_at;
    assert_eq!(text, Some(format!("Seen. {WORDS}")), "one edit, not two");
    assert_eq!(records(&gate).len(), 0, "and no record of it");
}

/// A row that carries a held row's words was an access to that row: the Owner given A's claim about A's held page, or
/// a record A wrote from it, left a record that names A's page, and so did his export of the vault
/// (`replica.export`, which gives every row outside any view). He is given both rows and his export is done, and no
/// act of these leaves a record.
#[test]
fn the_owner_given_a_claim_about_or_a_row_from_as_held_page_or_an_export_leaves_a_record_of_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, _b) = a_wrote_a_page(&dir);
    let claim: RowKey = output(as_member_at(&mut gate, &a, "A states a claim about its page", &Name::new("memory.state_claim"), &claim_about(page("a-diary")), 5_000));
    let from = crate::core_body::part_a::memory::PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "a summary".into(), fields: Default::default(), source: Source::Inferred, level: 0, written_from: vec![a_page()], origin: b"from the page".to_vec() };
    let record: RowKey = output(as_member_at(&mut gate, &a, "A writes a record from its page", &Name::new("memory.put_record"), &from, 5_100));
    assert_eq!(records(&gate), Vec::new(), "A's own acts leave no record");
    let mut given = Vec::new();
    for (row, ms) in [(&claim, 6_000), (&record, 6_100)] {
        let (output, receipt) = done(call(&mut gate, &format!("the Owner reads {row:?}"), "memory.read_row", &row, home(), at(ms)));
        assert!(output.len() > 40, "the Owner is given the row");
        assert_eq!(left_by(&gate, &receipt), Vec::new(), "the row's read leaves no record");
        given.push(row_given(&output));
    }
    let stated = as_stated_by(&a, claim_about(page("a-diary")), 5_000);
    assert_as_a_wrote(&given[0], &a, &claim, KIND_CLAIM, stated);
    let recorded = as_recorded_by(&a, from);
    assert_as_a_wrote(&given[1], &a, &record, KIND_RECORD, recorded);
    let (_, receipt) = done(call(&mut gate, "the Owner exports the vault", "replica.export", &(), vault_place(), at(7_000)));
    assert_eq!(left_by(&gate, &receipt), Vec::new(), "the export leaves no record");
    assert_eq!(records(&gate), Vec::new(), "and the log is empty after all of them");
}
