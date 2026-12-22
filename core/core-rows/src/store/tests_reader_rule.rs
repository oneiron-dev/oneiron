//! The reader rule of a plain kind in the stored form of its declaration (need G95): a kind that
//! declares no rule keeps the bytes it had before the field existed, and a declared rule reads back.

use super::kinds::{FromOwnArchive, Indexed, OverLive, Travel};
use super::*;
use crate::form::{decode, encode};

/// The declaration as it was before the field `readers`.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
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
}
