//! Editable board blocks and the per-request explanations in board-edits-the-view-and-explains-it.
//! The real CLI and packs use a scripted model that records requests.

use crate::kept::words;
use crate::seat_window_support;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_a::setting;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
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
use host_node::{Host, Opening};
use pack_agent_dispatch::forms::{Advanced, Cause, SeatEnd};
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
use proofs_host::{
    Build, Vault, decode,
    openings::overlaid,
    program::{read, text, wait_for},
    shows,
};
use seat_window_support::{
    AgentSeat, CapturedSlotRequest, CliReply, SCRIPTED_OFFER, SEAT_PACKS, SeatWindowVault, test_id,
    text_joined, verified_forms,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const TASKS: usize = 25;
const SAID: &str = "Say what stands open here.";
const MANNER: &str = "Answer in one short line.";

struct Desk {
    vault: SeatWindowVault,
    host: Host,
    agent: AgentSeat,
    world: Place,
    project: Place,
}

struct Turn {
    run: Id,
    cause: Cause,
    parked_ms: u64,
    sent: CapturedSlotRequest,
}

impl Desk {
    fn open(prepare: impl FnOnce(&mut Opening)) -> Self {
        let vault = SeatWindowVault::new("world-context-definition", 500_000);
        let mut opening = vault.build_opening();
        prepare(&mut opening);
        proofs_host::seats::runs_programs(&mut opening);
        let mut host = proofs_host::open(opening);
        let owner = vault.owner_person;
        let (agent, world, project) = vault.serve(&mut host, |door| {
            let root = door.owner_rpc("project_frame", json!({}))["result"].take();
            let world = Place::whole_world(read(&root["place"]["world"]));
            door.install(SEAT_PACKS.into_iter().chain(["codemode"]));
            door.configure_scripted_model(world);
            let powers = [
                pack_agent_dispatch::verbs::WAKE,
                pack_agent_dispatch::verbs::ADVANCE,
            ];
            let agent = door.enrol_agent("reader", world, &powers);
            let proposal = json!({"shown_to": owner, "card": {
                "name": "orchard", "goal": null, "lead": null,
                "board": [owner], "members": [agent.person],
                "parents": [root["project"]], "world": root["place"]["world"],
                "slice": {"places": null, "powers": null}
            }});
            let card = door.owner_call_done("project.propose", None, proposal)["output"].take();
            let frame = door.owner_rpc("project_frame", json!({"card":card}))["result"].take();
            door.done(json!({
                "verb": "project.start", "args_raw": frame["args_raw"], "call": "start the orchard"
            }));
            (agent, world, read(&frame["place"]))
        });
        Self {
            vault,
            host,
            agent,
            world,
            project,
        }
    }

    fn owner(&mut self, verb: &str, args: Value) -> Value {
        self.vault.machine.later(10);
        self.vault.serve(&mut self.host, |door| {
            door.owner_call_done(verb, Some(self.project), args)["output"].take()
        })
    }

    fn agent(&mut self, verb: &Name, args: Value) -> CliReply {
        self.vault.machine.later(10);
        self.vault.serve(&mut self.host, |door| {
            let place = json!(self.project).to_string();
            let cmd = ["call", verb.as_str(), "--place", &place, "--args-stdin"];
            door.cli_as_agent(&self.agent, &cmd, args.to_string().as_bytes())
        })
    }

    fn edit(&mut self, edits: Value) -> u64 {
        let reply = self.agent(
            &verbs::LAYOUT_SET,
            json!({"edits":[],"view":{"edits":edits}}),
        );
        assert!(reply.is_done(), "{reply:?}");
        read(&reply.json.unwrap()["output"]["staged"])
    }

    fn request(
        &mut self,
        cause: &Cause,
        first: u64,
        delay: u64,
    ) -> (Advanced, CapturedSlotRequest) {
        let before = self.vault.slot.call_count();
        self.vault.slot.push_text_reply("```");
        self.vault.machine.later(delay);
        let advance = |door: &seat_window_support::DoorSession<'_>, expected| {
            let call = format!("{}-{expected}", hex::encode(&cause.row.key));
            door.advance_task(&self.agent, self.project, cause, expected, &call)
        };
        let end = self.vault.serve(&mut self.host, |door| {
            advance(door, first);
            advance(door, first + 1)
        });
        let sent = self.vault.slot.captured_since(before);
        let [request]: [_; 1] = sent.try_into().expect("exactly one request per turn");
        (end, request)
    }

    fn turn(&mut self, line: &str) -> Turn {
        let (agent, place) = (&self.agent, self.project);
        self.vault.machine.later(10);
        let (task, attempt) = self.vault.serve(&mut self.host, |door| {
            let task = door.create_and_assign_task(place, line, SAID, agent.person);
            let taken = door.agent_take_task(agent, place, task);
            (task, taken.attempt.unwrap())
        });
        let cause = self
            .vault
            .wake_task(&mut self.host, agent, place, task, attempt);
        let (end, sent) = self.request(&cause, 0, 10);
        let SeatEnd::Parked { after_ms, .. } = end.seat.end else {
            panic!("expected a parked turn, got {:?}", end.seat);
        };
        Turn {
            run: end.run,
            cause,
            parked_ms: after_ms,
            sent,
        }
    }

    fn explanation(&mut self, turn: &Turn) -> CliReply {
        self.agent(
            &verbs::FRAME_READ,
            json!({"run":turn.run,"frame":turn.run,"explain":{"Step":0}}),
        )
    }

    fn why(&mut self, turn: &Turn) -> Value {
        let reply = self.explanation(turn);
        assert!(reply.is_done(), "{reply:?}");
        reply.json.unwrap()["output"]["view"]["derivation"].take()
    }
}

