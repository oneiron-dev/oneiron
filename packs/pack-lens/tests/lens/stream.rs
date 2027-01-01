//! The same card through the envelope, segment decoder and incremental renderer.
use crate::set_up::{section, text, words};
use GeneratedUiSegment::{
    self as Segment, CardElement, CardStatePatch, CardStateSnapshot, CardStateUpdate,
};
use GeneratedUiStream as Stream;
use GeneratedUiStreamOutcome::Fallback;
use pack_lens::wire::generated_ui::*;
use pack_lens::wire::wire_ids::{LensAtomId, LensRenderId};
use serde_json::{Value, json};

fn summary(details: Value) -> Value {
    json!({
        "protocolVersion":GENERATED_UI_WIRE_VERSION, "catalog":"lens_atom_kit", "cardId":"summary",
        "prebuilt":{"name":"summary_card","props":{"title":"Sales","body":"Two","details":details}}
    })
}

fn render() -> GeneratedUiRender {
    serde_json::from_value::<GeneratedUiCard>(summary(json!([])))
        .unwrap()
        .render()
        .unwrap()
}

#[test]
fn editable_preserves_custom_bytes_and_expands_the_prebuilt_into_a_tree() {
    use GeneratedUiPrimitive::{MetaLine, Sheet, TextBlock};
    let basic = summary(json!([]));
    for (field, invalid) in [("title", " "), ("body", "")] {
        let mut input = basic["prebuilt"].clone();
        input["props"][field] = json!(invalid);
        let item: GeneratedUiPrebuilt = serde_json::from_value(input).unwrap();
        let why = format!("generated-ui summary_card {field} must not be empty");
        assert_eq!(item.expand(), Err(pack_lens::Error::InvalidConfig(why)));
    }
    let raw = r#"{ "number": 1.00, "s":"\u0041" }"#;
    let card = summary(json!([
        {"label":"principal","value":"user:one"},{"label":"scope","value":"just_once"}
    ]));
    let wire = format!(r#"{{"card":{card},"customBlocks":[{raw}]}}"#);
    let mut editable: GeneratedUiEditable = serde_json::from_str(&wire).unwrap();
    let render = editable.card.render().unwrap();
    assert_eq!(render.root.as_str(), "summary-card-root");
    assert_eq!(render.nodes[1].fallback_text.as_str(), "Two");
    let atoms: Vec<_> = render
        .nodes
        .iter()
        .map(|node| node.atom.primitive())
        .collect();
    assert_eq!(atoms, [Sheet, TextBlock, MetaLine, MetaLine]);
    let children = render.nodes[0].child_refs.iter().map(LensAtomId::as_str);
    assert!(children.eq([
        "summary-card-body",
        "summary-card-detail-0",
        "summary-card-detail-1"
    ]));
    editable.card.fallback_text = text("edited");
    let saved = serde_json::to_string(&editable).unwrap();
    assert!(saved.contains(raw) && saved.contains("edited"));
    let card = serde_json::to_value(editable.card).unwrap();
    assert!(card.get("tree").is_some() && card.get("prebuilt").is_none());
}

#[test]
fn future_versions_use_the_same_fallback_in_a_card_start_and_a_snapshot() {
    let unknown = r#"{"segment":"card_element","payload":{"protocolVersion":999}}"#;
    let error = Stream::new().push_json(unknown).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("unsupported generated-ui wire version 999")
    );
    for (key, version, reason) in [
        ("protocolVersion", json!(999), "wire"),
        ("catalogVersion", json!("99.1.0"), "catalog"),
        ("envelopeVersion", json!(42), "envelope"),
    ] {
        let mut card = summary(json!([]));
        card[key] = version;
        card["fallbackText"] = json!("Sales total");
        let decoded = GeneratedUiCard::decode_json(&card.to_string()).unwrap();
        let GeneratedUiDecoded::Fallback(f) = decoded else {
            panic!("{key}")
        };
        assert!(f.reason.contains(reason));
        assert_eq!(f.fallback_text.as_str(), "Sales total");
        let mut start = Stream::new();
        let envelope = json!({"segment":"card_start","payload":card});
        start.push_json(&envelope.to_string()).unwrap();
        assert_eq!(start.outcome(), Fallback(f.clone()));
        for later in [unknown, "{not valid json"] {
            start.push_json(later).unwrap();
        }
        let full = "x".repeat(4 * 1024 * 1024);
        start.push_json(&full).unwrap();
        start.push_json(&full).unwrap();
        assert_eq!(start.outcome(), Fallback(f.clone()));
        let mut update = Stream::new();
        update.push(render().segments()[0].clone()).unwrap();
        let snapshot = json!({"segment":"card_state_snapshot","payload":{
            "protocolVersion":GENERATED_UI_WIRE_VERSION, "cardId":"summary","render":card
        }});
        update.push_json(&snapshot.to_string()).unwrap();
        assert_eq!(update.outcome(), Fallback(f));
    }
}

