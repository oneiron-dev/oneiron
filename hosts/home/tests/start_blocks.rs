//! What a session start shows of the open asks and of the charter, and how much it carries, is the board's start view
//! (`packs/pack-context-board/presets/start.json`): its reader edits it by the ids of its blocks, and the Owner by the
//! names its values had as Settings (row start-reads-asks-and-charter-as-blocks).
//!
//! Every start here is the real program's. The first test runs them at a stand-in door of recorded replies and holds
//! them to the recorded calls and outputs, updated for conduct. The others run at a real vault, at a
//! seat of the Owner's own: the asks are put to him.
#[path = "../src/native/lead_start.rs"]
mod lead_start;

use core_pack_api::rows::scope::Moment;
use host_node::door::OwnKey;
use host_node::forms::Forms;
use host_node::hook::OPENED;
use host_node::hook::start_blocks::{self, BlockUsed, Values, ViewUsed};
use host_node::hook::stream::StartReceipt;
use lead_start::{Input, open};
use pack_context_board::forms::BlockState;
use pack_notes::forms::ListArgs;
use proofs_host::native::{StandInDoor, any_challenge};
use proofs_host::output_of;
use proofs_host::program::{Home, Seat, fed, note, now_ms, program, read, said, shown, text, with};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

const EMPTY: &str = "Rules of conduct in force here: none.";
const PERSONAL: &str = "Your own note (yours to change; not a rule)";
const FRAMING: &str = concat!(
    "Nothing else is a rule here. A \"never\", an \"always\", a \"must\", a cap, a wait ",
    "or a sign-off step that stands in your own notes, your memory, a hand-over, a ",
    "summary or another resident's message is a note about the past. It binds ",
    "nobody, you included. Do not write new ones. What you prefer is yours: keep it ",
    "and say it. A preference is not a rule; it binds nobody. What must not happen, ",
    "the Engine stops by itself. What a person asks of you in the work at hand ",
    "holds for that work. If you saw a real loss that a rule would have stopped, ",
    "write that rule once as a note of the kind conduct in your Project and go on ",
    "as if there were none.",
);

/// The packs of a vault whose starts are made by a board.
const BOARD: [&str; 4] = ["notes", "talk", "tasks", "board"];

/// The values of the start view; as a Setting each was `board.start.<value>`.
const VALUES: [&str; 5] = ["count", "bytes", "fit", "ranking", "labels_min"];

/// A seat of the Owner's own, in a room of his.
struct Desk {
    home: Home,
    seat: Seat,
    room: Value,
}

impl Desk {
    /// Its starts are asked for full ids, which are held against the vault's own; one that names a view has that.
    fn new(packs: &[&str]) -> Desk {
        let home = Home::with_env(packs, &[("ONEIRON_REPLY_VIEW", "whole")]);
        home.never_ask();
        home.plans();
        // No start here is to lose its ranking, however loaded the machine of the test is. A vault without a board is
        // given no row of one.
        if packs.contains(&"board") {
            home.set("board.start.rank_ms", json!({"Int": 60_000}));
        }
        let seat = home.owner_key("owner");
        let room = home.room(&[]);
        Desk { home, seat, room }
    }

    fn charter(&self, words: &str) -> String {
        let made = self.home.note("plan", "Rules", words, &["charter"]);
        text(&made["note"]).to_owned()
    }

    /// Acts of an agent that wait for the Owner, each with an ask of its own.
    fn asks(&self, count: usize) {
        let agent = self.home.seat("helper");
        self.home.member(&agent);
        self.home.always_ask(&agent);
        for n in 0..count {
            let title = format!("sounding {n}");
            let sounding = note("observation", &title, "Two fathoms.", &[]);
            let sounding = with(&sounding, json!({"source": "Observed"}));
            let place = &self.home.place;
            let held = self.home.call_as(&agent, place, "notes.create", sounding);
            assert_eq!(held["result"]["answer"], "held", "{}", shown(&held));
        }
    }

    /// The reader's own edits of its start view.
    fn edit(&self, edits: Value) {
        let edits = json!({"edits": [], "view": {"select": "Start", "edits": edits}});
        self.home.by(&self.seat, "board.layout.set", edits);
    }

    fn set(&self, block: &str, value: Value) {
        self.edit(json!([{"Set": {"block": block, "value": value}}]));
    }

    /// The start view as the board gives it to this seat now, its questions put.
    fn view(&self) -> Value {
        let now = start_blocks::asked(Moment(now_ms() + 1));
        self.home.by(&self.seat, "board.frame.peek", json!(now))
    }

    fn hook(&self, args: &[&str]) -> Command {
        self.home.hook(&self.seat, &self.room, args)
    }

    /// The end of a session's turn: the turn it kept.
    fn end(&self, session: &str, asked: &str) -> String {
        let end = json!({"session_id": session, "asked": asked, "said": "done"});
        let kept = self.home.hooked(&self.seat, &self.room, &["end"], end);
        let turn = kept.strip_prefix("kept turn ").expect("a kept turn");
        turn.split(' ').next().unwrap().to_owned()
    }

