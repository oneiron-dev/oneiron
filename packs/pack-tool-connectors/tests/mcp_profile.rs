//! Wire fixtures pinned to modelcontextprotocol/modelcontextprotocol
//! schema/2026-07-28/schema.json (SHA-256)
//! 2e3a8972df2154523045cd33e388f8856b3505cbcd7d38d048f3cd3cf6c5d937
//! and modelcontextprotocol/ext-events schema/beta/schema.json
//! 9ddab07ffa16820170ba750fb535de99404aba9798959c7ae70bb43a4f017a68.

use pack_tool_connectors::http_call::mcp::{Operation, Reply, decode, request, screen_headers};
use serde_json::{Value, json};

fn assert_post(
    op: Operation<'_>,
    method: &str,
    mut params: Value,
    caps: Value,
    extra: &[(&str, &str)],
) {
    let post = request("r-1", "notebook", "3", &op).unwrap();
    assert_eq!(post.method, "POST");
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name":"notebook", "version":"3"},
        "io.modelcontextprotocol/clientCapabilities": caps,
    });
    assert_eq!(
        serde_json::from_slice::<Value>(&post.body).unwrap(),
        json!({
            "jsonrpc":"2.0", "id":"r-1", "method":method, "params":params
        })
    );
    let fixed = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json, text/event-stream"),
        ("MCP-Protocol-Version", "2026-07-28"),
        ("Mcp-Method", method),
    ];
    assert_eq!(post.headers.len(), fixed.len() + extra.len());
    for (key, value) in fixed.iter().chain(extra) {
        assert!(
            post.headers
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case(key) && v == value),
            "{key}"
        );
    }
}

#[test]
fn piece() {
    let events = json!({"extensions": {"io.modelcontextprotocol/events": {}}});
    assert_post(
        Operation::Discover { events: false },
        "server/discover",
        json!({}),
        json!({}),
        &[],
    );
    assert_post(
        Operation::Discover { events: true },
        "server/discover",
        json!({}),
        events.clone(),
        &[],
    );
    assert_post(
        Operation::ListTools { cursor: None },
        "tools/list",
        json!({}),
        json!({}),
        &[],
    );
    assert_post(
        Operation::ListTools { cursor: Some("c") },
        "tools/list",
        json!({"cursor":"c"}),
        json!({}),
        &[],
    );
    assert_post(
        Operation::ListEvents { cursor: None },
        "events/list",
        json!({}),
        events.clone(),
        &[],
    );
    assert_post(
        Operation::ListEvents { cursor: Some("e") },
        "events/list",
        json!({"cursor":"e"}),
        events.clone(),
        &[],
    );
    assert!(request("", "notebook", "3", &Operation::Discover { events: false }).is_err());

    let schema = json!({"type":"object", "properties": {
        "region": {"type":"string", "x-mcp-header":"Zone"},
        "note": {"type":"string", "x-mcp-header":"Text"},
        "lit": {"type":"string", "x-mcp-header":"Literal"},
        "rev": {"type":"integer", "x-mcp-header":"Revision"},
        "eager": {"type":"boolean", "x-mcp-header":"Fast"},
        "missing": {"type":"boolean", "x-mcp-header":"Flag"},
        "absent": {"type":"string", "x-mcp-header":"Tag"}
    }});
    let args = json!({
        "region":"Hello, 世界", "note":" padded ", "lit":"=?base64?literal?=",
        "rev": -9007199254740991_i64, "eager":false, "absent":null,
        "_meta":{"io.modelcontextprotocol/clientCapabilities": {"roots": {}}},
        "other":{"method":"roots/list"}
    });
    let approved =
        ["zone", "text", "literal", "revision", "fast", "flag", "tag"].map(str::to_owned);
    let extra = [
        ("Mcp-Name", "=?base64?w6k=?="),
        ("Mcp-Param-Zone", "=?base64?SGVsbG8sIOS4lueVjA==?="),
        ("Mcp-Param-Text", "=?base64?IHBhZGRlZCA=?="),
        ("Mcp-Param-Literal", "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="),
        ("Mcp-Param-Revision", "-9007199254740991"),
        ("Mcp-Param-Fast", "false"),
    ];
    screen_headers(&schema, &approved).unwrap();
    assert_post(
        Operation::Read {
            name: "é",
            arguments: &args,
            input_schema: &schema,
            approved: &approved,
        },
        "tools/call",
        json!({"name":"é","arguments":args}),
        json!({"elicitation":{"form":{}}}),
        &extra,
    );
    for cursor in [None, Some("again")] {
        assert_post(
            Operation::Poll {
                name: "é",
                arguments: &args,
                cursor,
                input_schema: &schema,
                approved: &approved,
            },
            "events/poll",
            json!({"name":"é", "arguments":args, "cursor":cursor}),
            events.clone(),
            &extra,
        );
    }
}

proptest::proptest! {}

fn answer(op: &Operation<'_>, result: Value) -> Result<Reply, String> {
    let envelope = json!({"jsonrpc":"2.0", "id":"r", "result":result});
    decode(
        "r",
        op,
        &envelope,
        &[
            ("Mcp-Session-Id".into(), "ignored".into()),
            ("MCP-Protocol-Version".into(), "other".into()),
            ("Last-Event-ID".into(), "not a cursor".into()),
        ],
    )
}

