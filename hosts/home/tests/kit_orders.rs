//! The shipped orders kit shares one slot between two lanes. The issuer has no job powers.
//! Only the lead can authorize, only the carrier can redeem. The real local scope uses an
//! inert unit backend, so no worker is started.

use core_pack_api::base::{fingerprint::file_hash, hex, register::Name};
use core_pack_api::decls::{
    grant::{Holder, pack_holder},
    schedule::Trigger,
};
use core_pack_api::rows::scope::Place;
use host_home::linked::linked;
use host_job_unit::Cause;
use host_node::detached::{Completion, Product};
use host_node::{
    Opening, door,
    outside::local_scope::{self, LocalScope},
    program::network_of,
};
use pack_tasks::forms::CreateArgs;
use proofs_host::native::StandInDoor;
use proofs_host::program::{Home, Seat, now_ms, program, read, tagged, text, wait_within, with};
#[cfg(target_os = "linux")]
use proofs_host::seats::clock::Clock;
use proofs_host::seats::{self, CARRIER, Team, Unit};
use proofs_outside_service::{Answer, Route, Service};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs::{self, File, Permissions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

const PATIENCE: Duration = Duration::from_secs(300);
const SETTLED: Duration = Duration::from_secs(600);
const LINE_SECONDS: u64 = 1_000_000;
const EARLY: &str = "credit-early";
const LATE: &str = "credit-late";
const FRESH: &str = "credit-fresh";
const CASH: &str = "review-cash";
const PLAN: &str = "worker-plan";
const PACK: &str = "What the pool does when a credit runs out.\nOne page, no links, no commands.\n";
const FOUND: &str = "What the job found.\n";

fn until<T>(what: &str, seen: impl FnMut() -> Option<T>) -> T {
    wait_within(PATIENCE, what, seen)
}

fn put(path: &Path, bytes: &[u8], ago: Duration) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut file = File::create(path).unwrap();
    file.write_all(bytes).unwrap();
    file.set_modified(SystemTime::now() - ago).unwrap();
}

fn script(path: &Path, lines: &str) {
    put(path, format!("#!/bin/sh\n{lines}\n").as_bytes(), SETTLED);
    fs::set_permissions(path, Permissions::from_mode(0o700)).unwrap();
}

fn fed(command: &mut Command, words: &Value) -> Child {
    let piped = command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut run = piped.stderr(Stdio::piped()).spawn().unwrap();
    write!(run.stdin.take().unwrap(), "{words}").unwrap();
    run
}

struct Lane {
    name: &'static str,
    place: Value,
    team: Team,
}

struct Lab {
    home: Home,
    host: RefCell<Option<JoinHandle<()>>>,
    scope: LocalScope,
    issuer: Seat,
    oak: Lane,
    elm: Lane,
    unit: Arc<Unit>,
    bank: Service,
    helpers: RefCell<Value>,
    off: Cell<bool>,
    credits: RefCell<Vec<(&'static str, u64)>>,
    start: u64,
    told: RefCell<String>,
}

const LEAD: &str = "\
    memory.read model.offers tasks.get tasks.brief tasks.dispatch notes.create gpu.workload.pin \
    gpu.order.authorize gpu.order.read gpu.order.by_key gpu.order.bound gpu.order.for_ticket \
    gpu.order.cancel gpu.output.read gpu.order.status gpu.result.read gpu.report.page gpu.report.ack \
    talk.turn.post talk.read.room talk.read.turn setting.read";
const ISSUER: &str = "\
    memory.read notes.list notes.brief.view notes.create notes.edit model.offers setting.read";

impl Drop for Lab {
    fn drop(&mut self) {
        self.close();
    }
}

impl Lab {
    fn new() -> Self {
        let mut home = Home::of_its_own(&[
            "talk",
            "notes",
            "tasks",
            "model",
            "wire_chat",
            "budget",
            "linux-scope",
            "gpu",
        ]);
        for folder in ["state", "scope-state", "scratch", "kit"] {
            let dir = home.file(folder);
            fs::create_dir(&dir).unwrap();
            fs::set_permissions(dir, Permissions::from_mode(0o700)).unwrap();
        }
        put(&home.file("inputs/bin/worker"), b"#!/bin/sh\n", SETTLED);
        put(
            &home.file("inputs/bin/reviewer"),
            b"#!/bin/sh\n#\n",
            SETTLED,
        );
        let bank = Service::start(vec![Route::new("POST", "/v1/chat/completions", |_| {
            Answer::new(402, r#"{"error":{"message":"Payment required: top up"}}"#)
        })]);
        let world = |name| json!(Place::whole_world(seats::id(name)));
        home.place = world("oak");
        home.never_ask();
        let carrier = home.seat("carrier-oak");
        let issuer = home.seat("issuer");
        let machine = home.machine_id();
        let mut lane = |name: &'static str| {
            home.place = world(name);
            let lead = home.seat(&format!("lead-{name}"));
            let room = home.room(&[&lead, &carrier]);
            let line = home.opens_line("ComputeSeconds", "second", LINE_SECONDS);
            let limits = [None, Some(&lead)].map(|person| {
                home.limit_on(
                    ["linux-scope", "ComputeSeconds", "second"],
                    person,
                    LINE_SECONDS,
                )
            });
            home.machine.at(now_ms());
            home.sign("home-policy", limits.into());
            home.member(&lead);
            let grant = home.grant_of(&lead, LEAD, json!({(text(&line)): LINE_SECONDS}));
            home.grant_of(&carrier, CARRIER, json!({}));
            home.grant_of(&issuer, ISSUER, json!({}));
            home.give(
                json!(pack_holder(&pack_gpu_jobs::PACK)),
                &["tasks.get", "tasks.brief", "memory.read", "model.offers"],
            );
            home.give(
                json!(Holder::machine(machine)),
                &[
                    "gpu.result.observe",
                    "gpu.result.finish",
                    "gpu.report.intake",
                ],
            );
            catalogue(&home);
            let team = Team {
                lead,
                carrier: carrier.clone(),
                room,
                grant,
            };
            (
                Lane {
                    name,
                    place: home.place.clone(),
                    team,
                },
                line,
            )
        };
        let (oak, line) = lane("oak");
        let (elm, _) = lane("elm");
        home.place = oak.place.clone();

        // SC17 rechecks the sources read by the replay, including vault settings and Elm's
        // room and catalogue. Only Oak replays. Job and note powers stay in the lead's lane.
        let settings = core_setting::store_place(&core_setting::SettingPlace::Vault);
        for at in [&json!(settings), &elm.place] {
            home.give_at(
                at,
                oak.team.lead.holder(),
                &["memory.read"],
                json!("Ordinary"),
            );
        }
        home.set(
            "model.roles",
            tagged(&json!({
                "build.hard":[PLAN], "review.medium":[CASH,FRESH,LATE,EARLY]
            })),
        );
        home.set(
            "wire_chat.own_server",
            json!({"Text":bank.address().to_string()}),
        );
        home.set_machine("gpu.scope.filled_by", json!({"Text":"linux-scope"}));
        home.set_machine("gpu.machine.execution", json!({"Name":"on"}));
        let fast = Trigger::Every {
            period_ms: 200,
            first: None,
        }
        .to_value();
        for key in ["gpu.loop.place_every", "gpu.loop.serve_every"] {
            home.set(key, json!(fast));
        }
        home.set("gpu.offer.stale_after_ms", json!({"Int":6_000}));
        home.carries(&oak.team.room, &oak.team.lead, &[]);
        home.wake_limits_with_deadline(1, 16, 120);
        home.wakes("resumed");
        home.stop();

        let scope = LocalScope {
            machine,
            place: read(&oak.place),
            room: read(&oak.team.room),
            lead: read(&oak.team.lead.id),
            mirror: home.file("inputs"),
            state: home.file("scope-state"),
            scratch: home.file("scratch"),
            account: "helpers".into(),
            line: read(&line),
            unit: Name::new("second"),
        };
        let lab = Self {
            home,
            scope,
            host: RefCell::default(),
            issuer,
            oak,
            elm,
            unit: Arc::default(),
            bank,
            helpers: RefCell::default(),
            off: Cell::new(false),
            credits: RefCell::new(vec![(LATE, 3), (EARLY, 2)]),
            start: now_ms(),
            told: RefCell::default(),
        };
        lab.restart();
        lab.house(json!({"intake_min":0,"pool_slots":1}));
        lab
    }

