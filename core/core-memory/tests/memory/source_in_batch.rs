//! A row of a plain table written in the batch that puts its source, and one written from a row of the pack's own
//! derived table (the fan-out's needs ADEF-NEW-4, CRIT-DERIVED-SOURCE, C-6, SKILL-N1, BCACHE-N6): the row lands with
//! its lineage in that one batch, is read by the readers of the source as the batch wrote it, and goes with an
//! erase of the source here and where the erase's mark arrives. What stays refused is the last test.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, whole};
use super::text_ops::replace;
use core_base::register::Name;
use core_memory::text_ops::{KIND_DOCUMENT_OP, op_key, read_at};
use core_memory::*;
use core_rows::document::DocumentId;
use core_rows::memory::NewEntity;
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_scope::{ScopeValue, Sight};

fn reader(floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}
/// A second plain table of the pack `test`, read by the readers of its sources.
fn triage_kind() -> KindDecl {
    KindDecl::new(Name::new("test.triage"), Name::new("test.triage"), Shape::Table).read_by(ReaderRule::ReadersOfSources)
}
fn own(kind: &Name) -> bool {
    kind.is_under(&Name::new("test"))
}
fn card(name: &[u8]) -> RowKey {
    RowKey::new(card_kind().table, name.to_vec())
}
fn card_draft(key: &RowKey) -> Draft {
    Draft::of(key.clone(), card_kind().name, whole(), &"a card".to_string())
}

/// A text operation has the band of its entity. A row written from an operation of a page that the same batch puts is
/// read at the band the batch writes on the page: by a reader of that band, and by none below it.
#[test]
fn a_row_written_from_an_operation_of_a_page_put_beside_it_is_read_at_the_pages_band() {
    let new = NewEntity {
        level: level::SENSITIVE,
        ..page("act-1/page", Some("meet at noon"), vec![])
    };
    let (mut beside, mut vault) = (Vault::new(), Vault::new());
    let put = put_entity_with_document(&beside.view(), &|_| true, &page_kind(), &human(10), new);
    let (entity, put) = put.expect("the page");
    beside.apply(&human(10), put.clone());
    let head = DocumentId::head(entity);
    let read = read_at(&beside.view(), head, None).expect("the page reads");
    let edit = vec![replace(&read, 8, 12, "dusk")];
    let edited = edit_text(
        &beside.view(),
        &page_kind(),
        &human(10),
        head,
        &read.version,
        edit,
        Source::UserStated,
        &[],
    );
    let (version, edited) = edited.expect("the edit");
    let batch = Batch {
        expects: Vec::new(),
        ..put.and(edited)
    };
    let (row, view) = (card(b"beside"), vault.view());
    let made = put_table_row_in_batch(
        &view,
        SideRows(&view),
        &|_| false,
        &|_| true,
        &|kind| own(kind) || *kind == KIND_DOCUMENT_OP,
        &card_kind(),
        &human(10),
        card_draft(&row),
        &[op_key(entity, version.heads[0])],
        &batch,
    );
    vault.apply(&human(10), batch.and(made.expect("the row")));
    let view = vault.view();
    let stands = view.get(&row).expect("the row stands");
    let shown_to = |floor| plain_row_shown_to(&view, &card_kind(), &row, &stands, [&reader(floor)]);
    assert_eq!([level::PRIVATE, level::SENSITIVE].map(shown_to), [false, true]);
}
