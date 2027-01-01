//! A home served IN THIS PROCESS, and a company at work on it: a lead, a rival lead and a carrier with keys of
//! their own, a room, a compute line, and a stand-in for the unit a detached job runs as. [`Served`] is a
//! [`Home`] whose clock and host a test holds; [`Company`] stands on it:
//!
//! ```text
//! let c = Company::open(host_home::linked::linked);
//! c.limits(&[(None, 50), (Some(&c.team.lead), 50)]);
//! let order = c.order(&c.team, "a job", 6_000);
//! let key = c.running(&order);
//! c.finish(key, 0, 2_500);
//! ```
//!
//! No pack is named here but by the words of its verbs: a test hands its packs in ([`Linking`]). Values are the
//! door's JSON, and every step is a call at a door.

pub mod clock;
#[cfg(target_os = "linux")]
pub mod native_lead;
#[cfg(target_os = "linux")]
pub mod native_seat;
pub mod table;
pub mod trainer;

use crate::cards::two_cards;
use crate::output_of;
use crate::program::{
    Home, Made, Seat, fed, files_of, given, note, now_ms, read, said, text, wait_for, with, word,
};
use core_gate::meter::Reading;
use core_gate::types::Times;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::rows::scope::Moment;
use host_job_unit::{Backend, Cause, End, Error, Observation, Plan};
use host_node::detached::Dispatch;
use host_node::door;
use host_node::forms::Forms;
use host_node::outside::local_scope::measure::Node;
use host_node::outside::local_scope::{self, LocalScope, UNIT, UnitSpec};
use host_node::outside::peaks::{CardWatch, Cards};
use host_node::program::{Linked, fenced_runner_with_forms};
use host_node::{Host, Opening};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::ops::Deref;
use std::os::unix::net::{UnixListener, UnixStream};
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// The packs a test's program links, handed to this laboratory.
pub type Linking = fn() -> Linked;

/// An id of a test's own.
pub fn id(label: &str) -> Id {
    Id::of(Purpose::new("proofs.seats"), &[label.as_bytes()])
}

/// `seen` shows `wanted`: every field that is named has that value, at any depth; a list is the whole list.
#[track_caller]
pub fn shows(seen: &Value, wanted: Value) {
    fn fits(seen: &Value, wanted: &Value) -> bool {
        match (seen, wanted) {
            (Value::Object(seen), Value::Object(wanted)) => wanted
                .iter()
                .all(|(name, value)| seen.get(name).is_some_and(|seen| fits(seen, value))),
            (Value::Array(seen), Value::Array(wanted)) => {
                seen.len() == wanted.len()
                    && seen
                        .iter()
                        .zip(wanted)
                        .all(|(seen, wanted)| fits(seen, wanted))
            }
            _ => seen == wanted,
        }
    }
    assert!(fits(seen, &wanted), "{seen}\ndoes not show\n{wanted}");
}

/// [`shows`], its fields written as JSON: `shows!(seen, {"phase": "Running", "result": null})`.
#[macro_export]
macro_rules! shows {
    ($seen:expr, $($wanted:tt)+) => {
        $crate::seats::shows(&$seen, serde_json::json!($($wanted)+))
    };
}

/// The word of a refused call: `refuses!(home.refused(&seat, verb, args) => "grant.missing_power")`.
#[macro_export]
macro_rules! refuses {
    ($call:expr => $word:expr) => {
        assert_eq!($call, $word)
    };
}

/// The bytes of an id as a caller's key, the door's JSON.
pub fn key_of(id: &Value) -> Value {
    json!(read::<Id>(id).to_stored().to_vec())
}

/// The words a door's JSON writes a plain value in postcard with (`args_raw`).
pub fn raw(value: &impl Serialize) -> String {
    hex::encode(&postcard::to_allocvec(value).expect("plain data"))
}

/// A door of the test's own while `run` runs on it: `answer` gives each request's reply, or none, and the caller finds
/// the path closed.
pub fn at_a_door<T: Send>(
    folder: &Path,
    mut answer: impl FnMut(&Value) -> Option<Value>,
    run: impl FnOnce(&Path) -> T + Send,
) -> T {
    let path = folder.join("between");
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).expect("a door of the test's own");
    thread::scope(|scope| {
        let caller = scope.spawn(|| {
            let result = std::panic::catch_unwind(AssertUnwindSafe(|| run(&path)));
            let _ = UnixStream::connect(&path);
            result
        });
        for mut stream in listener.incoming().map(|stream| stream.expect("a caller")) {
            let mut line = String::new();
            let read = BufReader::new(&stream).read_line(&mut line);
            if read.expect("a line") == 0 {
                break;
            }
            let request = serde_json::from_str(&line).expect("a request");
            if let Some(reply) = answer(&request) {
                let _ = writeln!(stream, "{reply}");
            }
        }
        caller
            .join()
            .expect("the caller")
            .unwrap_or_else(|why| resume_unwind(why))
    })
}

/// What the door at `at` replies to a request as another door took it ([`at_a_door`]).
pub fn passed_on(at: &Path, request: &Value) -> Value {
    let reply = door::ask(at, text(&request["method"]), &request["params"]);
    let mut reply = reply.expect("the door answers");
    reply["id"] = request["id"].clone();
    reply
}

/// The opening of a home that runs programs, as the program `oneiron` does: a change of [`Served::changed`].
pub fn runs_programs(opening: &mut Opening) {
    let core = core_gate::tables::core_decl().expect("the core's declaration");
    let forms = Forms::of(&core, &opening.compiled, &opening.forms);
    opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
}

/// What an opening of a served home is changed by. A test may take its home to another thread ([`at_a_door`]).
type Change = Box<dyn Fn(&mut Opening) + Send>;

/// A [`Home`] served in this process: its clock stands still until a test moves it.
pub struct Served {
    home: Home,
    linked: Linking,
    change: Change,
    serving: Option<JoinHandle<Host>>,
    host: Option<Host>,
}

impl Deref for Served {
    type Target = Home;
    fn deref(&self) -> &Home {
        &self.home
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        if let Some(serving) = self.serving.take() {
            let _ = self.home.ask("stop", json!({}));
            let _ = serving.join();
        }
    }
}

impl Served {
    /// A new vault with these packs installed, a word each, served, its clock at the machine's own time.
    pub fn with(linked: Linking, packs: &str) -> Served {
        Served::changed(linked, packs, |_| ())
    }