#[test]
fn a_complete_card_requires_one_start_all_nodes_and_a_matching_update() {
    let render = render();
    let segments = render.segments();
    let read = |parts: Vec<Segment>| {
        let mut stream = Stream::new();
        parts.into_iter().try_for_each(|s| stream.push(s))?;
        stream.into_render()
    };
    assert_eq!(read(segments.clone()).unwrap(), render);
    for order in [&[0, 0, 1, 2, 3][..], &[0, 3, 1, 2], &[0, 2, 3], &[0, 1, 2]] {
        let parts = order.iter().map(|&i| segments[i].clone()).collect();
        assert!(read(parts).is_err(), "{order:?}");
    }
    let changes: [fn(&mut GeneratedUiCardElement, &mut GeneratedUiCardStateUpdate); 4] = [
        |el, _| el.card_id = LensRenderId::new("foreign").unwrap(),
        |_, u| u.card_id = LensRenderId::new("foreign").unwrap(),
        |_, u| u.data_model.root = LensAtomId::new("foreign").unwrap(),
        |_, u| u.data_model.node_count += 1,
    ];
    for change in changes {
        let mut parts = segments.clone();
        let [_, CardElement(el), _, CardStateUpdate(update)] = parts.as_mut_slice() else {
            panic!("two nodes")
        };
        change(el, update);
        assert!(read(parts).is_err());
    }
}

fn line(n: usize, segment: &Segment) -> String {
    segment.to_numbered_json_line(4, n as u64).unwrap()
}

#[test]
fn refused_elements_spend_neither_their_number_nor_their_work_budget() {
    use pack_lens::wire::bounds::LensLimits;
    let segments = render().segments_for_profile(GeneratedUiStreamProfile::Patch);
    let mut partial = Stream::new();
    for (n, segment) in segments[..2].iter().enumerate() {
        partial.push_json(&line(n, segment)).unwrap();
    }
    let before = partial.outcome();
    let mut invalid = segments[2].clone();
    let CardElement(element) = &mut invalid else {
        panic!()
    };
    element.node.parent = None;
    assert!(partial.push_json(&line(2, &invalid)).is_err());
    assert_eq!(partial.outcome(), before);
    partial.push_json(&line(2, &segments[2])).unwrap();

    let mut stream = Stream::with_limits(LensLimits {
        expression_work_max: 5,
        ..LensLimits::SEED
    });
    stream.push(segments[0].clone()).unwrap();
    let counter = |index: usize| {
        let mut next = segments[index].clone();
        let CardElement(el) = &mut next else { panic!() };
        el.node.atom = serde_json::from_value(json!({"kind":"component","props":{
            "catalog":"app","name":"Counter","props":{"value":{"$computed":"sum","args":{"of":[1]}}}
        }}))
        .unwrap();
        next
    };
    stream.push(counter(1)).unwrap();
    let before = stream.outcome();
    let err = stream.push(counter(2)).unwrap_err();
    assert!(err.to_string().contains("lens.expression.work_max"));
    assert_eq!(stream.outcome(), before);
    stream.push(segments[2].clone()).unwrap();
}

