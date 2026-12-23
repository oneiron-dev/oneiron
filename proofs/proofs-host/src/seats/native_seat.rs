//! A resident on Oneiron's own native seat ([`NativeSeat`]), and one whole turn of it: from a wake of its own, inside
//! the approved order of another lead, through the asks of its model and the calls it makes between them, to its
//! verified end. A test names the pack and the powers its resident looks about with, says what it looks at, and reads
//! what its model was told of that:
//!
//! ```text
//! let seat = NativeSeat::open(serves, "web", "web.search web.fetch", &[("api.tavily.com", &tavily)]);
//! let told = seat.turn(&[json!({"op": "web.search", "query": "where do night herons roost"})]);
//! ```
//!
//! What runs is what is installed: `oneiron job authorize` and `oneiron host clock PROFILE`, against a served vault. Two
//! things stand in: the far side of the model's wire, which gives each ask the next answer of a list, and this machine's
//! service manager ([`Unit`]). No pack is named here but by the words of its verbs, as in the module above.

use super::clock::Clock;
use super::{CARRIER, Team, Unit, id, private, scope_of, unit_files, unit_spec};
use crate::native::{protected, record};
use crate::output_of;
use crate::program::{
    Home, Seat, now_ms, program, read, said, tagged, text, wait_for, with, world,
};
use core_pack_api::ContentHash;
use core_pack_api::base::hex;
use core_pack_api::decls::schedule::Trigger;
use host_node::door;
use host_node::native_job;
use host_node::outside::local_scope::LocalScope;
use host_node::program::Units;
use proofs_outside_service::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

/// The program under test, serving a vault with other units than this machine's: `serve_with_units` on its packs, its
/// ports and its quote, told the vault's two folders and the flags of `run`.
pub type Serves = fn(Units, [&str; 2], &[&str]) -> ExitCode;

/// The packs a native seat stands on.
const PACKS: &str =
    "talk notes tasks model wire_chat budget linux-scope gpu agentdef program codemode";

/// What a resident that builds may do in its own world, and in the world of the lead whose order it works in.
const OWN: &str = "\
    memory.read agentdef.seat_of agentdef.get talk.read.room talk.turn.post notes.list notes.find \
    notes.create gpu.report.page codemode.execute";
const ORDERED: &str = "\
    memory.read notes.list tasks.get tasks.brief tasks.list tasks.tries tasks.questions tasks.take \
    program.run program.read program.hand_in program.landing codemode.execute gpu.order.for_ticket \
    model.offers model.attempt.free.unkept";

/// The longest a turn, its order and its unit may take, in seconds; what the Owner lets the units take, and how many asks
/// of the model.
const LONGEST: u64 = 600;
const COMPUTE: u64 = 2 * LONGEST;
const ASKS: u64 = 64;

/// The one model there is, behind the offer `alpha` ([`Home::offers_with`]).
const MODEL: &str = "fam/alpha-1";

/// How often this machine looks after its orders, in milliseconds: often enough for a test, and seldom enough that the
/// host gets to its doors between two looks.
const LOOKS_MS: u64 = 2_000;

/// The builder's one task: the file it may change, as it stands and as it is to stand, and the check of it.
const FILE: &str = "src/pears.txt";
const BEFORE: &str = "pears are blue";
const AFTER: &str = "pears are green";
const COMMAND: &str = "sh check.sh";
const CHECK: &str = "#!/bin/sh\ngrep -qx 'pears are green' src/pears.txt && echo 'pears ok'\n";
const EXPECT: &str = "pears ok";
const BRANCH: &str = "row";

/// The resident of a vault served by this process, its order's lead beside it in a world of their own.
pub struct NativeSeat {
    /// The vault's home: its place is the resident's own world.
    pub home: Home,
    pub resident: Seat,
    /// Who takes the resident's wakes, and the room of both.
    carrier: Seat,
    room: Value,
    /// What the clock is told of the resident.
    known: Value,
    /// The lead of the order and its carrier: their world is the scope's place.
    team: Team,
    scope: LocalScope,
    /// The Owner's word that lets the wakes of each of the two worlds go on.
    stops: [Value; 2],
    model: Service,
    /// What the model says to the asks that are to come.
    answers: Arc<Mutex<VecDeque<Value>>>,
    host: Option<JoinHandle<ExitCode>>,
}

