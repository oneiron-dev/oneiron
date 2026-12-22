//! The line by which a kind declares the kinds its rows go with, in the stored form of its declaration (the
//! fan-out's need SLATE-CR-2): a kind that declares none keeps the bytes it had before the field existed, and a
//! declared line reads back.

use super::kinds::{FromOwnArchive, Indexed, OverLive, Travel};
use super::*;
use crate::form::{decode, encode};

/// The declaration as it was before the field `goes_with`.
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
    personal_export_setting: Option<Name>,
}
