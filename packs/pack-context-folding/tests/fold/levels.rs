//! The level of what a fold writes (the owner's rule of 6 Dec 2026): a fold's text is derived text and carries the
//! HIGHEST level of the span it folds; a SEALED row is folded by no one; and until the one leave judge lands, no
//! span above PUBLIC is handed to the writer (fail closed, need G109).

use crate::set_up::{holding, home, mark, run, turn, turn_at};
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
fn one_compact_over_a_span_with_a_private_turn_calls_no_writer_and_ends_its_work_fold_route_not_proved() {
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

/// The lead's rule A (6 Dec 2026; the reading's HIGH owed_fold.rs:363): a row whose level is not known never leaves.
/// The ask's note carries no level of its own, so over an all-PUBLIC span (the note the only text above PUBLIC) the
/// writer hears none of its words, and the span folds without it into a PUBLIC epoch.
#[test]
fn a_note_over_an_all_public_span_never_reaches_the_writer_and_the_span_folds_into_a_public_epoch() {
    const MARKER: &str = "note-marker-0001 keep the variety list";
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    vault.never_ask_for_reversible_work();
    let turns: Vec<RowKey> = TEXTS.iter().map(|text| turn(&mut vault, text, home())).collect();
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(MARKER.into()) }, home());
    let _ = vault.ticks(6);
    assert_eq!(heard.lock().unwrap().len(), 1, "one writer's call");
    assert!(heard.lock().unwrap().iter().all(|request| !request.contains("note-marker-0001") && !request.contains(NOTE)), "the writer heard no word of the note: {:?}", heard.lock().unwrap());
    assert_eq!(bands_of(&mut vault, &kinds::EPOCH), vec![level::PUBLIC], "the epoch of an all-PUBLIC span is PUBLIC");
}

/// The lead's rule B (the reading's HIGH owed_fold.rs:429): every row whose words go to the writer is a source of the
/// epoch. A turn of the hot tail that the note quotes is sent to no writer, so the epoch holds none of its words, and
/// its erase leaves them in no table at all.
#[test]
fn a_hot_tail_turn_the_note_quotes_goes_to_no_writer_and_its_erase_leaves_its_words_in_no_table() {
    const HOT: &str = "hot-tail-marker-0002 check the seedlings";
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    vault.never_ask_for_reversible_work();
    let texts = [TEXTS[0], TEXTS[1], TEXTS[2], TEXTS[3], HOT];
    let turns: Vec<RowKey> = texts.iter().map(|text| turn(&mut vault, text, home())).collect();
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(format!("as the last turn said: {HOT}")) }, home());
    let _ = vault.ticks(6);
    assert_eq!(heard.lock().unwrap().len(), 1, "one writer's call");
    assert!(heard.lock().unwrap().iter().all(|request| !request.contains("hot-tail-marker-0002")), "no request carries the hot-tail turn's words: {:?}", heard.lock().unwrap());
    assert_eq!(epochs(&mut vault), 1, "the span folded");
    vault.erase(&turns[4], home());
    let tables = vault.tables_holding(b"hot-tail-marker-0002");
    vault.reopen();
    assert!(tables.is_empty(), "no table holds a word of the erased hot-tail turn: {tables:?}");
}

/// The door at the land path, its retry and its re-ask (the reading's MED levels.rs:47): a span with a SEALED turn is
/// handed to no writer on the land path; a second ask after the work ended, and an ask made again while the first is
/// in flight, hand it to none either, and no epoch lands.
#[test]
fn a_sealed_turn_in_the_span_reaches_no_writer_on_the_land_path_a_retry_or_a_re_ask_in_flight() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    vault.never_ask_for_reversible_work();
    let turns: Vec<RowKey> = TEXTS.iter().enumerate().map(|(at, text)| turn_at(&mut vault, text, home(), if at == 1 { level::SEALED } else { level::PUBLIC })).collect();
    let ask = CompactArgs { run: run(), turns: turns.clone(), note: None };
    let _: CompactAsked = vault.owner(verbs::COMPACT, &ask, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &ask, home());
    let _ = vault.ticks(6);
    let _: CompactAsked = vault.owner(verbs::COMPACT, &ask, home());
    let _ = vault.ticks(6);
    assert_eq!(heard.lock().unwrap().len(), 0, "the writer is never called");
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    assert_eq!(crate::set_up::asks_and_notes_left(&mut vault), 0, "every ask was answered");
}

