//! `complete_message`: the one answer to a request, whole, in a JSON body or an event stream. Anything beside it, before
//! or after, that is no notification makes the reply unreadable, and a request of the server's own is told apart.

use pack_tool_connectors::bounds::ParseBounds;
use pack_tool_connectors::reply_wire::{ReplyFault, complete_message, read_reply};
use serde_json::{Value, json};

const JSON: Option<&str> = Some("application/json");
const SSE: Option<&str> = Some("text/event-stream");
const UNREADABLE: Result<Value, ReplyFault> = Err(ReplyFault::Unreadable);
const ASKED: Result<Value, ReplyFault> = Err(ReplyFault::ServerAsked);

fn read(kind: Option<&str>, bytes: impl AsRef<[u8]>, id: &Value) -> Result<Value, ReplyFault> {
    complete_message(kind, bytes.as_ref(), id, &ParseBounds::default())
}

fn event(value: &Value) -> String {
    format!("data: {value}\n\n")
}

fn result(id: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": {"tools": [1, null, {"text": "café"}]}})
}

fn error(code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "error": {"code": code, "message": message}})
}

/// The answer in a body and in a stream alike.
fn both(value: &Value, id: &Value) -> [Result<Value, ReplyFault>; 2] {
    [
        read(JSON, value.to_string(), id),
        read(SSE, event(value), id),
    ]
}

#[test]
fn piece() {
    for id in [
        json!(0),
        json!(-42),
        json!(u64::MAX),
        json!(1.0),
        json!(1.5),
        json!("req-1"),
        json!(""),
    ] {
        let whole = result(id.clone());
        assert_eq!(both(&whole, &id), [Ok(whole.clone()), Ok(whole)]);
    }
    let one = json!(1);
    let mut with_data = error(4001, "denied");
    with_data["error"]["data"] = json!({"reason": "policy"});
    for whole in [error(-32602, "bad"), error(0, ""), with_data] {
        assert_eq!(both(&whole, &one), [Ok(whole.clone()), Ok(whole)]);
    }

    // The media type alone says how the bytes are read.
    let whole = result(one.clone());
    for kind in [
        "APPLICATION/JSON",
        " \tapplication/json\t ; charset=\"UTF-8\"",
        "application/json;",
    ] {
        assert_eq!(
            read(Some(kind), whole.to_string(), &one),
            Ok(whole.clone()),
            "{kind}"
        );
    }
    let other = [
        None,
        Some(""),
        Some("text/plain"),
        Some("application/jsonl"),
        Some("application / json"),
        Some("application/json\r\n"),
    ];
    for kind in other {
        assert_eq!(read(kind, whole.to_string(), &one), UNREADABLE, "{kind:?}");
    }
    for (kind, bytes) in [(JSON, whole.to_string()), (SSE, event(&whole))] {
        let within = |reply_bytes| {
            let bounds = ParseBounds {
                reply_bytes,
                ..ParseBounds::default()
            };
            complete_message(kind, bytes.as_bytes(), &one, &bounds)
        };
        assert_eq!(within(bytes.len()), Ok(whole.clone()));
        assert_eq!(within(bytes.len() - 1), UNREADABLE);
    }

    envelopes(&one);
    streams(&one);
    server_requests(&one);
}

/// A message that is no whole answer to this very id.
fn envelopes(one: &Value) {
    for id in [json!(null), json!(true), json!([])] {
        assert_eq!(
            both(&json!({"jsonrpc": "2.0", "id": id, "result": {}}), &id),
            [UNREADABLE, UNREADABLE]
        );
    }
    let changed = |field: &str, value: Value| {
        let mut message = json!({"jsonrpc": "2.0", "id": 1, "result": {}});
        message[field] = value;
        message
    };
    for wrong in [
        json!({"id": 1, "result": {}}),
        json!({"jsonrpc": "2.0", "result": {}}),
        json!({"jsonrpc": "2.0", "id": 1}),
        json!({"jsonrpc": "2.0", "id": 1, "error": null}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 1}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"message": "bad"}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": "1", "message": "bad"}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 1.5, "message": "bad"}}),
        changed("jsonrpc", json!(2.0)),
        changed("jsonrpc", json!("1.0")),
        changed("id", json!(2)),
        changed("id", json!("1")),
        changed("id", json!(1.0)),
        changed("result", json!(null)),
        changed("result", json!([])),
        changed("error", json!({"code": 1, "message": "both"})),
        changed("params", json!({})),
        json!([result(json!(1))]),
    ] {
        assert_eq!(both(&wrong, one), [UNREADABLE, UNREADABLE], "{wrong}");
    }
    let whole = result(json!(1)).to_string();
    for raw in [
        "",
        "not json",
        &format!("\u{feff}{whole}"),
        &format!("{whole}{whole}"),
        &format!("data: {whole}\n\n"),
    ] {
        assert_eq!(read(JSON, raw, one), UNREADABLE, "{raw}");
    }
}