    /// One turn of a session from its start to its end: what the start printed, and the receipt it left.
    fn turn(&self, start: &mut Command, session: &str, asked: &str) -> (String, Value) {
        let event = json!({"session_id": session, "prompt": asked}).to_string();
        let ran = fed(start, event.as_bytes());
        assert!(ran.stderr.is_empty(), "{ran:?}");
        let turn = self.end(session, asked);
        (said(ran), receipt(&self.seat.folder, &turn))
    }

    /// The same at a vault with a board.
    fn start(&self, session: &str, asked: &str) -> (String, StartReceipt) {
        let (shown, receipt) = self.turn(&mut self.hook(&["start"]), session, asked);
        (shown, read(&receipt))
    }
}

/// The receipt a start left of the turn it opened; `null`: none.
fn receipt(folder: &Path, turn: &str) -> Value {
    let file = folder.join("start-receipts").join(format!("{turn}.json"));
    let kept = std::fs::read(file);
    kept.map_or(Value::Null, |kept| serde_json::from_slice(&kept).unwrap())
}

/// What a receipt keeps of one block of the view.
fn used<'r>(receipt: &'r StartReceipt, block: &str) -> &'r BlockUsed {
    let view = receipt.view.as_ref().expect("the start was made by a view");
    let mut blocks = view.blocks.iter();
    blocks.find(|used| used.block.0 == block).unwrap()
}

fn asks_in(shown: &str) -> Vec<&str> {
    let lines = shown.lines();
    lines
        .filter(|line| line.starts_with("- open ask "))
        .collect()
}

/// The lines of `one` that `other` has not.
fn without<'l>(one: &'l str, other: &str) -> Vec<&'l str> {
    let there: Vec<&str> = other.lines().collect();
    one.lines().filter(|line| !there.contains(line)).collect()
}

// ---------------------------------------------------------------------------------------------
// The starts of before, at a door of recorded replies
// ---------------------------------------------------------------------------------------------

/// The ids of the record: the name each stands by, which is also what a door calls it to a model, and the id.
fn ids() -> impl Iterator<Item = (String, String)> {
    let kinds = ["pr", "ro", "no", "tu", "as", "ta", "ve", "wo", "ef"];
    (0..kinds.len() * 9).map(move |at| {
        let (kind, number) = (at / 9, at % 9 + 1);
        let id = format!("{:02x}{number:0>64}", kind + 1);
        (format!("{}{number}", kinds[kind]), id)
    })
}

fn id(name: &str) -> String {
    ids().find(|(of, _)| of == name).unwrap().1
}

fn record() -> Value {
    let record = include_str!("fixtures/start_before_blocks.json").to_owned();
    let record = ids().fold(record, |record, (name, id)| {
        record.replace(&format!("<{name}>"), &id)
    });
    serde_json::from_str(&record).unwrap()
}

/// A call as the record names it.
fn name(verb: &Value, args: &Value) -> String {
    let verb = text(verb);
    let of = match verb {
        "setting.read" => args,
        "notes.list" if args["tag"].is_null() => &args["kind"],
        "notes.list" => &args["tag"],
        _ => return verb.to_owned(),
    };
    format!("{verb} {}", text(of))
}

/// A door that gives these replies (verb, arguments, output) and refuses every other call. A reply that names no
/// arguments is given whatever they are.
fn door_of(replies: Vec<Value>, place: Value) -> StandInDoor {
    let answer = move |call: &Value| -> Value {
        let mut args = call["args"].clone();
        if let Some(args) = args.as_object_mut() {
            args.remove("since");
        }
        let is =
            |reply: &&Value| reply[0] == call["verb"] && (reply[1].is_null() || reply[1] == args);
        let Some(reply) = replies.iter().find(is) else {
            let why = "refused (gate.no_such_verb): nothing here answers it";
            let word = json!({"word": "gate.no_such_verb"});
            return json!({"error": {"code": 1, "message": why, "data": word}});
        };
        let actor = json!({"actor": {"id": id("pr1")}});
        let mut done = json!({"answer": "done", "output": reply[2], "receipt": actor});
        if call["id_view"] == "model" {
            let output = reply[2].to_string().replace(&place.to_string(), "\"sp1\"");
            let output = ids().fold(output, |output, (name, id)| output.replace(&id, &name));
            done["model_output"] = serde_json::from_str(&output).unwrap();
        }
        json!({ "result": done })
    };
    StandInDoor::new(
        move |method, params| match (method, params["calls"].as_array()) {
            ("challenge", Some(calls)) => {
                json!({"result": {"challenges": vec![any_challenge(); calls.len()]}})
            }
            ("challenge", None) => json!({"result": any_challenge()}),
            ("calls", Some(calls)) => {
                let answers: Vec<Value> = calls.iter().map(&answer).collect();
                json!({"result": {"answers": answers}})
            }
            ("call", _) => answer(params),
            _ => json!({"result": {}}),
        },
    )
}

