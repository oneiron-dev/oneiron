//! Cards through the base host: sentence 4 (first part) and sentence 7 (first part) of the gate.
//! Sentence 4's second part (a card whose agent's try ended before the last part reads as archived after a reopen)
//! is NOT PASSED: need G42 (an act that stays open while parts pass); no test stands in for it.

use crate::set_up::{encoded, home, note, section, text, vault, words};
use core_gate::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::rows::store::RowKey;
use pack_lens::forms::{CardArgs, CardEmitArgs, CardPatchArgs, CardPhase, CardRead, CardReadArgs, CardRespondArgs, CardState};
use pack_lens::wire::atom::{LedgerCell, LedgerRowAtom, LensAtom, LensNode};
use pack_lens::wire::generated_ui::{GeneratedUiCard, GeneratedUiSurfaceCapabilities};
use pack_lens::wire::wire_ids::{LensAtomId, LensRenderId};
use pack_lens::{kinds, verbs};
use proofs_host::{Vault, decode, done, refused};
use serde::Serialize;

const CARD: &str = "card-1";
const FALLBACK: &str = "three notes this week";

/// A write of a card at the turn's place: the caller names the place in the frame.
fn card_write<T: Serialize>(vault: &mut Vault, verb: core_pack_api::base::register::Name, args: &T) -> CallAnswer {
    vault.call(None, verb, ActInput { place: Some(home()), args: encoded(args), ..ActInput::default() }, home())
}

/// A card of a section, a block of words and a ledger row, as the JSON lines of its segments.
fn card_lines(words_of_it: &str) -> Vec<String> {
    let ledger = LensNode::with_fallback_text(LensAtomId::new("ledger").expect("an id"), LensAtom::LedgerRow(LedgerRowAtom { cells: vec![LedgerCell { label: text("notes"), value: text("3") }], status: None, seal: None }), text(FALLBACK));
    let card = GeneratedUiCard::card(LensRenderId::new(CARD).expect("an id"), section("root", "This week", vec![words("lead", words_of_it), ledger])).expect("a card of the closed set");
    card.json_lines().expect("a card frames into segments")
}

/// The card emitted part by part into the turn; the states its writes answered.
fn emit(vault: &mut Vault, turn: &RowKey, lines: &[String]) -> Vec<CardState> {
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| decode(&done(card_write(vault, verbs::CARD_EMIT, &CardEmitArgs { turn: turn.clone(), segment: line.clone(), last: index + 1 == lines.len() }), &verbs::CARD_EMIT).0))
        .collect()
}

fn read(vault: &mut Vault, turn: &RowKey, surface: String) -> CardRead {
    vault.owner(verbs::CARD_READ, &CardReadArgs { turn: turn.clone(), card: CARD.into(), surface }, home())
}

/// The kind of the atom a drawn card holds at an element, and that element's JSON.
fn atom_at(render: &str, element: &str) -> (String, serde_json::Value) {
    let render: serde_json::Value = serde_json::from_str(render).expect("a render is JSON");
    let node = render["nodes"].as_array().expect("nodes").iter().find(|node| node["id"] == element).unwrap_or_else(|| panic!("the element {element} is drawn: {render}")).clone();
    (node["atom"]["kind"].as_str().expect("a kind").to_string(), node)
}

