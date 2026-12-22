//! A pack's row that goes with the erase of the PERSON it is about (the fan-out's need SLATE-CR-2), through the
//! Gate: the pack's kind declares `goes_with(&[people.person])` and keys its row by the person's id. The Owner
//! erases the person with the core's own verb; nothing by hand.

use super::library::{self, BareArgs, kinds, verbs};
use super::{home, vault_place};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use proofs_host::{Build, Vault};
