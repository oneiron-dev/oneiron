//! A made resident that leads its room on Oneiron's own seat: its house as the Owner and the operator leave it, the
//! installed clock that runs its turns, and the far side of its model on the named Messages wire, which answers an ask
//! when the test does.
//!
//! ```text
//! let mut lead = NativeLead::open(&[LEAD_READS]);
//! lead.is_asked("When is high water?");
//! lead.starts(json!({}));
//! let ask = lead.asked();
//! lead.says(json!({"op": "reply", "text": "At nine."}));
//! shows!(lead.ends(1), {"outcome": "complete"});
//! ```
//!
//! [`NativeLead::of`] opens the house of one whose answers are programs ([`Line`]), and [`NativeLead::here`] one that
//! this process serves, by a clock that the test sets.

use super::clock::Clock;
use super::{
    CARRIER, INPUT, Linking, Served, Team, Unit, WORKER, id, private, runs_programs, scope_of,
    shows,
};
use crate::native::protected;
use crate::output_of;
use crate::program::{Home, Made, Seat, files_of, read, said, tagged, text, with};
use core_checkin::{Mode, Subject, Whom};
use core_gate::{CallId, Ports};
use core_pack_api::ContentHash;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use host_node::Opening;
use host_node::hook::utc_text;
use host_node::native_serving::{NativeServing, QuoteFn, Tap};
use host_node::outside::local_scope::{self, LocalScope};
use host_node::program::{DEADLINE, LARGEST_ANSWER, network_of};
use proofs_outside_service::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};

const PACKS: [&str; 11] = [
    "talk",
    "notes",
    "tasks",
    "model",
    "wire_messages",
    "budget",
    "linux-scope",
    "gpu",
    "agentdef",
    "program",
    "board",
];

/// The lead's model, the one offer that serves it, and where and under which login the offer is asked.
pub const MODEL: &str = "fam/alpha-1";
pub const OFFER: &str = "orchard-alpha";
const ASKS: &str = "/team/v1/messages";
const LOGIN: &str = "made-up-login-5b7e02";

/// The powers a lead opens its turns with, asks its model and speaks, and the reads it is offered.
pub const LEAD_READS: &str = "\
    memory.read agentdef.seat_of agentdef.get board.frame.peek board.room_pin.read \
    gpu.report.page notes.list notes.brief.view tasks.list tasks.questions tasks.tries tasks.get \
    talk.read.room talk.turn.post gpu.order.for_ticket model.offers model.attempt.free.unkept";

/// The powers it keeps rulings with, orders work and reads files. Its definition is bound to these and to
/// [`LEAD_READS`], and to no other.
pub const LEAD_WORKS: &str = "\
    notes.create tasks.brief tasks.dispatch gpu.workload.pin gpu.order.authorize \
    gpu.order.bound gpu.order.by_key gpu.order.read gpu.order.status program.file_read";

/// The powers that a lead whose answers are programs runs them with; its definition is bound to these too.
pub const LEAD_PROGRAMS: &str = "codemode.execute codemode.calls.read";

/// The one file of the lead's papers it may read, and only as it was committed: it was changed since.
pub const PAPER: &str = "tides/june.md";
pub const COMMITTED: &str = "High water is at nine.";
pub const CHANGED: &str = "High water is at ten.";

/// What an answer of the lead's model is, as its definition says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// One of the forms it is offered.
    OneAct,
    /// A program, whole, as a definition that says nothing of it has it. This one names all that a lead can do; the two
    /// others leave `notes.find` out.
    Program,
    /// A program in one fenced block.
    FencedProgram,
}

impl Line {
    fn dials(self) -> Value {
        let turned = |key: &str, word: &str| json!([{"key": key, "value": {"Text": word}}]);
        match self {
            Line::OneAct => turned("loop.act", "one_action_a_step"),
            Line::Program => json!([]),
            Line::FencedProgram => turned("loop.act.reply", "one_fenced_block"),
        }
    }

