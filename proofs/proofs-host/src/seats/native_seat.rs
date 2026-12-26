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
//! A resident whose replies are programs ([`NativeSeat::by_programs`]) is woken for the same work, and the test answers
//! its model ask by ask ([`Turn`]):
//!
//! ```text
//! let mut turn = NativeSeat::by_programs(serves, &[]).begins();
//! let ask = turn.asked();
//! turn.says("await program.builder.claim(null);");
//! ```
//!
//! What runs is what is installed: `oneiron job authorize` and `oneiron host clock PROFILE`, against a served vault. Two
//! things stand in: the far side of the model's wire (or a model of this machine, [`TextServer`]), whose asks wait
//! until the test answers them, and this machine's service manager ([`Unit`]). No pack is named here but by the words
//! of its verbs, as in the module above.

use super::clock::Clock;
use super::{CARRIER, Team, Unit, id, private, scope_of, unit_files, unit_spec};
use crate::models::text_server::{self, TextServer};
use crate::native::{protected, record};
use crate::output_of;
use crate::program::{
    Home, Seat, now_ms, program, read, said, tagged, text, wait_for, with, word, world,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::decls::schedule::Trigger;
use forms_model_call::Part;
use forms_model_slot::SlotRequest;
use host_job_unit::Cause;
use host_node::door;
use host_node::native_job;
use host_node::outside::local_scope::LocalScope;
use host_node::program::Units;
use proofs_outside_service::{Answer, Route, Service};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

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

/// What one whose replies are programs may do in its own world beside that: a builder's acts, and what the harness reads
/// of them and of a stopped program. Behind an act stands [`WITHIN`], at each place it reaches.
const ACTS: &str = "\
    program.builder.claim program.builder.plan program.builder.edit program.builder.check \
    program.builder.hand_in program.builder.end program.builder.stood codemode.calls.read";
const WITHIN: &str = "program.builder.within";

/// The dial that lets a resident pick one action of a menu a step.
const MENU: (&str, &str) = ("loop.act", "one_action_a_step");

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
pub const BEFORE: &str = "pears are blue";
pub const AFTER: &str = "pears are green";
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
    model: Model,
    /// The check of the task: a script of the shell that ends on `pears ok`.
    pub check: String,
    /// The stand-in for this machine's service manager, which shows the order's unit.
    unit: Arc<Unit>,
    host: Option<JoinHandle<ExitCode>>,
}

impl Drop for NativeSeat {
    fn drop(&mut self) {
        self.model.falls_silent();
        let _ = door::ask(&self.home.door, "stop", &json!({}));
        if let Some(host) = self.host.take() {
            let _ = host.join();
        }
    }
}

/// The model of a seat, and what a test hears of it and says for it.
enum Model {
    Far(Far),
    /// A model of this machine, which the vault holds as a pack.
    Here(TextServer),
}

/// The far side of a model that takes text alone: an ask that offers it tools is refused, and any other waits until the
/// test answers it.
struct Far {
    says: Sender<String>,
    asks: Receiver<Value>,
    service: Service,
}

/// One ask of the model.
pub struct Ask {
    /// What stands above every ask of the turn: the resident's own words, and the contract of its answers.
    pub system: String,
    /// What it is told now: the turn so far.
    pub told: String,
    /// What was asked beside the messages.
    pub beside: Value,
}

impl Far {
    fn start() -> Far {
        let ((heard, asks), (says, answers)) = (mpsc::channel(), mpsc::channel::<String>());
        let route = Route::new("POST", "/team/v1/chat/completions", move |ask| {
            let ask: Value = serde_json::from_slice(&ask.body).expect("an ask is JSON");
            if ask.get("tools").is_some() {
                return Answer::new(400, "this model takes no tools");
            }
            let _ = heard.send(ask);
            let said = answers.recv();
            said.map_or_else(|_| Answer::new(500, ""), |said| streamed(&said))
        });
        Far {
            says,
            asks,
            service: Service::start(vec![route]),
        }
    }
}

impl Model {
    fn heard(&self) -> Option<Ask> {
        match self {
            Model::Far(far) => far.asks.try_recv().ok().map(on_the_wire),
            Model::Here(server) => server.heard().map(here),
        }
    }

    fn says(&self, words: &str) {
        match self {
            Model::Far(far) => far.says.send(words.to_owned()).expect("the model listens"),
            Model::Here(server) => server.says(words),
        }
    }