fn line(number: usize) -> String {
    format!("orchard-{number:02}")
}

fn listed(text: &str) -> Vec<String> {
    text.split("line=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|line| line.starts_with("orchard-"))
        .map(str::to_owned)
        .collect()
}

fn block<'a>(why: &'a Value, id: &str) -> &'a Value {
    why["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["planned"]["path"] == json!([id]))
        .unwrap_or_else(|| panic!("missing {id} in {why}"))
}

fn open_tasks() -> Value {
    json!({"Put": {"after": "section", "block": {"id": "open", "kind": "query", "zone": "", "fields": [
        {"Read": "tasks.list"},
        {"Filter": [{"cell": "live", "is": ["true"]}]},
        {"Rows": 20},
        {"Sort": [{"cell": "made", "descending": true}]},
        {"Size": {"Window": {"num": 1, "den": 100}}},
    ]}}})
}

fn program() -> Value {
    let furrow = "(_, n) => 'furrow ' + n + ' of the program'";
    let code = format!("finish(Array.from({{length: 400}}, {furrow}).join('\\n'))");
    json!([
        {"Remove": {"block": "open"}},
        {"Put": {"after": "section", "block": {"id": "open", "kind": "program", "zone": "", "fields": [
            {"Program": {"Inline": code}}, {"Size": {"Tokens": 3000}},
        ]}}},
        {"Put": {"after": null, "block": {"id": "manner", "kind": "text", "zone": "", "fields": [
            {"Text": MANNER}, {"Placement": "Prefix"},
        ]}}},
    ])
}

