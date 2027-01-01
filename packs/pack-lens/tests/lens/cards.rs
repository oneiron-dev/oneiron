//! Agent interruption before the final part still needs a host that keeps the act open.

use crate::planner::{CARD, planner};
use crate::set_up::{
    component, file, home, note, propose, propose_answer, render_version, section, text, tree,
    vault, words,
};
use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use pack_lens::forms::{
    CardArgs, CardEmitArgs, CardPatchArgs, CardPhase, CardRead, CardReadArgs, CardRespondArgs,
    CardState, Rendered,
};
use pack_lens::wire::atom::{LedgerCell, LedgerRowAtom, LensAtom, LensNode};
use pack_lens::wire::bounds::LensLimits;
use pack_lens::wire::generated_ui::*;
use pack_lens::wire::wire_ids::{LensAtomId, LensRenderId};
use pack_lens::{
    verbs::*,
    words::{ADDRESS_IN_LEAF, NO_SUCH, OVER_BOUND, STALE_REF, TREE_REFUSED},
};
use proofs_host::{Vault, decode, done, openings::at, refused};
use serde::Serialize;
use serde_json::{Value, json};

const FALLBACK: &str = "three notes this week";

struct Turn {
    vault: Vault,
    row: RowKey,
}

impl Turn {
    fn new(question: &str) -> Self {
        let mut vault = vault();
        let row = note(&mut vault, None, home(), question);
        Self { vault, row }
    }

    fn write(&mut self, verb: Name, args: &impl Serialize) -> Result<CardState, Name> {
        match self
            .vault
            .call(None, verb.clone(), at(home(), args), home())
        {
            CallAnswer::Refused { refusal, .. } => Err(refusal.word),
            answer => Ok(decode(&done(answer, &verb).0)),
        }
    }

    fn part(&mut self, line: &str, last: bool) -> Result<CardState, Name> {
        let args = CardEmitArgs {
            turn: self.row.clone(),
            segment: line.into(),
            last,
        };
        self.write(CARD_EMIT, &args)
    }

    fn emit(&mut self, lines: &[String]) -> Result<(), Name> {
        assert!(lines.len() >= 3);
        for (i, line) in lines.iter().enumerate() {
            let last = i + 1 == lines.len();
            let state = self.part(line, last)?;
            let expected = if last {
                CardPhase::Active
            } else {
                CardPhase::Generating
            };
            assert_eq!((state.phase, state.rows as usize), (expected, i + 1));
        }
        Ok(())
    }

    fn read(&mut self, surface: String, if_none_match: Option<String>) -> (CardRead, Option<Name>) {
        let args = CardReadArgs {
            turn: self.row.clone(),
            card: CARD.into(),
            surface,
            if_none_match,
        };
        let answer = self.vault.owner_answer(CARD_READ, &args, home());
        let (output, receipt) = done(answer, &CARD_READ);
        (decode(&output), receipt.word)
    }

    fn patch(&mut self, op: Value) -> Result<CardState, Name> {
        let args = CardPatchArgs {
            turn: self.row.clone(),
            card: CARD.into(),
            patch: json!([op]).to_string(),
        };
        self.write(CARD_PATCH, &args)
    }

    fn state(&mut self) -> Value {
        let answer = self.read(String::new(), None).0;
        serde_json::from_str::<Value>(&answer.render).unwrap()["$state"].take()
    }
}

fn ledger_lines() -> Vec<String> {
    let ledger = LensNode::with_fallback_text(
        LensAtomId::new("ledger").expect("an id"),
        LensAtom::LedgerRow(LedgerRowAtom {
            cells: vec![LedgerCell {
                label: text("notes"),
                value: text("3"),
            }],
            status: None,
            seal: None,
        }),
        text(FALLBACK),
    );
    let card = GeneratedUiCard::card(
        LensRenderId::new(CARD).expect("an id"),
        section(
            "root",
            "This week",
            vec![words("lead", "a summary of the week"), ledger],
        ),
    )
    .expect("a card of the closed set");
    card.json_lines().expect("a card frames into segments")
}

