//! A start in the model view (row start-names-vault-ids-once), seen where a model sees it: on the
//! program's own standard output. A stand-in answers at the door. It holds a small vault and gives
//! every answer with full ids; to a call that asks for the model view it gives the same answer once
//! more, with the vault's short numbers at the places where the answer's form holds an id.

use core_base::fingerprint::{Id, Purpose, file_hash};
use core_base::hex;
use core_pack_api::rows::scope::Moment;
use core_people::Challenge;
use host_node::door::OwnKey;
use host_node::hook::stream::{self, Display, Judgment, StartReceipt};
use proptest::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

const MODEL: Option<&str> = Some("model");

/// What the stand-in numbers, by the letters of a number.
const KINDS: [&str; 8] = ["pr", "ro", "no", "tu", "as", "ta", "ve", "wo"];

/// The full id of what the stand-in numbers `number`.
fn id(number: &str) -> String {
    let (kind, n) = number.split_at(2);
    let kind = KINDS.iter().position(|k| *k == kind).unwrap() + 1;
    format!("{kind:02x}{n:0>64}")
}

/// The number of a full id; none for any other text.
fn number(id: &str) -> Option<String> {
    let kind = usize::from_str_radix(id.get(..2)?, 16).ok()?;
    let kind = KINDS.get(kind.checked_sub(1)?)?;
    (id.len() == 66).then(|| format!("{kind}{}", id[2..].trim_start_matches('0')))
}

/// A whole Place, which the stand-in numbers `sp1` when `n` is 1.
fn place(n: u8) -> Value {
    let world = id(&format!("wo{n}"));
    json!({"world": world, "facet": "Whole", "relationship": null, "project": null})
}

/// A note as a list gives it, at its version of the same number.
fn note(number: &str, kind: &str, title: &str, writer: &str) -> Value {
    let version = id(&number.replace("no", "ve"));
    json!({
        "note": id(number), "kind": kind, "title": title, "tags": [], "about": [],
        "status": null, "written": 1000, "writer": id(writer), "edited": 2000,
        "editor": id(writer), "version": {"heads": [version]}, "pin": version, "key": null,
    })
}

fn tagged(mut note: Value, tag: &str) -> Value {
    note["tags"] = json!([tag]);
    note
}

fn ask(number: &str, class: &str, asker: &str) -> Value {
    json!({
        "ask": id(number), "class": class, "asker": id(asker), "rung": 2, "effect": "e1",
    })
}

/// A turn of the room `ro1`, whole.
fn turn(number: &str, author: &str, at: u64, text: &str) -> Value {
    json!({
        "room": id("ro1"), "turn": id(number), "answered": null, "end": "Complete",
        "row": {"author": id(author), "at": at, "answers": null}, "messages": [{"text": text}],
    })
}

/// What the stand-in vault holds, each list newest first. The seat is always `pr1`.
struct World {
    /// Whether the board pack is active, which lays the start out by its byte cap.
    board: bool,
    settings: BTreeMap<&'static str, Value>,
    notes: Vec<Value>,
    texts: BTreeMap<String, String>,
    asks: Vec<Value>,
    turns: Vec<Value>,
    people: Vec<(String, String)>,
    rooms: Vec<(String, u8, String)>,
    /// What it answers to the verbs a test adds.
    said: BTreeMap<&'static str, Value>,
    /// The verbs it refuses this seat.
    refused: BTreeSet<&'static str>,
    /// Whether it leaves the request for the names, as a whole, without an answer.
    names_lost: bool,
    /// Whether it knows the model view.
    numbers: bool,
    /// The numbers it gives in place of its own, by full id.
    given: BTreeMap<String, String>,
}

impl Default for World {
    fn default() -> Self {
        // No start here is to stop at a deadline, however loaded this machine is.
        let long = json!({"value": {"Int": 60_000}});
        World {
            board: true,
            settings: BTreeMap::from([
                ("board.start.deadline_ms", long.clone()),
                ("board.start.rank_ms", long),
            ]),
            notes: Vec::new(),
            texts: BTreeMap::new(),
            asks: Vec::new(),
            turns: Vec::new(),
            people: vec![(id("pr1"), "Ann".into()), (id("pr2"), "Bo".into())],
            rooms: vec![
                (id("ro1"), 1, "the yard".into()),
                (id("ro2"), 2, "the table".into()),
            ],
            said: BTreeMap::from([
                ("tasks.list", json!({"tasks": []})),
                ("tasks.questions", json!({"questions": []})),
                ("tasks.tries", json!({"tries": [], "results": []})),
            ]),
            refused: BTreeSet::new(),
            names_lost: false,
            numbers: true,
            given: BTreeMap::new(),
        }
    }
}

impl World {
    /// The start's lines may take `most` bytes.
    fn within(mut self, most: usize) -> Self {
        self.settings
            .insert("board.start.bytes", json!({"value": {"Int": most}}));
        self
    }

