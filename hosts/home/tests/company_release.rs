//! `release` in Home (row seat-publish-needs-the-releases-form), through the real program: linked after every earlier
//! pack and inert until the Owner installs it, then one filing and one local decision by distinct seats, each let in
//! with its own key. The checker may only file. The issuer reads and asks. The Owner answers at the app's side of the
//! door. A yes lets the Gate run the decision again; it never stands in for the evidence.

use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::hex;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use host_home as _;
use host_node::door;
use pack_release::admission::Pair;
use pack_release::filing::{Filing, Manifest, Part, ResultKind, Verdict};
use pack_release::inspection::{Inspection, Lookup};
use pack_release::requirements::place_key;
use pack_talk::forms::{End, PartArgs, PostArgs, TurnPlacing};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(50);

/// Every pack linked before `release`, in order. Not a claim about what is linked after it.
const EARLIER: &str = "\
talk notes recall consolidate dreamer model wire_chat extract agentdef loop tasks \
program git codemode code workspace board lens views artifacts plan wire_responses \
wire_messages library budget gpu linux-scope dispatch fold ads affect agent-buyers \
health agentvoice app booking browser buildcache calendar volume identity channels \
clipboard coach verification commitments care compliance correction critic crm delivery \
discovery documents seal esign egress resolve experiment google slate hubs lane \
lensadopt linear linkedin local mail feedback meetings queue train nativemail offer \
attribution owner-ops persona asr phone rented.gce rented.runpod rented.nebius sandbox \
savedquery search-visibility seatattach seatendpoint heal skills import summary speaker \
standq tasktype tools share trust judge fed voice web wire_gemini wire_system_one \
wire_embed wire_rerank wire_speech_hosted wire_speech_soniox wire_speech_voxcpm2 \
wire_speech_irodori wire_image_openai wire_image_gemini wire_image_openrouter \
wire_image_comfyui keepsake";

const VERBS: [&str; 3] = ["release.file", "release.read", "release.publish"];
const FORMS: [&str; 4] = [
    "release.form.filing",
    "release.form.pair",
    "release.form.lookup",
    "release.form.inspection",
];
const PARTS: [&str; 4] = ["evaluation-rows", "owner-card", "pictures", "scan"];

struct Home {
    child: Child,
    owner: PathBuf,
    seats: PathBuf,
}

