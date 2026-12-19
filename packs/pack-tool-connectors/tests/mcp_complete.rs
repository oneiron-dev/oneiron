use pack_tool_connectors::bounds::ParseBounds;
use pack_tool_connectors::reply_wire::{ReplyFault, complete_message, read_reply};
use proptest::prelude::*;
use serde_json::{Value, json};

const JSON_CT: Option<&str> = Some("application/json");
const SSE_CT: Option<&str> = Some("text/event-stream");

fn bounds() -> ParseBounds {
    ParseBounds::default()
}

fn result_msg(id: &Value, payload: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": payload})
}

fn error_msg(id: &Value, error: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

fn sse_event(value: &Value, eol: &str) -> String {
    format!("data: {value}{eol}{eol}")
}

fn check_json_acceptance() {
    let ids = [
        json!(0),
        json!(7),
        json!(-42),
        json!(u64::MAX),
        json!(i64::MIN),
        json!(1.0),
        json!(1.5),
        json!(-3.25),
        json!("req-1"),
        json!(""),
    ];
    for id in &ids {
        let msg = result_msg(
            id,
            json!({
                "tools": [{"name": "search"}],
                "task": {"taskId": "t1", "pollInterval": 1500},
                "opaque": [1, true, null, {"nested": "café"}]
            }),
        );
        let bytes = serde_json::to_vec(&msg).unwrap();
        let got = complete_message(JSON_CT, &bytes, id, &bounds()).unwrap();
        assert_eq!(got, msg, "returns whole JSON-RPC object, not result alone");
        assert!(got.get("jsonrpc").is_some() && got.get("id").is_some());
    }

    for (raw, id) in [
        (
            br#"{"jsonrpc":"2.0","id":1.0,"result":{}}"#.as_slice(),
            json!(1.0),
        ),
        (
            br#"{"jsonrpc":"2.0","id":1.5,"result":{}}"#.as_slice(),
            json!(1.5),
        ),
    ] {
        let expected = result_msg(&id, json!({}));
        assert_eq!(complete_message(JSON_CT, raw, &id, &bounds()), Ok(expected));
    }

    let float_err = error_msg(&json!(1.5), json!({"code": -32602, "message": "bad"}));
    let float_err_bytes = serde_json::to_vec(&float_err).unwrap();
    assert_eq!(
        complete_message(JSON_CT, &float_err_bytes, &json!(1.5), &bounds()),
        Ok(float_err)
    );

    let empty_result = result_msg(&json!(1), json!({}));
    let padded = format!("  {empty_result}\r\n");
    assert_eq!(
        complete_message(JSON_CT, padded.as_bytes(), &json!(1), &bounds()),
        Ok(empty_result)
    );

    let errors = [
        json!({"code": -32602, "message": "invalid params"}),
        json!({"code": 0, "message": "", "data": null}),
        json!({"code": 4001, "message": "denied", "data": {"reason": "policy"}}),
        json!({"code": -32000, "message": "err", "data": ["a", 1]}),
        json!({"code": 1, "message": "text", "data": "detail"}),
    ];
    for err in errors {
        let msg = error_msg(&json!("e-1"), err);
        let bytes = serde_json::to_vec(&msg).unwrap();
        assert_eq!(
            complete_message(JSON_CT, &bytes, &json!("e-1"), &bounds()),
            Ok(msg)
        );
    }
}

fn check_media_types_and_bounds() {
    let id = json!("media-1");
    let msg = result_msg(&id, json!({"ok": true}));
    let json_bytes = serde_json::to_vec(&msg).unwrap();
    for ct in [
        "application/json",
        "APPLICATION/JSON",
        "Application/Json; charset=utf-8",
        " \tapplication/json\t ; charset=\"UTF-8\"; profile=mcp ",
        "application/json;charset=utf-8",
        "application/json;",
    ] {
        assert_eq!(
            complete_message(Some(ct), &json_bytes, &id, &bounds()),
            Ok(msg.clone()),
            "{ct}"
        );
    }

    let sse_bytes = sse_event(&msg, "\n").into_bytes();
    for ct in [
        "text/event-stream",
        "TEXT/EVENT-STREAM",
        "Text/Event-Stream; charset=utf-8",
        " \ttext/event-stream\t ; charset=\"UTF-8\"; v=2 ",
        "text/event-stream;charset=utf-8",
    ] {
        assert_eq!(
            complete_message(Some(ct), &sse_bytes, &id, &bounds()),
            Ok(msg.clone()),
            "{ct}"
        );
    }

    for bad_ct in [
        None,
        Some(""),
        Some("   "),
        Some("text/plain"),
        Some("text/html"),
        Some("application/problem+json"),
        Some("application/json-rpc"),
        Some("application/jsonl"),
        Some("text/event-stream-2"),
        Some("application / json"),
        Some("application/json\r\n"),
        Some("text/event-stream\n"),
    ] {
        assert_eq!(
            complete_message(bad_ct, &json_bytes, &id, &bounds()),
            Err(ReplyFault::Unreadable),
            "{bad_ct:?}"
        );
        assert_eq!(
            complete_message(bad_ct, &sse_bytes, &id, &bounds()),
            Err(ReplyFault::Unreadable),
            "{bad_ct:?}"
        );
    }

    let exact_json = ParseBounds {
        reply_bytes: json_bytes.len(),
        ..bounds()
    };
    let short_json = ParseBounds {
        reply_bytes: json_bytes.len() - 1,
        ..bounds()
    };
    assert_eq!(
        complete_message(JSON_CT, &json_bytes, &id, &exact_json),
        Ok(msg.clone())
    );
    assert_eq!(
        complete_message(JSON_CT, &json_bytes, &id, &short_json),
        Err(ReplyFault::Unreadable)
    );

    let exact_sse = ParseBounds {
        reply_bytes: sse_bytes.len(),
        ..bounds()
    };
    let short_sse = ParseBounds {
        reply_bytes: sse_bytes.len() - 1,
        ..bounds()
    };
    assert_eq!(
        complete_message(SSE_CT, &sse_bytes, &id, &exact_sse),
        Ok(msg)
    );
    assert_eq!(
        complete_message(SSE_CT, &sse_bytes, &id, &short_sse),
        Err(ReplyFault::Unreadable)
    );
}

fn check_sse_acceptance() {
    let id = json!("sse-7");
    let expected = result_msg(&id, json!({"text": "café 🍐", "nested": {"k": 1}}));
    let stream = concat!(
        "\u{feff}: open comment\r\n",
        "id: prime-0\r\nretry: 500\r\n\r\n",
        "event: message\r",
        "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",",
        "\"params\":{\"progress\":1,\"total\":2}}\r\r",
        ": data: {\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"elicitation/create\"}\n",
        "id: evt-2\n",
        "data: {\r\n",
        ": comment inside multiline data\n",
        "data:  \"jsonrpc\": \"2.0\",\r",
        "data\n",
        "data:\"id\": \"sse-7\",\r\n",
        "data: \"result\": {\"text\": \"café 🍐\", \"nested\": {\"k\": 1}}\n",
        "data: }\r\n\n",
        "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\n",
        ": trailing terminated comment\n"
    );
    assert_eq!(
        complete_message(SSE_CT, stream.as_bytes(), &id, &bounds()),
        Ok(expected)
    );

    let err = error_msg(&json!(9), json!({"code": -32601, "message": "not found"}));
    let notif = json!({"jsonrpc": "2.0", "method": "notifications/message", "params": {}});
    let cr_only = format!(": pre\rdata: {notif}\r\rdata: {err}\r\r");
    assert_eq!(
        complete_message(SSE_CT, cr_only.as_bytes(), &json!(9), &bounds()),
        Ok(err)
    );

    for (raw, id) in [
        (
            b"data: {\"jsonrpc\":\"2.0\",\"id\":1.0,\"result\":{}}\n\n".as_slice(),
            json!(1.0),
        ),
        (
            b"data: {\"jsonrpc\":\"2.0\",\"id\":1.5,\"result\":{}}\n\n".as_slice(),
            json!(1.5),
        ),
    ] {
        let expected = result_msg(&id, json!({}));
        let got = complete_message(SSE_CT, raw, &id, &bounds()).unwrap();
        assert_eq!(got, expected);
        assert!(got.get("jsonrpc").is_some() && got.get("id").is_some());
    }

    let float_err = error_msg(&json!(1.5), json!({"code": -32601, "message": "missing"}));
    let float_err_sse = sse_event(&float_err, "\n");
    assert_eq!(
        complete_message(SSE_CT, float_err_sse.as_bytes(), &json!(1.5), &bounds()),
        Ok(float_err)
    );
}

fn check_invalid_ids_and_envelopes() {
    let valid_body = br#"{"jsonrpc":"2.0","id":1,"result":{}}"#;
    for bad_expected_id in [json!(null), json!(true), json!(false), json!([]), json!({})] {
        let same_body = serde_json::to_vec(&json!({
            "jsonrpc": "2.0",
            "id": bad_expected_id,
            "result": {}
        }))
        .unwrap();
        assert_eq!(
            complete_message(JSON_CT, &same_body, &bad_expected_id, &bounds()),
            Err(ReplyFault::Unreadable),
            "bad expected id {bad_expected_id}"
        );
        assert_eq!(
            complete_message(JSON_CT, valid_body, &bad_expected_id, &bounds()),
            Err(ReplyFault::Unreadable),
            "bad expected id {bad_expected_id}"
        );
    }

    let id = json!(1);
    let invalid_envelopes = [
        json!({"id": 1, "result": {}}),
        json!({"jsonrpc": "1.0", "id": 1, "result": {}}),
        json!({"jsonrpc": 2.0, "id": 1, "result": {}}),
        json!({"jsonrpc": "2.0", "result": {}}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {}}),
        json!({"jsonrpc": "2.0", "id": "1", "result": {}}),
        json!({"jsonrpc": "2.0", "id": 1.0, "result": {}}),
        json!({"jsonrpc": "2.0", "id": null, "result": {}}),
        json!({"jsonrpc": "2.0", "id": 1}),
        json!({"jsonrpc": "2.0", "id": 1, "result": null}),
        json!({"jsonrpc": "2.0", "id": 1, "result": []}),
        json!({"jsonrpc": "2.0", "id": 1, "result": "ok"}),
        json!({"jsonrpc": "2.0", "id": 1, "result": 42}),
        json!({"jsonrpc": "2.0", "id": 1, "result": true}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {}, "error": {"code": 1, "message": "both"}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {}, "error": null}),
        json!({"jsonrpc": "2.0", "id": 1, "result": null, "error": {"code": 1, "message": "both"}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {}, "params": {}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": null}),
        json!({"jsonrpc": "2.0", "id": 1, "error": "boom"}),
        json!({"jsonrpc": "2.0", "id": 1, "error": []}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32602}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"message": "bad"}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": "-32602", "message": "bad"}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32602.5, "message": "bad"}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 1.0, "message": "bad"}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": true, "message": "bad"}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32602, "message": 123}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32602, "message": null}}),
        json!({"jsonrpc": "2.0", "id": null, "method": "notifications/progress"}),
        json!(null),
        json!(42),
        json!("hello"),
        json!(true),
        json!([]),
        json!([{"jsonrpc": "2.0", "id": 1, "result": {}}]),
        json!([
            {"jsonrpc": "2.0", "method": "notifications/progress"},
            {"jsonrpc": "2.0", "id": 1, "result": {}}
        ]),
    ];

    for bad in &invalid_envelopes {
        let json_bytes = serde_json::to_vec(bad).unwrap();
        assert_eq!(
            complete_message(JSON_CT, &json_bytes, &id, &bounds()),
            Err(ReplyFault::Unreadable),
            "json bad envelope {bad}"
        );
        let sse_bytes = sse_event(bad, "\n").into_bytes();
        assert_eq!(
            complete_message(SSE_CT, &sse_bytes, &id, &bounds()),
            Err(ReplyFault::Unreadable),
            "sse bad envelope {bad}"
        );
    }

    // Valid notification is still rejected in application/json.
    let notif = br#"{"jsonrpc":"2.0","method":"notifications/progress","params":{"progress":1}}"#;
    assert_eq!(
        complete_message(JSON_CT, notif, &id, &bounds()),
        Err(ReplyFault::Unreadable)
    );

    // Malformed raw JSON inputs: empty, invalid UTF-8, BOM, SSE body, trailing tokens.
    let raw_bad_json: [&[u8]; 7] = [
        b"",
        b"   ",
        b"not json",
        b"\xef\xbb\xbf{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}",
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"x\":\"\xff\"}}",
        b"data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n\n",
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}",
    ];
    for raw in raw_bad_json {
        assert_eq!(
            complete_message(JSON_CT, raw, &id, &bounds()),
            Err(ReplyFault::Unreadable)
        );
    }

    // Mismatched numeric IDs (integer vs float, distinct floats).
    assert_eq!(
        complete_message(
            JSON_CT,
            br#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            &json!(1.0),
            &bounds()
        ),
        Err(ReplyFault::Unreadable)
    );
    assert_eq!(
        complete_message(
            JSON_CT,
            br#"{"jsonrpc":"2.0","id":1.5,"result":{}}"#,
            &json!(1.0),
            &bounds()
        ),
        Err(ReplyFault::Unreadable)
    );
}

