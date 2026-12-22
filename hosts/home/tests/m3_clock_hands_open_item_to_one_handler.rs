//! The linked clock, a disposable vault, and a receiver outside the clock.
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::{hex, register::Name};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::scope::Moment;
use host_home as _;
use host_node::clock::handoff::{Acceptance, Receiver, Reply, Request, source_revision};
use host_node::door::{self, OwnKey};
use pack_gpu_jobs::forms as gpu;
use pack_tasks::forms as tasks;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use tempfile::TempDir;

const LIMIT: Duration = Duration::from_secs(45);
const POLL: Duration = Duration::from_millis(100);
const KINDS: [&str; 3] = ["fetch", "queue-order", "picture"];
const COMPANY: &str = "P";

fn id(v: &Value) -> Id {
    serde_json::from_value(v.clone()).unwrap()
}
fn tag(label: &str) -> Id {
    Id::of(Purpose::new("test.handoff"), &[label.as_bytes()])
}
fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}
fn program(root: &Path) -> Command {
    let path =
        std::env::var_os("M1_PROGRAM").unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
    let mut cmd = Command::new(path);
    cmd.env_clear()
        .env("HOME", root.join("home"))
        .env("TMPDIR", root)
        .env("PATH", "/usr/bin:/bin")
        .env("M1_CONFIG", "/dev/null");
    cmd
}
fn run(cmd: &mut Command) {
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{cmd:?}: {out:?}");
}
fn alive(child: &mut Child) {
    if let Some(status) = child.try_wait().unwrap() {
        let mut text = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        panic!("child exited early: {status}: {text}");
    }
}

struct Home {
    root: TempDir,
    owner: PathBuf,
    seats: PathBuf,
    server: Child,
    status: Value,
    place: Value,
    room: Value,
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = door::ask(&self.owner, "stop", &json!({}));
        let _ = self.server.wait();
    }
}
impl Home {
    fn start() -> Self {
        // Both door paths and all receiver paths must fit in sockaddr_un even
        // when the test runner sets a long or symlinked TMPDIR.
        let root = tempfile::Builder::new()
            .prefix("handoff-")
            .tempdir_in("/tmp")
            .unwrap();
        let d = root.path();
        chmod(d, 0o700);
        for name in ["home", "new"] {
            fs::create_dir(d.join(name)).unwrap();
            chmod(&d.join(name), 0o700);
        }
        let (data, keys) = (d.join("data"), d.join("keys"));
        run(program(d)
            .arg("make")
            .arg(&data)
            .arg(&keys)
            .args(["--first-person", "Robin"]));
        let owner = door::door_in(&keys);
        let seats = d.join("seats");
        let mut server = program(d)
            .arg("run")
            .arg(data)
            .arg(keys)
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while UnixStream::connect(&seats).is_err() || UnixStream::connect(&owner).is_err() {
            alive(&mut server);
            assert!(start.elapsed() < LIMIT);
            thread::sleep(POLL);
        }
        let status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        let mut h = Self {
            root,
            owner,
            seats,
            server,
            status,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            room: Value::Null,
        };
        for pack in ["notes", "talk", "tasks", "gpu"] {
            run(program(h.root.path())
                .args(["install", pack])
                .env(door::DOOR_VAR, &h.owner));
        }
        let execution = h.vault(
            "setting.read",
            json!(pack_gpu_jobs::keys::MACHINE_EXECUTION),
        );
        assert_eq!(execution["value"], json!({"Name":"off"}));
        h.room = h.at("scope.make_room", Value::Null);
        h
    }