    /// The same, each opening of the vault changed by `change` first: a port, a network, one more pack.
    pub fn changed(
        linked: Linking,
        packs: &str,
        change: impl Fn(&mut Opening) + Send + 'static,
    ) -> Served {
        let packs: Vec<&str> = packs.split_whitespace().collect();
        Served::on(Home::copied(&packs, &[]), linked, Box::new(change))
    }

    /// A new bare vault (no packs linked) opened with `change` applied to its [`Opening`]
    /// (such as `Start::NoRootYet` or `Start::Joining`) and served in this process.
    pub fn opening_bare(change: impl Fn(&mut Opening) + Send + 'static) -> Served {
        let served = Served::on(Home::unmade(&[]), Linked::default, Box::new(change));
        // Advance the frozen test clock past the open moment so `Gate::bind_key` accepts fresh
        // WebSocket handshakes (`ReadsAnswered::since(opened)` refuses `asked <= opened`).
        served.machine.later(1);
        served
    }

    /// A home whose vault is made, served.
    fn on(home: Home, linked: Linking, change: Change) -> Served {
        home.machine.at(now_ms());
        Served::by_its_clock(home, linked, change)
    }

    /// The same, its clock where the test set it.
    fn by_its_clock(home: Home, linked: Linking, change: Change) -> Served {
        let mut served = Served {
            home,
            linked,
            change,
            serving: None,
            host: None,
        };
        served.open();
        served.home.status = served.ask("status", json!({}))["result"].take();
        served
    }

    /// The opening this home is opened with.
    pub fn opening(&self) -> Opening {
        let (mut opening, packs) = (self.machine.opening(), (self.linked)());
        opening.compiled = packs.compiled;
        opening.bodies = packs.bodies;
        opening.forms = packs.forms;
        (self.change)(&mut opening);
        opening
    }

    /// Opens the vault and serves it at both doors.
    pub fn open(&mut self) {
        self.host = Some(crate::open(self.opening()));
        self.serve();
    }

    /// Serves the open host at both doors again.
    pub fn serve(&mut self) {
        let mut host = self.host.take().expect("an open host");
        let (owner, seats) = (self.door.clone(), self.seats.clone());
        let serving = thread::spawn(move || {
            host.serve_with_seats(&owner, Some(&seats))
                .expect("the doors are served");
            host
        });
        wait_for("the doors", || {
            assert!(!serving.is_finished(), "the host ended early");
            (UnixStream::connect(&self.seats).is_ok() && UnixStream::connect(&self.door).is_ok())
                .then_some(())
        });
        self.serving = Some(serving);
    }

    /// Stops the doors and hands out the host, still open.
    pub fn stop(&mut self) -> &mut Host {
        if let Some(serving) = self.serving.take() {
            self.ask("stop", json!({}));
            self.host = Some(serving.join().expect("the host ends well"));
        }
        self.host.as_mut().expect("an open host")
    }

    /// Stops the doors and closes the vault: the folders are free afterwards.
    pub fn close(&mut self) {
        self.stop();
        self.host.take().expect("an open host").close();
    }

    pub fn reopen(&mut self) {
        self.close();
        self.open();
    }

    /// The clock 100 ms on, and one whole turn of the host with nobody at its door.
    pub fn pass(&self) {
        self.machine.later(100);
        self.ask("status", json!({}));
        thread::sleep(Duration::from_millis(55));
    }

    pub fn passes(&self, n: usize) {
        (0..n).for_each(|_| self.pass());
    }

    /// Passes until `there` gives a value.
    pub fn until<T>(&self, what: &str, mut there: impl FnMut() -> Option<T>) -> T {
        for _ in 0..200 {
            if let Some(value) = there() {
                return value;
            }
            self.pass();
        }
        panic!("no pass brought {what}")
    }
}

impl Home {
    /// The Owner sets a key at one place: the id of the act that is his signed revision.
    pub fn set_at(&self, key: &str, place: impl Serialize, value: impl Serialize) -> Value {
        let args = json!({"key": key, "place": place, "value": value});
        self.owner_act(&self.place, "setting.set", args)["receipt"]["acts"][0].take()
    }

    /// This home's machine as a caller: its own signer, the key of `keys/`.
    pub fn machine_seat(&self) -> Seat {
        Seat {
            id: self.status["machine"].clone(),
            folder: self.machine.keys(),
        }
    }

    /// A seat's call in the home's world that is done: its output and its receipt.
    pub fn act(&self, seat: &Seat, verb: &str, args: Value) -> Value {
        let mut answer = self.call_as(seat, &self.place, verb, args);
        assert_eq!(answer["result"]["answer"], "done", "{verb}: {answer}");
        answer["result"].take()
    }

    /// `oneiron hook <args>` of a seat in a room of the home's world, not yet run.
    pub fn hook(&self, seat: &Seat, room: &Value, args: &[&str]) -> Command {
        self.hook_at(seat, &self.place, room, args)
    }

    /// The same in a room of another place.
    pub fn hook_at(&self, seat: &Seat, place: &Value, room: &Value, args: &[&str]) -> Command {
        let mut command = self.program();
        command.env(door::DOOR_VAR, &self.seats);
        command.arg("--as").arg(&seat.folder).arg("hook").args(args);
        command.args(["--place", &place.to_string(), "--room", text(room)]);
        command
    }

    /// What `hook start` shows a seat in a session.
    pub fn briefing(&self, seat: &Seat, room: &Value, session: &str, query: &str) -> String {
        let args = ["start", "--session", session, "--query", query];
        said(output_of(&mut self.hook(seat, room, &args)))
    }

    /// A request note of an agent's, for the handler of this kind: its id.
    pub fn asks_for(&self, seat: &Seat, kind: &str, words: &str) -> Value {
        let (title, tag) = (
            format!("request {kind}: {words}"),
            format!("request-{kind}"),
        );
        let note = note("observation", &title, words, &["request", &tag]);
        let args = with(&note, json!({"source": "Generated"}));
        self.by(seat, "notes.create", args)["note"].take()
    }

    /// The Owner's door's reply to a request as another door took it ([`at_a_door`]).
    pub fn passes_on(&self, request: &Value) -> Value {
        passed_on(&self.door, request)
    }

    /// The word a seat's call in the home's world is refused with.
    pub fn refused(&self, seat: &Seat, verb: &str, args: Value) -> String {
        word(&self.call_as(seat, &self.place, verb, args)).to_owned()
    }

    /// Each call of the seat's, a list of `[verb, args, word]`, is refused with its word.
    #[track_caller]
    pub fn refused_each(&self, seat: &Seat, calls: Value) {
        for call in calls.as_array().expect("a list of calls") {
            let word = self.refused(seat, text(&call[0]), call[1].clone());
            assert_eq!(word, text(&call[2]), "{call}");
        }
    }