    /// Whether the guest of code mode runs for it.
    fn runs(self) -> bool {
        self != Line::OneAct
    }
}

/// The far side of the model: each ask waits until the test answers it.
struct Far {
    /// Let go before the service: an ask that nobody answers any more ends with it.
    says: Sender<Answer>,
    asks: Receiver<Seen>,
    service: Service,
}

impl Far {
    fn start() -> Far {
        let ((heard, asks), (says, answers)) = (mpsc::channel(), mpsc::channel());
        let route = Route::new("POST", ASKS, move |ask| {
            let _ = heard.send(ask.clone());
            answers
                .recv()
                .unwrap_or_else(|_| Answer::new(503, "nobody answers"))
        });
        let service = Service::start(vec![route]);
        Far {
            says,
            asks,
            service,
        }
    }
}

/// `words` as the wire streams them, with the reason the model stopped.
fn streamed(words: &str, stop: &str) -> Answer {
    let opens = json!({
        "role": "assistant", "model": "alpha", "content": [],
        "usage": {"input_tokens": 11, "output_tokens": 0},
    });
    let (block, delta) = (
        json!({"type": "text", "text": ""}),
        json!({"type": "text_delta", "text": words}),
    );
    let (ended, usage) = (json!({"stop_reason": stop}), json!({"output_tokens": 5}));
    let events = [
        json!({"type": "message_start", "message": opens}),
        json!({"type": "content_block_start", "index": 0, "content_block": block}),
        json!({"type": "content_block_delta", "index": 0, "delta": delta}),
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "message_delta", "delta": ended, "usage": usage}),
        json!({"type": "message_stop"}),
    ];
    let body: String = events.map(|event| format!("data: {event}\n\n")).concat();
    let head = [
        "HTTP/1.1 200 OK",
        "Content-Type: text/event-stream",
        "Connection: close",
        &format!("Content-Length: {}", body.len()),
    ];
    Answer::as_written(format!("{}\r\n\r\n{body}", head.join("\r\n")))
}

/// The words in a part of an ask's body, wherever they stand.
fn words(part: &Value) -> String {
    match part {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts.iter().map(words).collect(),
        Value::Object(fields) => ["content", "text"]
            .iter()
            .filter_map(|name| fields.get(*name))
            .map(words)
            .collect(),
        _ => String::new(),
    }
}

/// One ask as the model gets it: what stands above every ask of the turn, and what it is told now.
pub struct Ask {
    pub system: String,
    pub data: String,
}