    fn owner_call(&self, verb: &str, args: Value, place: Value) -> Value {
        let params = json!({"verb":verb,"args":args,"place":place,"call":door::fresh_name()});
        let call = || door::ask(&self.owner, "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.vault("checkin.open_asks", Value::Null);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("{asks}")
            };
            self.vault("checkin.answer",json!({"ask":ask["ask"],"effect":ask["effect"],"reply":"ApproveOnce","proof":"ConfirmByHand"}));
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < LIMIT, "{reply}");
                thread::sleep(POLL);
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"].take()
    }
    fn at(&self, verb: &str, args: Value) -> Value {
        self.owner_call(verb, args, self.place.clone())["output"].take()
    }
    fn vault(&self, verb: &str, args: Value) -> Value {
        self.owner_call(verb, args, Value::Null)["output"].take()
    }
    fn owner_id(&self) -> Id {
        id(&self.owner_call("vault.read", Value::Null, Value::Null)["receipt"]["actor"]["id"])
    }
    fn grant(&self, holder: Value, powers: &[&str]) -> Id {
        self.give(holder, powers, json!("Ordinary"))
    }
    fn give(&self, holder: Value, powers: &[&str], kind: Value) -> Id {
        let r = self.owner_call(
            "grant.give",
            json!({
                "holder":holder, "powers":powers, "role":null, "reach":{"At":self.place},
                "kind":kind, "line_maxima":{}, "widens":null
            }),
            Value::Null,
        );
        let row = r["receipt"]["changed"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["table"] == "grant.grant")
            .unwrap();
        Id::from_stored(&serde_json::from_value::<Vec<u8>>(row["key"].clone()).unwrap()).unwrap()
    }
    fn person(&self, label: &str) -> Id {
        let invite=self.at("people.invite",json!({"kind":"Agent","label":label,"lasts":86_400_000,"by_link":false,"asks_account":false}));
        let who = id(&invite["person"]);
        self.at("people.accept", json!({"invitation":invite["invitation"]}));
        self.at(
            "scope.add_to_room",
            json!({"room":self.room,"who":who,"history":"Full","role":null}),
        );
        who
    }
    fn key_dir(&self, seat: &str) -> PathBuf {
        let folder = match seat {
            "lead" | "carrier" => format!("{seat}-{COMPANY}"),
            _ => seat.to_owned(),
        };
        self.root.path().join(folder)
    }
    fn seat(&self, label: &str) -> Id {
        let who = self.person(label);
        self.at(
            "machine.name_agent",
            json!({"agent":who,"machine":self.status["machine"],"moved_from":null}),
        );
        let key = OwnKey::make(&self.key_dir(label)).unwrap();
        self.at(
            "people.enrol_key",
            json!(key.enrol_args(
                serde_json::from_value(self.status["vault"].clone()).unwrap(),
                serde_json::from_value(json!(who)).unwrap()
            )),
        );
        who
    }
    fn invoke(&self, seat: &str, params: Value) -> Value {
        let key = OwnKey::open(&self.key_dir(seat)).unwrap();
        door::call_as(&self.seats, &key, &params.to_string())
            .unwrap()
            .0
    }
    fn raw(&self, seat: &str, verb: &str, args: &impl serde::Serialize) -> Value {
        let buf = postcard::to_allocvec(args).unwrap();
        let mut r = self.invoke(
            seat,
            json!({"verb":verb,"place":self.place,"args_raw":hex::encode(&buf)}),
        );
        assert_eq!(r["result"]["answer"], "done", "{verb}: {r}");
        r["result"].take()
    }
    fn by(&self, seat: &str, verb: &str, args: Value) -> Value {
        let mut r = self.invoke(seat, json!({"verb":verb,"place":self.place,"args":args}));
        assert_eq!(r["result"]["answer"], "done", "{verb}: {r}");
        r["result"]["output"].take()
    }
    fn control(&self, title: &str) {
        self.at(
            "notes.create",
            note("observation", title, title, json!(["wake-pause"])),
        );
    }
    fn room(&self) -> Value {
        self.at(
            "talk.read.room",
            json!({"room":self.room,"after":null,"rows":64}),
        )
    }
    fn post(&self, addressed: Value, text: &str) -> Value {
        json!({"placing":{"room":self.room,"thread":null,"head":self.room()["head"],"answers":null,"addressed":addressed,"once_for":null,"continues":null,"regenerates":null,"started_session":null},"parts":[{"text":text,"quote":null}],"end":"Complete"})
    }
}
fn holder(who: Id) -> Value {
    json!({"kind":"Person","id":who})
}
fn note(kind: &str, title: &str, text: &str, tags: Value) -> Value {
    json!({"kind":kind,"title":title,"text":text,"tags":tags,"about":[],"source":"Observed","overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"written_from":[],"origin":null})
}

// The receiver's file is its own durable evidence, independent of the clock.
struct Peer {
    receiver: Receiver,
    log: Arc<Mutex<Vec<Request>>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drop for Peer {
    fn drop(&mut self) {
        let _ = UnixStream::connect(&self.receiver.socket);
        self.worker.take().unwrap().join().unwrap();
    }
}
impl Peer {
    fn listen(h: &Home, kind: &str) -> Self {
        let person = h.person(kind);
        h.grant(holder(person), &["talk.turn.post"]);
        let socket = h.root.path().join(format!("{kind}.sock"));
        let db = socket.with_extension("receipts");
        fs::create_dir(&db).unwrap();
        let listener = UnixListener::bind(&socket).unwrap();
        chmod(&socket, 0o600);
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        let worker = thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let request: Request = serde_json::from_str(&line).unwrap();
                let reply = match &request {
                    Request::Accept { binding, .. } => {
                        let a = Acceptance {
                            binding: binding.clone(),
                            receipt: tag(&binding.key.item.to_hex()),
                        };
                        let path = db.join(binding.key.item.to_hex());
                        fs::write(path, serde_json::to_vec(&a).unwrap()).unwrap();
                        Reply::Accepted(a)
                    }
                    Request::Lookup(key) => fs::read(db.join(key.item.to_hex()))
                        .map(|b| Reply::Accepted(serde_json::from_slice(&b).unwrap()))
                        .unwrap_or(Reply::Missing),
                };
                seen.lock().unwrap().push(request);
                writeln!(stream, "{}", json!(reply)).unwrap();
            }
        });
        Self {
            receiver: Receiver { person, socket },
            log,
            worker: Some(worker),
        }
    }
    fn accepts(&self) -> Vec<Request> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|r| matches!(r, Request::Accept { .. }))
            .cloned()
            .collect()
    }
    fn acceptance(&self, item: Id) -> Acceptance {
        let path = self
            .receiver
            .socket
            .with_extension("receipts")
            .join(item.to_hex());
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }
}
struct Clock(Option<Child>);
impl Clock {
    fn start(h: &Home) -> Self {
        let d = h.root.path();
        let child = program(d)
            .args(["host", "clock"])
            .arg(d.join("profile"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Self(Some(child))
    }
    fn until(&mut self, what: &str, mut ready: impl FnMut() -> bool) {
        let start = Instant::now();
        loop {
            alive(self.0.as_mut().unwrap());
            if ready() {
                return;
            }
            assert!(start.elapsed() < LIMIT, "timed out: {what}");
            thread::sleep(POLL);
        }
    }
    fn stop(mut self) {
        let child = self.0.take().unwrap();
        run(Command::new("kill").args(["-TERM", &child.id().to_string()]));
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success() && result.stdout.is_empty(),
            "clock: {result:?}"
        );
    }
}
impl Drop for Clock {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let output = child.wait_with_output().unwrap();
            eprintln!("clock: {}", String::from_utf8_lossy(&output.stderr));
        }
    }
}

