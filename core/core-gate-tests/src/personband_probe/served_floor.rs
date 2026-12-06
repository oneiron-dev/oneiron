//! The served floor, run 2 (decisions D3, D4, D5, D9's first step), through the real Gate on a rooted vault: members
//! A and B at one place and the Owner. A's diary page is born held by A (its kind declares `ReaderRule::Holders`), so
//! its row's own bytes name A; every put of an act that was served it is written no wider (a record, a plain row, a
//! text-door edit, a row written after an inner act read it or deleted it), and B is given none of them. An act that
//! was served nothing held is neither refused nor narrowed; a shared row is never narrowed in passing.

use super::*;
use core_rows::readers::Readers;
use core_rows::scope::Moment;

/// The diary's plain table: rows of no declared reader rule, given to the diary's body as they stand.
pub(super) fn note_kind() -> KindDecl {
    KindDecl::new(Name::new("diary.note"), Name::new("diary.note"), Shape::Table)
}

pub(super) fn note_key(at: u8) -> core_rows::store::RowKey {
    core_rows::store::RowKey::new(Name::new("diary.note"), format!("note-{at}").into_bytes())
}

/// What the words of a plain row `diary.note` come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum NoteFrom {
    /// Nothing the act read.
    Nothing,
    /// The page, given by the act's own view.
    Page,
    /// The page's words, read by an inner act (`memory.read_document`) the body called.
    InnerRead,
    /// The page, given by the act's own view, and deleted by the same act's batch.
    PageDeletedWithIt,
    /// The page, archived, given by the Memory door's read of an archived row of the pack's own kind.
    ArchivedPage,
}

/// The move `Move::Note`: the plain row at `at`, its words from `from`.
pub(super) fn note(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, named: &str, from: NoteFrom, at: u8) -> Result<core_rows::store::Batch, Refusal> {
    let page_key = core_memory::shapes::entity_key(page(named));
    let not_given = |what: &str| Refusal::new(Name::new("diary.not_given"), what.to_string());
    let mut batch = core_rows::store::Batch::new();
    let words: Vec<u8> = match from {
        NoteFrom::Nothing => b"a note of nothing read".to_vec(),
        NoteFrom::Page => view.get(&page_key).ok_or_else(|| not_given("the view gave no page"))?.body,
        NoteFrom::InnerRead => {
            let input = ActInput { args: postcard::to_allocvec(&page(named)).expect("an id encodes"), ..ActInput::default() }.encode();
            match core.call_verb(&Name::new("memory.read_document"), &input) {
                core_pack_api::InnerCall::Done(output) => output,
                other => return Err(not_given(&format!("the inner read answered {other:?}"))),
            }
        }
        NoteFrom::ArchivedPage => core.memory().read_archived_row(view, &page_key).ok_or_else(|| not_given("the door gave no archived page"))?.body,
        NoteFrom::PageDeletedWithIt => {
            let body = view.get(&page_key).ok_or_else(|| not_given("the view gave no page"))?.body;
            let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
            batch = core.memory().delete_own_kind(view, &writer, &page_key)?;
            body
        }
    };
    Ok(batch.put(core_rows::store::Draft::new(note_key(at), Name::new("diary.note"), cx.place, words)))
}

fn as_note(gate: &mut Gate, m: &Member, label: &str, page: &str, from: NoteFrom, at: u8, ms: u64) -> CallAnswer {
    as_member(gate, m, label, &CHANGE, &(page.to_string(), Move::Note(from, at)), ms)
}

fn readers_of(gate: &Gate, key: &core_rows::store::RowKey) -> Option<Readers> {
    gate.store.snapshot().get(key).expect("the row stands").readers
}

fn b_is_given_the_note(gate: &mut Gate, b: &Member, at: u8, ms: u64) -> bool {
    output(as_member(gate, b, &format!("B peeks at note {at} at {ms}"), &CHANGE, &("b-diary".to_string(), Move::PeekNote(at)), ms))
}