fn check_sse_rejections() {
    let id = json!(1);
    let ok_ev = sse_event(&result_msg(&id, json!({"ok": 1})), "\n");
    let ok_ev2 = sse_event(&result_msg(&id, json!({"ok": 2})), "\n");
    let err_ev = sse_event(&error_msg(&id, json!({"code": -1, "message": "x"})), "\n");
    let wrong_id_ev = sse_event(&result_msg(&json!(2), json!({})), "\n");
    let notif_ev = sse_event(
        &json!({"jsonrpc": "2.0", "method": "notifications/progress"}),
        "\n",
    );

    let bad_streams: Vec<Vec<u8>> = vec![
        // No terminal answer
        b"".to_vec(),
        b"\n\n".to_vec(),
        b": comment only\n\n".to_vec(),
        notif_ev.as_bytes().to_vec(),
        // Unterminated data events
        b"data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}".to_vec(),
        b"data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n".to_vec(),
        b"data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\r\n".to_vec(),
        b"data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\r".to_vec(),
        // Incomplete tails after a valid answer
        format!("{ok_ev}data: {{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}}")
            .into_bytes(),
        format!("{ok_ev}data: {{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}}\n")
            .into_bytes(),
        format!("{ok_ev}event: message\n").into_bytes(),
        format!("{ok_ev}id: e9\n").into_bytes(),
        format!("{ok_ev}: cut comment").into_bytes(),
        // Second terminal answer (all combinations)
        format!("{ok_ev}{ok_ev2}").into_bytes(),
        format!("{ok_ev}{ok_ev}").into_bytes(),
        format!("{ok_ev}{err_ev}").into_bytes(),
        format!("{err_ev}{ok_ev}").into_bytes(),
        format!("{err_ev}{err_ev}").into_bytes(),
        // Wrong id before or after answer
        format!("{wrong_id_ev}{ok_ev}").into_bytes(),
        format!("{ok_ev}{wrong_id_ev}").into_bytes(),
        // Bad data / empty data / batch before or after answer
        format!("data: not json\n\n{ok_ev}").into_bytes(),
        format!("{ok_ev}data: not json\n\n").into_bytes(),
        format!("data:\n\n{ok_ev}").into_bytes(),
        format!("{ok_ev}data:\n\n").into_bytes(),
        format!("data\n\n{ok_ev}").into_bytes(),
        format!("{ok_ev}data: [{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}}]\n\n")
            .into_bytes(),
        // Invalid notifications before or after answer
        format!(
            "{}{ok_ev}",
            sse_event(&json!({"method": "notifications/progress"}), "\n")
        )
        .into_bytes(),
        format!(
            "{ok_ev}{}",
            sse_event(
                &json!({"jsonrpc": "1.0", "method": "notifications/progress"}),
                "\n"
            )
        )
        .into_bytes(),
        format!(
            "{ok_ev}{}",
            sse_event(
                &json!({"jsonrpc": "2.0", "id": null, "method": "notifications/progress"}),
                "\n"
            )
        )
        .into_bytes(),
        format!(
            "{ok_ev}{}",
            sse_event(&json!({"jsonrpc": "2.0", "method": ""}), "\n")
        )
        .into_bytes(),
        format!(
            "{ok_ev}{}",
            sse_event(&json!({"jsonrpc": "2.0", "method": 123}), "\n")
        )
        .into_bytes(),
        format!(
            "{ok_ev}{}",
            sse_event(
                &json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": [1, 2]}),
                "\n"
            )
        )
        .into_bytes(),
        format!(
            "{ok_ev}{}",
            sse_event(
                &json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": "x"}),
                "\n"
            )
        )
        .into_bytes(),
        format!(
            "{ok_ev}{}",
            sse_event(
                &json!({"jsonrpc": "2.0", "method": "notifications/progress", "result": {}}),
                "\n"
            )
        )
        .into_bytes(),
        format!("{ok_ev}{}", sse_event(&json!({"foo": "bar"}), "\n")).into_bytes(),
        // Invalid UTF-8 in data, another event, field, or comment
        [ok_ev.as_bytes(), b": bad \xff comment\n"].concat(),
        [b": bad \xff comment\n".as_slice(), ok_ev.as_bytes()].concat(),
        [ok_ev.as_bytes(), b"data: \xff\n\n"].concat(),
        [b"data: \xff\n\n".as_slice(), ok_ev.as_bytes()].concat(),
        [b"event: \xff\n".as_slice(), ok_ev.as_bytes()].concat(),
        b"data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"x\":\"\xff\"}}\n\n".to_vec(),
        b"data: {\"jsonrpc\":\"2.0\",\"id\":3,\ndata: \xff\ndata: \"method\":\"ping\"}\n\n"
            .to_vec(),
        b"data: {\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n".to_vec(),
        // Raw JSON without SSE framing
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n\n".to_vec(),
    ];

    for (idx, stream) in bad_streams.iter().enumerate() {
        assert_eq!(
            complete_message(SSE_CT, stream, &id, &bounds()),
            Err(ReplyFault::Unreadable),
            "bad stream case #{idx}"
        );
    }
}

