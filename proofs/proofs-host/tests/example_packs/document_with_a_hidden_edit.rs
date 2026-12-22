//! `MemoryCalls::read_document` at the Gate's door for an Entity that IS shown while one edit of its document is
//! not (the second reading of the second fan-out run, its second LOW line): the body is answered `None`, never the
//! part of the text its caller is shown.

use super::library::{PageArgs, kinds, verbs};
use super::memory_from_a_body::{elsewhere, vault};
use super::sealed_edit_then_erase::owner;
use super::home;
use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{EntityId, RecordId, Source, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