    /// The word the Owner's call in the home's world is refused with.
    pub fn owner_refused(&self, verb: &str, args: Value) -> String {
        let call = json!({"verb": verb, "args": args, "place": self.place});
        word(&self.ask("call", call)).to_owned()
    }

    /// The seat is in the room, and reads all of it.
    pub fn enters(&self, room: &Value, seat: &Seat) {
        let args = json!({"room": room, "who": seat.id, "history": "Full", "role": null});
        self.owner("scope.add_to_room", args);
    }

    /// The Owner tells the clock of leads "paused" or "resumed".
    pub fn wakes(&self, state: &str) {
        self.note("observation", state, state, &["wake-pause"]);
    }

    /// A task of the Owner's in `place`: its id.
    pub fn task(&self, place: &Value, line: &str, to: Option<&Seat>, more: Value) -> Value {
        let brief = json!({"objective": line, "intent": "", "limits": [], "read_first": [], "done_means": [], "ask_when": []});
        let args = json!({"line": line, "role": "Task", "assignee": to.map(|seat| &seat.id), "brief": brief, "parent": null, "waits_on": [],
            "due": null, "type_ref": null, "open_to_take": false, "watch": false, "origin": null, "written_from": []});
        self.owner_at(place, "tasks.create", with(&args, more))["task"].take()
    }

    /// A model `fam/<name>-1` behind one offer `name` of a provider of its own, with an account the vault signs in to
    /// or with none.
    pub fn offers(&self, name: &str, paid: &str, account: bool) {
        let login =
            account.then(|| json!({"login": id(&format!("login {name}")), "account": id(name)}));
        self.offers_with(name, paid, json!({ "login": login }), json!({}));
    }

    /// The same, with these fields put over those of its provider `prov-<name>` and of its model.
    pub fn offers_with(&self, name: &str, paid: &str, provider: Value, model: Value) {
        let (its_provider, its_model) = (format!("prov-{name}"), format!("fam/{name}-1"));
        let row = json!({
            "name": its_provider, "filler": "wire_chat", "locality": "ThirdParty",
            "host": format!("{name}.invalid"), "base_path": "/v1", "login": null,
            "codecs": {"Generate": "openai.chat"}, "requests_a_minute": 0,
            "cache": {"warm_secs": 0, "long_warm_secs": 0, "blocks": 0}, "prepaid": false,
            "sends_output_cap": false, "max_output_tokens": 0,
        });
        self.owner("model.provider.put", with(&row, provider));
        let row = json!({
            "id": its_model, "kinds": ["Generate"], "takes_images": false, "takes_audio": false,
            "context_tokens": 32_768, "max_output_tokens": 4_096,
            "descriptions": [its_model, "", "", ""], "scores": [], "retires_at": null,
            "abilities": [],
            "prices": {
                "input": 0, "output": 0, "cache_read": 0, "cache_write": 0, "image": 0,
                "audio_in_second": 0, "audio_out_second": 0,
            },
        });
        let row = with(&row, model);
        let offer = json!({
            "name": name, "model": its_model, "provider": its_provider, "wire_model": name,
            "kinds": row["kinds"], "paid": paid,
        });
        self.owner("model.model.put", row);
        self.owner("model.offer.put", offer);
    }

    /// The Owner's order of offers for hard work: his signed rule.
    pub fn house_order(&self, offers: &[&str]) -> Value {
        let list: Vec<Value> = offers.iter().map(|offer| json!({"Text": offer})).collect();
        let hard = json!({"Map": {"build.hard": {"List": list}, "review.hard": {"List": list}}});
        self.set_at("model.roles", "Vault", hard)
    }

    /// A team whose lead and carrier are the clock's `company`, in a room of their own; the pack of the jobs may read
    /// their tasks.
    pub fn team(&self, company: &str, maxima: Value) -> Team {
        let lead = self.seat(&format!("lead-{company}"));
        let carrier = self.seat(&format!("carrier-{company}"));
        let room = self.room(&[&lead, &carrier]);
        self.member(&lead);
        let grant = self.grant_of(&lead, LEAD, maxima);
        self.grant_of(&carrier, CARRIER, json!({}));
        let jobs = json!(pack_holder(&Name::new("gpu")));
        self.give(
            jobs,
            &["tasks.get", "tasks.brief", "memory.read", "model.offers"],
        );
        Team {
            lead,
            carrier,
            room,
            grant,
        }
    }

    /// An ordinary Grant of these powers, a word each, that may draw on lines up to these maxima.
    pub fn grant_of(&self, seat: &Seat, powers: &str, maxima: Value) -> String {
        let powers: Vec<&str> = powers.split_whitespace().collect();
        given(&self.owner_act(&self.place, "grant.give", json!({"holder": seat.holder(), "role": null, "powers": powers, "reach": {"At": self.place}, "kind": "Ordinary", "line_maxima": maxima, "widens": null})))
    }

    /// A line of the Owner's in the home's world, in this class and unit, with his cap: its id.
    pub fn opens_line(&self, class: &str, unit: &str, cap: u64) -> Value {
        let spec = json!({
            "payer": self.first_person(), "unit": {"class": class, "name": unit},
            "place": self.place, "issuer": null,
        });
        let line = self.owner("line.open", spec);
        self.set_at("line.cap", json!({ "Item": line }), json!({ "Int": cap }));
        line
    }

    /// This machine runs the jobs of the home's world in its local scope: how often it looks for orders to place, and how
    /// often after those it serves.
    pub fn runs_jobs(&self, places: &Trigger, serves: &Trigger) {
        let machine = json!({"Machine": self.status["machine"]});
        let own = [
            "gpu.result.observe",
            "gpu.result.finish",
            "gpu.report.intake",
        ];
        self.give(
            json!({"kind": "Machine", "id": self.status["machine"]}),
            &own,
        );
        self.set("gpu.loop.place_every", json!(places.to_value()));
        self.set("gpu.loop.serve_every", json!(serves.to_value()));
        let filler = json!({"Text": "linux-scope"});
        self.set_at("gpu.scope.filled_by", &machine, filler);
        self.set_at("gpu.machine.execution", &machine, json!({"Name": "on"}));
    }

    /// The ticket of a job: a task the Owner makes and the lead dispatches to the carrier, the lead's request note,
    /// a workload pinned, and an order for this machine. `change` alters the pin and the order before they are used.
    /// Nothing is authorized yet ([`Home::authorized`]).
    pub fn ticket(
        &self,
        team: &Team,
        label: &str,
        cutoff_ms: u64,
        change: impl FnOnce(&mut Value, &mut Value),
    ) -> Value {
        let task = self.task(&self.place, label, None, json!({}));
        self.ticket_to(team, (&task, &team.carrier), label, cutoff_ms, change)
    }

