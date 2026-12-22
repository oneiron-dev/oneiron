//! The rows of a server as its life moves them: a server switched off sends nothing that was already journalled,
//! and a row is changed at the place it was registered at, whoever changes it from a containing place.

use crate::harness::*;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::{Row, RowKey};

fn rows_of(vault: &mut Vault, kind: &Name) -> Vec<(RowKey, Row)> {
    vault.stored_rows().into_iter().filter(|(_, row)| &row.kind == kind).collect()
}

const STEER: Op = Op("list_notes", "get", HIDDEN);
