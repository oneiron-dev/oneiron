//! Helper orders end to end (`tools/house/kit/orders.py`): two lanes of one pool over one real vault. Each seat's
//! kit runs as its own process, with the launch's four variables and nothing else. Leads file and authorise with
//! ordinary lead credentials, the issuer holds no job power at all, and the shipped house clock redeems with the
//! carrier's key. The job's scope is the real one over an inert backend, so no helper program runs.

use core_line::{LineSpec, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::rows::scope::{Moment, Place};
use host_job_unit::{Backend, Cause, End, Error as UnitError, Observation, Plan};
use host_node::detached::{Completion, Product};
use host_node::door::{self, OwnKey};
use host_node::outside::local_scope::{self, LocalScope};
use host_node::program::{Linked, network_of};
use host_node::{Host, Opening};
use pack_budget_presets::policy;
use pack_model_wire::Wire;
use pack_tasks::forms::CreateArgs;
use proofs_host::program::program;
use proofs_host::{Machine, output_of};
use proofs_outside_service::{Answer, Route, Service};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs::{self, File, Permissions};
use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

fn kit(name: &str) -> PathBuf {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/house/kit");
    tree.canonicalize().unwrap().join(name)
}

fn name_id(label: &str) -> Id {
    Id::of(Purpose::new("test.kit_orders"), &[label.as_bytes()])
}

fn id(value: &Value) -> Id {
    serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("{e}: {value}"))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn until<T>(what: &str, mut seen: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = seen() {
            return value;
        }
        assert!(start.elapsed() < PATIENCE, "waited too long for {what}");
        thread::sleep(Duration::from_millis(150));
    }
}

fn private(folder: &Path) {
    fs::create_dir_all(folder).unwrap();
    fs::set_permissions(folder, Permissions::from_mode(0o700)).unwrap();
}

/// A file that last changed `ago` before now.
fn put(path: &Path, bytes: &[u8], ago: Duration) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut file = File::create(path).unwrap();
    file.write_all(bytes).unwrap();
    file.set_modified(SystemTime::now() - ago).unwrap();
}

/// A program for the test's own use, with these lines as its body.
fn script(path: &Path, lines: &str) {
    put(path, format!("#!/bin/sh\n{lines}\n").as_bytes(), SETTLED);
    fs::set_permissions(path, Permissions::from_mode(0o700)).unwrap();
}

/// Starts a program with these words as its input.
fn fed(command: &mut Command, words: &Value) -> Child {
    let piped = command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut run = piped.stderr(Stdio::piped()).spawn().unwrap();
    let _ = write!(run.stdin.take().unwrap(), "{words}");
    run
}

/// The far side of a job's scope: it runs nothing. It keeps every plan it was handed, and a job ends when the test
/// left the work of its input here.
#[derive(Default)]
struct Bench {
    plans: Mutex<Vec<Plan>>,
    ends: Mutex<BTreeMap<Id, Observation>>,
    works: Mutex<Vec<Work>>,
}

struct Work {
    input: &'static str,
    ticket: Id,
    product: Product,
    model: &'static str,
    verdict: &'static str,
}

impl Bench {
    fn launches(&self) -> usize {
        self.plans.lock().unwrap().len()
    }

    fn leave(&self, work: Work) {
        self.works.lock().unwrap().push(work);
    }
}

impl Backend for Bench {
    fn isolate(&self, _: &Plan) -> Result<(), UnitError> {
        Ok(())
    }