    /// The same of a task that stands, which the lead dispatches to this seat.
    pub fn ticket_to(
        &self,
        team: &Team,
        (task, to): (&Value, &Seat),
        label: &str,
        cutoff_ms: u64,
        change: impl FnOnce(&mut Value, &mut Value),
    ) -> Value {
        let gives = json!({"gives": [{"task": task, "to": to.id}]});
        self.by(&team.lead, "tasks.dispatch", gives);
        let given = self.dispatched(&team.lead, task);
        let ticket = id(label);
        let words = format!("ticket:{}", ticket.to_hex());
        let request = self.asks_for(&team.lead, "job", &words);
        let (now, input) = (self.machine.now().max(now_ms()), file_hash(INPUT));
        let spec = unit_spec();
        let mut pin = json!({"scope_form": UNIT, "spec": postcard::to_allocvec(&spec).expect("plain data"), "args": [ENTRY, DATA, hex::encode(&input), "local-unit", "1", "exact"],
            "outputs": ["RESULT", "VERDICT", "COMPLETE"], "network": "none", "require": [], "retry_safe": false, "resumable": false,
            "request": {"threads": 2, "memory_mib": 64, "disk_mib": 128, "devices": [], "tools": [], "whole_machine": false}});
        let mut order = json!({"workload": null, "request": null, "cutoff_ms": cutoff_ms, "limits": {"machines": [self.status["machine"]], "devices": [], "caps": []},
            "wishes": {"machine": null, "warm": [], "role": ""}, "class": "Normal", "wait": {"Until": now + cutoff_ms + 600_000}, "retry_on": [], "rent_from": null, "after": null, "output_to": request});
        change(&mut pin, &mut order);
        order["workload"] = self.by(&team.lead, "gpu.workload.pin", pin.clone())["workload"].take();
        json!({"ticket": ticket, "assignment": given, "need": label, "prompt": format!("run {label}"), "difficulty": "Hard", "deliverable": pin["outputs"][0],
            "target": {"place": self.place, "lead": team.lead.id, "carrier": team.carrier.id, "room": team.room, "request": request, "task": task, "dispatch": given["given"], "attempt": given["attempt"], "grant": team.grant},
            "budget": cutoff_ms.div_ceil(1_000), "unit": "second", "deadline": now + cutoff_ms + 1_200_000, "entry": ENTRY, "inputs": [[DATA, input]],
            "model": "local-unit", "revision": "1", "rule": "exact", "verdict_file": "VERDICT", "recipient": team.lead.id, "order": order})
    }

    /// How a task was dispatched, as the pack of the jobs reads it: the suffix a reader asks `tasks.get` for.
    pub fn dispatched(&self, reader: &Seat, task: &Value) -> Value {
        // The suffix's form is the pack's: it is named by the field of a [`Dispatch`] that has it.
        type Form<T> = fn(Dispatch) -> T;
        fn decoded<T: DeserializeOwned + Serialize>(_: Form<T>, bytes: &[u8]) -> Value {
            json!(crate::decode::<Option<T>>(bytes).expect("the task is dispatched"))
        }
        let ask = json!({"verb": "tasks.get", "place": self.place, "args_raw": raw(&(read::<Id>(task), true))});
        let answer = self.tell_as(reader, ask);
        let bytes = hex::decode_vec(text(&answer["result"]["output_raw"])).expect("hex");
        let (body, length) = bytes.split_last_chunk::<4>().expect("the suffix's length");
        let from = body.len() - u32::from_le_bytes(*length) as usize;
        decoded(|dispatch| dispatch.assignment, &body[from..])
    }

    /// The words of `oneiron job authorize` for a job whose offer is still to be chosen, of a task that stands and the
    /// seat it is dispatched to ([`Home::ticket_to`]): a ticket without what the choice fills in. `product` is what the
    /// worker hands in: "Result", "Review" or "Ideas".
    pub fn dispatch_to(
        &self,
        team: &Team,
        work: (&Value, &Seat),
        label: &str,
        cutoff_ms: u64,
        product: &str,
        more: Value,
    ) -> Value {
        let mut ticket = self.ticket_to(team, work, label, cutoff_ms, |pin, _| {
            pin["outputs"][0] = json!(product.to_uppercase());
            pin["args"] = json!(pin["args"].as_array().expect("its words")[..3]);
        });
        let chosen = "deliverable budget model revision rule verdict_file recipient";
        let fields = ticket.as_object_mut().expect("a ticket");
        chosen
            .split(' ')
            .for_each(|field| drop(fields.remove(field)));
        let own = json!({"role": "build", "effort": "high", "offer": null, "product": product});
        with(&with(&ticket, own), more)
    }

    /// `oneiron job authorize` of the team's lead in `place`, with these words on its input.
    pub fn authorize(&self, team: &Team, place: &Value, words: &str) -> Output {
        let mut command = self.program();
        command.env(door::DOOR_VAR, &self.seats);
        command.arg("--as").arg(&team.lead.folder);
        command.args([
            "job",
            "authorize",
            "--args-stdin",
            "--place",
            &place.to_string(),
        ]);
        fed(&mut command, words.as_bytes())
    }

    /// The authorized ticket of a dispatch.
    pub fn chosen(&self, team: &Team, dispatch: &Value) -> Value {
        let ticket = said(self.authorize(team, &self.place, &dispatch.to_string()));
        serde_json::from_str(&ticket).expect("a ticket")
    }

    /// The lead authorizes the ticket.
    pub fn authorized(&self, team: &Team, ticket: &Value) {
        let named = self.by(&team.lead, "gpu.order.authorize", ticket.clone());
        assert_eq!(named, ticket["ticket"]);
    }

    /// The lead cancels an order no machine placed, and this machine publishes that end: the kept result. The pack
    /// keeps `last: null` for a cancel before the placement alone, so the order is one no pass can place first, as
    /// one of [`Company::waiting_order`]: an order that a pass may place makes this end a race.
    pub fn called_off(&self, team: &Team, order: &Value) -> Value {
        let cancel = json!({"order": order, "why": "gpu.cancelled", "key": null});
        self.by(&team.lead, "gpu.order.cancel", cancel);
        let finish = json!({"order": order, "last": null, "verdict": "gpu.cancelled"});
        self.by(&self.machine_seat(), "gpu.result.finish", finish)
    }

