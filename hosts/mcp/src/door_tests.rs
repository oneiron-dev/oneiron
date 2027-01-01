//! A local JSON-RPC peer for tests that exercise Server through its real transport.
use crate::{Replies, Server};
use host_node::forms::Forms;
use proofs_host::native::{StandInDoor, any_challenge};
use serde_json::{Value, json};
use std::path::PathBuf;

pub(crate) fn server() -> Server {
    Server {
        door: PathBuf::from("/nonexistent/door"),
        key: None,
        folder: None,
        place: None,
        forms: Forms::walked(&[]),
    }
}

pub(crate) struct Door(StandInDoor);

fn done(output: &Value) -> Value {
    json!({"result":{"answer":"done","output":output}})
}

impl Door {
    pub fn new(verbs: Value, output: Value) -> Self {
        Self::answering(verbs, done(&output))
    }

    pub fn answering(verbs: Value, answer: Value) -> Self {
        let detail = json!({"value":{"Map":{"notes.find":{"Text":"lines"}}}});
        Self::scripted(move |p| match p["verb"].as_str() {
            Some("pack.list_verbs") => done(&verbs),
            Some("setting.read") => done(&detail),
            Some("board.frame.build") => done(&board(&p["args"]["base"])),
            _ => answer.clone(),
        })
    }

    pub fn scripted(reply: impl Fn(&Value) -> Value + Send + Sync + 'static) -> Self {
        Self(StandInDoor::new(move |method, params| match method {
            "beat" => json!({"result":{"beat":true}}),
            "challenge" => json!({"result":any_challenge()}),
            _ => reply(params),
        }))
    }

    pub fn path(&self) -> PathBuf {
        self.0.door.clone()
    }

    pub fn server(&self) -> Server {
        Server {
            door: self.path(),
            ..server()
        }
    }

    pub fn at(&self, place: Value) -> Server {
        Server {
            place: Some(place.to_string()),
            ..self.server()
        }
    }

    pub fn calls_to(&self, verb: &str) -> Vec<Value> {
        self.calls()
            .into_iter()
            .filter(|p| p["verb"] == verb)
            .collect()
    }

    pub fn calls(&self) -> Vec<Value> {
        self.requests("call")
    }

    pub fn requests(&self, method: &str) -> Vec<Value> {
        self.0
            .heard()
            .into_iter()
            .filter(|(m, _)| !matches!(m.as_str(), "beat" | "challenge"))
            .map(|(name, params)| {
                assert_eq!(name, method);
                params
            })
            .collect()
    }
}

pub(crate) fn id_hex(byte: u8) -> String {
    format!("01{}", format!("{byte:02x}").repeat(32))
}

pub(crate) fn current(server: &Server, method: &str, params: Value, capabilities: Value) -> Value {
    let line = current_line(method, params, capabilities);
    serde_json::from_str(&server.answer(&line).unwrap()).unwrap()
}

pub(crate) fn current_line(method: &str, mut params: Value, capabilities: Value) -> String {
    params["_meta"] = metadata(capabilities);
    json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}).to_string()
}

fn metadata(capabilities: Value) -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion":"2026-07-28",
        "io.modelcontextprotocol/clientCapabilities":capabilities,
    })
}

pub(crate) fn board(base: &Value) -> Value {
    let delta = (!base.is_null()).then(|| json!({"base":base,"lines":[]}));
    json!({"frame":"f1","none":false,"state_text":"one task","sections":[],
        "delta":delta,"cut":{"sections_left_out":[]}})
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Wire {
    Legacy,
    Current,
}

impl Wire {
    pub fn more(self, s: &Server, r: &Replies, id: impl Into<Value>, cursor: &str) -> Value {
        self.tool(s, r, id, "reply_more", json!({"cursor":cursor}))
    }

    pub fn tool(
        self,
        s: &Server,
        r: &Replies,
        id: impl Into<Value>,
        name: &str,
        args: Value,
    ) -> Value {
        let params = json!({"name":name,"arguments":args});
        self.ask(s, r, id, "tools/call", params)
    }

    pub fn ask(
        self,
        s: &Server,
        r: &Replies,
        id: impl Into<Value>,
        method: &str,
        mut params: Value,
    ) -> Value {
        let id = id.into();
        if self == Self::Current {
            params["_meta"] = metadata(json!({}));
        }
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        let sent = s.answer_within(r, &request.to_string()).unwrap();
        assert!(r.budget == 0 || sent.len() <= r.budget, "{self:?}: {sent}");
        let frame: Value = serde_json::from_str(&sent).unwrap();
        assert_eq!(frame["id"], id);
        if let Some(result) = frame.get("result") {
            match self {
                Self::Current => assert_eq!(result["resultType"], "complete"),
                Self::Legacy => assert!(result.get("resultType").is_none()),
            }
        }
        frame
    }
}

pub(crate) fn text(result: &Value) -> &str {
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("{result}"))
}

pub(crate) fn cursor(result: &Value) -> Option<&str> {
    let name = text(result)
        .lines()
        .next()?
        .split_once(", cursor ")?
        .1
        .split_once(':')?
        .0;
    (name != "none").then_some(name)
}

pub(crate) fn pages(
    mut result: Value,
    mut next: impl FnMut(&str) -> Value,
) -> (String, Vec<String>) {
    let mut joined = String::new();
    let mut headers = Vec::new();
    let mut remaining = None;
    loop {
        assert_eq!(result["isError"], false, "{result}");
        let (line, body) = text(&result).split_once('\n').unwrap();
        let left = line
            .strip_prefix("[reply_more: ")
            .unwrap()
            .split_once(" bytes left, ")
            .unwrap()
            .0
            .parse::<usize>()
            .unwrap();
        if let Some(previous) = remaining {
            assert!(!body.is_empty());
            assert_eq!(previous, body.len() + left);
        }
        remaining = Some(left);
        joined.push_str(body);
        headers.push(line.to_owned());
        let Some(handle) = cursor(&result) else {
            assert_eq!(left, 0);
            assert!(line.contains(", cursor none:"));
            return (joined, headers);
        };
        result = next(handle);
    }
}
