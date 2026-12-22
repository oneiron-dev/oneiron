//! The line by which a kind declares its rows personal, in the stored form of its declaration (the
//! mail pack's request R3): a kind that says nothing keeps the bytes it had before the field
//! existed, and a declared line reads back.

use super::kinds::{FromOwnArchive, Indexed, OverLive, Travel};
use super::*;
use crate::form::{decode, encode};

/// The declaration as it was before the field `personal_export_setting`.
#[derive(Serialize, Deserialize)]
struct KindDeclBefore {
    name: Name,
    table: Name,
    shape: Shape,
    travel: Travel,
    over_live: OverLive,
    from_own_archive: FromOwnArchive,
    erased_with: Vec<Name>,
    open_form: Name,
    indexed: Indexed,
    readers: ReaderRule,
}