    fn close(&self) {
        if let Some(host) = self.host.take() {
            let _ = door::ask(&self.home.door, "stop", &json!({}));
            let result = host.join();
            if !thread::panicking() {
                result.unwrap();
            }
        }
    }

    fn restart(&self) {
        self.close();
        let packs = linked();
        let machine = &self.home.machine;
        let mut opening = Opening::on_this_machine(machine.data(), machine.keys());
        let bank = self.bank.address();
        opening.network = network_of(
            &packs.compiled,
            &[(bank.to_string(), bank)],
            Duration::from_secs(10),
            1 << 20,
        );
        opening.compiled = packs.compiled;
        opening.bodies = packs.bodies;
        opening.forms = packs.forms;
        local_scope::install(&mut opening, self.scope.clone(), self.unit.clone()).unwrap();
        let mut host = proofs_host::open(opening);
        let (owner, seats) = (self.home.door.clone(), self.home.seats.clone());
        self.host.replace(Some(thread::spawn(move || {
            host.serve_with_seats(&owner, Some(&seats)).unwrap()
        })));
        until("the doors", || {
            assert!(!self.host.borrow().as_ref().unwrap().is_finished());
            [&self.home.door, &self.home.seats]
                .into_iter()
                .all(|door| UnixStream::connect(door).is_ok())
                .then_some(())
        })
    }

    fn input(&self, name: &str, bytes: &[u8], age: Duration) {
        put(&self.scope.mirror.join(name), bytes, age);
    }

    fn hand_in(&self, input: &str, ticket: &Value, product: Product, offer: &str, verdict: &str) {
        let plan = until(input, || {
            self.unit.launches().into_iter().find(|plan| {
                plan.request
                    .inputs
                    .iter()
                    .any(|(name, _)| name == Path::new(input))
            })
        });
        let name = if product == Product::Review {
            "REVIEW"
        } else {
            "RESULT"
        };
        let complete = json!(Completion {
            ticket: read(ticket),
            product,
            digest: file_hash(FOUND.as_bytes()),
            reported_model: format!("{}@rev-1", model_of(offer)),
        })
        .to_string();
        fs::create_dir_all(&plan.request.scratch).unwrap();
        for (file, contents) in [(name, FOUND), ("VERDICT", verdict), ("COMPLETE", &complete)] {
            fs::write(plan.request.scratch.join(file), contents).unwrap();
        }
        until("the end of the billed interval", || {
            (now_ms() > plan.start.0 + 200).then_some(())
        });
        self.unit.end(plan.request.key, Cause::Exited, Some(0), 200);
    }

    fn house(&self, change: Value) {
        let mut defaults =
            self.home.owner("setting.read", json!("talk.lead.defaults"))["value"].take();
        let helpers = &mut defaults["Map"]["helpers"];
        let plain = with(&proofs_host::program::plain(helpers), change);
        *helpers = tagged(&plain);
        self.helpers.replace(plain);
        self.home.set("talk.lead.defaults", defaults);
        let places: BTreeMap<_, _> = [&self.oak, &self.elm]
            .map(|lane| {
                let entry = json!({
                    "room": lane.team.room, "lead": lane.team.lead.id, "orders": !self.off.get()
                });
                (text(&lane.place["world"]), entry)
            })
            .into();
        self.home.set("talk.lead.places", tagged(&json!(places)));
    }

    fn switch(&self, on: bool) {
        self.off.set(!on);
        self.house(json!({}));
    }

