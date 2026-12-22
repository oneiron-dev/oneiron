//! The window between the Owner's confirm of an erase and the next tick (the packs' need MR18-1; the design's rule
//! "an erase leaves nothing", chapter 3, section 1.5). Both the confirm of the erase and a yes to a held act are
//! taken on by the tick; the tick takes the erase on before it reads any yes, so a held act whose chain read the
//! row is ended by the erase's mark and nothing made from the row leaves. And what the Gate kept of a send made
//! from the row BEFORE the erase (its kept answer) leaves with the erase. Through the base host in a rooted vault:
//! install, call, the Owner's erase and yes, ticks.

use super::held_act_that_read_an_erased_row::{WORDS, quote_held, vault};
use super::platform_filler::{Encodes, table_encoded};
use super::home;
use super::platforms::verbs;
use core_gate::types::ReceiptEnd;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
