//! End-to-end tests through the running `oneiron` program with linked packs for
//! `a-pack-holding-held-rows-is-removed-by-its-undo`:
//! - H4: a pack holding held rows (`lens`, `lensadopt`, `savedquery`) is removed by `pack.remove`,
//!   its install's declared undo, leaving `pack.catalogue` shared and in state `Removed`.
//! - H1: a removal hands nothing of any held row in its answer or receipts.
//! - H2 / H3: an act that reads a held row's content and rewrites a standing shared row is still
//!   refused with `gate.held_floor_narrows_shared_row`, leaving the shared row untouched.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, claim_of_key};
use core_pack_api::rows::store::RowKey;
use pack_lens::forms::{CardEmitArgs, CardPhase, CardState};
use pack_lens::wire::atom::{
    LensAtom, LensNode, LensText, LensTextSpan, SectionAtom, TextBlockAtom,
};
use pack_lens::wire::generated_ui::GeneratedUiCard;
use pack_lens::wire::wire_ids::{LensAtomId, LensRenderId};
use pack_lens_adoption::forms::{IntentArgs, IntentSaved, Slot};
use pack_saved_query::forms::{EvaluateAnswer, EvaluateArgs, Matcher, PutAnswer, PutArgs};
use proofs_host::program::{Home, note, read, wait_for, with, word};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn decode_raw<T: DeserializeOwned>(result: &Value) -> T {
    let raw = result["output_raw"]
        .as_str()
        .unwrap_or_else(|| panic!("expected output_raw in {result}"));
    let bytes = hex::decode_vec(raw).expect("valid hex output_raw");
    postcard::from_bytes(&bytes).expect("postcard output decodes")
}

fn private_note(home: &Home, title: &str, words: &str) -> (Id, RowKey) {
    let args = with(
        &note("plan", title, words, &[]),
        json!({"source": "Observed", "overrides": {"level": "writer_only"}}),
    );
    let created = home.owner("notes.create", args);
    let id: Id = read(&created["note"]);
    (id, RowKey::by_id(TABLE_ENTITY, id))
}

fn emit_held_card(home: &Home, turn: &RowKey, card_id: &str, secret_text: &str) {
    let title = LensText::new("Held card").expect("card title");
    let body = LensText::new(secret_text).expect("card body");
    let leaf = LensNode::with_fallback_text(
        LensAtomId::new("secret_leaf").expect("atom id"),
        LensAtom::TextBlock(TextBlockAtom {
            spans: vec![LensTextSpan::Literal(body.clone())],
        }),
        body,
    );
    let mut root = LensNode::with_fallback_text(
        LensAtomId::new("root").expect("root id"),
        LensAtom::DossierSection(SectionAtom {
            title: title.clone(),
            lines: Vec::new(),
        }),
        title,
    );
    root.children = vec![leaf];
    let card = GeneratedUiCard::card(LensRenderId::new(card_id).expect("card id"), root)
        .expect("card of closed set");
    let lines = card.json_lines().expect("card segments");
    let mut last_state = None;
    for (idx, segment) in lines.iter().enumerate() {
        let emitted = home.owner_raw(
            &home.place,
            "lens.card.emit",
            &CardEmitArgs {
                turn: turn.clone(),
                segment: segment.clone(),
                last: idx + 1 == lines.len(),
            },
        );
        let state: CardState = decode_raw(&emitted);
        assert_eq!(
            state.rows,
            (idx + 1) as u32,
            "emitted card segment {idx} row count: {state:?}"
        );
        last_state = Some(state);
    }
    assert_eq!(
        last_state.expect("card emits at least one segment").phase,
        CardPhase::Active,
        "emitted held card reaches Active phase"
    );
}

fn save_lensadopt_intent(home: &Home, text: &str) {
    let saved_res = home.owner_raw(
        &home.place,
        "lensadopt.intent.save",
        &IntentArgs {
            slot: Slot {
                pack: Name::new("notes"),
                view: "inbox".into(),
            },
            text: text.into(),
        },
    );
    let saved: IntentSaved = decode_raw(&saved_res);
    assert!(
        saved.intent.as_bytes().iter().any(|&b| b != 0),
        "lensadopt intent id must be non-zero: {saved:?}"
    );
}

