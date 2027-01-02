//! Both wire revisions show the same IDs. A session records writes by full ID.
use host_mcp::Server;
use host_node::forms::Forms;
use proofs_host::native::{StandInDoor, any_challenge};
use proofs_host::program::fed;
use proofs_host::seats::Served;
use serde_json::{Value, json};
use std::process::Command;

const VIEW: &str = "notes.brief.view";
const WRITE: &str = "notes.create";

fn output(verb: &str, model: bool) -> Value {
    let id = if model {
        "nt5".into()
    } else {
        format!("01{}", "a1".repeat(32))
    };
    if verb == VIEW {
        json!({"note": {"note": id, "title": "Tides for pr12"}, "open": 2})
    } else {
        json!({"note": id, "version": 1})
    }
}

fn call(name: &str, arguments: Value) -> Value {
    json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":name,"arguments":arguments}})
}

fn server(door: &std::path::Path) -> Server {
    Server {
        door: door.into(),
        key: None,
        folder: None,
        place: None,
        forms: Forms::walked(&[]),
    }
}

fn shown(reply: &Value) -> &Value {
    let result = &reply["result"];
    assert_eq!(result["isError"], false, "{reply}");
    let text = result["content"][0]["text"].as_str().unwrap();
    let structured = &result["structuredContent"];
    let mut copy: Value = serde_json::from_str(text).unwrap();
    if let Some(start) = result["content"].get(1) {
        assert!(
            start["text"]
                .as_str()
                .unwrap()
                .starts_with(host_mcp::DOOR_START)
        );
        copy[host_mcp::START_FIELD] = start["text"].clone();
    }
    assert_eq!(&copy, structured);
    assert!(structured.get("model_output").is_none());
    structured
}

#[test]
fn only_a_projection_changes_the_view_and_an_unread_output_keeps_its_bytes() {
    for projected in [None, Some(Value::Null), Some(json!("nt5"))] {
        let mut original =
            json!({"answer":"done","output":null,"output_raw":"a1b2","receipt":{"written":0}});
        let mut raw = original.clone();
        // A call that names no receipt gets the id, end, actor and word of it: this one has none of them.
        original["receipt"] = json!({});
        if let Some(p) = &projected {
            raw["model_output"] = p.clone();
        }
        let door = StandInDoor::new(move |_, _| json!({"result":raw}));
        for view in ["whole", "model"] {
            let line = call(VIEW, json!({"view":view})).to_string();
            let response = server(&door.door).answer(&line).unwrap();
            let result = serde_json::from_str(&response).unwrap();
            let shown = shown(&result);
            if view == "model" && projected == Some(json!("nt5")) {
                let expected = json!({"answer":"done","output":"nt5","view":"model","receipt":{}});
                assert_eq!(shown, &expected);
            } else {
                assert_eq!(shown, &original);
            }
        }
    }
}