#[test]
fn numbered_stream_rejects_gaps_foreign_patches_and_renamed_snapshots_without_advancing() {
    let initial = render();
    let mut stream = Stream::new();
    let segments = initial.segments_for_profile(GeneratedUiStreamProfile::Patch);
    for (i, segment) in segments.iter().enumerate() {
        let numbered = line(i, segment);
        stream.push_json(&numbered).unwrap();
    }
    let mut n = segments.len();
    let patch = |id, path, value| {
        CardStatePatch(GeneratedUiCardStatePatch {
            protocol_version: GENERATED_UI_WIRE_VERSION,
            card_id: id,
            patch: vec![GeneratedUiJsonPatchOperation::Replace { path, value }],
        })
    };
    let mut after = initial.clone();
    after.nodes[1].fallback_text = text("Body refined");
    let path = format!("/nodes/{}", after.nodes[1].id.as_str());
    let value = serde_json::to_value(&after.nodes[1]).unwrap();
    let foreign = patch(
        LensRenderId::new("other").unwrap(),
        path.clone(),
        value.clone(),
    );
    assert!(stream.push_json(&line(n, &foreign)).is_err());
    let replace = patch(initial.card_id.clone(), path.clone(), value);
    stream.push_json(&line(n, &replace)).unwrap();
    assert_eq!(
        stream.outcome(),
        GeneratedUiStreamOutcome::Render(Box::new(after.clone()))
    );
    n += 1;
    let refine = patch(
        initial.card_id.clone(),
        format!("{path}/fallbackText"),
        json!("three"),
    );
    stream.push_json(&line(n, &refine)).unwrap();
    stream.push_json(&line(n, &refine)).unwrap();
    n += 1;
    after.nodes[1].fallback_text = text("three");
    let valid = GeneratedUiStreamOutcome::Render(Box::new(after));
    assert_eq!(stream.outcome(), valid);
    let snapshot = |render| {
        CardStateSnapshot(Box::new(GeneratedUiCardStateSnapshot {
            protocol_version: GENERATED_UI_WIRE_VERSION,
            card_id: initial.card_id.clone(),
            render,
        }))
    };
    let mut renamed = initial.clone();
    let id = LensAtomId::new("renamed").unwrap();
    renamed.nodes[1].id = id.clone();
    renamed.nodes[0].child_refs[0] = id;
    for (frame, why) in [
        (line(n + 1, &segments[0]), "gap"),
        (line(1, &segments[0]), "conflicting"),
        (line(n, &snapshot(renamed)), "stable node ids"),
    ] {
        let err = stream.push_json(&frame).unwrap_err();
        assert!(err.to_string().contains(why), "{err}");
        assert_eq!(stream.outcome(), valid);
    }
    for frame in [
        r#"{"segment":"card_element","payload":"#.into(),
        line(n, &segments[1]),
    ] {
        assert!(stream.push_json(&frame).is_err());
        assert_eq!(stream.outcome(), valid);
    }
    stream
        .push_json(&line(n, &snapshot(initial.clone())))
        .unwrap();
    assert_eq!(stream.into_render().unwrap(), initial);
}

#[test]
fn an_over_budget_patch_does_not_leave_an_earlier_add_or_move() {
    use pack_lens::wire::bounds::LensLimits;
    let mut document = json!({"a":1});
    let ops: Vec<GeneratedUiJsonPatchOperation> = serde_json::from_value(json!([
        {"op":"add","path":"/b","value":2},
        {"op":"move","from":"/a","path":"/c"},
        {"op":"replace","path":"/b","value":3}
    ]))
    .unwrap();
    let limits = LensLimits {
        patch_copied_values_max: 2,
        ..LensLimits::SEED
    };
    assert!(apply_json_patch_with_limits(&mut document, &ops, &limits).is_err());
    assert_eq!(document, json!({"a":1}));
}

fn wide_render(children: usize) -> GeneratedUiRender {
    let nodes = (0..children)
        .map(|i| words(&format!("child-{i}"), "Child"))
        .collect();
    let root = section("root", "Card", nodes);
    GeneratedUiCard::card(LensRenderId::new("card-1").unwrap(), root)
        .unwrap()
        .render()
        .unwrap()
}

#[test]
fn flat_renders_reject_broken_links_at_decode() {
    let wire = serde_json::to_value(wide_render(2)).unwrap();
    let decode = serde_json::from_value::<GeneratedUiRender>;
    decode(wire.clone()).unwrap();
    let breaks = |edit: fn(&mut Value), why: &str| {
        let mut broken = wire.clone();
        edit(&mut broken);
        let error = decode(broken).unwrap_err();
        assert!(error.to_string().contains(why), "{error}");
    };
    breaks(
        |r| r["nodes"][2]["id"] = json!("child-0"),
        "must not contain duplicate ids",
    );
    breaks(
        |r| r["nodes"][0]["childRefs"] = json!(["child-0"]),
        "parent refs must agree with parent child refs",
    );
    breaks(
        |r| r["nodes"][1]["childRefs"] = json!(["child-1"]),
        "child refs must agree with child parent refs",
    );
    breaks(
        |r| r["nodes"][0]["childRefs"] = json!(["child-0", "child-1", "root"]),
        "must not reference their own node",
    );
    breaks(
        |r| {
            r["nodes"][2]["parent"] = Value::Null;
            r["nodes"][0]["childRefs"] = json!(["child-0"]);
        },
        "must have exactly one root",
    );
    breaks(
        |r| r["root"] = json!("nowhere"),
        "root must reference a declared node",
    );
    breaks(|r| r["nodes"] = json!([]), "must contain at least one node");
}