struct Lab {
    lead: Id,
    carrier: Id,
    grant: Id,
    peers: Vec<Peer>,
    h: Home,
}
impl Lab {
    fn new(kinds: &[&str]) -> Self {
        let h = Home::start();
        let lead = h.seat("lead");
        let carrier = h.seat("carrier");
        h.vault("checkin.write_mode_row",json!({"Put":{"id":tag("policy"),"about":{"Class":"checkin.class.reversible_work"},"at":"Vault","whom":"Everyone","mode":"NeverAsk","author":{"PolicyHolder":h.owner_id()}}}));
        h.at(
            "grant.give_role",
            json!({"holder":holder(lead),"role":"member","reach":{"At":h.place}}),
        );
        let grant = h.grant(
            holder(lead),
            &["gpu.order.authorize", "tasks.dispatch", "gpu.order.bound"],
        );
        h.grant(
            holder(carrier),
            &[
                "talk.wake.read",
                "talk.wake.take",
                "talk.read.place_asks",
                "talk.turn.job_end",
                "talk.turn.carry_answer",
            ],
        );
        h.grant(
            holder(carrier),
            &["gpu.order.place_bound", "tasks.get", "tasks.brief"],
        );
        h.grant(
            json!(pack_holder(&pack_gpu_jobs::PACK)),
            &["tasks.get", "tasks.brief", "memory.read"],
        );
        let peers = kinds.iter().map(|kind| Peer::listen(&h, kind)).collect();
        let lab = Self {
            lead,
            carrier,
            grant,
            peers,
            h,
        };
        lab.route(kinds);
        lab.profile();
        lab
    }
    fn route(&self, kinds: &[&str]) {
        let h = &self.h;
        let world = h.place["world"].as_str().unwrap();
        let mut handlers = json!({
            "ask":{"Map":{"via":{"Text":"relay"},"accepts":{"List":[{"Text":"ask"}]}}},
            "job":{"Map":{"via":{"Text":"ticket"},"accepts":{"List":[{"Text":"job"}]}}}
        });
        for (kind, peer) in kinds.iter().zip(&self.peers) {
            handlers[*kind] = json!({"Map":{"via":{"Text":"person"},"to":{"Text":peer.receiver.person},"accepts":{"List":[{"Text":kind}]}}});
        }
        let key = format!("{world}:*:*:*");
        let entry =
            json!({"room":{"Text":h.room},"lead":{"Text":self.lead},"handlers":{"Map":handlers}});
        let carry = h.at(
            "setting.set",
            json!({"key":"talk.carry","place":"Vault","value":{"Map":{(key):{"Map":entry}}}}),
        );
        assert_eq!(carry["signed"], true);
        let limits = json!({"gap_s":{"Int":60},"per_hour":{"Int":3},"deadline_s":{"Int":120}});
        h.at("setting.set",json!({"key":"talk.wake.clock","place":"Vault","value":{"Map":{(world):{"Map":limits}}}}));
    }
    fn profile(&self) {
        let h = &self.h;
        let d = h.root.path();
        let harness = d.join("stand-in");
        fs::write(&harness,"#!/bin/sh\ncat >/dev/null\ntouch ../running\nwhile ! test -f ../leave; do sleep .05; done\necho 'Recorded requests.'\n").unwrap();
        chmod(&harness, 0o700);
        let cmd = program(d);
        let path = Path::new(cmd.get_program());
        let lead_key = h.key_dir("lead");
        let carrier_key = h.key_dir("carrier");
        let mcp = json!({"mcpServers":{"oneiron":{
            "command":path, "args":["--as",lead_key,"mcp"],
            "env":{
                "ONEIRON_DOOR":h.seats, "ONEIRON_PLACE":h.place.to_string(),
                "ONEIRON_ROOM":h.room, "ONEIRON_HARNESS":"claude-code", "ONEIRON_MODEL":"unknown"
            }
        }}});
        fs::write(d.join("new/.mcp.json"), mcp.to_string()).unwrap();
        let receivers: Vec<_> = self.peers.iter().map(|p| &p.receiver).collect();
        let profile = json!({"vault":h.status["vault"],"place":h.place,"room":h.room,"lead":self.lead,"carrier":self.carrier,"seats":h.seats,"carrier_key":carrier_key,"lead_key":lead_key,"new":d.join("new"),"program":path,"harness":harness,"resume":"fixed-session","receivers":receivers});
        let file = d.join("profile");
        fs::write(&file, profile.to_string()).unwrap();
        chmod(&file, 0o600);
        let lead_made = lead_key.with_added_extension("made");
        fs::write(
            &lead_made,
            format!(
                "company={COMPANY}\nroom={}\nperson={}\nplace={}\nnew_seat={}\n",
                id(&h.room).to_hex(),
                self.lead.to_hex(),
                h.place,
                d.join("new").display()
            ),
        )
        .unwrap();
        chmod(&lead_made, 0o600);
        let carrier_made = carrier_key.with_added_extension("made");
        fs::write(
            &carrier_made,
            format!(
                "company={COMPANY}\nroom={}\nperson={}\nplace={}\nkey={}\n",
                id(&h.room).to_hex(),
                self.carrier.to_hex(),
                h.place,
                json!(OwnKey::open(&carrier_key).unwrap().public())
            ),
        )
        .unwrap();
        chmod(&carrier_made, 0o600);
        host_node::clock::read_profile(&file).unwrap();
    }
    fn request(&self, kind: &str, text: &str) -> Id {
        let title = if kind == "job" {
            format!("request job: {text}")
        } else {
            format!("request {kind}: clipped")
        };
        let args = note(
            "observation",
            &title,
            text,
            json!(["request", format!("request-{kind}")]),
        );
        id(&self.h.by("lead", "notes.create", args)["note"])
    }
    fn asks(&self) -> Value {
        self.h.by(
            "carrier",
            "talk.read.place_asks",
            json!({"room":self.h.room}),
        )
    }
    fn ask_owner(&self) -> Id {
        let args = self
            .h
            .post(json!([{"Person":self.h.owner_id()}]), "Which plan?");
        id(&self.h.by("lead", "talk.turn.post", args)["turn"])
    }
    fn wake(&self) -> Value {
        self.h.at(
            "talk.wake.read",
            json!({"room":self.h.room,"lead":self.lead,"page":64}),
        )
    }
    fn start(&self) -> Clock {
        self.h.control("resumed");
        assert!(!self.wake()["clock"].is_null());
        Clock::start(&self.h)
    }
}