#[test]
fn an_agent_edits_its_view_by_id_and_every_request_says_why_it_was_so() {
    let mut desk = Desk::open(|_| {});
    let Axis::One(project) = desk.project.project else {
        panic!("expected a project")
    };
    let world = desk.world;
    let newest: Vec<_> = (1..=TASKS).rev().map(line).collect();
    let gone = desk.vault.serve(&mut desk.host, |door| {
        let other = json!(CreateArgs::line("orchard-elsewhere"));
        door.owner_call_done("tasks.create", Some(world), other);
        let mut made = Value::Null;
        for title in newest.iter().rev() {
            door.advance_time_ms(10);
            let args = json!(CreateArgs::line(title));
            made = door.owner_call_done("tasks.create", Some(desk.project), args);
        }
        let task: Id = read(&made["output"]["task"]);
        json!(RowKey::by_id(TABLE_ENTITY, task))
    });

    assert!(desk.edit(json!([open_tasks()])) >= 1);
    let first = desk.turn("first");
    assert!(listed(&first.sent.all_text()).is_empty());
    let first = desk.why(&first);
    shows!(first, {"view":"board.turn","reader":desk.agent.person,"room":{"ceiling":null,"window":null}});
    let open = block(&first, "open");
    assert!(open["state"]["Omitted"]["Refused"].is_string());
    assert_eq!(open["sized_by"], "WindowUnknown");
    assert_eq!(
        block(&first, "section")["state"],
        json!({"Omitted":"NoFiller"})
    );

    desk.vault.serve(&mut desk.host, |door| {
        for pack in [pack_agent_dispatch::PACK, pack_agent_loop::PACK] {
            door.owner_call_done(
                "grant.give",
                None,
                json!({
                    "holder":pack_holder(&pack),"role":null,"powers":["tasks.list","model.offers"],
                    "reach":Reach::At(world),"kind":"Ordinary","line_maxima":{},"widens":null
                }),
            );
        }
    });
    let second = desk.turn("second");
    assert_eq!(listed(&second.sent.all_text()), newest[..18]);
    let why = desk.why(&second);
    assert_eq!(
        why["room"]["window"],
        json!({"tokens":100_000,"offer":SCRIPTED_OFFER})
    );
    let open = block(&why, "open");
    let size = json!({"asked":{"Window":{"num":1,"den":100}},"tokens":1000});
    assert_eq!(open["planned"]["size"], size);
    shows!(open, {"state":"Included","lines":20});
    assert_eq!(open["sized_by"], json!({"Own":{"rounded_down":false}}));
    for field in ["read", "rows", "sort", "size"] {
        let from = &open["planned"]["reasons"][field]["from"]["Said"];
        assert_eq!(from["layer"], "Agent", "{field}");
        assert!(from["cut"].is_object(), "{field}");
    }

    let ceiling = json!({"key":keys::CONTEXT_CEILING,"place":{"Project":project}});
    let mut set = ceiling.clone();
    set["value"] = json!({"Int":300});
    desk.owner("setting.set", set);
    let third = desk.turn("third");
    let fewer = listed(&third.sent.all_text());
    assert!(!fewer.is_empty() && fewer.len() < 17, "{fewer:?}");
    assert_eq!(fewer, newest[..fewer.len()]);
    let cut = desk.why(&third);
    let open = block(&cut, "open");
    assert_eq!(open["state"], json!({"Cut":{"lines":17-fewer.len()}}));
    let bound = &open["planned"]["reasons"]["size"]["bound"];
    shows!(bound,{"key":keys::CONTEXT_CEILING,"before":1000,"after":300});
    let held = &cut["room"]["ceiling"];
    shows!(held,{"most":300,"after":300});
    assert_eq!(held["by"][0]["place"], json!({"Project":project}));
    assert_eq!(held["by"][0]["acts"].as_array().unwrap().len(), 1);
    assert!(cut["render"]["tokens"].as_u64().unwrap() <= 300);

    // Edits apply to the next turn. The ceiling applies to each request.
    desk.owner("setting.clear", ceiling);
    desk.edit(program());
    let (_, same) = desk.request(&third.cause, 2, third.parked_ms);
    let same = same.all_text();
    assert_eq!(listed(&same), newest[..17]);
    assert!(!same.contains("of the program"));
    let fourth = desk.turn("fourth");
    let sent = fourth.sent.all_text();
    let start = "furrow 0 of the program";
    let end = "furrow 399 of the program";
    words(&sent, &[start, end], &[]);
    assert!(listed(&sent).is_empty());
    let program = desk.why(&fourth);
    let open = block(&program, "open");
    assert_eq!(open["state"], "Included");
    assert!(open["tokens"].as_u64().unwrap() > 1200);
    let messages = &fourth.sent.messages;
    let at = |word: &str| {
        messages
            .iter()
            .position(|m| text_joined(m).contains(word))
            .unwrap()
    };
    let system = messages
        .iter()
        .take_while(|m| m.role == Role::System)
        .count();
    assert_eq!(at(MANNER), system);
    assert!(at(MANNER) < at(SAID) && at(SAID) < at(end));

    let place = json!(desk.project).to_string();
    let told = desk.vault.serve(&mut desk.host, |door| {
        let cmd = ["mcp", "--reply-budget", "0", "--place", &place];
        let begin = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}});
        door.cli_as_agent(&desk.agent, &cmd, format!("{begin}\n").as_bytes())
    });
    let instructions = told.json.unwrap();
    let told = text(&instructions["result"]["instructions"]);
    assert!(
        told.find(MANNER).unwrap() < told.find(start).unwrap(),
        "{told}"
    );

    assert_eq!(desk.why(&third), cut);
    assert_eq!(desk.why(&second), why);
    let rows = block(&why, "open")["sources"].as_array().unwrap();
    assert!(rows.contains(&gone));
    desk.owner("memory.erase", gone);
    let refused = wait_for("erasure of the explanation source", || {
        let reply = desk.explanation(&second);
        reply.is_refused().then_some(reply)
    });
    assert!(!format!("{}{}", refused.stdout, refused.stderr).contains("orchard-"));
    desk.host.close();
}