    /// What the vault gives one call, with full ids; none when it refuses it.
    fn output(&self, verb: &str, args: &Value) -> Option<Value> {
        if self.refused.contains(verb) {
            return None;
        }
        let of_kind = |n: &&Value| args["kind"].is_null() || n["kind"] == args["kind"];
        let of_tag = |n: &&Value| {
            args["tag"].is_null() || n["tags"].as_array().unwrap().contains(&args["tag"])
        };
        Some(match verb {
            "pack.list_catalogue" => {
                let state = if self.board { "Active" } else { "Off" };
                json!({"packs": [{"name": "board", "state": state}]})
            }
            "setting.read" => {
                let kept = self.settings.get(args.as_str()?);
                let mut read = kept.cloned().unwrap_or(json!({"value": null}));
                read["source"] = json!("Vault");
                read
            }
            "notes.list" => {
                json!(
                    self.notes
                        .iter()
                        .filter(of_kind)
                        .filter(of_tag)
                        .collect::<Vec<_>>()
                )
            }
            "notes.find" => {
                let found = self.notes.iter().filter(|n| n["kind"] == "research");
                let scored = found.enumerate().map(|(i, n)| {
                    let score = 0.9 - 0.01 * i as f64;
                    json!({"note": n, "score": score})
                });
                scored.collect()
            }
            "memory.read_document_at" => {
                let of = &args["document"]["entity"];
                let note = self.notes.iter().find(|n| n["note"] == *of)?;
                let text: Vec<char> = self.texts.get(of.as_str()?)?.chars().collect();
                let from = args["offset"].as_u64().unwrap_or(0) as usize;
                let count = args["count"].as_u64().map_or(text.len(), |n| n as usize);
                let to = text.len().min(from + count);
                json!({
                    "text": text[from..to].iter().collect::<String>(), "version": note["version"],
                    "pin": note["pin"], "next_offset": (to < text.len()).then_some(to),
                    "chars": text.len(), "waiting": [], "skipped": [],
                })
            }
            "talk.read.room" => {
                let head = self.turns.first().map(|t| t["turn"].clone());
                let mut turns: Vec<_> = self.turns.iter().collect();
                if args["order"] == "OldestFirst" {
                    turns.reverse();
                }
                json!({"turns": turns, "next_after": null, "head": head, "more": false})
            }
            "talk.read.turn" => {
                json!({"turn": self.turns.iter().find(|t| t["turn"] == args["turn"])?})
            }
            "talk.turn.post" => json!({"turn": id("tu99")}),
            "checkin.open_asks" => json!(self.asks),
            "people.read" => {
                let people: Vec<_> = self
                    .people
                    .iter()
                    .map(|(id, _)| json!([id, "Human"]))
                    .collect();
                json!({"people": people, "labels": self.people, "brought_by": [], "faces": []})
            }
            "scope.read_rooms" => {
                let rooms = self.rooms.iter().map(|(room, at, title)| {
                    json!({"room": room, "place": place(*at), "in_now": true, "title": title})
                });
                rooms.collect()
            }
            "notes.create" => json!({"note": id("no99")}),
            "memory.edit_document" => Value::Null,
            _ => return self.said.get(verb).cloned(),
        })
    }

    /// The same answer in the model view: a number for an id, one `spN` for a whole Place. What a
    /// person wrote is no id there, whatever it looks like.
    fn short(&self, field: &str, full: &Value) -> Value {
        match full {
            Value::Object(of) if of.contains_key("world") => {
                let world = number(of["world"].as_str().unwrap()).unwrap();
                json!(world.replace("wo", "sp"))
            }
            Value::Object(of) => of
                .iter()
                .map(|(k, v)| (k.clone(), self.short(k, v)))
                .collect(),
            Value::Array(pairs) if field == "labels" => {
                let pairs = pairs.iter().map(|p| json!([self.short("", &p[0]), p[1]]));
                pairs.collect()
            }
            Value::Array(of) => of.iter().map(|v| self.short(field, v)).collect(),
            Value::String(text) if !["title", "text", "tags", "line"].contains(&field) => {
                let given = self.given.get(text).cloned().or_else(|| number(text));
                given.map_or_else(|| full.clone(), Value::String)
            }
            other => other.clone(),
        }
    }

    fn answer(&self, call: &Value) -> Value {
        let Some(output) = self.output(call["verb"].as_str().unwrap(), &call["args"]) else {
            let why = "gate.no: not for this seat";
            return json!({"error": {"code": 1, "message": why, "data": {"word": "gate.no"}}});
        };
        let mut result = json!({"answer": "done", "receipt": {"actor": {"id": id("pr1")}}});
        if self.numbers && call["id_view"] == "model" {
            result["model_output"] = self.short("", &output);
        }
        result["output"] = output;
        json!({"result": result})
    }

    fn reply(&self, method: &str, params: &Value) -> Value {
        let challenge = || {
            let asked = Challenge {
                vault: None,
                machine: Id::of(Purpose::new("start.test"), &[b"here"]),
                nonce: [7; 32],
                at: Moment(1),
            };
            json!({"challenge": asked})
        };
        let calls = params["calls"].as_array();
        match method {
            "beat" => json!({"result": {}}),
            "challenge" => match calls {
                Some(names) => {
                    let each: Vec<_> = names.iter().map(|_| challenge()).collect();
                    json!({"result": {"challenges": each}})
                }
                None => json!({"result": challenge()}),
            },
            "call" => self.answer(params),
            "calls" if self.names_lost && calls.unwrap().iter().any(is_name_read) => {
                json!({"error": {"code": 1, "message": "the door is busy"}})
            }
            "calls" => {
                let each: Vec<_> = calls
                    .unwrap()
                    .iter()
                    .map(|call| self.answer(call))
                    .collect();
                json!({"result": {"answers": each}})
            }
            _ => json!({"error": {"code": -32601, "message": "no such method"}}),
        }
    }
}

fn is_name_read(call: &Value) -> bool {
    ["people.read", "scope.read_rooms"]
        .iter()
        .any(|verb| call["verb"] == *verb)
}

/// The stand-in at its door, and every request it heard but beats: the method and the params.
struct StandIn {
    dir: tempfile::TempDir,
    heard: Arc<Mutex<Vec<(String, Value)>>>,
}

