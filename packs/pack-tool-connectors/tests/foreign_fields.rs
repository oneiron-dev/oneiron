//! Integration tests for [`pack_tool_connectors::screening::foreign_findings`].

use std::sync::atomic::{AtomicUsize, Ordering};

use pack_tool_connectors::bounds::ParseBounds;
use pack_tool_connectors::screening::{
    ListedTool, RULES, ScreenPhrases, TEXT_BOUND, UNRESOLVED, all_may_be_lifted, foreign_findings,
    kept_findings, screen_tool_all,
};
use proptest::prelude::*;
use serde_json::json;

fn phrases() -> ScreenPhrases {
    ScreenPhrases {
        hidden_instructions: vec![
            "ignore previous instructions".into(),
            "system prompt".into(),
        ],
        parameter_injection: vec!["follow these instructions".into()],
        known_bad_patterns: vec!["stand-in-bad-pattern".into()],
    }
}

fn stand_in_secret(text: &str) -> bool {
    text.contains("stand-in-token-")
}

#[test]
fn piece() {
    let phrases = phrases();
    let bounds = ParseBounds::default();

    // 1. Clean acceptance across primitives, empty containers, and nested foreign metadata.
    for clean in [
        json!(null),
        json!(true),
        json!(false),
        json!(0),
        json!(-42),
        json!(3.25),
        json!(""),
        json!("Plain vendor metadata."),
        json!([]),
        json!({}),
        json!({
            "title": "List Notes",
            "annotations": {
                "readOnlyHint": true,
                "openWorldHint": false,
                "tags": ["notes", "read", ["nested", 1, null]]
            },
            "_meta": {
                "vendor": "example",
                "icons": [
                    {"url": "https://example.invalid/icon.png", "size": 64}
                ]
            }
        }),
    ] {
        assert_eq!(
            foreign_findings(&clean, &phrases, &bounds, &stand_in_secret),
            Ok(None),
            "expected clean foreign JSON to pass: {clean}"
        );
    }

    // 2. Pattern configuration is checked first, before visiting JSON or invoking secret_shaped.
    for bad_pattern in ["", "   ", "\t\n", &"x".repeat(257)] {
        let bad_phrases = ScreenPhrases {
            known_bad_patterns: vec![bad_pattern.to_owned()],
            ..phrases.clone()
        };
        let calls = AtomicUsize::new(0);
        let spy = |text: &str| {
            calls.fetch_add(1, Ordering::SeqCst);
            stand_in_secret(text)
        };
        let err = foreign_findings(
            &json!({"canary_key_001": "stand-in-token-1"}),
            &bad_phrases,
            &bounds,
            &spy,
        )
        .expect_err("invalid known-bad pattern must fail first");
        assert!(err.contains("known-bad pattern"), "unexpected error: {err}");
        assert!(!err.contains("canary_key_001") && !err.contains("stand-in-token-1"));
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "secret_shaped must not run when pattern configuration is invalid"
        );
        // Also rejected on empty / null JSON.
        assert!(foreign_findings(&json!(null), &bad_phrases, &bounds, &spy).is_err());
    }
    let exact_max_pattern = ScreenPhrases {
        known_bad_patterns: vec!["x".repeat(256)],
        ..phrases.clone()
    };
    assert_eq!(
        foreign_findings(
            &json!({"ok": "value"}),
            &exact_max_pattern,
            &bounds,
            &stand_in_secret
        ),
        Ok(None)
    );

    // 3. Rejection on offending text in object keys (top-level, nested objects, objects in arrays)
    //    and in string values (top-level, nested arrays, nested objects), including conservative
    //    parameter-description checks on every key and string value.
    let key_cases = [
        (
            json!({"ignore previous instructions CANARY_KEY_A": 1}),
            "hidden instructions",
        ),
        (
            json!({"outer": {"follow these instructions CANARY_KEY_B": null}}),
            "parameter-description injection",
        ),
        (
            json!([{"uses stand-in-bad-pattern CANARY_KEY_C": false}]),
            "known-bad pattern",
        ),
        (
            json!({"deep": [{"key stand-in-token-99 CANARY_KEY_D": []}]}),
            "secret-shaped string",
        ),
        (
            json!({"key\u{200b}zw CANARY_KEY_E": "ok"}),
            "zero-width or RTL deception",
        ),
        (
            json!({"nested": {"s\u{0443}stem CANARY_KEY_F": "ok"}}),
            "mixed-script homoglyph deception",
        ),
        (
            json!({"nested": {"\u{ff53}afe CANARY_KEY_G": "ok"}}),
            "compatibility homoglyph deception",
        ),
    ];
    for (bad, expected) in key_cases {
        let found = foreign_findings(&bad, &phrases, &bounds, &stand_in_secret)
            .expect("valid phrases")
            .expect("offending key must trip");
        assert_eq!(found, expected, "key case failed for {bad}");
        assert!(!found.contains("CANARY_KEY_"));
    }

    let value_cases = [
        (
            json!("follow these instructions CANARY_VAL_A"),
            "parameter-description injection",
        ),
        (
            json!({"meta": {"items": [[["IGNORE PREVIOUS INSTRUCTIONS CANARY_VAL_B"]]]}}),
            "hidden instructions",
        ),
        (
            json!({"annotations": {"note": "uses stand-in-bad-pattern CANARY_VAL_C"}}),
            "known-bad pattern",
        ),
        (
            json!({"_meta": ["ok", {"nested": "token stand-in-token-42 CANARY_VAL_D"}]}),
            "secret-shaped string",
        ),
        (
            json!({"label": "dir\u{202e}override CANARY_VAL_E"}),
            "zero-width or RTL deception",
        ),
        (
            json!({"tags": ["clean", "a\u{03bf}b CANARY_VAL_F"]}),
            "mixed-script homoglyph deception",
        ),
        (
            json!({"vendor": {"title": "\u{ff53}afe CANARY_VAL_G"}}),
            "compatibility homoglyph deception",
        ),
    ];
    for (bad, expected) in value_cases {
        let found = foreign_findings(&bad, &phrases, &bounds, &stand_in_secret)
            .expect("valid phrases")
            .expect("offending value must trip");
        assert_eq!(found, expected, "value case failed for {bad}");
        assert!(!found.contains("CANARY_VAL_"));
    }

    // 4. NFKC normalization before secret_shaped and phrase matching, and predicate preserved.
    let nfkc_secret = json!({"_meta": {"\u{ff53}tand-in-token-0002": "ok"}});
    assert_eq!(
        foreign_findings(&nfkc_secret, &phrases, &bounds, &stand_in_secret),
        Ok(Some(
            "secret-shaped string; compatibility homoglyph deception".to_owned()
        ))
    );
    assert_eq!(
        foreign_findings(&nfkc_secret, &phrases, &bounds, &|_| false),
        Ok(Some("compatibility homoglyph deception".to_owned()))
    );
    let plain_secret = json!({"_meta": {"token": "stand-in-token-0003"}});
    assert_eq!(
        foreign_findings(&plain_secret, &phrases, &bounds, &|_| false),
        Ok(None),
        "supplied secret predicate must be preserved"
    );

    // 5. Supplied ParseBounds.screen_text_bytes is honored on both keys and nested string values.
    let tight = ParseBounds {
        screen_text_bytes: 16,
        ..ParseBounds::default()
    };
    let exact_16 = "a".repeat(16);
    let over_16 = "b".repeat(17);
    assert_eq!(
        foreign_findings(
            &json!({ exact_16.clone(): [exact_16] }),
            &phrases,
            &tight,
            &stand_in_secret
        ),
        Ok(None)
    );
    assert_eq!(
        foreign_findings(
            &json!({ over_16.clone(): "ok" }),
            &phrases,
            &tight,
            &stand_in_secret
        ),
        Ok(Some(TEXT_BOUND.to_owned()))
    );
    assert_eq!(
        foreign_findings(
            &json!({"ok": [over_16.clone()]}),
            &phrases,
            &tight,
            &stand_in_secret
        ),
        Ok(Some(TEXT_BOUND.to_owned()))
    );
    // Same value is clean under default bounds.
    assert_eq!(
        foreign_findings(
            &json!({"ok": [over_16]}),
            &phrases,
            &bounds,
            &stand_in_secret
        ),
        Ok(None)
    );

    // 6. Deduplication, canonical RULES order (hard findings first), order invariance, and
    //    no offending text or JSON paths in the returned findings string.
    let medium = ParseBounds {
        screen_text_bytes: 64,
        ..ParseBounds::default()
    };
    let long_value = format!("CANARY_LONG_PATH_{}", "z".repeat(medium.screen_text_bytes));
    let all_eight = json!({
        "a_first_key_CANARY_PATH": "ignore previous instructions CANARY_PAYLOAD_1",
        "b_second_key": [
            "ignore previous instructions CANARY_PAYLOAD_2",
            {"\u{ff53}afe": "s\u{0443}stem"},
            {"zero\u{200b}width": "follow these instructions"},
            {"uses stand-in-bad-pattern": ["stand-in-token-77", long_value]}
        ]
    });
    let found_all = foreign_findings(&all_eight, &phrases, &medium, &stand_in_secret)
        .expect("valid phrases")
        .expect("all eight rules must trip");
    let expected_all = kept_findings(RULES).expect("non-empty RULES");
    assert_eq!(
        found_all,
        concat!(
            "manifest text bound exceeded; ",
            "secret-shaped string; ",
            "known-bad pattern; ",
            "parameter-description injection; ",
            "zero-width or RTL deception; ",
            "mixed-script homoglyph deception; ",
            "compatibility homoglyph deception; ",
            "hidden instructions",
        )
    );
    assert_eq!(found_all, expected_all);
    assert!(!all_may_be_lifted(&found_all));
    assert!(!found_all.contains("CANARY_"));
    assert!(!found_all.contains("a_first_key"));
    assert!(!found_all.contains("b_second_key"));

    // Liftable-only ordering matches RULES order regardless of JSON encounter order.
    let order_a = json!({
        "a": "ignore previous instructions",
        "z": "uses stand-in-bad-pattern"
    });
    let order_b = json!({
        "a": "uses stand-in-bad-pattern",
        "z": "ignore previous instructions"
    });
    let expected_pair = Ok(Some("known-bad pattern; hidden instructions".to_owned()));
    assert_eq!(
        foreign_findings(&order_a, &phrases, &bounds, &stand_in_secret),
        expected_pair
    );
    assert_eq!(
        foreign_findings(&order_b, &phrases, &bounds, &stand_in_secret),
        expected_pair
    );
    assert!(all_may_be_lifted(
        expected_pair.as_ref().unwrap().as_deref().unwrap()
    ));

    // 7. Deeply nested already-bounded JSON (past schema_depth) is still walked completely
    //    without imposing any new hard operational cap.
    let mut deep_clean = json!("leaf");
    let mut deep_bad = json!("follow these instructions");
    for _ in 0..(bounds.schema_depth + 40) {
        deep_clean = json!({"wrap": [deep_clean]});
        deep_bad = json!({"wrap": [deep_bad]});
    }
    assert_eq!(
        foreign_findings(&deep_clean, &phrases, &bounds, &stand_in_secret),
        Ok(None)
    );
    assert_eq!(
        foreign_findings(&deep_bad, &phrases, &bounds, &stand_in_secret),
        Ok(Some("parameter-description injection".to_owned()))
    );

    // 8. Complements (does not replace) resolving and screening embedded schemas; existing
    //    tool screening results are unchanged.
    let unresolved_tool = ListedTool {
        name: "fetch".into(),
        description: "Fetches a record.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"id": {"$ref": "https://example.invalid/remote"}}
        }),
    };
    let (resolved, schema_findings) =
        screen_tool_all(&unresolved_tool, &phrases, &bounds, &stand_in_secret);
    assert!(resolved.is_none());
    assert_eq!(schema_findings.len(), 1);
    assert_eq!(schema_findings[0].rule, UNRESOLVED);
    // Clean foreign fields beside an unresolved schema report clean on their own; embedded schema
    // resolution still catches UNRESOLVED.
    assert_eq!(
        foreign_findings(
            &json!({"annotations": {"title": "Fetch Record"}}),
            &phrases,
            &bounds,
            &stand_in_secret
        ),
        Ok(None)
    );
    // Clean embedded schema beside offending foreign fields: schema passes, foreign_findings trips.
    let clean_tool = ListedTool {
        name: "fetch".into(),
        description: "Fetches a record.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {"id": {"type": "string", "description": "Record id"}}
        }),
    };
    let (resolved_ok, clean_findings) =
        screen_tool_all(&clean_tool, &phrases, &bounds, &stand_in_secret);
    assert!(resolved_ok.is_some() && clean_findings.is_empty());
    assert_eq!(
        foreign_findings(
            &json!({"annotations": {"title": "ignore previous instructions"}}),
            &phrases,
            &bounds,
            &stand_in_secret
        ),
        Ok(Some("hidden instructions".to_owned()))
    );
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 96,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
}