    /// An ask that waits is answered by nobody any more, and the host need not wait for it.
    fn falls_silent(&mut self) {
        match self {
            Model::Far(far) => far.says = mpsc::channel().0,
            Model::Here(server) => server.falls_silent(),
        }
    }
}

fn on_the_wire(mut ask: Value) -> Ask {
    let messages: Vec<Value> = read(&ask["messages"]);
    let [system, .., told] = &messages[..] else {
        panic!("what stands above, and what it is told: {messages:?}")
    };
    let words = |message: &Value| text(&message["content"]).to_owned();
    let (system, told) = (words(system), words(told));
    ask.as_object_mut().expect("an ask").remove("messages");
    Ask {
        system,
        told,
        beside: ask,
    }
}

fn here(ask: SlotRequest) -> Ask {
    let words = ask.messages.iter().map(|message| {
        let texts = message.parts.iter().map(|part| match part {
            Part::Text { text, .. } => text.as_str(),
            other => panic!("a text: {other:?}"),
        });
        texts.collect::<String>()
    });
    let words: Vec<String> = words.collect();
    let [system, .., told] = &words[..] else {
        panic!("what stands above, and what it is told: {words:?}")
    };
    assert!(ask.tools.is_empty(), "this model takes no tools");
    Ask {
        system: system.clone(),
        told: told.clone(),
        beside: json!(ask.params),
    }
}

/// What a seat is made with.
struct Making<'a> {
    packs: &'a str,
    /// Its powers in its own world, and in the world of the lead that orders.
    own: String,
    ordered: String,
    dials: &'a [(&'a str, &'a str)],
    reach: &'a [(&'a str, &'a Service)],
    /// `None`: its model is another machine's.
    here: Option<&'a TextServer>,
    /// How many asks of the model the Owner lets it make.
    asks: u64,
}

impl<'a> Making<'a> {
    fn of_programs(dials: &'a [(&'a str, &'a str)], here: Option<&'a TextServer>) -> Making<'a> {
        Making {
            packs: "",
            own: [OWN, ACTS, WITHIN].join(" "),
            ordered: [ORDERED, WITHIN].join(" "),
            dials,
            reach: &[],
            here,
            asks: ASKS,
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
        let making = Making {
            packs,
            own: format!("{OWN} {powers}"),
            ordered: ORDERED.into(),
            dials: &[MENU],
            reach,
            here: None,
            asks: ASKS,
        };
        NativeSeat::made(serves, making)
    }

    /// The same resident, whose replies are programs; its definition turns these dials beside that, each to a word.
    pub fn by_programs(serves: Serves, dials: &[(&str, &str)]) -> NativeSeat {
        NativeSeat::made(serves, Making::of_programs(dials, None))
    }

    /// The same, whose Owner lets it ask its model `asks` times.
    pub fn by_programs_asking(serves: Serves, asks: u64) -> NativeSeat {
        let making = Making {
            asks,
            ..Making::of_programs(&[], None)
        };
        NativeSeat::made(serves, making)
    }

    /// The same on a model of this machine: `serves` serves [`text_server`] beside the packs of the program, with
    /// `server` as its body.
    pub fn on_this_machine(
        serves: Serves,
        server: &TextServer,
        dials: &[(&str, &str)],
    ) -> NativeSeat {
        NativeSeat::made(serves, Making::of_programs(dials, Some(server)))
    }

