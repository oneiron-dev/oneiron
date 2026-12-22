//! The requests and replies of the pin `2026-07-28`, as the schemas of modelcontextprotocol/modelcontextprotocol
//! (schema/2026-07-28) and modelcontextprotocol/ext-events (schema/beta) give them.

use pack_tool_connectors::http_call::mcp::{Operation, Reply, decode, request, screen_headers};
use serde_json::{Value, json};

/// The whole request of `op`: its method, its parameters beside the fixed `_meta`, and its own headers.
fn posts(op: Operation<'_>, method: &str, mut params: Value, able: &Value, own: &[(&str, &str)]) {
    let post = request("r-1", "notebook", "3", &op).unwrap();
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name": "notebook", "version": "3"},
        "io.modelcontextprotocol/clientCapabilities": able,
    });
    let wanted = json!({"jsonrpc": "2.0", "id": "r-1", "method": method, "params": params});
    assert_eq!(serde_json::from_slice::<Value>(&post.body).unwrap(), wanted);
    let fixed = [
        ("content-type", "application/json"),
        ("accept", "application/json, text/event-stream"),
        ("mcp-protocol-version", "2026-07-28"),
        ("mcp-method", method),
    ];
    let lower = |(name, value): (&str, &str)| (name.to_lowercase(), value.to_string());
    let mut wanted: Vec<_> = fixed
        .iter()
        .chain(own)
        .map(|header| lower(*header))
        .collect();
    let mut sent: Vec<_> = post.headers.iter().map(|(k, v)| lower((k, v))).collect();
    (wanted.sort(), sent.sort());
    assert_eq!((post.method.as_ref(), sent), ("POST", wanted));
}

#[test]
fn piece() {
    let (none, events) = (
        json!({}),
        json!({"extensions": {"io.modelcontextprotocol/events": {}}}),
    );
    posts(
        Operation::Discover { events: false },
        "server/discover",
        json!({}),
        &none,
        &[],
    );
    posts(
        Operation::Discover { events: true },
        "server/discover",
        json!({}),
        &events,
        &[],
    );
    posts(
        Operation::ListTools { cursor: None },
        "tools/list",
        json!({}),
        &none,
        &[],
    );
    let cursor = Some("c");
    posts(
        Operation::ListTools { cursor },
        "tools/list",
        json!({"cursor": "c"}),
        &none,
        &[],
    );
    posts(
        Operation::ListEvents { cursor },
        "events/list",
        json!({"cursor": "c"}),
        &events,
        &[],
    );
    assert!(request("", "notebook", "3", &Operation::ListTools { cursor: None }).is_err());

    // Each approved header argument travels as its header too; text a header cannot hold, in base64.
    let field = |kind: &str, header: &str| json!({"type": kind, "x-mcp-header": header});
    let schema = json!({"type": "object", "properties": {
        "region": field("string", "Zone"), "note": field("string", "Text"), "lit": field("string", "Literal"),
        "rev": field("integer", "Revision"), "eager": field("boolean", "Fast"),
        "missing": field("boolean", "Flag"), "absent": field("string", "Tag"),
    }});
    let args = json!({
        "region": "Hello, 世界", "note": " padded ", "lit": "=?base64?literal?=", "rev": -9007199254740991_i64,
        "eager": false, "absent": null, "_meta": {"roots": {}}, "other": {"method": "roots/list"},
    });
    let approved =
        ["zone", "text", "literal", "revision", "fast", "flag", "tag"].map(str::to_owned);
    let own = [
        ("mcp-name", "=?base64?w6k=?="),
        ("mcp-param-zone", "=?base64?SGVsbG8sIOS4lueVjA==?="),
        ("mcp-param-text", "=?base64?IHBhZGRlZCA=?="),
        ("mcp-param-literal", "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="),
        ("mcp-param-revision", "-9007199254740991"),
        ("mcp-param-fast", "false"),
    ];
    screen_headers(&schema, &approved).unwrap();
    let read = Operation::Read {
        name: "é",
        arguments: &args,
        input_schema: &schema,
        approved: &approved,
    };
    let params = json!({"name": "é", "arguments": args});
    posts(
        read,
        "tools/call",
        params,
        &json!({"elicitation": {"form": {}}}),
        &own,
    );
    for cursor in [None, Some("again")] {
        let poll = Operation::Poll {
            name: "é",
            arguments: &args,
            cursor,
            input_schema: &schema,
            approved: &approved,
        };
        let params = json!({"name": "é", "arguments": args, "cursor": cursor});
        posts(poll, "events/poll", params, &events, &own);
    }
}

/// The reply to `op` with this result; its headers say nothing.
fn answer(op: &Operation<'_>, result: Value) -> Result<Reply, String> {
    let envelope = json!({"jsonrpc": "2.0", "id": "r", "result": result});
    let headers = [
        ("Mcp-Session-Id", "ignored"),
        ("MCP-Protocol-Version", "other"),
    ];
    decode(
        "r",
        op,
        &envelope,
        &headers.map(|(k, v)| (k.into(), v.into())),
    )
}

fn read<'a>(schema: &'a Value) -> Operation<'a> {
    Operation::Read {
        name: "read",
        arguments: schema,
        input_schema: schema,
        approved: &[],
    }
}

