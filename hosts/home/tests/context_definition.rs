//! What an agent is shown before a model call is a definition it edits by the ids of its blocks, and every such request
//! can say why it was as it was (row `board-edits-the-view-and-explains-it`).
//!
//! One agent works in one Project, through the real `oneiron` program, the real Gate and the real home packs. The one
//! stand-in is the filler of `model.slot`: it keeps each request it is handed and answers a text of its own, so no model
//! and no network is reached. The second test and the third are of what such a request recalls. The fourth opens one
//! vault with two builds, the board's before its shape was a definition and today's.

mod seat_window_support;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_a::setting;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Reach, pack_holder};
use core_pack_api::decls::setting::{SettingPlace, Slot, Value as Said, ValueInForce};
use core_pack_api::definition::{BlockId, BlockKind, FieldValue, Placed, Sparse};
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, Version,
};
use host_node::forms::Forms;
use host_node::{Host, Opening};
use pack_agent_dispatch::forms::{Advance, Advanced, Cause, SeatEnd, WakeArgs};
use pack_context_board::forms::{
    BlockSeen, BuildArgs, BuildCall, Frame, FrameAnswer, LayoutEdits, Part, PinArgs, Pinned,
    Select, ViewAsked,
};
use pack_context_board::{keys, kinds, verbs};
use pack_model_routing::forms::Role;
use pack_recall_ranking::forms::{AskArgs, Mark, PlanSaveArgs, PlanSaved, Reply};
use pack_recall_ranking::plan::{PlanAsked, PlanVersion};
use pack_tasks::forms::{
    CreateArgs, Created, FinishArgs, Moved, NoteArgs, ReviseArgs, Revised, TaskRef, WaitArgs,
};
use proofs_host::{Build, Vault, decode};
use seat_window_support::{
    AgentSeat, CapturedSlotRequest, CliReply, DoorSession, SCRIPTED_OFFER, SeatWindowVault,
    accepted_fact_key, linked, test_id,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// The tasks of the Project beside those of the runs: more than the block of the agent's view shows.
const TASKS: usize = 25;

/// What each run's own task asks for.
const SAID: &str = "Say what stands open here.";

/// An agent at work in a Project, on an open vault.
struct Desk {
    vault: SeatWindowVault,
    host: Host,
    agent: AgentSeat,
    /// The world the Project's rows stand in, the whole of it.
    world: Place,
    project: Place,
}

/// A Project the Owner starts from the vault's root project by his own side of the door, with `member` on its roster;
/// its place.
fn started(door: &DoorSession<'_>, owner: Id, root: &Value, member: Id) -> Place {
    let card = json!({
        "name": "orchard", "goal": null, "lead": null, "board": [owner], "members": [member],
        "parents": [root["project"]], "world": root["place"]["world"],
        "slice": {"places": null, "powers": null},
    });
    let card = json!({"card": card, "shown_to": owner});
    let card = door.owner_call_done("project.propose", None, card)["output"].take();
    let framed = door.owner_rpc("project_frame", json!({ "card": card }));
    let framed = &framed["result"];
    let start = json!({
        "verb": "project.start", "args_raw": framed["args_raw"], "call": "start the orchard",
    });
    let mut reply = door.owner_rpc("call", start.clone());
    for _ in 0..100 {
        if reply["result"]["answer"] != "held" {
            break;
        }
        door.approve_all_open_asks();
        reply = door.owner_rpc("call", start.clone());
    }
    assert_eq!(reply["result"]["answer"], "done", "project.start: {reply}");
    serde_json::from_value(framed["place"].clone()).expect("a place")
}

/// One run of the agent, whose first step was sent.
struct Turn {
    run: Id,
    cause: Cause,
    parked_ms: u64,
    sent: CapturedSlotRequest,
}

impl Desk {
    fn open() -> Desk {
        Desk::open_with(|_| {})
    }

    /// The same, in a build that `prepare` changes last.
    fn open_with(prepare: impl FnOnce(&mut Opening)) -> Desk {
        let vault = SeatWindowVault::new("world-context-definition", 500_000);
        let mut opening = vault.build_opening();
        prepare(&mut opening);
        // Code Mode's own JavaScript guest, for the block that is a program.
        let core = core_gate::tables::core_decl().expect("the core's declaration");
        let forms = Forms::of(&core, &opening.compiled, &opening.forms);
        opening.ports.runner = host_node::program::fenced_runner_with_forms(Arc::new(forms));
        let mut host = proofs_host::open(opening);
        let owner = vault.owner_person;
        let (agent, world, project) = vault.serve(&mut host, |door| {
            let root = door.owner_rpc("project_frame", json!({}))["result"].take();
            let world = serde_json::from_value(root["place"]["world"].clone());
            let world = Place::whole_world(world.expect("the root project's world"));
            door.install_objective_28_packs();
            door.install_pack("codemode");
            door.configure_scripted_model(world);
            let powers = [
                pack_agent_dispatch::verbs::WAKE,
                pack_agent_dispatch::verbs::ADVANCE,
            ];
            let agent = door.enrol_agent("reader", world, &powers);
            let project = started(door, owner, &root, agent.person);
            (agent, world, project)
        });
        Desk {
            vault,
            host,
            agent,
            world,
            project,
        }
    }

    /// The board reads for the agent, and who stands between them, the loop and what dispatches it, may read no more
    /// than the Owner lets them: from now on what the agent's view asks for.
    fn let_the_loop_read(&mut self) {
        for pack in [pack_agent_dispatch::PACK, pack_agent_loop::PACK] {
            let given = json!({
                "holder": pack_holder(&pack), "role": null,
                "powers": ["tasks.list", "model.offers"],
                "reach": Reach::At(self.world), "kind": "Ordinary", "line_maxima": {}, "widens": null,
            });
            self.vault.serve(&mut self.host, |door| {
                door.owner_call_done("grant.give", None, given);
            });
        }
    }

    /// An open task of the Project, which the Owner makes; its row.
    fn open_task(&mut self, number: usize) -> Value {
        let args = json!(CreateArgs::line(&line(number)));
        let made = self.owner("tasks.create", args);
        let task: Id = serde_json::from_value(made["task"].clone()).expect("a task");
        json!(RowKey::by_id(TABLE_ENTITY, task))
    }

    fn owner(&mut self, verb: &str, args: Value) -> Value {
        let place = Some(self.project);
        self.vault.machine.later(10);
        self.vault.serve(&mut self.host, |door| {
            door.owner_call_done(verb, place, args)["output"].take()
        })
    }

    /// The agent's own call at the Project, by the program at its seat.
    fn asks(&mut self, verb: &Name, args: Value) -> CliReply {
        let place = json!(self.project).to_string();
        let words = ["call", verb.as_str(), "--place", &place, "--args-stdin"];
        let (agent, args) = (&self.agent, args.to_string());
        self.vault.machine.later(10);
        self.vault.serve(&mut self.host, |door| {
            door.cli_as_agent(agent, &words, args.as_bytes())
        })
    }

    fn agent(&mut self, verb: &Name, args: Value) -> Value {
        let reply = self.asks(verb, args);
        assert!(reply.is_done(), "{verb}: {reply:?}");
        reply.json.expect("json")["output"].take()
    }

    /// Edits of the agent's own view of a turn; how many of them wait for its next one.
    fn edits(&mut self, edits: Value) -> u64 {
        let args = json!({"edits": [], "view": {"edits": edits}});
        let staged = self.agent(&verbs::LAYOUT_SET, args);
        staged["staged"].as_u64().expect("a count")
    }

    fn advance(&mut self, cause: &Cause, expected: u64) -> Advanced {
        let args = Advance {
            cause: cause.clone(),
            expected,
        };
        let (agent, place) = (&self.agent, self.project);
        let call = format!("{}-{expected}", call_name(cause));
        let reply = self.vault.serve(&mut self.host, |door| {
            door.cli_advance_stdin(agent, place, &args, Some(&call))
        });
        assert!(reply.is_done(), "advance {expected}: {reply:?}");
        reply.decode_output()
    }

    /// The one request that was sent since `before` of them were.
    fn sent_since(&self, before: usize) -> CapturedSlotRequest {
        let mut sent = self.vault.slot.captured().split_off(before);
        assert_eq!(sent.len(), 1, "one request is sent");
        sent.remove(0)
    }

    /// The agent's next run, for a task of its own; what the model was sent.
    fn turn(&mut self, line: &str) -> Turn {
        let (agent, place) = (self.agent.clone(), self.project);
        self.vault.machine.later(10);
        let (task, attempt) = self.vault.serve(&mut self.host, |door| {
            let task = door.create_and_assign_task(place, line, SAID, agent.person);
            let taken = door.agent_take_task(&agent, place, task);
            (task, taken.attempt.expect("the first attempt"))
        });
        let cause = Cause {
            kind: Name::new("tasks.fact"),
            row: accepted_fact_key(&self.host, task, attempt),
        };
        let wake = WakeArgs {
            agent: agent.person,
            cause: cause.clone(),
            line: None,
            class: None,
            job: None,
            from: None,
        };
        let woken = self.vault.serve(&mut self.host, |door| {
            door.cli_wake_raw(&agent, place, &wake)
        });
        assert!(woken.is_done(), "dispatch.wake: {woken:?}");
        let before = self.vault.slot.call_count();
        self.vault.slot.push_text_reply("```");
        self.vault.machine.later(10);
        self.advance(&cause, 0);
        let end = self.advance(&cause, 1);
        let SeatEnd::Parked { after_ms, .. } = end.seat.end else {
            panic!("the stand-in's text parks the run: {:?}", end.seat);
        };
        Turn {
            run: end.run,
            cause,
            parked_ms: after_ms,
            sent: self.sent_since(before),
        }
    }

    /// What the next step of the same run is sent.
    fn next_step(&mut self, turn: &Turn) -> CapturedSlotRequest {
        let before = self.vault.slot.call_count();
        self.vault.slot.push_text_reply("```");
        self.vault.machine.later(turn.parked_ms);
        self.advance(&turn.cause, 2);
        self.advance(&turn.cause, 3);
        self.sent_since(before)
    }

    fn asks_why(&mut self, turn: &Turn, step: u64) -> CliReply {
        // A step's board has no id of its own: the run and the step name it.
        let args = json!({"run": turn.run, "frame": turn.run, "explain": {"Step": step}});
        self.asks(&verbs::FRAME_READ, args)
    }

    /// Why the board of the run's first step was as it was, by the one read of the pack.
    fn why(&mut self, turn: &Turn) -> Value {
        let reply = self.asks_why(turn, 0);
        assert!(reply.is_done(), "board.frame.read: {reply:?}");
        reply.json.expect("json")["output"]["view"]["derivation"].take()
    }
}

/// A name for the calls of one cause.
fn call_name(cause: &Cause) -> String {
    let row: Vec<String> = cause
        .row
        .key
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    row.concat()
}

fn line(number: usize) -> String {
    format!("orchard-{number:02}")
}

/// The orchard's tasks a board shows, in its order: the rows of them alone name their line so, and what is recalled
/// for a run beside its board does not.
fn listed(text: &str) -> Vec<String> {
    let lines = text.split("line=\"").skip(1);
    let named = lines.filter_map(|rest| rest.split('"').next());
    let named = named.filter(|line| line.starts_with("orchard-"));
    named.map(str::to_owned).collect()
}

fn block<'a>(derivation: &'a Value, id: &str) -> &'a Value {
    let blocks = derivation["blocks"].as_array().expect("its blocks");
    let mut here = blocks
        .iter()
        .filter(|block| block["planned"]["path"] == json!([id]));
    here.next()
        .unwrap_or_else(|| panic!("no block {id}: {derivation}"))
}

