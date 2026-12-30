//! The model's view of a tool's reply, which a session has with nothing set: it shows the vault's short numbers, and the
//! session's own note of what it wrote keeps the full id. Full ids are for a session or a call that asks for them. The
//! door is a stand-in that gives the model's output beside the full one to a call that asks for it; in the last test it is
//! a real vault's, which gives its short numbers itself.

use host_mcp::Server;
use host_node::door::{ask, door_in, new_world_place};
use host_node::forms::Forms;
use proofs_host::Machine;
use proofs_host::native::{StandInDoor, any_challenge};
use proofs_host::program::{fed, wait_for};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::panic::{catch_unwind, resume_unwind};
use std::process::Command;

const VIEW: &str = "notes.brief.view";

fn whole(verb: &str) -> Value {
    let note = format!("01{}", "a1".repeat(32));
    if verb == VIEW {
        json!({"note": {"note": note, "title": "Tides for pr12"}, "open": 2})
    } else {
        json!({"note": note, "version": 1})
    }
}

fn short(verb: &str) -> Value {
    let mut output = whole(verb);
    let note = if verb == VIEW {
        &mut output["note"]["note"]
    } else {
        &mut output["note"]
    };
    *note = json!("nt5");
    output
}

fn door() -> StandInDoor {
    StandInDoor::new(|method, params| {
        let verb = params["verb"].as_str().unwrap_or_default();
        let output = match (method, verb) {
            ("challenge", _) => return json!({"result": any_challenge()}),
            ("call", VIEW | "notes.create") => whole(verb),
            ("call", _) => {
                json!([{"name": VIEW, "input": "notes.form.note_named", "output": "notes.form.brief", "writes": false, "power": "memory.read", "granted": true}])
            }
            _ => return json!({"result": {}}),
        };
        let mut result = json!({"answer": "done", "output": output, "output_raw": "a1b2", "receipt": {"written": 0}});
        if params["id_view"] == "model" {
            result["model_output"] = short(verb);
        }
        json!({"result": result})
    })
}

fn call(name: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
}

/// The calls of `verb` the door was told.
fn told(door: &StandInDoor, verb: &str) -> Vec<Value> {
    door.heard()
        .into_iter()
        .map(|(_, params)| params)
        .filter(|params| params["verb"] == verb)
        .collect()
}

/// What `oneiron <words>` answers these requests and says on its standard error: this program again at the test
/// `name`, which is then the server.
fn serve(
    name: &str,
    door: &StandInDoor,
    words: &[&str],
    env: &[(&str, &str)],
    requests: &[Value],
) -> (Vec<Value>, String) {
    let module = module_path!()
        .split_once("::")
        .map_or(String::new(), |(_, path)| format!("{path}::"));
    let mut server = Command::new(std::env::current_exe().unwrap());
    server
        .args(["--exact", &format!("{module}{name}"), "--nocapture"])
        .env_clear();
    server
        .env("SERVES", json!(words).to_string())
        .env("ONEIRON_DOOR", &door.door)
        .envs(env.iter().copied());
    let input: String = requests.iter().map(|line| format!("{line}\n")).collect();
    let out = fed(&mut server, input.as_bytes());
    let said = String::from_utf8(out.stdout).unwrap();
    let replies = said
        .lines()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str(line).unwrap());
    (
        replies.collect(),
        String::from_utf8_lossy(&out.stderr).into(),
    )
}

/// Whether this process was started to be the server, which it then was to the end of its input.
fn served() -> bool {
    let Ok(words) = std::env::var("SERVES") else {
        return false;
    };
    host_mcp::command(
        &serde_json::from_str::<Vec<String>>(&words).unwrap(),
        Vec::new,
    )
    .unwrap();
    true
}