/// The value with the field at `path` set to `value`.
fn with(whole: &Value, path: &str, value: Value) -> Value {
    let (parent, field) = path.rsplit_once('/').unwrap();
    let mut changed = whole.clone();
    changed.pointer_mut(parent).unwrap()[field] = value;
    changed
}

#[test]
fn poll_checks_the_subscription_and_preserves_occurrences() {
    let schema = json!({"type": "object"});
    let op = Operation::Poll {
        name: "change",
        arguments: &schema,
        cursor: Some("from"),
        input_schema: &schema,
        approved: &[],
    };
    let event = |id: &str| json!({"name": "change", "timestamp": "2026-03-01T10:04:30.123Z", "eventId": id, "data": {}});
    let events = vec![event("2"), event("1"), event("2")];
    let whole = json!({"resultType": "complete", "events": events, "truncated": true, "hasMore": false, "nextPollMs": 0});
    for (given, cursor) in [(Value::Null, None), (json!("to"), Some("to".to_owned()))] {
        let poll = Reply::Poll {
            events: events.clone(),
            cursor,
            truncated: true,
            has_more: false,
            next_poll_ms: 0,
        };
        assert_eq!(answer(&op, with(&whole, "/cursor", given)), Ok(poll));
    }
    for (path, bad) in [
        ("/events/1/eventId", json!(2)),
        ("/events/1/name", json!("another")),
        ("/events/1/timestamp", json!("2026-02-30T00:00:00Z")),
        ("/events/1/data", json!([])),
        ("/cursor", json!(1)),
        ("/hasMore", json!(1)),
        ("/truncated", Value::Null),
        ("/nextPollMs", json!(-1)),
        ("/nextPollMs", json!(1.5)),
    ] {
        assert!(answer(&op, with(&whole, path, bad)).is_err(), "{path}");
    }
}

/// Content that looks like a message of the protocol is content.
#[test]
fn content_and_structured_values_remain_data() {
    let schema = json!({"type": "object"});
    let op = read(&schema);
    let content = vec![
        json!({"type": "text", "text": r#"{"jsonrpc":"2.0","id":"s","method":"roots/list"}"#}),
        json!({"type": "image", "data": "AQ==", "mimeType": "image/png"}),
        json!({"type": "resource", "resource": {"uri": "urn:example:book", "text": "hello"}}),
    ];
    let whole = json!({"resultType": "complete", "content": content, "isError": true});
    let told = |structured_content| Reply::Read {
        content: content.clone(),
        structured_content,
        is_error: true,
    };
    assert_eq!(answer(&op, whole.clone()), Ok(told(None)));
    for value in [
        json!([{"task": {"taskId": "data"}}]),
        Value::Null,
        json!("hello"),
    ] {
        let structured = with(&whole, "/structuredContent", value.clone());
        assert_eq!(answer(&op, structured), Ok(told(Some(value))));
    }
    for block in [
        json!({"type": "text"}),
        json!({"type": "audio"}),
        json!({"type": "other", "text": "hi"}),
    ] {
        assert!(answer(&op, with(&whole, "/content", json!([block]))).is_err());
    }
}

#[test]
fn form_and_opaque_state_are_not_tool_content_or_inverse_rpc() {
    let schema = json!({"type": "object"});
    let op = read(&schema);
    let form = json!({"type": "object", "properties": {"title": {"type": "string"}}, "required": ["title"]});
    let params = json!({"mode": "form", "message": "Which notebook?", "requestedSchema": form});
    let inputs = json!({"q": {"method": "elicitation/create", "params": params}});
    let asked = |fields: Value| {
        with(
            &json!({"r": fields}),
            "/r/resultType",
            json!("input_required"),
        )["r"]
            .clone()
    };
    let whole = asked(json!({"inputRequests": inputs, "requestState": "x:2"}));
    let told = |input_requests, state: Option<&str>| Reply::InputRequired {
        input_requests,
        request_state: state.map(Into::into),
    };
    assert_eq!(
        answer(&op, whole.clone()),
        Ok(told(Some(inputs), Some("x:2")))
    );
    assert_eq!(
        answer(&op, asked(json!({"inputRequests": {}}))),
        Ok(told(Some(json!({})), None))
    );
    assert_eq!(
        answer(&op, asked(json!({"requestState": ""}))),
        Ok(told(None, Some("")))
    );
    assert!(answer(&Operation::ListTools { cursor: None }, whole.clone()).is_err());
    let nested = "/inputRequests/q/params/requestedSchema/properties/title/type";
    for wrong in [
        with(&whole, nested, json!("object")),
        asked(json!({})),
        asked(json!({"inputRequests": []})),
        asked(json!({"inputRequests": {"q": null}})),
        asked(json!({"inputRequests": {"q": {"method": "roots/list", "params": {}}}})),
        asked(json!({"inputRequests": {"q": {"method": "elicitation/create", "params": {}}}})),
        asked(json!({"requestState": 0})),
        asked(json!({"requestState": "s", "content": []})),
    ] {
        assert!(answer(&op, wrong.clone()).is_err(), "{wrong}");
    }
}