/// The block an agent writes to be shown the open tasks of the place it works in: the newest first, twenty of them,
/// in a hundredth part of the window of whichever model is asked.
fn open_tasks() -> Value {
    json!({"Put": {"after": "section", "block": {"id": "open", "kind": "query", "zone": "", "fields": [
        {"Read": "tasks.list"},
        {"Filter": [{"cell": "live", "is": ["true"]}]},
        {"Rows": 20},
        {"Sort": [{"cell": "made", "descending": true}]},
        {"Size": {"Window": {"num": 1, "den": 100}}},
    ]}}})
}

/// The same place in the view, held by a program: many more lines than a board had room for before, 3,000 tokens.
fn program() -> Value {
    let furrow = "(_, n) => 'furrow ' + n + ' of the program'";
    let code = format!("finish(Array.from({{length: 400}}, {furrow}).join('\\n'))");
    json!([
        {"Remove": {"block": "open"}},
        {"Put": {"after": "section", "block": {"id": "open", "kind": "program", "zone": "", "fields": [
            {"Program": {"Inline": code}}, {"Size": {"Tokens": 3000}},
        ]}}},
        {"Put": {"after": null, "block": {"id": "manner", "kind": "text", "zone": "", "fields": [
            {"Text": "Answer in one short line."}, {"Placement": "Prefix"},
        ]}}},
    ])
}