fn check_server_requests() {
    let id = json!(7);
    let ok_ev = sse_event(&result_msg(&id, json!({"ok": true})), "\n");
    let req_num = json!({"jsonrpc": "2.0", "id": 3, "method": "elicitation/create"});
    let req_str = json!({
        "jsonrpc": "2.0",
        "id": "srv-1",
        "method": "sampling/createMessage",
        "params": {"maxTokens": 16}
    });
    let req_float = json!({"jsonrpc": "2.0", "id": 1.0, "method": "ping"});
    let req_float_frac = json!({
        "jsonrpc": "2.0",
        "id": 1.5,
        "method": "ping",
        "params": {"k": 1}
    });
    let req_hybrid = json!({"jsonrpc": "2.0", "id": 7, "method": "x", "result": {}});
    let batch_with_req = json!([result_msg(&id, json!({})), req_str]);
    let batch_with_float_req = json!([result_msg(&id, json!({})), req_float]);

    for body in [
        &req_num,
        &req_str,
        &req_float,
        &req_float_frac,
        &req_hybrid,
        &batch_with_req,
        &batch_with_float_req,
    ] {
        let bytes = serde_json::to_vec(body).unwrap();
        assert_eq!(
            complete_message(JSON_CT, &bytes, &id, &bounds()),
            Err(ReplyFault::ServerAsked),
            "json server request {body}"
        );
    }

    let req_ev = sse_event(&req_num, "\n");
    let req_str_ev = sse_event(&req_str, "\n");
    let req_float_ev = sse_event(&req_float, "\n");
    let req_float_frac_ev = sse_event(&req_float_frac, "\n");
    let batch_req_ev = sse_event(&batch_with_req, "\n");
    let batch_float_req_ev = sse_event(&batch_with_float_req, "\n");
    let wrong_ev = sse_event(&result_msg(&json!(8), json!({})), "\n");

    let sse_server_asked = [
        req_ev.clone(),
        req_float_ev.clone(),
        req_float_frac_ev,
        format!("{req_ev}{ok_ev}"),
        format!("{ok_ev}{req_str_ev}"),
        format!("data: not json\n\n{req_ev}"),
        format!("{wrong_ev}{req_ev}"),
        format!("{ok_ev}{ok_ev}{req_ev}"),
        batch_req_ev,
        batch_float_req_ev,
    ];
    for (idx, stream) in sse_server_asked.iter().enumerate() {
        assert_eq!(
            complete_message(SSE_CT, stream.as_bytes(), &id, &bounds()),
            Err(ReplyFault::ServerAsked),
            "sse server asked #{idx}"
        );
    }

    let raw_sse_server_asked: Vec<Vec<u8>> = vec![
        b"data: {\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n\ndata: \xff\n\n".to_vec(),
        b"data: \xff\n\ndata: {\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n\n".to_vec(),
        [ok_ev.as_bytes(), b"data: \xff\n\n", req_ev.as_bytes()].concat(),
        [ok_ev.as_bytes(), req_ev.as_bytes(), b"data: \xff\n\n"].concat(),
        b"data: \xff\r\rdata: {\"jsonrpc\":\"2.0\",\"id\":1.0,\"method\":\"ping\"}\r\n\r\n"
            .to_vec(),
        [b": bad \xff comment\n".as_slice(), req_float_ev.as_bytes()].concat(),
    ];
    for (idx, stream) in raw_sse_server_asked.iter().enumerate() {
        assert_eq!(
            complete_message(SSE_CT, stream, &id, &bounds()),
            Err(ReplyFault::ServerAsked),
            "raw sse server asked #{idx}"
        );
    }

    let req_then_bad =
        b"data: {\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n\ndata: \xff\n\n";
    let exact = ParseBounds {
        reply_bytes: req_then_bad.len(),
        ..bounds()
    };
    let too_short = ParseBounds {
        reply_bytes: req_then_bad.len() - 1,
        ..bounds()
    };
    assert_eq!(
        complete_message(SSE_CT, req_then_bad, &id, &exact),
        Err(ReplyFault::ServerAsked)
    );
    assert_eq!(
        complete_message(SSE_CT, req_then_bad, &id, &too_short),
        Err(ReplyFault::Unreadable)
    );
}

