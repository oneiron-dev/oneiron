//! A signed writer and the next seat, at the linked door, after both transcripts are gone.
use core_pack_api::{FormNames, forms::Walked};
use host_home as _;
use host_node::door::{self, OwnKey};
use pack_talk::forms::{RelayTurnRead, TurnRead, TurnSeen, names};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Home {
    machine: Machine,
    program: PathBuf,
    host: Child,
    seats: PathBuf,
    place: Value,
    status: Value,
    room: Value,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

struct Seat {
    id: Value,
    folder: PathBuf,
}

impl Home {
    fn start() -> Self {
        let program = PathBuf::from(env!("CARGO_BIN_EXE_oneiron"));
        let machine = Machine::new();
        let made = output_of(
            Command::new(&program)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success());
        let seats = machine.folder().join("seats");
        let owner = door::door_in(&machine.keys());
        let host = Command::new(&program)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut home = Home {
            machine,
            program,
            host,
            seats,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            status: Value::Null,
            room: Value::Null,
        };
        let start = Instant::now();
        while UnixStream::connect(&home.seats).is_err() || UnixStream::connect(&owner).is_err() {
            assert!(home.host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        for pack in ["talk", "notes"] {
            let installed = output_of(
                Command::new(&home.program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &owner),
            );
            assert!(installed.status.success(), "{installed:?}");
        }
        home.status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        home.room = home.owner("scope.make_room", Value::Null);
        home
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let socket = door::door_in(&self.machine.keys());
        let params = json!({"verb":verb, "args":args, "place":self.place,
            "call":format!("{verb} {:?}", Instant::now())});
        let call = || door::ask(&socket, "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner("checkin.open_asks", Value::Null);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("{asks}")
            };
            self.owner(
                "checkin.answer",
                json!({"ask":ask["ask"], "effect":ask["effect"],
                "reply":"ApproveOnce", "proof":"ConfirmByHand"}),
            );
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(100));
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn enrol(&self, label: &str) -> Seat {
        let invite = self.owner(
            "people.invite",
            json!({"kind":"Agent", "label":label,
            "lasts":86_400_000, "by_link":false, "asks_account":false}),
        );
        let id = invite["person"].clone();
        self.owner("people.accept", json!({"invitation":invite["invitation"]}));
        self.owner(
            "grant.give_role",
            json!({"holder":{"kind":"Person", "id":id},
            "role":"member", "reach":{"At":self.place}}),
        );
        self.owner(
            "machine.name_agent",
            json!({"agent":id, "machine":self.status["machine"],
            "moved_from":null}),
        );
        let folder = self.machine.folder().join(label);
        let args = OwnKey::make(&folder).unwrap().enrol_args(
            serde_json::from_value(self.status["vault"].clone()).unwrap(),
            serde_json::from_value(id.clone()).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        self.owner(
            "scope.add_to_room",
            json!({"room":self.room, "who":id,
            "history":"Full", "role":null}),
        );
        Seat { id, folder }
    }

    fn call(&self, seat: &Seat, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb,"place":self.place,"args":args});
        let key = OwnKey::open(&seat.folder).unwrap();
        let (reply, _) = door::call_as(&self.seats, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"].clone()
    }

    fn latest(&self, seat: &Seat) -> Value {
        let page = self.call(
            seat,
            "talk.read.room",
            json!({"room":self.room,"after":null,"rows":null,"order":"NewestFirst"}),
        );
        page["output"]["turns"][0].clone()
    }

    fn read(&self, seat: &Seat, id: &Value) -> Value {
        #[derive(serde::Deserialize)]
        struct OldReader {
            turn: Option<TurnSeen>,
        }
        let reply = self.call(seat, "talk.read.turn", json!({"room":self.room,"turn":id}));
        let raw =
            core_pack_api::base::hex::decode_vec_any_case(reply["output_raw"].as_str().unwrap())
                .unwrap();
        let old: OldReader = postcard::from_bytes(&raw).unwrap();
        let now: TurnRead = postcard::from_bytes(&raw).unwrap();
        assert_eq!(old.turn, now.turn);
        assert_eq!(json!(now), reply["output"]);
        reply["output"].clone()
    }

    fn hook(&self, seat: &Seat, mut command: Command, event: Value) {
        let mut hook = command
            .env("ONEIRON_DOOR", &self.seats)
            .env("ONEIRON_AS", &seat.folder)
            .env("ONEIRON_ROOM", self.room.as_str().unwrap())
            .env("ONEIRON_PLACE", self.place.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        hook.stdin
            .take()
            .unwrap()
            .write_all(event.to_string().as_bytes())
            .unwrap();
        let out = hook.wait_with_output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if event.get("prompt").is_none() {
            assert!(text.contains("kept turn "), "{text}");
        }
    }

    fn claude(&self, seat: &Seat) -> Value {
        let mut start = Command::new(&self.program);
        start.args(["hook", "start"]);
        self.hook(seat, start, json!({"prompt":PROMPT,"session_id":"claude"}));
        let opening = self.latest(seat);
        assert_eq!(opening["end"], "Incomplete");
        assert!(self.read(seat, &opening["turn"])["exchange"].is_null());
        let path = self.machine.folder().join("claude.jsonl");
        write_log(
            &path,
            &[
                json!({"type":"user","message":{"content":"discarded"}}),
                json!({"type":"assistant","message":{"content":"discarded"}}),
                json!({"type":"user","message":{"content":[{"type":"text","text":PROMPT}]}}),
                json!({"type":"assistant","message":{"content":[
                    {"type":"thinking","thinking":"discarded"},
                    {"type":"text","text":"first"},
                    {"type":"tool_use","id":CALL,"name":"inspect","input":{"page":4},"extra":"discarded"}
                ]}}),
                json!({"type":"user","message":{"content":[
                    {"type":"tool_result","tool_use_id":CALL,"content":[{"type":"text","text":RESULT}]}
                ]}}),
                json!({"type":"assistant","message":{"content":[
                    {"type":"image","source":{"type":"base64","data":"discarded"}},
                    {"type":"image_ref","ref":"page.png"},{"type":"text","text":ANSWER}
                ]}}),
            ],
        );
        let mut end = Command::new(&self.program);
        end.args(["hook", "end"]);
        self.hook(
            seat,
            end,
            json!({"session_id":"claude","transcript_path":path,"person":"discarded"}),
        );
        std::fs::remove_file(path).unwrap();
        opening["turn"].clone()
    }

    fn antigravity(&self, seat: &Seat) -> Value {
        let path = self.machine.folder().join("agy.jsonl");
        write_log(
            &path,
            &[
                json!({"type":"PLANNER_RESPONSE","content":"discarded"}),
                json!({"type":"USER_INPUT","content":PROMPT}),
                json!({"type":"PLANNER_RESPONSE","content":"first"}),
                json!({"type":"TOOL_CALL","id":CALL,"name":"inspect","input":{"page":4}}),
                json!({"type":"TOOL_RESULT","tool_call_id":CALL}),
                json!({"type":"TOOL_RESULT","tool_call_id":CALL,"content":RESULT}),
                json!({"type":"IMAGE_REF","ref":"page.png"}),
                json!({"type":"PLANNER_RESPONSE","content":ANSWER}),
            ],
        );
        // Use the kit's actual Stop adapter, with no opening in this session.
        let script = include_str!("../../../tools/m2/attach.sh")
            .split_once("M2_ANTIGRAVITY_HOOK='")
            .unwrap()
            .1
            .split_once('\'')
            .unwrap()
            .0;
        let mut end = Command::new("python3");
        end.args(["-c", script, "end"]).arg(&self.program);
        self.hook(
            seat,
            end,
            json!({"conversationId":"agy","lastUserInput":PROMPT,"transcriptPath":path}),
        );
        std::fs::remove_file(path).unwrap();
        self.latest(seat)["turn"].clone()
    }
}

fn write_log(path: &std::path::Path, rows: &[Value]) {
    std::fs::write(
        path,
        rows.iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
}

const PROMPT: &str = "source 海\nasked: literal";
const CALL: &str = "c:1";
const RESULT: &str = "not spoken\n[end]🦦";
const ANSWER: &str = "answer\nlead text 3:abc\nend 0:";

fn check_read(output: &Value, writer: &Seat) {
    assert!(!output.to_string().contains("discarded"));
    let turn = &output["turn"];
    assert_eq!(turn["row"]["author"], writer.id);
    assert_eq!(turn["end"], "Complete");
    let messages = turn["messages"].as_array().unwrap();
    let containing = |s: &str| {
        messages
            .iter()
            .filter(|m| m["text"].as_str().unwrap().contains(s))
            .collect::<Vec<_>>()
    };
    let sources = containing(PROMPT);
    let replies = containing(ANSWER);
    assert_eq!((sources.len(), replies.len()), (1, 1));
    assert_ne!(sources[0]["message"], replies[0]["message"]);
    assert_eq!(
        output["exchange"],
        json!([
            {"role":"external","parts":[{"kind":"text","payload":PROMPT}]},
            {"role":"lead","parts":[
                {"kind":"text","payload":"first"},
                {"kind":"tool_call","call_id":CALL,"name":"inspect","payload":r#"{"page":4}"#},
                {"kind":"tool_result","call_id":CALL,"payload":RESULT},
                {"kind":"image_ref","payload":"page.png"},
                {"kind":"text","payload":ANSWER}
            ]}
        ])
    );
}

fn check_declaration() {
    let d = pack_talk::declaration();
    let read = d
        .verbs
        .iter()
        .find(|v| v.name == pack_talk::verbs::READ_TURN)
        .unwrap();
    assert_eq!(read.input, names::READ_TURN_ARGS);
    assert_eq!(read.output, names::TURN_READ);
    let mut names = FormNames::default();
    pack_talk::forms(&mut names);
    let outputs: Vec<_> = names
        .0
        .iter()
        .filter(|(name, _)| *name == read.output)
        .map(|(_, ty)| ty.clone())
        .collect();
    assert_eq!(
        outputs,
        [Walked::Form(std::any::type_name::<RelayTurnRead>())]
    );
}

#[test]
fn exchange_parts() {
    check_declaration();
    let home = Home::start();
    let writer = home.enrol("writer");
    let next = home.enrol("next");
    let claude = home.claude(&writer);
    let agy = home.antigravity(&writer);
    assert_ne!(claude, agy);
    for seat in [&writer, &next] {
        for id in [&claude, &agy] {
            check_read(&home.read(seat, id), &writer);
        }
    }
    let legacy = home.call(
        &writer,
        "talk.turn.post",
        json!({
            "placing":{"room":home.room,"head":agy,"thread":null,"answers":null,"addressed":[],
                       "once_for":null,"continues":null,"regenerates":null,"started_session":null},
            "parts":[{"text":"asked: who?\ndone and said: me","quote":null}],"end":"Complete"
        }),
    );
    let old = home.read(&next, &legacy["output"]["turn"]);
    assert_eq!(old["turn"]["row"]["author"], writer.id);
    assert!(old["exchange"].is_null());
}