    fn profile(&self) -> PathBuf {
        let root = self.home.machine.folder();
        let lane = |lane: &Lane, astra: Value, fable: Value| {
            json!({"aliases": [format!("{}-tree", lane.name)], "place": lane.place,
                "room": lane.team.room, "lead": lane.team.lead.id, "carrier": lane.team.carrier.id,
                "grant": lane.team.grant, "machine": self.scope.machine, "inputs": root.join("inputs"),
                "roots": ["notes", "src/pool"], "astra": astra, "fable": fable})
        };
        let worker = |role: &str, entry: &str| {
            let bytes = fs::read(root.join("inputs").join(entry)).unwrap();
            json!({"roles": [role], "entry": entry, "pin": hex::encode(&file_hash(&bytes)),
                "threads": 2, "memory_mib": 64, "disk_mib": 128, "tasks": 16, "grace_ms": 1_000})
        };
        let until = |hours: u64| self.start + hours * 3_600_000;
        let credits = self.credits.borrow();
        let credits = credits
            .iter()
            .map(|(offer, hours)| json!({"offer": offer, "until": until(*hours)}));
        let profile = json!({
            "issuer": self.issuer.id,
            "state": root.join("state"),
            "lanes": {
                "oak": lane(&self.oak, json!({"parallel": 1, "day": 20}), json!({"day": 2})),
                "elm": lane(&self.elm, json!({"parallel": 1, "day": 20}), Value::Null),
            },
            "workers": {
                "astra": worker("build", "bin/worker"),
                "fable": worker("review", "bin/reviewer"),
            },
            "credits": credits.collect::<Vec<_>>(),
        });
        let file = root.join("kit/profile.json");
        fs::write(&file, profile.to_string()).unwrap();
        file
    }

    fn frame(&self, lane: &Lane, op: &str, input: Value) -> Value {
        json!({"vault": self.home.status["vault"], "place": lane.place, "room": lane.team.room,
            "lead": lane.team.lead.id, "phase": op, "source": "ORDERS",
            "revision": door::fresh_name(),
            "settings": {"helpers": *self.helpers.borrow()}, "input": input})
    }

    fn start(&self, seat: &Seat, op: &str, frame: &Value, env: &[(&str, PathBuf)]) -> Child {
        let mut run = Command::new("/usr/bin/python3");
        run.arg("-I")
            .arg(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../tools/house/kit/orders.py")
                    .canonicalize()
                    .unwrap(),
            )
            .arg(op)
            .current_dir("/");
        run.env_clear()
            .env("ONEIRON_PROGRAM", program())
            .env("ONEIRON_DOOR", &self.home.seats)
            .env("ONEIRON_AS", &seat.folder)
            .env("ONEIRON_KIT_PROFILE", self.profile())
            .envs(env.iter().cloned());
        fed(&mut run, frame)
    }

    fn finish(&self, op: &str, run: Child) -> (i32, Value) {
        let out = run.wait_with_output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        let reply: Value = serde_json::from_str(&text).unwrap();
        *self.told.borrow_mut() += &text;
        let code = match (op, reply["state"].as_str().unwrap()) {
            ("request" | "read", "refused") => 2,
            ("request" | "read", "waiting" | "unknown") => 75,
            _ => 0,
        };
        assert_eq!(
            (out.status.code(), out.stderr.len()),
            (Some(code), 0),
            "{reply}"
        );
        (code, reply)
    }

    fn launch(
        &self,
        seat: &Seat,
        op: &str,
        frame: &Value,
        env: &[(&str, PathBuf)],
    ) -> (i32, Value) {
        self.finish(op, self.start(seat, op, frame, env))
    }

    fn run(&self, seat: &Seat, lane: &Lane, op: &str, input: Value) -> (i32, Value) {
        self.launch(seat, op, &self.frame(lane, op, input), &[])
    }

    fn task(&self, lane: &Lane, line: &str) -> Value {
        let mut create = CreateArgs::line(line);
        create.brief.objective = format!("{line}, with the files the order names");
        let made = self
            .home
            .owner_at(&lane.place, "tasks.create", json!(create));
        let task = made["task"].clone();
        let gives = json!({"gives": [{"task": task, "to": lane.team.carrier.id}]});
        self.done(lane, "tasks.dispatch", gives);
        task
    }

    fn done(&self, lane: &Lane, verb: &str, args: Value) -> Value {
        proofs_host::program::output(self.home.call_as(&lane.team.lead, &lane.place, verb, args))
    }

    fn spend(&self, offer: &str) {
        let place = &self.oak.place;
        let bank = self.bank.address().to_string();
        self.home
            .owner_at(place, "model.provider.put", provider(offer, Some(&bank)));
        let ping = json!({"role": "User",
            "parts": [{"Text": {"text": "ping", "signature": null}}]});
        let call = json!({"offer": offer, "kind": "Generate", "ends_when_held": false, "call": {
            "bind": {"Role": "review.medium"}, "tools": [], "params": {}, "schema": null,
            "messages": [ping], "deadline": null, "nobody_waits": false, "voice": null}});
        let asked = json!({"verb": "model.attempt.free", "args": call, "place": place,
            "call": door::fresh_name()});
        let reply = until("the bank's answer", || {
            let reply = self.home.ask("call", asked.clone());
            (reply["result"]["answer"] != "held").then_some(reply)
        });
        let spent = &reply["result"]["output"]["answer"]["Failed"]["spent"];
        assert_eq!(spent, "Credit", "{reply}");
        self.home
            .owner_at(place, "model.provider.put", provider(offer, None));
    }
}

fn provider(offer: &str, bank: Option<&str>) -> Value {
    let login = json!({"login": seats::id(&format!("login-{offer}")),
        "account": seats::id(&format!("account-{offer}"))});
    let away = format!("{offer}.invalid");
    json!({"name": format!("of-{offer}"), "filler": "wire_chat",
        "locality": if bank.is_some() { "OwnServer" } else { "ThirdParty" },
        "host": bank.unwrap_or(&away), "base_path": "/v1",
        "login": if bank.is_some() { Value::Null } else { login },
        "codecs": {"Generate": "openai.chat"}, "requests_a_minute": 0,
        "cache": {"warm_secs": 0, "long_warm_secs": 0, "blocks": 0},
        "prepaid": offer != CASH, "sends_output_cap": false, "max_output_tokens": 0})
}

fn model_of(offer: &str) -> &'static str {
    match offer {
        EARLY => "fam/cedar-1",
        LATE => "fam/birch-1",
        FRESH => "fam/linden-1",
        CASH => "fam/gold-1",
        _ => "fam/maple-1",
    }
}