impl Lab {
    fn dispatch(&self, label: &str) -> gpu::DispatchSeen {
        let mut create = tasks::CreateArgs::line(label);
        create.brief.objective = format!("Sum {label}");
        let task = id(&self.h.at("tasks.create", json!(create))["task"]);
        self.h.by(
            "lead",
            "tasks.dispatch",
            json!({"gives":[{"task":task,"to":self.carrier}]}),
        );
        let result = self.h.raw(
            "lead",
            "tasks.get",
            &tasks::DispatchQuery {
                task,
                dispatch_view: true,
            },
        );
        let raw = hex::decode_vec(result["output_raw"].as_str().unwrap()).unwrap();
        let (body, len) = raw.split_last_chunk::<4>().unwrap();
        let tail = &body[body.len() - u32::from_le_bytes(*len) as usize..];
        postcard::from_bytes::<Option<gpu::DispatchSeen>>(tail)
            .unwrap()
            .unwrap()
    }
    fn job(&self, label: &str) -> gpu::JobTicket {
        let assignment = self.dispatch(label);
        let ticket = tag(label);
        let request = self.request("job", &format!("ticket:{}", ticket.to_hex()));
        let input = file_hash(label.as_bytes());
        let pin = gpu::WorkloadPin {
            spec: label.as_bytes().to_vec(),
            scope_form: Name::new("local"),
            args: vec![
                "sum".into(),
                "model".into(),
                "rev".into(),
                "total".into(),
                "ledger".into(),
                hex::encode(&input),
            ],
            request: gpu::Request {
                threads: 1,
                memory_mib: 512,
                disk_mib: 128,
                ..Default::default()
            },
            network: gpu::NETWORK_NONE,
            require: vec![],
            outputs: vec!["totals.txt".into()],
            retry_safe: false,
            resumable: false,
        };
        let pinned = self.h.raw("lead", "gpu.workload.pin", &pin);
        let workload = id(&pinned["output"]["workload"]);
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let job = gpu::JobTicket {
            ticket,
            target: gpu::ReturnPath {
                place: serde_json::from_value(self.h.place.clone()).unwrap(),
                lead: self.lead,
                carrier: self.carrier,
                room: id(&self.h.room),
                request,
                task: assignment.task,
                dispatch: assignment.given,
                attempt: assignment.attempt,
                grant: self.grant,
            },
            assignment,
            need: "Check sum".into(),
            prompt: "Add up entries".into(),
            difficulty: gpu::Difficulty::Easy,
            deliverable: "totals.txt".into(),
            budget: 500,
            unit: "steps".into(),
            deadline: Moment(now + 300_000),
            entry: "sum".into(),
            inputs: vec![("ledger".into(), input)],
            model: "model".into(),
            revision: "rev".into(),
            rule: "total".into(),
            verdict_file: "totals.txt".into(),
            recipient: self.lead,
            order: gpu::PlaceArgs {
                workload,
                request: None,
                cutoff_ms: Some(1000),
                limits: gpu::Limits {
                    machines: vec![id(&pinned["receipt"]["machine"])],
                    ..Default::default()
                },
                wishes: gpu::Wishes::default(),
                class: gpu::OrderClass::Normal,
                wait: gpu::Wait::No,
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(request),
            },
        };
        let authorized = self.h.raw("lead", "gpu.order.authorize", &job);
        assert_eq!(authorized["output"], json!(ticket));
        assert!(
            authorized["receipt"]["under"]
                .as_array()
                .unwrap()
                .contains(&json!(self.grant))
        );
        job
    }
    fn order(&self, ticket: &gpu::JobTicket) -> Option<Id> {
        let key = ticket.target.request.to_stored().to_vec();
        let seen = self.h.by("lead", "gpu.order.by_key", json!(key));
        if seen.is_null() {
            return None;
        }
        let order = id(&seen["order"]);
        let b = self.h.by("lead", "gpu.order.bound", json!({"order":order}));
        assert_eq!(b["ticket"], json!(ticket));
        assert_eq!(b["order"]["order"], seen["order"]);
        assert_eq!(seen["placements"], json!([]));
        assert_eq!(seen["attempts"], json!([]));
        assert_eq!(seen["outputs"], json!([]));
        Some(order)
    }
    fn orders(&self) -> usize {
        self.h
            .by("lead", "gpu.order.list", Value::Null)
            .as_array()
            .unwrap()
            .len()
    }
    fn all_received(&self) -> bool {
        self.peers.iter().all(|p| !p.accepts().is_empty())
    }
    fn assert_receipts(&self, requests: &[Id]) {
        let asks = self.asks();
        let mut receipts = HashSet::new();
        assert_eq!(self.peers.len(), requests.len());
        for (p, request) in self.peers.iter().zip(requests) {
            let sent = p.accepts();
            let [Request::Accept { binding: b, text }] = sent.as_slice() else {
                panic!("{sent:?}")
            };
            let i = asks["items"]
                .as_array()
                .unwrap()
                .iter()
                .position(|a| a["id"] == json!(request))
                .unwrap();
            let item = &asks["items"][i];
            assert_eq!(b.key.item, *request);
            assert_eq!(b.key.vault, id(&self.h.status["vault"]));
            assert_eq!(b.key.room, id(&self.h.room));
            assert_eq!(json!(b.key.place), self.h.place);
            assert_eq!(b.key.kind, item["kind"]);
            assert_eq!(b.lead, self.lead);
            assert_eq!(b.asker, self.lead);
            assert_eq!(b.carrier, self.carrier);
            assert_eq!(b.handler, p.receiver.person);
            assert_eq!(b.rule, id(&asks["decisions"][i]["revision"]));
            assert_eq!(item["text"], *text);
            assert!(b.messages.is_empty());
            let at = Moment(item["at"].as_u64().unwrap());
            assert_eq!(
                b.source,
                source_revision(*request, &b.key.kind, at, self.lead, text, &[])
            );
            let a = p.acceptance(*request);
            assert_eq!(&a.binding, b);
            assert!(receipts.insert(a.receipt));
        }
    }
}