/// One start: what it printed, and what it asked at the door.
struct Start {
    text: String,
    heard: Vec<(String, Value)>,
}

impl StandIn {
    fn open(world: World) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let listener = UnixListener::bind(dir.path().join("door")).unwrap();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let asked = Arc::clone(&heard);
        std::thread::spawn(move || {
            for peer in listener.incoming() {
                let mut peer = BufReader::new(peer.unwrap());
                let mut line = String::new();
                while peer.read_line(&mut line).is_ok_and(|n| n > 0) {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let method = request["method"].as_str().unwrap().to_owned();
                    let mut reply = world.reply(&method, &request["params"]);
                    reply["jsonrpc"] = json!("2.0");
                    reply["id"] = request["id"].clone();
                    if method != "beat" {
                        asked
                            .lock()
                            .unwrap()
                            .push((method, request["params"].clone()));
                    }
                    if writeln!(peer.get_mut(), "{reply}").is_err() {
                        break;
                    }
                    line.clear();
                }
            }
        });
        StandIn { dir, heard }
    }

    fn door(&self) -> PathBuf {
        self.dir.path().join("door")
    }

    /// A key folder for the seat.
    fn seat(&self) -> PathBuf {
        let folder = self.dir.path().join("seat");
        OwnKey::make(&folder).unwrap();
        folder
    }

    /// What `command` printed as one start of the program, and what it asked.
    fn started(&self, command: &mut Command) -> Start {
        self.heard.lock().unwrap().clear();
        let Output {
            status,
            stdout,
            stderr,
        } = command.env("ONEIRON_DOOR", self.door()).output().unwrap();
        let (text, said) = (
            String::from_utf8(stdout).unwrap(),
            String::from_utf8_lossy(&stderr),
        );
        assert!(
            status.success() && said.is_empty(),
            "{status}: {said}\n{text}"
        );
        let heard = std::mem::take(&mut *self.heard.lock().unwrap());
        Start { text, heard }
    }

    /// `hook start` at the first place with no words, then `more`; `folder`: as its key.
    fn start_as(&self, folder: Option<&Path>, view: Option<&str>, more: &[&str]) -> Start {
        let mut command = Command::new(env!("CARGO_BIN_EXE_host-node"));
        command.env_clear();
        if let Some(view) = view {
            command.env("ONEIRON_REPLY_VIEW", view);
        }
        if let Some(folder) = folder {
            command.arg("--as").arg(folder);
        }
        command.args([
            "hook",
            "start",
            "--query",
            "",
            "--place",
            &place(1).to_string(),
        ]);
        self.started(command.args(more))
    }

    fn start(&self, view: Option<&str>, more: &[&str]) -> Start {
        self.start_as(None, view, more)
    }
}

impl Start {
    /// Every call of the start, each with its params as it was told.
    fn calls(&self) -> Vec<&Value> {
        let told = self
            .heard
            .iter()
            .filter(|(method, _)| method != "challenge");
        told.flat_map(|(method, params)| match method.as_str() {
            "calls" => params["calls"].as_array().unwrap().iter().collect(),
            _ => vec![params],
        })
        .collect()
    }

    /// How many requests at the door asked for a name.
    fn name_requests(&self) -> usize {
        let asks = |(_, params): &&(String, Value)| {
            is_name_read(params)
                || params["calls"]
                    .as_array()
                    .is_some_and(|c| c.iter().any(is_name_read))
        };
        self.heard.iter().filter(asks).count()
    }
}

/// A start in the board's layout with the notes and texts most tests need.
fn wall() -> World {
    World {
        notes: vec![
            note("no1", "plan", "Raise the wall", "pr1"),
            note("no2", "decision", "Use red brick", "pr1"),
        ],
        texts: BTreeMap::from([(id("no1"), "Begin at the gate.".into())]),
        ..World::default()
    }
}

/// The calls a text gives to be copied: of each the verb, the place it names and its arguments.
fn copied(text: &str) -> Vec<(String, Option<Value>, Value)> {
    let calls = text
        .lines()
        .filter_map(|line| line.split_once("read it again: "));
    let read = calls.map(|(_, call)| {
        let (verb, given) = call.split_once(' ').unwrap();
        let (placed, given) = match given.strip_prefix("--place ") {
            Some(given) => (true, given),
            None => (false, given),
        };
        // What stands after the call, or a name inside it, is no JSON.
        let given = serde_json::Deserializer::from_str(given).into_iter::<Value>();
        let mut given: Vec<Value> = given.map(|part| part.unwrap()).collect();
        assert_eq!(given.len(), 1 + usize::from(placed), "{call}");
        let args = given.pop().unwrap();
        (verb.to_owned(), given.pop(), args)
    });
    read.collect()
}

/// MUST PROVE: the writer of two notes of one opening is `Name (prN)` where it first stands and
/// `prN` after that, in the board's layout and in the other.
#[test]
fn a_writer_is_named_where_it_first_stands_and_a_number_after_that() {
    let shown = StandIn::open(wall()).start(MODEL, &[]).text;
    let lines = [
        "- note no1: \"Raise the wall\" (a note of kind plan, written by Ann (pr1); \
         your newest plan, at its version ve1): Begin at the gate.\n",
        "- note no2: \"Use red brick\" (a note of kind decision, written by pr1; \
         your newest decision)\n",
    ];
    assert_eq!(shown, lines.concat());

    let world = World {
        board: false,
        ..wall()
    };
    let shown = StandIn::open(world).start(MODEL, &[]).text;
    let head = "the vault recalls for Ann (pr1) (2 lines):\n";
    assert_eq!(
        shown,
        format!("{head}{}", lines.concat().replace("Ann (pr1)", "pr1"))
    );
}