#[test]
fn a_card_emitted_in_parts_and_drawn_for_a_host_that_lacks_one_component_shows_that_atoms_fallback_text() {
    let mut vault = vault();
    let turn = note(&mut vault, None, home(), "what happened this week?");
    let lines = card_lines("a summary of the week");
    assert!(lines.len() >= 3, "a card is emitted in parts: {}", lines.len());
    let states = emit(&mut vault, &turn, &lines);
    assert!(states[..states.len() - 1].iter().all(|state| state.phase == CardPhase::Generating), "generating until its last part: {states:?}");
    assert_eq!(states.last().map(|state| (state.phase, state.rows as usize)), Some((CardPhase::Active, lines.len())));

    // A host that draws every atom of the kit is given the ledger row.
    let whole = read(&mut vault, &turn, String::new());
    assert_eq!((whole.phase, whole.lowered), (CardPhase::Active, 0));
    assert_eq!(atom_at(&whole.render, "ledger").0, "ledger_row");
    // A host that draws text alone is given that atom's fallback text in its place; the words it can draw stay.
    let text_only = serde_json::to_string(&GeneratedUiSurfaceCapabilities::text_only()).expect("a surface is plain data");
    let lowered = read(&mut vault, &turn, text_only);
    let (kind, node) = atom_at(&lowered.render, "ledger");
    assert_eq!(kind, "text_block");
    assert!(node["atom"].to_string().contains(FALLBACK), "the atom's own fallback text is what is drawn: {node}");
    assert!(lowered.lowered >= 1 && lowered.render.contains("a summary of the week"));
    // The receipt of a drawing that lowered an atom ends in the pack's word; one that lowered none has no word.
    let receipt_word = |vault: &mut Vault, surface: String| done(vault.owner_answer(verbs::CARD_READ, &CardReadArgs { turn: turn.clone(), card: CARD.into(), surface }, home()), &verbs::CARD_READ).1.word;
    assert_eq!(receipt_word(&mut vault, serde_json::to_string(&GeneratedUiSurfaceCapabilities::text_only()).expect("a surface is plain data")), Some(pack_lens::words::LOWERED));
    assert_eq!(receipt_word(&mut vault, String::new()), None);

    // A response names the act of the verb call it stands for and the tree the clicker saw. A response that saw
    // another tree is refused and writes no row; one that saw this card moves it on.
    let receipt = core_pack_api::base::fingerprint::Id::of(pack_lens::PURPOSE_REF, &[b"the act of a verb call"]);
    let saw = whole.fingerprint.expect("a whole card has its fingerprint");
    assert_eq!(lowered.fingerprint, Some(saw), "the fingerprint is of the card, not of what one surface draws");
    let respond = |saw| CardRespondArgs { turn: turn.clone(), card: CARD.into(), receipt, saw };
    assert_eq!(refused(card_write(&mut vault, verbs::CARD_RESPOND, &respond(receipt))).word, pack_lens::words::STALE_REF);
    let responded: CardState = decode(&done(card_write(&mut vault, verbs::CARD_RESPOND, &respond(saw)), &verbs::CARD_RESPOND).0);
    assert_eq!((responded.phase, responded.rows as usize), (CardPhase::Responded, lines.len() + 1));
    // Archived by its verb, it reads as archived; its rows stand, one more.
    let archived: CardState = decode(&done(card_write(&mut vault, verbs::CARD_ARCHIVE, &CardArgs { turn: turn.clone(), card: CARD.into() }), &verbs::CARD_ARCHIVE).0);
    assert_eq!((archived.phase, archived.rows as usize), (CardPhase::Archived, lines.len() + 2));
    // An archived card takes no response more.
    assert_eq!(refused(card_write(&mut vault, verbs::CARD_RESPOND, &respond(saw))).word, pack_lens::words::NO_SUCH);
    // An archived card takes no part more.
    let late = CardEmitArgs { turn: turn.clone(), segment: lines[0].clone(), last: false };
    assert_eq!(refused(card_write(&mut vault, verbs::CARD_EMIT, &late)).word, pack_lens::words::NO_SUCH);
    // After a close, a reopen and a tick the card reads the same.
    vault.reopen();
    vault.ticks(2);
    assert_eq!(read(&mut vault, &turn, String::new()).phase, CardPhase::Archived);
}

/// A write of a card by a person other than the Owner, at the turn's place.
fn card_write_by<T: Serialize>(vault: &mut Vault, who: &core_secret::KeyHandle, verb: core_pack_api::base::register::Name, args: &T) -> CallAnswer {
    vault.call(Some(who.clone()), verb, ActInput { place: Some(home()), args: encoded(args), ..ActInput::default() }, home())
}