#[test]
fn an_agent_edits_its_view_by_id_and_every_request_says_why_it_was_so() {
    let mut desk = Desk::open();
    let world = desk.world;
    desk.vault.serve(&mut desk.host, |door| {
        let elsewhere = json!(CreateArgs::line("orchard-elsewhere"));
        door.owner_call_done("tasks.create", Some(world), elsewhere);
    });
    let tasks: Vec<Value> = (1..=TASKS).map(|number| desk.open_task(number)).collect();
    let Axis::One(project) = desk.project.project else {
        unreachable!("the desk is in a Project")
    };

    // The agent asks for the Project's tasks. Who sends its requests may not read them yet, so nothing of a board is
    // sent, and the agent is told which block had nothing and why. Nobody set a ceiling.
    assert!(desk.edits(json!([open_tasks()])) >= 1);
    let first = desk.turn("first");
    assert_eq!(listed(&first.sent.all_text()), Vec::<String>::new());
    let was = desk.why(&first);
    assert_eq!(
        (&was["view"], &was["reader"]),
        (&json!("board.turn"), &json!(desk.agent.person))
    );
    let room = &was["room"];
    assert_eq!(
        (&room["ceiling"], &room["window"]),
        (&Value::Null, &Value::Null)
    );
    let open = block(&was, "open");
    assert!(open["state"]["Omitted"]["Refused"].is_string(), "{open}");
    assert_eq!(open["sized_by"], "WindowUnknown");
    let section = &block(&was, "section")["state"];
    assert_eq!(section, &json!({"Omitted": "NoFiller"}));

    // Let to read them, its next request has the Project's tasks, the newest first, and none of the world around it.
    desk.let_the_loop_read();
    let second = desk.turn("second");
    let shown = listed(&second.sent.all_text());
    let newest: Vec<String> = (1..=TASKS).rev().map(line).collect();
    // Two of the twenty are the tasks of the runs themselves, made last.
    assert_eq!(shown, newest[..18]);
    let why = desk.why(&second);
    let window = json!({"tokens": 100_000, "offer": SCRIPTED_OFFER});
    assert_eq!(why["room"]["window"], window);
    let open = block(&why, "open");
    let size = json!({"asked": {"Window": {"num": 1, "den": 100}}, "tokens": 1000});
    assert_eq!(open["planned"]["size"], size, "a hundredth of 100,000");
    assert_eq!(
        (&open["state"], &open["lines"]),
        (&json!("Included"), &json!(20))
    );
    assert_eq!(open["sized_by"], json!({"Own": {"rounded_down": false}}));
    for field in ["read", "rows", "sort", "size"] {
        let from = &open["planned"]["reasons"][field]["from"]["Said"];
        assert_eq!(from["layer"], "Agent", "who said {field}: {open}");
        assert!(
            from["cut"].is_object(),
            "and in which version of the view: {open}"
        );
    }

    // The Owner's ceiling for this Project alone cuts the block and says so.
    let ceiling =
        json!({"key": keys::CONTEXT_CEILING, "place": {"Project": project}, "value": {"Int": 300}});
    desk.owner("setting.set", ceiling);
    let third = desk.turn("third");
    let fewer = listed(&third.sent.all_text());
    assert!(!fewer.is_empty() && fewer.len() < 17, "{fewer:?}");
    assert_eq!(fewer, newest[..fewer.len()], "the newest stay");
    let cut = desk.why(&third);
    let open = block(&cut, "open");
    // The runs' own tasks, three by now, stand before them.
    let not_shown = 20 - 3 - fewer.len();
    assert_eq!(open["state"], json!({"Cut": {"lines": not_shown}}));
    let bound = &open["planned"]["reasons"]["size"]["bound"];
    assert_eq!(
        (&bound["key"], &bound["before"], &bound["after"]),
        (&json!(keys::CONTEXT_CEILING), &json!(1000), &json!(300))
    );
    let held = &cut["room"]["ceiling"];
    assert_eq!((&held["most"], &held["after"]), (&json!(300), &json!(300)));
    assert_eq!(held["by"][0]["place"], json!({"Project": project}));
    assert_eq!(
        held["by"][0]["acts"].as_array().map(Vec::len),
        Some(1),
        "the Owner's signed act: {held}"
    );
    let tokens = cut["render"]["tokens"].as_u64();
    assert!(tokens <= Some(300), "{}", cut["render"]);

    // With the ceiling taken back, a program stands in the block's place. The same run's next step is shown the view its
    // turn was opened with.
    let unset = json!({"key": keys::CONTEXT_CEILING, "place": {"Project": project}});
    desk.owner("setting.clear", unset);
    desk.edits(program());
    let same = desk.next_step(&third).all_text();
    assert_eq!(listed(&same), newest[..17]);
    assert!(!same.contains("of the program"));

    // The next turn's request has the program's lines, in the room the agent asked for them.
    let fourth = desk.turn("fourth");
    let text = fourth.sent.all_text();
    assert!(text.contains("furrow 0 of the program") && text.contains("furrow 399 of the program"));
    assert_eq!(listed(&text), Vec::<String>::new());
    let why_program = desk.why(&fourth);
    let open = block(&why_program, "open");
    assert_eq!(open["state"], "Included");
    assert!(
        open["tokens"].as_u64() > Some(1200),
        "more than a whole board had: {open}"
    );

    // What stays as it is from turn to turn stands before the talk, and what changes after it.
    let messages = &fourth.sent.messages;
    let at = |words: &str| {
        let mut texts = messages.iter().map(|message| message.text_joined());
        texts.position(|text| text.contains(words))
    };
    let system = messages
        .iter()
        .take_while(|message| message.role == Role::System);
    let prefix = at("Answer in one short line.");
    assert_eq!(prefix, Some(system.count()));
    let (talk, tail) = (at(SAID), at("furrow 399 of the program"));
    assert!(prefix < talk && talk < tail, "{prefix:?} {talk:?} {tail:?}");
    let begins = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    let place = json!(desk.project).to_string();
    let agent = desk.agent.clone();
    let told = desk.vault.serve(&mut desk.host, |door| {
        let words = ["mcp", "--reply-budget", "0", "--place", &place];
        door.cli_as_agent(&agent, &words, format!("{begins}\n").as_bytes())
    });
    let told = told
        .json
        .unwrap_or_else(|| panic!("no answer: {}", told.stderr));
    let told = told["result"]["instructions"]
        .as_str()
        .expect("instructions");
    let (prefix, tail) = (
        told.find("Answer in one short line."),
        told.find("furrow 0 of the program"),
    );
    assert!(prefix.is_some() && prefix < tail, "{told}");

    // The record of an earlier request is what it was, whatever was set and edited since.
    assert_eq!(desk.why(&third), cut);
    assert_eq!(desk.why(&second), why);

    // It is shown to who may read all it was made from: with one of those rows gone, to nobody.
    let gone = &tasks[TASKS - 1];
    let made_from = block(&why, "open")["sources"].as_array().expect("rows");
    assert!(made_from.contains(gone));
    desk.owner("memory.erase", gone.clone());
    // An erase is done by the ticks that follow it.
    let mut asked = (0..100).map(|_| desk.asks_why(&second, 0));
    let refused = asked
        .find(CliReply::is_refused)
        .expect("the record goes with its source");
    drop(asked);
    let told = format!("{}{}", refused.stdout, refused.stderr);
    assert!(!told.contains("orchard-"), "{told}");
    desk.host.close();
}

