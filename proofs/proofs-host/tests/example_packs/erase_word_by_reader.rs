//! The erase's word only where the reader could have seen the erased row (the two HIGH lines of the reading of
//! Memory's run that judges the word by place, carried to the Gate), through the Gate's door in a rooted vault: a key
//! an erase closed stays closed for everyone, and only a reader of the act who could have been shown the erased row,
//! at every moment and band its mark does not rule out, is told `memory.row_erased`; every other reader is told the
//! one word `memory.not_shown`, which a row that stands unseen gives too.

use super::home;
use super::library::{BareArgs, PageArgs, TopicArgs, kinds, verbs};
use super::memory_from_a_body::{page, vault};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use proofs_host::refused;