/// An output the door could not read keeps its bytes, in either view.
#[test]
fn an_unread_output_keeps_its_bytes_in_both_views() {
    let result =
        json!({"answer": "done", "output": null, "output_raw": "a1b2", "receipt": {"written": 0}});
    let said = result.clone();
    let door = StandInDoor::new(move |_, _| json!({"result": said}));
    let server = Server {
        door: door.door.clone(),
        key: None,
        folder: None,
        place: None,
        forms: Forms::walked(&[]),
    };
    for view in ["whole", "model"] {
        let reply: Value = serde_json::from_str(
            &server
                .answer(&call(VIEW, json!({"view": view})).to_string())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(reply["result"]["structuredContent"], result, "{view}");
        let said: Value =
            serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(said.get("view").is_none(), "{view}");
    }
}

#[test]
fn a_sessions_view_is_its_flag_then_its_environment_then_the_models() {
    if served() {
        return;
    }
    let name = "a_sessions_view_is_its_flag_then_its_environment_then_the_models";
    // Each request in the revision its session decides, and in the one it names itself.
    let mut requests = [
        json!({}),
        json!({"view": "whole"}),
        json!({"view": "full"}),
        json!({"view": "model"}),
    ]
    .map(|view| call(VIEW, view))
    .to_vec();
    for n in 0..4 {
        let mut current = requests[n].clone();
        current["params"]["_meta"] = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}});
        requests.push(current);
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
        let door = door();
        let words = [
            &["mcp"][..],
            &flag.map_or(vec![], |flag| vec!["--reply-view", flag]),
        ]
        .concat();
        let (replies, errors) = serve(
            name,
            &door,
            &words,
            variable.map(|word| ("ONEIRON_REPLY_VIEW", word)).as_slice(),
            &requests,
        );
        let told = told(&door, VIEW);
        assert_eq!((replies.len(), told.len()), (8, 8), "{errors}");
        let views = [model, false, false, true].repeat(2);
        for ((reply, params), model) in replies.iter().zip(told).zip(views) {
            let shown = if model { short(VIEW) } else { whole(VIEW) };
            assert_eq!(params["id_view"] == "model", model, "{flag:?} {variable:?}");
            assert_eq!(
                reply["result"]["structuredContent"]["output"], shown,
                "{flag:?} {variable:?}"
            );
            let said: Value =
                serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap())
                    .unwrap();
            assert_eq!(said["output"], shown);
            for result in [&reply["result"]["structuredContent"], &said] {
                assert!(result.get("model_output").is_none());
                if model {
                    assert_eq!(result["view"], "model");
                } else {
                    assert!(result.get("view").is_none());
                }
            }
        }
    }
    for words in [
        &["mcp", "--reply-view", "short"][..],
        &["mcp", "--reply-view"],
    ] {
        let door = door();
        let (replies, errors) = serve(name, &door, words, &[], &[]);
        assert!(
            replies.is_empty() && errors.contains("[--reply-view model|whole]"),
            "{errors}"
        );
    }
}

/// The session's note of what it wrote holds the full id: the end of its turn books it by that.
#[test]
fn a_write_shown_short_is_noted_whole_as_its_sessions() {
    if served() {
        return;
    }
    let door = door();
    let folder = door.key_folder();
    let words = [
        "--as",
        folder.to_str().unwrap(),
        "mcp",
        "--reply-view",
        "model",
    ];
    let write = call("notes.create", json!({"args": {"title": "Tides"}}));
    let (replies, errors) = serve(
        "a_write_shown_short_is_noted_whole_as_its_sessions",
        &door,
        &words,
        &[("ONEIRON_SESSION", "s1")],
        &[write],
    );
    assert_eq!(replies.len(), 1, "{errors}");
    assert_eq!(
        replies[0]["result"]["structuredContent"]["output"],
        short("notes.create")
    );
    let told = told(&door, "notes.create");
    assert!(
        told.len() == 1 && told[0]["id_view"] == "model" && told[0]["as"].is_object(),
        "{told:?}"
    );
    let sessions = std::fs::read_dir(folder.join(host_node::hook::SESSIONS))
        .unwrap()
        .flatten();
    let noted: String = sessions
        .map(|file| std::fs::read_to_string(file.path()).unwrap())
        .collect();
    assert_eq!(noted.trim(), whole("notes.create")["note"]);
}

/// Design §1a: a short id of the model's view names the very row its whole id names. The room just made is answered
/// short; the whole view shows that same room by its 66 hex digits; and the roster asked for by the short id, given back
/// as it was shown, is the whole one's.
#[test]
fn a_short_id_names_the_same_row_as_its_whole_id() {
    let machine = Machine::new();
    let door = door_in(&machine.keys());
    let one_row = || {
        wait_for("the door", || UnixStream::connect(&door).ok());
        let server = Server {
            door: door.clone(),
            key: None,
            folder: None,
            place: Some(new_world_place()),
            forms: Forms::walked(&[]),
        };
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
            let asked =
                json!({"of": room, "within": {"from": null, "until": null}, "labels": true});
            output("scope.read_roster", asked, "whole")
        };
        let by_handle = roster(&handle);
        assert_eq!(by_handle["of"], full);
        assert_eq!(by_handle, roster(&full));
    };
    std::thread::scope(|scope| {
        let caller = scope.spawn(|| {
            let held = catch_unwind(one_row);
            ask(&door, "stop", &json!({})).unwrap();
            held
        });
        machine.open().serve(&door).unwrap();
        caller
            .join()
            .unwrap()
            .unwrap_or_else(|why| resume_unwind(why));
    });
}