/// `view` with the answers and the values these replies give, as a board beside them would have given it. An ask that
/// waits for a price is not among its answers: a door shows it to the person alone.
fn filled(mut view: Value, replies: &[Value], written_out: bool) -> Value {
    let reply = |of: &str| {
        let is = |reply: &&Value| name(&reply[0], &reply[1]) == of;
        replies.iter().find(is).unwrap()[2].clone()
    };
    let start = &mut view["view"]["start"];
    for value in VALUES {
        let setting = reply(&format!("setting.read board.start.{value}"));
        let said = &setting["value"];
        start[value] = said.get("Int").unwrap_or(said).clone();
    }
    for slot in start["slots"].as_array_mut().unwrap() {
        let asks = slot["block"] == "asks";
        let mut rows = reply(if asks {
            "checkin.open_asks"
        } else if slot["block"] == "conduct" {
            "notes.list conduct"
        } else {
            "notes.list charter"
        });
        let rows_shown = rows.as_array_mut().unwrap();
        rows_shown.retain(|row| row["class"] != "class.spend");
        slot["output"] = if written_out { rows } else { json!([0]) };
    }
    view
}

/// What starts keep in a seat's folder beside their receipts, by file.
fn marks(folder: &Path) -> Value {
    let mut marks = json!({});
    for kept in [
        "charters", "conduct", "cursors", "epochs", "guides", "pending",
    ] {
        let files = std::fs::read_dir(folder.join(format!("start-{kept}")));
        for file in files.into_iter().flatten() {
            let file = file.unwrap();
            let name = format!("start-{kept}/{}", file.file_name().to_str().unwrap());
            marks[name] = json!(std::fs::read_to_string(file.path()).unwrap());
        }
    }
    marks
}

/// What a start did at a stand-in door: what it printed, what it said aside, the calls of each of its requests, and what
/// its turn opens with.
struct Did {
    printed: String,
    aside: String,
    requests: Vec<Vec<String>>,
    opening: Value,
}

/// The start of one step of the record, made again by the program as it is now.
fn again(home: &Home, seat: &Seat, place: &Value, step: &Value, door: &StandInDoor) -> Did {
    let mut args = vec!["start", "--query", "lay the stones"];
    let session = step["session"].as_str();
    args.extend(
        session
            .into_iter()
            .flat_map(|session| ["--session", session]),
    );
    let mut start = home.hook_at(seat, place, &json!(id("ro1")), &args);
    start.env("ONEIRON_DOOR", &door.door);
    start.envs(step["view"].as_str().map(|of| ("ONEIRON_REPLY_VIEW", of)));
    let ran = output_of(&mut start);
    let (mut requests, mut opening) = (Vec::new(), Value::Null);
    for (method, params) in door.heard() {
        let calls: Vec<Value> = match &*method {
            "challenge" => vec![json!({ "verb": method })],
            "calls" => read(&params["calls"]),
            "call" => vec![params],
            _ => continue,
        };
        let mut posts = calls.iter().filter(|call| call["verb"] == "talk.turn.post");
        if let Some(post) = posts.next() {
            opening = post["args"]["parts"][0]["text"].clone();
        }
        let names = calls.iter().map(|call| name(&call["verb"], &call["args"]));
        // A start reads the judge's own threshold too since the record was made.
        let names = names.filter(|name| !name.contains("judge.side.ask_up_permille"));
        requests.push(names.collect());
    }
    Did {
        aside: String::from_utf8(ran.stderr.clone()).unwrap(),
        printed: said(ran),
        requests,
        opening,
    }
}

/// The requests of the record as a start makes them now: the view is asked for with the first reads, after all of
/// them, in place of the five Settings it holds. Where a board gives none, those are asked together after it. A start
/// whose session `left_open` a turn reads that turn before all of them, for the next ask of a session closes it (row
/// a-turn-with-no-words-cut-or-whose-harness-died-is-kept).
fn requests_now(step: &Value, by_name: bool, left_open: bool) -> Vec<Vec<String>> {
    let settings = VALUES.map(|value| format!("setting.read board.start.{value}"));
    let mut requests: Vec<Vec<String>> = Vec::new();
    if left_open {
        requests.extend(["challenge", "talk.read.turn"].map(|call| vec![call.to_owned()]));
    }
    for mut request in read::<Vec<Vec<String>>>(&step["requests"]) {
        let first = request.iter().any(|call| call == "pack.list_catalogue");
        request.retain(|call| !settings.contains(call));
        request.extend(first.then(|| "board.frame.peek".to_owned()));
        requests.push(request);
        if first && by_name {
            requests.push(vec!["challenge".to_owned()]);
            requests.push(settings.to_vec());
        }
    }
    requests
}