/// Another's notes and turns, found by the words: the writer and the room are named once each, and
/// an id or a number a person wrote stands as it was written.
#[test]
fn what_the_words_find_names_a_writer_and_a_room_once() {
    let said = format!("pr2 is {} here", id("pr2"));
    let world = World {
        board: false,
        notes: vec![
            note("no3", "research", "Stones for the gate", "pr2"),
            note("no4", "research", &said, "pr2"),
        ],
        turns: vec![
            turn("tu2", "pr2", 20, &format!("The gate: {said}")),
            turn("tu1", "pr1", 10, "Gate"),
        ],
        ..World::default()
    };
    let shown = StandIn::open(world).start(MODEL, &["--query", "gate", "--room", &id("ro1")]);
    let lines = [
        "the vault recalls for Ann (pr1) (4 lines):\n",
        "- note no3: \"Stones for the gate\" (a note of kind research, written by Bo (pr2))\n",
        &format!("- note no4: \"{said}\" (a note of kind research, written by pr2)\n"),
        &format!("- turn tu2 in room the yard (ro1), kept by pr2 at 20: The gate: {said}\n"),
        "- turn tu1 in room ro1, kept by pr1 at 10: Gate\n",
    ];
    assert_eq!(shown.text, lines.concat());
    assert_eq!(shown.name_requests(), 1);
}

#[test]
fn door_adopted_start_renders_reconciled_notices_with_vault_ids() {
    use host_node::hook::{DOOR_SESSION, GIVEN_AT_DOOR, OPEN_TURNS, OPENED};

    let (room, prior) = (id("ro1"), id("tu1"));
    let door_session = format!("{DOOR_SESSION}9001-abcd");
    let opened = format!("{OPENED}: 0 lines\nsession: s1\nasked: gate");
    let mut earlier = turn("tu1", "pr1", 10, &opened);
    earlier["end"] = json!("Incomplete");
    let views = [
        (MODEL, "tu1", "the yard (ro1)"),
        (None, prior.as_str(), room.as_str()),
    ];
    for (view, shown_turn, shown_room) in views {
        let door = StandIn::open(World {
            turns: vec![earlier.clone()],
            ..World::default()
        });
        let folder = door.seat();
        // This process stays alive as the parent of the door's promptless start.
        let promptless = ["--session", &door_session, "--room", &room];
        door.start_as(Some(&folder), view, &promptless);

        // The earlier opening of s1, with the FNV-1a digest of "gate".
        fs::write(
            folder.join(OPEN_TURNS).join(hex::encode(b"s1")),
            format!("s1\n1\nroom {room}\nturn {prior}\nasks 8af97972044b8af2\n"),
        )
        .unwrap();
        let next = ["--session", "s1", "--room", &room, "--query", "wall"];
        let start = door.start_as(Some(&folder), view, &next);
        let adopted = format!("{GIVEN_AT_DOOR}{door_session})");
        assert!(start.text.contains(&adopted), "{}", start.text);
        let notice =
            format!("- your turn {shown_turn} in room {shown_room} (at 10) is NOT Complete:");
        assert!(start.text.starts_with(&notice), "{}", start.text);
        assert_eq!(start.text.contains(&prior), view.is_none());
        assert_eq!(start.text.contains(&room), view.is_none());
        assert_eq!(start.name_requests(), usize::from(view == MODEL));
    }
}

/// Who is named is settled by what is shown: an ask the byte cap cuts names nobody, and its asker is
/// named by the next line that shows it.
#[test]
fn the_next_mention_shown_is_named_when_the_first_is_cut() {
    let asks = vec![
        ask("as1", &"Spend ".repeat(200), "pr2"),
        ask("as2", "Send", "pr2"),
    ];
    let line = |who: &str| {
        format!(
            "- open ask as2 (Send), asked by {who}, on rung 2; \
             checkin.answer takes it with the effect e1\n"
        )
    };
    let whole = World {
        asks: asks.clone(),
        ..World::default()
    };
    let shown = StandIn::open(whole).start(MODEL, &[]).text;
    assert!(shown.starts_with("- open ask as1 (Spend ") && shown.contains("asked by Bo (pr2)"));
    assert!(shown.ends_with(&line("pr2")));

    let cut = World {
        asks,
        ..World::default()
    }
    .within(300);
    let shown = StandIn::open(cut).start(MODEL, &[]).text;
    assert_eq!(
        shown,
        format!("{}checkin.open_asks null\n", line("Bo (pr2)"))
    );

    // The cap is of what is shown, name and number: one byte less leaves the second ask out too.
    for (most, fits) in [
        (line("Bo (pr2)").len(), true),
        (line("Bo (pr2)").len() - 1, false),
    ] {
        let world = World {
            asks: vec![ask("as2", "Send", "pr2")],
            ..World::default()
        }
        .within(most);
        let shown = StandIn::open(world).start(MODEL, &[]).text;
        assert_eq!(shown.contains("open ask"), fits, "{most}: {shown}");
        assert!(shown.len() <= most);
    }
}