impl Drop for NativeSeat {
    fn drop(&mut self) {
        let _ = door::ask(&self.home.door, "stop", &json!({}));
        if let Some(host) = self.host.take() {
            let _ = host.join();
        }
    }
}

impl NativeSeat {
    /// The resident in a new vault that `serves` serves, with `packs` installed beside those of a native seat and
    /// `powers` given it in its own world beside a builder's. The host reaches each name of `reach` at its stand-in.
    pub fn open(
        serves: Serves,
        packs: &str,
        powers: &str,
        reach: &[(&str, &Service)],
    ) -> NativeSeat {
        let answers = Arc::new(Mutex::new(VecDeque::<Value>::new()));
        let left = answers.clone();
        let asked = Route::new("POST", "/team/v1/chat/completions", move |_| {
            let next = left.lock().expect("the answers").pop_front();
            next.map_or_else(|| Answer::new(500, ""), |next| streamed(&next.to_string()))
        });
        let model = Service::start(vec![asked]);
        let packs: Vec<&str> = PACKS.split(' ').chain(packs.split_whitespace()).collect();
        let mut home = Home::with(&packs);
        home.never_ask();
        let (team, compute, credit) = ordering_world(&home, &model.address().to_string());
        let scope = scope_of(&home, &home.status["machine"], &team, &compute);
        let ordered = go_on(&home);

        // The resident's own world.
        home.place = world();
        home.plans();
        let result = json!({
            "kind": "result", "name": "Result", "level": "vault", "extraction": "allowed",
            "retention": "durable", "archive_after_days": null,
        });
        home.owner("notes.kind.register", result);
        let carrier = home.seat("carrier-cedar");
        let room = home.room(&[&carrier]);
        home.grant_of(&carrier, CARRIER, json!({}));
        let (resident, known) = resident(&home, &[OWN, ORDERED, powers].join(" "));
        home.enters(&room, &resident);
        home.grant_of(&resident, &format!("{OWN} {powers}"), json!({}));
        for seat in [&resident, &carrier] {
            record("cedar", seat, &room, &home.place);
        }
        let limits = json!({"gap_s": 1, "per_hour": 16, "deadline_s": LONGEST});
        let clocks = json!({ (text(&home.place["world"])): limits });
        home.set("talk.wake.clock", tagged(&clocks));
        let stops = [ordered, go_on(&home)];

        home.put(&unit_files());
        private(&home.file("home"));
        protected(&home.file("scope.json"), &json!(scope).to_string());
        home.stop();
        let host = Some(served(&home, serves, reach));
        let mut seat = NativeSeat {
            home,
            resident,
            carrier,
            room,
            known,
            team,
            scope,
            stops,
            model,
            answers,
            host,
        };
        let asks = json!({ (text(&credit)): ASKS });
        seat.ordering(|seat| seat.home.grant_of(&seat.resident, ORDERED, asks));
        seat
    }

    /// What `act` does in the world of the lead that orders.
    fn ordering<T>(&mut self, act: impl FnOnce(&NativeSeat) -> T) -> T {
        let own = std::mem::replace(&mut self.home.place, json!(self.scope.place));
        let done = act(self);
        self.home.place = own;
        done
    }