#[test]
fn a_second_start_by_another_holder_of_the_verb_is_refused_and_writes_no_row_and_the_card_still_draws() {
    let mut vault = vault();
    let turn = note(&mut vault, None, home(), "what happened this week?");
    let lines = card_lines("a summary of the week");
    // Ben holds the pack's verbs in the turn's room (a Member, by the preset) and is shown the turn.
    let ben = vault.let_in("Ben", Some(home()));
    emit(&mut vault, &turn, &lines[..2]);
    // His second `card_start` for the same card is what the stored parts refuse: refused, nothing stored.
    let part = |line: &String| CardEmitArgs { turn: turn.clone(), segment: line.clone(), last: false };
    assert_eq!(refused(card_write_by(&mut vault, &ben.key, verbs::CARD_EMIT, &part(&lines[0]))).word, pack_lens::words::NOT_THE_EMITTER);
    // A part out of order is refused the same way: the element that already arrived, sent again.
    assert_eq!(refused(card_write(&mut vault, verbs::CARD_EMIT, &part(&lines[1]))).word, pack_lens::words::TREE_REFUSED);
    let states = emit(&mut vault, &turn, &lines[2..]);
    assert_eq!(states.last().map(|state| (state.phase, state.rows as usize)), Some((CardPhase::Active, lines.len())), "the two refused parts wrote no row");
    // An element after the card is whole is refused too, and the card draws as its own parts made it.
    assert_eq!(refused(card_write_by(&mut vault, &ben.key, verbs::CARD_EMIT, &part(&lines[1]))).word, pack_lens::words::NOT_THE_EMITTER);
    let whole = read(&mut vault, &turn, String::new());
    assert_eq!((whole.phase, atom_at(&whole.render, "ledger").0.as_str()), (CardPhase::Active, "ledger_row"));
}

#[test]
fn an_element_of_an_unused_id_by_another_holder_of_the_verb_takes_no_slot_and_the_card_is_made_whole_and_takes_a_patch_and_a_response() {
    let mut vault = vault();
    let turn = note(&mut vault, None, home(), "how fast shall we walk?");
    let lines = planner_lines();
    let part = |line: &String| CardEmitArgs { turn: turn.clone(), segment: line.clone(), last: false };
    // Ben holds the pack's verbs in the turn's room (a Member, by the preset) and is shown the turn.
    let ben = vault.let_in("Ben", Some(home()));
    // The Owner's card is being made: its start and its first element stand, one element is still to come.
    emit(&mut vault, &turn, &lines[..2]);
    // Ben sends an element of this card with an id the card has not used: it would take the last slot.
    let stray = card_lines("his own words").into_iter().find(|line| line.contains("\"ledger\"") && line.contains("card_element")).expect("an element of an id the planner card does not use");
    assert_eq!(refused(card_write_by(&mut vault, &ben.key, verbs::CARD_EMIT, &part(&stray))).word, pack_lens::words::NOT_THE_EMITTER);
    // The emitter's own parts make the card whole, with no row of Ben's.
    let states = emit(&mut vault, &turn, &lines[2..]);
    assert_eq!(states.last().map(|state| (state.phase, state.rows as usize)), Some((CardPhase::Active, lines.len())));
    // It takes a patch, and a response to the tree its reader saw. (Ben may respond and patch: only parts are the emitter's.)
    let patch = CardPatchArgs { turn: turn.clone(), card: CARD.into(), patch: serde_json::json!([{ "op": "replace", "path": "/$state/pace", "value": { "type": "token", "value": "brisk" } }]).to_string() };
    let patched: CardState = decode(&done(card_write(&mut vault, verbs::CARD_PATCH, &patch), &verbs::CARD_PATCH).0);
    assert_eq!((patched.phase, patched.rows as usize), (CardPhase::Active, lines.len() + 1));
    let drawn = read(&mut vault, &turn, String::new());
    assert!(!drawn.render.contains("ledger"), "nothing of the stray element is drawn: {}", drawn.render);
    let receipt = core_pack_api::base::fingerprint::Id::of(pack_lens::PURPOSE_REF, &[b"the act of a verb call"]);
    let respond = CardRespondArgs { turn: turn.clone(), card: CARD.into(), receipt, saw: drawn.fingerprint.expect("a whole card has its fingerprint") };
    let responded: CardState = decode(&done(card_write_by(&mut vault, &ben.key, verbs::CARD_RESPOND, &respond), &verbs::CARD_RESPOND).0);
    assert_eq!((responded.phase, responded.rows as usize), (CardPhase::Responded, lines.len() + 2));
}

