use crate::session::{
    CollectedSpan, IngressSpanInfo, extract_session_metadata, history_file_of,
    parse_session_messages_with_reparsed, replace_markers_and_collect_fields,
    replace_markers_and_collect_fields_with_reparsed,
};
use proofs_host::models::id;
use proptest::prelude::*;
use serde_json::{Value, json};

fn span(decoded_length: u64, outer_decoded_length: Option<u64>) -> IngressSpanInfo {
    let nested = outer_decoded_length.is_some();
    IngressSpanInfo {
        reference: id(if nested { "nested" } else { "direct" }),
        marker: if nested { "~os~0~" } else { "~os~1~" }.into(),
        offset: if nested { 0 } else { 100 },
        raw_length: outer_decoded_length.unwrap_or(decoded_length) + 7,
        decoded_length,
        outer_decoded_length,
    }
}

fn lengths(span: &CollectedSpan, path: &str) -> Vec<u64> {
    span.fields
        .iter()
        .filter(|(p, _, _)| p == path)
        .map(|(_, _, len)| *len)
        .collect()
}

fn codex(arguments: &str, ingress: &IngressSpanInfo) -> CollectedSpan {
    let raw = r#"{"token":"~os~0~"}"#;
    let meta = json!({"type":"session_meta","payload":{"id":"s","cwd":"/repo","raw_payload":raw}});
    let item = json!({"type":"response_item","payload":{
        "type":"function_call","call_id":"fc","name":"shell","arguments":arguments,"raw_payload":raw
    }});
    let log = format!("{meta}\n{item}\n");
    let (mut messages, prefixes) =
        parse_session_messages_with_reparsed("codex", &history_file_of("s", None), &log, 1000)
            .unwrap();
    assert_eq!(prefixes, ["/messages/0/parts/0/input"]);
    let mut metadata = extract_session_metadata("codex", &log, &messages);
    let mut spans = replace_markers_and_collect_fields_with_reparsed(
        &mut messages,
        &mut metadata,
        std::slice::from_ref(ingress),
        &prefixes,
    );
    assert_eq!(spans.len(), 1);
    spans.pop().unwrap()
}

#[test]
fn quoted_text_and_reparsed_json_keep_their_decoded_lengths() {
    let raw = r#"{"token":"~os~0~"}"#;
    let input = json!({
        "cmd":r#"echo "~os~0~""#, "curl":r#"curl -H "Authorization: Bearer ~os~0~""#,
        "export":r#"export password="~os~0~""#, "quoted":r#""~os~0~""#,
        "trailing": format!("{raw} trailing"), "pem":"~os~0~", "snippet":raw
    });
    let arguments = format!(r#"{{"x":1.00,{}"#, &input.to_string()[1..]);
    let ingress = [span(48, Some(53)), span(48, None)];
    let mut messages = [json!({
        "content":raw, "raw_payload":raw, "raw_input":r#"["~os~0~"]"#,
        "parts":[
            {"kind":"tool_call","input":input,"arguments":arguments},
            {"kind":"text","text":"plain ~os~1~ end"},
            {"kind":"tool_result","output":raw}
        ]
    })];
    let mut meta = json!({"nested_header":raw});
    let spans = replace_markers_and_collect_fields(&mut messages, &mut meta, &ingress);
    assert_eq!(spans.len(), 2);
    assert_eq!(
        spans[1].fields,
        [("/messages/0/parts/1/text".into(), 6, 48)]
    );
    let parsed = codex(&arguments, &ingress[0]);
    for field in [
        "cmd", "curl", "export", "quoted", "trailing", "pem", "snippet",
    ] {
        let path = format!("/messages/0/parts/0/input/{field}");
        assert_eq!(lengths(&parsed, &path), [48], "{path}");
        let expected = if field == "snippet" { 53 } else { 48 };
        assert_eq!(lengths(&spans[0], &path), [expected], "{path}");
    }
    for path in [
        "/messages/0/content",
        "/messages/0/raw_payload",
        "/messages/0/raw_input",
        "/messages/0/parts/2/output",
        "/metadata/nested_header",
    ] {
        assert_eq!(lengths(&spans[0], path), [53], "{path}");
    }
    for path in [
        "/messages/0/payload/raw_payload",
        "/metadata/session_meta/raw_payload",
    ] {
        assert_eq!(lengths(&parsed, path), [53], "{path}");
    }
    for span in [&spans[0], &parsed] {
        assert_eq!(lengths(span, "/messages/0/parts/0/arguments"), [53; 7]);
    }
}

proptest! {
    #[test]
    fn only_json_documents_use_the_outer_length(
        prefix in "[a-zA-Z0-9 _=\\-/:;'\"]{1,24}",
        suffix in "[a-zA-Z0-9 _=\\-/:;'\"]{0,24}",
        field in "[a-z_]{1,12}", decoded in 8u64..80, extra in 1u64..16,
    ) {
        let outer = decoded + extra;
        let ingress = span(decoded, Some(outer));
        let shell = format!(r#"{prefix} "~os~0~"{suffix}"#);
        let blob = json!({field.as_str(): shell}).to_string();
        let args = json!({"cmd":shell,"nested":blob});
        let parsed = codex(&args.to_string(), &ingress);
        let spans = replace_markers_and_collect_fields(&mut [args], &mut Value::Null, &[ingress]);
        prop_assert_eq!(lengths(&spans[0], "/messages/0/cmd"), [decoded]);
        prop_assert_eq!(lengths(&spans[0], "/messages/0/nested"), [outer]);
        for name in ["cmd", "nested"] {
            let path = format!("/messages/0/parts/0/input/{name}");
            prop_assert_eq!(lengths(&parsed, &path), [decoded]);
        }
    }
}