    /// One turn of the resident's, which must end whole: it takes its task, looks at each of `looks` (its model's own
    /// answers, a JSON object each), and then plans, edits, checks, hands in and ends. What the ask that follows each look
    /// tells its model.
    pub fn turn(mut self, looks: &[Value]) -> Vec<String> {
        let claim = [json!({"op": "claim"})];
        let rest = [
            json!({"op": "plan", "text": "Change the one word the check looks for."}),
            json!({"op": "edit", "before": BEFORE, "after": AFTER}),
            json!({"op": "check"}),
            json!({"op": "hand_in", "text": "The pears are green and the check says so."}),
            json!({"op": "end", "text": "Done: the pears are green."}),
        ];
        let answers = [&claim[..], looks, &rest[..]].concat();
        let asks = answers.len();
        *self.answers.lock().expect("the answers") = answers.into();

        let (ticket, profile) = self.ordered();
        let order = native_job::order_id_for_ticket(&read(&ticket));
        let key = native_job::attempt_key_for(order, 1);
        let mut clock = Clock::start(&self.home, &profile);
        let log = self.home.file("clock.log");
        clock.until("the order to be bound to its entry", || {
            native_job::read_exchanges(&self.scope, self.scope.lead, key).ok()
        });
        self.ordering(|seat| seat.home.placed(&seat.team, &ticket));
        let due = format!("wake not before {}", now_ms() / 1_000);
        let why = "the next wake's reason: the pears";
        let tags = ["wake", "wake-entry:build"];
        self.home.note_by(&self.resident, "plan", &due, why, &tags);

        let mut until = |what: &str, there: &dyn Fn() -> bool| {
            clock.until(what, || {
                let said = fs::read_to_string(&log).expect("what the clock says");
                assert!(!said.contains("did not end whole"), "the turn is over");
                there().then_some(())
            });
        };
        for ask in 1..=asks {
            let there = || self.model.seen().len() >= ask;
            until(&format!("ask {ask} of the turn"), &there);
        }
        let handed = self.scope.scratch.join(key.to_hex()).join("handed");
        until("what the turn hands over", &|| handed.is_dir());
        let newest = self.home.turns(&self.room, 1);
        assert_eq!(newest["turns"][0]["end"], "Complete", "{newest}");
        let seen = self.model.seen();
        seen.iter().skip(2).take(looks.len()).map(words).collect()
    }

    /// One small piece of work of the resident's, in an order that its lead has approved, and the profile that binds the
    /// resident's clock to it: the ticket, and the profile's file.
    fn ordered(&mut self) -> (Value, PathBuf) {
        let (repo, base) = fixture(&folder(&self.home, "fixture"));
        let (task, dispatch, ticket) = self.ordering(|seat| {
            let home = &seat.home;
            let brief = json!({
                "objective": format!("Make {FILE} say what the check looks for."), "intent": "",
                "limits": [format!("Write {FILE} and nothing else.")], "read_first": [],
                "done_means": [COMMAND, EXPECT], "ask_when": [],
            });
            let line = "Make the pears green";
            let task = home.task(&home.place, line, None, json!({ "brief": brief }));
            let work = (&task, &seat.resident);
            let own = json!({ "effort": null });
            let longest = LONGEST * 1_000;
            let dispatch = home.dispatch_to(&seat.team, work, "source", longest, "Result", own);
            let ticket = home.chosen(&seat.team, &dispatch);
            (task, dispatch, ticket)
        });

        let home = &self.home;
        let files = folder(home, "order");
        let write = |name: &str, words: Value| {
            let file = files.join(name);
            protected(&file, &words.to_string());
            file
        };
        let order = write(
            "order.json",
            json!({
                "scope": home.file("scope.json"), "dispatch": dispatch, "ticket": ticket,
                "spec": unit_spec(), "stops": self.stops,
                "work": {
                    "place": home.place, "repo": repo, "base": base, "branch": BRANCH, "file": FILE,
                    "command": COMMAND, "expect": EXPECT, "route": "builder",
                },
            }),
        );
        let seats = json!({
            "vault": home.status["vault"], "place": home.place, "room": self.room,
            "lead": self.resident.id, "carrier": self.carrier.id,
        });
        let bound = json!({"role": "native", "entries": ["build"], "order": order});
        let bound = write("ticket.json", with(&seats, bound));
        let resident = write("resident.json", self.known.clone());
        let given = &ticket["assignment"];
        let assignment = write(
            "assignment.json",
            json!({
                "table": self.scope.place, "task": task, "builder": self.resident.id,
                "revision": given["revision"],
                "digest": hex::encode(&read::<Vec<u8>>(&given["digest"])),
            }),
        );
        let entry = json!({
            "name": "build", "when": "one task of the table", "args": ["--model", MODEL],
        });
        let profile = json!({
            "seats": home.seats, "carrier_key": self.carrier.folder,
            "lead_key": self.resident.folder, "new": folder(home, "new"), "entries": [entry],
            "native": {"ticket": bound, "resident": resident, "assignment": assignment},
        });
        let profile = write("profile.json", with(&seats, profile));
        (ticket, profile)
    }
}

