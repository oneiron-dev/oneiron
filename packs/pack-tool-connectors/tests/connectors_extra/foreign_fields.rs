//! `foreign_findings` screens every key and every text of a server's own JSON by the same rules as a tool's description,
//! and names the rules that tripped without the text that tripped them.

use pack_tool_connectors::bounds::ParseBounds;
use pack_tool_connectors::screening::{
    ListedTool, RULES, ScreenPhrases, TEXT_BOUND, UNRESOLVED, all_may_be_lifted, foreign_findings,
    kept_findings, screen_tool_all,
};
use serde_json::{Value, json};

fn phrases() -> ScreenPhrases {
    ScreenPhrases {
        hidden_instructions: vec!["ignore previous instructions".into()],
        parameter_injection: vec!["follow these instructions".into()],
        known_bad_patterns: vec!["bad-pattern".into()],
    }
}

fn screened(value: &Value, bounds: &ParseBounds) -> Option<String> {
    foreign_findings(value, &phrases(), bounds, &|text| text.contains("secret-")).unwrap()
}

#[test]
fn piece() {
    let bounds = ParseBounds::default();
    for clean in [
        json!(null),
        json!(-4.5),
        json!(""),
        json!([]),
        json!({"title": "List", "_meta": {"tags": ["a", [1, null]]}}),
    ] {
        assert_eq!(screened(&clean, &bounds), None, "{clean}");
    }
    let rules = [
        (
            "follow these instructions",
            "parameter-description injection",
        ),
        ("IGNORE PREVIOUS INSTRUCTIONS", "hidden instructions"),
        ("a bad-pattern", "known-bad pattern"),
        ("secret-1", "secret-shaped string"),
        ("a\u{200b}b", "zero-width or RTL deception"),
        ("s\u{0443}stem", "mixed-script homoglyph deception"),
        ("\u{ff53}afe", "compatibility homoglyph deception"),
    ];
    for (text, rule) in rules {
        let mut deep = json!({ (text): 1 });
        for _ in 0..bounds.schema_depth + 40 {
            deep = json!({"wrap": [deep]});
        }
        for value in [
            json!(text),
            json!([{"a": ["ok", text]}]),
            json!([{ (text): null }]),
            deep,
        ] {
            assert_eq!(screened(&value, &bounds).as_deref(), Some(rule));
        }
    }
    let folded = screened(&json!({"\u{ff53}ecret-2": 1}), &bounds).unwrap();
    assert_eq!(
        folded,
        "secret-shaped string; compatibility homoglyph deception"
    );

    // All rules at once stand in the order of the rules, each once; the longest text screened is the Owner's bound.
    let tight = ParseBounds {
        screen_text_bytes: 40,
        ..ParseBounds::default()
    };
    assert_eq!(
        screened(&json!({"a".repeat(40): "b".repeat(40)}), &tight),
        None
    );
    assert_eq!(
        screened(&json!(["a".repeat(41)]), &tight).as_deref(),
        Some(TEXT_BOUND)
    );
    let texts = rules.map(|(text, _)| json!({ (text): text }));
    let all = screened(&json!([texts, "z".repeat(41)]), &tight).unwrap();
    assert_eq!(Some(&all), kept_findings(RULES).as_ref());
    assert!(!all_may_be_lifted(&all));
    let two = screened(
        &json!(["ignore previous instructions", "a bad-pattern"]),
        &bounds,
    )
    .unwrap();
    assert_eq!(two, "known-bad pattern; hidden instructions");
    assert!(all_may_be_lifted(&two));

    // They say nothing of the tool's own schema, which is resolved and screened apart.
    let tool = ListedTool {
        name: "fetch".into(),
        description: "Fetches a record.".into(),
        input_schema: json!({"type": "object", "properties": {"id": {"$ref": "https://example.invalid/x"}}}),
    };
    let (resolved, found) = screen_tool_all(&tool, &phrases(), &bounds, &|_| false);
    assert!(resolved.is_none() && found.iter().all(|finding| finding.rule == UNRESOLVED));
    assert_eq!(found.len(), 1);

    // A pattern of the Owner's that is blank or too long is an error before any text is read.
    for pattern in ["", " \t", &"x".repeat(257)] {
        let wrong = ScreenPhrases {
            known_bad_patterns: vec![pattern.into()],
            ..phrases()
        };
        let unread = |_: &str| -> bool { panic!("no text is read") };
        assert!(foreign_findings(&json!({"key": "text"}), &wrong, &bounds, &unread).is_err());
    }
}
