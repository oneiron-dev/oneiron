//! A person's act of a pack takes away a row of that pack's own kind that someone else put, in the act's own commit
//! (needs SHARE-PIECE-PURGE, CAL-N3, CE1-N2): the `library` pack's page, put by the Owner, dropped by a member.

use super::library::{PageArgs, verbs};
use super::home;
use super::memory_from_a_body::{elsewhere, page, vault};
use core_pack_api::base::fingerprint::Id;
use proofs_host::refused;