    /// One limit of the Owner's on a line of this provider, class and unit: for the whole place, or one person.
    pub fn limit_on(&self, line: [&str; 3], person: Option<&Seat>, cap: u64) -> Value {
        let [provider, class, unit] = line;
        let payer = self.first_person();
        let line = json!({"provider": provider, "payer": payer, "class": class, "unit": unit});
        let person = person.map(|seat| &seat.id);
        let scope = json!({
            "line": line, "place": self.place, "account": null, "person": person,
            "tree": null, "project": null, "purpose": null,
        });
        json!({
            "scope": scope, "aliases": [], "owner": payer, "kind": "Authority",
            "from": 0, "until": u64::MAX / 2, "zone": "UTC", "windows": [], "cap": cap,
            "max_price": null, "slots": null, "permission": id("permission"),
        })
    }

    /// The Owner signs limits as the first revision of the document `source`.
    pub fn sign(&self, source: &str, limits: Vec<Value>) {
        let change = json!({
            "source": source, "place": self.place, "revision": 1, "replaces": null,
            "words": "The limits of the unit.", "spoken_at": self.machine.now(),
            "limits": limits,
        });
        self.owner("budget.limits.change", change);
    }

    /// The carrier places the order of an authorized ticket: its id.
    pub fn placed(&self, team: &Team, ticket: &Value) -> Value {
        self.by(&team.carrier, "gpu.order.place_bound", json!({"ticket": ticket["ticket"], "request": ticket["target"]["request"], "expected": ticket}))["order"].take()
    }
}

/// The two seats a job goes between, their room, and the lead's Grant its tickets name.
pub struct Team {
    pub lead: Seat,
    pub carrier: Seat,
    pub room: Value,
    pub grant: String,
}

/// What a lead of a [`Company`] may do beside a member's own work.
pub const LEAD: &str = "\
    memory.read model.offers tasks.get tasks.brief tasks.dispatch notes.create gpu.workload.pin \
    gpu.order.authorize gpu.order.place gpu.order.read gpu.order.list gpu.order.by_key gpu.order.bound \
    gpu.order.for_ticket gpu.order.cancel gpu.output.read gpu.order.status gpu.result.read gpu.report.page \
    gpu.report.ack talk.turn.post talk.read.room talk.read.turn setting.read";

/// What a carrier may do: nothing that authorizes, and nothing that pays.
pub const CARRIER: &str = "\
    memory.read tasks.get tasks.brief gpu.order.by_key gpu.order.place_bound gpu.result.delivery \
    gpu.result.reconcile talk.turn.job_end talk.wake.read talk.wake.take talk.read.place_asks \
    talk.turn.carry_answer";

const ENTRY: &str = "bin/worker";
const DATA: &str = "data/in.txt";
const WORKER: &[u8] = b"#!/bin/sh\nexit 0\n";
const INPUT: &[u8] = b"pinned input\n";

/// What the unit of a [`Home::ticket`] runs: the entry and its one input, pinned.
fn unit_spec() -> UnitSpec {
    UnitSpec {
        entry: ENTRY.into(),
        pin: ContentHash::of(WORKER),
        inputs: vec![(DATA.into(), ContentHash::of(INPUT))],
        tasks: 16,
        grace_ms: 1_000,
    }
}

/// The files of such a unit in the mirror, and the scope's other folders: an empty file makes each.
fn unit_files() -> Made {
    let pinned = [("mirror/bin/worker", WORKER), ("mirror/data/in.txt", INPUT)];
    let mut files: Made = pinned
        .map(|(name, bytes)| (name.to_string(), 0o600, bytes.to_vec()))
        .into();
    files.extend(["state", "scratch"].map(|name| (format!("{name}/made"), 0o600, vec![])));
    files
}

/// A served home where jobs run: the packs of a build installed, a team and a rival team at one carrier, a compute
/// line of 200 seconds, and the unit's stand-in behind the local scope. No limit is signed yet.
pub struct Company {
    pub home: Served,
    pub team: Team,
    /// Another lead in the same room, with the same powers under a Grant of their own.
    pub rival: Team,
    pub line: Value,
    pub unit: Arc<Unit>,
}

impl Deref for Company {
    type Target = Served;
    fn deref(&self) -> &Served {
        &self.home
    }
}

impl Company {
    /// The company, the Owner's rule naming the team's lead as the one the room's items go to.
    pub fn open(linked: Linking) -> Company {
        let company = Company::of_equals(linked);
        company.carries(&company.team.room, &company.team.lead, &[]);
        company
    }

    /// The company on a machine with two cards ([`two_cards`]) that its scope reads, as the program serves one: the offer
    /// names the cards and the tools, and a unit's end tells what it ran on.
    pub fn with_cards(linked: Linking) -> Company {
        let company = Company::on(linked, |home| {
            let release = ("kernel/sys/kernel/osrelease", b"6.8.0-90-generic\n");
            home.put(&vec![(release.0.to_string(), 0o600, release.1.to_vec())]);
            Some(Node::at(home.file("kernel")).with_programs(two_cards()))
        });
        company.carries(&company.team.room, &company.team.lead, &[]);
        let machine = json!({"kind": "Machine", "id": company.status["machine"]});
        company.give(machine, &["gpu.machine.report"]);
        company
    }

    /// The company with no such rule: two leads alike.
    pub fn of_equals(linked: Linking) -> Company {
        Company::on(linked, |_| None)
    }

    /// The company of equals on a machine that its scope reads by this node, or does not read. Made once in this process
    /// and copied for each test: the same people, room and line, in folders of its own.
    fn on(linked: Linking, node: fn(&Home) -> Option<Node>) -> Company {
        static MADE: OnceLock<(Made, Value)> = OnceLock::new();
        let (files, facts) = MADE.get_or_init(|| Company::made(linked));
        let mut home = Home::unmade(&[]);
        home.put(files);
        home.place = facts["place"].clone();
        let seat = |label: &str| Seat {
            id: facts[label].clone(),
            folder: home.file(label),
        };
        let team = |label: &str| Team {
            lead: seat(label),
            carrier: seat("carrier-pine"),
            room: facts["room"].clone(),
            grant: text(&facts[format!("grant of {label}")]).to_owned(),
        };
        let (team, rival, unit) = (team("lead-pine"), team("rival"), Arc::new(Unit::default()));
        let scope = scope_of(&home, &facts["machine"], &team, &facts["line"]);
        let (backend, node, cards) = (unit.clone(), node(&home), unit.card_watch());
        let change = move |opening: &mut Opening| {
            let (scope, backend, cards) = (scope.clone(), backend.clone(), cards.clone());
            let installed =
                local_scope::install_watching(opening, scope, backend, node.clone(), cards);
            installed.expect("the local scope")
        };
        Company {
            home: Served::on(home, linked, Box::new(change)),
            team,
            rival,
            line: facts["line"].clone(),
            unit,
        }
    }