fn catalogue(home: &Home) {
    for offer in [EARLY, LATE, FRESH, CASH, PLAN] {
        let model = model_of(offer);
        home.owner("model.provider.put", provider(offer, None));
        let price = if offer == CASH { 10 } else { 0 };
        home.owner(
            "model.model.put",
            json!({"id": model, "kinds": ["Generate"], "takes_images": false, "takes_audio": false,
                "context_tokens": 32_768, "max_output_tokens": 4_096,
                "prices": {"input": price, "output": price, "cache_read": 0, "cache_write": 0,
                    "image": 0, "audio_in_second": 0, "audio_out_second": 0},
                "descriptions": [model, "", "", ""], "scores": [], "retires_at": null,
                "abilities": []}),
        );
        home.owner(
            "model.offer.put",
            json!({"name": offer, "model": model, "provider": format!("of-{offer}"),
                "wire_model": offer, "kinds": ["Generate"],
                "paid": if offer == CASH { "Use" } else { "Plan" }}),
        );
    }
}

fn line<'a>(reply: &'a Value, id: &str) -> &'a Value {
    let refs = reply["refs"].as_array().unwrap();
    let found = refs.iter().find(|line| line["id"] == id);
    found.unwrap_or_else(|| panic!("no {id} in {reply}"))
}

fn stands(line: &Value) -> (&str, &str) {
    (text(&line["status"]), text(&line["reason"]))
}

fn given(pass: &Value) -> Vec<&str> {
    let lines = pass["refs"].as_array().unwrap().iter();
    let given = lines.filter(|line| line["status"] == "accepted");
    given.map(|line| text(&line["id"])).collect()
}

impl Lab {
    fn pass(&self) -> Value {
        self.run(&self.issuer, &self.oak, "tick", json!({})).1
    }

    fn step(&self, lane: &Lane) -> Value {
        self.run(&lane.team.lead, lane, "tick", json!({})).1
    }

    fn request(&self, lane: &Lane, order: &Value) -> (i32, Value) {
        self.run(&lane.team.lead, lane, "request", json!({"order": order}))
    }

    fn list(&self, lane: &Lane, orders: &[&Value]) -> Value {
        self.run(&lane.team.lead, lane, "after", json!({"orders": orders}))
            .1
    }

    fn poll(&self, lane: &Lane, id: &str) -> (i32, Value) {
        let (code, reply) = self.run(
            &lane.team.lead,
            lane,
            "read",
            json!({"lane": lane.name, "id": id}),
        );
        (code, line(&reply, id).clone())
    }

    fn notes(&self, lane: &Lane, form: &str) -> Vec<Value> {
        let tag = format!("orders-form-{form}");
        let asked = json!({"kind": null, "tag": tag, "about": null, "count": null});
        let mut notes: Vec<Value> = read(&self.done(lane, "notes.list", asked));
        notes.sort_by_key(|note| (note["written"].as_u64(), note["note"].to_string()));
        notes
    }

    fn text(&self, lane: &Lane, note: &Value) -> String {
        let seen = self.done(lane, "notes.brief.view", json!({"note": note["note"]}));
        seen["text"].as_str().unwrap().into()
    }

    fn words(&self, lane: &Lane, note: &Value) -> Value {
        serde_json::from_str(&self.text(lane, note)).unwrap()
    }

    fn held(&self, lane: &Lane) -> usize {
        let outcomes = self.notes(lane, "outcome");
        let mut slots = self.notes(lane, "release");
        slots.retain(|slot| {
            outcomes
                .iter()
                .all(|outcome| outcome["about"][1] != slot["note"])
        });
        slots.len()
    }

    fn ticket(&self, lane: &Lane, ticket: &Value) -> Value {
        self.done(lane, "gpu.order.for_ticket", ticket.clone())
    }

    fn dispatch(&self, lane: &Lane, id: &str) -> Value {
        let title = format!("Helper ticket for {}/{id}", lane.name);
        let mut plans = self.notes(lane, "plan").into_iter();
        let plan = plans.rfind(|note| note["title"] == title).unwrap();
        let mut handles = self.notes(lane, "job").into_iter();
        let handle = handles.find(|note| note["about"] == plan["about"]).unwrap();
        let mut words = self.words(lane, &plan)["dispatch"].take();
        words["target"]["request"] = handle["note"].clone();
        words["order"]["output_to"] = handle["note"].clone();
        words
    }

    fn authorize(&self, seat: &Seat, lane: &Lane, words: &Value) -> (i32, Value) {
        let mut cli = self.home.program();
        cli.env(door::DOOR_VAR, &self.home.seats)
            .arg("--as")
            .arg(&seat.folder)
            .args(["job", "authorize", "--args-stdin", "--place"])
            .arg(lane.place.to_string());
        let out = proofs_host::program::fed(&mut cli, words.to_string().as_bytes());
        (
            out.status.code().unwrap(),
            serde_json::from_slice(&out.stdout).unwrap(),
        )
    }

    fn redeem<const N: usize>(&self, _names: [&str; N], tickets: [&Value; N]) -> [Value; N] {
        let team = &self.oak.team;
        let profile = self.home.profile(team, "cat >/dev/null\necho Read.", &[]);
        #[cfg(target_os = "macos")]
        {
            crate::home::house_clock_refused(&self.home, team, &profile);
            for (name, ticket) in _names.into_iter().zip(tickets) {
                assert!(self.ticket(&self.oak, ticket)["order"].is_null());
                let request = self.dispatch(&self.oak, name)["target"]["request"].take();
                let args = json!({"ticket":ticket,"request":request,"expected":null});
                self.home.by(&team.carrier, "gpu.order.place_bound", args);
            }
        }
        #[cfg(target_os = "linux")]
        let clock = Clock::start(&self.home, &profile);
        let orders = tickets.map(|ticket| {
            until("the carrier to place a job", || {
                let mut told = self.ticket(&self.oak, ticket);
                told["order"].is_string().then(|| told["order"].take())
            })
        });
        #[cfg(target_os = "linux")]
        clock.stop();
        orders
    }