// ---------------------------------------------------------------------------------------------
// What a run recalls
// ---------------------------------------------------------------------------------------------

/// What each ask of recall was answered.
type Answered = Arc<Mutex<Vec<Reply>>>;

/// Recall's own body, where an ask that names no plan runs by `plan`: a stand-in for the Setting that names one. With
/// `None` it runs as it was asked. It keeps what each ask was answered.
struct ByAPlan {
    body: Arc<dyn CompiledBody + Send + Sync>,
    plan: Option<PlanAsked>,
    answered: Answered,
}

impl CompiledBody for ByAPlan {
    fn pin(&self) -> Pin {
        self.body.pin()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *verb != pack_recall_ranking::verbs::ASK {
            return self.body.call(verb, cx, view, input, core);
        }
        let mut frame: ActInput = decode(input);
        let mut asked: AskArgs = decode(&frame.args);
        asked.plan = asked.plan.or_else(|| self.plan.clone());
        frame.args = postcard::to_allocvec(&asked).expect("plain data");
        let answer = self.body.call(verb, cx, view, &frame.encode(), core)?;
        let mut answered = self.answered.lock().expect("one ask at a time");
        answered.push(decode(&answer.output));
        Ok(answer)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.body.hook(hook, cx, view, point)
    }
}

/// A plan whose program serves of the rows the words find those that tell of a gate.
fn gates() -> Value {
    let gates = "const { rows } = JSON.parse(input);
        const gates = rows.filter((row) => row.text.includes('gate'));
        const order = { Order: { rows: gates.map((row) => ({ row: row.n, score: 1 })) } };
        finish(JSON.stringify({ operations: [order], next: 'Return' }));";
    json!({"name": "gates", "rounds": [{
        "gather": [{"read": "recall.arm.words"}], "process": {"Program": {"code": gates}},
    }]})
}

/// An agent at work where two notes stand, one of a gate and one of a door, and what recall is asked there
/// ([`ByAPlan`]).
fn recalling(plan: Option<PlanAsked>) -> (Desk, Answered) {
    let answered = Answered::default();
    let kept = answered.clone();
    let mut desk = Desk::open_with(|opening| {
        let pin = pack_recall_ranking::declaration().pin();
        let mut bodies = opening.bodies.iter_mut();
        let recall = bodies.find(|body| body.pin() == pin);
        let recall = recall.expect("recall is linked");
        let body = recall.clone();
        *recall = Arc::new(ByAPlan {
            body,
            plan,
            answered: kept,
        });
    });
    for (origin, text) in [
        ("note 1", "What stands open here: the orchard gate."),
        ("note 2", "What stands open here: the barn door."),
    ] {
        let new = PutRecordInput {
            kind: Name::new("memory.record"),
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: origin.as_bytes().to_vec(),
            occurred: None,
        };
        desk.owner(PUT_RECORD.as_str(), json!(new));
    }
    (desk, answered)
}