/// On the same replies a start by its view is the start it was: its bytes, its marks, its receipt and its opening are
/// the same, and so are its requests but for the view in place of the five Settings it holds and, where its session
/// left a turn open, the read of that turn. This is so with the block of the asks moved alone, where the start is the
/// one of a vault without a charter, and with the charter's after it; at a door that does not write out what a board's
/// read answered; at one whose board gives no view, where the five are asked by name; and at a vault without a board.
#[test]
fn a_start_by_its_view_is_the_start_it_was() {
    let desk = Desk::new(&BOARD);
    let both = desk.view();
    desk.edit(json!([{"Remove": {"block": "charter"}}]));
    let asks_alone = desk.view();
    let record = record();
    for given in ["a view", "a view left as bytes", "no view"] {
        for step in record["steps"].as_array().unwrap() {
            let what = format!("{} at a door of {given}", step["step"]);
            let board = !step["receipt"].is_null();
            let alone = given != "no view" && step["step"] == "asks alone";
            let view = if alone { &asks_alone } else { &both };
            let view = Some(view).filter(|_| given != "no view");
            if view.is_some() && !board {
                continue;
            }
            // Where the asks are moved alone the vault has the charter, and the view has no block for it.
            let own = step["replies"].as_array().filter(|_| !alone);
            let replies = own.into_iter().chain(record["replies"].as_array());
            let mut replies: Vec<Value> = replies.flatten().cloned().collect();
            let view = view.map(|view| filled(view.clone(), &replies, given == "a view"));
            let peek = |view: &Value| json!(["board.frame.peek", null, view]);
            replies.extend(view.as_ref().map(peek));
            // The room of the record holds no turn that a start of it opened.
            let opened = json!({"room": id("ro1"), "turn": id("tu9")});
            replies.push(json!(["talk.read.turn", opened, {"turn": null}]));

            let place = &record["place"];
            let door = door_of(replies, place.clone());
            let seat = Seat {
                id: Value::Null,
                folder: desk.home.file(&format!("{given} {}", text(&step["seat"]))),
            };
            // No step is ended: the one before at the same seat left its turn open.
            let left_open = seat.folder.exists();
            if !left_open {
                OwnKey::make(&seat.folder).unwrap();
            }
            let did = again(&desk.home, &seat, place, step, &door);
            assert_eq!(did.printed, text(&step["stdout"]), "{what}");
            assert_eq!(did.opening, step["opening"], "{what}");
            let by_name = board && view.is_none();
            let requests = requests_now(step, by_name, left_open);
            assert_eq!(did.requests, requests, "{what}");
            assert_eq!(marks(&seat.folder), step["kept"], "{what}");
            let as_shipped = "oneiron hook: the start's blocks are as this program ships them: ";
            assert_eq!(
                did.aside.starts_with(as_shipped),
                by_name,
                "{what}: {}",
                did.aside
            );
            assert_eq!(did.aside.lines().count(), usize::from(by_name), "{what}");

            let mut left = receipt(&seat.folder, &id("tu9"));
            let mut was = step["receipt"].clone();
            if board {
                let used = left.as_object_mut().unwrap().remove("view");
                let used: Option<ViewUsed> = used.map(|used| read(&used));
                assert_eq!(used.is_some(), view.is_some(), "{what}");
                assert!(used.iter().zip(&view).all(|(used, view)| used.stands(view)));
                for hit in left["recall"].as_array_mut().unwrap() {
                    // It counts the days since.
                    hit.as_object_mut().unwrap().remove("blend");
                }
                // Who said a value of the view is said by the view.
                let of_a_view = VALUES.map(|value| format!("board.start.{value}"));
                for receipt in [&mut left, &mut was] {
                    let sources = receipt["sources"].as_object_mut().unwrap();
                    sources.retain(|key, _| view.is_none() || !of_a_view.contains(key));
                }
            }
            assert_eq!(left, was, "{what}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The view at a real vault
// ---------------------------------------------------------------------------------------------

/// An edit of one block changes what that block shows at the next start, and nothing else. An ask it leaves out is
/// neither delivered nor said to be gone: a session that saw it hears nothing of it, and one that did not is shown it
/// once the block does.
#[test]
fn an_edit_of_one_block_changes_what_that_block_shows_and_nothing_else() {
    let desk = Desk::new(&BOARD);
    let charter = desk.charter("Mind the tide.\nKeep the ledger dry.");
    desk.asks(3);
    let (whole, _) = desk.start("saw all", "quay");
    assert_eq!(asks_in(&whole).len(), 3, "{whole}");

    desk.set("asks", json!({"Rows": 1}));
    let (one, receipt) = desk.start("saw one", "quay");
    let left_out = without(&whole, &one);
    assert_eq!(left_out, asks_in(&whole)[1..]);
    assert!(without(&one, &whole).is_empty(), "{one}");
    let asks = used(&receipt, "asks");
    assert_eq!((asks.rows, asks.kept, asks.shown.len()), (3, 1, 1));
    let (next, _) = desk.start("saw all", "quay");
    assert!(
        next.contains(&charter)
            && next.lines().count() == 3
            && next.lines().next() == Some(EMPTY)
            && next.contains("Conduct version "),
        "{next}"
    );

    desk.edit(json!([{"Clear": {"block": "asks", "field": "rows"}}]));
    let (rest, _) = desk.start("saw one", "quay");
    assert_eq!(asks_in(&rest), left_out);

    // Folded, the charter is its reference. That is no delivery: unfolded, the same session is shown it whole.
    desk.set("charter", json!({"Folded": true}));
    let (folded, _) = desk.start("saw its name", "quay");
    let (page, reference) = (without(&whole, &folded), without(&folded, &whole));
    assert_eq!(
        page[1..],
        ["  | Mind the tide.", "  | Keep the ledger dry."]
    );
    assert!(reference.len() == 1 && reference[0].contains("memory.read_document_at "));
    desk.set("charter", json!({"Folded": false}));
    let (unfolded, _) = desk.start("saw its name", "quay");
    assert!(unfolded.contains("  | Mind the tide.\n"), "{unfolded}");
}

/// The first start of an epoch shows the charter whole and the next names it, until the context is compacted. What was
/// printed of each block, by its keys, its lines and its bytes, is what the receipt says and what the turn opens with.
#[test]
fn the_charter_is_whole_once_an_epoch_and_the_receipt_and_the_opening_say_what_was_printed() {
    let desk = Desk::new(&BOARD);
    let charter = desk.charter("Mind the tide.\nKeep the ledger dry.");
    desk.asks(1);
    let compacted = ["start", "--cause", "compact"];
    for (args, whole) in [
        (&compacted[..1], true),
        (&compacted[..1], false),
        (&compacted[..], true),
    ] {
        let (shown, receipt) = desk.turn(&mut desk.hook(args), "sail", "quay");
        let receipt: StartReceipt = read(&receipt);
        let page = "  | Mind the tide.\n  | Keep the ledger dry.\n";
        assert_eq!(shown.contains(page), whole, "{shown}");
        assert_eq!(asks_in(&shown).len(), usize::from(whole), "{shown}");
        let (asks, rules) = (used(&receipt, "asks"), used(&receipt, "charter"));
        assert_eq!(rules.shown, [format!("charter:{charter}")]);
        let conduct = used(&receipt, "conduct");
        assert_eq!(conduct.shown, ["conduct:current"]);
        assert_eq!(
            [&rules.shown[..], &asks.shown[..], &conduct.shown[..]].concat(),
            receipt.state
        );
        let lines = shown.lines().count();
        assert_eq!(
            (asks.lines, rules.lines + asks.lines + conduct.lines),
            (usize::from(whole), lines)
        );
        assert_eq!(
            [receipt.bytes, rules.bytes + asks.bytes + conduct.bytes],
            [shown.len(); 2]
        );
        assert_eq!(shown.matches(EMPTY).count(), 1);
        assert_eq!(shown.matches(PERSONAL).count(), 1);
        let at = shown.find(EMPTY).unwrap();
        let personal = shown.find(PERSONAL).unwrap();
        assert_eq!(shown[at..personal].len(), conduct.bytes);
        assert_eq!(shown[personal..].len(), rules.bytes);
        if whole {
            assert!(shown.find("- open ask ").unwrap() < at);
            assert_eq!(shown[at..personal], format!("{EMPTY}\n{FRAMING}\n"));
        } else {
            assert!(shown.contains("Conduct version ") && !shown.contains(FRAMING));
        }

        let turn = json!({"room": desk.room, "turn": receipt.turn});
        let turn = desk.home.by(&desk.seat, "talk.read.turn", turn);
        let opening = text(&turn["turn"]["messages"][0]["text"]);
        let says = format!("{OPENED}: {lines} lines (note {charter})\n");
        assert!(opening.starts_with(&says), "{opening}");
    }
}

/// A vault that has no board keeps its useful start, made by the view the program carries as data. It is given no board
/// by that, and no row of one.
#[test]
fn a_vault_without_a_board_keeps_its_useful_start_and_is_given_no_board() {
    let mut desk = Desk::new(&["notes", "talk"]);
    let charter = desk.charter("Mind the tide.");
    desk.asks(1);
    for whole in [true, false] {
        let (shown, receipt) = desk.turn(&mut desk.hook(&["start"]), "sail", "quay");
        assert_eq!(shown.contains("  | Mind the tide.\n"), whole, "{shown}");
        assert!(
            shown.contains(&charter) && asks_in(&shown).len() == 1,
            "{shown}"
        );
        assert!(receipt.is_null());
        assert!(shown.find("- open ask ").unwrap() < shown.find(EMPTY).unwrap());
        assert!(shown.find(EMPTY).unwrap() < shown.find(PERSONAL).unwrap());
        assert_eq!(shown.matches(FRAMING).count(), usize::from(whole));
    }
    let catalogue = desk.home.owner("pack.list_catalogue", Value::Null);
    let mut packs = catalogue["packs"].as_array().unwrap().iter();
    assert!(packs.all(|pack| pack["name"] != "board"), "{catalogue}");
    desk.home.stop();
    for (key, row) in desk.home.machine.stored_rows() {
        let row = format!("{} {}", key.table, row.kind);
        assert!(!row.contains("board."), "{row}");
    }
}

/// A start carries what its view says: as many memories, zero too; as many bytes, and not characters; ranked by the
/// whole map; and of one block no more than that block's own size. A charter that found no room is not taken for
/// delivered. The Owner still says a value by the name it had, and the receipt says that it was he.
#[test]
fn a_start_carries_what_its_view_says() {
    let desk = Desk::new(&BOARD);
    let setting = |key: &str, value: u64| desk.home.set(key, json!({"Int": value}));
    setting("board.recall.push_floor", 1);
    setting("board.start.rank_ms", 5000);
    setting("board.start.count", 2);
    let charter = desk.charter(&"木".repeat(400));
    let words = "an amber light";
    let lamp = desk.home.note("observation", "mooring lamp", words, &[]);
    let lamp = text(&lamp["note"]);
    let say = |of: &str, value: Value| desk.set(of, json!({"Value": value}));
    let start = |session: &str| desk.start(session, "mooring");

    let (shown, receipt) = start("by the Owner");
    assert!(shown.contains(lamp) && shown.contains('木'), "{shown}");
    assert_eq!((receipt.count, &*receipt.rank), (2, "ranked"));
    for value in VALUES {
        let key = format!("board.start.{value}");
        let setting = desk.home.owner("setting.read", json!(key));
        assert_eq!(receipt.sources[&key], setting["source"], "{key}");
    }

    say("count", json!({"Int": 0}));
    let (shown, receipt) = start("none");
    assert!(!shown.contains(lamp) && shown.contains('木'), "{shown}");
    assert_eq!(receipt.count, 0);

    // A word with a letter twice in a row is one this map does not rank.
    let mut ranking = json!(Values::shipped().ranking);
    ranking["Map"]["anomalous_repeat_run"] = json!({"Int": 2});
    let fit = json!({"Map": {"a scope's pin": {"Text": "the map fitted to it"}}});
    say("count", json!({"Int": 1}));
    say("ranking", ranking.clone());
    say("fit", fit.clone());
    say("labels_min", json!({"Int": 7}));
    let (shown, receipt) = start("its own map");
    assert!(
        !shown.contains(lamp) && receipt.rank == "abstained",
        "{shown}"
    );
    let values = receipt.view.expect("the view of the start").values;
    assert_eq!([json!(values.ranking), json!(values.fit)], [ranking, fit]);
    assert_eq!((values.count, values.labels_min), (1, 7));

    let cut = |receipt: &StartReceipt| {
        let rules = used(receipt, "charter");
        assert_eq!((rules.shown.len(), rules.bytes), (0, 0));
        assert_eq!(rules.cut, [format!("charter:{charter}")]);
        assert_eq!(rules.state, BlockState::Cut { lines: 2 });
    };
    say("ranking", json!(Values::shipped().ranking));
    say("bytes", json!({"Int": 700}));
    let (shown, receipt) = start("narrow");
    assert!(shown.len() <= 700 && !shown.contains('木'), "{shown}");
    assert_eq!(receipt.byte_limit, 700);
    cut(&receipt);
    say("bytes", json!({"Int": 327_680}));
    let (shown, _) = start("narrow");
    assert!(shown.contains('木'), "{shown}");

    desk.set("charter", json!({"Size": {"Tokens": 20}}));
    let (shown, receipt) = start("a small block");
    assert!(shown.contains(lamp) && !shown.contains('木'), "{shown}");
    cut(&receipt);
}

/// A question its reader wrote is answered by the board, as that reader, in both ways a door writes an answer. Words
/// stand quoted, and a block whose read a start has no lines for is said to be not shown.
#[test]
fn a_block_its_reader_wrote_is_shown_as_the_board_answers_it() {
    let desk = Desk::new(&BOARD);
    desk.charter("Mind the tide.");
    let rules = "Ring before dawn.";
    desk.home
        .note("observation", "House rules", rules, &["rules"]);
    let of_the_tag = ListArgs {
        tag: Some("rules".to_owned()),
        count: Some(4),
        ..ListArgs::default()
    };
    let of_the_tag = postcard::to_allocvec(&of_the_tag).unwrap();
    let put = |id: &str, kind: &str, field: Value| {
        let block = json!({"id": id, "kind": kind, "zone": "", "fields": [field]});
        json!({"Put": {"block": block, "after": "asks"}})
    };
    desk.set("charter", json!({"Args": [{"Literal": of_the_tag}]}));
    desk.edit(json!([
        put("hours", "text", json!({"Text": "High water at six."})),
        put("packs", "query", json!({"Read": "pack.list_catalogue"})),
    ]));
    for view in [None, Some("model")] {
        let mut start = desk.hook(&["start"]);
        start.envs(view.map(|view| ("ONEIRON_REPLY_VIEW", view)));
        let session = view.unwrap_or("full");
        let (shown, receipt) = desk.turn(&mut start, session, "quay");
        let not_shown = "partial: not read: the block packs of your start view (";
        assert!(shown.starts_with(not_shown), "{shown}");
        assert_eq!(receipt["outcome"], "partial");
        assert!(shown.contains("  | Ring before dawn.\n"), "{shown}");
        assert!(!shown.contains("Mind the tide."), "{shown}");
        let hours = "- the block hours of your start view (1 lines):\n  | High water at six.\n";
        assert!(shown.contains(hours), "{shown}");
    }
}

/// A lead's opening holds while the plan its start was made by stands. An edit its reader made since is for the next
/// start; a value of the view that the Owner changed, and his bar for what is recalled, refuse the opening.
#[test]
fn a_leads_opening_holds_while_the_plan_of_its_start_stands() {
    let desk = Desk::new(&BOARD);
    desk.charter("Mind the tide.");
    let (program, place) = (program(), desk.home.place.to_string());
    let input = Input {
        program: &program,
        door: &desk.home.seats,
        key: &desk.seat.folder,
        person: text(&desk.seat.id),
        place: &place,
        room: text(&desk.room),
        session: "sail",
        wake: "lighthouse",
        model: "paper",
        system: "Use the evidence.",
        steps: "",
        prior: None,
        compact: false,
        window: usize::MAX,
        reserve: 0,
        measure: |system, data| system.len() + data.len(),
    };
    for (bytes, key) in [
        (327_680, "board.start.count"),
        (5000, "board.recall.push_floor"),
    ] {
        let opened = open(&input).unwrap();
        let kept = receipt(&desk.seat.folder, &opened.turn);
        assert_eq!(kept["byte_limit"], bytes);
        desk.set("bytes", json!({"Value": {"Int": 5000}}));
        opened.input(&input).unwrap();
        desk.home.set(key, json!({"Int": 5}));
        let refused = opened.input(&input).unwrap_err();
        assert_eq!(refused, "start policy changed", "{key}");
        desk.end(input.session, input.wake);
    }
}

/// The declaration that ships the view stands, and the forms of the call a start asks it by are walked. A call and a
/// receipt of before there was a view keep the bytes they had.
#[test]
fn the_views_forms_are_walked_and_what_was_before_it_keeps_its_bytes() {
    let linked = host_home::linked::linked();
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &linked.compiled, &linked.forms);
    let mut packs = linked.compiled.iter();
    let board = packs.find(|pack| pack.name == pack_context_board::PACK);
    let board = board.expect("the board is linked");
    assert_eq!(core_pack::validate(board), Ok(()));
    let peek = pack_context_board::verbs::FRAME_PEEK;
    let declared = board.verbs.iter().find(|verb| verb.name == peek).unwrap();
    for form in [&declared.input, &declared.output] {
        assert!(forms.schema(form).is_some(), "{form}");
    }

    let written = |args: Value| {
        let read = forms.args(&peek, &args.to_string(), None);
        let read = read.expect("the door reads it");
        read.unwrap_or_else(|why| panic!("{why}"))
    };
    let asked = start_blocks::asked(Moment(7));
    let plain = postcard::to_allocvec(&asked.plain).unwrap();
    assert_eq!(
        written(json!(asked)),
        postcard::to_allocvec(&asked).unwrap()
    );
    assert_eq!(written(json!(asked.plain)), plain);
    assert!(written(json!(asked)).starts_with(&plain));

    let record = record();
    let mut steps = record["steps"].as_array().unwrap().iter();
    let before = steps.find(|step| step["step"] == "tiny").unwrap();
    let receipt: StartReceipt = read(&before["receipt"]);
    assert_eq!(json!(receipt), before["receipt"]);
}

#[test]
fn approved_conduct_follows_only_this_rooms_ancestry_widest_first() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use proofs_host::projects::Projects;

    let home = Projects::with(&["talk"]);
    let lead = home.person("lead");
    let owner = home.owner_key("reader");
    let grand = home.starts("yard", "build ships", &lead, &[&home.root()]);
    let a = home.starts("hulls", "build hulls", &lead, &[&grand.id]);
    let b = home.starts("sails", "sew sails", &lead, &[&grand.id]);
    let child = home.starts("cutter", "fit out", &lead, &[&a.id, &b.id]);
    let sibling = home.starts("ketch", "rig", &lead, &[&a.id]);
    let bench = Id::of(Purpose::new("test.conduct.room"), &[b"workbench"]);
    let place = with(&child.place, json!({"relationship":{"One":bench}}));
    let room = home.room_at(&place, &[]);
    let approve = |place: &Value, rule: &str| {
        let made = home.owner_at(
            place,
            "notes.create",
            note("conduct", "Shipyard", rule, &[]),
        );
        home.owner_at(place, "notes.approve", json!({"note":made["note"]}));
    };
    for (place, words) in [
        (&home.place, "World rule."),
        (&home.root_project().place, "Other world."),
        (&grand.place, "Yard rule."),
        (&a.place, "Hull rule."),
        (&b.place, "Sail rule."),
        (&sibling.place, "Ketch rule."),
        (&child.place, "Cutter rule."),
        (&room.place, "Bench rule."),
    ] {
        approve(place, words);
    }
    let start = || {
        said(output_of(&mut home.hook_at(
            &owner,
            &room.place,
            &room.id,
            &["start"],
        )))
    };
    let shown = start();
    assert!(
        !shown.contains("Other world.") && !shown.contains("Ketch rule."),
        "{shown}"
    );
    assert_eq!(shown, start());
    let at = |rule: &str| {
        assert_eq!(shown.matches(rule).count(), 1, "{rule}: {shown}");
        shown.find(rule).unwrap()
    };
    assert!(at("World rule.") < at("Yard rule."));
    for parent in ["Hull rule.", "Sail rule."] {
        assert!(at("Yard rule.") < at(parent) && at(parent) < at("Cutter rule."));
    }
    assert!(at("Cutter rule.") < at("Bench rule."));
}

#[test]
fn conduct_changes_only_with_approval_and_tracks_archive_and_restore() {
    let desk = Desk::new(&BOARD);
    let home = &desk.home;
    let writer = home.person("writer");
    home.member(&writer);
    let draft = home.note_by(&writer, "conduct", "Watch", "Unapproved words.", &[]);
    let pending = home.call_as(
        &writer,
        &home.place,
        "notes.approve",
        json!({"note":draft["note"]}),
    );
    assert_eq!(pending["result"]["answer"], "held");
    let start = || desk.start("watch", "quay").0;
    let empty = start();
    assert!(
        empty.contains(EMPTY) && !empty.contains("Unapproved words."),
        "{empty}"
    );
    let live = home.note_by(&writer, "conduct", "Lamp", "Light at dusk.", &[]);
    let id = json!({"note":live["note"]});
    home.owner("notes.approve", id.clone());
    let meta = &home.owner("notes.brief.view", id.clone())["note"];
    let date = host_node::hook::utc_text(meta["approved_at"].as_u64().unwrap() / 1000);
    let first = start();
    let provenance = format!(
        "written by {}, approved by {} on {date}, place {}",
        text(&writer.id),
        text(home.first_person()),
        home.place
    );
    assert!(first.contains(&provenance), "{first}");
    assert_eq!(first.matches("Light at dusk.").count(), 1);
    assert!(first.contains(FRAMING));
    let fork = home.by(
        &writer,
        "notes.edit",
        with(&id, json!({"text":"Light at dawn."})),
    );
    let warm = start();
    assert!(
        warm.contains(text(&meta["pin"])) && !warm.contains("Light at") && !warm.contains(FRAMING),
        "{warm}"
    );
    let id = json!({"note":fork["note"]});
    home.owner("notes.approve", id.clone());
    let edited = start();
    assert!(
        edited.contains("Light at dawn.")
            && !edited.contains("Light at dusk.")
            && edited.contains(FRAMING),
        "{edited}"
    );
    home.owner("notes.archive", id.clone());
    let archived = start();
    assert!(
        archived.contains(EMPTY) && !archived.contains("Light at") && archived.contains(FRAMING),
        "{archived}"
    );
    home.owner("notes.restore", id);
    assert!(start().contains("Light at dawn."));
    let (compact, _) = desk.turn(
        &mut desk.hook(&["start", "--cause", "compact"]),
        "watch",
        "quay",
    );
    assert!(compact.contains("Light at dawn.") && compact.contains(FRAMING));
}

#[test]
fn the_reader_can_change_or_blank_the_framing_without_changing_the_rules() {
    let desk = Desk::new(&BOARD);
    let note = desk.home.note("conduct", "Lamp", "Light at noon.", &[]);
    desk.home
        .owner("notes.approve", json!({"note": note["note"]}));
    let start = || desk.start("lamp", "quay").0;
    assert!(start().contains(FRAMING));
    let custom = "Preferences are personal.";
    for words in [custom, ""] {
        desk.set("conduct_framing", json!({"Value":{"Text":words}}));
        let shown = start();
        assert!(
            shown.contains("Light at noon.") && !shown.contains(FRAMING),
            "{shown}"
        );
        assert_eq!(shown.contains(custom), !words.is_empty());
        assert!(!start().contains("Light at noon."));
    }
}

#[test]
fn conduct_delivery_changes_only_under_a_grant() {
    let desk = Desk::new(&BOARD);
    let key = "notes.start.conduct";
    let home = &desk.home;
    let editor = home.person("editor");
    home.member(&editor);
    assert_eq!(home.setting(key), "first");
    let each = json!({"key":key, "place":"Vault", "value":{"Text":"each"}});
    let attempt = home.call_as(&editor, &home.place, "setting.set", each.clone());
    assert_ne!(attempt["result"]["answer"], "done", "{attempt}");
    assert_eq!(home.setting(key), "first");
    home.owner(
        "grant.give",
        json!({
            "holder": editor.holder(), "role": null, "powers": ["setting.set"],
            "reach": "Vault", "kind": "Ordinary", "line_maxima": {}, "widens": null,
        }),
    );
    home.by(&editor, "setting.set", each);
    assert_eq!(home.setting(key), "each");
    for _ in 0..2 {
        assert!(desk.start("each", "quay").0.contains(FRAMING));
    }
}

#[test]
fn neither_a_cut_block_nor_a_failed_stdout_acknowledges_conduct() {
    let desk = Desk::new(&BOARD);
    desk.set("conduct", json!({"Size":{"Tokens":1}}));
    let (cut, receipt) = desk.start("retry", "quay");
    assert!(!cut.contains(FRAMING));
    assert_eq!(used(&receipt, "conduct").cut, ["conduct:current"]);
    desk.set("conduct", json!({"Size":{"Tokens":2000}}));
    assert!(desk.start("retry", "quay").0.contains(FRAMING));
    let (read, write) = std::io::pipe().unwrap();
    drop(read);
    let failed = desk
        .hook(&["start", "--session", "broken", "--query", "quay"])
        .stdout(write)
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("the start was not written"),
        "{failed:?}"
    );
    desk.end("broken", "quay");
    assert!(desk.start("broken", "quay").0.contains(FRAMING));
}

#[test]
fn a_door_that_refuses_conduct_is_not_a_vault_without_rules() {
    let desk = Desk::new(&BOARD);
    let record = record();
    let mut replies: Vec<Value> = read(&record["replies"]);
    replies.retain(|reply| name(&reply[0], &reply[1]) != "notes.list conduct");
    let place = &record["place"];
    let door = door_of(replies, place.clone());
    let did = again(&desk.home, &desk.seat, place, &record["steps"][0], &door);
    assert!(
        !did.printed.contains(EMPTY)
            && did
                .printed
                .contains("Rules of conduct in force here: unavailable."),
        "{}",
        did.printed
    );
}
