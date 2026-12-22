//! The window between the Owner's confirm of a REDACTION and the next tick (the design's rule "an erase leaves
//! nothing", chapter 3, section 1.5; the fan-out's ruling REDACTION-SWEEP): a redaction takes words back as an erase
//! does, so the tick takes it on before it reads any yes, and a held act made from the words before the redaction
//! sends nothing. Through the base host in a rooted vault: install, call, the Owner's redaction and yes, ticks.

use super::held_act_that_read_an_erased_row::{WORDS, vault};
use super::library::{self, PageArgs};
use super::platform_filler::{Encodes, table_encoded};
use super::platforms::verbs;
use super::home;
use core_gate::core_body::part_a::memory::{REDACT, Redaction};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