    fn arm(&self, _: &Plan, _: &Path) -> Result<(), UnitError> {
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), UnitError> {
        self.plans.lock().unwrap().push(plan.clone());
        let mut works = self.works.lock().unwrap();
        let its = |work: &Work| {
            let mut inputs = plan.request.inputs.iter();
            inputs.any(|(name, _)| name == Path::new(work.input))
        };
        let Some(work) = works.iter().position(its).map(|at| works.remove(at)) else {
            return Ok(());
        };
        let review = work.product == Product::Review;
        let product = if review { "REVIEW" } else { "RESULT" };
        let complete = json!(Completion {
            ticket: work.ticket,
            product: work.product,
            digest: file_hash(FOUND.as_bytes()),
            reported_model: format!("{}@rev-1", work.model),
        });
        let scratch = &plan.request.scratch;
        fs::create_dir_all(scratch).unwrap();
        for (name, text) in [
            (product, FOUND),
            ("VERDICT", work.verdict),
            ("COMPLETE", &complete.to_string()),
        ] {
            fs::write(scratch.join(name), text).unwrap();
        }
        let empty = Moment(plan.start.0 + 200);
        thread::sleep(Duration::from_millis(
            empty.0.saturating_sub(now_ms()).min(5_000) + 5,
        ));
        let end = End {
            key: plan.request.key,
            unit: plan.unit.clone(),
            cause: Cause::Exited,
            exit: Some(0),
            start: plan.start,
            empty,
            release: name_id(&plan.unit),
        };
        self.ends
            .lock()
            .unwrap()
            .insert(plan.request.key, Observation::Empty(end));
        Ok(())
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, UnitError> {
        let ends = self.ends.lock().unwrap();
        Ok(ends
            .get(&plan.request.key)
            .cloned()
            .unwrap_or(Observation::Live))
    }

    fn stop(&self, _: &Plan) -> Result<(), UnitError> {
        Ok(())
    }
}

fn linked() -> Linked {
    let mut home = Linked::default()
        .pack(
            pack_talk::declaration(),
            pack_talk::body(),
            pack_talk::forms,
        )
        .pack(
            pack_notes::declaration(),
            pack_notes::body(),
            pack_notes::forms,
        )
        .pack(
            pack_tasks::declaration(),
            pack_tasks::body(),
            pack_tasks::forms,
        )
        .pack(
            pack_model_routing::declaration(),
            pack_model_routing::body(),
            pack_model_routing::forms,
        )
        .pack(
            pack_model_wire::declaration(Wire::Chat),
            pack_model_wire::body(Wire::Chat),
            pack_model_wire::forms,
        )
        .pack(
            pack_budget_presets::declaration(),
            pack_budget_presets::BudgetBody::new(),
            |_| {},
        )
        .pack(
            pack_gpu_jobs::declaration(),
            pack_gpu_jobs::body(),
            pack_gpu_jobs::forms,
        )
        .pack(
            pack_linux_scope::declaration(),
            pack_linux_scope::body(),
            pack_linux_scope::forms,
        );
    home.forms.push(|forms| pack_budget_presets::forms(forms));
    home
}

/// The host in this process. Dropped, it stops and closes the vault.
struct Served {
    owner: PathBuf,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = door::ask(&self.owner, "stop", &json!({}));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// `oneiron host clock`: the one existing way a ticket is redeemed.
struct Clock(Child);

impl Drop for Clock {
    fn drop(&mut self) {
        let _ = Command::new("kill").arg(self.0.id().to_string()).status();
        let _ = self.0.wait();
    }
}

/// The seats' door behind a line that breaks: it carries every request, and once the vault has answered the call
/// of `verb` that answer is lost and nobody is served any more.
fn broken_line(door: &Path, at: &Path, verb: &'static str) {
    let _ = fs::remove_file(at);
    let listener = UnixListener::bind(at).unwrap();
    let (door, at) = (door.to_path_buf(), at.to_path_buf());
    thread::spawn(move || {
        for client in listener.incoming() {
            let (door, at, client) = (door.clone(), at.clone(), client.unwrap());
            thread::spawn(move || {
                let vault = UnixStream::connect(door).unwrap();
                let mut asked = BufReader::new(client.try_clone().unwrap()).lines();
                let mut answers = BufReader::new(vault.try_clone().unwrap()).lines();
                while let Some(Ok(line)) = asked.next() {
                    writeln!(&vault, "{line}").unwrap();
                    let Some(Ok(answer)) = answers.next() else {
                        return;
                    };
                    if line.contains(&format!("\"{verb}\"")) {
                        let _ = fs::remove_file(&at);
                        let _ = client.shutdown(Shutdown::Both);
                        return;
                    }
                    let _ = writeln!(&client, "{answer}");
                }
            });
        }
    });
}

struct Seat {
    person: Id,
    folder: PathBuf,
    key: OwnKey,
}

struct Lane {
    name: &'static str,
    place: Place,
    room: Id,
    lead: Seat,
    grant: Id,
    line: Id,
}

struct Lab {
    served: RefCell<Option<Served>>,
    machine: Machine,
    vault: Id,
    home: Id,
    vera: Id,
    owner: Owner,
    carrier: Seat,
    issuer: Seat,
    oak: Lane,
    elm: Lane,
    bench: Arc<Bench>,
    bank: Service,
    /// The house's helper values as the Owner last set them, and whether both lanes' switch is off.
    helpers: RefCell<Value>,
    off: Cell<bool>,
    /// The credits the profile approves, and how many hours from the start each one lasts.
    credits: RefCell<Vec<(&'static str, u64)>>,
    start: u64,
    /// Every reply of every kit.
    told: RefCell<String>,
}

/// The Owner at the Owner's door. An act the Gate holds for a yes gets it here.
struct Owner(PathBuf);

impl Owner {
    fn act(&self, place: &Place, verb: &str, args: Value) -> Value {
        let call = json!({"verb": verb, "args": args, "place": place, "call": door::fresh_name()});
        until(verb, || {
            let mut reply = door::ask(&self.0, "call", &call).unwrap();
            if reply["result"]["answer"] == "held" {
                let asks = self.act(place, "checkin.open_asks", Value::Null);
                self.answer(place, asks["output"].as_array().unwrap().last().unwrap());
                return None;
            }
            assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
            Some(reply["result"].take())
        })
    }

    fn answer(&self, place: &Place, ask: &Value) {
        let yes = json!({"ask": ask["ask"], "effect": ask["effect"],
            "reply": "ApproveOnce", "proof": "ConfirmByHand"});
        self.act(place, "checkin.answer", yes);
    }

    fn set(&self, place: &Place, key: &str, at: Value, value: Value) {
        self.act(
            place,
            "setting.set",
            json!({"key": key, "place": at, "value": value}),
        );
    }

    fn seat(&self, place: &Place, root: &Path, vault: Id, home: Id, name: &str) -> Seat {
        let invite = self.act(
            place,
            "people.invite",
            json!({"kind": "Agent", "label": name, "lasts": 86_400_000, "by_link": false,
                "asks_account": false}),
        );
        let person = &invite["output"]["person"];
        let invitation = &invite["output"]["invitation"];
        self.act(place, "people.accept", json!({"invitation": invitation}));
        self.act(
            place,
            "machine.name_agent",
            json!({"agent": person, "machine": home, "moved_from": null}),
        );
        let folder = root.join(name);
        let key = OwnKey::make(&folder).unwrap();
        let enrol = key.enrol_args(
            serde_json::from_value(json!(vault)).unwrap(),
            serde_json::from_value(person.clone()).unwrap(),
        );
        self.act(place, "people.enrol_key", json!(enrol));
        Seat {
            person: id(person),
            folder,
            key,
        }
    }

    fn join(&self, place: &Place, room: Id, seat: &Seat) {
        self.act(
            place,
            "scope.add_to_room",
            json!({"room": room, "who": seat.person, "history": "Full", "role": null}),
        );
    }

