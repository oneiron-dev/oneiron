//! The reads of a pack's own key beside the values handed with its act (`CoreCalls::setting_at`,
//! `setting_of_person`, `setting_origin`), from a pack's seat, through the real Gate on a rooted vault: what each
//! gives and what the core refuses. The `library` pack's one key is kept at the vault and at a shelf, so a person's
//! value and the place above an act's own are shown at Setting's own edge (`core-setting`, `tests/body_read.rs`);
//! here the doors are.

use super::home;
use super::library::{KEY_LOAN_DAYS, LOAN_DAYS_DEFAULT, verbs};
use super::memory_from_a_body::{elsewhere, vault};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place};
use proofs_host::refused;
