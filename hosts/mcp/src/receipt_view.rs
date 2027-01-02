//! THE RECEIPT OF A TOOL'S REPLY: the door's receipt lists every row the act wrote, each key as a list of its bytes,
//! and is far larger than the answer of a small read. A reply carries what a caller acts on: the act's id, how it
//! ended, who the door proved the caller to be, its word and whether the read was cut. One call asks for more, or for
//! nothing, in [`RECEIPT_FIELD`].
//!
//! Only the MCP reply is shaped here. The door's own callers read the whole receipt as the Gate wrote it.
//!
//! [`ReceiptMode::apply`] stands before the reply's text and its structured copy are made, so both say the same.

use serde_json::{Map, Value, json};

/// The field of a tool's arguments, beside `args`, that names the receipt of this one reply.
pub(super) const RECEIPT_FIELD: &str = "receipt";

const RECEIPT_HELP: &str = "The default \"minimal\" returns {id, end, actor[, word][, partial]}. \
    \"none\" omits the receipt. \"full\" returns the door's full receipt, each key in changed \
    as hex.";

/// A row key may have any length. An id under another name is known by its own.
const ID_BYTES: usize = 33;

/// How much of the door's receipt a reply carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ReceiptMode {
    /// What a call gets when it names nothing.
    #[default]
    Minimal,
    None,
    Full,
}

impl ReceiptMode {
    /// What a tool's schema says of [`RECEIPT_FIELD`].
    pub(super) fn schema() -> Value {
        json!({
            "type": "string",
            "enum": ["minimal", "none", "full"],
            "description": RECEIPT_HELP,
        })
    }

    pub(super) fn of_call(named: Option<&Value>) -> Result<ReceiptMode, crate::Failed> {
        match named {
            None | Some(Value::Null) => Ok(ReceiptMode::Minimal),
            Some(Value::Bool(whole)) => Ok(if *whole {
                ReceiptMode::Full
            } else {
                ReceiptMode::None
            }),
            Some(value) => match value.as_str() {
                Some("minimal") => Ok(ReceiptMode::Minimal),
                Some("none") => Ok(ReceiptMode::None),
                Some("full") => Ok(ReceiptMode::Full),
                _ => Err((
                    -32602,
                    format!("`{RECEIPT_FIELD}` must be minimal, none or full"),
                )),
            },
        }
    }

    /// Shape the receipt of a done or held answer, and the one a refusal carries in its data.
    pub(super) fn apply(self, answer: &mut Value) {
        for holder in ["/result", "/error/data"] {
            if let Some(fields) = answer.pointer_mut(holder).and_then(Value::as_object_mut) {
                self.shape(fields);
            }
        }
    }

    fn shape(self, fields: &mut Map<String, Value>) {
        if self == ReceiptMode::None {
            fields.remove(RECEIPT_FIELD);
            return;
        }
        let Some(receipt) = fields.get_mut(RECEIPT_FIELD) else {
            return;
        };
        if self == ReceiptMode::Minimal
            && let Some(kept) = receipt.as_object_mut()
        {
            kept.retain(|name, value| match name.as_str() {
                "id" | "end" | "actor" => true,
                "word" => !value.is_null(),
                "partial" => *value == Value::Bool(true),
                _ => false,
            });
        }
        format_receipt_keys(receipt);
    }
}

/// Every row key and id in the receipt that is a list of bytes becomes its lowercase hex.
fn format_receipt_keys(receipt: &mut Value) {
    match receipt {
        Value::Array(items) => {
            for item in items {
                hex_or_within(item, false);
            }
        }
        Value::Object(fields) => {
            for (name, value) in fields {
                hex_or_within(value, matches!(name.as_str(), "key" | "id"));
            }
        }
        _ => {}
    }
}

fn hex_or_within(value: &mut Value, named: bool) {
    match hex_of(value, named) {
        Some(hex) => *value = Value::String(hex),
        None => format_receipt_keys(value),
    }
}