fn streams(one: &Value) {
    // Every line end, comments, other fields, a value over several lines, notifications before and after.
    let stream = concat!(
        "\u{feff}: a comment\r\n",
        "id: 0\r\nretry: 500\r\n\r\n",
        "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{\"progress\":1}}\r\r",
        ": data: {\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"elicitation/create\"}\n",
        "data: {\r\n: inside\ndata:  \"jsonrpc\": \"2.0\",\rdata\ndata:\"id\": 1,\r\ndata: \"result\": {}}\r\n\n",
        "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\n: the end\n",
    );
    let whole = json!({"jsonrpc": "2.0", "id": 1, "result": {}});
    assert_eq!(read(SSE, stream, one), Ok(whole.clone()));

    let good = event(&whole);
    let note = |message: Value| event(&message);
    let progress = "notifications/progress";
    let beside = [
        good.clone(),
        event(&error(-1, "x")),
        event(&result(json!(2))),
        "data: not json\n\n".into(),
        "data\n\n".into(),
        note(json!({"method": progress})),
        note(json!({"jsonrpc": "2.0", "id": null, "method": progress})),
        note(json!({"jsonrpc": "2.0", "method": ""})),
        note(json!({"jsonrpc": "2.0", "method": progress, "params": [1]})),
        note(json!({"jsonrpc": "2.0", "method": progress, "result": {}})),
        note(json!([{"jsonrpc": "2.0", "method": progress}])),
    ];
    for beside in beside {
        assert_eq!(
            read(SSE, format!("{good}{beside}"), one),
            UNREADABLE,
            "after: {beside}"
        );
        assert_eq!(
            read(SSE, format!("{beside}{good}"), one),
            UNREADABLE,
            "before: {beside}"
        );
    }
    let cut = good.trim_end();
    for stream in [
        "",
        ": only\n\n",
        cut,
        &format!("{cut}\n"),
        &format!("{good}event: x\n"),
        &format!("{good}: cut"),
    ] {
        assert_eq!(read(SSE, stream, one), UNREADABLE, "{stream:?}");
    }
    for bad in [b"data: \xff\n\n".as_slice(), b": \xff\n", b"event: \xff\n"] {
        assert_eq!(read(SSE, [good.as_bytes(), bad].concat(), one), UNREADABLE);
        assert_eq!(read(SSE, [bad, good.as_bytes()].concat(), one), UNREADABLE);
    }
}

/// A request of the server's own is told as one, whatever else the reply holds.
fn server_requests(one: &Value) {
    let ask = |id: Value| json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create"});
    let good = result(json!(1));
    for asked in [
        ask(json!(3)),
        ask(json!("s")),
        ask(json!(1.5)),
        json!([good, ask(json!(3))]),
    ] {
        assert_eq!(both(&asked, one), [ASKED, ASKED], "{asked}");
        for beside in [
            event(&good).as_bytes(),
            b"data: not json\n\n",
            b"data: \xff\n\n",
        ] {
            let asked = event(&asked);
            assert_eq!(read(SSE, [beside, asked.as_bytes()].concat(), one), ASKED);
            assert_eq!(read(SSE, [asked.as_bytes(), beside].concat(), one), ASKED);
        }
    }
    // The older reader takes a batch and a stream with no end.
    let bounds = ParseBounds::default();
    let batch = json!([{"jsonrpc": "2.0", "method": "notifications/progress"}, good]).to_string();
    let (message, _) = read_reply(None, batch.as_bytes(), 1, &bounds)
        .unwrap()
        .unwrap();
    assert_eq!(message, good);
    let open = event(&good);
    let (message, _) = read_reply(SSE, open.trim_end().as_bytes(), 1, &bounds)
        .unwrap()
        .unwrap();
    assert_eq!(message, good);
}