impl Home {
    fn run(copy: &Machine) -> Self {
        let owner = door::door_in(&copy.keys());
        let seats = copy.folder().join("seats");
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(copy.data())
            .arg(copy.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .spawn()
            .expect("start oneiron");
        let mut home = Home {
            child,
            owner,
            seats,
        };
        let start = Instant::now();
        while [&home.seats, &home.owner]
            .iter()
            .any(|side| UnixStream::connect(side).is_err())
        {
            assert_eq!(home.child.try_wait().unwrap(), None, "oneiron exited early");
            assert!(start.elapsed() < WAIT, "waiting for the door");
            std::thread::sleep(POLL);
        }
        home
    }

    fn ask(&self, method: &str, params: Value) -> Value {
        door::ask(&self.owner, method, &params).expect("the door answers")
    }

    /// The Owner's act, done at once.
    fn owner(&self, verb: &str, args: Value) -> Value {
        let reply = self.ask("call", json!({"verb": verb, "args": args}));
        output(verb, reply)
    }

    /// The Owner's act, done at once or after his own confirm.
    fn confirmed(&self, name: &str, verb: &str, args: Value) -> Value {
        let call = json!({"verb": verb, "args": args, "call": name});
        let tell = || self.ask("call", call.clone());
        if is_held(&tell()) {
            self.answer(&self.one_ask(verb), "ApproveOnce");
        }
        output(verb, settled(tell))
    }

    /// The one open ask, which is about `verb`.
    fn one_ask(&self, verb: &str) -> Value {
        let open = self.owner("checkin.open_asks", Value::Null);
        let [ask] = open.as_array().unwrap().as_slice() else {
            panic!("expected one open ask, of {verb}: {open}")
        };
        assert_eq!(ask["verb"], verb, "{ask}");
        ask.clone()
    }

    fn answer(&self, ask: &Value, reply: &str) {
        let args = json!({
            "ask": ask["ask"], "effect": ask["effect"], "reply": reply, "proof": "ConfirmByHand"
        });
        self.owner("checkin.answer", args);
    }

    /// The Owner's configuration of one place.
    fn require(&self, name: &str, place: Place, parts: &[&str]) {
        let args = json!({
            "key": "release.required", "place": "Vault", "value": requirement(place, parts)
        });
        self.confirmed(name, "setting.set", args);
        assert_eq!(self.required(), requirement(place, parts));
    }

    fn required(&self) -> Value {
        self.owner("setting.read", json!("release.required"))["value"].clone()
    }

    /// The receipts of `verb` that applied something, from the Owner's list of all receipts.
    fn applied(&self, verb: &str) -> Vec<Value> {
        let (mut found, mut after) = (Vec::new(), Value::Null);
        loop {
            let ask = json!({"from": 0, "to": 9_999_999_999_999_u64, "after": after});
            let page = self.owner("vault.receipts", ask);
            let receipts = page["receipts"].as_array().unwrap();
            let of_verb = receipts.iter().filter(|r| r["verb"] == verb);
            found.extend(of_verb.filter(|r| r["end"] == "Applied").cloned());
            after = page["next"].clone();
            if after.is_null() {
                return found;
            }
        }
    }

    fn install(&self, pack: &str) {
        let mut install = Command::new(PROGRAM);
        install.args(["install", pack]);
        let ran = output_of(install.env(door::DOOR_VAR, &self.owner));
        assert!(ran.status.success(), "install {pack}: {ran:?}");
        let said: Value = serde_json::from_slice(&ran.stdout).unwrap();
        assert_eq!(said["answer"], "done", "{said}");
    }

    fn installed(&self, pack: &str) -> bool {
        let shown = self.owner("pack.list_catalogue", Value::Null);
        let packs = shown["packs"].as_array().unwrap();
        packs.iter().any(|shown| shown["name"] == pack)
    }

    fn stop(mut self) {
        assert_eq!(self.ask("stop", json!({}))["result"]["stopping"], true);
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn is_held(reply: &Value) -> bool {
    reply["result"]["answer"] == "held"
}

/// The end of a call told again until it waits no more.
fn settled(tell: impl Fn() -> Value) -> Value {
    let start = Instant::now();
    loop {
        let reply = tell();
        if !is_held(&reply) {
            return reply;
        }
        assert!(start.elapsed() < WAIT, "still held: {reply}");
        std::thread::sleep(POLL);
    }
}

fn output(what: &str, mut reply: Value) -> Value {
    assert_eq!(reply["result"]["answer"], "done", "{what}: {reply}");
    reply["result"]["output"].take()
}

fn word(reply: &Value) -> &str {
    let word = &reply["error"]["data"]["word"];
    word.as_str()
        .unwrap_or_else(|| panic!("no refusal: {reply}"))
}

fn requirement(place: Place, parts: &[&str]) -> Value {
    let parts: Vec<Value> = parts.iter().map(|part| json!({"Text": part})).collect();
    json!({"Map": {(place_key(place)): {"List": parts}}})
}

/// An agent of its own person and key, with one Grant of `powers` by name at one place, and no role.
struct Seat {
    key: door::OwnKey,
    person: Id,
    place: Place,
    grant: Id,
}

impl Seat {
    fn enrol(home: &Home, copy: &Machine, label: &str, place: Place, powers: &[&str]) -> Self {
        let invite = json!({
            "kind": "Agent", "label": label, "lasts": 86_400_000,
            "by_link": false, "asks_account": false
        });
        let invited = home.owner("people.invite", invite);
        let accept = json!({"invitation": invited["invitation"]});
        home.owner("people.accept", accept);
        let holder = json!({"kind": "Person", "id": invited["person"]});
        let give = json!({
            "holder": holder, "role": null, "powers": powers, "reach": {"At": place},
            "kind": "Ordinary", "line_maxima": {}, "widens": null
        });
        home.confirmed(&format!("give {label}"), "grant.give", give);
        let status = home.ask("status", json!({}))["result"].clone();
        let named = json!({
            "agent": invited["person"], "machine": status["machine"], "moved_from": null
        });
        home.owner("machine.name_agent", named);
        let key = door::OwnKey::make(&copy.folder().join(format!("{label}-key"))).unwrap();
        let enrol = json!(key.enrol_args(
            serde_json::from_value(status["vault"].clone()).unwrap(),
            serde_json::from_value(invited["person"].clone()).unwrap(),
        ));
        home.confirmed(&format!("enrol {label}"), "people.enrol_key", enrol);

        let shown = home.owner("grant.show", Value::Null);
        let grants = shown["grants"].as_array().unwrap().iter();
        let held: Vec<&Value> = grants.filter(|g| g[0]["holder"] == holder).collect();
        assert_eq!(held.len(), 1, "{label} holds one Grant: {held:?}");
        let grant = serde_json::from_value(held[0][0]["id"].clone()).unwrap();
        Seat {
            key,
            person: serde_json::from_value(invited["person"].clone()).unwrap(),
            place,
            grant,
        }
    }

    /// One call of this seat's, proved by its own key: the same `name` is the same call told again.
    fn tell(&self, home: &Home, name: &str, verb: &str, args: Value) -> Value {
        self.call(
            home,
            json!({"call": name, "verb": verb, "place": self.place, "args": args}),
        )
    }

    fn call(&self, home: &Home, params: Value) -> Value {
        let (reply, _) = door::call_as(&home.seats, &self.key, &params.to_string()).unwrap();
        reply
    }

    fn file(&self, home: &Home, name: &str, filing: &Filing) -> Pair {
        let reply = self.tell(home, name, "release.file", json!(filing));
        serde_json::from_value(output(name, reply)).unwrap()
    }

    fn read(&self, home: &Home, request: Id) -> Inspection {
        let lookup = Lookup { request };
        let read = json!({"verb": "release.read", "place": self.place, "args": lookup});
        serde_json::from_value(output("release.read", self.call(home, read))).unwrap()
    }

    /// This seat asks to publish: the call is held, and the one ask of it is before the Owner.
    fn asks(&self, home: &Home, name: &str, pair: &Pair) -> Value {
        let reply = self.tell(home, name, "release.publish", json!(pair));
        assert!(is_held(&reply), "{name}: {reply}");
        let ask = home.one_ask("release.publish");
        assert_eq!(ask["asker"], json!(self.person), "{ask}");
        ask
    }

    /// The end of a publish told again under its own name.
    fn end(&self, home: &Home, name: &str, pair: &Pair) -> Value {
        settled(|| self.tell(home, name, "release.publish", json!(pair)))
    }

    /// The Owner says yes to this publish, and it ends refused all the same: with this word.
    fn refused_after_yes(&self, home: &Home, name: &str, pair: &Pair, ask: &Value) -> String {
        home.answer(ask, "ApproveOnce");
        word(&self.end(home, name, pair)).to_owned()
    }
}

/// A checked filing that `issuer` may publish under its own Grant, with the `parts` named.
fn filing(issuer: &Seat, request: Id, label: &str, parts: &[&str], result: ResultKind) -> Filing {
    let digest = |what: &str| hex::encode(&file_hash(format!("{label} {what}").as_bytes()));
    let named = parts.iter().map(|part| Part {
        name: (*part).into(),
        digest: digest(part),
    });
    let manifest = Manifest {
        request,
        asker: issuer.person,
        source: digest("source"),
        publisher: issuer.person,
        under: vec![issuer.grant],
        target: digest("target"),
        audience: digest("audience"),
        payload: digest("payload"),
        parts: named.collect(),
    };
    let verdict = Verdict {
        manifest: manifest.digest_at(issuer.place).expect("a manifest"),
        result,
    };
    Filing { manifest, verdict }
}

fn new_place() -> Place {
    serde_json::from_str(&door::new_world_place()).unwrap()
}

/// An id nobody has used: a new world's.
fn new_id() -> Id {
    new_place().world
}

fn make() -> Machine {
    let copy = Machine::new();
    let made = output_of(
        Command::new(PROGRAM)
            .arg("make")
            .arg(copy.data())
            .arg(copy.keys())
            .args(["--first-person", "Ann"]),
    );
    assert!(made.status.success(), "make: {made:?}");
    copy
}

/// The stored rows of the closed vault whose table or kind is under `name`.
fn rows_under(copy: &Machine, name: &str) -> Vec<(RowKey, Row)> {
    let rows = copy.stored_rows();
    assert!(!rows.is_empty(), "expected the vault's own rows");
    let under = |of: &str| {
        of.strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    rows.into_iter()
        .filter(|(key, row)| under(key.table.as_str()) || under(row.kind.as_str()))
        .collect()
}

/// A vault with `release` installed and configured at one place, a checker and an issuer; and beside it `talk`, with
/// one turn of the Owner's in a room of that place.
struct House {
    copy: Machine,
    checker: Seat,
    issuer: Seat,
}

fn house() -> (House, Home) {
    let copy = make();
    let home = Home::run(&copy);
    home.install("talk");
    home.install("release");
    let place = new_place();
    let at_the_place = |verb: &str, args: Value| {
        let call = json!({"verb": verb, "place": place, "args": args});
        output(verb, home.ask("call", call))
    };
    let room = at_the_place("scope.make_room", Value::Null);
    let turn = PostArgs {
        placing: TurnPlacing {
            room: serde_json::from_value(room).unwrap(),
            thread: None,
            head: None,
            answers: None,
            addressed: vec![],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: "The house is open.".into(),
            quote: None,
        }],
        end: End::Complete,
        level: None,
    };
    at_the_place("talk.turn.post", json!(turn));

    home.require("the house's four parts", place, &PARTS);
    let checker = Seat::enrol(&home, &copy, "checker", place, &["release.file"]);
    let decides = ["release.publish", "release.read", "memory.read"];
    let issuer = Seat::enrol(&home, &copy, "issuer", place, &decides);
    let house = House {
        copy,
        checker,
        issuer,
    };
    (house, home)
}

/// Ready is a row of this vault: the room holds the Owner's own turn alone, and no request left or waits to leave.
fn assert_nothing_went_out(copy: &Machine) {
    let turns = rows_under(copy, "memory.turn");
    assert_eq!(turns.len(), 1, "{turns:?}");
    let requests = rows_under(copy, "gate.intent");
    assert!(requests.is_empty(), "{requests:?}");
}

#[test]
fn installed_forms_and_setting() {
    let copy = make();
    let home = Home::run(&copy);
    let linked = home.ask("linked", json!({}));
    let packs = linked["result"]["packs"].as_array().unwrap();
    let names: Vec<&str> = packs.iter().map(|p| p["name"].as_str().unwrap()).collect();
    let earlier: Vec<&str> = EARLIER.split_whitespace().collect();
    assert_eq!(names[..earlier.len()], earlier, "an earlier link moved");
    assert_eq!(names.get(earlier.len()), Some(&"release"), "{names:?}");
    assert_eq!(names.iter().filter(|name| **name == "release").count(), 1);

    // Linked and not installed: no verb, no catalogue entry and no row.
    let place = new_place();
    let request = new_id();
    let pair = Pair {
        request,
        revision: new_id(),
    };
    for verb in VERBS {
        let call = json!({"verb": verb, "place": place, "args_raw": ""});
        assert_eq!(word(&home.ask("call", call)), "gate.no_such_verb", "{verb}");
    }
    assert!(!home.installed("release"));
    home.stop();
    assert!(rows_under(&copy, "release").is_empty());

    let home = Home::run(&copy);
    home.install("release");
    assert!(home.installed("release"));
    for form in FORMS {
        let said = home.ask("form_schema", json!({"form": form}));
        assert!(said["result"]["schema"].is_object(), "{form}: {said}");
    }
    let checker = Seat::enrol(&home, &copy, "checker", place, &["release.file"]);
    let decides = ["release.publish", "release.read", "memory.read"];
    let issuer = Seat::enrol(&home, &copy, "issuer", place, &decides);

    // Installed and not configured: no filing is taken. The Owner configures the place, and nobody else does.
    let filed = filing(&issuer, request, "first", &PARTS, ResultKind::Clean);
    let file = |name: &str| checker.tell(&home, name, "release.file", json!(filed));
    assert_eq!(home.required(), json!({"Map": {}}));
    assert_eq!(word(&file("before the setting")), "release.policy");
    let set = json!({
        "key": "release.required", "place": "Vault", "value": requirement(place, &["scan"])
    });
    for seat in [&checker, &issuer] {
        let tried = seat.tell(&home, "a seat's own policy", "setting.set", set.clone());
        assert!(tried["error"].is_object(), "{tried}");
    }
    assert_eq!(home.required(), json!({"Map": {}}));
    home.require("the house's four parts", place, &PARTS);

    // The door takes the typed forms and nothing beside them; a request alone is no pair and opens no ask.
    let mut unknown = json!(filed);
    unknown["manifest"]["note"] = json!("a word of the owner's");
    let tried = checker.tell(&home, "an unknown field", "release.file", unknown);
    assert!(tried["error"].is_object(), "{tried}");
    let bare = json!({"request": request});
    let tried = issuer.tell(&home, "a bare request", "release.publish", bare);
    assert!(tried["error"].is_object(), "{tried}");
    assert_eq!(home.owner("checkin.open_asks", Value::Null), json!([]));

    // The real filing, read where it was filed by who may read it, and nowhere else.
    let pair_filed: Pair = serde_json::from_value(output("file", file("filed"))).unwrap();
    assert_eq!(pair_filed.request, request);
    let seen = issuer.read(&home, request);
    assert_eq!(seen.filing, filed);
    assert_eq!(seen.required, PARTS);
    assert_eq!(seen.revision, pair_filed.revision);
    assert_eq!((seen.filed_by, seen.ready_by), (checker.person, None));
    let lookup = json!(Lookup { request });
    let blind = checker.tell(&home, "the checker reads", "release.read", lookup.clone());
    assert_eq!(word(&blind), "grant.missing_power");
    let owner_reads = |at: Place| {
        let read = json!({"verb": "release.read", "place": at, "args": lookup});
        home.ask("call", read)
    };
    assert_eq!(output("the Owner reads", owner_reads(place)), json!(seen));
    assert_eq!(word(&owner_reads(new_place())), "release.missing");

    // The Owner is asked before anything is looked up, and a yes makes nothing ready that was never filed.
    let elsewhere = Pair {
        request: new_id(),
        ..pair.clone()
    };
    for (name, pair, expected) in [
        ("a revision never filed", &pair, "release.stale"),
        ("a request never filed", &elsewhere, "release.missing"),
    ] {
        let ask = issuer.asks(&home, name, pair);
        let end = issuer.refused_after_yes(&home, name, pair, &ask);
        assert_eq!(end, expected, "{name}");
    }
    home.stop();
}

#[test]
fn one_ready_across_restart() {
    let (house, home) = house();
    let House {
        copy,
        checker,
        issuer,
    } = &house;
    let request = new_id();
    let filed = filing(issuer, request, "ready", &PARTS, ResultKind::Clean);
    let pair = checker.file(&home, "the filing", &filed);

    // The issuer asks and nothing is ready yet. The yes at the app makes it ready, once.
    let first = issuer.asks(&home, "the decision", &pair);
    assert_eq!(issuer.read(&home, request).ready_by, None);
    assert_eq!(home.applied("release.publish"), [] as [Value; 0]);
    home.answer(&first, "ApproveOnce");
    let ready = issuer.end(&home, "the decision", &pair);
    assert_eq!(output("the decision", ready.clone()), json!(pair));
    let receipt = ready["result"]["receipt"].clone();
    assert_eq!(receipt["actor"]["id"], json!(issuer.person), "{receipt}");
    assert_eq!(receipt["end"], "Applied", "{receipt}");
    assert_eq!(receipt["word"], "release.ready", "{receipt}");
    assert_eq!(receipt["under"], json!([issuer.grant]), "{receipt}");
    let applied = home.applied("release.publish");
    assert_eq!(applied.len(), 1, "{applied:?}");
    assert_eq!(applied[0]["receipt"], receipt["id"]);

    // Another request is denied at the app: it ends refused and is never ready.
    let denied = filing(issuer, new_id(), "denied", &PARTS, ResultKind::Clean);
    let no = checker.file(&home, "the filing to deny", &denied);
    let ask = issuer.asks(&home, "denied", &no);
    home.answer(&ask, "Deny");
    let end = issuer.end(&home, "denied", &no);
    assert_eq!(word(&end), "gate.ask_denied");
    assert_eq!(issuer.read(&home, no.request).ready_by, None);
    home.stop();

    let heads = rows_under(copy, "release.head");
    assert_eq!(heads.len(), 2, "one fence for each request");
    assert_nothing_went_out(copy);

    let home = Home::run(copy);
    let seen = issuer.read(&home, request);
    assert_eq!(seen.ready_by, Some(issuer.person));
    assert_eq!((seen.revision, seen.filing), (pair.revision, filed));
    let again = issuer.end(&home, "the decision", &pair);
    assert_eq!(output("told again", again.clone()), json!(pair));
    assert_eq!(again["result"]["receipt"], receipt, "the same answer");

    // Closed: neither a new decision with its own yes nor a new filing opens it again.
    let ask = issuer.asks(&home, "a second decision", &pair);
    let end = issuer.refused_after_yes(&home, "a second decision", &pair, &ask);
    assert_eq!(end, "release.closed");
    let more = filing(issuer, request, "more", &PARTS, ResultKind::Clean);
    let refile = checker.tell(&home, "a later filing", "release.file", json!(more));
    assert_eq!(word(&refile), "release.closed");
    assert_eq!(home.applied("release.publish"), applied);
    home.stop();
    assert_eq!(rows_under(copy, "release.head"), heads);
    assert_nothing_went_out(copy);
}

#[test]
fn yes_does_not_replace_evidence() {
    let (house, home) = house();
    let House {
        checker, issuer, ..
    } = &house;
    let request = new_id();
    let clean = |label: &str, parts: &[&str]| {
        let filed = filing(issuer, request, label, parts, ResultKind::Clean);
        checker.file(&home, label, &filed)
    };

    // The checker files again while the ask waits: the yes was about another revision.
    let old = clean("before the refile", &PARTS);
    let ask = issuer.asks(&home, "asked, then refiled", &old);
    let current = clean("the refile", &PARTS);
    let end = issuer.refused_after_yes(&home, "asked, then refiled", &old, &ask);
    assert_eq!(end, "release.stale");
    assert_eq!(issuer.read(&home, request).revision, current.revision);

    // The Owner changes what the place requires while the ask waits, though the filing holds every part of it.
    let ask = issuer.asks(&home, "asked, then the policy", &current);
    home.require("fewer parts", issuer.place, &["scan"]);
    let end = issuer.refused_after_yes(&home, "asked, then the policy", &current, &ask);
    assert_eq!(end, "release.stale");

    // A verdict that is not clean, a part that is not there and other Grants: a yes covers none of them.
    let scan = &["scan"][..];
    let hit = filing(issuer, request, "a hit", scan, ResultKind::Hit);
    let bare = filing(issuer, request, "no part", &[], ResultKind::Clean);
    let mut other = filing(issuer, request, "other grants", scan, ResultKind::Clean);
    other.manifest.under = vec![checker.grant];
    other.verdict.manifest = other.manifest.digest_at(issuer.place).unwrap();
    let unfit = [
        ("a hit", hit, "release.verdict"),
        ("no part", bare, "release.parts"),
        ("other grants", other, "gate.power_ended"),
    ];
    for (name, filed, expected) in unfit {
        let pair = checker.file(&home, name, &filed);
        let ask = issuer.asks(&home, &format!("ask {name}"), &pair);
        let end = issuer.refused_after_yes(&home, &format!("ask {name}"), &pair, &ask);
        assert_eq!(end, expected, "{name}");
        assert_eq!(issuer.read(&home, request).ready_by, None, "{name}");
    }
    assert_eq!(home.applied("release.publish"), [] as [Value; 0]);

    // The same request, filed fit for what the place requires now, goes with its own yes.
    let fit = clean("fit", scan);
    let ask = issuer.asks(&home, "the fit one", &fit);
    home.answer(&ask, "ApproveOnce");
    let end = issuer.end(&home, "the fit one", &fit);
    assert_eq!(output("the fit one", end), json!(fit));
    assert_eq!(home.applied("release.publish").len(), 1);
    home.stop();
}