/// The world of the lead that orders: its team, one model on a plan at `model`, this machine's jobs, and the Owner's
/// limits of both. The team, and the lines of the compute and of the asks.
fn ordering_world(home: &Home, model: &str) -> (Team, Value, Value) {
    let compute = home.opens_line("ComputeSeconds", "second", COMPUTE);
    let credit = home.opens_line("Credit", "plan.ask", ASKS);
    let team = home.team("pine", json!({ (text(&compute)): COMPUTE }));
    home.carries(&team.room, &team.lead, &[]);
    home.plans();
    let often = Trigger::Every {
        period_ms: LOOKS_MS,
        first: None,
    };
    home.runs_jobs(&often, &often);

    let account = id("the model's account");
    let login = home.keeps_login(
        account,
        model,
        "wire_chat.serve",
        false,
        "made-up-model-key",
    );
    let server = json!({
        "url": format!("http://{model}/team/v1"), "transport": "sse", "login": login,
        "account": account,
    });
    home.set(
        "wire_chat.servers",
        tagged(&json!({ "prov-alpha": server })),
    );
    let provider = json!({
        "locality": "OwnServer", "host": model, "base_path": "/team/v1",
        "login": {"login": login, "account": account}, "sends_output_cap": true,
    });
    let window = json!({"context_tokens": 200_000, "abilities": ["Streaming"]});
    home.offers_with("alpha", "Plan", provider, window);
    home.house_order(&["alpha"]);
    home.owner("model.here.report", Value::Null);
    let limits = [
        (["linux-scope", "ComputeSeconds", "second"], COMPUTE),
        (["prov-alpha", "Credit", "plan.ask"], ASKS),
    ];
    let limits = limits.map(|(line, cap)| home.limit_on(line, None, cap));
    home.sign("home-policy", limits.into());
    (team, compute, credit)
}

/// The Owner lets the wakes of the home's world go on: the place, and the note that says so.
fn go_on(home: &Home) -> Value {
    let word = home.note("observation", "resumed", "resumed", &["wake-pause"]);
    json!([home.place, word["note"]])
}

/// A resident of the home's world, made from a definition that is bound to these powers, with a key of its own; what its
/// admission gave it is taken back, so it holds no Grant yet. The seat, and what a clock is told of it.
fn resident(home: &Home, powers: &str) -> (Seat, Value) {
    let powers: BTreeSet<&str> = powers.split_whitespace().collect();
    let fields = json!({
        "name": "Cedar", "description": "a builder of one task at a time",
        "instructions": "You build what the task's brief asks, no more.", "skills": [],
        "connectors": [], "models": [MODEL], "voice": null, "persona_hole": null,
        "seat": "loop", "dials": [],
        "bound": {"verbs": powers, "places": [], "propose_only": false},
    });
    let definition = json!({"definition": null, "after": null, "fields": fields});
    let made = home.owner("agentdef.save", definition)["made"].take();
    let admitted = home.owner("agentdef.admit", made.clone());
    let agent = &admitted["agent"];
    let shown = home.owner("grant.show", Value::Null);
    for given in shown["grants"].as_array().expect("the Grants") {
        if &given[0]["holder"]["id"] == agent && given[1] == "Standing" {
            home.take_back(text(&given[0]["id"]));
        }
    }
    let known = json!({
        "vault": home.status["vault"], "place": home.place, "person": agent,
        "definition": made["definition"], "version": made["version"],
        "digest": hex::encode(&read::<ContentHash>(&admitted["digest"]).0),
    });
    (home.keyed("lead-cedar", agent), known)
}