    fn over(&self, order: &Value) {
        until("the job to end", || {
            let asked = json!({"order": order});
            let seen = self.done(&self.oak, "gpu.result.read", asked);
            let given_up = seen["order"]["state"]["state"] == "GivenUp";
            (given_up || seen["result"].is_object()).then_some(())
        });
    }

    fn work(&self, lane: &Lane, id: &str, input: &str) -> Value {
        self.input(input, id.as_bytes(), SETTLED);
        let ran = self.home.file("ran");
        let ran = ran.display();
        let brief = format!(
            "Say what {input} holds.\n$(touch {ran}) `touch {ran}`; touch {ran} # \"done\""
        );
        json!({"lane": lane.name, "id": id, "helper": "astra",
            "need": format!("The pool's rule, for {id}"), "type": "result", "difficulty": "hard",
            "row": self.task(lane, id), "inputs": [input], "brief": brief, "deadline": 60,
            "effort": "high", "role": "build", "route": PLAN, "roots": ["notes/pool"]})
    }

    fn review(&self, id: &str, pack: &str) -> Value {
        json!({"lane": "oak", "id": id, "helper": "fable",
            "need": "A second look at the pool's rule", "type": "review", "difficulty": "medium",
            "row": self.task(&self.oak, id), "inputs": [pack],
            "brief": "Say where the rule is wrong, and on which line."})
    }
}

fn basis(count: usize, helper: &str, offer: &str, cost: &str) -> Value {
    json!({"count": count, "helper": helper, "model": model_of(offer), "cost": cost})
}

fn both_doors_file_one_request(lab: &Lab, first: &Value, second: &Value) {
    let oak = &lab.oak;
    let (code, reply) = lab.request(oak, first);
    let filed = line(&reply, "oak-1");
    assert_eq!((code, stands(filed)), (75, ("waiting", "queued")));
    assert_eq!(filed["why"], "It is filed and waits for its slot.");
    assert_eq!(
        reply["refs"][0],
        json!({"basis": [basis(1, "astra", PLAN, "plan")]})
    );

    let request = &lab.notes(oak, "request")[0];
    assert_eq!(request["note"], filed["request"]);
    assert_eq!(request["writer"], oak.team.lead.id);
    let words = lab.words(oak, request);
    assert_eq!(words["order"], *first);
    let pin = hex::encode(&file_hash(b"oak-1"));
    assert_eq!(words["inputs"], json!([["data/one.txt", pin]]));

    let but = |order: &Value, id: &str, field: &str, value: Value| {
        with(order, json!({"id":id, (field):value}))
    };
    let reply = lab.list(
        oak,
        &[
            &but(first, "oak-1", "lane", json!("oak-tree")),
            second,
            &but(first, "elsewhere", "lane", json!("elm")),
            &but(first, "roots", "roots", json!(["notes/../keys"])),
            &but(first, "inputs", "inputs", json!(["../clock.json"])),
            &but(first, "order", "deadline", json!("soon")),
        ],
    );
    assert_eq!(line(&reply, "oak-1")["request"], filed["request"]);
    assert_eq!(stands(line(&reply, "oak-2")), ("waiting", "queued"));
    assert_eq!(
        reply["refs"][0],
        json!({"basis": [basis(2, "astra", PLAN, "plan")]})
    );
    assert_eq!(
        stands(line(&reply, "elsewhere")),
        ("refused", "lane_unknown")
    );
    for reason in ["roots", "inputs", "order"] {
        assert_eq!(stands(line(&reply, reason)), ("refused", reason));
    }

    let requests = lab.notes(oak, "request");
    assert_eq!(requests.len(), 2);
    let changed = but(first, "oak-1", "brief", json!("Do something else."));
    let (code, reply) = lab.request(oak, &changed);
    assert_eq!(
        (code, stands(line(&reply, "oak-1"))),
        (2, ("refused", "changed"))
    );
    let third = but(first, "oak-3", "brief", json!("Do this for me."));
    for seat in [&lab.issuer, &lab.elm.team.lead] {
        let (code, reply) = lab.run(seat, oak, "request", json!({"order": third}));
        assert_eq!((code, &reply["refs"]), (2, &json!([])), "{reply}");
    }
    assert_eq!(lab.notes(oak, "request"), requests);

    // A program that is only named is never searched for, on the path or by its old name.
    let other = lab.home.file("other/oneiron");
    script(&other, &format!("touch {}", lab.home.file("ran").display()));
    let path = format!("{}:/usr/bin:/bin", other.parent().unwrap().display());
    let env = [
        ("ONEIRON_PROGRAM", "oneiron".into()),
        ("PATH", path.into()),
        ("ONEIRON_BIN", other),
    ];
    let frame = lab.frame(oak, "request", json!({"order": third}));
    let (code, reply) = lab.launch(&oak.team.lead, "request", &frame, &env);
    assert_eq!((code, &reply["reason"]), (2, &json!("launch")));
}

fn two_contenders_for_one_slot(lab: &Lab) {
    let pass = lab.pass();
    assert_eq!(given(&pass), ["oak-1"]);
    assert_eq!(stands(line(&pass, "oak-2")), ("waiting", "pool_full"));
    let (code, seen) = lab.poll(&lab.elm, "elm-1");
    assert_eq!((code, stands(&seen)), (75, ("waiting", "pool_full")));
    assert_eq!(seen["why"], "Every helper slot is in use.");

    let slots = lab.notes(&lab.oak, "release");
    assert_eq!(
        (slots.len(), &slots[0]["writer"]),
        (1, &json!(lab.issuer.id))
    );
    let slot = lab.words(&lab.oak, &slots[0]);
    assert_eq!(
        (slot["waited_s"].is_u64(), &slot["borrowed"]),
        (true, &json!(false)),
        "{slot}"
    );
}