fn check_legacy_read_reply_intact() {
    let batch = concat!(
        r#"[{"jsonrpc":"2.0","method":"notifications/progress"},"#,
        r#"{"jsonrpc":"2.0","id":7,"result":{"content":[]}}]"#
    )
    .as_bytes();
    let (msg, bytes) = read_reply(None, batch, 7, &bounds()).unwrap().unwrap();
    assert_eq!(msg["id"], 7);
    assert_eq!(bytes, batch);
    let (unterminated, _) = read_reply(
        Some("text/event-stream"),
        b"data: {\"id\":1,\"result\":{}}",
        1,
        &bounds(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(unterminated["id"], 1);
}

#[test]
fn piece() {
    check_json_acceptance();
    check_media_types_and_bounds();
    check_sse_acceptance();
    check_invalid_ids_and_envelopes();
    check_sse_rejections();
    check_server_requests();
    check_legacy_read_reply_intact();
}

fn arb_id() -> impl Strategy<Value = Value> {
    prop_oneof![
        any::<i64>().prop_map(|n| json!(n)),
        any::<u64>().prop_map(|n| json!(n)),
        (-1_000_000i32..=1_000_000i32).prop_map(|n| json!(f64::from(n) / 4.0)),
        "[a-zA-Z0-9_.:/-]{0,16}".prop_map(|s| json!(s)),
    ]
}

fn arb_eol() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("\n"), Just("\r\n"), Just("\r")]
}