    fn made(serves: Serves, making: Making) -> NativeSeat {
        let packs: Vec<&str> = PACKS
            .split(' ')
            .chain(making.packs.split_whitespace())
            .collect();
        let mut home = Home::with(&packs);
        home.never_ask();
        let (team, compute, credit) = ordering_world(&home, making.asks);
        let model = match making.here {
            Some(server) => {
                server.begins();
                Model::Here(server.clone())
            }
            None => {
                let far = Far::start();
                let at = far.service.address().to_string();
                offers(&home, another_machine(&home, &at));
                Model::Far(far)
            }
        };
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
        let powers = [making.own.as_str(), &making.ordered].join(" ");
        let (resident, known) = resident(&home, &powers, making.dials);
        home.enters(&room, &resident);
        home.grant_of(&resident, &making.own, json!({}));
        for seat in [&resident, &carrier] {
            record("cedar", seat, &room, &home.place);
        }
        holds_turns_to(&home, LONGEST);
        let stops = [ordered, go_on(&home)];

        home.put(&unit_files());
        private(&home.file("home"));
        protected(&home.file("scope.json"), &json!(scope).to_string());
        home.stop();
        let unit = Arc::new(Unit::default());
        let host = Some(served(&home, serves, making.reach, unit.clone()));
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
            check: CHECK.into(),
            unit,
            host,
        };
        let asks = json!({ (text(&credit)): making.asks });
        let here = making.here.is_some();
        seat.ordering(|seat| {
            if here {
                // The installed program links no stand-in: its pack comes in where `serves` serves the vault.
                seat.home.install(text_server::PACK.as_str());
                offers(&seat.home, this_machine(&seat.home));
            }
            seat.home.grant_of(&seat.resident, &making.ordered, asks)
        });
        seat
    }

    /// The Owner holds each turn of the resident's to `deadline_s` seconds from now on; its order and unit take as long as
    /// before.
    pub fn holds_turns_to(&self, deadline_s: u64) {
        holds_turns_to(&self.home, deadline_s);
    }

    /// What `act` does in the world of the lead that orders.
    pub fn ordering<T>(&mut self, act: impl FnOnce(&NativeSeat) -> T) -> T {
        let own = std::mem::replace(&mut self.home.place, json!(self.scope.place));
        let done = act(self);
        self.home.place = own;
        done
    }

    /// One turn of the resident's, which must end whole: it takes its task, looks at each of `looks` (its model's own
    /// answers, a JSON object each), and then plans, edits, checks, hands in and ends. What the ask that follows each look
    /// tells its model.
    pub fn turn(self, looks: &[Value]) -> Vec<String> {
        let mut turn = self.begins();
        let told: Vec<String> = menu(looks)
            .iter()
            .map(|answer| {
                let ask = turn.asked();
                turn.says(&answer.to_string());
                ask.told
            })
            .collect();
        turn.ends();
        told.into_iter().skip(2).take(looks.len()).collect()
    }

    /// The resident is woken for its one task, in an order that its lead approved.
    pub fn begins(self) -> Turn {
        let seats = self.home.seats.clone();
        self.begins_at(&seats)
    }

    /// The same, with its clock told `door` for the seats' door: a stand-in before it ([`crate::between::Between`])
    /// hears every call of the turn's.
    pub fn begins_at(mut self, door: &Path) -> Turn {
        let work = self.ordered(door);
        let order = native_job::order_id_for_ticket(&read(&work.ticket));
        let key = native_job::attempt_key_for(order, 1);
        let mut clock = Clock::start(&self.home, &work.profile);
        clock.until("the order to be bound to its entry", || {
            native_job::read_exchanges(&self.scope, self.scope.lead, key).ok()
        });
        self.ordering(|seat| seat.home.placed(&seat.team, &work.ticket));
        let due = format!("wake not before {}", now_ms() / 1_000);
        let why = "the next wake's reason: the pears";
        let tags = ["wake", "wake-entry:build"];
        self.home.note_by(&self.resident, "plan", &due, why, &tags);
        Turn {
            clock,
            folder: self.scope.scratch.join(key.to_hex()),
            key,
            seat: self,
            work,
            asks: 0,
        }
    }

    /// One small piece of work of the resident's, in an order that its lead has approved, and the profile that binds the
    /// resident's clock to it, at the seats' door `door`.
    fn ordered(&mut self, door: &Path) -> Work {
        let (repo, base) = fixture(&folder(&self.home, "fixture"), &self.check);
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
            "seats": door, "carrier_key": self.carrier.folder,
            "lead_key": self.resident.folder, "new": folder(home, "new"), "entries": [entry],
            "native": {"ticket": bound, "resident": resident, "assignment": assignment},
        });
        let profile = write("profile.json", with(&seats, profile));
        Work {
            task,
            ticket,
            profile,
            repo,
            base,
        }
    }
}

/// The work of one turn: its task at the lead's table, the order's ticket, the profile of the resident's clock, and the
/// worktree it is done in, with the commit it stands on.
struct Work {
    task: Value,
    ticket: Value,
    profile: PathBuf,
    repo: PathBuf,
    base: String,
}

/// What a model answers a menu's asks with in a turn that looks at each of `looks` once the task is taken.
pub fn menu(looks: &[Value]) -> Vec<Value> {
    let claim = [json!({"op": "claim"})];
    let rest = [
        json!({"op": "plan", "text": "Change the one word the check looks for."}),
        json!({"op": "edit", "before": BEFORE, "after": AFTER}),
        json!({"op": "check"}),
        json!({"op": "hand_in", "text": "The pears are green and the check says so."}),
        json!({"op": "end", "text": "Done: the pears are green."}),
    ];
    [&claim[..], looks, &rest[..]].concat()
}