#[test]
fn a_held_page_is_born_naming_its_writer_and_a_record_from_it_names_a_after_the_page_is_deleted() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let page_key = core_memory::shapes::entity_key(page("a-diary"));
    let held_by_a = Some(Readers::named([a.person]));
    assert_eq!(readers_of(&gate, &page_key), held_by_a, "the page's own bytes name its writer (D5)");
    // A writes a record from the page (Memory's own verb reads it as the record's source), then deletes the page.
    let from = crate::core_body::part_a::memory::PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "a summary".into(), fields: Default::default(), source: Source::Inferred, level: 0, written_from: vec![page_key.clone()], origin: b"from a-diary".to_vec() };
    done(as_member_at(&mut gate, &a, "A writes a record from its page", &Name::new("memory.put_record"), &from, 4_000));
    let records: Vec<(Vec<u8>, core_rows::store::Row)> = gate.store.snapshot().scan(&core_memory::shapes::TABLE_RECORD, b"");
    let [(record, row)] = records.as_slice() else { panic!("one record: {records:?}") };
    assert_eq!(row.readers, held_by_a, "the record's own bytes name A: it was written from A's held page");
    done(as_member(&mut gate, &a, "A deletes its page", &CHANGE, &("a-diary".to_string(), Move::DeleteOwnKind), 4_100));
    assert!(gate.store.snapshot().get(&page_key).is_none_or(|row| row.readers == held_by_a), "the page is gone or still held");
    let key = core_rows::store::RowKey::new(core_memory::shapes::TABLE_RECORD, record.clone());
    assert_eq!(readers_of(&gate, &key), held_by_a, "the record still names A once its page is gone");
    let b_scope = core_scope::reader::reader_scope(b.person, Moment(5_000), core_scope::reader::Proved::Sights(&[core_rows::scope::Sight { place: home(), window: core_rows::scope::Window::ALWAYS, floor: core_rows::scope::level::RESTRICTED }]));
    assert!(core_memory::read_row_by_one_reader(&gate.store.snapshot(), &b_scope, &key).is_none(), "B is given nothing of the record: no walk reaches it, the field does");
    let a_scope = core_scope::reader::reader_scope(a.person, Moment(5_000), core_scope::reader::Proved::Sights(&[core_rows::scope::Sight { place: home(), window: core_rows::scope::Window::ALWAYS, floor: core_rows::scope::level::RESTRICTED }]));
    assert!(core_memory::read_row_by_one_reader(&gate.store.snapshot(), &a_scope, &key).is_some(), "A reads its record");
}

#[test]
fn a_plain_row_and_a_text_door_edit_written_from_the_page_carry_its_field_and_b_reads_neither() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, mut b) = a_wrote_a_page(&dir);
    let held_by_a = Some(Readers::named([a.person]));
    done(as_note(&mut gate, &a, "A notes its page", "a-diary", NoteFrom::Page, 1, 4_000));
    assert_eq!(readers_of(&gate, &note_key(1)), held_by_a, "the plain row carries the page's field");
    assert!(!b_is_given_the_note(&mut gate, &b, 1, 4_010), "B's view gives no plain row written from A's page");
    done(as_member(&mut gate, &a, "A scribbles on its page", &SCRIBBLE, &"a-diary".to_string(), 4_100));
    let docs: Vec<core_rows::store::Row> = gate.store.snapshot().scan(&core_memory::shapes::TABLE_DOCUMENT, b"").into_iter().map(|(_, row)| row).collect();
    assert!(!docs.is_empty() && docs.iter().any(|row| row.readers == held_by_a), "the text door's op rows of the edit carry the page's field");
    assert_eq!(b_peeks(&mut gate, &mut b), Peek::default(), "B reads nothing of the edited page");
    let own = a_reads(&mut gate, &a);
    assert!(own.read_at.as_deref().is_some_and(|text| text.ends_with("(scribbled)")), "A reads its edit: {own:?}");
}

#[test]
fn an_inner_acts_read_and_a_page_the_act_deletes_still_enter_the_floor() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let held_by_a = Some(Readers::named([a.person]));
    done(as_note(&mut gate, &a, "A notes its page read by an inner act", "a-diary", NoteFrom::InnerRead, 2, 4_000));
    assert_eq!(readers_of(&gate, &note_key(2)), held_by_a, "what an inner act was served enters the outer act's floor");
    assert!(!b_is_given_the_note(&mut gate, &b, 2, 4_010));
    done(as_note(&mut gate, &a, "A notes its page and deletes it", "a-diary", NoteFrom::PageDeletedWithIt, 3, 4_100));
    assert!(gate.store.snapshot().get(&core_memory::shapes::entity_key(page("a-diary"))).is_none_or(|row| row.readers == held_by_a), "the page is gone");
    assert_eq!(readers_of(&gate, &note_key(3)), held_by_a, "the floor is the value at the serve: the page deleted with it does not open the note");
    assert!(!b_is_given_the_note(&mut gate, &b, 3, 4_110));
}