    /// Run the team's trusted test script under the house supervisor. The default
    /// supervisor needs unprivileged user namespaces, unavailable on some builders.
    #[cfg(target_os = "linux")]
    pub fn house_profile(&self, harness: &str) -> PathBuf {
        use std::fs;

        let path = self.profile(&self.team, harness, &[]);
        let made = self.team.lead.folder.with_added_extension("made");
        let mut lead = fs::OpenOptions::new().append(true).open(made).unwrap();
        writeln!(lead, "harness_hold=house").unwrap();
        let mut profile: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        profile["harness_hold"] = json!("house");
        fs::write(&path, profile.to_string()).unwrap();
        host_node::clock::read_profile(&path).expect("a house clock profile");
        path
    }

    /// The local scope this machine serves: what `run --local-scope` reads, as its own type.
    pub fn scope(&self) -> LocalScope {
        scope_of(self, &self.status["machine"], &self.team, &self.line)
    }

    /// The files of a company, and the ids of what is in it.
    fn made(linked: Linking) -> (Made, Value) {
        let mut home = Served::with(
            linked,
            "talk notes tasks model wire_chat budget linux-scope gpu",
        );
        home.never_ask();
        let line = home.opens_line("ComputeSeconds", "second", 200);
        let maxima = json!({(text(&line)): 200});
        let team = home.team("pine", maxima.clone());
        let rival = home.seat("rival");
        home.member(&rival);
        home.enters(&team.room, &rival);
        let grant = home.grant_of(&rival, LEAD, maxima);
        let (period_ms, first) = (50, None);
        let often = Trigger::Every { period_ms, first };
        home.runs_jobs(&often, &often);
        home.offers("alpha", "Plan", true);
        home.house_order(&["alpha"]);
        home.wake_limits(1, 60);
        home.wakes("resumed");
        let facts = json!({"place": home.place, "machine": home.status["machine"], "line": line, "room": team.room, "lead-pine": team.lead.id, "carrier-pine": team.carrier.id, "rival": rival.id, "grant of lead-pine": team.grant, "grant of rival": grant});
        home.close();
        let mut files = files_of(home.machine.folder(), home.machine.folder());
        files.extend(unit_files());
        (files, facts)
    }

    /// The Owner's switch of this machine, "on" or "off", and the passes until the machine's own offer says so.
    pub fn execution(&self, state: &str) {
        let machine = json!({"Machine": self.status["machine"]});
        self.set_at("gpu.machine.execution", machine, json!({"Name": state}));
        self.passes(2);
    }

    /// The Owner's cap of the compute line.
    pub fn cap(&self, seconds: u64) {
        let cap = json!({"Int": seconds});
        self.set_at("line.cap", json!({"Item": self.line}), cap);
    }

    /// [`Home::dispatch_to`] of a new task and the team's carrier.
    pub fn dispatch(&self, team: &Team, label: &str, product: &str, more: Value) -> Value {
        let task = self.task(&self.place, label, None, json!({}));
        self.dispatch_to(team, (&task, &team.carrier), label, 8_000, product, more)
    }

    /// A detached job of the team's, chosen, authorized and placed: its ticket and its order.
    pub fn detached(&self, team: &Team, label: &str) -> (Value, Value) {
        let ticket = self.chosen(team, &self.dispatch(team, label, "Result", json!({})));
        let order = self.placed(team, &ticket);
        (ticket, order)
    }

    /// One limit of the Owner's on the compute line: for the whole place, or one person.
    pub fn limit(&self, person: Option<&Seat>, cap: u64) -> Value {
        self.limit_on(["linux-scope", "ComputeSeconds", "second"], person, cap)
    }

    /// The Owner signs plain caps: the place's, and each named person's.
    pub fn limits(&self, caps: &[(Option<&Seat>, u64)]) {
        let limits = caps.iter().map(|(person, cap)| self.limit(*person, *cap));
        self.sign("caps", limits.collect());
    }

    /// Caps nobody reaches.
    pub fn ample(&self) {
        let [lead, rival] = [&self.team, &self.rival].map(|team| Some(&team.lead));
        self.limits(&[(None, 200), (lead, 200), (rival, 200)]);
    }

    /// A job of the team's, authorized and placed: the order's id.
    pub fn order(&self, team: &Team, label: &str, cutoff_ms: u64) -> Value {
        self.order_of(team, &self.ticket(team, label, cutoff_ms, |_, _| ()))
    }

    /// The same job that no machine takes: it wishes a warm input that is no cache, and no machine holds it. That
    /// reason (`gpu.warm_input_absent`) clears by waiting, so a pass leaves the order open, neither placed nor given
    /// up while its wait lasts: whenever a pass comes, it is still before its placement when it is called off
    /// ([`Home::called_off`]).
    pub fn waiting_order(&self, team: &Team, label: &str, cutoff_ms: u64) -> Value {
        let ticket = self.ticket(team, label, cutoff_ms, |_, order| {
            order["wishes"]["warm"] = json!([{"name": "held by no machine", "is_cache": false}]);
        });
        self.order_of(team, &ticket)
    }

    pub fn order_of(&self, team: &Team, ticket: &Value) -> Value {
        self.authorized(team, ticket);
        self.placed(team, ticket)
    }

    /// The order as the Owner reads it.
    pub fn read(&self, order: &Value) -> Value {
        self.owner("gpu.order.read", json!({"order": order}))
    }

    /// The order's newest attempt, when it is in this phase: its key.
    pub fn attempt(&self, order: &Value, phase: &str) -> Option<Id> {
        let attempts = self.read(order)["attempts"].take();
        let newest = &attempts.as_array()?.last()?[1];
        (newest["phase"] == phase).then(|| read(&newest["key"]))
    }

    /// Passes until the order's newest attempt is in this phase: its key.
    pub fn reach(&self, order: &Value, phase: &str) -> Id {
        self.until(&format!("the phase {phase}"), || self.attempt(order, phase))
    }

    pub fn running(&self, order: &Value) -> Id {
        self.reach(order, "Running")
    }

    /// The attempt's unit ends by itself, `ran_ms` after its start; the clock stands just past it.
    pub fn finish(&self, attempt: Id, exit: i32, ran_ms: u64) {
        self.ended(attempt, Cause::Exited, Some(exit), ran_ms);
    }

