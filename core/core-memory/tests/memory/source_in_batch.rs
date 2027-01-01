use super::fixture::{Vault, card_kind, everyone, human, page, page_kind, whole};
use super::text_ops::{edit, read, replace};
use core_base::register::Name;
use core_memory::text_ops::{KIND_DOCUMENT_OP, op_key};
use core_memory::*;
use core_rows::document::DocumentId;
use core_rows::scope::level;
use core_rows::store::{Batch, Draft, RowKey, View};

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
    let base = read(&beside, head, None);
    let changes = vec![replace(&base, 8, 12, "dusk")];
    let (version, edited) = edit(&mut beside, 10, head, &base.version, changes);
    let batch = Batch {
        expects: Vec::new(),
        ..put.and(edited)
    };
    let view = vault.view();
    let kind = card_kind();
    let row = RowKey::new(kind.table.clone(), b"beside");
    let card = Draft::of(row.clone(), kind.name.clone(), whole(), &"a card");
    let made = put_table_row_in_batch(
        &view,
        SideRows(&view),
        &|_| false,
        &|_| true,
        &|name| name.is_under(&Name::new("test")) || *name == KIND_DOCUMENT_OP,
        &kind,
        &human(10),
        card,
        &[op_key(entity, version.heads[0])],
        &batch,
    );
    vault.apply(&human(10), batch.and(made.expect("the row")));
    let view = vault.view();
    let stands = view.get(&row).expect("the row stands");
    let mut reader = everyone();
    for (floor, allowed) in [(level::PRIVATE, false), (level::SENSITIVE, true)] {
        reader.sights[0].floor = floor;
        assert_eq!(
            plain_row_shown_to(&view, &kind, &row, &stands, [&reader]),
            allowed
        );
    }
}