/// In a vault as it is made, where nobody gave a pack a power by hand, what the window of a run recalls is gathered by a
/// plan with its program: the agent, the pack that runs it and the loop between them all hold Code Mode's read.
#[test]
fn what_a_run_recalls_is_gathered_by_a_plan_with_its_program_in_a_vault_as_it_is_made() {
    let plan = serde_json::from_value(json!({"Written": gates()}));
    let (mut desk, answered) = recalling(Some(plan.expect("a plan reads")));
    let sent = desk.turn("first").sent.all_text();
    assert!(sent.contains("the orchard gate"), "{sent}");
    assert!(!sent.contains("the barn door"), "{sent}");
    let answered = answered.lock().expect("no ask runs");
    let reply = answered.last().expect("the loop asked recall");
    let ran = reply.plan.as_ref().expect("the reply names its plan");
    assert_eq!((&*ran.name, &ran.not_run), ("gates", &vec![]), "{reply:?}");
    desk.host.close();
}

/// The same with no stand-in: the Owner saves the plan and names it for the effort at the Project, and gives nobody a
/// power. The loop's ask names no plan, and its reply says which version of the saved one made it, every step run.
#[test]
fn what_a_run_recalls_is_gathered_by_the_plan_saved_and_named_where_it_works() {
    let (mut desk, answered) = recalling(None);
    let plan = serde_json::from_value(gates()).expect("a plan reads");
    let save = json!(PlanSaveArgs { id: None, plan });
    let saved = desk.owner("recall.plan.save", save);
    let saved: PlanSaved = serde_json::from_value(saved).expect("a saved plan");
    let saved = saved.saved;
    let Axis::One(project) = desk.project.project else {
        unreachable!("a Project's place names it")
    };
    let key = pack_recall_ranking::keys::EFFORT_PLANS;
    let medium = map(&[("medium", Said::Text(saved.plan.to_hex()))]);
    let named = json!({"key": key, "place": {"Project": project}, "value": medium});
    desk.owner("setting.set", named);

    let sent = desk.turn("first").sent.all_text();
    assert!(sent.contains("the orchard gate"), "{sent}");
    assert!(!sent.contains("the barn door"), "{sent}");
    let answered = answered.lock().expect("no ask runs");
    let reply = answered.last().expect("the loop asked recall");
    let ran = reply.plan.as_ref().expect("the reply names its plan");
    assert_eq!((&*ran.name, &ran.not_run), ("gates", &vec![]), "{reply:?}");
    let version = PlanVersion {
        plan: saved.plan,
        version: saved.number,
        row: saved.row,
    };
    assert_eq!(ran.version, Some(version));
    let said = (reply.mark, reply.plan_version);
    assert_eq!(said, (Mark::Full, Some(saved.version)), "{reply:?}");
    desk.host.close();
}

// ---------------------------------------------------------------------------------------------
// The shape that was Settings
// ---------------------------------------------------------------------------------------------

/// The board's declaration as it stood before its shape was a definition: each of the twelve is a Setting, and it has
/// neither a view nor a ceiling.
fn before_the_move() -> Declaration {
    let mut d = pack_context_board::declaration();
    d.version = Version::new(0, 0, 1);
    let mut settings = std::mem::take(&mut d.retired_keys);
    settings.iter_mut().for_each(|key| key.retired = false);
    d.keys.retain(|key| key.name != keys::CONTEXT_CEILING);
    d.keys.append(&mut settings);
    d.kinds
        .retain(|kind| ![kinds::TURN_VIEW, kinds::START_VIEW].contains(&kind.name));
    d.definitions.clear();
    d.files.retain(|file| !file.path.starts_with("presets/"));
    d.runs_caller_program.clear();
    d
}

/// The body of that build. This test asks it for nothing: what it drew is said in the test.
struct Before(Pin);

