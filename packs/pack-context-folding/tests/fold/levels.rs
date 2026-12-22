//! The level of what a fold writes (the owner's rule of 6 Dec 2026): a fold's text is derived text and carries the
//! HIGHEST level of the span it folds; a SEALED row is folded by no one; and until the one leave judge lands, no
//! span above PUBLIC is handed to the writer (fail closed, need G109).

use crate::set_up::{home, run};
use core_pack_api::rows::store::RowKey;
use pack_context_folding::forms::{PacketArgs, PacketPut};
use pack_context_folding::{verbs};
use proofs_host::{Vault};

fn packet(vault: &mut Vault, read: Vec<RowKey>) -> PacketPut {
    vault.owner(verbs::PACKET_PUT, &PacketArgs { run: run(), text: "kept for the next fold: the bed plan".into(), read }, home())
}