#[test]
fn an_archive_by_another_holder_of_the_verb_is_refused_and_the_card_still_takes_a_part_a_patch_and_a_response_and_its_emitters_archive_ends_it() {
    let mut vault = vault();
    let turn = note(&mut vault, None, home(), "how fast shall we walk?");
    let lines = planner_lines();
    let archive = CardArgs { turn: turn.clone(), card: CARD.into() };
    // Ben holds the pack's verbs in the turn's room (a Member, by the preset) and is shown the turn.
    let ben = vault.let_in("Ben", Some(home()));
    // The Owner's card is being made. Ben's archive of it is refused and writes no row: the card still takes a part.
    emit(&mut vault, &turn, &lines[..2]);
    assert_eq!(refused(card_write_by(&mut vault, &ben.key, verbs::CARD_ARCHIVE, &archive)).word, pack_lens::words::NOT_THE_EMITTER);
    let states = emit(&mut vault, &turn, &lines[2..]);
    assert_eq!(states.last().map(|state| (state.phase, state.rows as usize)), Some((CardPhase::Active, lines.len())), "the refused archive wrote no row");
    // Whole, it is still not his to end: it takes a patch, and a response to the tree its reader saw.
    assert_eq!(refused(card_write_by(&mut vault, &ben.key, verbs::CARD_ARCHIVE, &archive)).word, pack_lens::words::NOT_THE_EMITTER);
    let patch = CardPatchArgs { turn: turn.clone(), card: CARD.into(), patch: serde_json::json!([{ "op": "replace", "path": "/$state/pace", "value": { "type": "token", "value": "brisk" } }]).to_string() };
    let patched: CardState = decode(&done(card_write(&mut vault, verbs::CARD_PATCH, &patch), &verbs::CARD_PATCH).0);
    assert_eq!((patched.phase, patched.rows as usize), (CardPhase::Active, lines.len() + 1));
    let drawn = read(&mut vault, &turn, String::new());
    let receipt = core_pack_api::base::fingerprint::Id::of(pack_lens::PURPOSE_REF, &[b"the act of a verb call"]);
    let respond = CardRespondArgs { turn: turn.clone(), card: CARD.into(), receipt, saw: drawn.fingerprint.expect("a whole card has its fingerprint") };
    let responded: CardState = decode(&done(card_write_by(&mut vault, &ben.key, verbs::CARD_RESPOND, &respond), &verbs::CARD_RESPOND).0);
    assert_eq!((responded.phase, responded.rows as usize), (CardPhase::Responded, lines.len() + 2));
    // The emitter's archive ends it: one row more, and no response after it.
    let archived: CardState = decode(&done(card_write(&mut vault, verbs::CARD_ARCHIVE, &archive), &verbs::CARD_ARCHIVE).0);
    assert_eq!((archived.phase, archived.rows as usize), (CardPhase::Archived, lines.len() + 3));
    assert_eq!(refused(card_write_by(&mut vault, &ben.key, verbs::CARD_RESPOND, &respond)).word, pack_lens::words::NO_SUCH);
    assert_eq!(read(&mut vault, &turn, String::new()).phase, CardPhase::Archived);

    // The rule names the EMITTER, not a role: a card Ben emits into a turn of his own is not the Owner's to archive.
    let his_turn = note(&mut vault, Some(ben.key.clone()), home(), "and what did Ben see?");
    let his = CardArgs { turn: his_turn.clone(), card: CARD.into() };
    for (index, line) in lines.iter().enumerate() {
        done(card_write_by(&mut vault, &ben.key, verbs::CARD_EMIT, &CardEmitArgs { turn: his_turn.clone(), segment: line.clone(), last: index + 1 == lines.len() }), &verbs::CARD_EMIT);
    }
    assert_eq!(refused(card_write(&mut vault, verbs::CARD_ARCHIVE, &his)).word, pack_lens::words::NOT_THE_EMITTER);
    let ended: CardState = decode(&done(card_write_by(&mut vault, &ben.key, verbs::CARD_ARCHIVE, &his), &verbs::CARD_ARCHIVE).0);
    assert_eq!((ended.phase, ended.rows as usize), (CardPhase::Archived, lines.len() + 1));
}