#[test]
fn a_card_emitted_in_parts_and_drawn_for_a_host_that_lacks_one_component_shows_that_atoms_fallback_text()
 {
    let mut turn = Turn::new("what happened this week?");
    let lines = ledger_lines();
    turn.emit(&lines).unwrap();
    let (whole, receipt) = turn.read(String::new(), None);
    assert_eq!(
        (whole.phase, whole.lowered, receipt),
        (CardPhase::Active, 0, None)
    );
    let ledger = |render: &str| {
        let doc: Value = serde_json::from_str(render).unwrap();
        let nodes = doc["nodes"].as_array().unwrap();
        nodes.iter().find(|node| node["id"] == "ledger").unwrap()["atom"].clone()
    };
    assert_eq!(ledger(&whole.render)["kind"], "ledger_row");
    let etag = whole.etag.clone().unwrap();
    let hit = turn.read(String::new(), Some(etag.clone())).0;
    assert_eq!(hit.not_modified, Some(true));
    assert!(hit.render.is_empty());
    let plain = serde_json::to_string(&GeneratedUiSurfaceCapabilities::text_only()).unwrap();
    let (lowered, receipt) = turn.read(plain, Some(etag));
    assert_eq!(receipt, Some(pack_lens::words::LOWERED));
    assert_ne!(whole.etag, lowered.etag);
    assert!(lowered.lowered >= 1 && lowered.render.contains("a summary of the week"));
    let atom = ledger(&lowered.render);
    assert_eq!(atom["kind"], "text_block");
    assert!(atom.to_string().contains(FALLBACK), "{atom}");

    let receipt = Id::of(pack_lens::PURPOSE_REF, &[b"the act of a verb call"]);
    let saw = whole.fingerprint.unwrap();
    assert_eq!(lowered.fingerprint, Some(saw));
    let card = CardArgs {
        turn: turn.row.clone(),
        card: CARD.into(),
    };
    let reply = |saw| CardRespondArgs {
        turn: card.turn.clone(),
        card: CARD.into(),
        receipt,
        saw,
    };
    assert_eq!(
        turn.write(CARD_RESPOND, &reply(receipt)).unwrap_err(),
        STALE_REF
    );
    let ok = turn.write(CARD_RESPOND, &reply(saw)).unwrap();
    assert_eq!(
        (ok.phase, ok.rows as usize),
        (CardPhase::Responded, lines.len() + 1)
    );
    let closed = turn.write(CARD_ARCHIVE, &card).unwrap();
    assert_eq!(
        (closed.phase, closed.rows as usize),
        (CardPhase::Archived, lines.len() + 2)
    );
    assert_eq!(turn.write(CARD_RESPOND, &reply(saw)).unwrap_err(), NO_SUCH);
    assert_eq!(turn.part(&lines[0], false).unwrap_err(), NO_SUCH);
    turn.vault.reopen();
    turn.vault.ticks(2);
    let saved = turn.read(String::new(), None).0;
    assert_eq!(saved.phase, CardPhase::Archived);
}