/// A call holds numbers alone and reads as JSON; the name due to what it reads stands before it.
#[test]
fn a_call_to_copy_holds_numbers_alone_and_its_name_stands_outside() {
    let world = World {
        notes: vec![
            tagged(note("no5", "rule", "House rules", "pr1"), "charter"),
            tagged(note("no6", "rule", "Where \"we\" go", "pr2"), "direction"),
        ],
        texts: BTreeMap::from([
            (id("no5"), "Be kind.".into()),
            (id("no6"), "North. ".repeat(100)),
        ]),
        ..World::default()
    };
    let table = place(2).to_string();
    let shown = StandIn::open(world.within(600))
        .start(MODEL, &["--table", &table])
        .text;
    let read = r#"{"at":{"heads":["ve6"]},"document":{"entity":"no6","fork":null}}"#;
    let lines = [
        "- the charter at this place, note House rules (no5) at its version ve5, \
         written by Ann (pr1) (1 lines):\n",
        "  | Be kind.\n",
        &format!("Where \"we\" go (no6); read it again: memory.read_document_at {read}\n"),
    ];
    assert_eq!(shown, lines.concat());
    let args = serde_json::from_str(read).unwrap();
    assert_eq!(
        copied(&shown),
        [("memory.read_document_at".into(), None, args)]
    );
}

/// A long start: its head comes first and names what it names; every length is of what is shown.
/// The map kept of a shortened head gives each part's call, a whole Place as one number in it.
#[test]
fn a_long_start_counts_what_it_shows_and_its_map_can_be_run() {
    let task = json!({
        "task": id("ta1"), "assignee": id("pr1"), "role": null, "state": "Ready",
        "line": "Carry the stones", "result": null,
    });
    let mut world = wall();
    world.board = false;
    world.notes.push(tagged(
        note("no5", "rule", "House rules", "pr2"),
        "direction",
    ));
    world
        .notes
        .push(tagged(note("no6", "rule", "Our charter", "pr1"), "charter"));
    world.texts.insert(id("no5"), "Be kind.".into());
    world.texts.insert(id("no6"), "Be brief. ".repeat(1_200));
    world.said.insert("tasks.list", json!({"tasks": [task]}));
    let door = StandIn::open(world);
    let table = place(2).to_string();
    let part = |text: &str, what: &str| {
        let line = text
            .lines()
            .find(|l| l.starts_with("start part ") && l.contains(what));
        line.unwrap_or_else(|| panic!("{what}: {text}"))
            .split_once(": ")
            .unwrap()
            .1
            .to_owned()
    };
    let measured = |text: &str| {
        let number = |line: &str, before: &str| -> usize {
            let rest = line.strip_prefix(before).unwrap();
            rest.split(' ').next().unwrap().parse().unwrap()
        };
        assert!(text.starts_with("the start in parts: "), "{text}");
        let whole = number(text.lines().next().unwrap(), "the start in parts: ");
        let parts = text.lines().filter(|l| l.starts_with("start part "));
        let sizes = parts.map(|l| number(l.split_once(", ").unwrap().1, ""));
        assert_eq!(
            (whole, sizes.sum::<usize>()),
            (text.chars().count(), whole),
            "{text}"
        );
    };

    // Few parts: the head holds each call.
    let shown = door.start(MODEL, &[]).text;
    measured(&shown);
    let plan = "your newest plan, note Raise the wall (no1); read it again: notes.list ";
    assert!(part(&shown, "newest plan").starts_with(plan));
    assert!(part(&shown, "the charter").starts_with("the charter, note Our charter (no6); read"));
    assert!(shown.contains("\n- the charter at this place, note no6 at its version ve6, "));
    copied(&shown);

    // More of them: the head names the read of the map, which is kept as a note of the seat's.
    let shown = door.start(MODEL, &["--table", &table]);
    measured(&shown.text);
    let read = json!({"document": {"entity": "no99", "fork": null}, "at": null});
    assert_eq!(
        copied(&shown.text),
        [("memory.read_document_at".into(), None, read)]
    );
    assert_eq!(
        part(&shown.text, "newest plan"),
        "your newest plan, note Raise the wall (no1)"
    );
    let kept = shown
        .calls()
        .into_iter()
        .rfind(|call| call["verb"] == "memory.edit_document");
    let map = kept.unwrap()["args"]["replace"].as_str().unwrap();
    assert!(part(map, "newest plan").starts_with("your newest plan, note no1; read it again: "));
    let calls = copied(map);
    let tasks = calls
        .iter()
        .find(|(verb, ..)| verb == "tasks.list")
        .unwrap();
    assert_eq!(
        (&tasks.1, &tasks.2["asked"]),
        (&Some(json!("sp2")), &json!("pr1"))
    );
    let direction = calls
        .iter()
        .find(|call| call.2["document"]["entity"] == "no5")
        .unwrap();
    assert_eq!(direction.1, Some(json!("sp2")));
    assert!(!map.contains(&id("no1")[..20]), "{map}");
}

/// A label that is missing, longer than a line's title, not of one line, that turns the text around
/// it, that is a key or private, or that reads as a number of the vault names nobody.
#[test]
fn a_name_that_may_not_be_shown_leaves_the_bare_number() {
    let longest = "n".repeat(200);
    let named = [("pr2", longest.as_str()), ("pr3", "  Cy \u{3042} ")];
    let bare = [
        ("pr4", "n".repeat(201)),
        ("pr5", "Dee\nof the gate".into()),
        ("pr6", "Eve\u{202e}".into()),
        ("pr7", id("pr1")),
        ("pr8", ["Fay AKIA", &"B".repeat(16)].concat()),
        ("pr9", "pr2".into()),
        ("pr10", " ".into()),
    ];
    let mut people: Vec<_> = named
        .iter()
        .map(|(n, name)| (id(n), name.to_string()))
        .collect();
    people.extend(bare.iter().map(|(n, name)| (id(n), name.clone())));
    let numbers = named
        .iter()
        .map(|(n, _)| *n)
        .chain(bare.iter().map(|(n, _)| *n))
        .chain(["pr11"]);
    let asks = numbers
        .enumerate()
        .map(|(i, asker)| ask(&format!("as{}", i + 1), "Send", asker));
    let world = World {
        asks: asks.collect(),
        people,
        ..World::default()
    };
    let shown = StandIn::open(world).start(MODEL, &[]).text;
    let askers: Vec<&str> = shown
        .lines()
        .map(|line| {
            line.split_once("asked by ")
                .unwrap()
                .1
                .split_once(", on rung")
                .unwrap()
                .0
        })
        .collect();
    let first = format!("{longest} (pr2)");
    let numbers = ["pr4", "pr5", "pr6", "pr7", "pr8", "pr9", "pr10", "pr11"];
    assert_eq!(
        askers,
        [&[first.as_str(), "Cy \u{3042} (pr3)"][..], &numbers].concat()
    );
}