#[test]
fn a_response_on_a_made_up_receipt_does_not_shut_out_a_later_response() {
    let mut vault = vault();
    let turn = note(&mut vault, None, home(), "what happened this week?");
    emit(&mut vault, &turn, &card_lines("a summary of the week"));
    let saw = read(&mut vault, &turn, String::new()).fingerprint.expect("a whole card has its fingerprint");
    let ben = vault.let_in("Ben", Some(home()));
    // Nothing can check a receipt yet: Ben's made-up one is recorded as what he said, and the card stays open.
    let made_up = core_pack_api::base::fingerprint::Id::of(pack_lens::PURPOSE_REF, &[b"no act at all"]);
    let respond = |receipt| CardRespondArgs { turn: turn.clone(), card: CARD.into(), receipt, saw };
    let first: CardState = decode(&done(card_write_by(&mut vault, &ben.key, verbs::CARD_RESPOND, &respond(made_up)), &verbs::CARD_RESPOND).0);
    assert_eq!(first.phase, CardPhase::Responded);
    // The response of the person who really clicked is taken on the card's own checks.
    let real = core_pack_api::base::fingerprint::Id::of(pack_lens::PURPOSE_REF, &[b"the act of a verb call"]);
    let second: CardState = decode(&done(card_write(&mut vault, verbs::CARD_RESPOND, &respond(real)), &verbs::CARD_RESPOND).0);
    assert_eq!((second.phase, second.rows), (CardPhase::Responded, first.rows + 1));
    // A writer holds ONE response row of a card: a later response of the same writer replaces it, so responses
    // alone never fill the card's ceiling of rows.
    for again in [made_up, real] {
        let later: CardState = decode(&done(card_write(&mut vault, verbs::CARD_RESPOND, &respond(again)), &verbs::CARD_RESPOND).0);
        assert_eq!((later.phase, later.rows), (CardPhase::Responded, second.rows));
    }
    // The card's own checks still stand: a response that saw another tree is refused.
    let stale = CardRespondArgs { saw: made_up, ..respond(real) };
    assert_eq!(refused(card_write(&mut vault, verbs::CARD_RESPOND, &stale)).word, pack_lens::words::STALE_REF);
}

#[test]
fn erasing_a_turn_removes_its_cards() {
    let mut vault = vault();
    let turn = note(&mut vault, None, home(), "what happened this week?");
    let distinctive = "zanzibar-quince-lantern";
    emit(&mut vault, &turn, &card_lines(distinctive));
    // The card's words are stored before the erase, in the card's own table: the check below can see them.
    let before = vault.tables_holding(distinctive.as_bytes());
    assert!(before.iter().any(|table| table.starts_with(kinds::TABLE_CARD.as_str())), "the card's rows hold its words: {before:?}");
    vault.reopen();
    vault.erase(&turn, home());
    let after = vault.tables_holding(distinctive.as_bytes());
    assert!(after.is_empty(), "no stored row holds the card's words after its turn was erased: {after:?}");
    vault.reopen();
    assert_eq!(refused(vault.owner_answer(verbs::CARD_READ, &CardReadArgs { turn, card: CARD.into(), surface: String::new() }, home())).word, pack_lens::words::NO_SUCH);
}

#[test]
fn a_reader_who_is_not_shown_the_turn_is_not_shown_its_card() {
    use crate::pages;
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::scope::level;
    let mut vault = crate::set_up::vault_with_pages();
    // The turn is a sealed page of this world: the Owner is shown it, a member of the same world is not.
    let page: core_pack_api::base::fingerprint::Id = vault.owner(pages::WRITE, &pages::Page { name: "turn".into(), text: "a sealed question".into(), level: level::SEALED }, home());
    let turn = RowKey::by_id(TABLE_ENTITY, page);
    emit(&mut vault, &turn, &card_lines("a summary of the week"));
    assert_eq!(read(&mut vault, &turn, String::new()).phase, CardPhase::Active, "the Owner reads the card of the turn he is shown");
    // Ben holds the pack's verbs in this very world: nothing but the card's reader rule keeps the card from him.
    let ben = vault.let_in("Ben", Some(home()));
    let args = CardReadArgs { turn: turn.clone(), card: CARD.into(), surface: String::new() };
    assert_eq!(refused(vault.call_as(&ben.key, verbs::CARD_READ, &args, home())).word, pack_lens::words::NO_SUCH);
    // Nor can he add to it: a part that names a turn he is not shown is refused by Memory's own move.
    let part = CardEmitArgs { turn, segment: card_lines("his own words")[0].clone(), last: false };
    let his = vault.call(Some(ben.key), verbs::CARD_EMIT, ActInput { place: Some(home()), args: encoded(&part), ..ActInput::default() }, home());
    assert_eq!(refused(his).word.as_str(), "memory.source_not_shown", "a part for a turn he is not shown is refused by Memory's own move, not held");
    // In another world he holds no power here at all.
    let cara = vault.let_in("Cara", Some(crate::set_up::elsewhere()));
    assert_eq!(refused(vault.call_as(&cara.key, verbs::CARD_READ, &args, home())).word, core_grant::words::MISSING_POWER);
}