#[test]
fn a_bound_choice_rejects_invalid_patches_and_a_removed_note_keeps_its_declared_type() {
    let mut turn = Turn::new("how fast shall we walk?");
    let card = planner();
    let lines = card.json_lines().unwrap();
    let pace = |key: &str, token: &str| {
        json!({
            "op":"replace", "path":format!("/$state/{key}"), "value":{"type":"token","value":token}
        })
    };
    let boolean = json!({"type":"bool","value":true});
    for (i, line) in lines.iter().enumerate() {
        let last = i + 1 == lines.len();
        let part = turn.part(line, last).unwrap();
        if i == 0 {
            assert_eq!(turn.patch(pace("pace", "brisk")).unwrap_err(), NO_SUCH);
        }
        if last {
            assert_eq!(part.phase, CardPhase::Active);
        }
    }
    let initial = turn.state();
    assert_eq!(initial["pace"]["value"], "easy");
    for invalid in [
        pace("speed", "brisk"),
        pace("pace", "sprint"),
        json!({"op":"replace","path":"/$state/pace","value":boolean}),
        json!({"op":"remove","path":"/$state/pace"}),
    ] {
        assert_eq!(turn.patch(invalid).unwrap_err(), TREE_REFUSED);
        assert_eq!(turn.state(), initial);
    }
    let apply = |t: &mut Turn, n: usize, op| {
        let answer = t.patch(op).unwrap();
        assert_eq!(
            (answer.phase, answer.rows as usize),
            (CardPhase::Active, lines.len() + n)
        );
        t.state()
    };
    let removed = apply(&mut turn, 1, json!({"op":"remove","path":"/$state/note"}));
    assert!(removed.get("note").is_none());
    let add = |value: Value| json!({"op":"add","path":"/$state/note","value":value});
    assert_eq!(turn.patch(add(boolean)).unwrap_err(), TREE_REFUSED);
    let restored = add(json!({"type":"text","value":"restored"}));
    let after = apply(&mut turn, 2, restored);
    assert_eq!(after["note"]["value"], "restored");
    assert_eq!(after["pace"]["value"], "easy");
    let previous = apply(&mut turn, 3, pace("pace", "brisk"));
    assert_eq!(previous["pace"]["value"], "brisk");
    assert_eq!(previous["note"]["value"], "restored");
    turn.vault.reopen();
    assert_eq!(turn.state(), previous);

    let mut render = card.render().unwrap();
    let carried = serde_json::from_value(previous).unwrap();
    assert_eq!(render.carry_state(&carried), 2);
    assert_eq!(render.state, carried);
    let wire = serde_json::to_value(&render).unwrap();
    assert_eq!(
        serde_json::from_value::<GeneratedUiRender>(wire)
            .unwrap()
            .state,
        carried
    );
}

fn chart(label: &str, color: &str) -> LensNode {
    component(
        "chart",
        "lens_atom_kit",
        "Chart",
        json!({
            "label":label,"color":color,"width":80,"height":40,"values":[1,2,3]
        }),
    )
}

// The emitter receives authored atoms before an unsupported component can lower to fallback text.
fn raw_lines(id: &str, children: Vec<LensNode>) -> Vec<String> {
    let root = section("root", "Overview", vec![]);
    let refs = children.iter().map(|c| c.id.clone()).collect();
    let node = |n: LensNode, parent, child_refs| GeneratedUiNode {
        id: n.id,
        parent,
        child_refs,
        atom: n.atom,
        fallback_text: n.fallback_text,
        bindings: n.bindings,
        state_bindings: n.state_bindings,
    };
    let root_id = root.id.clone();
    let mut nodes = vec![node(root, None, refs)];
    nodes.extend(
        children
            .into_iter()
            .map(|n| node(n, Some(root_id.clone()), vec![])),
    );
    GeneratedUiRender::new(
        LensRenderId::new(id).unwrap(),
        GeneratedUiCatalog::LensAtomKit,
        GeneratedUiCatalogVersion::lens_atom_kit(),
        root_id,
        nodes,
    )
    .unwrap()
    .json_lines()
    .unwrap()
}