fn one_frozen_ticket(lab: &Lab, first: &Value, second: &Value) -> Value {
    let oak = &lab.oak;
    let step = lab.step(oak);
    let filed = line(&step, "oak-1");
    assert_eq!(stands(filed), ("authorised", "authorised"));
    let ticket = &filed["ticket"];
    let told = lab.ticket(oak, ticket);
    assert_eq!(
        (told["authorised_at"].is_u64(), &told["order"]),
        (true, &Value::Null)
    );

    let words = lab.dispatch(oak, "oak-1");
    for seat in [&lab.issuer, &lab.oak.team.carrier] {
        assert_eq!(lab.authorize(seat, oak, &words), (1, json!("Denied")));
    }
    let (code, frozen) = lab.authorize(&oak.team.lead, oak, &words);
    assert_eq!((code, &frozen["ticket"]), (0, ticket), "{frozen}");
    assert_eq!(frozen["need"], first["need"]);
    assert!(text(&frozen["prompt"]).starts_with(text(&first["brief"])));
    assert_eq!(
        frozen["inputs"],
        json!([["data/one.txt", file_hash(b"oak-1")]])
    );
    assert_eq!(frozen["model"], model_of(PLAN));
    assert_eq!(frozen["recipient"], oak.team.lead.id);
    assert!(text(&frozen["rule"]).starts_with("plan-v1:"));

    let reply = lab.list(oak, &[second, first]);
    let listed = line(&reply, "oak-1");
    assert_eq!(
        (&listed["status"], &listed["ticket"]),
        (&json!("authorised"), ticket)
    );
    assert_eq!(line(&lab.step(oak), "oak-1")["ticket"], *ticket);
    assert_eq!(lab.ticket(oak, ticket), told);
    for form in ["plan", "job"] {
        assert_eq!(lab.notes(oak, form).len(), 1);
    }
    frozen
}

fn a_borrowed_start(lab: &Lab) {
    let stale = lab.frame(&lab.oak, "read", json!({}));
    lab.house(json!({"pool_slots": 4}));
    let (code, reply) = lab.launch(&lab.oak.team.lead, "read", &stale, &[]);
    assert_eq!((code, &reply["reason"]), (75, &json!("policy_changed")));

    let pass = lab.pass();
    assert_eq!(given(&pass), ["elm-1", "oak-2"]);
    assert_eq!(line(&pass, "elm-1")["borrowed"], false);
    assert_eq!(line(&pass, "oak-2")["borrowed"], true);
    let slot = lab.words(&lab.oak, lab.notes(&lab.oak, "release").last().unwrap());
    assert_eq!(
        (&slot["id"], &slot["borrowed"]),
        (&json!("oak-2"), &json!(true))
    );
    assert!(slot["waited_s"].as_u64() > Some(0), "{slot}");
}

fn a_held_ticket_is_one_question(lab: &Lab) {
    let elm = &lab.elm;
    let ask_first = |mode: &str| {
        let row = json!({"id": seats::id("held"), "about": {"Effect": "gpu.rows"}, "at": "Vault",
            "mode": mode, "whom": {"Person": elm.team.lead.id},
            "author": {"PolicyHolder": lab.home.first_person()}});
        lab.home
            .owner_at(&elm.place, "checkin.write_mode_row", json!({"Put": row}));
    };
    ask_first("AlwaysAsk");
    // The form of the job is held first, then the ticket itself.
    for steps in [1, 2] {
        for _ in 0..steps {
            assert_eq!(line(&lab.step(elm), "elm-1")["status"], "unknown");
        }
        let asks = lab
            .home
            .owner_at(&elm.place, "checkin.open_asks", Value::Null);
        let [ask] = asks.as_array().unwrap().as_slice() else {
            panic!("expected one pending ask: {asks}")
        };
        let approval = json!({"ask":ask["ask"],"effect":ask["effect"],"reply":"ApproveOnce","proof":"ConfirmByHand"});
        lab.home.owner_at(&elm.place, "checkin.answer", approval);
    }
    until("the yes to make the ticket", || {
        let step = lab.step(elm);
        (line(&step, "elm-1")["status"] == "authorised").then_some(())
    });
    ask_first("NeverAsk");
    assert_eq!(
        (lab.notes(elm, "plan").len(), lab.notes(elm, "job").len()),
        (1, 1)
    );
}

fn no_slot_outlives_the_switch(lab: &Lab, first: &Value, second: &Value) {
    let (oak, elm) = (&lab.oak, &lab.elm);
    let [slow, met, go] = ["slow", "met", "go"].map(|name| lab.home.file(name));
    let program = program();
    let [at, on, through] = [&met, &go, &program].map(|path| path.display());
    let stop = format!("touch {at}; until [ -e {on} ]; do sleep 0.1; done");
    let lines = format!("case \"$*\" in *gpu.workload.pin*) {stop};; esac\nexec {through} \"$@\"");
    script(&slow, &lines);
    let frame = lab.frame(oak, "tick", json!({}));
    let run = lab.start(&oak.team.lead, "tick", &frame, &[("ONEIRON_PROGRAM", slow)]);
    until("the slow run to come to its first write", || {
        met.exists().then_some(())
    });

    lab.switch(false);
    for (lane, ids) in [(oak, &["oak-1", "oak-2"][..]), (elm, &["elm-1"])] {
        assert_eq!(lab.held(lane), ids.len());
        let step = lab.step(lane);
        for id in ids {
            assert_eq!(stands(line(&step, id)), ("waiting", "switched_off"));
        }
        assert_eq!((lab.held(lane), lab.notes(lane, "job").len()), (0, 0));
    }
    let outcomes = lab.notes(oak, "outcome");
    File::create(go).unwrap();
    let (_, reply) = lab.finish("tick", run);
    assert_eq!(stands(line(&reply, "oak-2")), ("waiting", "switched_off"));
    assert_eq!(
        (lab.notes(oak, "outcome"), lab.notes(oak, "job").len()),
        (outcomes, 0)
    );

    assert!(given(&lab.pass()).is_empty());
    let (code, seen) = lab.poll(elm, "elm-1");
    assert_eq!((code, stands(&seen)), (75, ("waiting", "switched_off")));

    lab.switch(true);
    lab.list(oak, &[first]);
    let pass = lab.pass();
    assert_eq!(given(&pass), ["oak-1", "elm-1"]);
    assert_eq!(stands(line(&pass, "oak-2")), ("withdrawn", "withdrawn"));
    lab.list(oak, &[first, second]);
    assert_eq!(given(&lab.pass()), ["oak-2"]);
}