impl Ask {
    /// The forms it may answer in, by their names.
    pub fn offers(&self) -> Vec<&str> {
        let forms = self.system.lines();
        forms
            .filter_map(|line| line.strip_prefix(r#"{"op":""#)?.split('"').next())
            .collect()
    }

    /// The functions its program may call, by their names.
    pub fn functions(&self) -> Vec<&str> {
        let lines = self.system.lines();
        let named = lines.filter_map(|line| Some(line.split_once('(')?.0));
        named
            .filter(|name| name.bytes().all(|c| c == b'_' || c.is_ascii_lowercase()))
            .collect()
    }

    /// What the host observed last.
    pub fn observed(&self) -> &str {
        let (_, seen) = self
            .data
            .rsplit_once("\nOBSERVED: ")
            .unwrap_or_else(|| panic!("nothing was observed: {}", self.data));
        seen.split("\nASK ").next().unwrap_or_default()
    }
}

/// What the program under test makes its opening of, for a house that this process serves in its place: the packs it
/// links, the ports it fills, and what it asks of a limit for a send to a model.
#[derive(Clone, Copy)]
pub struct Serving {
    pub linked: Linking,
    pub ports: fn(&mut Ports),
    pub quote: QuoteFn,
}

impl Serving {
    /// The opening as `run --local-scope` makes it for a lead's turns. The units of its jobs are stood in for.
    fn opens(self, opening: &mut Opening, scope: &LocalScope) {
        let units = Arc::new(Unit::default());
        local_scope::install(opening, scope.clone(), units).expect("the local scope");
        let native = NativeServing::new(scope.clone(), self.quote);
        let routing = Name::new("model");
        let mut bodies = opening.bodies.iter_mut();
        let body = bodies.find(|body| body.pin().name == routing);
        let body = body.expect("the routing pack's body");
        *body = Arc::new(Tap {
            body: body.clone(),
            serving: native.clone(),
        });
        opening.native = Some(native);
        (self.ports)(&mut opening.ports);
        opening.network = network_of(&opening.compiled, &[], DEADLINE, LARGEST_ANSWER);
        runs_programs(opening);
    }
}

/// The home of a lead's house, by who serves it.
pub enum House {
    /// The program, by this machine's own clock.
    Program(Home),
    /// This process, by a clock that the test sets.
    Here(Served),
}

impl Deref for House {
    type Target = Home;
    fn deref(&self) -> &Home {
        match self {
            House::Program(home) => home,
            House::Here(served) => served,
        }
    }
}

/// The house of one native lead.
pub struct NativeLead {
    /// Let go before the home it is of.
    clock: Option<Clock>,
    /// Let go before it too: a host that waits for the model ends only once it is answered.
    far: Far,
    pub home: House,
    /// The lead, its carrier and their room; the Grant is the lead's last one.
    pub team: Team,
    /// The lead's Grants, in the order they were asked for.
    pub grants: Vec<String>,
    /// The commit its papers are read in.
    pub commit: String,
    /// The version the resident was made from, as its profile names it.
    resident: Value,
}

impl NativeLead {
    /// A lead with these Grants, a word for each power: its house stands and is served, and its clock is not started.
    pub fn open(grants: &[&str]) -> NativeLead {
        NativeLead::of(Line::OneAct, grants)
    }

    /// The same, its answers as `line` says. The house is made once in this process for each line and copied for each
    /// test.
    pub fn of(line: Line, grants: &[&str]) -> NativeLead {
        NativeLead::served(line, grants, |mut home, _| {
            let [scope, files] =
                ["native/scope", "native/papers"].map(|name| home.file(name).display().to_string());
            home.flags = vec!["--local-scope".into(), scope];
            home.env.push(("ONEIRON_LEAD_FILES".into(), files));
            home.open();
            home.status = home.ask("status", json!({}))["result"].take();
            House::Program(home)
        })
    }

    /// The same, its house served in this process, by a clock that stands at `ms` until the test moves it (that of
    /// `home.machine`). The clock that wakes the lead stays the machine's own, so `ms` lies in its past. The lead has no
    /// papers there, and no order is approved by a name.
    pub fn here(line: Line, grants: &[&str], serving: Serving, ms: u64) -> NativeLead {
        NativeLead::served(line, grants, |home, scope| {
            home.machine.at(ms);
            let change = move |opening: &mut Opening| serving.opens(opening, &scope);
            let served = Served::by_its_clock(home, serving.linked, Box::new(change));
            House::Here(served)
        })
    }

    fn served(
        line: Line,
        grants: &[&str],
        serve: impl FnOnce(Home, LocalScope) -> House,
    ) -> NativeLead {
        static MADE: [OnceLock<(Made, Value)>; 3] = [const { OnceLock::new() }; 3];
        let (files, facts) = MADE[line as usize].get_or_init(|| made(line));
        let mut home = Home::unmade(&[]);
        home.put(files);
        home.place = facts["place"].clone();
        let seat = |label: &str| Seat {
            id: facts[label].clone(),
            folder: home.file(label),
        };
        let mut team = Team {
            lead: seat("lead-pine"),
            carrier: seat("carrier-pine"),
            room: facts["room"].clone(),
            grant: String::new(),
        };
        let papers = home.file("papers");
        let commit = committed(&papers);
        let scope = scope_of(&home, &facts["machine"], &team, &facts["line"]);
        let files = json!([{
            "lead": team.lead.id, "place": home.place, "alias": "papers", "root": papers,
            "paths": [PAPER], "commit": commit,
        }]);
        kept(&home, "scope", &json!(scope));
        kept(&home, "papers", &files);
        let home = serve(home, scope);
        if line.runs() {
            // The first program of a host waits until its guest is built, and no turn is to wait for that.
            let first = json!({
                "code": "finish('ready')", "input": [], "imports": [], "source": "Vault",
                "framed": [], "language": "typescript",
            });
            home.owner("codemode.execute", first);
        }

        let far = Far::start();
        reaches(&home, &far.service.address().to_string());
        let maxima = json!({(text(&facts["line"])): 200, (text(&facts["credit"])): 64});
        let grants: Vec<String> = grants
            .iter()
            .map(|powers| home.grant_of(&team.lead, powers, maxima.clone()))
            .collect();
        team.grant = grants.last().expect("a Grant of the lead's").clone();
        NativeLead {
            clock: None,
            far,
            home,
            team,
            grants,
            commit,
            resident: facts["resident"].clone(),
        }
    }

    /// An order for the lead's carrier that the operator approved, as the lead's file holds it.
    pub fn approves(&self, label: &str) -> Value {
        let mut order = self.home.ticket(&self.team, label, 8_000, |pin, _| {
            pin["args"] = json!(pin["args"].as_array().expect("its words")[..3]);
        });
        let fields = order.as_object_mut().expect("a ticket");
        for chosen in "deliverable budget model revision rule verdict_file recipient".split(' ') {
            fields.remove(chosen);
        }
        let ticket = id(&format!("{label}, ordered"));
        order["target"]["request"] = json!(ticket);
        order["order"]["output_to"] = Value::Null;
        let own = json!({
            "ticket": ticket, "role": "build", "need": "source", "effort": null, "offer": null,
            "product": "Result",
        });
        with(&order, own)
    }

    /// The operator binds the lead's turns, with these approved orders by name, and the installed clock starts.
    pub fn starts(&mut self, orders: Value) {
        let seats = self.home.seats.clone();
        self.starts_at(&seats, orders);
    }

    /// Writes the operator's bound clock profile pointing at `door`, without starting a clock
    /// subprocess (for tests that drive `main_with_native` in-process).
    pub fn profile_at(&self, door: &Path, orders: Value) -> PathBuf {
        let (home, team) = (&self.home, &self.team);
        let who = json!({
            "vault": home.status["vault"], "place": home.place, "room": team.room,
            "lead": team.lead.id, "carrier": team.carrier.id,
        });
        let turns = json!({
            "scope": home.file("native/scope"), "role": "lead", "difficulty": "Hard",
            "need": "source", "effort": null, "orders": orders, "state": home.file("orders"),
        });
        let turns = kept(home, "turns", &turns);
        let ticket = json!({"role": "native", "entries": ["lead"], "turns": turns});
        let ticket = kept(home, "ticket", &with(&who, ticket));
        let resident = kept(home, "resident", &self.resident);
        let entry = json!({"name": "lead", "when": "every wake", "args": ["--model", MODEL]});
        let profile = json!({
            "seats": door, "carrier_key": team.carrier.folder, "lead_key": team.lead.folder,
            "new": home.file("new"), "entries": [entry],
            "native": {"ticket": ticket, "resident": resident},
        });
        kept(home, "profile", &with(&who, profile))
    }

    /// The same, the clock at another door than the house's own.
    pub fn starts_at(&mut self, door: &Path, orders: Value) {
        let profile = self.profile_at(door, orders);
        self.clock = Some(Clock::start(&self.home, &profile));
    }

    /// Where the operator's approvals for this lead are kept by the local scope.
    pub fn approvals_file(&self) -> PathBuf {
        self.home
            .file("state/native_orders")
            .join(text(&self.team.lead.id))
    }

    /// The clock, running.
    pub fn clock(&mut self) -> &mut Clock {
        self.clock.as_mut().expect("the clock runs")
    }

    /// Ends the clock as a service manager does; it must end well.
    pub fn clock_stops(&mut self) {
        self.clock.take().expect("the clock runs").stop();
    }

    /// The Owner asks the lead this in the room: his turn.
    pub fn is_asked(&self, words: &str) -> Value {
        let lead = json!([{"Person": self.team.lead.id}]);
        let post = self.home.post(&self.team.room, words, lead);
        self.home.owner("talk.turn.post", post)["turn"].take()
    }

    /// The same, a question that five reads answer: a note pinned in the room whose words were others at first, a task
    /// beside it, and the turn that asks. What they are read by.
    pub fn is_asked_of_the_tide(&self) -> Value {
        let home = &self.home;
        let note = home.note("result", "Tides", "High water is at ten.", &[])["note"].take();
        let seen = home.owner("notes.brief.view", json!({"note": note}));
        let words = json!({"note": note, "text": "High water is at nine."});
        home.owner("notes.edit", words);
        let row = RowKey::by_id(TABLE_ENTITY, read(&note));
        let pin = json!({"room": self.team.room, "row": row, "reason": "for the harbour"});
        home.owner("board.room_pin.put", pin);
        let task = home.task(&home.place, "Paint the buoy", None, json!({}));
        let asked = self.is_asked("When is high water?");
        json!({"note": note, "first": seen["note"]["version"], "task": task, "asked": asked})
    }

    /// Waits for the next ask of the model.
    pub fn asked(&mut self) -> Ask {
        let clock = self.clock.as_mut().expect("the clock runs");
        let ask = clock.until("an ask of the model", || self.far.asks.try_recv().ok());
        let login = format!("Bearer {LOGIN}");
        assert_eq!(ask.header("authorization"), Some(login.as_str()));
        let body: Value = serde_json::from_slice(&ask.body).expect("an ask is JSON");
        shows(
            &body,
            json!({"model": "alpha", "stream": true, "max_tokens": 4_096}),
        );
        Ask {
            system: words(&body["system"]),
            data: words(&body["messages"]),
        }
    }

    /// The model answers the ask with these words, whole.
    pub fn answers(&self, words: &str) {
        let told = self.far.says.send(streamed(words, "end_turn"));
        told.expect("the far side serves");
    }

    /// The same, with one of the forms it is offered.
    pub fn says(&self, act: Value) {
        self.answers(&act.to_string());
    }

    /// The model answers the ask with these words, where it had no room for more.
    pub fn is_cut_off(&self, words: &str) {
        let told = self.far.says.send(streamed(words, "max_tokens"));
        told.expect("the far side serves");
    }

    /// Waits for the end of the `n`-th turn, as the clock keeps it.
    pub fn ends(&mut self, n: usize) -> Value {
        let clock = self.clock.as_mut().expect("the clock runs");
        let home = &self.home;
        clock.until("the turn's end", || {
            home.clock_events("end").into_iter().nth(n - 1)
        })
    }

    /// The clock looks once more and finds nothing to do for the lead: the wake was taken this often, and nobody asks
    /// the model.
    pub fn rests(&mut self, takes: u64) {
        self.clock().idles();
        assert!(
            self.far.asks.try_recv().is_err(),
            "the model is asked again"
        );
        shows(&self.home.wake(&self.team), json!({"takes": takes}));
    }

    /// The lead's turns in the room, the oldest first.
    pub fn turns(&self) -> Vec<Value> {
        let mut turns: Vec<Value> = read(&self.home.turns(&self.team.room, 64)["turns"]);
        turns.retain(|turn| turn["row"]["author"] == self.team.lead.id);
        turns
    }

    /// The lead's newest turn holds these words after those that opened it, and has this end.
    #[track_caller]
    pub fn has_said(&self, words: &[&str], end: &str) {
        let turns = self.turns();
        let turn = turns.last().expect("a turn of the lead's");
        let messages = turn["messages"].as_array().expect("its messages");
        let opened = |message: &&Value| message["row"]["end"].is_null();
        let after = messages.iter().skip_while(opened).skip(1);
        let said: Vec<&str> = after.map(|message| text(&message["text"])).collect();
        assert_eq!((&said[..], text(&turn["end"])), (words, end));
    }

    /// The Owner is asked before each order that the lead gives.
    pub fn orders_ask_first(&self) {
        let orders = Subject::Effect(read(&json!("gpu.rows")));
        let lead = Whom::Person(read(&self.team.lead.id));
        self.home.mode(orders, lead, Mode::AlwaysAsk);
    }

    /// Another hand ends the running turn with these words, as a hook of the lead's harness would.
    pub fn is_ended_by_hand(&self, words: &str) {
        let end = json!({
            "session_id": self.session(), "asked": "an answer in the room", "said": words,
        });
        let (lead, room) = (&self.team.lead, &self.team.room);
        let kept = self.home.hooked(lead, room, &["end"], end);
        assert!(kept.starts_with("kept turn "), "{kept}");
    }

    /// The session of the turn the clock started last.
    pub fn session(&self) -> String {
        let started = self.home.clock_events("start");
        text(&started.last().expect("a turn")["session"]).into()
    }

    /// How many turns of the lead's are marked open.
    pub fn open_marks(&self) -> usize {
        std::fs::read_dir(self.team.lead.folder.join("sessions-open")).map_or(0, Iterator::count)
    }

    /// The call that ran the program of the last turn's `n`-th step.
    fn step(&self, n: u32) -> Value {
        let step = format!("native/{}/{n}", self.session());
        json!(CallId::of(&[step.as_bytes()]))
    }

    /// The day of the act that ran that program, by its receipt: `YYYY-MM-DD`.
    pub fn day(&self, n: u32) -> String {
        let (step, receipts) = (self.step(n), self.home.receipts());
        let mut ran = receipts.iter().filter(|call| call["call"] == step);
        let at: u64 = read(&ran.next().expect("the receipt of the program's run")["at"]);
        let mut said = utc_text(at / 1_000);
        said.truncate("YYYY-MM-DD".len());
        said
    }

    /// The verbs that the program of the last turn's `n`-th step called, by their receipts: each with how it ended, in
    /// the order of their names.
    pub fn called(&self, n: u32) -> Vec<(String, String)> {
        let step = self.step(n);
        let mut receipts = self.home.receipts();
        // The host lists the verbs for each program it starts, which is a call as well; and a read that leaves the
        // vault has a receipt of that too, before its own.
        receipts.retain(|call| {
            let is_of_the_host = call["verb"] == "pack.list_verbs";
            call["outer"] == step && !is_of_the_host && call["end"] != "ReadLeft"
        });
        let told = |call: &Value, what: &str| text(&call[what]).to_string();
        let calls = receipts
            .iter()
            .map(|call| (told(call, "verb"), told(call, "end")));
        let mut calls: Vec<(String, String)> = calls.collect();
        calls.sort();
        calls
    }

    /// The steps of the lead's turns in the clock's journal: the word of each, and what became of it.
    pub fn steps(&self) -> Vec<(String, Value)> {
        self.steps_in(&self.home.file("home"))
    }

    /// The same, reading from a clock whose `HOME` folder is `home_dir`.
    pub fn steps_in(&self, home_dir: &Path) -> Vec<(String, Value)> {
        let rows = self.home.clock_events_in(home_dir, "native");
        let state = |call: &Value| {
            let seen = rows.iter().find(|row| row["observed"] == *call);
            seen.map_or(Value::Null, |row| row["state"].clone())
        };
        let steps = rows.iter().filter_map(|row| row.get("step"));
        steps
            .map(|step| (text(&step["operation"]).into(), state(&step["call"])))
            .collect()
    }
}

/// A file of the operator's own that the lead's profile or its host names.
fn kept(home: &Home, name: &str, words: &Value) -> PathBuf {
    let folder = home.file("native");
    std::fs::create_dir_all(&folder).expect("the operator's folder");
    private(&folder);
    let file = folder.join(name);
    protected(&file, &words.to_string());
    file
}

/// The lead's papers in this folder: a tree with one commit, and a change after it. The commit.
fn committed(papers: &Path) -> String {
    let paper = papers.join(PAPER);
    std::fs::create_dir_all(paper.parent().expect("its folder")).expect("the papers");
    let git = |args: &[&str]| {
        let mut git = Command::new("/usr/bin/git");
        git.current_dir(papers)
            .env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
            .args(args);
        said(output_of(&mut git)).trim().to_string()
    };
    std::fs::write(&paper, COMMITTED).expect("a paper");
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "June"]);
    std::fs::write(&paper, CHANGED).expect("a paper");
    git(&["rev-parse", "HEAD"])
}