proptest! {
    #[test]
    fn sse_round_trips_whole_answer_and_rejects_every_strict_prefix(
        id in arb_id(),
        is_error in any::<bool>(),
        code in any::<i64>(),
        text in "[a-zA-Z0-9 _-]{0,24}",
        eol1 in arb_eol(),
        eol2 in arb_eol(),
        with_bom in any::<bool>(),
        with_comment in any::<bool>(),
        with_notif in any::<bool>(),
    ) {
        let expected = if is_error {
            error_msg(&id, json!({"code": code, "message": text, "data": {"k": 1}}))
        } else {
            result_msg(&id, json!({"text": text, "nested": {"n": code}}))
        };
        let pretty = serde_json::to_string_pretty(&expected).unwrap();
        let mut body = String::new();
        if with_bom {
            body.push('\u{feff}');
        }
        if with_comment {
            body.push_str(": keepalive");
            body.push_str(eol1);
        }
        let end_eol = if eol1 == "\r" && eol2 == "\n" { "\r" } else { eol2 };
        if with_notif {
            let notif = json!({
                "jsonrpc": "2.0",
                "method": "notifications/progress",
                "params": {"p": 1}
            });
            body.push_str("data: ");
            body.push_str(&notif.to_string());
            body.push_str(eol1);
            body.push_str(end_eol);
        }
        for line in pretty.lines() {
            body.push_str("data: ");
            body.push_str(line);
            body.push_str(eol1);
        }
        body.push_str(end_eol);

        let bytes = body.as_bytes();
        let got = complete_message(
            Some("Text/Event-Stream; charset=UTF-8"),
            bytes,
            &id,
            &bounds(),
        );
        prop_assert_eq!(got, Ok(expected));

        // Every strict byte prefix before the final blank-line terminator is incomplete.
        for cut in 0..bytes.len() {
            let split_final_crlf = bytes[..cut].ends_with(b"\r")
                && bytes[cut..].starts_with(b"\n")
                && cut + 1 == bytes.len();
            if split_final_crlf {
                continue;
            }
            prop_assert_eq!(
                complete_message(SSE_CT, &bytes[..cut], &id, &bounds()),
                Err(ReplyFault::Unreadable),
                "cut at {} of {}",
                cut,
                bytes.len()
            );
        }
    }
}