    fn grant(&self, place: &Place, holder: Holder, powers: &[&str], maxima: Value) -> Id {
        let given = self.act(
            place,
            "grant.give",
            json!({"holder": holder, "powers": powers, "role": null, "reach": {"At": place},
                "kind": "Ordinary", "line_maxima": maxima, "widens": null}),
        );
        let changed = given["receipt"]["changed"].as_array().unwrap();
        let row = changed
            .iter()
            .find(|row| row["table"] == "grant.grant")
            .unwrap();
        let key: Vec<u8> = serde_json::from_value(row["key"].clone()).unwrap();
        Id::from_stored(&key).unwrap()
    }
}

/// The host over this vault, in this process, with the bank as the one far side its network reaches.
fn serve(machine: &Machine, bank: &Service, scope: Option<(LocalScope, Arc<Bench>)>) -> Served {
    let packs = linked();
    let mut opening = Opening::on_this_machine(machine.data(), machine.keys());
    let reach = [(bank.address().to_string(), bank.address())];
    opening.network = network_of(&packs.compiled, &reach, Duration::from_secs(10), 1 << 20);
    opening.compiled = packs.compiled;
    opening.bodies = packs.bodies;
    opening.forms = packs.forms;
    if let Some((scope, bench)) = scope {
        local_scope::install(&mut opening, scope, bench).unwrap();
    }
    let owner = door::door_in(&machine.keys());
    let seats = machine.folder().join("seats");
    let _ = fs::remove_file(&owner);
    let _ = fs::remove_file(&seats);
    let mut host = Host::open(opening).unwrap();
    let doors = (owner.clone(), seats.clone());
    let thread = thread::spawn(move || {
        host.serve_with_seats(&doors.0, Some(&doors.1)).unwrap();
    });
    until("the doors", || {
        [&owner, &seats]
            .iter()
            .all(|door| UnixStream::connect(door).is_ok())
            .then_some(())
    });
    Served {
        owner,
        thread: Some(thread),
    }
}

impl Lab {
    fn new() -> Lab {
        let machine = Machine::new();
        let root = machine.folder().to_path_buf();
        for folder in ["", "home", "new", "state", "scope-state", "scratch", "kit"] {
            private(&root.join(folder));
        }
        put(&root.join("inputs/bin/worker"), b"#!/bin/sh\n", SETTLED);
        put(
            &root.join("inputs/bin/reviewer"),
            b"#!/bin/sh\n#\n",
            SETTLED,
        );
        let made = output_of(
            Command::new(program())
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Vera"]),
        );
        assert!(made.status.success(), "{made:?}");
        let refused =
            |_: &_| Answer::new(402, r#"{"error":{"message":"Payment required: top up"}}"#);
        let bank = Service::start(vec![Route::new("POST", "/v1/chat/completions", refused)]);
        let served = serve(&machine, &bank, None);
        let owner = Owner(door::door_in(&machine.keys()));
        for pack in [
            "talk",
            "notes",
            "tasks",
            "model",
            "wire_chat",
            "budget",
            "linux-scope",
            "gpu",
        ] {
            let installed = output_of(
                Command::new(program())
                    .env(door::DOOR_VAR, &owner.0)
                    .args(["install", pack]),
            );
            assert!(installed.status.success(), "{installed:?}");
        }
        let status = door::ask(&owner.0, "status", &json!({})).unwrap();
        let [vault, home, vera] =
            ["vault", "machine", "first_person"].map(|field| id(&status["result"][field]));
        let places = ["oak", "elm"].map(|name| Place::whole_world(name_id(name)));
        owner.act(
            &places[0],
            "checkin.write_mode_row",
            json!({"Put": {"id": name_id("mode"), "at": "Vault", "whom": "Everyone",
                "about": {"Class": "checkin.class.reversible_work"}, "mode": "NeverAsk",
                "author": {"PolicyHolder": vera}}}),
        );
        let carrier = owner.seat(&places[0], &root, vault, home, "carrier-oak");
        let issuer = owner.seat(&places[0], &root, vault, home, "issuer");
        let lane = |name: &'static str, place: Place| {
            let room = id(&owner.act(&place, "scope.make_room", Value::Null)["output"]);
            let lead = owner.seat(&place, &root, vault, home, &format!("lead-{name}"));
            owner.join(&place, room, &lead);
            owner.join(&place, room, &carrier);
            let spec = LineSpec {
                payer: vera,
                unit: Unit::new(UnitClass::ComputeSeconds, Name::new("second")),
                place,
                issuer: None,
            };
            let line = id(&owner.act(&place, "line.open", json!(spec))["output"]);
            owner.set(
                &place,
                "line.cap",
                json!({"Item": line}),
                json!({"Int": LINE_SECONDS}),
            );
            budget(&owner, &place, vera, lead.person);
            owner.act(
                &place,
                "grant.give_role",
                json!({"holder": Holder::person(lead.person), "role": "member",
                    "reach": {"At": place}}),
            );
            let maxima = json!({line.to_hex(): LINE_SECONDS});
            let grant = owner.grant(&place, Holder::person(lead.person), LEAD_POWERS, maxima);
            for (holder, powers) in [
                (Holder::person(carrier.person), CARRIER_POWERS),
                (Holder::person(issuer.person), ISSUER_POWERS),
                (pack_holder(&pack_gpu_jobs::PACK), PACK_POWERS),
                (Holder::machine(home), MACHINE_POWERS),
            ] {
                owner.grant(&place, holder, powers, json!({}));
            }
            catalogue(&owner, &place);
            Lane {
                name,
                place,
                room,
                lead,
                grant,
                line,
            }
        };
        let [oak, elm] = [lane("oak", places[0]), lane("elm", places[1])];
        // Only oak replays an authorization. Its nested reads serve the vault's model.roles
        // and scan both lanes' rooms and catalogues before filtering by place. SC17 checks
        // all those sources again. Job and note powers stay at the lead's own place.
        let settings = super::seat_detached_builder_returns_to_its_lead::settings_place();
        for at in [settings, elm.place] {
            owner.grant(
                &at,
                Holder::person(oak.lead.person),
                &["memory.read"],
                json!({}),
            );
        }
        let offers = |names: &[&str]| {
            let names: Vec<_> = names.iter().map(|name| json!({"Text": name})).collect();
            json!({"List": names})
        };
        let roles = json!({"Map": {"build.hard": offers(&[PLAN]),
            "review.medium": offers(&[CASH, FRESH, LATE, EARLY])}});
        owner.set(&oak.place, "model.roles", json!("Vault"), roles);
        let address = json!({"Text": bank.address().to_string()});
        owner.set(&oak.place, "wire_chat.own_server", json!("Vault"), address);
        let here = json!({"Machine": home});
        owner.set(
            &oak.place,
            "gpu.scope.filled_by",
            here.clone(),
            json!({"Text": "linux-scope"}),
        );
        owner.set(
            &oak.place,
            "gpu.machine.execution",
            here,
            json!({"Name": "on"}),
        );
        let fast = json!(
            Trigger::Every {
                period_ms: 200,
                first: None
            }
            .to_value()
        );
        for key in ["gpu.loop.place_every", "gpu.loop.serve_every"] {
            owner.set(&oak.place, key, json!("Vault"), fast.clone());
        }
        owner.set(
            &oak.place,
            "gpu.offer.stale_after_ms",
            json!("Vault"),
            json!({"Int": 6_000}),
        );
        // What the house clock carries for the lane `oak`, and how often it may wake its lead.
        let handler = |via: &str, accepts: &str| {
            let accepts = json!([{"Text": accepts}]);
            json!({"Map": {"via": {"Text": via}, "accepts": {"List": accepts}}})
        };
        let handlers = json!({"ask": handler("relay", "ask"), "job": handler("ticket", "job")});
        let carry = json!({"room": {"Text": oak.room}, "lead": {"Text": oak.lead.person},
            "handlers": {"Map": handlers}});
        let whole = format!("{}:*:*:*", oak.place.world.to_hex());
        owner.set(
            &oak.place,
            "talk.carry",
            json!("Vault"),
            json!({"Map": {(whole): {"Map": carry}}}),
        );
        let wakes =
            json!({"gap_s": {"Int": 1}, "per_hour": {"Int": 16}, "deadline_s": {"Int": 120}});
        owner.set(
            &oak.place,
            "talk.wake.clock",
            json!("Vault"),
            json!({"Map": {(oak.place.world.to_hex()): {"Map": wakes}}}),
        );
        let kept = json!({"extraction": null, "level": null, "retention": null,
            "archive_after_days": null});
        let resumed = json!({"kind": "observation", "title": "resumed", "text": "resumed",
            "tags": ["wake-pause"], "about": [], "source": "UserStated", "written_from": [],
            "origin": null, "overrides": kept});
        owner.act(&oak.place, "notes.create", resumed);
        let lab = Lab {
            served: RefCell::new(Some(served)),
            machine,
            vault,
            home,
            vera,
            owner,
            carrier,
            issuer,
            oak,
            elm,
            bench: Arc::default(),
            bank,
            helpers: RefCell::default(),
            off: Cell::new(false),
            credits: RefCell::new(vec![(LATE, 3), (EARLY, 2)]),
            start: now_ms(),
            told: RefCell::default(),
        };
        lab.house(json!({"intake_min": 0, "pool_slots": 1}));
        lab.restart();
        lab
    }

