//! Wire fixtures pinned to modelcontextprotocol/modelcontextprotocol
//! schema/2026-07-28/schema.json (SHA-256)
//! 2e3a8972df2154523045cd33e388f8856b3505cbcd7d38d048f3cd3cf6c5d937
//! and modelcontextprotocol/ext-events schema/beta/schema.json
//! 9ddab07ffa16820170ba750fb535de99404aba9798959c7ae70bb43a4f017a68.

use pack_tool_connectors::http_call::mcp::{Operation, Reply, decode, request, screen_headers};
use pack_tool_connectors::http_call::split_header_arguments;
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

#[test]
fn legacy_split_is_still_header_only() {
    let schema = json!({"type":"object","properties":{
        "Team":{"type":"string", "x-mcp-header":true},
        "switch":{"type":"boolean","x-mcp-header":"X-Switch"}
    }});
    let (body, mut pairs) =
        split_header_arguments(&schema, r#"{"Team":"red","switch":true,"n":2}"#).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"n":2})
    );
    pairs.sort();
    assert_eq!(
        pairs,
        [
            ("team".into(), "red".into()),
            ("x-switch".into(), "true".into())
        ]
    );
}

fn refuse_calls(input_schema: &Value, approved: &[String], name: &str, arguments: &Value) {
    let read = Operation::Read {
        name,
        arguments,
        input_schema,
        approved,
    };
    let poll = Operation::Poll {
        name,
        arguments,
        cursor: Some("more"),
        input_schema,
        approved,
    };
    for op in [read, poll] {
        assert!(
            request("r", "notebook", "3", &op).is_err(),
            "{input_schema} {arguments}"
        );
    }
}

fn refuse_schema(schema: Value, approved: &[String]) {
    assert!(screen_headers(&schema, approved).is_err(), "{schema}");
    refuse_calls(&schema, approved, "watch", &json!({}));
}

fn annotated(kind: &str, name: &str) -> Value {
    json!({"type":"object","properties":{"x":{"type":kind, "x-mcp-header":name}}})
}

#[test]
fn invalid_or_unapproved_declarations_fail_even_without_a_value() {
    for name in [
        "ACCEPT",
        "host",
        "Mcp-METHOD",
        "Mcp-Name",
        "MCP-protocol-version",
        "mcp-Session-id",
        "Mcp-Param-foo",
        "last-event-ID",
        "authorization",
        "Proxy-Authorization",
        "Cookie",
        "Content-Type",
        "content-length",
        "transfer-Encoding",
        "Connection",
        "Idempotency-Key",
        "UpGrade",
        "Trailer",
        "TE",
        "",
        "a b",
        "a:b",
        "a\n",
        "ü",
        "a\u{7f}",
    ] {
        refuse_schema(annotated("string", name), &[name.to_ascii_lowercase()]);
    }
    let approved = ["zone".to_owned()];
    refuse_schema(annotated("string", "Zone"), &[]);
    refuse_schema(annotated("string", "Zone"), &["zone".into(), "zone".into()]);
    for kind in ["object", "array", "number"] {
        refuse_schema(annotated(kind, "Zone"), &approved);
    }
    for alias in [json!(true), json!(false), json!(42), Value::Null] {
        let s =
            json!({"type":"object","properties":{"zone":{"type":"string","x-mcp-header":alias}}});
        refuse_schema(s, &approved);
    }
    let inner = annotated("string", "Zone");
    refuse_schema(json!({"type":"object","anyOf":[inner]}), &approved);
    refuse_schema(
        json!({"type":"object","properties":{"outer":inner}}),
        &approved,
    );
    refuse_schema(
        json!({"type":"object","properties":{
            "x":{"type":"string","x-mcp-header":"Zone"},
            "y":{"type":"integer","x-mcp-header":"zONE"}
        }}),
        &approved,
    );
}

#[test]
fn reject_bad_arguments_and_control_bytes_before_encoding() {
    let approved = ["zone".to_owned()];
    let schema = annotated("integer", "Zone");
    for x in [
        json!(1.5),
        json!(true),
        json!("1"),
        json!(9007199254740992_i64),
        json!(-9007199254740992_i64),
    ] {
        refuse_calls(&schema, &approved, "watch", &json!({"x":x}));
    }
    refuse_calls(&schema, &approved, "watch", &json!([]));
    refuse_calls(
        &annotated("boolean", "Zone"),
        &approved,
        "watch",
        &json!({"x":0}),
    );
    for bad in ["a\rb", "\n", "\0", "abc\tdef", "\u{7f}"] {
        refuse_calls(&schema, &approved, bad, &json!({}));
        refuse_calls(
            &annotated("string", "Zone"),
            &approved,
            "watch",
            &json!({"x":bad}),
        );
    }
}

