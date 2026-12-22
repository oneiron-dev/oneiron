//! Need G48: the layout a kind declares, in the stored form of its declaration. A kind that declares none keeps the
//! bytes it had before the field existed; a declared layout reads back; a layout this build does not know is no
//! declaration at all, never a kind without a layout.

use super::*;
use crate::form::{decode, encode};
use crate::layout::DocumentLayout;

fn page() -> KindDecl {
    KindDecl::new(Name::new("office.workbook"), Name::new("office.workbook"), Shape::Entity { document: Some(DocumentForm::Text) })
}

#[test]
fn a_declaration_naming_a_layout_this_build_does_not_know_does_not_read() {
    let bytes = encode(&page().laid_out_as(DocumentLayout::Tree)).unwrap();
    let at = bytes.windows(4).position(|w| w == b"Tree").expect("the layout's name is in the bytes");
    let mut unknown = bytes.clone();
    unknown[at..at + 4].copy_from_slice(b"Tor3");
    assert!(decode::<KindDecl>(&unknown).is_err(), "an unknown layout is refused, not read as no layout");
}