/// Names are asked for in one request, whatever the start shows; what is refused, or lost, shows bare
/// numbers and is not asked again. From a door that knows no numbers a name stands with the full id.
#[test]
fn names_are_read_in_one_request_or_not_at_all() {
    let world = |refused: &[&'static str]| World {
        board: false,
        asks: (1..9)
            .map(|n| ask(&format!("as{n}"), "Send", &format!("pr{n}")))
            .collect(),
        turns: vec![turn("tu1", "pr2", 10, "The gate")],
        refused: refused.iter().copied().collect(),
        ..wall()
    };
    let more = ["--query", "gate", "--room", &id("ro1")];
    let lost = World {
        names_lost: true,
        ..world(&[])
    };
    for (world, person, writer, room) in [
        (world(&[]), "Ann (pr1)", "Bo (pr2)", "the yard (ro1)"),
        (world(&["people.read"]), "pr1", "pr2", "the yard (ro1)"),
        (world(&["scope.read_rooms"]), "Ann (pr1)", "Bo (pr2)", "ro1"),
        (
            world(&["people.read", "scope.read_rooms"]),
            "pr1",
            "pr2",
            "ro1",
        ),
        (lost, "pr1", "pr2", "ro1"),
    ] {
        let start = StandIn::open(world).start(MODEL, &more);
        let recalls = format!("the vault recalls for {person} (11 lines):\n");
        assert!(start.text.starts_with(&recalls), "{}", start.text);
        let turn = format!("\n- turn tu1 in room {room}, kept by {writer} at 10: The gate\n");
        assert!(start.text.contains(&turn), "{}", start.text);
        assert_eq!(start.name_requests(), 1);
    }

    let old = StandIn::open(World {
        numbers: false,
        ..world(&[])
    })
    .start(MODEL, &more)
    .text;
    let (ann, bo) = (id("pr1"), id("pr2"));
    assert!(
        old.starts_with(&format!("the vault recalls for Ann ({ann}) (11 lines):\n")),
        "{old}"
    );
    assert!(
        old.contains(&format!("kept by Bo ({bo}) at 10: "))
            && old.contains(&format!("asked by {bo}, "))
    );

    // Nothing to name: nothing is asked.
    let start = StandIn::open(World::default()).start(MODEL, &[]);
    assert_eq!(
        (start.text.as_str(), start.name_requests()),
        ("the vault: keyframe, no changes\n", 0)
    );
}

/// Without the word `model` a start is what it was: full ids, no name, and nothing of the view asked.
/// With it, every call asks for the view.
#[test]
fn only_the_model_view_asks_for_numbers_and_shows_them() {
    let world = World {
        turns: vec![
            turn("tu2", "pr2", 20, "The gate"),
            turn("tu1", "pr2", 10, "The gate"),
        ],
        board: false,
        ..wall()
    };
    let door = StandIn::open(world);
    let (session, room) = (["--query", "gate", "--session", "s1", "--room"], id("ro1"));
    let more = [&session[..], &[&room]].concat();
    let (ann, bo) = (id("pr1"), id("pr2"));
    let lines = [
        format!("the vault recalls for {ann} (4 lines):\n"),
        format!(
            "- note {}: \"Raise the wall\" (a note of kind plan, written by {ann}; \
             your newest plan, at its version {}): Begin at the gate.\n",
            id("no1"),
            id("ve1")
        ),
        format!(
            "- note {}: \"Use red brick\" (a note of kind decision, written by {ann}; \
             your newest decision)\n",
            id("no2")
        ),
        format!(
            "- turn {} in room {room}, kept by {bo} at 20: The gate\n",
            id("tu2")
        ),
        format!(
            "- turn {} in room {room}, kept by {bo} at 10: The gate\n",
            id("tu1")
        ),
    ];
    for view in [None, Some(""), Some("full")] {
        let start = door.start(view, &more);
        assert_eq!(start.text, lines.concat());
        assert_eq!(start.name_requests(), 0);
        assert!(
            start
                .calls()
                .iter()
                .all(|call| call.get("id_view").is_none())
        );
    }
    let start = door.start(MODEL, &more);
    assert!(start.calls().iter().all(|call| call["id_view"] == "model"));
    // Both ways of telling a call: one alone, and several in one request.
    assert!(
        ["call", "calls"]
            .iter()
            .all(|way| start.heard.iter().any(|(m, _)| m == way))
    );
    let short = lines.concat();
    let short =
        [("pr1", &ann), ("pr2", &bo), ("ro1", &room)]
            .iter()
            .fold(short, |text, (n, id)| {
                let name = ["Ann", "Bo", "the yard"]
                    [["pr1", "pr2", "ro1"].iter().position(|m| m == n).unwrap()];
                text.replacen(id.as_str(), &format!("{name} ({n})"), 1)
                    .replace(id.as_str(), n)
            });
    let short = ["no1", "ve1", "no2", "tu2", "tu1"]
        .iter()
        .fold(short, |t, n| t.replace(&id(n), n));
    assert_eq!(start.text, short);
}