proptest::proptest! {
    #[test]
    fn approved_values_stay_in_the_body_and_have_exactly_one_mirror(
        text in "[a-zA-Z0-9_-]*", flag in proptest::bool::ANY,
        count in -9_007_199_254_740_991i64..=9_007_199_254_740_991i64,
    ) {
        let input_schema = &json!({"type":"object", "properties":{
            "x":{"type":"string","x-mcp-header":"X-Trace"},
            "b":{"type":"boolean","x-mcp-header":"Enabled"},
            "n":{"type":"integer","x-mcp-header":"Count"}
        }});
        let approved = &["x-trace", "enabled", "count"].map(str::to_owned);
        let arguments = &json!({"x":text, "b":flag, "n":count});
        screen_headers(input_schema, approved).unwrap();
        let extra = [
            ("Mcp-Name", "notice"),
            ("Mcp-Param-X-Trace", text.as_str()),
            ("Mcp-Param-Enabled", if flag { "true" } else { "false" }),
            ("Mcp-Param-Count", &count.to_string()),
        ];
        let read = Operation::Read {name:"notice", arguments, input_schema, approved};
        let poll = Operation::Poll {
            name:"notice", arguments, input_schema, approved, cursor:Some("c")
        };
        assert_post(read, "tools/call", json!({"name":"notice", "arguments":arguments}),
            json!({"elicitation":{"form":{}}}), &extra);
        assert_post(poll, "events/poll",
            json!({"name":"notice", "arguments":arguments, "cursor":"c"}),
            json!({"extensions":{"io.modelcontextprotocol/events":{}}}), &extra);
    }
}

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
fn discovery_reports_only_live_ordered_evidence() {
    let op = Operation::Discover { events: true };
    let caps = json!({
        "tools":{"listChanged":true},
        "extensions":{"io.modelcontextprotocol/events":{"listChanged":false},
                      "io.modelcontextprotocol/tasks":{}}
    });
    let mut result = json!({
        "resultType":"complete", "capabilities":caps, "cacheScope":"private", "ttlMs":0,
        "supportedVersions":["next","2026-07-28","next"],
        "_meta":{"io.modelcontextprotocol/serverInfo":{"name":"notes","version":"2"}}
    });
    assert_eq!(
        answer(&op, result.clone()),
        Ok(Reply::Discovery {
            supported_versions: vec!["next".into(), "2026-07-28".into(), "next".into()],
            capabilities: caps
        })
    );
    result["supportedVersions"] = json!(["next", "prior"]);
    assert_eq!(
        answer(&op, result.clone()),
        Ok(Reply::Conflict {
            supported_versions: vec!["next".into(), "prior".into()]
        })
    );
    for (key, bad) in [
        ("capabilities", json!({"tools":{"listChanged":0}})),
        (
            "capabilities",
            json!({"extensions":{"io.modelcontextprotocol/events":null}}),
        ),
        ("capabilities", json!([])),
        ("cacheScope", json!("other")),
        ("ttlMs", json!(-1)),
        ("supportedVersions", json!(["2026-07-28", 42])),
    ] {
        let mut value = result.clone();
        value[key] = bad;
        assert!(answer(&op, value).is_err(), "{key}");
    }
}