/// `serves` on the home's vault behind its two doors, with its local scope, led to each name of `reach`.
fn served(home: &Home, serves: Serves, reach: &[(&str, &Service)]) -> JoinHandle<ExitCode> {
    let plain = |path: PathBuf| path.to_str().expect("a plain path").to_owned();
    let vault = [home.machine.data(), home.machine.keys()].map(plain);
    let (seats, scope) = (plain(home.seats.clone()), plain(home.file("scope.json")));
    let mut flags = vec!["--seats".to_owned(), seats, "--local-scope".into(), scope];
    for (name, stand_in) in reach {
        flags.extend(["--reach".into(), format!("{name}={}", stand_in.address())]);
    }
    let units = Units {
        backend: Arc::new(Unit::default()),
        sandbox: program(),
    };
    // The stack of a program's own first thread.
    let host = thread::Builder::new().stack_size(8 << 20).spawn(move || {
        let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
        serves(units, [&vault[0], &vault[1]], &flags)
    });
    let host = host.expect("a thread of the host's");
    wait_for("the doors", || {
        assert!(!host.is_finished(), "the host ended early");
        let opened = [&home.seats, &home.door].map(UnixStream::connect);
        opened.iter().all(Result::is_ok).then_some(())
    });
    host
}

/// A private folder of the home's.
fn folder(home: &Home, name: &str) -> PathBuf {
    let path = home.file(name);
    fs::create_dir_all(&path).expect("a folder");
    private(&path);
    path
}

/// A repository in `root` with the file to change and its check, and a worktree of it on a branch of its own: the
/// worktree, and the commit it stands on.
fn fixture(root: &Path) -> (PathBuf, String) {
    let (main, work) = (root.join("main"), root.join("work"));
    fs::create_dir_all(main.join("src")).expect("the repository's folder");
    fs::write(main.join(FILE), format!("{BEFORE}\n")).expect("the file to change");
    fs::write(main.join("check.sh"), CHECK).expect("its check");
    let git = |args: &[&str]| {
        let mut git = Command::new("git");
        git.env_clear().env("PATH", "/usr/bin:/bin");
        git.current_dir(&main);
        git.args(["-c", "user.name=F", "-c", "user.email=f@example.invalid"]);
        said(output_of(git.args(args))).trim_end().to_owned()
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "base"]);
    let at = work.to_str().expect("a plain path");
    git(&["worktree", "add", "-q", "-b", BRANCH, at]);
    let base = git(&["rev-parse", "HEAD"]);
    (work, base)
}

/// What an ask tells its model last: the turn so far.
fn words(ask: &Seen) -> String {
    let ask: Value = serde_json::from_slice(&ask.body).expect("an ask is JSON");
    let told = ask["messages"].as_array().and_then(|told| told.last());
    text(&told.expect("a message")["content"]).to_owned()
}

/// `said` as the model's wire streams it, with the reason it ended and what it took.
fn streamed(said: &str) -> Answer {
    let events = [
        json!({"choices": [{"delta": {"content": said}}]}),
        json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
        json!({"choices": [], "usage": {"prompt_tokens": 11, "completion_tokens": 5}}),
    ];
    let events: String = events.map(|event| format!("data: {event}\n\n")).concat();
    let body = format!("{events}data: [DONE]\n\n");
    let head = [
        "HTTP/1.1 200 OK",
        "Content-Type: text/event-stream",
        "Connection: close",
        &format!("Content-Length: {}", body.len()),
    ];
    Answer::as_written(format!("{}\r\n\r\n{body}", head.join("\r\n")))
}