/// The reading's MED owed_fold.rs:106 and ledger_rows.rs:152: a note written from a SEALED turn is refused
/// `fold.span_sealed` before the put, by `fold.compact` and by `fold.mark`, and no row holds its words.
#[test]
fn a_note_written_from_a_sealed_turn_is_refused_fold_span_sealed_by_compact_and_by_mark() {
    let mut vault = crate::set_up::vault();
    let turns: Vec<RowKey> = TEXTS.iter().enumerate().map(|(at, text)| turn_at(&mut vault, text, home(), if at == 1 { level::SEALED } else { level::PUBLIC })).collect();
    let compact = refused(vault.owner_answer(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some("sealed-note-marker-0003".into()) }, home()));
    assert_eq!(compact.word, words::SPAN_SEALED, "{compact}");
    let marked = refused(vault.owner_answer(verbs::MARK, &mark(&turns, 0, 1, None, "sealed-note-marker-0003", 5), home()));
    assert_eq!(marked.word, words::SPAN_SEALED, "{marked}");
    assert!(holding(&mut vault, b"sealed-note-marker-0003").is_empty(), "no row holds the note");
    assert_eq!(crate::set_up::asks_and_notes_left(&mut vault), 0, "no ask stands");
}

/// The reading's MED mod.rs:64: a SEALED claim among the rows a packet is written from is read at its level, and the
/// packet is refused `fold.span_sealed` (before, a claim counted as the floor and a packet was written from it).
#[test]
fn a_packet_written_from_a_sealed_claim_is_refused_fold_span_sealed_and_nothing_is_written() {
    use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput, STATE_CLAIM, StateClaimInput};
    use core_pack_api::rows::memory::{EntityId, Source, Stake};
    let mut vault = crate::set_up::vault();
    let frame_of = |args: Vec<u8>| core_pack_api::ActInput { place: Some(home()), args, ..core_pack_api::ActInput::default() };
    let topic = PutEntityInput { kind: kinds::EPOCH, origin: b"bed/topic".to_vec(), label: "the bed plan".into(), fields: Default::default(), level: level::PUBLIC, written_from: Vec::new() };
    let topic: RowKey = postcard::from_bytes(&proofs_host::done(vault.owner_frame(PUT_ENTITY, frame_of(postcard::to_allocvec(&topic).expect("plain data")), home()), &PUT_ENTITY).0).expect("the entity's key");
    let claim = StateClaimInput {
        kind: core_pack_api::base::register::Name::new("memory.claim"),
        subject: EntityId(core_pack_api::base::fingerprint::Id::from_stored(&topic.key).expect("an entity's key is its id")),
        predicate: core_pack_api::base::register::Name::new("fact.says"),
        value: "the bed plan is sealed".into(),
        holds: core_pack_api::rows::scope::Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::SEALED,
        written_from: Vec::new(),
        origin: b"bed/claim".to_vec(),
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&claim).expect("plain data"), ..core_pack_api::ActInput::default() };
    let claim: RowKey = postcard::from_bytes(&proofs_host::done(vault.owner_frame(STATE_CLAIM, frame, home()), &STATE_CLAIM).0).expect("the claim's key");
    let read = vec![turn(&mut vault, "a public turn", home()), claim];
    let sealed = refused(vault.owner_answer(verbs::PACKET_PUT, &PacketArgs { run: run(), text: "kept for the next fold".into(), read }, home()));
    assert_eq!(sealed.word, words::SPAN_SEALED, "{sealed}");
    assert!(bands_of(&mut vault, &kinds::PACKET).is_empty(), "no packet stands");
}
