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
use pack_lens::{verbs};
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
    vault.owner(
        verbs::CARD_READ,
        &CardReadArgs {
            turn: turn.clone(),
            card: CARD.into(),
            surface,
            if_none_match: None,
        },
        home(),
    )
}

#[test]
fn card_etag_tracks_the_surface_that_drew_it() {
    let mut v = vault();
    let turn = note(&mut v, None, home(), "This week");
    emit(&mut v, &turn, &card_lines("a summary"));
    let whole = read(&mut v, &turn, String::new());
    let mut ask = CardReadArgs {
        turn,
        card: CARD.into(),
        surface: String::new(),
        if_none_match: Some(whole.etag.expect("card ETag")),
    };
    let hit: CardRead = v.owner(verbs::CARD_READ, &ask, home());
    assert_eq!(hit.not_modified, Some(true));
    assert!(hit.render.is_empty());
    ask.surface = serde_json::to_string(&GeneratedUiSurfaceCapabilities::text_only()).unwrap();
    let lowered: CardRead = v.owner(verbs::CARD_READ, &ask, home());
    assert_ne!(lowered.etag, ask.if_none_match);
    assert!(lowered.render.contains(FALLBACK));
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
    let receipt_word = |vault: &mut Vault, surface: String| {
        done(
            vault.owner_answer(
                verbs::CARD_READ,
                &CardReadArgs {
                    turn: turn.clone(),
                    card: CARD.into(),
                    surface,
                    if_none_match: None,
                },
                home(),
            ),
            &verbs::CARD_READ,
        )
        .1
        .word
    };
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
    let rest = emit(&mut vault, &turn, &lines[1..]);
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

#[test]
fn card_patch_refuses_value_outside_bound_control_domain() {
    let mut vault = vault();
    let turn = note(&mut vault, None, home(), "how fast shall we walk?");
    let lines = planner_lines();
    emit(&mut vault, &turn, &lines);
    let patch_args = |ops: serde_json::Value| CardPatchArgs {
        turn: turn.clone(),
        card: CARD.into(),
        patch: ops.to_string(),
    };
    let state_of = |vault: &mut Vault| {
        serde_json::from_str::<serde_json::Value>(&read(vault, &turn, String::new()).render)
            .expect("a render")["$state"]
            .clone()
    };
    // Same-type token value outside the segmented control's declared options is refused.
    let out_of_domain = patch_args(serde_json::json!([{
        "op": "replace",
        "path": "/$state/pace",
        "value": { "type": "token", "value": "sprint" }
    }]));
    assert_eq!(
        refused(card_write(&mut vault, verbs::CARD_PATCH, &out_of_domain)).word,
        pack_lens::words::TREE_REFUSED
    );
    // Removing a bound key is also refused.
    let remove_bound = patch_args(serde_json::json!([{
        "op": "remove",
        "path": "/$state/pace"
    }]));
    assert_eq!(
        refused(card_write(&mut vault, verbs::CARD_PATCH, &remove_bound)).word,
        pack_lens::words::TREE_REFUSED
    );
    assert_eq!(state_of(&mut vault)["pace"]["value"], "easy");
    // Neither refused patch wrote a row: a valid patch lands as the single added row.
    let valid = patch_args(serde_json::json!([{
        "op": "replace",
        "path": "/$state/pace",
        "value": { "type": "token", "value": "brisk" }
    }]));
    let patched: CardState = decode(
        &done(card_write(&mut vault, verbs::CARD_PATCH, &valid), &verbs::CARD_PATCH).0,
    );
    assert_eq!((patched.phase, patched.rows as usize), (CardPhase::Active, lines.len() + 1));
    assert_eq!(state_of(&mut vault)["pace"]["value"], "brisk");
}

#[test]
fn card_patch_allows_readding_removed_declared_key() {
    use pack_lens::wire::generated_ui::{
        GeneratedLens, GeneratedUiActionDeclaration, GeneratedUiActionTier,
        SelfUiBindableProperty, SelfUiBinding,
    };
    use pack_lens::wire::self_ui::{SegmentedControl, SelfUiAction, SelfUiControl, SelfUiOption};
    use pack_lens::wire::wire_ids::{
        SelfUiActionId, SelfUiControlId, SelfUiOptionValue, SelfUiStateKey,
    };
    let action = || SelfUiAction {
        command: SelfUiActionId::new("pace.set").expect("an action"),
        args: Vec::new(),
    };
    let option = |v: &str| SelfUiOption {
        value: SelfUiOptionValue::new(v).expect("a value"),
        label: text(v),
    };
    let control = SegmentedControl {
        id: SelfUiControlId::new("pace").expect("an id"),
        label: text("Pace"),
        options: vec![option("easy"), option("brisk")],
        selected: None,
        action: action(),
    };
    let mut pace = LensNode::with_fallback_text(
        LensAtomId::new("pace").expect("an id"),
        LensAtom::SelfUi(SelfUiControl::Segmented(control)),
        text("Pace"),
    );
    pace.state_bindings = vec![SelfUiBinding {
        state_key: SelfUiStateKey::new("pace").expect("a key"),
        property: SelfUiBindableProperty::Selected,
    }];
    let declared = GeneratedUiActionDeclaration {
        element_id: LensAtomId::new("pace").expect("an id"),
        action_id: SelfUiActionId::new("pace.set").expect("an action"),
        tier: GeneratedUiActionTier::Local,
        action: action(),
    };
    let state = serde_json::from_value(serde_json::json!({
        "pace": { "type": "token", "value": "easy" },
        "note": { "type": "text", "value": "draft" }
    }))
    .expect("a state");
    let lens = GeneratedLens::new(section("root", "Walk", vec![pace])).expect("a tree");
    let lines = GeneratedUiCard::interactive(
        LensRenderId::new(CARD).expect("an id"),
        lens,
        vec![declared],
        state,
    )
    .expect("a card with state")
    .json_lines()
    .expect("segments");

    let mut vault = vault();
    let turn = note(&mut vault, None, home(), "walk notes");
    emit(&mut vault, &turn, &lines);
    let patch_args = |ops: serde_json::Value| CardPatchArgs {
        turn: turn.clone(),
        card: CARD.into(),
        patch: ops.to_string(),
    };
    let state_of = |vault: &mut Vault| {
        serde_json::from_str::<serde_json::Value>(&read(vault, &turn, String::new()).render)
            .expect("a render")["$state"]
            .clone()
    };

    let remove = patch_args(serde_json::json!([{
        "op": "remove",
        "path": "/$state/note"
    }]));
    let removed: CardState = decode(
        &done(card_write(&mut vault, verbs::CARD_PATCH, &remove), &verbs::CARD_PATCH).0,
    );
    assert_eq!((removed.phase, removed.rows as usize), (CardPhase::Active, lines.len() + 1));
    assert!(state_of(&mut vault).get("note").is_none());

    // Declared type schema still holds after removal: re-adding with another type is refused.
    let wrong_type = patch_args(serde_json::json!([{
        "op": "add",
        "path": "/$state/note",
        "value": { "type": "bool", "value": true }
    }]));
    assert_eq!(
        refused(card_write(&mut vault, verbs::CARD_PATCH, &wrong_type)).word,
        pack_lens::words::TREE_REFUSED
    );

    // Re-adding the removed declared key with its declared type succeeds on admission and replay.
    let readd = patch_args(serde_json::json!([{
        "op": "add",
        "path": "/$state/note",
        "value": { "type": "text", "value": "restored" }
    }]));
    let readded: CardState = decode(
        &done(card_write(&mut vault, verbs::CARD_PATCH, &readd), &verbs::CARD_PATCH).0,
    );
    assert_eq!((readded.phase, readded.rows as usize), (CardPhase::Active, lines.len() + 2));
    let after = state_of(&mut vault);
    assert_eq!(after["note"]["value"], "restored");
    assert_eq!(after["pace"]["value"], "easy");
}