fn put_and_evaluate_savedquery(home: &Home, held_note_id: Id) {
    let put_res = home.owner_raw(
        &home.place,
        "savedquery.put",
        &PutArgs {
            query: None,
            seen_version: 0,
            label: "held notes".into(),
            entity_kind: Name::new("notes.private_note"),
            filter: r#"{"op":"all","terms":[]}"#.into(),
            matcher: Matcher::Hard {
                expression: r#"{"op":"all","terms":[]}"#.into(),
            },
        },
    );
    let put: PutAnswer = decode_raw(&put_res);
    let eval_res = home.owner_raw(
        &home.place,
        "savedquery.evaluate",
        &EvaluateArgs {
            query: put.query,
            version: put.version,
            entity: Some(held_note_id),
            after: None,
        },
    );
    let eval: EvaluateAnswer = decode_raw(&eval_res);
    assert_eq!(eval.written, 1, "savedquery wrote a held verdict: {eval:?}");
}

fn catalogue_state(home: &Home, pack: &str) -> String {
    let catalogue = home.owner("pack.list_catalogue", Value::Null);
    catalogue["packs"]
        .as_array()
        .expect("catalogue packs")
        .iter()
        .find(|entry| entry["name"] == pack)
        .unwrap_or_else(|| panic!("pack {pack} in catalogue: {catalogue}"))["state"]
        .as_str()
        .expect("pack state")
        .to_owned()
}

fn wait_pack_active(home: &Home, pack: &str, verb: &str) {
    wait_for(&format!("{pack} active with {verb}"), || {
        if catalogue_state(home, pack) != "Active" {
            return None;
        }
        let verbs = home.owner("pack.list_verbs", Value::Null);
        verbs
            .as_array()?
            .iter()
            .any(|v| v["name"] == verb)
            .then_some(())
    });
}

fn remove_pack(home: &Home, pack: &str) -> Value {
    home.owner_act(&Value::Null, "pack.remove", json!(pack))
}

#[test]
fn a_lens_pack_holding_held_rows_is_removed_right_after_its_install() {
    let home = Home::with(&["notes"]);
    home.plans();
    home.install("lens");
    wait_pack_active(&home, "lens", "lens.card.emit");

    let (_, held_key) = private_note(&home, "Owner private note", "held note in memory.entity");
    emit_held_card(&home, &held_key, "held-lens-card", "held card body");

    let removed = remove_pack(&home, "lens");
    assert_eq!(removed["answer"], "done", "{removed}");
    let answer: core_gate::core_body::part_a::pack::CatalogueAnswer = decode_raw(&removed);
    assert_eq!(
        answer.row.as_ref().expect("removed catalogue row").state,
        core_pack::PackState::Removed
    );
    assert_eq!(catalogue_state(&home, "lens"), "Removed");
}

#[test]
fn every_linked_pack_that_holds_held_rows_is_removed_by_its_undo() {
    let home = Home::with(&["notes", "lens", "lensadopt", "savedquery"]);
    home.plans();

    let (held_id, held_key) = private_note(&home, "Held entry", "private diary entry for packs");
    emit_held_card(&home, &held_key, "held-card-all", "held lens card");
    save_lensadopt_intent(&home, "Keep urgent notes at the top of the inbox.");
    put_and_evaluate_savedquery(&home, held_id);

    for pack in ["lens", "lensadopt", "savedquery"] {
        assert_eq!(
            catalogue_state(&home, pack),
            "Active",
            "{pack} active first"
        );
        let removed = remove_pack(&home, pack);
        assert_eq!(removed["answer"], "done", "remove {pack}: {removed}");
        let answer: core_gate::core_body::part_a::pack::CatalogueAnswer = decode_raw(&removed);
        assert_eq!(
            answer.row.as_ref().expect("removed catalogue row").state,
            core_pack::PackState::Removed,
            "remove {pack}: {answer:?}"
        );
        assert_eq!(
            catalogue_state(&home, pack),
            "Removed",
            "{pack} removed in catalogue"
        );
    }
}