    fn seats(&self) -> PathBuf {
        self.machine.folder().join("seats")
    }

    /// The file that is there once anything has run a request's words, or a program that was only named.
    fn ran(&self) -> PathBuf {
        self.machine.folder().join("ran")
    }

    fn input(&self, name: &str, bytes: &[u8], ago: Duration) {
        put(&self.machine.folder().join("inputs").join(name), bytes, ago);
    }

    /// The host stops, and opens the same vault again with the job's scope of the lane `oak`.
    fn restart(&self) {
        self.served.take();
        let root = self.machine.folder();
        let scope = LocalScope {
            machine: self.home,
            place: self.oak.place,
            room: self.oak.room,
            lead: self.oak.lead.person,
            mirror: root.join("inputs"),
            state: root.join("scope-state"),
            scratch: root.join("scratch"),
            account: "helpers".into(),
            line: self.oak.line,
            unit: Name::new("second"),
        };
        let bench = self.bench.clone();
        self.served
            .replace(Some(serve(&self.machine, &self.bank, Some((scope, bench)))));
    }

    /// The Owner changes these helper values, and sets the two lanes' switch as `off` says.
    fn house(&self, change: Value) {
        let read = self
            .owner
            .act(&self.oak.place, "setting.read", json!("talk.lead.defaults"));
        let mut defaults = read["output"]["value"].clone();
        let fields = defaults["Map"]["helpers"]["Map"].as_object_mut().unwrap();
        for (key, value) in change.as_object().unwrap() {
            fields.insert(key.clone(), json!({"Int": value}));
        }
        let values: BTreeMap<_, _> = fields.iter().map(|(k, v)| (k, v["Int"].clone())).collect();
        self.helpers.replace(json!(values));
        let vault = json!("Vault");
        self.owner.set(
            &self.oak.place,
            "talk.lead.defaults",
            vault.clone(),
            defaults,
        );
        let places: BTreeMap<_, _> = [&self.oak, &self.elm]
            .map(|lane| {
                let entry = json!({"Map": {"room": {"Text": lane.room},
                    "lead": {"Text": lane.lead.person}, "orders": {"Bool": !self.off.get()}}});
                (lane.place.world.to_hex(), entry)
            })
            .into();
        self.owner.set(
            &self.oak.place,
            "talk.lead.places",
            vault,
            json!({"Map": places}),
        );
    }

    fn switch(&self, on: bool) {
        self.off.set(!on);
        self.house(json!({}));
    }

