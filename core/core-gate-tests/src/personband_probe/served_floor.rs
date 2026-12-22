//! The served floor, run 2 (decisions D3, D4, D5, D9's first step), through the real Gate on a rooted vault: members
//! A and B at one place and the Owner. A's diary page is born held by A (its kind declares `ReaderRule::Holders`), so
//! its row's own bytes name A; every put of an act that was served it is written no wider (a record, a plain row, a
//! text-door edit, a row written after an inner act read it or deleted it), and B is given none of them. An act that
//! was served nothing held is neither refused nor narrowed; a shared row is never narrowed in passing.

use super::*;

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