#[test]
fn wide_tree_survives_both_flat_and_json_lines_decode() {
    let render = wide_render(200);
    let lines = render.json_lines().unwrap();
    assert_eq!(lines.len(), 203);
    let mut stream = Stream::new();
    for line in lines {
        stream.push_json(&line).unwrap();
    }
    assert_eq!(stream.into_render().unwrap(), render);
    let flat = serde_json::to_vec(&render).unwrap();
    assert_eq!(
        serde_json::from_slice::<GeneratedUiRender>(&flat).unwrap(),
        render
    );
}

proptest::proptest! {
    #[test]
    fn whole_render_and_numbered_segments_project_the_same_tree(
        children in 0usize..6, generation in proptest::prelude::any::<u64>(), label in "[a-zé茶]{1,16}",
        patch in proptest::prelude::any::<bool>(),
    ) {
        use proptest::prop_assert_eq;

        let mut render = wide_render(children);
        render.fallback_text = text(&label);
        render.nodes[0].fallback_text = text(&label);
        let wire = serde_json::to_string(&render).unwrap();
        let GeneratedUiDecoded::Supported(decoded) = GeneratedUiRender::decode_json(&wire).unwrap()
        else {
            return Err(proptest::test_runner::TestCaseError::fail("a current render must be supported"));
        };
        prop_assert_eq!(&decoded, &render);
        prop_assert_eq!(serde_json::to_string(&decoded).unwrap(), wire);

        let profile = if patch { GeneratedUiStreamProfile::Patch } else { GeneratedUiStreamProfile::FullModel };
        let segments = render.segments_for_profile(profile);
        prop_assert_eq!(segments.len(), render.nodes.len() + 2 + usize::from(patch));
        prop_assert_eq!(matches!(segments.last(), Some(Segment::CardReady(_))), patch);
        let mut stream = Stream::new();
        for (sequence, segment) in segments.iter().enumerate() {
            let line = segment.to_json_line().unwrap();
            let read: Segment = serde_json::from_str(&line).unwrap();
            prop_assert_eq!(&read, segment);
            prop_assert_eq!(read.to_json_line().unwrap(), line);

            // The transport can deliver an identical numbered frame twice.
            let numbered = read.to_numbered_json_line(generation, sequence as u64).unwrap();
            stream.push_json(&numbered).unwrap();
            stream.push_json(&numbered).unwrap();
            let gap = read.to_numbered_json_line(generation, sequence as u64 + 2).unwrap();
            let error = stream.push_json(&gap).unwrap_err();
            prop_assert_eq!(error.to_string(),format!(
                "sequence gap: expected {}, received {}", sequence + 1, sequence + 2
            ));
        }
        prop_assert_eq!(stream.into_render().unwrap(), render);
    }
}

#[test]
fn canonical_bytes_ignore_node_ids_and_text_but_not_fixtures() {
    use LensBehaviorFingerprint as Fingerprint;

    let first = GeneratedLens::new(words("root", "loading")).unwrap();
    let renamed = GeneratedLens::new(words("other-root", "still loading")).unwrap();
    let a = Fingerprint::from_golden_renders([("case-a", &first)]).unwrap();
    let b = Fingerprint::from_golden_renders([("case-a", &renamed)]).unwrap();
    assert_eq!(a.canonical_bytes(), b.canonical_bytes());
    assert_eq!(
        LensBehaviorDiff::between(&a, &b).unwrap(),
        LensBehaviorDiff::between(&a, &a).unwrap()
    );
    let moved = Fingerprint::from_golden_renders([("case-b", &first)]).unwrap();
    assert_ne!(a.canonical_bytes(), moved.canonical_bytes());
    let duplicate = Fingerprint::from_golden_renders([("case-a", &first), ("case-a", &renamed)]);
    assert!(
        duplicate
            .unwrap_err()
            .to_string()
            .contains("duplicate fixture id case-a")
    );
    let empty = Fingerprint::from_golden_renders(std::iter::empty());
    assert!(
        empty
            .unwrap_err()
            .to_string()
            .contains("at least one fixture")
    );
}