/// The Owner's login, server and offer of the lead's model at `host`, and his order of offers.
fn reaches(home: &Home, host: &str) {
    let account = id("account");
    let binding = json!({
        "account": account, "destination": {"host": host, "subdomains": false},
        "purpose": "wire_messages.serve",
    });
    let login = json!({
        "bindings": [binding], "placement": "BearerHeader", "paid": false,
        "value": LOGIN.as_bytes(),
    });
    let login = home.owner("secret.put", login)["secret"].take();
    let server = json!({
        "url": format!("http://{host}/team/v1"), "transport": "sse", "login": login,
        "account": account,
    });
    home.set("wire_messages.servers", tagged(&json!({"orchard": server})));
    let provider = json!({
        "name": "orchard", "filler": "wire_messages", "locality": "OwnServer", "host": host,
        "base_path": "/team/v1", "login": {"login": login, "account": account},
        "codecs": {"Generate": "anthropic.messages"}, "requests_a_minute": 0,
        "cache": {"warm_secs": 0, "long_warm_secs": 0, "blocks": 0}, "prepaid": false,
        "sends_output_cap": true, "max_output_tokens": 0,
    });
    home.owner("model.provider.put", provider);
    let offer = json!({
        "name": OFFER, "model": MODEL, "provider": "orchard", "wire_model": "alpha",
        "kinds": ["Generate"], "paid": "Plan",
    });
    home.owner("model.offer.put", offer);
    home.set(
        "model.roles",
        tagged(&json!({"lead.hard": [OFFER], "build.hard": [OFFER]})),
    );
    home.owner("model.here.report", Value::Null);
}