#[test]
fn a_held_page_rewritten_in_place_keeps_its_field_and_an_act_served_nothing_held_is_not_narrowed() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let page_key = core_memory::shapes::entity_key(page("a-diary"));
    let held_by_a = Some(Readers::named([a.person]));
    done(as_member(&mut gate, &a, "A puts over its own page", &CHANGE, &("a-diary".to_string(), Move::PutOver), 4_000));
    assert_eq!(readers_of(&gate, &page_key), held_by_a, "a rewrite in place keeps the field that stands");
    let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page("a-diary"), offset: 0, remove: 0, insert: "The Owner's line. ".into(), source: Source::UserStated, written_from: Vec::new() };
    done(call(&mut gate, "the Owner edits A's page", "memory.edit_document", &edit, home(), at(4_100)));
    done(as_member_at(&mut gate, &a, "A edits its page", &Name::new("memory.edit_document"), &edit, 4_150));
    assert_eq!(readers_of(&gate, &page_key), held_by_a, "the Owner's edit leaves A reading its page and B not");
    done(as_note(&mut gate, &b, "B notes nothing it read", "b-diary", NoteFrom::Nothing, 4, 4_200));
    assert_eq!(readers_of(&gate, &note_key(4)), None, "an act served nothing held writes no field");
}

#[test]
fn a_shared_row_is_never_narrowed_in_passing_by_an_act_served_a_held_row() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    done(as_note(&mut gate, &b, "B writes a shared note", "b-diary", NoteFrom::Nothing, 5, 4_000));
    let answer = as_note(&mut gate, &a, "A writes over the shared note from its page", "a-diary", NoteFrom::Page, 5, 4_100);
    assert_eq!(refusal_word(&answer), Some(crate::commit::words::HELD_FLOOR_NARROWS_SHARED_ROW), "{answer:?}");
    let CallAnswer::Refused { refusal, .. } = &answer else { unreachable!() };
    assert!(!refusal.to_string().contains("a-diary") && !refusal.to_string().contains(WORDS), "the word names nothing of what was served");
    assert_eq!(readers_of(&gate, &note_key(5)), None, "the shared row stands as it was");
    assert!(b_is_given_the_note(&mut gate, &b, 5, 4_110), "B still reads it");
}

/// Until run 3 stamps the carriers of words between acts (decision D6), an act served a held row carries nothing of it
/// into a later act: its enqueued work is refused whole by the one word, naming the carrier and nothing served. The
/// mend of run 3 turns it: the work row carries the floor.
#[test]
fn todays_limit_an_act_served_a_held_page_enqueues_no_work() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, _b) = a_wrote_a_page(&dir);
    let answer = as_member(&mut gate, &a, "A enqueues its page as work", &CHANGE, &("a-diary".to_string(), Move::WorkFromPage), 4_000);
    assert_eq!(refusal_word(&answer), Some(crate::commit::words::HELD_FLOOR_NOT_CARRIED), "{answer:?}");
    let CallAnswer::Refused { refusal, .. } = &answer else { unreachable!() };
    assert!(refusal.to_string().contains("enqueue work") && !refusal.to_string().contains(WORDS), "the word names the carrier alone");
}

/// A row a door gives the body from the whole store (an archived row of the pack's own kind) is recorded as served
/// with its field: its words enter the floor as a row the view gives does.
#[test]
fn a_page_read_through_the_archived_door_enters_the_floor() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    done(as_member(&mut gate, &a, "A archives its page", &CHANGE, &("a-diary".to_string(), Move::Archive), 4_000));
    done(as_note(&mut gate, &a, "A notes its archived page", "a-diary", NoteFrom::ArchivedPage, 6, 4_100));
    assert_eq!(readers_of(&gate, &note_key(6)), Some(Readers::named([a.person])), "the archived page's field entered the floor");
    assert!(!b_is_given_the_note(&mut gate, &b, 6, 4_110));
}