// The stand-in supplies a plan only when no caller chose one. The real recall pack
// still executes the plan and reports the version it ran.
fn check_recall(saved: bool) {
    let plan = (!saved).then(|| read::<PlanAsked>(&json!({"Written":gates()})));
    let last = Arc::new(Mutex::new(None::<Reply>));
    let kept = last.clone();
    let mut desk = Desk::open(|opening| {
        let declaration = pack_recall_ranking::declaration();
        let body = overlaid(
            &declaration,
            pack_recall_ranking::body(),
            move |body, verb, cx, view, input, core| {
                if *verb != pack_recall_ranking::verbs::ASK {
                    return None;
                }
                let mut frame: ActInput = decode(input);
                let mut args: AskArgs = decode(&frame.args);
                args.plan = args.plan.or_else(|| plan.clone());
                frame.args = postcard::to_allocvec(&args).unwrap();
                let result = body.call(verb, cx, view, &frame.encode(), core);
                if let Ok(answer) = &result {
                    *kept.lock().unwrap() = Some(decode(&answer.output));
                }
                Some(result)
            },
        );
        let pin = declaration.pin();
        let active = opening
            .bodies
            .iter_mut()
            .find(|body| body.pin() == pin)
            .unwrap();
        *active = Arc::new(body);
    });
    for (origin, subject) in [("note 1", "the orchard gate"), ("note 2", "the barn door")] {
        let record = PutRecordInput {
            kind: Name::new("memory.record"),
            text: format!("What stands open here: {subject}."),
            fields: Default::default(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: origin.as_bytes().to_vec(),
            occurred: None,
        };
        desk.owner(PUT_RECORD.as_str(), json!(record));
    }
    let saved = saved.then(|| {
        let save = PlanSaveArgs {
            id: None,
            plan: read(&gates()),
        };
        let saved = read::<PlanSaved>(&desk.owner("recall.plan.save", json!(save))).saved;
        let Axis::One(project) = desk.project.project else {
            panic!("expected a project")
        };
        let plans = map("medium", Said::Text(saved.plan.to_hex()));
        desk.owner(
            "setting.set",
            json!({
                "key":pack_recall_ranking::keys::EFFORT_PLANS,
                "place":{"Project":project},"value":plans
            }),
        );
        saved
    });
    let sent = desk.turn("first").sent.all_text();
    words(&sent, &["the orchard gate"], &["the barn door"]);
    let reply = last.lock().unwrap().take().expect("the loop asked recall");
    let ran = reply.plan.as_ref().expect("the reply names its plan");
    assert_eq!(&*ran.name, "gates");
    assert!(ran.not_run.is_empty(), "{reply:?}");
    if let Some(saved) = saved {
        let version = PlanVersion {
            plan: saved.plan,
            version: saved.number,
            row: saved.row,
        };
        assert_eq!(ran.version, Some(version));
        assert_eq!(
            (reply.mark, reply.plan_version),
            (Mark::Full, Some(saved.version))
        );
    }
    desk.host.close();
}

#[test]
fn what_a_run_recalls_is_gathered_by_a_plan_with_its_program_in_a_vault_as_it_is_made() {
    check_recall(false);
}

#[test]
fn what_a_run_recalls_is_gathered_by_the_plan_saved_and_named_where_it_works() {
    check_recall(true);
}

fn gates() -> Value {
    let gates = "const { rows } = JSON.parse(input);
        const gates = rows.filter((row) => row.text.includes('gate'));
        const order = { Order: { rows: gates.map((row) => ({ row: row.n, score: 1 })) } };
        finish(JSON.stringify({ operations: [order], next: 'Return' }));";
    json!({"name": "gates", "rounds": [{
        "gather": [{"read": "recall.arm.words"}], "process": {"Program": {"code": gates}},
    }]})
}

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

fn map(key: &str, value: Said) -> Said {
    Said::Map(BTreeMap::from([(key.into(), value)]))
}

fn preview(vault: &mut Vault, place: Place, step: &str, view: Option<ViewAsked>) -> FrameAnswer {
    let plain = BuildArgs {
        run: test_id("the run"),
        step: test_id(step),
        turn: None,
        part: Part::State,
        message: None,
        budget_tokens: None,
        base: None,
        filler: view.is_none().then_some(pack_tasks::PACK),
    };
    vault.owner(verbs::FRAME_PEEK, &BuildCall { plain, view }, place)
}

fn task_board() -> Build {
    Build::default()
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
}

fn shape_count(vault: &mut Vault) -> usize {
    vault
        .rows_and_reopen()
        .iter()
        .filter(|(k, _)| k.table.as_str() == "setting.shape")
        .count()
}

#[test]
fn a_configured_board_draws_what_it_drew_before_its_shape_was_a_definition() {
    let old = before_the_move();
    let now = pack_context_board::declaration();
    let tasks = pack_tasks::declaration();
    let build = Build::default()
        .with_pack(tasks.clone(), pack_tasks::body())
        .with_pack(old.clone(), Before(old.pin()));
    let mut vault = Vault::open(build);
    vault.install(&tasks);
    vault.install(&old);
    let place = vault.start_project("orchard", test_id("the house"));
    let Axis::One(project) = place.project else {
        panic!("expected a project")
    };
    let mut newest = None;
    for number in 1..=5 {
        let args = CreateArgs::line(&line(number));
        let task: Created = vault.owner(pack_tasks::verbs::CREATE, &args, place);
        newest = Some(RowKey::by_id(TABLE_ENTITY, task.task));
    }
    let at = SettingPlace::Project(project);
    let whole = SettingPlace::Vault;
    let layout = |fold| map("tasks", map("folded", Said::Bool(fold)));
    let set = [
        (keys::BUDGET_TOTAL, whole, Said::Int(1500)),
        (keys::ROWS_SECTION, at, map("tasks", Said::Int(3))),
        (keys::FOLD_ATTENTION_ROWS, whole, Said::Int(0)),
        (keys::LAYOUT_OVERRIDE, whole, layout(false)),
        (keys::START_COUNT, at, Said::Int(0)),
    ];
    let location = |scope| {
        if scope == at {
            place
        } else {
            core_gate::open::vault_place()
        }
    };
    for (key, scope, value) in &set {
        let args = setting::SlotValue {
            key: key.clone(),
            place: *scope,
            value: value.clone(),
        };
        let answer = vault.owner_answer(setting::SET, &args, location(*scope));
        vault.done_or_confirmed(answer, &setting::SET);
    }
    assert_eq!(now.retired_keys.len(), 12);
    let settings = |vault: &mut Vault| -> BTreeMap<Name, ValueInForce> {
        now.retired_keys
            .iter()
            .map(|key| {
                (
                    key.name.clone(),
                    vault.owner(setting::READ, &key.name, place),
                )
            })
            .collect()
    };
    let before = settings(&mut vault);
    for (key, _, value) in &set {
        assert_eq!(&before[key].value, value);
    }
    vault.build = task_board();
    vault.reopen();
    assert_eq!(settings(&mut vault), before);
    vault.accept_upgrade(&now);
    for _ in 0..2 {
        assert_eq!(shape_count(&mut vault), set.len());
    }
    assert_eq!(settings(&mut vault), before);
    let drawn = |vault: &mut Vault, step: &str| {
        let frame = preview(vault, place, step, None);
        assert!(frame.view.is_none());
        frame.plain
    };
    let counts = |frame: Frame| {
        let tasks = frame.sections.iter().find(|s| s.key == "tasks").unwrap();
        let lines: Vec<_> = tasks
            .lines
            .iter()
            .flat_map(|line| listed(&line.text))
            .collect();
        assert_eq!(listed(&frame.state_text), lines);
        (lines.len(), tasks.total, frame.budget_tokens)
    };
    assert_eq!(counts(drawn(&mut vault, "customized")), (3, 5, 1500));
    let pin = PinArgs {
        row: newest.unwrap(),
        reason: "it is next".into(),
    };
    let _: Pinned = vault.owner(verbs::PIN_PUT, &pin, place);
    vault.put_setting(keys::LAYOUT_OVERRIDE, layout(true));
    let folded = drawn(&mut vault, "folded").state_text;
    assert!(
        folded
            .lines()
            .any(|line| line.starts_with("TASKS 5 · 5 open · open: board.layout.set(")),
        "{folded}"
    );

    let view = ViewAsked {
        select: Select::Start,
        ..Default::default()
    };
    let start = preview(&mut vault, place, "start", Some(view))
        .view
        .unwrap()
        .start
        .unwrap();
    let slots: Vec<_> = start
        .slots
        .iter()
        .map(|s| (s.block.0.as_str(), s.read.as_ref().map(Name::as_str)))
        .collect();
    assert_eq!(
        slots,
        [
            ("asks", Some("checkin.open_asks")),
            ("conduct", Some("notes.list")),
            ("charter", Some("notes.list")),
        ]
    );
    let shipped = |key: &Name| before[key].value.clone();
    assert_eq!(start.count, 0);
    assert_eq!(Said::Int(start.bytes), shipped(&keys::START_BYTES));
    assert_eq!(start.fit, shipped(&keys::START_FIT));
    assert_eq!(start.ranking, shipped(&keys::START_RANKING));
    assert_eq!(
        Said::Int(start.labels_min),
        shipped(&keys::START_LABELS_MIN)
    );
    for (key, scope, _) in set {
        let args = Slot { key, place: scope };
        let cleared = vault.owner_answer(setting::CLEAR, &args, location(scope));
        vault.done_or_confirmed(cleared, &setting::CLEAR);
    }
    assert_eq!(shape_count(&mut vault), 0);
    assert_eq!(counts(drawn(&mut vault, "default")), (5, 5, 1200));
    assert_eq!(shape_count(&mut Vault::open(task_board())), 0);
}

struct Orchard {
    vault: Vault,
    house: Place,
    tasks: [Id; 6],
}

fn named<const N: usize>(numbers: [usize; N]) -> Vec<String> {
    numbers.into_iter().map(line).collect()
}

impl Orchard {
    fn with(due: [Option<u64>; 6]) -> Self {
        let mut vault = Vault::open(task_board());
        vault.install(&pack_tasks::declaration());
        vault.install(&pack_context_board::declaration());
        let house = Place::whole_world(test_id("the house"));
        let tasks = std::array::from_fn(|i| {
            let args = CreateArgs {
                due: due[i].map(|hours| Moment(vault.now() + hours * 3_600_000)),
                open_to_take: Some(true),
                ..CreateArgs::line(&line(i + 1))
            };
            let made: Created = vault.owner(pack_tasks::verbs::CREATE, &args, house);
            made.task
        });
        Self {
            vault,
            house,
            tasks,
        }
    }

    fn moves(&mut self, verb: Name, args: &impl Serialize) {
        let _: Moved = self.vault.owner(verb, args, self.house);
    }

    fn look(&mut self, fields: Value) -> (String, BlockSeen) {
        let mut fields: Vec<FieldValue> = read(&fields);
        fields.push(FieldValue::Read(pack_tasks::verbs::LIST));
        let block = BlockId::from("open");
        let placed = Placed {
            block: block.clone(),
            new: true,
            kind: Some(BlockKind::Query),
            zone: BlockId::WHOLE,
            after: vec![],
        };
        let call = Sparse {
            placed: vec![placed],
            said: BTreeMap::from([(block.clone(), fields.into())]),
            ..Default::default()
        };
        let view = ViewAsked {
            explain: true,
            call,
            ..Default::default()
        };
        let frame = preview(&mut self.vault, self.house, "a look", Some(view));
        let blocks = frame.view.unwrap().derivation.unwrap().blocks;
        let open = blocks
            .into_iter()
            .find(|b| b.planned.path == [block.clone()])
            .unwrap();
        (frame.plain.state_text, open)
    }

    fn shown(&mut self, fields: Value) -> (Vec<String>, u64) {
        let (text, block) = self.look(fields);
        (listed(&text), block.total)
    }
}

#[test]
fn a_block_of_the_tasks_that_ended_shows_none_that_is_live() {
    let mut orchard = Orchard::with([None; 6]);
    let tasks = orchard.tasks;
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
    let tasks = orchard.tasks;
    for number in [2, 4, 5] {
        let cancelled = NoteArgs::new(tasks[number - 1], "not needed");
        orchard.moves(pack_tasks::verbs::CANCEL, &cancelled);
    }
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
    assert_eq!(orchard.shown(due(false, 2)), (named([5, 3]), 6));
    assert_eq!(orchard.shown(due(true, 6)), (named([1, 4, 6, 3, 5, 2]), 6));
    let row = |number: usize| RowKey::by_id(TABLE_ENTITY, orchard.tasks[number - 1]);
    let mut sources = [5, 3].map(row);
    sources.sort();
    assert_eq!(orchard.look(due(false, 2)).1.sources, sources);

    let mut by_id = orchard.tasks;
    by_id.sort();
    let [first, .., one, two] = by_id;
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
        orchard.moves(
            pack_tasks::verbs::WAIT,
            &WaitArgs {
                task,
                on: vec![first],
            },
        );
    }
    let line_of = |task: Id| {
        let number = orchard.tasks.iter().position(|made| *made == task);
        vec![line(1 + number.expect("one of the six"))]
    };
    let (line_of_first, line_of_one) = (line_of(first), line_of(one));
    assert_eq!(orchard.shown(when), (line_of_first, 6));
    let block = json!([{"Filter": blocked}, {"Rows": 1}]);
    assert_eq!(orchard.shown(block), (line_of_one.clone(), 2));
    let mine = json!([{"Literal": [1]}, "Subject", {"Literal": [0, 0, 0, 1]}]);
    let block = json!([{"Args": mine}, {"Filter": blocked}]);
    assert_eq!(orchard.shown(block), (line_of_one, 2));
    let folded = json!([{"Filter": blocked}, {"Rows": 1}, {"Folded": true}]);
    let (text, _) = orchard.look(folded);
    assert!(text.contains("OPEN 2 · open:"), "{text}");
}

#[test]
fn the_declared_forms_are_walked_and_an_old_call_keeps_its_bytes() {
    let forms = verified_forms(&[pack_context_board::PACK, pack_agent_loop::PACK]);
    let layout = |args: Value| {
        forms
            .args(&verbs::LAYOUT_SET, &args.to_string(), None)
            .unwrap()
            .unwrap()
    };
    let plain = postcard::to_allocvec(&LayoutEdits { edits: vec![] }).unwrap();
    assert_eq!(layout(json!({"edits":[]})), plain);
    let edit = layout(json!({"edits":[],"view":{"edits":[open_tasks()]}}));
    assert!(edit.len() > plain.len() && edit.starts_with(&plain));
}