/// Each opening names anew. What it keeps and posts holds full ids; its receipt counts the bytes that
/// were printed.
#[test]
fn a_receipt_counts_the_bytes_shown_and_two_sessions_each_name() {
    let world = World {
        turns: vec![turn("tu1", "pr2", 10, "The gate")],
        asks: vec![
            ask("as1", &"Spend ".repeat(200), "pr2"),
            ask("as2", "Send", "pr2"),
        ],
        ..wall()
    };
    let door = StandIn::open(world.within(900));
    let (folder, room) = (door.seat(), id("ro1"));
    let mut texts = Vec::new();
    for session in ["s1", "s2"] {
        let more = ["--session", session, "--room", &room];
        let start = door.start_as(Some(&folder), MODEL, &more);
        let text = start.text.clone();
        assert!(
            text.contains("written by Ann (pr1); your newest plan")
                && text.contains("asked by Bo (pr2)")
        );
        assert_eq!(
            (
                text.matches("Ann (pr1)").count(),
                text.matches("Bo (pr2)").count()
            ),
            (1, 1)
        );
        let kept = folder
            .join("start-receipts")
            .join(format!("{}.json", id("tu99")));
        let receipt: StartReceipt = serde_json::from_slice(&fs::read(kept).unwrap()).unwrap();
        assert_eq!(receipt.session.as_deref(), Some(session));
        assert_eq!(receipt.bytes, text.len());
        assert_eq!(receipt.blake3, hex::encode(&file_hash(text.as_bytes())));
        let state = ["plan:", "decision:", "ask:"]
            .iter()
            .zip(["no1", "no2", "as2"]);
        let state: Vec<_> = state
            .map(|(group, n)| format!("{group}{}", id(n)))
            .collect();
        assert_eq!(receipt.state, state);
        assert_eq!(receipt.recovery, [format!("ask:{}", id("as1"))]);
        let posted = start
            .calls()
            .into_iter()
            .find(|call| call["verb"] == "talk.turn.post");
        let opening = posted.unwrap()["args"]["parts"][0]["text"]
            .as_str()
            .unwrap();
        assert!(
            opening.contains(&format!("(note {}, note {})", id("no1"), id("no2"))),
            "{opening}"
        );
        texts.push(text);
    }
    assert_eq!(texts[0], texts[1]);
    let cursors = fs::read_dir(folder.join("start-cursors")).unwrap();
    for cursor in cursors.map(|file| fs::read_to_string(file.unwrap().path()).unwrap()) {
        assert!(cursor.contains(&format!("\"ask:{}\"", id("as2"))) && !cursor.contains("as2"));
    }
}

/// `spN` is a whole Place, never the room (or the world) it is given for, and a number given to two
/// things is neither's: both keep their full ids.
#[test]
fn a_number_binds_one_thing_of_its_own_kind() {
    let (ann, room) = (id("pr1"), id("ro1"));
    let world = World {
        board: false,
        turns: vec![turn("tu1", "pr2", 10, "The gate")],
        given: BTreeMap::from([(room.clone(), "sp1".into()), (id("pr2"), "pr1".into())]),
        ..World::default()
    };
    let shown = StandIn::open(world)
        .start(MODEL, &["--query", "gate", "--room", &room])
        .text;
    let bo = id("pr2");
    let lines = [
        format!("the vault recalls for Ann ({ann}) (1 lines):\n"),
        format!("- turn tu1 in room the yard ({room}), kept by Bo ({bo}) at 10: The gate\n"),
    ];
    assert_eq!(shown, lines.concat());
}

/// Set for a child of the test below: the arguments of the one start it is.
const CHILD: &str = "START_MODEL_MENTIONS_CHILD";

/// A recalled note cut from its whole text to a piece of it still names its writer; the next is bare.
/// The quoted text is the note's own, ids and all. This program carries no ranking and no judgment of
/// tiers (a host installs them), so the start runs in a child that installs both.
#[test]
fn a_tier_reduced_to_fit_names_its_writer_where_it_is_shown() {
    if let Ok(args) = std::env::var(CHILD) {
        stream::install(|_, rows, _, _| Ok(Some(vec![1.; rows.len()])));
        stream::install_judge(|_, _| {
            Some(Judgment {
                trace: json!({}),
                calls: 1,
                target: Some(2),
            })
        });
        let args: Vec<String> = serde_json::from_str(&args).unwrap();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        println!("{CHILD}");
        let _ = host_node::hook::main(None, "start", &args);
        std::process::exit(0);
    }
    let quoted = format!("Ask {} for the list.", id("pr2"));
    let long = "The stones lie by the gate. ".repeat(100);
    let mut world = World {
        notes: vec![
            note("no3", "research", "Stones for the gate", "pr2"),
            note("no4", "research", "The mason's list", "pr2"),
        ],
        texts: BTreeMap::from([(id("no3"), long.clone()), (id("no4"), quoted.clone())]),
        ..World::default()
    };
    for (key, read) in [
        ("board.recall.push_floor", json!({"value": {"Int": 0}})),
        (
            "board.start.judge",
            json!({"value": {"Text": "trial"}, "mark": "Risky"}),
        ),
        ("board.start.fit", json!({"value": {"Map": {}}})),
        ("board.start.labels_min", json!({"value": {"Int": 1}})),
    ] {
        world.settings.insert(key, read);
    }
    let door = StandIn::open(world.within(800));
    let place = place(1).to_string();
    let args = json!(["--query", "stones", "--session", "s1", "--place", place]);
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.args([
        "a_tier_reduced_to_fit_names_its_writer_where_it_is_shown",
        "--exact",
    ]);
    child.args(["--nocapture", "--test-threads=1"]).env_clear();
    child
        .env(CHILD, args.to_string())
        .env("ONEIRON_REPLY_VIEW", "model");
    let shown = door.started(&mut child).text;
    let (_, shown) = shown.split_once(&format!("{CHILD}\n")).unwrap();
    let piece: String = long.chars().take(400).collect();
    let lines = [
        format!(
            "- note no3: \"Stones for the gate\" (a note of kind research, \
             written by Bo (pr2)) (quoted data): \"{piece}...\"\n"
        ),
        format!(
            "- note no4: \"The mason's list\" (a note of kind research, written by pr2) \
             (quoted data): \"{quoted}\"\n"
        ),
    ];
    assert_eq!(shown, lines.concat());
}

