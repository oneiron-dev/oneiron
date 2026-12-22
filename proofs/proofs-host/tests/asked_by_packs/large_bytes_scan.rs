//! The door of the scan of the large bytes (need MQ-N5): a card's scan, kept as large bytes, is found by the scan and
//! by no row; the erase of its page leaves no large bytes that hold it.

use crate::example_packs::library::{self, CardArgs, PageArgs};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, record_key};
use proofs_host::{Build, Vault};