#[test]
fn pages_keep_order_and_exclude_only_bad_header_declarations() {
    let tools = Operation::ListTools { cursor: Some("c") };
    let a = json!({"name":"a", "inputSchema":{"type":"object"}});
    let b = json!({"name":"b", "description":"list", "inputSchema":annotated("string","Zone")});
    let bad = json!({"name":"x", "inputSchema":annotated("number","Zone")});
    let mut page = json!({
        "resultType":"complete", "tools":[b,bad,a,b], "nextCursor":"c2",
        "cacheScope":"public", "ttlMs":30
    });
    assert_eq!(
        answer(&tools, page.clone()),
        Ok(Reply::Tools {
            tools: vec![b.clone(), a, b],
            next_cursor: Some("c2".into())
        })
    );
    for (field, value) in [
        ("tools", json!([{"name":"a"}])),
        (
            "tools",
            json!([{"name":"a", "inputSchema":{"type":"array"}}]),
        ),
        (
            "tools",
            json!([{"name":"a", "inputSchema":{"type":"object","properties":0}}]),
        ),
        ("nextCursor", Value::Null),
        ("ttlMs", json!(1.5)),
    ] {
        let mut invalid = page.clone();
        invalid[field] = value;
        assert!(answer(&tools, invalid).is_err());
    }
    page.as_object_mut().unwrap().remove("cacheScope");
    assert!(answer(&tools, page).is_err());

    let events = Operation::ListEvents { cursor: None };
    let push = json!({"name":"a", "delivery":["push"], "description":"changed",
        "inputSchema":{"type":"object"}, "payloadSchema":{}});
    let mut webhook = push.clone();
    webhook["delivery"] = json!(["webhook"]);
    let mut poll = push.clone();
    poll["delivery"] = json!(["poll", "push"]);
    let mut bad = push.clone();
    bad["inputSchema"] = annotated("array", "Zone");
    let response = json!({"resultType":"complete","events":[push,webhook,bad,poll,push]});
    assert_eq!(
        answer(&events, response.clone()),
        Ok(Reply::Events {
            events: vec![push.clone(), webhook, poll, push],
            next_cursor: None
        })
    );
    assert!(answer(&tools, response.clone()).is_err());
    for modes in [
        json!([]),
        json!("poll"),
        json!(["poll", "wrong"]),
        json!([false]),
    ] {
        let mut invalid = response.clone();
        invalid["events"][0]["delivery"] = modes;
        assert!(answer(&events, invalid).is_err());
    }
    for key in [
        "delivery",
        "name",
        "description",
        "payloadSchema",
        "inputSchema",
    ] {
        let mut invalid = response.clone();
        invalid["events"][0].as_object_mut().unwrap().remove(key);
        assert!(answer(&events, invalid).is_err());
    }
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

#[test]
fn require_matching_answer_and_july_discriminator() {
    let op = Operation::Read {
        name: "read",
        arguments: &json!({}),
        input_schema: &json!({"type":"object"}),
        approved: &[],
    };
    let result = json!({"resultType":"complete", "content":[]});
    for envelope in [
        json!({"jsonrpc":"2.0", "result":result}),
        json!({"jsonrpc":"2.0", "id":1, "result":result}),
        json!({"jsonrpc":"2.0", "id":"other", "result":result}),
        json!({"jsonrpc":"1.0", "id":"r", "result":result}),
        json!({"jsonrpc":"2.0", "id":"r", "method":"roots/list", "result":result}),
        json!({"jsonrpc":"2.0", "id":"r", "error":{"code":0,"message":""}, "result":result}),
        json!({"jsonrpc":"2.0", "id":"r", "method":"roots/list"}),
        json!([{"jsonrpc":"2.0", "id":"r", "result":result}]),
    ] {
        assert!(decode("r", &op, &envelope, &[]).is_err());
    }
    for wrong in [
        json!({"content":[]}),
        json!({"resultType":false,"content":[]}),
        json!({"resultType":"success", "content":[]}),
        json!({"resultType":"task", "content":[]}),
        json!({"resultType":"complete", "content":[],"task":{"taskId":"t","status":"done"}}),
        json!({"resultType":"complete", "content":[],"requestState":"more"}),
        json!({"resultType":"complete", "content":[], "isError":null}),
        json!({"resultType":"complete", "tools":[]}),
    ] {
        assert!(answer(&op, wrong).is_err());
    }
}

#[test]
fn version_error_needs_its_own_evidence() {
    let op = Operation::ListEvents { cursor: None };
    let rpc = |error: Value| {
        let msg = json!({"jsonrpc":"2.0", "id":"r", "error":error});
        decode("r", &op, &msg, &[])
    };
    let data = json!({"requested":"2026-07-28", "supported":["v2","v1"]});
    let mut error = json!({"message":"bad revision", "code":-32022, "data":data});
    assert_eq!(
        rpc(error.clone()),
        Ok(Reply::UnsupportedVersion {
            requested: "2026-07-28".into(),
            supported: vec!["v2".into(), "v1".into()]
        })
    );
    for bad in [
        Value::Null,
        json!({}),
        json!({"requested":"v", "supported":[false]}),
    ] {
        error["data"] = bad;
        assert!(rpc(error.clone()).is_err());
    }
    assert_eq!(
        rpc(json!({"message":"bad revision", "code":-32602, "data":data})),
        Ok(Reply::RpcError { code: -32602 })
    );
    assert!(rpc(json!({"code":-32022})).is_err());
    assert!(rpc(json!({"code":1.5,"message":"bad"})).is_err());
}