proptest! {
    #[test]
    fn sse_server_request_precedes_invalid_utf8_and_invalid_utf8_blocks_ok(
        expected_id in arb_id(),
        req_id in arb_id(),
        eol1 in arb_eol(),
        eol2 in arb_eol(),
        req_first in any::<bool>(),
        with_answer in any::<bool>(),
        with_server_req in any::<bool>(),
    ) {
        let answer_ev = sse_event(&result_msg(&expected_id, json!({"ok": true})), eol1);
        let req_ev = sse_event(
            &json!({"jsonrpc": "2.0", "id": req_id, "method": "ping"}),
            eol2,
        );
        let bad_ev = [b"data: \xff".as_slice(), eol1.as_bytes(), eol1.as_bytes()].concat();

        let mut body = Vec::new();
        if with_answer {
            body.extend_from_slice(answer_ev.as_bytes());
        }
        if with_server_req {
            if req_first {
                body.extend_from_slice(req_ev.as_bytes());
                body.extend_from_slice(&bad_ev);
            } else {
                body.extend_from_slice(&bad_ev);
                body.extend_from_slice(req_ev.as_bytes());
            }
        } else {
            body.extend_from_slice(&bad_ev);
        }

        let expected = if with_server_req {
            Err(ReplyFault::ServerAsked)
        } else {
            Err(ReplyFault::Unreadable)
        };
        prop_assert_eq!(complete_message(SSE_CT, &body, &expected_id, &bounds()), expected);
    }
}