    pub fn ended(&self, attempt: Id, cause: Cause, exit: Option<i32>, ran_ms: u64) {
        let empty = self.unit.end(attempt, cause, exit, ran_ms);
        self.machine.at(self.machine.now().max(empty + 100));
    }

    /// The worker's files: the ticket's product, its verdict, and the word that it is complete.
    pub fn hands_in(&self, attempt: Id, ticket: &Value, words: &str, verdict: &str) {
        let folder = self.file("scratch").join(attempt.to_hex());
        let name = text(&ticket["deliverable"]);
        let product = format!("{}{}", &name[..1], name[1..].to_lowercase());
        let digest = file_hash(words.as_bytes());
        let complete = json!({"ticket": ticket["ticket"], "product": product, "digest": digest, "reported_model": "fam/alpha-1@rev"}).to_string();
        for (name, words) in [(name, words), ("VERDICT", verdict), ("COMPLETE", &complete)] {
            std::fs::write(folder.join(name), words).expect("an output");
        }
    }

    /// Passes until the order's result is kept: `gpu.result.read` as the team's lead sees it.
    pub fn result(&self, order: &Value) -> Value {
        self.until("the result", || {
            let seen = self.by(&self.team.lead, "gpu.result.read", json!({"order": order}));
            (!seen["result"].is_null() && !seen["report"].is_null()).then_some(seen)
        })
    }

    /// A job run from its order to its kept result, the worker's files in place: the result.
    pub fn done(&self, ticket: &Value, order: &Value, words: &str, verdict: &str) -> Value {
        let attempt = self.running(order);
        self.hands_in(attempt, ticket, words, verdict);
        self.finish(attempt, 0, 1_100);
        self.result(order)
    }

    /// The Gate's own reading of an attempt's hold; the doors are shut for it and served again.
    pub fn metered(&mut self, attempt: Id) -> Option<Reading> {
        let recording = Moment(self.machine.now());
        let now = Times {
            recording,
            authority: recording,
        };
        let reading = self.home.stop().gate().read_metered(attempt, now);
        self.home.serve();
        reading.expect("the reading")
    }

    /// What is held and what is spent of the compute line.
    pub fn line(&self) -> (u64, u64) {
        let seen = self.owner("line.read", json!({"line": self.line}));
        (read(&seen["held"]), read(&seen["spent"]))
    }
}

