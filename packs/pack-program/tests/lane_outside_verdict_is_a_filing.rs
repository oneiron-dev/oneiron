//! Exercise the installed pack through the home's Gate, including its JSON forms and seat proofs.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::scope::Place;
use pack_program::forms::*;
use pack_program::{keys, verbs, words};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.review"), &[name.as_bytes()])
}

// The pack has no Gate dependency. Build the linked host from this checkout, not a host on PATH.
fn program() -> PathBuf {
    let build = Command::new(env!("CARGO"))
        .args([
            "build",
            "--offline",
            "--locked",
            "-p",
            "host-home",
            "--bin",
            "oneiron",
            "--message-format=json-render-diagnostics",
        ])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    for line in build.stdout.lines() {
        let artifact: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if artifact["target"]["name"] == "oneiron" {
            return artifact["executable"].as_str().unwrap().into();
        }
    }
    panic!("no home executable")
}

fn run(cmd: &mut Command) -> Value {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn done(mut reply: Value) -> Value {
    assert_eq!(reply["answer"], "done", "{reply}");
    reply["output"].take()
}

fn retry(cmd: &mut Command) -> Value {
    let start = Instant::now();
    loop {
        let reply = run(cmd);
        if reply["answer"] != "held" {
            return done(reply);
        }
        assert!(start.elapsed() < Duration::from_secs(30), "still held");
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Vault {
    program: PathBuf,
    root: PathBuf,
    host: Option<Child>,
    place: Place,
    reader: String,
}

impl Drop for Vault {
    fn drop(&mut self) {
        if let Some(child) = self.host.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Vault {
    fn make(reader: String) -> Self {
        let program = program();
        let root = std::env::temp_dir().join(format!("outside-review-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mut vault = Self {
            program,
            reader,
            root,
            host: None,
            place: Place::whole_world(id("world")),
        };
        let made = vault
            .command()
            .arg("make")
            .arg(vault.root.join("data"))
            .arg(vault.root.join("keys"))
            .args(["--first-person", "Ann"])
            .output()
            .unwrap();
        assert!(made.status.success());
        vault.open();
        for pack in ["model", "wire_chat", "program"] {
            done(run(vault.command().args(["install", pack])));
        }
        vault
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.env("ONEIRON_DOOR", self.root.join("keys/door"))
            .env_remove("ONEIRON_AS")
            .env_remove("ONEIRON_SESSION");
        cmd
    }

    fn open(&mut self) {
        let seats = self.root.join("seats");
        self.host = Some(
            self.command()
                .arg("run")
                .arg(self.root.join("data"))
                .arg(self.root.join("keys"))
                .arg("--seats")
                .arg(&seats)
                .arg("--reach")
                .arg(format!("{0}={0}", self.reader))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let start = Instant::now();
        while UnixStream::connect(&seats).is_err() {
            assert!(self.host.as_mut().unwrap().try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn reopen(&mut self) {
        assert!(
            self.command()
                .arg("stop")
                .output()
                .unwrap()
                .status
                .success()
        );
        assert!(self.host.take().unwrap().wait().unwrap().success());
        self.open();
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        done(run(self.command().args(["call", verb, &args.to_string()])))
    }

    fn set(&self, key: &str, value: Value) {
        self.owner(
            "setting.set",
            json!({"key":key,"place":"Vault","value":value}),
        );
    }

    fn policy(&self, rules: &[ReviewRule]) {
        self.set(
            keys::REVIEW_POLICY.as_str(),
            json!({"Text":json!(rules).to_string()}),
        );
    }

    fn seat(&self, label: &str, verb: &str) -> Id {
        let invite = self.owner("people.invite",json!({
            "kind":"Agent", "label":label, "lasts":86400000, "by_link":false, "asks_account":false
        }));
        let person: Id = serde_json::from_value(invite["person"].clone()).unwrap();
        self.owner("people.accept", json!({"invitation":invite["invitation"]}));
        self.owner(
            "grant.give",
            json!({
                "holder":{"kind":"Person","id":person}, "role":"member",
                "powers":[powers::READ,verb], "reach":{"At":self.place}, "kind":"Ordinary",
                "line_maxima":{},"widens":null
            }),
        );
        let status = run(self.command().arg("status"));
        self.owner(
            "machine.name_agent",
            json!({"agent":person,"machine":status["machine"],"moved_from":null}),
        );
        let key = run(self
            .command()
            .args(["key", "new"])
            .arg(self.root.join(person.to_hex()))
            .args(["--person", &person.to_hex()]));
        let mut enrol = self.command();
        enrol.args([
            "call",
            "people.enrol_key",
            "--call",
            label,
            "--args-raw",
            key["args_raw"].as_str().unwrap(),
        ]);
        let answer = run(&mut enrol);
        if answer["answer"] == "held" {
            let open = self.owner("checkin.open_asks", Value::Null);
            let ask = &open[0];
            self.owner(
                "checkin.answer",
                json!({
                    "ask":ask["ask"], "effect":ask["effect"],
                    "reply":"ApproveOnce", "proof":"ConfirmByHand"
                }),
            );
            retry(&mut enrol);
        } else {
            done(answer);
        }
        person
    }

    fn call(&self, who: Id, verb: &str, args: Value) -> Value {
        let out = self
            .command()
            .env("ONEIRON_DOOR", self.root.join("seats"))
            .arg("--as")
            .arg(self.root.join(who.to_hex()))
            .args([
                "call",
                verb,
                "--place",
                &json!(self.place).to_string(),
                &args.to_string(),
            ])
            .output()
            .unwrap();
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        if out.status.success() {
            assert_eq!(reply["receipt"]["actor"]["id"], json!(who));
        }
        reply
    }

    fn write(&self, who: Id, args: &Value) -> Id {
        let out = done(self.call(who, verbs::REVIEW.as_str(), args.clone()));
        serde_json::from_value::<ReviewReceipt>(out).unwrap().id
    }

    fn refused(&self, who: Id, args: &Value) {
        let reply = self.call(who, verbs::REVIEW.as_str(), args.clone());
        assert_eq!(
            reply["data"]["word"],
            json!(words::REVIEW_REFUSED),
            "{reply}"
        );
    }

    fn read(&self, reader: Id, request: Id) -> ReviewSeen {
        let out = done(self.call(
            reader,
            verbs::REVIEW_READ.as_str(),
            json!(ReviewRead { request }),
        ));
        serde_json::from_value(out).unwrap()
    }
}

// Only the model is a stand-in. A favorable verdict travels the normal second-reading route.
fn model_reply(server: TcpListener) {
    let (mut socket, _) = server.accept().unwrap();
    let mut input = BufReader::new(&socket);
    let mut length = 0;
    for header in input.by_ref().lines() {
        let header = header.unwrap().to_ascii_lowercase();
        if header.is_empty() {
            break;
        }
        if let Some(n) = header.strip_prefix("content-length:") {
            length = n.trim().parse().unwrap();
        }
    }
    let mut request = vec![0; length];
    input.read_exact(&mut request).unwrap();
    let reply = json!({"id":"reading", "object":"chat.completion", "model":"reader",
        "choices":[{"index":0,"message":{"role":"assistant","content":"verdict: land"},
        "finish_reason":"stop"}]})
    .to_string();
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{reply}",
        reply.len()
    )
    .unwrap();
}

fn second_reading(v: &Vault, subject: &ReviewSubject, server: TcpListener) {
    let host = &v.reader;
    let model = std::thread::spawn(move || model_reply(server));
    let place = json!(subject.place).to_string();
    let call = |verb: &str, args: Value| {
        done(run(v.command().args([
            "call",
            verb,
            "--place",
            &place,
            &args.to_string(),
        ])))
    };
    v.set("wire_chat.own_server", json!({"Text":host}));
    call(
        "model.provider.put",
        json!({
            "name":"own-server", "filler":"wire_chat", "locality":"OwnServer", "host":host,
            "base_path":"/v1", "login":null, "codecs":{"Generate":"openai.chat"},
            "requests_a_minute":0,"cache":{"warm_secs":0,"long_warm_secs":0,"blocks":0},
            "prepaid":false,"sends_output_cap":false,"max_output_tokens":0
        }),
    );
    call(
        "model.model.put",
        json!({
            "id":"own/reader", "kinds":["Generate"], "takes_images":false, "takes_audio":false,
            "context_tokens":32768, "max_output_tokens":4096,
            "prices":{"input":0,"output":0,"cache_read":0,"cache_write":0,"image":0,
                      "audio_in_second":0,"audio_out_second":0},
            "descriptions":["reader","","",""],"scores":[],"retires_at":null,"abilities":[]
        }),
    );
    call(
        "model.offer.put",
        json!({
            "name":"offer-reader", "model":"own/reader", "provider":"own-server",
            "wire_model":"reader", "kinds":["Generate"], "paid":"Free"
        }),
    );
    v.set(
        "model.roles",
        json!({"Map":{"reader":{"List":[{"Text":"offer-reader"}]}}}),
    );
    call("model.here.report", Value::Null);
    call(
        verbs::HAND_IN.as_str(),
        json!({"work":subject.work, "repo":"repo",
        "branch":"topic", "head":subject.hand_in, "route":"builder"}),
    );
    let reading = json!({"work":subject.work,"branch":"topic","piece":"review","route":"reader"});
    let answer = retry(v.command().args([
        "call",
        verbs::SECOND_READING.as_str(),
        "--place",
        &place,
        "--call",
        "advice",
        &reading.to_string(),
    ]));
    assert_eq!(answer["reading"]["verdict"], "land");
    model.join().unwrap();
}

#[test]
fn lane_piece() {
    use ReviewDecision::{Approve, Reject};
    use ReviewPhase::*;
    use ReviewStatus::*;
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut v = Vault::make(server.local_addr().unwrap().to_string());
    let issuer = v.seat("issuer", verbs::REVIEW.as_str());
    let referee = v.seat("referee", verbs::REVIEW.as_str());
    let reader = v.seat("reader", verbs::REVIEW_READ.as_str());
    let subject = ReviewSubject {
        work: "outside-review".into(),
        phase: Hand,
        place: v.place,
        task: id("task"),
        attempt: id("attempt"),
        base: "a".repeat(40),
        hand_in: "b".repeat(40),
        manifest: vec![id("proof"), id("result")],
        checker: id("checker"),
        policy: id("policy"),
    };
    let ask = json!(ReviewArgs::Request {
        key: id("ask"),
        subject: subject.clone()
    });
    for (field, value) in [
        ("work", json!("hidden/path")),
        ("manifest", json!([])),
        ("base", json!("abc")),
        ("hand_in", json!("z".repeat(40))),
        ("place", json!(Place::whole_world(id("other")))),
    ] {
        let mut bad = ask.clone();
        bad["Request"]["subject"][field] = value;
        v.refused(issuer, &bad);
    }
    let request = v.write(issuer, &ask);
    assert_eq!(v.write(issuer, &ask), request);
    assert_ne!(v.write(referee, &ask), request);
    let mut expected = ReviewSeen {
        request,
        issuer,
        subject: subject.clone(),
        status: Pending,
        history: vec![],
        effective: None,
    };
    assert_eq!(v.read(reader, request), expected);
    second_reading(&v, &subject, server);
    assert_eq!(v.read(reader, request), expected);

    let file = |key, decision, supersedes| {
        json!(ReviewArgs::File {
            key,
            request,
            issuer,
            subject: subject.clone(),
            decision,
            supersedes
        })
    };
    let first = file(id("first"), Reject, None);
    let rule = ReviewRule {
        place: v.place,
        phase: Hand,
        policy: subject.policy,
        referee,
    };
    let mut others: Vec<_> = [PacketGo, Proof, Ahead, Clearance, Audit, Count]
        .into_iter()
        .map(|phase| ReviewRule {
            phase,
            ..rule.clone()
        })
        .collect();
    others.push(ReviewRule {
        referee: issuer,
        ..rule.clone()
    });
    others.push(ReviewRule {
        place: Place::whole_world(id("other")),
        ..rule.clone()
    });
    others.push(ReviewRule {
        policy: id("wrong"),
        ..rule.clone()
    });
    v.policy(&others);
    v.refused(issuer, &file(id("self"), Approve, None));
    v.refused(referee, &first);
    v.policy(&[rule]);
    let mut wrong_issuer = first.clone();
    wrong_issuer["File"]["issuer"] = json!(reader);
    v.refused(referee, &wrong_issuer);
    for (field, value) in [
        ("work", json!("different")),
        ("phase", json!(Proof)),
        ("task", json!(id("other"))),
        ("attempt", json!(id("other"))),
        ("base", json!(subject.hand_in)),
        ("hand_in", json!(subject.base)),
        ("manifest", json!([id("result"), id("proof")])),
        ("checker", json!(id("other"))),
        ("policy", json!(id("other"))),
    ] {
        let mut bad = first.clone();
        bad["File"]["subject"][field] = value;
        v.refused(referee, &bad);
    }
    v.refused(referee, &file(id("first"), Reject, Some(request)));
    let no = v.write(referee, &first);
    expected.history.push(Filing {
        id: no,
        reviewer: referee,
        decision: Reject,
        supersedes: None,
    });
    expected.status = Dissent;
    expected.effective = Some(no);
    assert_eq!(v.read(reader, request), expected);
    v.refused(referee, &file(id("next"), Approve, None));
    v.refused(referee, &file(id("first"), Approve, Some(no)));
    let next = file(id("next"), Approve, Some(no));
    let yes = v.write(referee, &next);
    expected.history.push(Filing {
        id: yes,
        reviewer: referee,
        decision: Approve,
        supersedes: Some(no),
    });
    expected.status = Cleared;
    expected.effective = Some(yes);
    assert_eq!(v.read(reader, request), expected);

    v.reopen();
    assert_eq!(v.write(issuer, &ask), request);
    assert_eq!(v.write(referee, &first), no);
    assert_eq!(v.write(referee, &next), yes);
    v.refused(referee, &file(id("fork"), Reject, Some(no)));
    assert_eq!(v.read(reader, request), expected);
    v.policy(&[]);
    expected.status = Stale;
    expected.effective = None;
    v.refused(referee, &file(id("fresh"), Approve, Some(yes)));
    assert_eq!(v.write(referee, &next), yes);
    assert_eq!(v.read(reader, request), expected);
}