impl CompiledBody for Before {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        verb: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        unreachable!("{verb} is not asked before the move")
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn number(value: i64) -> Said {
    Said::Int(value)
}

fn map(entries: &[(&str, Said)]) -> Said {
    let entries = entries
        .iter()
        .map(|(name, value)| (name.to_string(), value.clone()));
    Said::Map(entries.collect())
}

/// The board as it was drawn for the Owner, who asks nothing of a view.
fn drawn(vault: &mut Vault, step: &str, place: Place) -> Frame {
    let asked = BuildArgs {
        run: test_id("the run"),
        step: test_id(step),
        turn: None,
        part: Part::State,
        message: None,
        budget_tokens: None,
        base: None,
        filler: Some(pack_tasks::PACK),
    };
    let frame: FrameAnswer = vault.owner(verbs::FRAME_PEEK, &BuildCall::from(asked), place);
    assert_eq!(
        frame.view, None,
        "a caller that asks nothing of a view is answered as ever"
    );
    frame.plain
}

/// The tasks a frame shows line by line, each in its text too, how many there are in all, and the room of the whole.
fn tasks_of(frame: &Frame) -> (Vec<String>, u64, u32) {
    let mut sections = frame
        .sections
        .iter()
        .filter(|section| section.key == "tasks");
    let tasks = sections.next().expect("the tasks pack's section");
    let lines = tasks.lines.iter().flat_map(|line| listed(&line.text));
    let lines: Vec<String> = lines.collect();
    assert_eq!(listed(&frame.state_text), lines);
    (lines, tasks.total, frame.budget_tokens)
}

#[test]
fn a_configured_board_draws_what_it_drew_before_its_shape_was_a_definition() {
    let (old, now, tasks) = (
        before_the_move(),
        pack_context_board::declaration(),
        pack_tasks::declaration(),
    );
    let of = |board: &Declaration| {
        let build = Build::default().with_pack(tasks.clone(), pack_tasks::body());
        if board.version == old.version {
            build.with_pack(old.clone(), Before(old.pin()))
        } else {
            build.with_pack(now.clone(), pack_context_board::body())
        }
    };
    let mut vault = Vault::open(of(&old));
    vault.install(&tasks);
    vault.install(&old);
    let place = vault.start_project("orchard", test_id("the house"));
    let Axis::One(project) = place.project else {
        unreachable!("a Project's place names it")
    };
    let made: Vec<Created> = (1..=5)
        .map(|number| {
            let task = CreateArgs::line(&line(number));
            vault.owner(pack_tasks::verbs::CREATE, &task, place)
        })
        .collect();
    let newest = RowKey::by_id(TABLE_ENTITY, made[4].task);

    // The Owner shaped the board by its Settings, at the vault and for the Project, with a zero and a false among them.
    let at = SettingPlace::Project(project);
    let shut = map(&[("folded", Said::Bool(false))]);
    let set = [
        (keys::BUDGET_TOTAL, SettingPlace::Vault, number(1500)),
        (keys::ROWS_SECTION, at, map(&[("tasks", number(3))])),
        (keys::FOLD_ATTENTION_ROWS, SettingPlace::Vault, number(0)),
        (
            keys::LAYOUT_OVERRIDE,
            SettingPlace::Vault,
            map(&[("tasks", shut)]),
        ),
        (keys::START_COUNT, at, number(0)),
    ];
    // A value of a Project is set from there, one of the vault from the whole of it.
    let made_at = |at: &SettingPlace| match at {
        SettingPlace::Project(_) => place,
        _ => core_gate::open::vault_place(),
    };
    for (key, at, value) in &set {
        let said = setting::SlotValue {
            key: key.clone(),
            place: *at,
            value: value.clone(),
        };
        let answer = vault.owner_answer(setting::SET, &said, made_at(at));
        vault.done_or_confirmed(answer, &setting::SET);
    }
    let names: Vec<Name> = now
        .retired_keys
        .iter()
        .map(|key| key.name.clone())
        .collect();
    assert_eq!(names.len(), 12);
    let read = |vault: &mut Vault| -> BTreeMap<Name, ValueInForce> {
        let one = |key: &Name| (key.clone(), vault.owner(setting::READ, key, place));
        names.iter().map(one).collect()
    };
    let before = read(&mut vault);
    for (key, _, value) in &set {
        assert_eq!(&before[key].value, value);
    }

    // The next build finds the same values, now edits of its presets, and moves them once.
    vault.build = of(&now);
    vault.reopen();
    assert_eq!(read(&mut vault), before);
    vault.accept_upgrade(&now);
    let edits = |vault: &mut Vault| {
        let rows = vault.rows_and_reopen();
        let of = |table: &str| {
            rows.iter()
                .filter(|(key, _)| key.table.as_str() == table)
                .count()
        };
        of("setting.shape")
    };
    assert_eq!(
        (edits(&mut vault), edits(&mut vault)),
        (set.len(), set.len())
    );
    assert_eq!(read(&mut vault), before);

    // The board as that build drew it: three of the five, in the room that was set.
    let customized = drawn(&mut vault, "customized", place);
    let (lines, total, room) = tasks_of(&customized);
    assert_eq!((lines.len(), total, room), (3, 5, 1500), "{customized:?}");

    // Folded by its old name too, beside a pin: a count alone, as an attention of zero rows has it.
    let pin = PinArgs {
        row: newest,
        reason: "it is next".into(),
    };
    let _: Pinned = vault.owner(verbs::PIN_PUT, &pin, place);
    let fold = map(&[("tasks", map(&[("folded", Said::Bool(true))]))]);
    vault.put_setting(keys::LAYOUT_OVERRIDE, fold);
    let folded = drawn(&mut vault, "folded", place).state_text;
    let one_line = "TASKS 5 · 5 open · open: board.layout.set(";
    assert!(
        folded.lines().any(|line| line.starts_with(one_line)),
        "{folded}"
    );

    // The start: what it asks and what it may carry are fields of the other preset, a zero among them.
    let start = ViewAsked {
        select: Select::Start,
        ..ViewAsked::default()
    };
    let plain = BuildArgs {
        run: test_id("the run"),
        step: test_id("start"),
        turn: None,
        part: Part::State,
        message: None,
        budget_tokens: None,
        base: None,
        filler: None,
    };
    let asked = BuildCall {
        plain,
        view: Some(start),
    };
    let start: FrameAnswer = vault.owner(verbs::FRAME_PEEK, &asked, place);
    let start = start
        .view
        .and_then(|view| view.start)
        .expect("the start's plan");
    let slots: Vec<(&str, Option<&str>)> = start
        .slots
        .iter()
        .map(|slot| (slot.block.0.as_str(), slot.read.as_ref().map(Name::as_str)))
        .collect();
    let asks = [
        ("asks", Some("checkin.open_asks")),
        ("conduct", Some("notes.list")),
        ("charter", Some("notes.list")),
    ];
    assert_eq!(slots, asks);
    let shipped = |key: &Name| before[key].value.clone();
    assert_eq!(
        (start.count, Said::Int(start.bytes)),
        (0, shipped(&keys::START_BYTES))
    );
    assert_eq!(
        (start.fit, start.ranking),
        (shipped(&keys::START_FIT), shipped(&keys::START_RANKING))
    );
    assert_eq!(
        Said::Int(start.labels_min),
        shipped(&keys::START_LABELS_MIN)
    );

    // Taken back by the old names, what is left is the preset, and no row says it again.
    for (key, at, _) in &set {
        let slot = Slot {
            key: key.clone(),
            place: *at,
        };
        let cleared = vault.owner_answer(setting::CLEAR, &slot, made_at(at));
        vault.done_or_confirmed(cleared, &setting::CLEAR);
    }
    assert_eq!(edits(&mut vault), 0);
    let default = drawn(&mut vault, "default", place);
    let (lines, total, room) = tasks_of(&default);
    assert_eq!((lines.len(), total, room), (5, 5, 1200), "{default:?}");

    // Where the board was never installed the same build keeps nothing of it.
    let mut without = Vault::open(of(&now));
    assert_eq!(edits(&mut without), 0);
}

// ---------------------------------------------------------------------------------------------
// The tasks a block shows
// ---------------------------------------------------------------------------------------------

/// The Owner's six tasks at one house, and the board he looks at there.
struct Orchard {
    vault: Vault,
    house: Place,
    /// In the order they were made. The line of each says its number in it ([`line`]), from 1 on.
    tasks: Vec<Id>,
}

/// The lines of the tasks of these numbers.
fn named<const N: usize>(numbers: [usize; N]) -> Vec<String> {
    numbers.map(line).to_vec()
}

impl Orchard {
    /// `due`: in how many hours each task is, where it is due at all.
    fn with(due: [Option<u64>; 6]) -> Orchard {
        let packs = [pack_tasks::declaration(), pack_context_board::declaration()];
        let [tasks, board] = packs.clone();
        let build = Build::default()
            .with_pack(tasks, pack_tasks::body())
            .with_pack(board, pack_context_board::body());
        let mut vault = Vault::open(build);
        for pack in &packs {
            vault.install(pack);
        }
        let house = Place::whole_world(test_id("the house"));
        let made = due.into_iter().zip(1..).map(|(due, number)| {
            let args = CreateArgs {
                due: due.map(|hours| Moment(vault.now() + hours * 3_600_000)),
                open_to_take: Some(true),
                ..CreateArgs::line(&line(number))
            };
            let made: Created = vault.owner(pack_tasks::verbs::CREATE, &args, house);
            made.task
        });
        let tasks = made.collect();
        Orchard {
            vault,
            house,
            tasks,
        }
    }