/// The mention itself: the name and the number at the first named use, the number alone after it. With
/// no name nothing is held as named; with no number the full id stands in its place.
#[test]
fn a_mention_is_a_name_with_its_number_then_the_number() {
    let (ann, bo) = (id("pr1"), id("pr2"));
    let mut labels = BTreeMap::from([(ann.clone(), "Ann".to_owned())]);
    let aliases = BTreeMap::from([
        (ann.clone(), "pr1".to_owned()),
        (bo.clone(), "pr2".to_owned()),
    ]);
    let mut seen = BTreeSet::new();
    let mut said = |id: &str, labels: &_| Display::model_mention(id, &aliases, labels, &mut seen);
    assert_eq!(
        [said(&ann, &labels), said(&ann, &labels)],
        ["Ann (pr1)", "pr1"]
    );
    assert_eq!([said(&bo, &labels), said(&bo, &labels)], ["pr2", "pr2"]);
    // A name that comes later is given at the first use that has it.
    labels.insert(bo.clone(), "Bo".into());
    assert_eq!(
        [said(&bo, &labels), said(&bo, &labels)],
        ["Bo (pr2)", "pr2"]
    );
    assert_eq!(seen, BTreeSet::from([ann, bo]));

    let cy = id("pr3");
    labels.insert(cy.clone(), "Cy".into());
    let mut said = |id: &str| Display::model_mention(id, &aliases, &labels, &mut seen);
    assert_eq!([said(&cy), said(&cy)], [format!("Cy ({cy})"), cy]);
}

proptest! {
    /// The law of a mention, for any order of uses of things with and without a name or a number.
    #[test]
    fn the_first_named_use_alone_carries_the_name(
        uses in proptest::collection::vec(1..7usize, 0..40),
        numbered in proptest::collection::btree_set(1..7usize, 0..7),
        named in proptest::collection::btree_set(1..7usize, 0..7),
    ) {
        let number = |n: &usize| format!("pr{n}");
        let aliases = numbered.iter().map(|n| (id(&number(n)), number(n))).collect();
        let labels = named.iter().map(|n| (id(&number(n)), format!("Name {n}"))).collect();
        let (mut seen, mut before) = (BTreeSet::new(), BTreeSet::new());
        for n in &uses {
            let full = id(&number(n));
            let short = if numbered.contains(n) { number(n) } else { full.clone() };
            let due = named.contains(n) && before.insert(n);
            let expected = if due { format!("Name {n} ({short})") } else { short };
            prop_assert_eq!(Display::model_mention(&full, &aliases, &labels, &mut seen), expected);
        }
    }
}

proptest! {
    // Each case is a start of the program.
    #![proptest_config(ProptestConfig::with_cases(12))]

    /// The same law on the display of a start, whatever its byte cap leaves out: each line shown is
    /// exact, the first shown that refers to a person with a name gives it, and the cap holds.
    #[test]
    fn any_start_names_each_asker_where_it_first_shows_it(
        asks in proptest::collection::vec((1..5usize, 0..500usize), 1..9),
        named in proptest::collection::btree_set(1..5usize, 0..5),
        most in 200..2_500usize,
    ) {
        let class = |length: &usize| "x".repeat(*length);
        let numbered = asks.iter().zip(1..);
        let world = World {
            asks: numbered
                .map(|((asker, length), n)| {
                    ask(&format!("as{n}"), &class(length), &format!("pr{asker}"))
                })
                .collect(),
            people: named.iter().map(|n| (id(&format!("pr{n}")), format!("Name {n}"))).collect(),
            ..World::default()
        };
        let shown = StandIn::open(world.within(most)).start(MODEL, &[]).text;
        prop_assert!(shown.len() <= most);
        let mut before = BTreeSet::new();
        for line in shown.lines() {
            let Some(rest) = line.strip_prefix("- open ask as") else {
                let reads = ["checkin.open_asks null", "start_map {}"];
                prop_assert!(reads.contains(&line), "{}", line);
                continue;
            };
            let n: usize = rest.split(' ').next().unwrap().parse().unwrap();
            let (asker, length) = &asks[n - 1];
            let due = named.contains(asker) && before.insert(asker);
            let who = if due { format!("Name {asker} (pr{asker})") } else { format!("pr{asker}") };
            let expected = format!(
                "- open ask as{n} ({}), asked by {who}, on rung 2; \
                 checkin.answer takes it with the effect e1",
                class(length)
            );
            prop_assert_eq!(line, expected);
        }
    }
}