/// A card with a control bound to its `$state`: a choice of pace, set to `easy`.
fn planner_lines() -> Vec<String> {
    use pack_lens::wire::generated_ui::{GeneratedLens, GeneratedUiActionDeclaration, GeneratedUiActionTier, SelfUiBindableProperty, SelfUiBinding};
    use pack_lens::wire::self_ui::{SegmentedControl, SelfUiAction, SelfUiControl, SelfUiOption};
    use pack_lens::wire::wire_ids::{SelfUiActionId, SelfUiControlId, SelfUiOptionValue, SelfUiStateKey};
    let action = || SelfUiAction { command: SelfUiActionId::new("pace.set").expect("an action"), args: Vec::new() };
    let option = |value: &str| SelfUiOption { value: SelfUiOptionValue::new(value).expect("a value"), label: text(value) };
    let control = SegmentedControl { id: SelfUiControlId::new("pace").expect("an id"), label: text("Pace"), options: vec![option("easy"), option("brisk")], selected: None, action: action() };
    let mut pace = LensNode::with_fallback_text(LensAtomId::new("pace").expect("an id"), LensAtom::SelfUi(SelfUiControl::Segmented(control)), text("Pace"));
    pace.state_bindings = vec![SelfUiBinding { state_key: SelfUiStateKey::new("pace").expect("a key"), property: SelfUiBindableProperty::Selected }];
    let declared = GeneratedUiActionDeclaration { element_id: LensAtomId::new("pace").expect("an id"), action_id: SelfUiActionId::new("pace.set").expect("an action"), tier: GeneratedUiActionTier::Local, action: action() };
    let state = serde_json::from_value(serde_json::json!({ "pace": { "type": "token", "value": "easy" } })).expect("a state");
    let lens = GeneratedLens::new(section("root", "Walk", vec![pace])).expect("a tree");
    GeneratedUiCard::interactive(LensRenderId::new(CARD).expect("an id"), lens, vec![declared], state).expect("a card with state").json_lines().expect("segments")
}

#[test]
fn a_patch_is_typed_against_the_cards_own_state_and_a_patch_that_does_not_fit_is_refused_and_writes_no_row() {
    let mut vault = vault();
    let turn = note(&mut vault, None, home(), "how fast shall we walk?");
    let lines = planner_lines();
    let patch = |value: serde_json::Value, key: &str| CardPatchArgs { turn: turn.clone(), card: CARD.into(), patch: serde_json::json!([{ "op": "replace", "path": format!("/$state/{key}"), "value": value }]).to_string() };
    let brisk = serde_json::json!({ "type": "token", "value": "brisk" });
    // A card that is not whole has no state to patch yet.
    emit(&mut vault, &turn, &lines[..1]);
    assert_eq!(refused(card_write(&mut vault, verbs::CARD_PATCH, &patch(brisk.clone(), "pace"))).word, pack_lens::words::NO_SUCH);
    let rest: Vec<CardState> = lines[1..].iter().enumerate().map(|(index, line)| decode(&done(card_write(&mut vault, verbs::CARD_EMIT, &CardEmitArgs { turn: turn.clone(), segment: line.clone(), last: index + 2 == lines.len() }), &verbs::CARD_EMIT).0)).collect();
    assert_eq!(rest.last().map(|state| state.phase), Some(CardPhase::Active));
    let state_of = |vault: &mut Vault| serde_json::from_str::<serde_json::Value>(&read(vault, &turn, String::new()).render).expect("a render")["$state"].clone();
    assert_eq!(state_of(&mut vault)["pace"]["value"], "easy");
    // A key the card does not declare, and a value of another type: refused, and the card has no row more.
    for unfit in [patch(brisk.clone(), "speed"), patch(serde_json::json!({ "type": "bool", "value": true }), "pace")] {
        assert_eq!(refused(card_write(&mut vault, verbs::CARD_PATCH, &unfit)).word, pack_lens::words::TREE_REFUSED);
    }
    let patched: CardState = decode(&done(card_write(&mut vault, verbs::CARD_PATCH, &patch(brisk, "pace")), &verbs::CARD_PATCH).0);
    assert_eq!((patched.phase, patched.rows as usize), (CardPhase::Active, lines.len() + 1), "the two refused patches wrote no row");
    assert_eq!(state_of(&mut vault)["pace"]["value"], "brisk");
}