    /// A move of the Owner's on one of the tasks.
    fn moves(&mut self, verb: Name, args: &impl Serialize) {
        let _: Moved = self.vault.owner(verb, args, self.house);
    }

    /// One look at the board with a block of tasks laid over it, of which `fields` are said: its text, and what is
    /// recorded of the block.
    fn look(&mut self, fields: Value) -> (String, BlockSeen) {
        let fields = serde_json::from_value::<Vec<FieldValue>>(fields);
        let mut fields = fields.expect("fields of a block");
        fields.push(FieldValue::Read(pack_tasks::verbs::LIST));
        let block = BlockId::from("open");
        let placed = Placed {
            block: block.clone(),
            new: true,
            kind: Some(BlockKind::Query),
            zone: BlockId::WHOLE,
            after: Vec::new(),
        };
        let call = Sparse {
            placed: vec![placed],
            said: BTreeMap::from([(block.clone(), fields.into())]),
            ..Sparse::default()
        };
        let plain = BuildArgs {
            run: test_id("the run"),
            step: test_id("a look"),
            turn: None,
            part: Part::State,
            message: None,
            budget_tokens: None,
            base: None,
            filler: None,
        };
        let view = ViewAsked {
            explain: true,
            call,
            ..ViewAsked::default()
        };
        let asked = BuildCall {
            plain,
            view: Some(view),
        };
        let seen: FrameAnswer = self.vault.owner(verbs::FRAME_PEEK, &asked, self.house);
        let why = seen.view.and_then(|view| view.derivation);
        let mut blocks = why.expect("asked why").blocks.into_iter();
        let block = blocks.find(|seen| seen.planned.path == [block.clone()]);
        (seen.plain.state_text, block.expect("the block"))
    }