#[test]
fn poll_checks_the_subscription_and_preserves_occurrences() {
    let op = Operation::Poll {
        name: "change",
        arguments: &json!({}),
        cursor: Some("from"),
        input_schema: &json!({"type":"object"}),
        approved: &[],
    };
    let first = json!({"name":"change", "timestamp":"2026-03-01T10:04:30.123Z",
        "eventId":"2", "data":{"method":"roots/list"}});
    let mut second = first.clone();
    second["eventId"] = json!("1");
    let mut result = json!({"resultType":"complete", "events":[first,second,first],
        "truncated":true, "hasMore":false, "nextPollMs":0});
    for cursor in [None, Some(Value::Null), Some(json!("to"))] {
        if let Some(c) = &cursor {
            result["cursor"] = c.clone();
        }
        assert_eq!(
            answer(&op, result.clone()),
            Ok(Reply::Poll {
                events: vec![first.clone(), second.clone(), first.clone()],
                cursor: cursor.and_then(|v| v.as_str().map(str::to_owned)),
                truncated: true,
                has_more: false,
                next_poll_ms: 0
            })
        );
    }
    for (field, bad) in [
        ("eventId", json!(2)),
        ("name", json!("another")),
        ("timestamp", json!("2026-02-30T00:00:00Z")),
        ("data", json!([])),
    ] {
        let mut invalid = result.clone();
        invalid["events"][1][field] = bad;
        assert!(answer(&op, invalid).is_err(), "{field}");
    }
    for (field, bad) in [
        ("cursor", json!(1)),
        ("hasMore", json!(1)),
        ("truncated", Value::Null),
        ("nextPollMs", json!(-1)),
        ("nextPollMs", json!(1.5)),
    ] {
        let mut invalid = result.clone();
        invalid[field] = bad;
        assert!(answer(&op, invalid).is_err());
    }
}

#[test]
fn content_and_structured_values_remain_data() {
    let op = Operation::Read {
        name: "read",
        arguments: &json!({}),
        input_schema: &json!({"type":"object"}),
        approved: &[],
    };
    let text = json!({"type":"text", "text":r#"{"jsonrpc":"2.0","id":"s","method":"roots/list"}"#});
    let image = json!({"type":"image", "data":"AQ==", "mimeType":"image/png"});
    let resource = json!({"type":"resource", "resource":{"uri":"urn:example:book","text":"hello"}});
    let content = vec![text.clone(), image, resource, text];
    let mut result = json!({"resultType":"complete", "content":content});
    assert_eq!(
        answer(&op, result.clone()),
        Ok(Reply::Read {
            content: content.clone(),
            structured_content: None,
            is_error: false
        })
    );
    for value in [
        json!([{"task":{"taskId":"data"}}]),
        Value::Null,
        json!("hello"),
    ] {
        result["structuredContent"] = value.clone();
        result["isError"] = json!(true);
        assert_eq!(
            answer(&op, result.clone()),
            Ok(Reply::Read {
                content: content.clone(),
                structured_content: Some(value),
                is_error: true
            })
        );
    }
    for block in [
        json!({"type":"text"}),
        json!({"type":"audio"}),
        json!({"type":"other","text":"hi"}),
    ] {
        result["content"][0] = block;
        assert!(answer(&op, result.clone()).is_err());
    }
}

#[test]
fn form_and_opaque_state_are_not_tool_content_or_inverse_rpc() {
    let op = Operation::Read {
        name: "read",
        arguments: &json!({}),
        input_schema: &json!({"type":"object"}),
        approved: &[],
    };
    let inputs = json!({"q": {"method":"elicitation/create", "params":{
        "mode":"form", "message":"Which notebook?", "requestedSchema":{
            "type":"object", "properties":{"title":{"type":"string"}}, "required":["title"]
        }
    }}});
    let mut ask =
        json!({"resultType":"input_required", "inputRequests":inputs, "requestState":"x:2"});
    assert_eq!(
        answer(&op, ask.clone()),
        Ok(Reply::InputRequired {
            input_requests: Some(inputs),
            request_state: Some("x:2".into())
        })
    );
    assert!(answer(&Operation::ListTools { cursor: None }, ask.clone()).is_err());
    ask["inputRequests"]["q"]["params"]["requestedSchema"]["properties"]["title"]["type"] =
        json!("object");
    assert!(answer(&op, ask).is_err());
    assert_eq!(
        answer(
            &op,
            json!({"resultType":"input_required","inputRequests":{}})
        ),
        Ok(Reply::InputRequired {
            input_requests: Some(json!({})),
            request_state: None
        })
    );
    assert_eq!(
        answer(
            &op,
            json!({"resultType":"input_required","requestState":""})
        ),
        Ok(Reply::InputRequired {
            input_requests: None,
            request_state: Some(String::new())
        })
    );
    for invalid in [
        json!({}),
        json!({"inputRequests":[]}),
        json!({"inputRequests":{"q":null}}),
        json!({"inputRequests":{"q":{"method":"roots/list","params":{}}}}),
        json!({"inputRequests":{"q":{"method":"elicitation/create","params":{}}}}),
        json!({"requestState":0}),
        json!({"requestState":"s","content":[]}),
    ] {
        let mut result = invalid;
        result["resultType"] = json!("input_required");
        assert!(answer(&op, result).is_err());
    }
}