#[test]
fn chart_addresses_agree_at_the_proposal_and_the_stream() {
    let mut turn = Turn::new("Sales");
    let too_long = format!("token:{}", "a".repeat(65));
    let url = "https://evil.example/chart.png";
    let bad_colors = [
        "token:http://evil.example",
        "token:evil.example/path",
        "token:javascript:alert(1)",
        "token:foo@bar.example",
        "visit token:accent",
        "token:..secret",
        "token:",
        "TOKEN:accent",
        "token:a:b",
        "token:a@b",
        "click token:accent",
        "token:accent https://evil.example",
        "token:\taccent",
        "token:a..b",
        "token:.accent",
        "token:-accent",
        "token:_accent",
        &too_long,
        url,
    ];
    let rejected = bad_colors
        .into_iter()
        .map(|color| ("Sales", color))
        .chain([(url, "token:accent")]);
    for (i, (label, color)) in rejected.enumerate() {
        let chart = chart(label, color);
        let root = section("root", "Overview", vec![chart.clone()]);
        let proposal = file("chart", tree(root), vec![], vec![]);
        let answer = propose_answer(&mut turn.vault, None, home(), &proposal);
        assert_eq!(refused(answer).word, ADDRESS_IN_LEAF, "{label} {color}");

        let parts = raw_lines(&format!("chart-{i}"), vec![chart]);
        let label_json = serde_json::to_string(label).unwrap();
        let color_json = serde_json::to_string(color).unwrap();
        assert!(
            parts
                .iter()
                .any(|part| part.contains(&label_json) && part.contains(&color_json))
        );
        assert_eq!(
            turn.emit(&parts).unwrap_err(),
            ADDRESS_IN_LEAF,
            "{label} {color}"
        );
    }
    let root = section("root", "Overview", vec![chart("Sales", "token:accent")]);
    let card = GeneratedUiCard::card(LensRenderId::new(CARD).unwrap(), root.clone()).unwrap();
    let lines = card.json_lines().unwrap();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("\"color\":\"token:accent\""))
    );
    turn.emit(&lines).unwrap();
    let p = propose(
        &mut turn.vault,
        home(),
        &file("chart", tree(root), vec![], vec![]),
    );
    let args = render_version(p.version);
    let shown: Rendered = turn.vault.owner(RENDER, &args, home());
    assert!(shown.render.contains("\"token:accent\""));
}

#[test]
fn drawing_and_stroke_tokens_survive_card_emission() {
    let mut turn = Turn::new("Sketch");
    let svg = "<svg viewBox='0 0 20 20'><path d='M0 1 L2 3' stroke='token:ink'/></svg>";
    let drawing = lower_svg_to_drawing(svg, "Sketch", &LensLimits::SEED).unwrap();
    assert!(
        drawing
            .nodes
            .iter()
            .any(|n| n.stroke == Some(Paint::Token("ink".into())))
    );
    let sketch = component(
        "drawing",
        "lens_atom_kit",
        "Drawing",
        json!({
            "label":drawing.label,"width":20,"height":20,"color":"token:ink","drawing":drawing
        }),
    );
    let stroke = component(
        "stroke-node",
        "app",
        "VectorNode",
        json!({
            "stroke":"token:ink","fill":"token:surface.muted"
        }),
    );
    let lines = raw_lines("card-drawing", vec![sketch, stroke]);
    for field in ["color", "stroke"] {
        let token = format!(r#""{field}":"token:ink""#);
        assert!(lines.iter().any(|line| line.contains(&token)));
    }
    turn.emit(&lines).unwrap();
}

#[test]
fn a_warm_render_obeys_a_new_expression_work_limit_before_matching_its_etag() {
    use core_pack_api::decls::setting::Value as Setting;
    let mut v = vault();
    let mut node = chart("Sales", "token:accent");
    let LensAtom::Component(c) = &mut node.atom else {
        unreachable!()
    };
    c.props["width"] = json!({"$computed":"sum","args":{"of":[40,40]}});
    let p = propose(&mut v, home(), &file("chart", tree(node), vec![], vec![]));
    let mut args = render_version(p.version);
    let first: Rendered = v.owner(RENDER, &args, home());
    args.if_none_match = Some(first.etag.unwrap());
    v.put_setting(pack_lens::keys::EXPRESSION_WORK_MAX, Setting::Int(1));
    let denied = refused(v.owner_answer(RENDER, &args, home()));
    assert_eq!(denied.word, OVER_BOUND);
}