fn a_lost_answer_is_looked_up(lab: &Lab) {
    let elm = &lab.elm;
    let door = lab.home.seats.clone();
    let lost = AtomicBool::new(false);
    let broken = StandInDoor::new(move |method, args| {
        if lost.load(Ordering::SeqCst) {
            return Value::Null;
        }
        let reply = door::ask(&door, method, args).unwrap();
        if args["verb"] == "gpu.order.authorize" {
            lost.store(true, Ordering::SeqCst);
            Value::Null
        } else {
            reply
        }
    });
    let frame = lab.frame(elm, "tick", json!({}));
    let env = [("ONEIRON_DOOR", broken.door.clone())];
    let (_, reply) = lab.launch(&elm.team.lead, "tick", &frame, &env);
    let calls = broken.heard();
    let attempts = calls
        .iter()
        .filter(|(_, args)| args["verb"] == "gpu.order.authorize");
    assert_eq!(attempts.count(), 1);
    assert_eq!(reply["state"], "unknown");
    assert_eq!(line(&reply, "elm-1")["status"], "unknown");

    let seen = lab.poll(elm, "elm-1").1;
    assert_eq!(stands(&seen), ("authorised", "authorised"));
    let told = lab.ticket(elm, &seen["ticket"]);
    assert_eq!(line(&lab.step(elm), "elm-1")["ticket"], seen["ticket"]);
    assert_eq!(lab.ticket(elm, &seen["ticket"]), told);
    // One for the try that the switch took back, and one for this.
    assert_eq!(
        (lab.notes(elm, "plan").len(), lab.notes(elm, "job").len()),
        (2, 1)
    );
}

fn the_house_clock_redeems(lab: &Lab, withdrawn: &Value) {
    let oak = &lab.oak;
    let step = lab.step(oak);
    let [ticket, other] = ["oak-1", "oak-2"].map(|id| &line(&step, id)["ticket"]);
    assert_ne!(*ticket, withdrawn["ticket"]);
    let (_, frozen) = lab.authorize(&oak.team.lead, oak, &lab.dispatch(oak, "oak-1"));
    let [order, running] = lab.redeem(["oak-1", "oak-2"], [ticket, other]);
    lab.hand_in("data/one.txt", ticket, Product::Result, PLAN, "PASS");
    lab.over(&order);
    let step = lab.step(oak);
    assert_eq!(stands(line(&step, "oak-2")), ("running", "running"));
    assert_eq!(line(&step, "oak-2")["order"], running);

    let (code, seen) = lab.poll(oak, "oak-1");
    assert_eq!((code, stands(&seen)), (0, ("finished", "finished")));
    assert_eq!(
        [&seen["ticket"], &seen["order"], &seen["verdict"]],
        [ticket, &order, &json!("PASS")]
    );
    let result = lab.done(oak, "gpu.result.read", json!({"order": order}));
    assert_eq!(result["result"]["handle"], seen["result"]);
    let bound = lab.done(oak, "gpu.order.bound", json!({"order": order}));
    assert_eq!(bound["ticket"], frozen);
    assert_eq!(lab.ticket(oak, &withdrawn["ticket"])["order"], Value::Null);

    until("both launches", || {
        (lab.unit.launches().len() == 2).then_some(())
    });
    for plan in lab.unit.launches() {
        assert!(!plan.network && plan.file_wall);
        assert!(!plan.request.args.iter().any(|arg| arg.contains("touch")));
    }
    assert!(!lab.home.file("ran").exists());
}

fn a_secret_shaped_pack_starts_nothing(lab: &Lab, worker: &Value) {
    let oak = &lab.oak;
    let secret = format!("AKIA{}", "Q".repeat(16));
    lab.input(
        "packs/leak.md",
        format!("{PACK}{secret}\n").as_bytes(),
        SETTLED,
    );
    lab.input("packs/dry.md", PACK.as_bytes(), SETTLED);
    let requests = lab.notes(oak, "request");
    let launches = lab.unit.launches().len();
    let (code, reply) = lab.request(oak, &lab.review("leak", "packs/leak.md"));
    assert_eq!(
        (code, stands(line(&reply, "leak"))),
        (2, ("refused", "secret_shaped"))
    );
    assert!(!lab.told.borrow().contains(&secret));

    let [mut two, mut cash, mut elsewhere] =
        ["pack", "route", "elm"].map(|id| lab.review(id, "packs/dry.md"));
    two["inputs"] = json!(["packs/dry.md", "data/one.txt"]);
    cash["route"] = json!(CASH);
    elsewhere["lane"] = json!("elm");
    let wet = lab.review("wet", "packs/wet.md");
    lab.input("packs/wet.md", PACK.as_bytes(), Duration::ZERO);
    let reply = lab.list(oak, &[worker, &two, &cash, &wet]);
    assert_eq!(stands(line(&reply, "pack")), ("refused", "pack"));
    assert_eq!(stands(line(&reply, "route")), ("refused", "route"));
    assert_eq!(stands(line(&reply, "wet")), ("waiting", "pack_settling"));
    let (code, reply) = lab.request(&lab.elm, &elsewhere);
    assert_eq!(
        (code, stands(line(&reply, "elm"))),
        (2, ("refused", "lane_not_approved"))
    );

    assert!(given(&lab.pass()).is_empty());
    lab.step(oak);
    assert_eq!(lab.notes(oak, "request"), requests);
    assert!(lab.notes(oak, "pack").is_empty());
    assert_eq!(lab.unit.launches().len(), launches);
}

