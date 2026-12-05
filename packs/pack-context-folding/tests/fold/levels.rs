//! The level of what a fold writes (the owner's rule of 6 Dec 2026): a fold's text is derived text and carries the
//! HIGHEST level of the span it folds; a SEALED row is folded by no one; and until the one leave judge lands, no
//! span above PUBLIC is handed to the writer (fail closed, need G109).

use crate::set_up::{home, run, turn, turn_at};
use crate::writer::{NOTE, Replies, TEXTS, epochs, vault_with_a_writer_that_asks};
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use pack_context_folding::forms::{CompactArgs, CompactAsked, PacketArgs, PacketPut, Window, WindowArgs};
use pack_context_folding::{kinds, verbs, words};
use proofs_host::{Vault, refused};

/// The band a stored entity of this kind carries, one per row.
fn bands_of(vault: &mut Vault, kind: &core_pack_api::base::register::Name) -> Vec<u8> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && &row.kind == kind).map(|(_, row)| row.read_in_form::<EntityBody>().ok().or_else(|| row.read::<EntityBody>()).map(|body| body.level).expect("an entity reads")).collect()
}

fn packet(vault: &mut Vault, read: Vec<RowKey>) -> PacketPut {
    vault.owner(verbs::PACKET_PUT, &PacketArgs { run: run(), text: "kept for the next fold: the bed plan".into(), read }, home())
}

#[test]
fn a_packet_carries_the_highest_band_of_the_rows_it_was_written_from_and_an_all_public_one_is_public() {
    let mut vault = crate::set_up::vault();
    let mixed = vec![turn_at(&mut vault, "a public turn", home(), level::PUBLIC), turn_at(&mut vault, "a private turn", home(), level::PRIVATE), turn_at(&mut vault, "a sensitive turn", home(), level::SENSITIVE)];
    let _ = packet(&mut vault, mixed);
    assert_eq!(bands_of(&mut vault, &kinds::PACKET), vec![level::SENSITIVE], "a packet of PUBLIC, PRIVATE and SENSITIVE rows is SENSITIVE");
    let public = vec![turn(&mut vault, "another public turn", home()), turn(&mut vault, "a third public turn", home())];
    let _ = packet(&mut vault, public);
    let mut bands = bands_of(&mut vault, &kinds::PACKET);
    bands.sort();
    assert_eq!(bands, vec![level::PUBLIC, level::SENSITIVE], "a packet of PUBLIC rows only is PUBLIC");
}

#[test]
fn a_packet_written_from_a_sealed_row_is_refused_fold_span_sealed_and_nothing_is_written() {
    let mut vault = crate::set_up::vault();
    let read = vec![turn(&mut vault, "a public turn", home()), turn_at(&mut vault, "a sealed turn", home(), level::SEALED)];
    let sealed = refused(vault.owner_answer(verbs::PACKET_PUT, &PacketArgs { run: run(), text: "kept for the next fold".into(), read }, home()));
    assert_eq!(sealed.word, words::SPAN_SEALED, "{sealed}");
    assert!(bands_of(&mut vault, &kinds::PACKET).is_empty(), "no packet stands");
}

#[test]
fn a_span_with_one_private_turn_is_never_handed_to_the_writer_and_the_window_keeps_it_raw() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    vault.never_ask_for_reversible_work();
    let turns: Vec<RowKey> = TEXTS.iter().enumerate().map(|(at, text)| turn_at(&mut vault, text, home(), if at == 1 { level::PRIVATE } else { level::PUBLIC })).collect();
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks(6);
    assert_eq!(heard.lock().unwrap().len(), 0, "the writer is never called");
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    let tables = vault.tables_holding(words::ROUTE_NOT_PROVED.as_str().as_bytes());
    vault.reopen();
    assert!(tables.iter().any(|table| table == "run.work (run.work)"), "the work ended fold.route_not_proved: {tables:?}");
    let window: Window = vault.owner(verbs::WINDOW, &WindowArgs { run: run(), turns: turns.clone(), step: 5, used_tokens: 10, window_tokens: 1000 }, home());
    assert!(window.epoch.is_none() && window.raw_from == 0 && window.stubs.is_empty() && window.raw == vec![0, 1, 2, 3, 4], "the window keeps every turn raw: {window:?}");
    assert_eq!(crate::set_up::asks_and_notes_left(&mut vault), 0, "the work answered its ask");
}

#[test]
fn an_all_public_span_folds_as_before_and_its_epoch_is_public() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    vault.never_ask_for_reversible_work();
    let turns: Vec<RowKey> = TEXTS.iter().map(|text| turn(&mut vault, text, home())).collect();
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    let _ = vault.ticks(6);
    assert_eq!(heard.lock().unwrap().len(), 1, "one writer's call");
    assert_eq!(bands_of(&mut vault, &kinds::EPOCH), vec![level::PUBLIC], "the epoch of an all-PUBLIC span is PUBLIC");
}