#[test]
fn cli_view_precedence_and_whole_ids_in_the_session_log() {
    if let Ok(words) = std::env::var("SERVES") {
        let words: Vec<String> = serde_json::from_str(&words).unwrap();
        host_mcp::command(&words, Vec::new).unwrap();
        return;
    }
    let door = StandInDoor::new(|method, params| {
        let verb = params["verb"].as_str().unwrap_or_default();
        let value = match (method, verb) {
            ("challenge", _) => return json!({"result": any_challenge()}),
            ("call", VIEW | WRITE) => output(verb, false),
            ("call", _) => json!([{"name": VIEW, "input":"notes.form.note_named",
                "output":"notes.form.brief","writes":false,"power":"memory.read","granted":true}]),
            _ => return json!({"result": {}}),
        };
        let mut result =
            json!({"answer":"done","output":value,"output_raw":"a1b2","receipt":{"written":0}});
        if params["id_view"] == "model" {
            result["model_output"] = output(verb, true);
        }
        json!({"result":result})
    });
    let cwd = door.door.parent().unwrap();
    let serve = |words: &[&str], env: &[(&str, &str)], requests: &[Value]| {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "cli_view_precedence_and_whole_ids_in_the_session_log",
                "--nocapture",
            ])
            .current_dir(cwd)
            .env_clear()
            .env("SERVES", json!(words).to_string())
            .env("ONEIRON_DOOR", &door.door)
            .envs(env.iter().copied());
        let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
        let out = fed(&mut child, input.as_bytes());
        let errors = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{errors}");
        let replies: Vec<Value> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .filter(|line| line.starts_with('{'))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let calls: Vec<Value> = door
            .heard()
            .into_iter()
            .filter(|(_, p)| p["verb"] == VIEW || p["verb"] == WRITE)
            .map(|(_, p)| p)
            .collect();
        let tools = requests
            .iter()
            .filter(|r| r["method"] == "tools/call")
            .count();
        assert_eq!(
            (replies.len(), calls.len()),
            (requests.len(), tools),
            "{errors}"
        );
        (replies, calls, errors)
    };
    for name in ["--full", "--start-at-door"] {
        std::os::unix::fs::symlink(&door.door, cwd.join(name)).unwrap();
    }
    let initialize = json!({"jsonrpc":"2.0","id":1,"method":"initialize"});
    let first_call = [initialize, call(VIEW, json!({}))];
    for (words, start) in [
        (&["mcp", "--door", "--full"][..], false),
        (&["mcp", "--door", "--start-at-door"], false),
        (&["mcp", "--start-at-door", "--door", "--full"], true),
    ] {
        let (replies, _, _) = serve(words, &[("ONEIRON_DOOR", "absent")], &first_call);
        let setup = replies[0]["result"]["instructions"].as_str().unwrap();
        assert_eq!(setup.contains(host_mcp::DOOR_START), start, "{words:?}");
        assert_eq!(replies[1]["result"]["isError"], false);
    }
    let (_, _, errors) = serve(&["mcp", "--full"], &[], &[]);
    assert!(errors.contains("--full is not supported"));
    let mut requests = Vec::new();
    for name in [VIEW, "notes_brief_view"] {
        for args in [
            json!({}),
            json!({"view":null}),
            json!({"view":"whole"}),
            json!({"view":"full"}),
            json!({"view":"model"}),
        ] {
            let mut request = call(name, args);
            requests.push(request.clone());
            request["params"]["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion":"2026-07-28",
                "io.modelcontextprotocol/clientCapabilities":{}
            });
            requests.push(request);
        }
    }
    for (flag, variable, model) in [
        (None, None, true),
        (Some("model"), None, true),
        (None, Some("model"), true),
        (Some("whole"), Some("model"), false),
        (Some("full"), Some("model"), false),
        (Some("model"), Some("whole"), true),
        (None, Some("whole"), false),
        (None, Some("full"), false),
        (None, Some("short"), true),
    ] {
        let mut words = vec!["mcp"];
        if let Some(view) = flag {
            words.extend(["--reply-view", view]);
        }
        let variable = variable.map(|v| ("ONEIRON_REPLY_VIEW", v));
        let (replies, calls, _) = serve(&words, variable.as_slice(), &requests);
        for ((reply, params), request) in replies.iter().zip(calls).zip(&requests) {
            let model = match request["params"]["arguments"]["view"].as_str() {
                Some(view) => view == "model",
                None => model,
            };
            let result = shown(reply);
            assert_eq!(params["id_view"] == "model", model, "{flag:?} {variable:?}");
            assert_eq!(result["output"], output(VIEW, model));
            assert_eq!(result.get("view"), model.then(|| json!("model")).as_ref());
        }
    }
    for words in [
        &["mcp", "--reply-view", "short"][..],
        &["mcp", "--reply-view"],
    ] {
        let (_, _, errors) = serve(words, &[], &[]);
        assert!(errors.contains("[--reply-view model|whole]"), "{errors}");
    }
    let folder = door.key_folder();
    let words = [
        "--as",
        folder.to_str().unwrap(),
        "mcp",
        "--reply-view",
        "model",
    ];
    let write = call(WRITE, json!({"args":{"title":"Tides"}}));
    let (replies, calls, _) = serve(&words, &[("ONEIRON_SESSION", "s1")], &[write]);
    assert_eq!(shown(&replies[0])["output"], output(WRITE, true));
    assert_eq!(calls[0]["id_view"], "model");
    assert!(calls[0]["as"].is_object());
    let noted: String = std::fs::read_dir(folder.join(host_node::hook::SESSIONS))
        .unwrap()
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    assert_eq!(noted.trim(), output(WRITE, false)["note"]);
}

#[test]
fn a_short_id_names_the_same_row_as_its_whole_id() {
    let home = Served::opening_bare(|_| {});
    let mut server = server(&home.door);
    server.place = Some(home.place.to_string());
    let output = |verb: &str, args: Value, view: &str| {
        let request = call(verb, json!({"args": args, "view": view})).to_string();
        let mut reply: Value = serde_json::from_str(&server.answer(&request).unwrap()).unwrap();
        let done = &mut reply["result"]["structuredContent"];
        assert_eq!(done["answer"], "done", "{verb}: {done}");
        done["output"].take()
    };
    let made = output("scope.make_room", Value::Null, "model");
    let [handle, full] = ["model", "whole"]
        .map(|view| output("scope.read_rooms", Value::Null, view)[0]["room"].take());
    assert_eq!(made, handle);
    let digits = full.as_str().unwrap();
    assert!(
        digits.len() == 66 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()),
        "{full}"
    );
    assert_ne!(handle, full);

    let roster = |room: &Value| {
        let asked = json!({"of": room, "within": {"from": null, "until": null}, "labels": true});
        output("scope.read_roster", asked, "whole")
    };
    let by_handle = roster(&handle);
    assert_eq!(by_handle["of"], full);
    assert_eq!(by_handle, roster(&full));
}