fn hex_of(value: &Value, named: bool) -> Option<String> {
    let bytes = value.as_array()?;
    if !named && bytes.len() != ID_BYTES {
        return None;
    }
    bytes
        .iter()
        .map(|byte| {
            let byte = u8::try_from(byte.as_u64()?).ok()?;
            Some(format!("{byte:02x}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door_tests::{
        Door, Wire,
        Wire::{Current, Legacy},
        id_hex, text,
    };
    use crate::{Replies, Server};

    const BOTH: [Wire; 2] = [Legacy, Current];

    fn bytes(byte: u8) -> Value {
        let mut id = vec![byte; ID_BYTES];
        id[0] = 1;
        json!(id)
    }

    /// The receipt of a small read as the door gives it.
    fn door_receipt() -> Value {
        let tables = ["gate.call", "gate.measurement", "grant.nonce", "run.try"];
        let changed: Vec<_> = (0..12u8)
            .map(|at| json!({"table":tables[usize::from(at) % tables.len()],"key":bytes(at)}))
            .collect();
        json!({
            "id":id_hex(1),"call":id_hex(2),"verb":"codemode.execute",
            "actor":{"kind":"Person","id":id_hex(3)},"for_whom":{"kind":"Person","id":id_hex(3)},
            "place":{"world":id_hex(4),"facet":"Whole","relationship":"Whole","project":"Whole"},
            "at":1_798_000_000_000_u64,"machine":id_hex(5),"under":[id_hex(6)],"end":"Applied",
            "word":null,"changed":changed,"acts":[id_hex(7)],"outer":null,"proved":"by key",
            "versions_beside":[{"table":"memory.entity","key":bytes(0xab)}],
        })
    }

    fn done() -> Value {
        json!({"result":{"answer":"done","output":"ok","receipt":door_receipt()}})
    }

    fn door(code_mode: bool, answer: Value) -> Door {
        let verbs = json!([
            {"name":"notes.find","granted":true},
            {"name":"codemode.execute","granted":code_mode},
            {"name":"codemode.resume","granted":code_mode},
        ]);
        Door::answering(verbs, answer)
    }

    fn call(server: &Server, wire: Wire, tool: &str, args: Value) -> Value {
        wire.tool(server, &Replies::new(0), 1, tool, args)
    }

    /// The structured copy of a dispatched call, with its text checked to say the same.
    fn replied(server: &Server, wire: Wire, receipt: Value) -> Value {
        let args = json!({"verb":"notes.find","receipt":receipt});
        let mut result = call(server, wire, "call", args)["result"].take();
        let copy = result["structuredContent"].take();
        assert_eq!(serde_json::from_str::<Value>(text(&result)).unwrap(), copy);
        copy
    }

    /// What a reply keeps of [`door_receipt`] when its call names no receipt.
    fn minimal_receipt() -> Value {
        json!({"id":id_hex(1),"end":"Applied","actor":{"kind":"Person","id":id_hex(3)}})
    }

    #[test]
    fn a_reply_says_only_the_receipts_id_end_actor_word_and_cut_read_by_default() {
        let door = door(false, done());
        let whole = door_receipt().to_string().len();
        for wire in BOTH {
            for named in [Value::Null, json!("minimal")] {
                let receipt = replied(&door.server(), wire, named)["receipt"].take();
                assert_eq!(receipt, minimal_receipt());
                assert!(receipt.to_string().len() * 10 < whole, "{receipt}");
            }
        }
        for (word, partial) in [(Value::Null, false), (json!("notes.cut"), true)] {
            let (mut answer, mut said) = (done(), minimal_receipt());
            if partial {
                said["word"] = word.clone();
                said["partial"] = json!(true);
            }
            answer["result"]["receipt"]["word"] = word;
            answer["result"]["receipt"]["partial"] = json!(partial);
            ReceiptMode::default().apply(&mut answer);
            assert_eq!(answer["result"]["receipt"], said);
        }
    }

    #[test]
    fn a_call_that_wants_no_receipt_gets_none() {
        let door = door(false, done());
        for wire in BOTH {
            for named in [json!("none"), json!(false)] {
                assert_eq!(
                    replied(&door.server(), wire, named),
                    json!({"answer":"done","output":"ok"})
                );
            }
        }
    }

    #[test]
    fn a_full_receipt_keeps_every_field_and_says_each_key_as_hex() {
        let door = door(false, done());
        let mut wanted = door_receipt();
        for (at, row) in (0u8..).zip(wanted["changed"].as_array_mut().unwrap()) {
            row["key"] = json!(id_hex(at));
        }
        wanted["versions_beside"][0]["key"] = json!(id_hex(0xab));
        for wire in BOTH {
            for named in [json!("full"), json!(true)] {
                assert_eq!(replied(&door.server(), wire, named)["receipt"], wanted);
            }
        }
        // A row key has the length its table gives it. A list that holds no bytes stays a list.
        let mut short = json!({"result":{"receipt":{"changed":[
            {"table":"a","key":[0,255]},{"table":"b","key":[256]}
        ],"under":[]}}});
        ReceiptMode::Full.apply(&mut short);
        assert_eq!(
            short["result"]["receipt"],
            json!({"changed":[{"table":"a","key":"00ff"},{"table":"b","key":[256]}],"under":[]})
        );
    }

    #[test]
    fn a_receipt_no_mode_names_is_refused_before_the_door_is_asked() {
        let (fallback, code) = (door(false, done()), door(true, done()));
        for bad in [
            json!("verbose"),
            json!(""),
            json!(123),
            json!([]),
            json!({}),
        ] {
            for (door, tool, mut args) in [
                (&code, "execute", json!({"code":"notes.find({})"})),
                (&code, "resume", json!({"run_ref":"01"})),
                (&fallback, "call", json!({"verb":"notes.find"})),
                (&fallback, "notes_find", json!({"args":{}})),
            ] {
                args["receipt"] = bad.clone();
                for wire in BOTH {
                    let error = &call(&door.server(), wire, tool, args.clone())["error"];
                    assert_eq!(error["code"], -32602, "{tool} {bad}");
                    let why = error["message"].as_str().unwrap();
                    for word in ["receipt", "minimal", "none", "full"] {
                        assert!(why.contains(word), "{word} in {why}");
                    }
                    assert!(door.calls().is_empty(), "{tool} {bad} reached the door");
                }
            }
        }
    }

    #[test]
    fn a_refusals_receipt_takes_the_same_mode() {
        let mut receipt = door_receipt();
        receipt["end"] = json!("Refused");
        receipt["word"] = json!("grant.missing_power");
        let data = json!({"word":"grant.missing_power","receipt":receipt});
        let refusal = json!({"error":{"code":1,"message":"refused","data":data}});
        let door = door(false, refusal);
        for wire in BOTH {
            let data = |receipt: &str| {
                let args = json!({"verb":"notes.find","receipt":receipt});
                let mut reply = call(&door.server(), wire, "call", args);
                assert_eq!(reply["result"]["isError"], true);
                reply["result"]["structuredContent"]["error"]["data"].take()
            };
            let mut said = minimal_receipt();
            said["end"] = json!("Refused");
            said["word"] = json!("grant.missing_power");
            assert_eq!(data("minimal")["receipt"], said);
            assert_eq!(data("none"), json!({"word":"grant.missing_power"}));
            assert_eq!(data("full")["receipt"]["changed"][9]["key"], id_hex(9));
        }
    }

    #[test]
    fn every_tool_that_calls_a_verb_lists_and_takes_the_receipt_field() {
        let (fallback, code) = (door(false, done()), door(true, done()));
        let flat = Replies::new(0).with_exposed_tools(["notes"]);
        for wire in BOTH {
            for (door, replies, tool, mut args) in [
                (
                    &code,
                    &Replies::new(0),
                    "execute",
                    json!({"code":"finish(1)"}),
                ),
                (&code, &Replies::new(0), "resume", json!({"run_ref":"01"})),
                (
                    &fallback,
                    &Replies::new(0),
                    "call",
                    json!({"verb":"notes.find"}),
                ),
                (&fallback, &flat, "notes_find", json!({"args":{}})),
            ] {
                let server = door.server();
                let listed = wire.ask(&server, replies, 1, "tools/list", json!({}));
                let tools = listed["result"]["tools"].as_array().unwrap();
                let listed = tools.iter().find(|t| t["name"] == tool).unwrap();
                assert_eq!(
                    listed["inputSchema"]["properties"]["receipt"]["enum"],
                    json!(["minimal", "none", "full"]),
                    "{tool}"
                );
                for (mode, fields) in [("minimal", Some(3)), ("none", None), ("full", Some(16))] {
                    args["receipt"] = json!(mode);
                    let reply = wire.tool(&server, replies, 1, tool, args.clone());
                    assert_eq!(reply["result"]["isError"], false, "{tool}: {reply}");
                    let receipt = reply["result"]["structuredContent"].get("receipt");
                    let held = receipt.map(|r| r.as_object().unwrap().len());
                    assert_eq!(held, fields, "{tool} {mode}");
                }
                // The field is the reply's: the verb is never told it.
                assert!(
                    door.calls()
                        .iter()
                        .all(|c| c.get("receipt").is_none() && c["args"].get("receipt").is_none())
                );
            }
        }
    }
}
