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

/// How many packet rows stand stored; the vault is opened again after.
fn packets(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.iter().filter(|(key, row)| key.table == core_pack_api::rows::memory::TABLE_ENTITY && row.kind == pack_context_folding::kinds::PACKET).count()
}

// Loss guarded: derived text is written from a sealed row.
#[test]
fn a_packet_written_from_a_sealed_row_is_refused_and_nothing_is_written() {
    use crate::set_up::{turn, turn_at};
    use core_pack_api::rows::scope::level;
    let mut vault = crate::set_up::vault();
    let read = vec![turn(&mut vault, "a public turn", home()), turn_at(&mut vault, "a sealed turn", home(), level::SEALED)];
    let sealed = proofs_host::refused(vault.owner_answer(verbs::PACKET_PUT, &PacketArgs { run: run(), text: "kept for the next fold".into(), read }, home()));
    assert_eq!(sealed.word, pack_context_folding::words::SPAN_SEALED, "{sealed}");
    assert_eq!(packets(&mut vault), 0, "no packet stands");
    let public = turn(&mut vault, "a public turn", home());
    let _ = packet(&mut vault, vec![public]);
    assert_eq!(packets(&mut vault), 1, "a packet from a public row lands");
}
