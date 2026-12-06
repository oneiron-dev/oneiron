//! Two items of the contract added for the fan-out's fourth run of the Gate's chain: the envelope of one row
//! (`BoundEnvelope::of_row`) and the order of `goes_with` in a declaration's canonical form.

use super::{id, n};
use crate::{BoundEnvelope, Declaration, Version};
use core_rows::store::{KindDecl, RowKey, Shape};

/// The envelope of one row names that row at its revision and the account, and nothing else: it is the literal
/// with no recipient and no attachment, so it binds as that literal does.
#[test]
fn the_envelope_of_one_row_is_the_literal_with_no_recipient_and_no_attachment() {
    let (row, revision, account) = (RowKey::by_id(n("notes.note"), id("a turn")), id("revision 3"), id("ann"));
    let of_row = BoundEnvelope::of_row(row.clone(), revision, account);
    let literal = BoundEnvelope { row, revision, recipients: Vec::new(), account, attachments: Vec::new() };
    assert_eq!((of_row.clone(), of_row.binding()), (literal.clone(), literal.binding()));
}

/// One declaration has one pin whatever order it lists the kinds its rows go with: the canonical form sorts
/// `goes_with` as it sorts `erased_with`.
#[test]
fn a_declaration_keeps_its_pin_whatever_the_order_of_goes_with() {
    let with = |goes_with: &[&'static str]| {
        let mut d = Declaration::new(n("charters"), Version::new(1, 0, 0));
        d.kinds = vec![KindDecl::new(n("charters.charter"), n("charters.charter"), Shape::Table).goes_with(&goes_with.iter().map(|name| n(name)).collect::<Vec<_>>())];
        d
    };
    let (one_way, other_way) = (with(&["people.person", "notes.note"]), with(&["notes.note", "people.person"]));
    assert_eq!(one_way.pin(), other_way.pin(), "the same declaration, the list in another order");
    assert_eq!(one_way.canonical().kinds[0].goes_with, vec![n("notes.note"), n("people.person")]);
    assert_ne!(one_way.pin(), with(&["notes.note"]).pin(), "and another list is another declaration");
}