    /// The file every kit of this house is launched with. It names no key and no path to one.
    fn profile(&self) -> PathBuf {
        let root = self.machine.folder();
        let lane = |lane: &Lane, astra: Value, fable: Value| {
            json!({"aliases": [format!("{}-tree", lane.name)], "place": lane.place,
                "room": lane.room, "lead": lane.lead.person, "carrier": self.carrier.person,
                "grant": lane.grant, "machine": self.home, "inputs": root.join("inputs"),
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
            "issuer": self.issuer.person,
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
        json!({"vault": self.vault, "place": lane.place, "room": lane.room,
            "lead": lane.lead.person, "phase": op, "source": "ORDERS",
            "revision": door::fresh_name(),
            "settings": {"helpers": *self.helpers.borrow()}, "input": input})
    }

    /// Starts a seat's kit, with `env` over what a launch gives.
    fn start(&self, seat: &Seat, op: &str, frame: &Value, env: &[(&str, PathBuf)]) -> Child {
        let mut run = Command::new("/usr/bin/python3");
        run.arg("-I").arg(kit("orders.py")).arg(op).current_dir("/");
        run.env_clear()
            .env("ONEIRON_PROGRAM", program())
            .env("ONEIRON_DOOR", self.seats())
            .env("ONEIRON_AS", &seat.folder)
            .env("ONEIRON_KIT_PROFILE", self.profile())
            .envs(env.iter().cloned());
        fed(&mut run, frame)
    }

    /// The exit code and the reply of a kit that was started.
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

    /// A task the lead gives out, as an order's `row`.
    fn task(&self, lane: &Lane, line: &str) -> Value {
        let mut create = CreateArgs::line(line);
        create.brief.objective = format!("{line}, with the files the order names");
        let made = self.owner.act(&lane.place, "tasks.create", json!(create));
        let task = made["output"]["task"].clone();
        let gives = json!({"gives": [{"task": task, "to": self.carrier.person}]});
        self.done(&lane.lead, lane, "tasks.dispatch", gives);
        task
    }

    fn ask(&self, seat: &Seat, lane: &Lane, verb: &str, args: Value) -> Value {
        let call = json!({"verb": verb, "place": lane.place, "args": args});
        door::call_as(&self.seats(), &seat.key, &call.to_string())
            .unwrap()
            .0
    }

    fn done(&self, seat: &Seat, lane: &Lane, verb: &str, args: Value) -> Value {
        let mut reply = self.ask(seat, lane, verb, args);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    /// The bank refuses one real call on this prepaid credit, so the vault itself knows it is spent.
    fn spend(&self, offer: &str) {
        let place = &self.oak.place;
        let bank = self.bank.address().to_string();
        self.owner
            .act(place, "model.provider.put", provider(offer, Some(&bank)));
        let ping = json!({"role": "User",
            "parts": [{"Text": {"text": "ping", "signature": null}}]});
        let call = json!({"offer": offer, "kind": "Generate", "ends_when_held": false, "call": {
            "bind": {"Role": "review.medium"}, "tools": [], "params": {}, "schema": null,
            "messages": [ping], "deadline": null, "nobody_waits": false, "voice": null}});
        let asked = json!({"verb": "model.attempt.free", "args": call, "place": place,
            "call": door::fresh_name()});
        let reply = until("the bank's answer", || {
            let reply = door::ask(&self.owner.0, "call", &asked).unwrap();
            (reply["result"]["answer"] != "held").then_some(reply)
        });
        let spent = &reply["result"]["output"]["answer"]["Failed"]["spent"];
        assert_eq!(spent, "Credit", "{reply}");
        self.owner
            .act(place, "model.provider.put", provider(offer, None));
    }

    /// The shipped house clock for the lane `oak`, with a stand-in for the lead's own session.
    fn clock(&self) -> Command {
        let root = self.machine.folder();
        let oak = &self.oak;
        for seat in [&oak.lead, &self.carrier] {
            let record = format!(
                "company=oak\nperson={}\nroom={}\nplace={}\nkey={}\n",
                seat.person.to_hex(),
                oak.room.to_hex(),
                json!(oak.place),
                json!(seat.key.public())
            );
            let made = seat.folder.with_added_extension("made");
            fs::write(&made, record).unwrap();
            fs::set_permissions(&made, Permissions::from_mode(0o600)).unwrap();
        }
        let session = root.join("session");
        script(&session, "cat >/dev/null\necho Read.");
        let seats = self.seats();
        let mcp = json!({"mcpServers": {"oneiron": {"command": program(),
            "args": ["--as", oak.lead.folder, "mcp"],
            "env": {"ONEIRON_DOOR": seats, "ONEIRON_PLACE": json!(oak.place).to_string(),
                "ONEIRON_ROOM": oak.room, "ONEIRON_HARNESS": "claude-code",
                "ONEIRON_MODEL": "unknown"}}}});
        fs::write(root.join("new/.mcp.json"), mcp.to_string()).unwrap();
        let profile = json!({"vault": self.vault, "place": oak.place, "room": oak.room,
            "lead": oak.lead.person, "carrier": self.carrier.person, "seats": seats,
            "carrier_key": self.carrier.folder, "lead_key": oak.lead.folder,
            "new": root.join("new"), "program": program(), "harness": session,
            "resume": "fixed-session", "receivers": []});
        let file = root.join("clock.json");
        fs::write(&file, profile.to_string()).unwrap();
        fs::set_permissions(&file, Permissions::from_mode(0o600)).unwrap();
        let mut clock = Command::new(program());
        clock
            .env("HOME", root.join("home"))
            .args(["host", "clock"])
            .arg(file);
        clock
    }
}

fn budget(owner: &Owner, place: &Place, payer: Id, lead: Id) {
    let limit = |person| policy::Limit {
        scope: policy::Scope {
            line: policy::LineKey {
                provider: "linux-scope".into(),
                payer,
                class: policy::Class::ComputeSeconds,
                unit: Name::new("second"),
            },
            place: *place,
            account: None,
            person,
            tree: None,
            project: None,
            purpose: None,
        },
        aliases: vec![],
        owner: payer,
        kind: policy::Kind::Authority,
        from: Moment(0),
        until: Moment(u64::MAX / 2),
        zone: "UTC".into(),
        windows: vec![],
        cap: LINE_SECONDS,
        max_price: None,
        slots: None,
        permission: name_id("limit"),
    };
    let change = policy::Change {
        source: "home-policy".into(),
        place: *place,
        revision: 1,
        replaces: None,
        words: "The helpers' compute at this place".into(),
        spoken_at: Moment(now_ms()),
        limits: vec![limit(None), limit(Some(lead))],
    };
    owner.act(place, "budget.limits.change", json!(change));
}

/// A provider's row: away from here with a login, or, while the bank is asked, the bank itself.
fn provider(offer: &str, bank: Option<&str>) -> Value {
    let login = json!({"login": name_id(&format!("login-{offer}")),
        "account": name_id(&format!("account-{offer}"))});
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

fn catalogue(owner: &Owner, place: &Place) {
    for offer in [EARLY, LATE, FRESH, CASH, PLAN] {
        let model = model_of(offer);
        owner.act(place, "model.provider.put", provider(offer, None));
        let price = if offer == CASH { 10 } else { 0 };
        owner.act(
            place,
            "model.model.put",
            json!({"id": model, "kinds": ["Generate"], "takes_images": false, "takes_audio": false,
                "context_tokens": 32_768, "max_output_tokens": 4_096,
                "prices": {"input": price, "output": price, "cache_read": 0, "cache_write": 0,
                    "image": 0, "audio_in_second": 0, "audio_out_second": 0},
                "descriptions": [model, "", "", ""], "scores": [], "retires_at": null,
                "abilities": []}),
        );
        owner.act(
            place,
            "model.offer.put",
            json!({"name": offer, "model": model, "provider": format!("of-{offer}"),
                "wire_model": offer, "kinds": ["Generate"],
                "paid": if offer == CASH { "Use" } else { "Plan" }}),
        );
    }
}

const LEAD_POWERS: &[&str] = &[
    "memory.read",
    "model.offers",
    "tasks.get",
    "tasks.brief",
    "tasks.dispatch",
    "notes.create",
    "gpu.workload.pin",
    "gpu.order.authorize",
    "gpu.order.read",
    "gpu.order.by_key",
    "gpu.order.bound",
    "gpu.order.for_ticket",
    "gpu.order.cancel",
    "gpu.output.read",
    "gpu.order.status",
    "gpu.result.read",
    "gpu.report.page",
    "gpu.report.ack",
    "talk.turn.post",
    "talk.read.room",
    "talk.read.turn",
    "setting.read",
];
/// It redeems and carries back, and never authorises.
const CARRIER_POWERS: &[&str] = &[
    "memory.read",
    "tasks.get",
    "tasks.brief",
    "gpu.order.by_key",
    "gpu.order.place_bound",
    "gpu.result.delivery",
    "gpu.result.reconcile",
    "talk.turn.job_end",
    "talk.wake.read",
    "talk.wake.take",
    "talk.read.place_asks",
    "talk.turn.carry_answer",
];
/// Notes of its own and what the plan offers. No power over a job.
const ISSUER_POWERS: &[&str] = &[
    "memory.read",
    "notes.list",
    "notes.brief.view",
    "notes.create",
    "notes.edit",
    "model.offers",
    "setting.read",
];
const PACK_POWERS: &[&str] = &["tasks.get", "tasks.brief", "memory.read", "model.offers"];
const MACHINE_POWERS: &[&str] = &[
    "gpu.result.observe",
    "gpu.result.finish",
    "gpu.report.intake",
];

/// The order with this id in a kit's reply.
fn line<'a>(reply: &'a Value, id: &str) -> &'a Value {
    let refs = reply["refs"].as_array().unwrap();
    let found = refs.iter().find(|line| line["id"] == id);
    found.unwrap_or_else(|| panic!("no {id} in {reply}"))
}

/// How an order stands, and the safe code that says why.
fn stands(line: &Value) -> (&str, &str) {
    (
        line["status"].as_str().unwrap(),
        line["reason"].as_str().unwrap(),
    )
}

/// The orders that a pass of the issuer gave a slot, in turn.
fn given(pass: &Value) -> Vec<&str> {
    let lines = pass["refs"].as_array().unwrap().iter();
    let given = lines.filter(|line| line["status"] == "accepted");
    given.map(|line| line["id"].as_str().unwrap()).collect()
}

impl Lab {
    /// The issuer's pass over the pool.
    fn pass(&self) -> Value {
        self.run(&self.issuer, &self.oak, "tick", json!({})).1
    }

    /// The lead's step: `job authorize` for each order of its lane that holds a slot.
    fn step(&self, lane: &Lane) -> Value {
        self.run(&lane.lead, lane, "tick", json!({})).1
    }

    /// The lead's direct command.
    fn request(&self, lane: &Lane, order: &Value) -> (i32, Value) {
        self.run(&lane.lead, lane, "request", json!({"order": order}))
    }

    /// The lead's list, written again whole.
    fn list(&self, lane: &Lane, orders: &[&Value]) -> Value {
        self.run(&lane.lead, lane, "after", json!({"orders": orders}))
            .1
    }

    /// The lead asks what became of one order: the exit code and the order's line.
    fn poll(&self, lane: &Lane, id: &str) -> (i32, Value) {
        let (code, reply) = self.run(
            &lane.lead,
            lane,
            "read",
            json!({"lane": lane.name, "id": id}),
        );
        (code, line(&reply, id).clone())
    }

    /// The lane's Notes of one form, the oldest first.
    fn notes(&self, lane: &Lane, form: &str) -> Vec<Value> {
        let tag = format!("orders-form-{form}");
        let asked = json!({"kind": null, "tag": tag, "about": null, "count": null});
        let mut notes = self.done(&lane.lead, lane, "notes.list", asked);
        let mut notes = notes.as_array_mut().map(std::mem::take).unwrap();
        notes.sort_by_key(|note| (note["written"].as_u64(), note["note"].to_string()));
        notes
    }

    fn text(&self, lane: &Lane, note: &Value) -> String {
        let seen = self.done(
            &lane.lead,
            lane,
            "notes.brief.view",
            json!({"note": note["note"]}),
        );
        seen["text"].as_str().unwrap().into()
    }

    fn words(&self, lane: &Lane, note: &Value) -> Value {
        serde_json::from_str(&self.text(lane, note)).unwrap()
    }

    /// How many slots the lane holds: the issuer's releases that no outcome of the lead has closed.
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

    /// What the vault has under a ticket: the moment it was authorised and the order it became.
    fn ticket(&self, lane: &Lane, ticket: &Value) -> Value {
        self.done(&lane.lead, lane, "gpu.order.for_ticket", ticket.clone())
    }

    /// The words the lead's kit kept for `job authorize`, for the newest try of an order.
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

    /// The shipped `job authorize` with this seat's key: its exit code and its answer.
    fn authorize(&self, seat: &Seat, lane: &Lane, words: &Value) -> (i32, Value) {
        let mut cli = Command::new(program());
        cli.env_clear()
            .env(door::DOOR_VAR, self.seats())
            .arg("--as")
            .arg(&seat.folder)
            .args(["job", "authorize", "--args-stdin", "--place"])
            .arg(json!(lane.place).to_string());
        let out = fed(&mut cli, words).wait_with_output().unwrap();
        (
            out.status.code().unwrap(),
            serde_json::from_slice(&out.stdout).unwrap(),
        )
    }

    fn redeem<const N: usize>(&self, names: [&str; N], tickets: [&Value; N]) -> [Value; N] {
        let mut clock = self.clock();
        let _running = if cfg!(target_os = "macos") {
            let output = clock.output().unwrap();
            assert_eq!(output.status.code(), Some(1));
            assert_eq!(output.stderr, b"clock.unavailable\n");
            // macOS has no house runner. Redeem the same handles at the carrier's door.
            for (name, ticket) in names.into_iter().zip(tickets) {
                assert!(self.ticket(&self.oak, ticket)["order"].is_null());
                let request = self.dispatch(&self.oak, name)["target"]["request"].take();
                let args = json!({"ticket": ticket, "request": request, "expected": null});
                self.done(&self.carrier, &self.oak, "gpu.order.place_bound", args);
            }
            None
        } else {
            Some(Clock(clock.stdout(Stdio::null()).spawn().unwrap()))
        };
        tickets.map(|ticket| {
            until("the carrier to place a job", || {
                let mut told = self.ticket(&self.oak, ticket);
                told["order"].is_string().then(|| told["order"].take())
            })
        })
    }

    /// Waits until the vault has the end of this order's job.
    fn over(&self, order: &Value) {
        until("the job to end", || {
            let asked = json!({"order": order});
            let seen = self.done(&self.oak.lead, &self.oak, "gpu.result.read", asked);
            let given_up = seen["order"]["state"]["state"] == "GivenUp";
            (given_up || seen["result"].is_object()).then_some(())
        });
    }

    /// A worker's order over one file of its own. The brief is words for a person: whatever ran them would leave
    /// the file `ran`.
    fn work(&self, lane: &Lane, id: &str, input: &str) -> Value {
        self.input(input, id.as_bytes(), SETTLED);
        let ran = self.ran();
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

/// What `count` orders come to, each on the model of this offer.
fn basis(count: usize, helper: &str, offer: &str, cost: &str) -> Value {
    json!({"count": count, "helper": helper, "model": model_of(offer), "cost": cost})
}

/// The direct command and the boxed list file one and the same request for the same words, and only the lane's
/// own lead files any.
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
    assert_eq!(request["writer"], json!(oak.lead.person));
    let words = lab.words(oak, request);
    assert_eq!(words["order"], *first);
    let pin = hex::encode(&file_hash(b"oak-1"));
    assert_eq!(words["inputs"], json!([["data/one.txt", pin]]));

    let but = |order: &Value, id: &str, field: &str, value: Value| {
        let mut other = order.clone();
        other["id"] = json!(id);
        other[field] = value;
        other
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
    for seat in [&lab.issuer, &lab.elm.lead] {
        let (code, reply) = lab.run(seat, oak, "request", json!({"order": third}));
        assert_eq!((code, &reply["refs"]), (2, &json!([])), "{reply}");
    }
    assert_eq!(lab.notes(oak, "request"), requests);

    // A program that is only named is never searched for, on the path or by its old name.
    let other = lab.machine.folder().join("other/oneiron");
    script(&other, &format!("touch {}", lab.ran().display()));
    let path = format!("{}:/usr/bin:/bin", other.parent().unwrap().display());
    let env = [
        ("ONEIRON_PROGRAM", "oneiron".into()),
        ("PATH", path.into()),
        ("ONEIRON_BIN", other),
    ];
    let frame = lab.frame(oak, "request", json!({"order": third}));
    let (code, reply) = lab.launch(&oak.lead, "request", &frame, &env);
    assert_eq!((code, &reply["reason"]), (2, &json!("launch")));
}

/// Two lanes want the pool's one slot. It goes to the order that waited longest, by the order of the file within a
/// lane, and the others are told what they wait for.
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
        (1, &json!(lab.issuer.person))
    );
    let slot = lab.words(&lab.oak, &slots[0]);
    assert_eq!(
        (slot["waited_s"].is_u64(), &slot["borrowed"]),
        (true, &json!(false)),
        "{slot}"
    );
}

/// The lead alone gets the ticket of its slot, frozen, and the same one however often its list is written again.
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
    for seat in [&lab.issuer, &lab.carrier] {
        assert_eq!(lab.authorize(seat, oak, &words), (1, json!("Denied")));
    }
    let (code, frozen) = lab.authorize(&oak.lead, oak, &words);
    assert_eq!((code, &frozen["ticket"]), (0, ticket), "{frozen}");
    assert_eq!(frozen["need"], first["need"]);
    assert!(
        frozen["prompt"]
            .as_str()
            .unwrap()
            .starts_with(first["brief"].as_str().unwrap())
    );
    assert_eq!(
        frozen["inputs"],
        json!([["data/one.txt", file_hash(b"oak-1")]])
    );
    assert_eq!(frozen["model"], model_of(PLAN));
    assert_eq!(frozen["recipient"], json!(oak.lead.person));
    assert!(frozen["rule"].as_str().unwrap().starts_with("plan-v1:"));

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

/// With more slots than its own share a lane may borrow one. The issuer writes down that it did, and how long the
/// order had waited.
fn a_borrowed_start(lab: &Lab) {
    let stale = lab.frame(&lab.oak, "read", json!({}));
    lab.house(json!({"pool_slots": 4}));
    let (code, reply) = lab.launch(&lab.oak.lead, "read", &stale, &[]);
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

/// A call the vault holds for the Owner's yes is one question however often the kit asks again, and the yes makes
/// one ticket.
fn a_held_ticket_is_one_question(lab: &Lab) {
    let elm = &lab.elm;
    let ask_first = |mode: &str| {
        let row = json!({"id": name_id("held"), "about": {"Effect": "gpu.rows"}, "at": "Vault",
            "mode": mode, "whom": {"Person": elm.lead.person},
            "author": {"PolicyHolder": lab.vera}});
        lab.owner
            .act(&elm.place, "checkin.write_mode_row", json!({"Put": row}));
    };
    ask_first("AlwaysAsk");
    // The form of the job is held first, then the ticket itself.
    for steps in [1, 2] {
        for _ in 0..steps {
            assert_eq!(line(&lab.step(elm), "elm-1")["status"], "unknown");
        }
        let asks = lab.owner.act(&elm.place, "checkin.open_asks", Value::Null);
        let asks = asks["output"].as_array().unwrap();
        assert_eq!(asks.len(), 1, "{asks:?}");
        lab.owner.answer(&elm.place, &asks[0]);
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

/// Switched off, the house gives no slot and gets every one back whose job is not placed yet, ticket or not. A run
/// of the lead's step that was slower gets no ticket for a slot that went back, and an order that the list leaves
/// out is not started either.
fn no_slot_outlives_the_switch(lab: &Lab, first: &Value, second: &Value) {
    let (oak, elm) = (&lab.oak, &lab.elm);
    let [slow, met, go] = ["slow", "met", "go"].map(|name| lab.machine.folder().join(name));
    let program = program();
    let [at, on, through] = [&met, &go, &program].map(|path| path.display());
    let stop = format!("touch {at}; until [ -e {on} ]; do sleep 0.1; done");
    let lines = format!("case \"$*\" in *gpu.workload.pin*) {stop};; esac\nexec {through} \"$@\"");
    script(&slow, &lines);
    let frame = lab.frame(oak, "tick", json!({}));
    let run = lab.start(&oak.lead, "tick", &frame, &[("ONEIRON_PROGRAM", slow)]);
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

/// The vault's answer to `job authorize` is lost on its way. The kit does not know, says so, and asks what stands
/// before it goes on: the ticket is there, and stays the only one.
fn a_lost_answer_is_looked_up(lab: &Lab) {
    let elm = &lab.elm;
    let broken = lab.machine.folder().join("broken");
    broken_line(&lab.seats(), &broken, "gpu.order.authorize");
    let frame = lab.frame(elm, "tick", json!({}));
    let env = [("ONEIRON_DOOR", broken)];
    let (_, reply) = lab.launch(&elm.lead, "tick", &frame, &env);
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

/// The house clock alone redeems a ticket, with the carrier's key. The job is shut in, nothing of the request's
/// words is in what starts it, and its result is there to poll.
fn the_house_clock_redeems(lab: &Lab, withdrawn: &Value) {
    let oak = &lab.oak;
    let step = lab.step(oak);
    let [ticket, other] = ["oak-1", "oak-2"].map(|id| &line(&step, id)["ticket"]);
    assert_ne!(*ticket, withdrawn["ticket"]);
    let (_, frozen) = lab.authorize(&oak.lead, oak, &lab.dispatch(oak, "oak-1"));
    lab.bench.leave(Work {
        input: "data/one.txt",
        ticket: id(ticket),
        product: Product::Result,
        model: model_of(PLAN),
        verdict: "PASS",
    });
    let [order, running] = lab.redeem(["oak-1", "oak-2"], [ticket, other]);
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
    let result = lab.done(&oak.lead, oak, "gpu.result.read", json!({"order": order}));
    assert_eq!(result["result"]["handle"], seen["result"]);
    let bound = lab.done(&oak.lead, oak, "gpu.order.bound", json!({"order": order}));
    assert_eq!(bound["ticket"], frozen);
    assert_eq!(lab.ticket(oak, &withdrawn["ticket"])["order"], Value::Null);

    until("both launches", || {
        (lab.bench.launches() == 2).then_some(())
    });
    for plan in lab.bench.plans.lock().unwrap().iter() {
        assert!(!plan.network && plan.file_wall);
        assert!(!plan.request.args.iter().any(|arg| arg.contains("touch")));
    }
    assert!(!lab.ran().exists());
}

/// A pack that holds something shaped like a secret is refused before any of it is kept, so it starts nothing. What
/// is no settled one-file pack on an approved lane and credit is not filed either.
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
    let launches = lab.bench.launches();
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
    assert_eq!(lab.bench.launches(), launches);
}

/// A review goes to the approved credit that ends first and to nothing else. With every approved credit spent it
/// waits, its slot free again and its pack as it was. The day counts the reviews in flight and those that finished.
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
    let pack = lab.machine.folder().join("inputs/packs/b.md");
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
    for ((input, verdict), ticket) in works.into_iter().zip(tickets) {
        lab.bench.leave(Work {
            input,
            ticket: id(ticket),
            product: Product::Review,
            model: model_of(FRESH),
            verdict,
        });
    }
    let orders = lab.redeem(["older", "newer"], tickets);
    for order in &orders {
        lab.over(order);
    }
    let bound = lab.done(
        &oak.lead,
        oak,
        "gpu.order.bound",
        json!({"order": orders[0]}),
    );
    assert_eq!(bound["ticket"]["model"], model_of(FRESH));
    let step = lab.step(oak);
    assert_eq!(stands(line(&step, "older")), ("finished", "finished"));
    assert_eq!(stands(line(&step, "newer")), ("failed", "failed"));
    assert_eq!(given(&lab.pass()), ["third"]);
    assert_eq!(line(&lab.step(oak), "third")["status"], "authorised");
}

/// The host stops and starts again and every kit is a new process. Each order stands as it did, and no step
/// authorises, places or starts anything again.
fn nothing_new_after_a_restart(lab: &Lab) {
    let lanes = [&lab.oak, &lab.elm];
    let look = || {
        lanes.map(|lane| {
            let (_, seen) = lab.run(&lane.lead, lane, "read", json!({}));
            let lines = seen["refs"].as_array().unwrap().iter();
            let tickets = lines.filter(|line| line["ticket"].is_string());
            let tickets: Vec<_> = tickets
                .map(|line| lab.ticket(lane, &line["ticket"]))
                .collect();
            let forms = ["request", "pack", "release", "plan", "job", "outcome"];
            (seen, tickets, forms.map(|form| lab.notes(lane, form)))
        })
    };
    let (before, launches) = (look(), lab.bench.launches());
    assert_eq!(before.each_ref().map(|lane| lane.1.len()), [5, 1]);
    lab.restart();
    lab.pass();
    for lane in lanes {
        lab.step(lane);
    }
    assert_eq!(look(), before);
    assert_eq!(lab.bench.launches(), launches);
}

/// Neither a seat's key nor the way to it is in a reply, in a Note or in the profile.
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
    for seat in [&lab.oak.lead, &lab.elm.lead, &lab.issuer, &lab.carrier] {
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