#[test]
fn clock_hands_two_tickets_to_two_orders_once() {
    let l = Lab::new(&KINDS);
    let h = &l.h;
    h.by(
        "lead",
        "notes.create",
        note(
            "observation",
            "wake not before 1",
            "Review these new requests",
            json!(["wake"]),
        ),
    );
    let mut clock = l.start();
    clock.until("lead started", || h.root.path().join("running").exists());
    let tickets = [l.job("alpha"), l.job("beta")];
    let mut draft = h.post(json!([{"Person":h.owner_id()}]), "Unfinished question");
    draft["end"] = json!("Incomplete");
    let unfinished = id(&h.by("lead", "talk.turn.post", draft)["turn"]);
    l.ask_owner();
    let requests = KINDS.map(|k| l.request(k, &format!("Full request for {k}")));
    assert_eq!(l.orders(), 0);
    assert!(l.peers.iter().all(|p| p.accepts().is_empty()));
    let events = h
        .root
        .path()
        .join("home/.oneiron/clock")
        .join(h.status["vault"].as_str().unwrap())
        .join(h.place["world"].as_str().unwrap())
        .join("events.jsonl");
    fs::write(h.root.path().join("leave"), b"finished").unwrap();
    clock.until("completed session", || {
        fs::read_to_string(&events).unwrap().lines().any(|line| {
            let event: Value = serde_json::from_str(line).unwrap();
            event["kind"] == "end" && event["outcome"] == "complete"
        })
    });
    let accepted = l
        .peers
        .iter()
        .map(|p| p.accepts().len())
        .collect::<Vec<_>>();
    let room = h.room();
    let turns = room["turns"].as_array().unwrap();
    assert!(
        turns
            .iter()
            .any(|turn| turn["turn"] == json!(unfinished) && turn["end"] == "Incomplete")
    );
    assert_eq!(accepted, [1, 1, 1], "receipts at session end");
    assert_eq!(l.orders(), 2, "orders at session end");
    clock.until("both orders and three receipts", || {
        l.orders() == 2 && l.all_received()
    });
    let orders = tickets.each_ref().map(|t| l.order(t).unwrap());
    assert_ne!(orders[0], orders[1]);
    l.assert_receipts(&requests);
    assert_eq!(l.wake()["takes"], 1);
    for turn in turns {
        assert_eq!(turn["row"]["author"], json!(l.lead));
    }
    clock.stop();
    let mut next = Clock::start(h);
    next.until("recovered peer", || {
        l.peers.iter().all(|p| p.log.lock().unwrap().len() >= 2)
    });
    assert_eq!(tickets.each_ref().map(|t| l.order(t).unwrap()), orders);
    assert_eq!(l.orders(), 2);
    assert_eq!(l.wake()["takes"], 1);
    l.assert_receipts(&requests);
    next.stop();
}