fn reviews_wait_for_an_approved_credit(lab: &Lab, worker: &Value) {
    let oak = &lab.oak;
    let packs = [
        ("newer", "packs/a.md", 600),
        ("older", "packs/b.md", 1_200),
        ("third", "packs/c.md", 300),
    ];
    let [newer, older, third] = packs.map(|(id, pack, ago)| {
        lab.input(pack, PACK.as_bytes(), Duration::from_secs(ago));
        lab.review(id, pack)
    });
    let reply = lab.list(oak, &[worker, &newer, &older, &third]);
    let shown = json!([
        basis(1, "astra", PLAN, "plan"),
        basis(3, "fable", EARLY, "credit")
    ]);
    assert_eq!(reply["refs"][0]["basis"], shown);
    let pass = lab.pass();
    assert_eq!(given(&pass), ["older", "newer"]);
    assert_eq!(stands(line(&pass, "third")), ("waiting", "day_spent"));

    lab.spend(EARLY);
    lab.spend(LATE);
    let packs = lab.notes(oak, "pack");
    let step = lab.step(oak);
    assert!(given(&lab.pass()).is_empty());
    for id in ["older", "newer"] {
        assert_eq!(stands(line(&step, id)), ("waiting", "no_credit"));
    }
    let (code, seen) = lab.poll(oak, "older");
    assert_eq!((code, stands(&seen)), (75, ("waiting", "no_credit")));
    // Only the worker that runs still holds a slot, and no review had a ticket.
    assert_eq!((lab.held(oak), lab.notes(oak, "job").len()), (1, 2));
    assert_eq!(lab.notes(oak, "pack"), packs);
    let pack = lab.home.file("inputs/packs/b.md");
    assert_eq!(fs::read_to_string(pack).unwrap(), PACK);

    // The Owner approves another credit. Until now it was able to pay, and was not used.
    lab.credits.borrow_mut().push((FRESH, 4));
    let pass = lab.pass();
    assert_eq!(given(&pass), ["older", "newer"]);
    assert_eq!(stands(line(&pass, "third")), ("waiting", "day_spent"));
    let step = lab.step(oak);
    let tickets = ["older", "newer"].map(|id| &line(&step, id)["ticket"]);
    // The second one leaves no verdict, so it is no finished review and does not count.
    let works = [("packs/b.md", "APPROVE"), ("packs/a.md", "")];
    let orders = lab.redeem(["older", "newer"], tickets);
    for ((input, verdict), ticket) in works.into_iter().zip(tickets) {
        lab.hand_in(input, ticket, Product::Review, FRESH, verdict);
    }
    for order in &orders {
        lab.over(order);
    }
    let bound = lab.done(oak, "gpu.order.bound", json!({"order": orders[0]}));
    assert_eq!(bound["ticket"]["model"], model_of(FRESH));
    let step = lab.step(oak);
    assert_eq!(stands(line(&step, "older")), ("finished", "finished"));
    assert_eq!(stands(line(&step, "newer")), ("failed", "failed"));
    assert_eq!(given(&lab.pass()), ["third"]);
    assert_eq!(line(&lab.step(oak), "third")["status"], "authorised");
}

fn nothing_new_after_a_restart(lab: &Lab) {
    let lanes = [&lab.oak, &lab.elm];
    let look = || {
        lanes.map(|lane| {
            let (_, seen) = lab.run(&lane.team.lead, lane, "read", json!({}));
            let lines = seen["refs"].as_array().unwrap().iter();
            let tickets = lines.filter(|line| line["ticket"].is_string());
            let tickets: Vec<_> = tickets
                .map(|line| lab.ticket(lane, &line["ticket"]))
                .collect();
            let forms = ["request", "pack", "release", "plan", "job", "outcome"];
            (seen, tickets, forms.map(|form| lab.notes(lane, form)))
        })
    };
    let (before, launches) = (look(), lab.unit.launches().len());
    assert_eq!(before.each_ref().map(|lane| lane.1.len()), [5, 1]);
    lab.restart();
    lab.pass();
    for lane in lanes {
        lab.step(lane);
    }
    assert_eq!(look(), before);
    assert_eq!(lab.unit.launches().len(), launches);
}

fn no_key_is_told(lab: &Lab) {
    let mut told = lab.told.borrow().clone();
    told += &fs::read_to_string(lab.profile()).unwrap();
    for lane in [&lab.oak, &lab.elm] {
        for form in [
            "request", "pack", "list", "release", "plan", "job", "outcome", "standing",
        ] {
            for note in lab.notes(lane, form) {
                told += &note.to_string();
                told += &lab.text(lane, &note);
            }
        }
    }
    for seat in [
        &lab.oak.team.lead,
        &lab.elm.team.lead,
        &lab.issuer,
        &lab.oak.team.carrier,
    ] {
        assert!(!told.contains(seat.folder.to_str().unwrap()));
        let files = fs::read_dir(&seat.folder).unwrap();
        let mut keys: Vec<_> = files
            .map(|file| fs::read(file.unwrap().path()).unwrap())
            .collect();
        // The folder's lock is an empty file.
        keys.retain(|key| !key.is_empty());
        assert!(!keys.is_empty());
        for key in keys {
            assert!(!told.contains(&hex::encode(&key)));
            assert!(!told.contains(String::from_utf8_lossy(&key).trim()));
        }
    }
}

#[test]
fn kit_piece() {
    let lab = Lab::new();
    let first = lab.work(&lab.oak, "oak-1", "data/one.txt");
    let second = lab.work(&lab.oak, "oak-2", "data/two.txt");
    both_doors_file_one_request(&lab, &first, &second);
    // The ranker goes by whole seconds.
    thread::sleep(Duration::from_millis(1_100));
    lab.request(&lab.elm, &lab.work(&lab.elm, "elm-1", "data/three.txt"));
    two_contenders_for_one_slot(&lab);
    let withdrawn = one_frozen_ticket(&lab, &first, &second);
    a_borrowed_start(&lab);
    a_held_ticket_is_one_question(&lab);
    no_slot_outlives_the_switch(&lab, &first, &second);
    a_lost_answer_is_looked_up(&lab);
    the_house_clock_redeems(&lab, &withdrawn);
    a_secret_shaped_pack_starts_nothing(&lab, &second);
    reviews_wait_for_an_approved_credit(&lab, &second);
    nothing_new_after_a_restart(&lab);
    no_key_is_told(&lab);
}
