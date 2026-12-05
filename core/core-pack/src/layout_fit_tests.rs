//! Need G48, the install's side: ONE layout per kind, and only on an entity whose document is text.

use crate::{validate, words};
use core_base::register::Name;
use core_pack_api::{Declaration, Version};
use core_rows::layout::DocumentLayout;
use core_rows::store::{DocumentForm, KindDecl, Shape};

fn with(kind: KindDecl) -> Declaration {
    let mut d = Declaration::new(Name::new("office"), Version::new(1, 0, 0));
    d.kinds = vec![kind];
    d
}

#[test]
fn a_kind_whose_document_layout_does_not_fit_its_shape_is_refused_with_a_word() {
    let sheet = KindDecl::new(Name::new("office.sheet"), core_rows::memory::TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    validate(&with(sheet.laid_out_as(DocumentLayout::Map))).expect("an entity with a text document declares a layout");
    let record = KindDecl::new(Name::new("office.memo"), core_rows::memory::TABLE_RECORD, Shape::Record).laid_out_as(DocumentLayout::Tree);
    assert_eq!(validate(&with(record)).expect_err("refused").word, words::DOCUMENT_LAYOUT_UNFIT, "a record declares a layout");
    let bare = KindDecl::new(Name::new("office.place"), core_rows::memory::TABLE_ENTITY, Shape::Entity { document: None }).laid_out_as(DocumentLayout::MovableList);
    assert_eq!(validate(&with(bare)).expect_err("refused").word, words::DOCUMENT_LAYOUT_UNFIT, "an entity with no document declares a layout");
}