    /// The tasks such a block shows, in its order, and how many it says it holds.
    fn shown(&mut self, fields: Value) -> (Vec<String>, u64) {
        let (text, block) = self.look(fields);
        (listed(&text), block.total)
    }
}

#[test]
fn a_block_of_the_tasks_that_ended_shows_none_that_is_live() {
    let mut orchard = Orchard::with([None; 6]);
    let tasks = orchard.tasks.clone();
    let done = FinishArgs {
        task: tasks[1],
        attempt: None,
        result: "picked".into(),
        behind: None,
        judged: None,
    };
    orchard.moves(pack_tasks::verbs::TAKE, &TaskRef { task: done.task });
    orchard.moves(pack_tasks::verbs::FINISH, &done);
    let failed = NoteArgs::new(tasks[3], "the frost took it");
    orchard.moves(pack_tasks::verbs::FAIL, &failed);
    let cancelled = NoteArgs::new(tasks[4], "not needed");
    orchard.moves(pack_tasks::verbs::CANCEL, &cancelled);

    let mut live = |is: &str| {
        orchard.shown(json!([
            {"Filter": [{"cell": "live", "is": [is]}]},
            {"Sort": [{"cell": "line", "descending": false}]},
        ]))
    };
    assert_eq!(live("false"), (named([2, 4, 5]), 3));
    assert_eq!(live("true"), (named([1, 3, 6]), 3));
}

#[test]
fn a_block_of_tasks_stands_in_the_order_they_were_made_alone_and_after_another_cell() {
    let mut orchard = Orchard::with([None; 6]);
    let tasks = orchard.tasks.clone();
    for number in [2, 4, 5] {
        let cancelled = NoteArgs::new(tasks[number - 1], "not needed");
        orchard.moves(pack_tasks::verbs::CANCEL, &cancelled);
    }
    // The first made was changed last, and was still made first.
    let changed = ReviseArgs {
        priority: Some(1),
        ..ReviseArgs::of(tasks[0])
    };
    let house = orchard.house;
    let _: Revised = orchard
        .vault
        .owner(pack_tasks::verbs::REVISE, &changed, house);

    let mut by = |keys: Value| orchard.shown(json!([{"Sort": keys}])).0;
    let made = |descending: bool| json!({"cell": "made", "descending": descending});
    let state = |descending: bool| json!({"cell": "state", "descending": descending});
    assert_eq!(by(json!([made(false)])), named([1, 2, 3, 4, 5, 6]));
    assert_eq!(by(json!([made(true)])), named([6, 5, 4, 3, 2, 1]));
    // Cancelled comes before open.
    let after_state = by(json!([state(false), made(false)]));
    assert_eq!(after_state, named([2, 4, 5, 1, 3, 6]));
    let after_state = by(json!([state(true), made(true)]));
    assert_eq!(after_state, named([6, 3, 1, 5, 4, 2]));
}

#[test]
fn a_block_of_a_few_tasks_picks_them_from_all_there_are_and_counts_them_all() {
    let mut orchard = Orchard::with([Some(5), None, Some(2), Some(4), Some(1), Some(3)]);
    let due = |descending: bool, rows: u64| {
        let sort = json!([{"cell": "due", "descending": descending}]);
        json!([{"Sort": sort}, {"Rows": rows}])
    };
    // The two due first of them all. One that is never due stands last either way.
    assert_eq!(orchard.shown(due(false, 2)), (named([5, 3]), 6));
    assert_eq!(orchard.shown(due(true, 6)), (named([1, 4, 6, 3, 5, 2]), 6));
    // It is made from those it shows, not from each that was looked at.
    let row = |number: usize| RowKey::by_id(TABLE_ENTITY, orchard.tasks[number - 1]);
    let mut sources = [5, 3].map(row);
    sources.sort();
    assert_eq!(orchard.look(due(false, 2)).1.sources, sources);

    // The Owner takes the first and the last two, as the list itself has them (by id), and the last two are blocked.
    let mut by_id = orchard.tasks.clone();
    by_id.sort();
    let [first, .., one, two] = by_id[..] else {
        unreachable!("there are six")
    };
    for task in [first, one, two] {
        orchard.moves(pack_tasks::verbs::TAKE, &TaskRef { task });
    }
    let blocked = json!([{"cell": "state", "is": ["blocked"]}]);
    let when = json!({"Query": {
        "read": "tasks.list", "args": [], "filter": blocked, "rows": 1, "sort": [],
    }});
    let when = json!([{"When": when}, {"Rows": 1}]);
    assert_eq!(orchard.shown(when.clone()), (Vec::new(), 0));
    for task in [one, two] {
        let on = vec![first];
        orchard.moves(pack_tasks::verbs::WAIT, &WaitArgs { task, on });
    }
    let line_of = |task: Id| {
        let number = orchard.tasks.iter().position(|made| *made == task);
        vec![line(1 + number.expect("one of the six"))]
    };
    let (line_of_first, line_of_one) = (line_of(first), line_of(one));
    assert_eq!(orchard.shown(when), (line_of_first, 6));
    let block = json!([{"Filter": blocked}, {"Rows": 1}]);
    assert_eq!(orchard.shown(block), (line_of_one.clone(), 2));
    // So it is of the tasks that are with the reader, which an author asks for one at a time.
    let mine = json!([{"Literal": [1]}, "Subject", {"Literal": [0, 0, 0, 1]}]);
    let block = json!([{"Args": mine}, {"Filter": blocked}]);
    assert_eq!(orchard.shown(block), (line_of_one, 2));
    // Folded to one line, it counts them all there.
    let folded = json!([{"Filter": blocked}, {"Rows": 1}, {"Folded": true}]);
    let (text, _) = orchard.look(folded);
    assert!(text.contains("OPEN 2 · open:"), "{text}");
}

// ---------------------------------------------------------------------------------------------
// The forms at the door
// ---------------------------------------------------------------------------------------------

/// The installed declarations of the board and the loop are sound, each form they name is walked, and what a caller
/// said before views is the same bytes.
#[test]
fn the_declared_forms_are_walked_and_an_old_call_keeps_its_bytes() {
    let linked = linked::linked();
    let packs = [pack_context_board::PACK, pack_agent_loop::PACK];
    let core = core_gate::tables::core_decl().expect("the core's declaration");
    let forms = Forms::of(&core, &linked.compiled, &linked.forms);
    let mine: Vec<&Declaration> = linked
        .compiled
        .iter()
        .filter(|pack| packs.contains(&pack.name))
        .collect();
    assert_eq!(mine.len(), 2);
    for pack in mine {
        assert_eq!(core_pack::validate(pack), Ok(()));
        for verb in &pack.verbs {
            for form in [&verb.input, &verb.output] {
                assert!(forms.schema(form).is_some(), "{form} of {}", verb.name);
            }
        }
    }
    let read = |verb: &Name, args: Value| {
        let read = forms
            .args(verb, &args.to_string(), None)
            .expect("the door reads it");
        read.unwrap_or_else(|why| panic!("{verb}: {why}"))
    };
    let plain = LayoutEdits { edits: Vec::new() };
    let plain = postcard::to_allocvec(&plain).expect("plain data");
    assert_eq!(read(&verbs::LAYOUT_SET, json!({"edits": []})), plain);
    let of_a_view = read(
        &verbs::LAYOUT_SET,
        json!({"edits": [], "view": {"edits": [open_tasks()]}}),
    );
    assert!(of_a_view.len() > plain.len() && of_a_view.starts_with(&plain));
}
