//! Exercise return delivery at the same real seats and ticket boundary as the
//! handoff tests. The only stand-ins are the outside receiver and the harness.
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::{hex, register::Name};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::scope::Moment;
use host_home as _;
use host_node::clock::handoff::{Acceptance, Outcome, Receiver, Reply, Request, Status};
use host_node::door::{self, OwnKey};
use pack_gpu_jobs::forms as gpu;
use pack_tasks::forms as tasks;
use serde_json::{Value, json};
use std::collections::HashMap;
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
const COMPANY: &str = "orchard";
const KINDS: [&str; 3] = ["fetch", "queue-order", "picture"];

fn id(v: &Value) -> Id {
    serde_json::from_value(v.clone()).unwrap()
}
fn tag(label: &str) -> Id {
    Id::of(Purpose::new("test.returns"), &[label.as_bytes()])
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
            .prefix("returns-")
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
        // Name the issuer's public key in its own protected folder. No person
        // (including the Owner) can stand in for the machine at result.finish.
        let host = host_node::Host::open(host_node::Opening::on_this_machine(
            data.clone(),
            keys.clone(),
        ))
        .unwrap();
        let public = host.gate().peer_signer().unwrap().public();
        host.close();
        fs::write(
            keys.join(door::OWN_KEY_FILE),
            serde_json::to_vec(&public).unwrap(),
        )
        .unwrap();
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
        let folder = self.key_dir(label);
        let key = OwnKey::make(&folder).unwrap();
        self.at(
            "people.enrol_key",
            json!(key.enrol_args(
                serde_json::from_value(self.status["vault"].clone()).unwrap(),
                serde_json::from_value(json!(who)).unwrap()
            )),
        );
        let made = folder.with_added_extension("made");
        let record = format!(
            "company={COMPANY}\nperson={}\nroom={}\nplace={}\nkey={}\n",
            who.to_hex(),
            id(&self.room).to_hex(),
            self.place,
            json!(key.public())
        );
        fs::write(&made, record).unwrap();
        chmod(&made, 0o600);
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

// Keep the outside evidence across clock lifetimes. A duplicate accept fails
// the test, as does looking up any other key.
struct Peer {
    receiver: Receiver,
    replies: Arc<Mutex<HashMap<Id, Reply>>>,
    log: Arc<Mutex<Vec<Request>>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Peer {
    fn listen(h: &Home, kind: &str) -> Self {
        let person = h.person(kind);
        h.grant(holder(person), &["talk.turn.post"]);
        let socket = h.root.path().join(format!("{kind}.sock"));
        let listener = UnixListener::bind(&socket).unwrap();
        chmod(&socket, 0o600);
        let replies = Arc::new(Mutex::new(HashMap::new()));
        let log = Arc::new(Mutex::new(Vec::new()));
        let records = replies.clone();
        let seen = log.clone();
        let worker = thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let request: Request = serde_json::from_str(&line).unwrap();
                let mut data = records.lock().unwrap();
                let reply = match &request {
                    Request::Accept { binding, .. } => {
                        assert_eq!(binding.handler, person);
                        let accepted = Reply::Accepted(Acceptance {
                            binding: binding.clone(),
                            receipt: tag(&binding.key.item.to_hex()),
                        });
                        assert!(data.insert(binding.key.item, accepted.clone()).is_none());
                        accepted
                    }
                    Request::Lookup(key) => {
                        let reply = &data[&key.item];
                        let a = match reply {
                            Reply::Accepted(a) => a,
                            Reply::Finished(o) => &o.accepted,
                            _ => unreachable!(),
                        };
                        assert_eq!(&a.binding.key, key);
                        reply.clone()
                    }
                };
                writeln!(stream, "{}", json!(reply)).unwrap();
                seen.lock().unwrap().push(request);
            }
        });
        Self {
            receiver: Receiver { person, socket },
            replies,
            log,
            worker: Some(worker),
        }
    }
    fn finish(&self, item: Id, status: Status) -> Outcome {
        let mut data = self.replies.lock().unwrap();
        let accepted = match &data[&item] {
            Reply::Accepted(a) => a.clone(),
            Reply::Finished(o) => o.accepted.clone(),
            _ => unreachable!(),
        };
        let text = format!("Result {}: keep <literal> & $words", door::fresh_name());
        let o = Outcome {
            accepted,
            answer: tag(&text),
            status,
            text,
        };
        data.insert(item, Reply::Finished(o.clone()));
        o
    }
    fn count(&self) -> usize {
        self.log.lock().unwrap().len()
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        let _ = UnixStream::connect(&self.receiver.socket);
        self.worker.take().unwrap().join().unwrap();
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
            &[
                "gpu.order.authorize",
                "tasks.dispatch",
                "gpu.order.bound",
                "gpu.result.read",
            ],
        );
        h.grant(
            holder(carrier),
            &[
                "talk.wake.read",
                "talk.wake.take",
                "talk.read.place_asks",
                "talk.turn.job_end",
                "talk.turn.carry_answer",
                "gpu.result.delivery",
                "gpu.result.reconcile",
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
        self.limits(8);
    }
    fn limits(&self, cap: u64) {
        let h = &self.h;
        let world = h.place["world"].as_str().unwrap();
        let limits = json!({"gap_s":{"Int":1},"per_hour":{"Int":cap},"deadline_s":{"Int":120}});
        h.at("setting.set",json!({"key":"talk.wake.clock","place":"Vault","value":{"Map":{(world):{"Map":limits}}}}));
    }
    fn profile(&self) {
        let h = &self.h;
        let d = h.root.path();
        let harness = d.join("stand-in");
        fs::write(
            &harness,
            r#"#!/bin/sh
set -eu
test "$*" = "-p --resume fixed-session"
cat > "../prompt-$ONEIRON_SESSION"
if test -f ../interrupt; then exit 1; fi
echo 'Read the outcome.'
"#,
        )
        .unwrap();
        chmod(&harness, 0o700);
        let cmd = program(d);
        let path = Path::new(cmd.get_program());
        let lead_key = h.key_dir("lead");
        let mcp = json!({"mcpServers":{"oneiron":{
            "command":path, "args":["--as",lead_key,"mcp"],
            "env":{
                "ONEIRON_DOOR":h.seats, "ONEIRON_PLACE":h.place.to_string(),
                "ONEIRON_ROOM":h.room, "ONEIRON_HARNESS":"claude-code", "ONEIRON_MODEL":"unknown"
            }
        }}});
        fs::write(d.join("new/.mcp.json"), mcp.to_string()).unwrap();
        let receivers: Vec<_> = self.peers.iter().map(|p| &p.receiver).collect();
        let profile = json!({"vault":h.status["vault"],"place":h.place,"room":h.room,"lead":self.lead,"carrier":self.carrier,"seats":h.seats,"carrier_key":h.key_dir("carrier"),"lead_key":lead_key,"new":d.join("new"),"program":path,"harness":harness,"resume":"fixed-session","receivers":receivers});
        let file = d.join("profile");
        fs::write(&file, profile.to_string()).unwrap();
        chmod(&file, 0o600);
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
}

const ANSWER: &str = "an answer in the room";
const JOB: &str = "a job's end in the room";

impl Lab {
    fn clock_dir(&self) -> PathBuf {
        self.h
            .root
            .path()
            .join("home/.oneiron/clock")
            .join(self.h.status["vault"].as_str().unwrap())
            .join(self.h.place["world"].as_str().unwrap())
    }
    fn events(&self, kind: &str) -> Vec<Value> {
        fs::read_to_string(self.clock_dir().join("events.jsonl"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|e| e["kind"] == kind)
            .collect()
    }
    fn opening(&self, clock: &mut Clock, n: usize, reason: &str, complete: bool) -> String {
        clock.until(&format!("session end {n}"), || {
            self.events("end").len() >= n
        });
        let won = self.events("won");
        let starts = self.events("start");
        let end = &self.events("end")[n - 1];
        assert_eq!(won.len(), n);
        assert_eq!(starts.len(), n);
        let session = end["session"].as_str().unwrap();
        let win = &won[n - 1];
        assert_eq!(win["reason"], reason);
        assert_eq!(win["session"], session);
        assert_eq!(win["takes"], n);
        assert!(win["receipt"].is_string());
        assert_eq!(starts[n - 1]["session"], session);
        assert_eq!(starts[n - 1]["receipt"], win["receipt"]);
        assert_eq!(end["outcome"] == "complete", complete, "{end}");
        if complete {
            assert_eq!(self.turn(id(&end["turn"]))["end"], "Complete");
        }
        let prompt =
            fs::read_to_string(self.h.root.path().join(format!("prompt-{session}"))).unwrap();
        assert!(prompt.ends_with(&format!("\n\n{reason}")), "{prompt}");
        prompt
    }
    fn turn(&self, turn: Id) -> Value {
        self.h.by(
            "lead",
            "talk.read.turn",
            json!({"room":self.h.room,"turn":turn}),
        )["turn"]
            .take()
    }
    fn open(&self, item: Id) -> bool {
        self.asks()["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == json!(item))
    }
    fn carrier_turns(&self) -> Vec<Value> {
        self.h.room()["turns"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["row"]["author"] == json!(self.carrier))
            .cloned()
            .collect()
    }
    fn returned(&self, prompt: &str, item: Id, turn: Id, mark: &str) -> String {
        let t = self.turn(turn);
        assert_eq!(t["end"], "Complete");
        assert_eq!(t["row"]["room"], self.h.room);
        assert_eq!(t["row"]["author"], json!(self.carrier));
        assert_eq!(t["row"]["addressed_to"], json!([self.lead]));
        assert_eq!(t["row"]["mark"], mark);
        assert!(t["row"]["answers"].is_null());
        assert!(!self.open(item));
        let text: String = t["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["text"].as_str().unwrap())
            .collect();
        let title = format!(
            "- the answer to your request {}: turn {} in room {}, by {}",
            item.to_hex(),
            turn.to_hex(),
            id(&self.h.room).to_hex(),
            self.carrier.to_hex()
        );
        assert_eq!(prompt.matches(&title).count(), 1, "{prompt}");
        let body = text
            .lines()
            .map(|l| format!("  | {l}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(prompt.contains(&body), "{prompt}");
        text
    }
    fn intent(&self, o: &Outcome) -> Value {
        let k = &o.accepted.binding.key;
        let path = self
            .clock_dir()
            .join("handoff")
            .join(k.vault.to_hex())
            .join(k.room.to_hex())
            .join(&k.kind)
            .join(k.item.to_hex());
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }
    fn carried(&self, prompt: &str, o: &Outcome) {
        let b = &o.accepted.binding;
        let k = &b.key;
        let intent = self.intent(o);
        assert_eq!(intent["binding"], json!(b));
        let name = format!(
            "carry-answer/{}/{}/{}/{}",
            k.vault.to_hex(),
            k.room.to_hex(),
            k.item.to_hex(),
            o.answer.to_hex()
        );
        let record = intent["returns"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["frame"]["call"] == name)
            .unwrap();
        let applied = &record["evidence"]["Applied"];
        assert!(applied["turn"].is_string(), "{record}");
        let turn = id(&applied["turn"]);
        assert_ne!(id(&applied["receipt"]), turn);
        let body = self.returned(prompt, k.item, turn, "Carried");
        assert!(body.starts_with(&format!(
            "answer to request {} ({}, carried, not signed by the Owner): ",
            k.item.to_hex(),
            k.kind
        )));
        let words = format!(
            "from {} for {} {} [{:?}] {}\n{}",
            b.handler.to_hex(),
            k.kind,
            k.item.to_hex(),
            o.status,
            o.answer.to_hex(),
            o.text
        );
        assert_eq!(body.split_once("\n\n").unwrap().1, words);
    }
    fn accepted(&self, requests: &[Id]) -> Clock {
        let mut clock = self.start();
        clock.until("all accepted", || {
            self.peers
                .iter()
                .zip(requests)
                .all(|(p, k)| p.replies.lock().unwrap().contains_key(k))
        });
        assert_eq!(self.wake()["takes"], 0);
        clock
    }
}

#[test]
fn job_outcome_returns_once_by_named_h7_call() {
    let l = Lab::new(&[]);
    let h = &l.h;
    let machine = json!({"kind":"Machine","id":h.status["machine"]});
    let issuer = h.grant(machine.clone(), &["gpu.result.finish"]);
    let ticket = l.job(&door::fresh_name());
    let item = ticket.target.request;
    let mut clock = l.start();
    clock.until("bound order", || l.order(&ticket).is_some());
    let order = l.order(&ticket).unwrap();
    let reference = gpu::OrderRef { order };
    let delivery = || h.raw("carrier", "gpu.result.delivery", &reference)["output"].take();
    assert!(delivery().is_null());
    assert!(l.open(item));
    assert_eq!(l.wake()["takes"], 0);
    // Cancel before placement: no device, attempt, synthetic observation or spend.
    let cancelled = h.raw(
        "lead",
        "gpu.order.cancel",
        &gpu::CancelArgs {
            order,
            why: pack_gpu_jobs::words::CANCELLED,
            key: None,
        },
    );
    assert_eq!(cancelled["output"]["state"], "Cancelled");
    let finish = gpu::Finish {
        order,
        last: None,
        verdict: pack_gpu_jobs::words::CANCELLED.as_str().into(),
    };
    let result = h.raw("keys", "gpu.result.finish", &finish);
    assert_eq!(result["receipt"]["actor"], machine);
    assert_eq!(result["receipt"]["for_whom"], machine);
    assert!(
        result["receipt"]["under"]
            .as_array()
            .unwrap()
            .contains(&json!(issuer))
    );
    let record: gpu::ResultRecord = serde_json::from_value(result["output"].clone()).unwrap();
    assert_eq!(record.target, ticket.target);
    assert_eq!(record.verdict, finish.verdict);
    assert!(record.costs.is_empty());
    let prompt = l.opening(&mut clock, 1, JOB, true);
    let report: gpu::Report = serde_json::from_value(delivery()).unwrap();
    assert_eq!(
        report.call,
        format!(
            "job-end/{}/{}",
            id(&h.status["vault"]).to_hex(),
            order.to_hex()
        )
    );
    assert_eq!(report.id, record.report);
    let gpu::Delivery::Applied { receipt, turn } = report.status else {
        panic!("{report:?}")
    };
    assert_ne!(receipt, turn);
    let bound: pack_talk::forms::BoundJobEnd = postcard::from_bytes(&report.args).unwrap();
    assert_eq!(
        (bound.order, bound.request, bound.result, bound.report),
        (order, item, record.handle, report.id)
    );
    assert!(bound.post.placing.head.is_none() && bound.post.placing.once_for.is_none());
    let body = l.returned(&prompt, item, turn, "JobEnd");
    assert_eq!(
        body,
        format!(
            "answer to request {} (job): {}\n{}",
            item.to_hex(),
            record.handle.to_hex(),
            record.verdict
        )
    );
    assert_eq!(bound.post.parts.len(), 1);
    assert_eq!(bound.post.parts[0].text, body);
    clock.stop();
    let mut restart = Clock::start(h);
    let start = Instant::now();
    restart.until("recovery sweep", || {
        start.elapsed() > Duration::from_secs(5)
    });
    restart.stop();
    assert_eq!(delivery(), json!(report));
    assert_eq!(l.wake()["takes"], 1);
    assert_eq!(l.carrier_turns().len(), 1);
}

#[test]
fn carried_answers_return_once_each_to_entry_lead() {
    let l = Lab::new(&KINDS);
    let other: Value = serde_json::from_str(&door::new_world_place()).unwrap();
    assert_ne!(other, l.h.place);
    let room =
        l.h.owner_call("scope.make_room", Value::Null, other.clone())["output"].take();
    let requests = KINDS.map(|k| l.request(k, &door::fresh_name()));
    let mut clock = l.accepted(&requests);
    for (i, item) in requests.iter().enumerate() {
        let status = if i == 1 { Status::Failed } else { Status::Done };
        let outcome = l.peers[i].finish(*item, status);
        let prompt = l.opening(&mut clock, i + 1, ANSWER, true);
        l.carried(&prompt, &outcome);
        assert_eq!(l.carrier_turns().len(), i + 1);
        assert!(requests[i + 1..].iter().all(|&id| l.open(id)));
    }
    clock.stop();
    let page = l.h.owner_call(
        "talk.read.room",
        json!({"room":room,"after":null,"rows":64}),
        other,
    );
    assert_eq!(page["output"]["turns"], json!([]));
    let before = l.peers[0].count();
    let mut next = Clock::start(&l.h);
    next.until("repeat lookup", || l.peers[0].count() > before);
    assert_eq!(l.carrier_turns().len(), 3);
    assert_eq!(l.wake()["takes"], 3);
    let follow_up = l.peers[0].finish(requests[0], Status::Done);
    let prompt = l.opening(&mut next, 4, ANSWER, true);
    l.carried(&prompt, &follow_up);
    next.stop();
    assert_eq!(l.carrier_turns().len(), 4);
    assert_eq!(l.wake()["takes"], 4);
}

#[test]
fn applied_while_stopped_reconciles_frozen_call_before_a_second_answer() {
    let l = Lab::new(&["fetch"]);
    let h = &l.h;
    let item = l.request("fetch", &door::fresh_name());
    let mut clock = l.accepted(&[item]);
    // Hold the carrier's write at the real door. Approval with the clock
    // stopped commits the turn without delivering Posted to the clock.
    let policy = |mode: &str| {
        h.vault(
            "checkin.write_mode_row",
            json!({"Put":{
                "id":tag("carrier-policy"),"about":{"Class":"checkin.class.reversible_work"},
                "at":"Vault","whom":{"Person":l.carrier},"mode":mode,
                "author":{"PolicyHolder":h.owner_id()}
            }}),
        );
    };
    policy("AlwaysAsk");
    let first = l.peers[0].finish(item, Status::Done);
    let asks = || h.vault("checkin.open_asks", Value::Null);
    clock.until("held carrier call", || {
        !asks().as_array().unwrap().is_empty()
    });
    clock.stop();
    let pending = l.intent(&first);
    let frozen = &pending["returns"][0];
    assert_eq!(frozen["frame"]["answer"], json!(first.answer));
    assert_eq!(frozen["evidence"], "Unknown");
    assert!(l.open(item));
    let open = asks();
    let [ask] = open.as_array().unwrap().as_slice() else {
        panic!("{open}");
    };
    h.vault(
        "checkin.answer",
        json!({"ask":ask["ask"],"effect":ask["effect"],"reply":"ApproveOnce","proof":"ConfirmByHand"}),
    );
    let start = Instant::now();
    while l.open(item) {
        assert!(start.elapsed() < LIMIT, "held call did not apply");
        thread::sleep(POLL);
    }
    let original = l.carrier_turns();
    assert_eq!(original.len(), 1);
    assert_eq!(original[0]["row"]["mark"], "Carried");
    assert_eq!(l.intent(&first), pending);
    policy("NeverAsk");

    let mut next = Clock::start(h);
    let prompt = l.opening(&mut next, 1, ANSWER, true);
    l.carried(&prompt, &first);
    let recovered = l.intent(&first);
    let saved = &recovered["returns"][0];
    assert_eq!(saved["frame"], frozen["frame"]);
    assert_eq!(saved["evidence"]["Applied"]["turn"], original[0]["turn"]);
    assert_eq!(l.carrier_turns(), original);
    let second = l.peers[0].finish(item, Status::Failed);
    assert_ne!(first.answer, second.answer);
    let prompt = l.opening(&mut next, 2, ANSWER, true);
    l.carried(&prompt, &second);
    next.stop();
    assert_eq!(l.carrier_turns().len(), 2);
    assert_eq!(l.wake()["takes"], 2);
    assert_eq!(l.intent(&second)["returns"].as_array().unwrap().len(), 2);
}

#[test]
fn closed_before_admission_never_freezes_a_return() {
    let l = Lab::new(&["fetch"]);
    let item = l.request("fetch", &door::fresh_name());
    l.accepted(&[item]).stop();
    let external = door::fresh_name();
    let posted = l.h.by(
        "carrier",
        "talk.turn.carry_answer",
        json!({"room":l.h.room,"ask":item,"text":external}),
    );
    assert!(!l.open(item));
    let late = l.peers[0].finish(item, Status::Done);
    let mut next = Clock::start(&l.h);
    let prompt = l.opening(&mut next, 1, ANSWER, true);
    next.stop();
    let intent = l.intent(&late);
    assert_eq!(intent["evidence"]["Finished"]["answer"], json!(late.answer));
    assert!(intent.get("returns").is_none());
    assert!(prompt.contains(&external));
    assert!(!prompt.contains(&late.text));
    let turns = l.carrier_turns();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0]["turn"], posted["turn"]);
    assert_eq!(l.wake()["takes"], 1);
}

#[test]
fn relay_answer_is_not_mirrored() {
    let l = Lab::new(&["fetch"]);
    let ask = l.ask_owner();
    let still_open = l.ask_owner();
    let words =
        l.h.post(json!([{"Person":l.lead}]), "Words alone, not an answer.");
    l.h.at("talk.turn.post", words);
    assert!(l.open(ask) && l.open(still_open));
    let nonce = door::fresh_name();
    let post = l.h.by(
        "carrier",
        "talk.turn.carry_answer",
        json!({"room":l.h.room,"ask":ask,"text":nonce}),
    );
    let turn = id(&post["turn"]);
    let message = l.turn(ask)["messages"].as_array().unwrap().last().unwrap()["message"].clone();
    assert!(message.is_string());
    assert_eq!(l.turn(turn)["row"]["answers"], message);
    assert!(!l.open(ask) && l.open(still_open));
    let mut clock = l.start();
    let prompt = l.opening(&mut clock, 1, ANSWER, true);
    assert!(prompt.contains(&format!(
        "- the answer to your ask {}: turn {}",
        ask.to_hex(),
        turn.to_hex()
    )));
    assert!(prompt.contains(&format!("  | {nonce}")));
    clock.stop();
    let before = l.h.room();
    let mut next = Clock::start(&l.h);
    let at = Instant::now();
    next.until("restart with relay answer", || {
        at.elapsed() > Duration::from_secs(5)
    });
    next.stop();
    assert_eq!(l.h.room(), before);
    assert_eq!(l.carrier_turns().len(), 1);
    assert!(l.peers[0].log.lock().unwrap().is_empty());
    assert!(!l.open(ask) && l.open(still_open));
    assert_eq!(l.wake()["takes"], 1);
}

#[test]
fn owed_returns_delivered_once_after_resume() {
    let l = Lab::new(&KINDS);
    let items = KINDS.map(|kind| l.request(kind, &door::fresh_name()));
    let mut clock = l.accepted(&items);
    l.h.control("paused");
    assert_eq!(l.wake()["line"], "paused");
    let replies: Vec<_> = l
        .peers
        .iter()
        .zip(items)
        .map(|(p, k)| p.finish(k, Status::Done))
        .collect();
    let start = Instant::now();
    clock.until("paused sweep", || start.elapsed() > Duration::from_secs(5));
    assert!(l.carrier_turns().is_empty());
    assert!(items.iter().all(|&id| l.open(id)));
    assert_eq!(l.wake()["takes"], 0);
    l.h.control("resumed");
    let prompt = l.opening(&mut clock, 1, ANSWER, true);
    for o in &replies {
        l.carried(&prompt, o);
    }
    clock.stop();
    assert_eq!(l.carrier_turns().len(), items.len());
    assert_eq!(l.wake()["takes"], 1);
    assert_eq!(l.wake()["line"], "nothing due");
}

#[test]
fn answer_reappears_until_complete_lead_turn_ends() {
    let l = Lab::new(&KINDS);
    l.limits(1);
    let items = KINDS.map(|k| l.request(k, &door::fresh_name()));
    let interrupt = l.h.root.path().join("interrupt");
    fs::write(&interrupt, b"").unwrap();
    let mut clock = l.accepted(&items);
    let first = l.peers[0].finish(items[0], Status::Done);
    let prompt = l.opening(&mut clock, 1, ANSWER, false);
    l.carried(&prompt, &first);
    fs::remove_file(interrupt).unwrap();
    let second = l.peers[1].finish(items[1], Status::Failed);
    clock.until("launch refused at cap", || {
        l.events("refused").iter().any(|e| e["rule"] == "cap")
    });
    clock.stop();
    assert_eq!(l.carrier_turns().len(), 2);
    assert_eq!(l.wake()["takes"], 1);
    let cap = l
        .events("refused")
        .into_iter()
        .find(|e| e["rule"] == "cap")
        .unwrap();
    let notice = format!(
        "Carrying held: cap ({}/{})",
        cap["due_token"].as_str().unwrap(),
        l.events("start")[0]["wall_ms"]
    );
    l.limits(4);
    let mut next = Clock::start(&l.h);
    let again = l.opening(&mut next, 2, ANSWER, true);
    assert_eq!(again.matches(&notice).count(), 1);
    l.carried(&again, &first);
    l.carried(&again, &second);
    let third = l.peers[2].finish(items[2], Status::Done);
    let later = l.opening(&mut next, 3, ANSWER, true);
    l.carried(&later, &third);
    assert!(!later.contains(&notice));
    for item in &items[..2] {
        assert!(!later.contains(&format!("- the answer to your request {}:", item.to_hex())));
    }
    next.stop();
}