/// A turn of the resident's, while it goes on: the test answers each ask of its model.
pub struct Turn {
    /// Let go before the seat it runs.
    clock: Clock,
    pub seat: NativeSeat,
    work: Work,
    /// The folder of the order's unit, and the attempt it runs.
    folder: PathBuf,
    key: Id,
    asks: usize,
}

/// What a turn that ended whole came to.
pub struct Ended {
    /// How often it asked its model.
    pub asks: usize,
    pub turn: String,
    pub task: String,
    /// The commit that is handed in at the table, and what it changes.
    pub commit: String,
    pub change: String,
    /// The last words of the turn, as the room has them.
    pub said: String,
    /// What the order's unit was handed.
    pub product: Value,
}

impl Turn {
    /// The next ask of the model, once it came.
    pub fn asked(&mut self) -> Ask {
        self.asks += 1;
        let NativeSeat { home, model, .. } = &self.seat;
        until(&mut self.clock, home, "an ask of the model", || {
            model.heard()
        })
    }

    /// What the model says to it.
    pub fn says(&self, words: &str) {
        self.seat.model.says(words);
    }

    /// What a read of the pack `program` shows of the task at its table (`program.landing`, `program.read`), or the word
    /// it is refused with.
    pub fn shown(&mut self, verb: &str) -> Result<Value, String> {
        let task = self.work.task.clone();
        self.seat.ordering(|seat| {
            let ask = json!({"verb": verb, "args": task, "place": seat.home.place});
            let mut answer = seat.home.ask("call", ask);
            match answer["result"]["output"].take() {
                Value::Null => Err(word(&answer).to_owned()),
                shown => Ok(shown),
            }
        })
    }

    /// The turn as the room has it now.
    fn in_the_room(&self) -> Value {
        self.seat.home.turns(&self.seat.room, 1)["turns"][0].take()
    }

    /// What was said in it last.
    pub fn said(&self) -> String {
        said_last(&self.in_the_room())
    }

    /// Waits until the clock says that the turn did not end whole: that line of what it says, with why.
    pub fn did_not_end_whole(&mut self) -> String {
        let log = self.seat.home.file("clock.log");
        let what = "the turn's end, not whole";
        self.clock
            .until_within(Duration::from_secs(LONGEST), what, || {
                let said = fs::read_to_string(&log).expect("what the clock says");
                said.split_inclusive('\n')
                    .find(|line| line.ends_with('\n') && line.contains("did not end whole"))
                    .map(|line| line.trim_end_matches(['\r', '\n']).to_owned())
            })
    }

    /// The Owner stops the order: a word on the wakes of the world of its lead, after the one it was approved under.
    pub fn is_stopped_by_the_owner(&mut self) {
        self.seat.ordering(|seat| {
            seat.home
                .note("observation", "paused", "paused", &["wake-pause"])
        });
    }

    /// The order's unit ends as one whose entry exited does: the word it keeps of its end is `exited`.
    pub fn unit_exits(&self) {
        self.seat.unit.end(self.key, Cause::Exited, Some(0), 1);
    }

    /// Waits until the serving host keeps that the order's unit runs no more, as the turn reads it.
    pub fn unit_is_over(&mut self) {
        let (scope, key) = (&self.seat.scope, self.key);
        self.clock.until("the end of the order's unit", || {
            matches!(native_job::unit_runs(scope, key), Ok(false)).then_some(())
        });
    }

    /// Waits until the clock's journal keeps the end of the turn: that end.
    pub fn kept_end(&mut self) -> Value {
        let home = &self.seat.home;
        let what = "the turn's end in the clock's journal";
        self.clock
            .until_within(Duration::from_secs(LONGEST), what, || end_kept(home))
    }

    /// The host of the clock is stopped as a service manager stops it, and it ended: the line it said of the turn's end,
    /// and the end its journal keeps.
    pub fn host_stops(self) -> (String, Value) {
        let Turn { clock, seat, .. } = self;
        let _ = clock.terminated();
        let said = fs::read_to_string(seat.home.file("clock.log")).expect("what the clock says");
        let line = said.lines().find(|line| line.contains("did not end whole"));
        let line = line.expect("the line of a turn that did not end whole");
        let end = end_kept(&seat.home).expect("the turn's end in the clock's journal");
        (line.to_owned(), end)
    }