/// The files of the house without what only one test has, and the ids of what is in it.
fn made(answers: Line) -> (Made, Value) {
    let mut home = Home::with(&PACKS);
    if answers.runs() {
        home.install("codemode");
    }
    home.never_ask();
    for kind in ["plan", "decision", "result"] {
        let kind = json!({
            "kind": kind, "name": kind, "level": "vault", "extraction": "allowed",
            "retention": "durable", "archive_after_days": null,
        });
        home.owner("notes.kind.register", kind);
    }
    let lines = [
        (["linux-scope", "ComputeSeconds", "second"], 200),
        (["orchard", "Credit", "plan.ask"], 64),
    ];
    let limits = lines.map(|(line, cap)| home.limit_on(line, None, cap));
    home.sign("caps", limits.into());
    let [line, credit] = lines.map(|([_, class, unit], cap)| {
        let line = json!({
            "payer": home.first_person(), "unit": {"class": class, "name": unit},
            "place": home.place, "issuer": null,
        });
        let line = home.owner("line.open", line);
        home.set_at("line.cap", json!({"Item": line}), json!({"Int": cap}));
        line
    });
    let free = json!({
        "input": 0, "output": 0, "cache_read": 0, "cache_write": 0, "image": 0,
        "audio_in_second": 0, "audio_out_second": 0,
    });
    let model = json!({
        "id": MODEL, "kinds": ["Generate"], "takes_images": false, "takes_audio": false,
        "context_tokens": 200_000, "max_output_tokens": 4_096, "prices": free,
        "descriptions": [MODEL, "", "", ""], "scores": [], "retires_at": null,
        "abilities": ["Streaming"],
    });
    home.owner("model.model.put", model);
    let machine = json!({"Machine": home.status["machine"]});
    home.set_at(
        "gpu.scope.filled_by",
        &machine,
        json!({"Text": "linux-scope"}),
    );
    home.set_at("gpu.machine.execution", &machine, json!({"Name": "on"}));
    let jobs = json!(pack_holder(&Name::new("gpu")));
    home.give(
        jobs,
        &["tasks.get", "tasks.brief", "memory.read", "model.offers"],
    );
    // No start is to stop at a deadline, however loaded the machine of the test is.
    for limit in ["board.start.deadline_ms", "board.start.rank_ms"] {
        home.set(limit, json!({"Int": 60_000}));
    }

    let (agent, resident) = admitted(&home, answers);
    let (lead, carrier) = (home.keyed("lead-pine", &agent), home.seat("carrier-pine"));
    let room = home.room(&[&lead, &carrier]);
    home.grant_of(&carrier, CARRIER, json!({}));
    home.carries(&room, &lead, &[]);
    home.wake_limits_with_deadline(1, 60, 300);
    home.wakes("resumed");
    let team = Team {
        lead,
        carrier,
        room,
        grant: String::new(),
    };
    home.records(&team);
    let facts = json!({
        "place": home.place, "machine": home.status["machine"], "line": line, "credit": credit,
        "room": team.room, "lead-pine": team.lead.id, "carrier-pine": team.carrier.id,
        "resident": resident,
    });
    home.stop();
    let mut files = files_of(home.machine.folder(), home.machine.folder());
    for (name, bytes) in [("mirror/bin/worker", WORKER), ("mirror/data/in.txt", INPUT)] {
        files.push((name.into(), 0o600, bytes.to_vec()));
    }
    // An empty file makes each folder that starts empty.
    let folders = ["state", "scratch", "orders", "new", "home"];
    files.extend(folders.map(|name| (format!("{name}/made"), 0o600, vec![])));
    (files, facts)
}