#[test]
fn three_receiver_receipts_are_scoped() {
    let l = Lab::new(&KINDS);
    let requests =
        KINDS.map(|kind| l.request(kind, &format!("Full {kind} body\n{}", "é".repeat(200))));
    let asks = l.asks();
    assert_eq!(
        asks["decisions"].as_array().map(Vec::len),
        Some(3),
        "{asks}"
    );
    for d in asks["decisions"].as_array().unwrap() {
        assert!(
            d["decision"]["Route"]["handler"]["Person"].is_string(),
            "{d}"
        );
    }
    let mut clock = l.start();
    clock.until("scoped handoffs", || l.all_received());
    l.assert_receipts(&requests);
    assert_eq!(l.h.room()["turns"], json!([]));
    clock.stop();
}

#[test]
fn owner_ask_stays_for_relay_read() {
    let l = Lab::new(&["publish"]);
    let ask = l.ask_owner();
    let item = l.request("publish", "Review this draft");
    let before = l.h.room();
    let mut clock = l.start();
    clock.until("publish delivered", || l.all_received());
    let asks = l.asks();
    let d = asks["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == json!(ask))
        .unwrap();
    assert_eq!(d["decision"]["Route"]["handler"], "Relay");
    l.assert_receipts(&[item]);
    assert_eq!(l.h.room(), before);

    // Binding after the sweep must still expose the open ask to the relay's own read.
    let h = &l.h;
    let relay = h.seat("relay");
    let ends = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        + 600_000;
    let grant = h.give(
        holder(relay),
        &["talk.relay.read"],
        json!({"Delegate":{"ends":ends}}),
    );
    let bound = h.at(
        "talk.relay.bind",
        json!({"grant":grant,"room":h.room,"lead":l.lead,"route":"inbox"}),
    );
    let mail = h.by(
        "relay",
        "talk.relay.read",
        json!({"binding":bound["binding"],"room":h.room,"after":null,"page":null,"rows":64}),
    );
    assert!(mail["items"].as_array().unwrap().iter().any(|entry| {
        entry["kind"] == "Ask" && entry["turn"] == json!(ask) && entry["text"] == "Which plan?"
    }));
    l.assert_receipts(&[item]);
    assert_eq!(l.h.room(), before);
    clock.stop();
}

#[test]
fn reopen_preserves_acceptances() {
    let l = Lab::new(&["fetch", "picture"]);
    let item = l.request("fetch", "Check the archive for documents");
    let mut clock = l.start();
    clock.until("receiver", || !l.peers[0].accepts().is_empty());
    let acceptance = l.peers[0].acceptance(item);
    clock.stop();
    let n = l.peers[0].log.lock().unwrap().len();
    l.route(&["picture", "fetch"]);
    let mut next = Clock::start(&l.h);
    next.until("bound lookup", || l.peers[0].log.lock().unwrap().len() > n);
    next.stop();
    assert_eq!(
        l.peers[0].log.lock().unwrap()[n],
        Request::Lookup(acceptance.binding.key.clone())
    );
    assert_eq!(l.peers[0].acceptance(item), acceptance);
    assert_eq!(l.peers[0].accepts().len(), 1);
    assert!(l.peers[1].log.lock().unwrap().is_empty());
    assert_eq!(l.wake()["takes"], 0);
}

#[test]
fn pause_then_resume_once() {
    let l = Lab::new(&KINDS);
    let requests = KINDS.map(|k| l.request(k, &format!("Handle this new {k} request")));
    l.h.control("paused");
    let mut clock = Clock::start(&l.h);
    let start = Instant::now();
    clock.until("paused cycle", || start.elapsed() > Duration::from_secs(5));
    assert_eq!(l.wake()["line"], "paused");
    assert!(l.peers.iter().all(|p| p.log.lock().unwrap().is_empty()));
    l.h.control("resumed");
    clock.until("resume delivered", || l.all_received());
    l.assert_receipts(&requests);
    clock.stop();
}

fn standing_denials(l: &Lab, ordinary: Id) {
    let h = &l.h;
    let mut private = note(
        "observation",
        "Personal",
        "Only the writer can read this note",
        json!([]),
    );
    private["overrides"]["level"] = json!("writer_only");
    let held = h.by("lead", "notes.create", private)["note"].take();
    let other: Value = serde_json::from_str(&door::new_world_place()).unwrap();
    let other_room = h.owner_call("scope.make_room", Value::Null, other.clone())["output"].take();
    let denied = |verb: &str, args: Value, place: &Value| {
        let r = h.invoke("carrier", json!({"verb":verb,"args":args,"place":place}));
        assert!(r["error"]["data"]["word"].is_string(), "{verb}: {r}");
        assert_eq!(
            r["error"]["data"]["word"], "grant.missing_power",
            "{verb}: {r}"
        );
        assert!(r["result"].is_null());
    };
    denied(
        "talk.read.room",
        json!({"room":h.room,"after":null,"rows":1}),
        &h.place,
    );
    denied("notes.brief.view", json!({"note":ordinary}), &h.place);
    denied("notes.brief.view", json!({"note":held}), &h.place);
    denied("people.read", Value::Null, &h.place);
    denied(
        "talk.read.room",
        json!({"room":other_room,"after":null,"rows":1}),
        &other,
    );
    denied(
        "talk.turn.post",
        h.post(json!([]), "Not permitted"),
        &h.place,
    );
    denied(
        "notes.create",
        note(
            "observation",
            "Not permitted",
            "A note that must be refused",
            json!([]),
        ),
        &h.place,
    );
    denied("notes.archive", json!({"note":ordinary}), &h.place);
    denied(
        "grant.give_role",
        json!({"holder":holder(l.carrier),"role":"member","reach":{"At":h.place}}),
        &Value::Null,
    );
    denied("pack.list_verbs", Value::Null, &Value::Null);
}

#[test]
fn removed_carrier_cannot_handoff() {
    let l = Lab::new(&["fetch"]);
    let first = l.request("fetch", "First archive request");
    standing_denials(&l, first);
    let mut clock = l.start();
    clock.until("first handoff", || l.all_received());
    l.assert_receipts(&[first]);
    let key = OwnKey::open(&l.h.key_dir("carrier")).unwrap();
    l.h.vault(
        "people.remove_key",
        json!({"person":l.carrier,"key":key.public()}),
    );
    let refusal = l.h.invoke(
        "carrier",
        json!({"verb":"talk.read.place_asks","args":{"room":l.h.room},"place":l.h.place}),
    );
    assert!(refusal["error"]["data"]["word"].is_string(), "{refusal}");
    let second = l.request("fetch", "Second archive request");
    let start = Instant::now();
    clock.until("cycle after removal", || {
        start.elapsed() > Duration::from_secs(5)
    });
    assert_eq!(l.peers[0].accepts().len(), 1);
    let open = l.h.at("talk.read.place_asks", json!({"room":l.h.room}));
    assert!(
        open["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == json!(second))
    );
    clock.stop();
}