#[test]
fn a_removal_hands_nothing_of_a_held_row_it_drops() {
    const TITLE_SECRET: &str = "citadel-held-title-7319";
    const BODY_SECRET: &str = "obsidian-held-diary-4826";
    const CARD_SECRET: &str = "vermilion-held-card-9053";

    let home = Home::with(&["notes", "lens", "savedquery"]);
    home.plans();
    let (held_id, held_key) = private_note(&home, TITLE_SECRET, BODY_SECRET);
    emit_held_card(&home, &held_key, "secret-card", CARD_SECRET);
    put_and_evaluate_savedquery(&home, held_id);

    let lens_removed = remove_pack(&home, "lens");
    let lens_answer: core_gate::core_body::part_a::pack::CatalogueAnswer =
        decode_raw(&lens_removed);
    assert_eq!(
        lens_answer
            .row
            .as_ref()
            .expect("removed lens catalogue row")
            .state,
        core_pack::PackState::Removed
    );
    let query_removed = remove_pack(&home, "savedquery");
    let query_answer: core_gate::core_body::part_a::pack::CatalogueAnswer =
        decode_raw(&query_removed);
    assert_eq!(
        query_answer
            .row
            .as_ref()
            .expect("removed savedquery catalogue row")
            .state,
        core_pack::PackState::Removed
    );
    let receipts = home.owner_act(
        &Value::Null,
        "vault.receipts",
        json!({
            "from": 0,
            "to": 9_999_999_999_999u64,
            "order": "newest",
            "size": 100,
        }),
    );
    let catalogue = home.owner("pack.list_catalogue", Value::Null);

    let mut inspected = String::new();
    for val in [&lens_removed, &query_removed, &receipts, &catalogue] {
        inspected.push_str(&val.to_string());
        if let Some(raw_hex) = val["output_raw"].as_str()
            && let Some(bytes) = hex::decode_vec(raw_hex)
        {
            inspected.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    for secret in [TITLE_SECRET, BODY_SECRET, CARD_SECRET] {
        assert!(
            !inspected.contains(secret),
            "held row content `{secret}` leaked into removal answer, receipts or catalogue"
        );
    }

    // Catalogue stayed shared (another member reads it), while held content stays hidden from her.
    let bea = home.seat("bea");
    home.member(&bea);
    let bea_catalogue = home.by(&bea, "pack.list_catalogue", Value::Null);
    for pack in ["lens", "savedquery"] {
        let bea_entry = bea_catalogue["packs"]
            .as_array()
            .expect("bea sees catalogue packs")
            .iter()
            .find(|entry| entry["name"] == pack)
            .unwrap_or_else(|| panic!("bea sees removed {pack} entry: {bea_catalogue}"));
        assert_eq!(bea_entry["state"], "Removed", "bea sees {pack} removed");
    }
    let bea_found = home.by(
        &bea,
        "notes.find",
        json!({"words": BODY_SECRET, "kind": null, "count": 10}),
    );
    assert!(
        bea_found.as_array().is_some_and(Vec::is_empty),
        "held note stays hidden from another member: {bea_found}"
    );
}

#[test]
fn an_act_that_reads_a_held_row_and_rewrites_a_shared_row_is_still_refused() {
    let home = Home::with(&["notes"]);
    home.plans();

    let shared = home.note("plan", "Public Charter", "Shared charter text", &[]);
    let shared_id: Id = read(&shared["note"]);
    let (_, held_key) = private_note(&home, "Private Diary", "Secret held words");

    let old_claim = home.owner(
        "memory.state_claim",
        json!({
            "kind": "memory.claim",
            "subject": EntityId(shared_id),
            "predicate": "garden.status",
            "value": "open",
            "holds": {"from": null, "until": null},
            "source": "UserStated",
            "stake": "Ordinary",
            "level": 0,
            "written_from": [],
            "origin": b"shared-claim-1".to_vec(),
        }),
    );
    let old_claim_key: RowKey = read(&old_claim);
    let (_, old_claim_id) = claim_of_key(&old_claim_key).expect("claim RowKey carries ClaimId");

    // Superseding the standing shared claim while reading the held row via `written_from` must be
    // refused by D3 (`gate.held_floor_narrows_shared_row`).
    let answer = home.ask(
        "call",
        json!({
            "verb": "memory.supersede_claim",
            "place": &home.place,
            "call": "supersede-shared-from-held",
            "args": {
                "old": old_claim_id,
                "claim": {
                    "kind": "memory.claim",
                    "subject": EntityId(shared_id),
                    "predicate": "garden.status",
                    "value": "narrowed-attempt",
                    "holds": {"from": null, "until": null},
                    "source": "UserStated",
                    "stake": "Ordinary",
                    "level": 0,
                    "written_from": [held_key],
                    "origin": b"shared-claim-2".to_vec(),
                }
            }
        }),
    );
    assert_eq!(
        word(&answer),
        core_gate::commit::words::HELD_FLOOR_NARROWS_SHARED_ROW.as_str(),
        "expected D3 refusal, got: {answer}"
    );

    // H2: the standing shared claim is untouched and still readable by another member.
    let bea = home.seat("bea");
    home.member(&bea);
    let standing = home.by(&bea, "memory.read_row", old_claim);
    assert!(
        !standing.is_null(),
        "shared claim stays readable by another member after D3 refusal: {standing}"
    );
}