/// A resident made from a definition, its wide admission given back: who it is, and what its profile names.
fn admitted(home: &Home, answers: Line) -> (Value, Value) {
    let mut powers = vec![LEAD_READS, LEAD_WORKS];
    if answers.runs() {
        powers.push(LEAD_PROGRAMS);
    }
    if answers == Line::Program {
        powers.push("notes.find");
    }
    let bound: Vec<&str> = powers.into_iter().flat_map(str::split_whitespace).collect();
    let fields = json!({
        "name": "Cedar", "description": "leads one room", "models": [MODEL],
        "instructions": "You lead the harbour's room.", "skills": [], "connectors": [],
        "voice": null, "persona_hole": null, "seat": "loop", "dials": answers.dials(),
        "bound": {"verbs": bound, "places": [], "propose_only": false},
    });
    let new = json!({"definition": null, "after": null, "fields": fields});
    let definition = home.owner("agentdef.save", new)["made"]["definition"].take();
    let first = json!({"definition": definition, "version": 1});
    let admitted = home.owner("agentdef.admit", first);
    let agent = &admitted["agent"];
    let shown = home.owner("grant.show", Value::Null)["grants"].take();
    for grant in shown.as_array().expect("the Grants") {
        if grant[0]["holder"]["id"] == *agent && grant[1] == "Standing" {
            home.take_back(text(&grant[0]["id"]));
        }
    }
    let digest = hex::encode(&read::<ContentHash>(&admitted["digest"]).0);
    let resident = json!({
        "vault": home.status["vault"], "place": home.place, "person": agent,
        "definition": definition, "version": 1, "digest": digest,
    });
    (agent.clone(), resident)
}