/// The local scope of a company's machine: its folders are the home's, and its jobs the team's.
fn scope_of(home: &Home, machine: &Value, team: &Team, line: &Value) -> LocalScope {
    LocalScope {
        machine: read(machine),
        place: read(&home.place),
        room: read(&team.room),
        lead: read(&team.lead.id),
        mirror: home.file("mirror"),
        state: home.file("state"),
        scratch: home.file("scratch"),
        account: "worker-acct".into(),
        line: read(line),
        unit: Name::new("second"),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn private(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
        .expect("a private folder");
}

/// Runs the body of the test `name` in a process of its own: this test program, asked for that test alone. What the
/// home's door says on its standard error while the body runs is that process's, so the line the test program prints
/// of the test stands alone; a body that failed fails the test with what its process said.
pub fn apart(name: &str, body: impl FnOnce()) {
    const APART: &str = "PROOFS_HOST_APART";
    if std::env::var_os(APART).is_some() {
        return body();
    }
    let program = std::env::current_exe().expect("this test program");
    let mut test = Command::new(program);
    test.args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(APART, name);
    let ran = output_of(&mut test);
    let (out, err) = (
        String::from_utf8_lossy(&ran.stdout),
        String::from_utf8_lossy(&ran.stderr),
    );
    let err: Vec<&str> = err
        .lines()
        .filter(|line| !line.starts_with("door."))
        .collect();
    assert!(
        ran.status.success(),
        "{name} failed in its own process:\n{out}\n{}",
        err.join("\n")
    );
}

/// The stand-in for the machine's service manager: it starts nothing, keeps what it was asked, and shows each unit
/// as a test says ([`Unit::end`], [`Unit::show`]); live when nothing was said. A test that tells it to
/// ([`Unit::runs_entries`]) has each launched entry really run, on this machine's own CPU. It stands in for the cards'
/// tool too ([`Unit::card_watch`]).
#[derive(Default)]
pub struct Unit(Mutex<Units>, Arc<Mutex<Card>>);

/// The stand-in for the cards' tool and for what of the unit's processes it sees: every entry that runs is on one card,
/// `card-a`, and so is each process a test plants there ([`Unit::plants_a_process_on_the_card`]).
#[derive(Default)]
struct Card {
    /// Each entry that runs now, by its attempt: its process and its working folder.
    running: BTreeMap<Id, (u32, PathBuf)>,
    planted: Vec<u32>,
    /// The attempt the scope looks at now.
    asking: Option<Id>,
}

fn on_the_card(card: &Mutex<Card>) -> MutexGuard<'_, Card> {
    card.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Units {
    plans: Vec<Plan>,
    owner_readable: Vec<PathBuf>,
    launch_owner_readable: Vec<Vec<PathBuf>>,
    stops: Vec<Id>,
    seen: BTreeMap<Id, Observation>,
    /// The answer of the next launch is lost.
    lost: bool,
    /// Whether a launch runs its entry, and what each that ran has printed.
    runs: bool,
    ran: BTreeMap<Id, Output>,
    /// Whether a launch runs its entry beside the test, and each that still runs so.
    alongside: bool,
    running: BTreeMap<Id, std::thread::JoinHandle<Output>>,
}

impl Unit {
    fn units(&self) -> MutexGuard<'_, Units> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every launch, in order.
    pub fn launches(&self) -> Vec<Plan> {
        self.units().plans.clone()
    }

    /// The Owner-named extra readable paths currently handed to this unit backend.
    pub fn owner_readable(&self) -> Vec<PathBuf> {
        self.units().owner_readable.clone()
    }

    /// The Owner-named extra readable paths in force at each launch, in order.
    pub fn launch_owner_readable(&self) -> Vec<Vec<PathBuf>> {
        self.units().launch_owner_readable.clone()
    }

    /// How often this attempt was asked to stop.
    pub fn stops(&self, attempt: Id) -> usize {
        let stops = &self.units().stops;
        stops.iter().filter(|key| **key == attempt).count()
    }

    pub fn show(&self, attempt: Id, seen: Observation) {
        self.units().seen.insert(attempt, seen);
    }

    /// The attempt's tree is empty `ran_ms` after its start: that moment.
    pub fn end(&self, attempt: Id, cause: Cause, exit: Option<i32>, ran_ms: u64) -> u64 {
        let mut units = self.units();
        let of_it = |plan: &&Plan| plan.request.key == attempt;
        let plan = units
            .plans
            .iter()
            .rfind(of_it)
            .expect("the unit was launched");
        let (key, unit, start) = (attempt, plan.unit.clone(), plan.start);
        let empty = Moment(start.0 + ran_ms);
        let release = id(&format!("{} is empty at {}", attempt.to_hex(), empty.0));
        let end = End {
            key,
            unit,
            start,
            empty,
            cause,
            exit,
            release,
        };
        units.seen.insert(attempt, Observation::Empty(end));
        empty.0
    }

    /// The answer of the next launch is lost, and nothing can be said of its unit until a test shows it.
    pub fn loses_the_next_answer(&self) {
        self.units().lost = true;
    }

    /// From now on a launch runs the unit's entry to its end before it answers, and the unit ended as the entry did.
    pub fn runs_entries(&self) {
        self.units().runs = true;
    }

    /// What this attempt's entry printed, and how it ended; `None` when none ran.
    pub fn ran(&self, attempt: Id) -> Option<Output> {
        self.units().ran.get(&attempt).cloned()
    }

    /// From now on a launch starts the unit's entry and answers at once, as a machine does: the unit is live while the
    /// entry runs beside the test, and once it ended, the unit ended as the entry did.
    pub fn runs_entries_alongside(&self) {
        self.units().alongside = true;
    }

    /// The entry of this attempt runs beside the test still.
    pub fn is_running(&self, attempt: Id) -> bool {
        self.units().running.contains_key(&attempt)
    }

    /// The watch on the cards the scope of this machine reads by: the process of each entry that runs, and a tool that
    /// says each of them is on `card-a`, with every process a test planted there. An entry that waits for a look (a file
    /// `card.wanted` in its working folder) is told when the scope looked at it (`card.looked` beside it).
    pub fn card_watch(&self) -> CardWatch {
        let (asked, told) = (self.1.clone(), self.1.clone());
        let processes = move |key: Id| {
            let mut card = on_the_card(&asked);
            card.asking = Some(key);
            let running = card.running.get(&key);
            running.map_or_else(BTreeSet::new, |(pid, _)| BTreeSet::from([*pid]))
        };
        let cards = move || {
            let mut card = on_the_card(&told);
            let asked = card.asking.take();
            let folder = asked.and_then(|key| card.running.get(&key).map(|(_, at)| at.clone()));
            let pids = card.running.values().map(|(pid, _)| *pid);
            let pids: Vec<u32> = pids.chain(card.planted.iter().copied()).collect();
            drop(card);
            let processes: String = pids
                .iter()
                .map(|pid| format!("card-a, {pid}, 100\n"))
                .collect();
            if let Some(folder) = folder.filter(|folder| folder.join("card.wanted").exists()) {
                let _ = std::fs::write(folder.join("card.looked"), b"looked\n");
            }
            Some(Cards::of("card-a, 250.5, 61\n", &processes))
        };
        CardWatch::reading(processes, cards)
    }

    /// From now on another process is on the card, beside every entry that runs: the process `pid`.
    pub fn plants_a_process_on_the_card(&self, pid: u32) {
        on_the_card(&self.1).planted.push(pid);
    }

    /// An entry that ran beside the test and ended: the unit ends as it did.
    fn settle(&self, attempt: Id) {
        let mut units = self.units();
        let ended = units
            .running
            .get(&attempt)
            .is_some_and(|run| run.is_finished());
        if !ended {
            return;
        }
        let Some(run) = units.running.remove(&attempt) else {
            return;
        };
        let output = run.join().expect("the entry ran");
        let exit = output.status.code();
        units.ran.insert(attempt, output);
        drop(units);
        self.end(attempt, Cause::Exited, exit, 1);
    }
}

/// Runs the entry of `plan` to its end: in the plan's working folder, with its words and a bare environment, and, as
/// behind the machine's fence, with no file of the mirror in reach but the entry and the inputs that it pins. While it
/// runs, its process is on the stand-in's card.
fn run_entry(plan: &Plan, card: &Mutex<Card>) -> Output {
    let asked = &plan.request;
    let shown = asked
        .mirror
        .with_file_name(format!("shown-{}", asked.key.to_hex()));
    let inputs = asked.inputs.iter().map(|(file, _)| file);
    for file in inputs.chain([&asked.entry]) {
        let at = shown.join(file);
        std::fs::create_dir_all(at.parent().expect("a file's folder")).expect("a folder");
        // A link, not a copy: a file this process wrote just now may still be open for writing in a child of its own,
        // and then it does not start.
        std::fs::hard_link(asked.mirror.join(file), at).expect("a pinned file");
    }
    let mut entry = Command::new(shown.join(&asked.entry));
    entry.args(&asked.args).current_dir(&asked.scratch);
    entry
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = entry.spawn().expect("the entry runs");
    let on = (child.id(), asked.scratch.clone());
    on_the_card(card).running.insert(asked.key, on);
    let output = child.wait_with_output().expect("the entry runs");
    on_the_card(card).running.remove(&asked.key);
    output
}

impl Backend for Unit {
    fn isolate(&self, _: &Plan) -> Result<(), Error> {
        Ok(())
    }

    fn arm(&self, _: &Plan, _: &Path) -> Result<(), Error> {
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), Error> {
        let key = plan.request.key;
        let mut units = self.units();
        units.plans.push(plan.clone());
        let readable = units.owner_readable.clone();
        units.launch_owner_readable.push(readable);
        if std::mem::take(&mut units.lost) {
            units.seen.insert(key, Observation::Unknown);
            return Err(Error::Unknown);
        }
        units.seen.entry(key).or_insert(Observation::Live);
        if units.alongside {
            let (plan, card) = (plan.clone(), self.1.clone());
            let run = std::thread::spawn(move || run_entry(&plan, &card));
            units.running.insert(key, run);
            return Ok(());
        }
        let runs = units.runs;
        drop(units);
        if runs {
            let output = run_entry(plan, &self.1);
            let exit = output.status.code();
            self.units().ran.insert(key, output);
            self.end(key, Cause::Exited, exit, 1);
        }
        Ok(())
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, Error> {
        self.settle(plan.request.key);
        let seen = self.units().seen.get(&plan.request.key).cloned();
        Ok(seen.unwrap_or(Observation::Live))
    }

    fn stop(&self, plan: &Plan) -> Result<(), Error> {
        self.units().stops.push(plan.request.key);
        Ok(())
    }

    fn set_owner_readable(&self, paths: Vec<PathBuf>) {
        self.units().owner_readable = paths;
    }
}