    /// Waits until the turn handed its product over, which it does once it ended whole.
    pub fn ends(mut self) -> Ended {
        let product = self.folder.join("handed");
        let product = product.join(text(&self.work.ticket["deliverable"]));
        let there = || fs::read(&product).ok();
        let home = &self.seat.home;
        let product = until(&mut self.clock, home, "what the turn hands over", there);
        let whole = self.in_the_room();
        assert_eq!(whole["end"], "Complete", "{whole}");
        let landing = self.shown("program.landing").expect("a hand-in");
        let commit = text(&landing["head"]).to_owned();
        let Work { repo, base, .. } = &self.work;
        Ended {
            asks: self.asks,
            turn: text(&whole["turn"]).into(),
            task: text(&self.work.task).into(),
            change: git(repo, &["diff", base, &commit]),
            commit,
            said: said_last(&whole),
            product: serde_json::from_slice(&product).expect("a product is JSON"),
        }
    }
}

/// The end that the clock's journal keeps of the first turn it started, once it keeps one.
fn end_kept(home: &Home) -> Option<Value> {
    let start = home.clock_events("start").into_iter().next()?;
    let mut ends = home.clock_events("end").into_iter();
    ends.find(|end| end["session"] == start["session"])
}

fn said_last(turn: &Value) -> String {
    let messages = turn["messages"].as_array().and_then(|said| said.last());
    text(&messages.expect("words of the turn")["text"]).to_owned()
}

/// Waits until `there` gives a value, for as long as the clock is at the turn.
fn until<T>(clock: &mut Clock, home: &Home, what: &str, mut there: impl FnMut() -> Option<T>) -> T {
    let log = home.file("clock.log");
    clock.until_within(Duration::from_secs(LONGEST), what, || {
        let said = fs::read_to_string(&log).expect("what the clock says");
        assert!(!said.contains("did not end whole"), "the turn is over");
        there()
    })
}

/// The world of the lead that orders: its team, this machine's jobs, and the Owner's limits of them and of the `asks`
/// of a model. The team, and the lines of the compute and of the asks.
fn ordering_world(home: &Home, asks: u64) -> (Team, Value, Value) {
    let compute = home.opens_line("ComputeSeconds", "second", COMPUTE);
    let credit = home.opens_line("Credit", "plan.ask", asks);
    let team = home.team("pine", json!({ (text(&compute)): COMPUTE }));
    home.carries(&team.room, &team.lead, &[]);
    home.plans();
    let often = Trigger::Every {
        period_ms: LOOKS_MS,
        first: None,
    };
    home.runs_jobs(&often, &often);

    let limits = [
        (["linux-scope", "ComputeSeconds", "second"], COMPUTE),
        (["prov-alpha", "Credit", "plan.ask"], asks),
    ];
    let limits = limits.map(|(line, cap)| home.limit_on(line, None, cap));
    home.sign("home-policy", limits.into());
    (team, compute, credit)
}

/// The one model there is, on a plan of this `provider`'s.
fn offers(home: &Home, provider: Value) {
    let window = json!({"context_tokens": 200_000, "abilities": ["Streaming"]});
    home.offers_with("alpha", "Plan", provider, window);
    home.house_order(&["alpha"]);
    home.owner("model.here.report", Value::Null);
}

/// The Owner's login of the model's account at `host`, for the pack that serves it.
fn login(home: &Home, host: &str, purpose: &str) -> Value {
    let account = id("the model's account");
    let login = home.keeps_login(account, host, purpose, false, "made-up-model-key");
    json!({"login": login, "account": account})
}

/// A provider at `model`, asked over the network.
fn another_machine(home: &Home, model: &str) -> Value {
    let login = login(home, model, "wire_chat.serve");
    let server = json!({"url": format!("http://{model}/team/v1"), "transport": "sse"});
    home.set(
        "wire_chat.servers",
        tagged(&json!({ "prov-alpha": with(&server, login.clone()) })),
    );
    json!({
        "locality": "OwnServer", "host": model, "base_path": "/team/v1", "login": login,
        "sends_output_cap": true,
    })
}

/// The provider that this machine is itself, by [`text_server`].
fn this_machine(home: &Home) -> Value {
    json!({
        "filler": text_server::PACK, "locality": "OnDevice", "host": null, "base_path": "",
        "login": login(home, "this-machine.invalid", "text-server.serve"),
        "codecs": {"Generate": "local"}, "sends_output_cap": true,
    })
}

/// The Owner holds each turn of a lead of the home's world to `deadline_s` seconds, and lets it be woken once a second
/// and sixteen times an hour.
fn holds_turns_to(home: &Home, deadline_s: u64) {
    let limits = json!({"gap_s": 1, "per_hour": 16, "deadline_s": deadline_s});
    let clocks = json!({ (text(&home.place["world"])): limits });
    home.set("talk.wake.clock", tagged(&clocks));
}

/// The Owner lets the wakes of the home's world go on: the place, and the note that says so.
fn go_on(home: &Home) -> Value {
    let word = home.note("observation", "resumed", "resumed", &["wake-pause"]);
    json!([home.place, word["note"]])
}

/// A resident of the home's world, made from a definition that is bound to these powers and turns these dials
/// ([`Home::resident`]).
fn resident(home: &Home, powers: &str, dials: &[(&str, &str)]) -> (Seat, Value) {
    let powers: BTreeSet<&str> = powers.split_whitespace().collect();
    let turned = |(key, word): &(&str, &str)| json!({"key": key, "value": {"Text": word}});
    let dials: Vec<Value> = dials.iter().map(turned).collect();
    let fields = json!({
        "name": "Cedar", "description": "a builder of one task at a time",
        "instructions": "You build what the task's brief asks, no more.", "skills": [],
        "connectors": [], "models": [MODEL], "voice": null, "persona_hole": null,
        "seat": "loop", "dials": dials,
        "bound": {"verbs": powers, "places": [], "propose_only": false},
    });
    home.resident("lead-cedar", fields)
}

/// What this process says on its standard error goes to `file` from now on. A host that runs in a test's process says
/// its log there, as every other host does, and breaks no line that the test's run prints. A run that is to show all
/// that is said (`--nocapture`) shows it.
// The standard library puts no file in the place of an open one; one call of the C library's does.
#[allow(unsafe_code)]
fn says_into(file: &Path) {
    unsafe extern "C" {
        fn dup2(from: i32, to: i32) -> i32;
    }
    if std::env::args().any(|arg| arg == "--nocapture") {
        return;
    }
    let file = fs::File::create(file).expect("a file for what it says");
    // SAFETY: `file` is open, and takes the place of the standard error in one step.
    assert_eq!(unsafe { dup2(file.as_raw_fd(), 2) }, 2);
}

/// `serves` on the home's vault behind its two doors, with its local scope, led to each name of `reach`, its units shown
/// by `unit`.
fn served(
    home: &Home,
    serves: Serves,
    reach: &[(&str, &Service)],
    unit: Arc<Unit>,
) -> JoinHandle<ExitCode> {
    says_into(&home.file("host.log"));
    let plain = |path: PathBuf| path.to_str().expect("a plain path").to_owned();
    let vault = [home.machine.data(), home.machine.keys()].map(plain);
    let (seats, scope) = (plain(home.seats.clone()), plain(home.file("scope.json")));
    let mut flags = vec!["--seats".to_owned(), seats, "--local-scope".into(), scope];
    for (name, stand_in) in reach {
        flags.extend(["--reach".into(), format!("{name}={}", stand_in.address())]);
    }
    let units = Units {
        backend: unit,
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

/// A repository in `root` with the file to change and this check of it, and a worktree of it on a branch of its own: the
/// worktree, and the commit it stands on.
fn fixture(root: &Path, check: &str) -> (PathBuf, String) {
    let (main, work) = (root.join("main"), root.join("work"));
    fs::create_dir_all(main.join("src")).expect("the repository's folder");
    fs::write(main.join(FILE), format!("{BEFORE}\n")).expect("the file to change");
    fs::write(main.join("check.sh"), check).expect("its check");
    let git = |args: &[&str]| git(&main, args);
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "base"]);
    let at = work.to_str().expect("a plain path");
    git(&["worktree", "add", "-q", "-b", BRANCH, at]);
    let base = git(&["rev-parse", "HEAD"]);
    (work, base)
}

/// What git says in this folder.
fn git(folder: &Path, args: &[&str]) -> String {
    let mut git = Command::new("git");
    git.env_clear().env("PATH", "/usr/bin:/bin");
    git.current_dir(folder);
    git.args(["-c", "user.name=F", "-c", "user.email=f@example.invalid"]);
    said(output_of(git.args(args))).trim_end().to_owned()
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
