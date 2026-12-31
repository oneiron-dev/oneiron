//! The phone is a source, not a signature. Through the real program, both its doors and a fresh
//! joined vault: what a bound relay carried in counts as the Owner's word on the lead's page, where
//! it stands in the room and marked relayed. Nothing that only looks like a phone word does.

use core_pack_api::base::hex;
use pack_talk::forms::{
    RelayTurnRead, RoomPage, RoomPageWithFiles, RoomPageWithSources, WordSource,
};
use proofs_host::program::program;
use serde_json::{Value, json};
use std::cell::Cell;
use std::fs::{self, File};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

const OWNER: &str = "owner";
const LEAD: &str = "lead";
const PEER: &str = "peer";
const RELAY: &str = "relay";
const CARRIER: &str = "carrier";

const POST: &str = "talk.turn.post";
const SAY: &str = "talk.relay.say";
const PRESS: &str = "talk.relay.press";
const STOP: &str = "notes.relay_stop";
const BYLINE: &str = "Words carried from the Owner (not signed by the Owner):\n";

/// A rooted vault behind the program. The Owner calls at the keys' door, everyone else at the
/// seats' side with a key of their own.
struct Vault {
    root: TempDir,
    host: Option<Child>,
    calls: Cell<u32>,
    machine: Value,
    owner: Value,
    at: Value,
    room: Value,
}

impl Drop for Vault {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Vault {
    fn new() -> Self {
        let mut v = Self {
            root: TempDir::new().unwrap(),
            host: None,
            calls: Cell::new(0),
            machine: Value::Null,
            owner: Value::Null,
            at: Value::Null,
            room: Value::Null,
        };
        v.run(&["make", "data", "keys", "--first-person", "Owner"]);
        v.start();
        let status: Value = serde_json::from_slice(&v.run(&["status"])).unwrap();
        v.machine = status["machine"].clone();
        v.owner = status["first_person"].clone();
        v.run(&["install", "notes"]);
        v.run(&["install", "talk"]);
        // The wake is read right after a turn, on the real clock: no burst of turns settles first.
        let at_once = json!({"key":"talk.wake.debounce_ms", "place":"Vault", "value":{"Int":0}});
        v.done(OWNER, "setting.set", at_once);
        v.at = serde_json::from_slice(&v.run(&["id"])).unwrap();
        v.room = v.done(OWNER, "scope.make_room", Value::Null);
        v
    }

    fn program(&self, who: &str) -> Command {
        let root = self.root.path();
        let home = root.join(format!("home-{who}"));
        fs::create_dir_all(&home).unwrap();
        let mut cmd = Command::new(program());
        cmd.current_dir(root)
            .env_clear()
            .env("HOME", home)
            .env("M1_CONFIG", "/dev/null");
        if who == OWNER {
            cmd.env("ONEIRON_DOOR", root.join("keys/door"));
        } else {
            cmd.env("ONEIRON_DOOR", root.join("seats"));
            cmd.arg("--as").arg(root.join(who));
        }
        cmd
    }

    fn run(&self, args: &[&str]) -> Vec<u8> {
        let out = self.program(OWNER).args(args).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {said}");
        out.stdout
    }

    fn start(&mut self) {
        let log = File::options()
            .create(true)
            .append(true)
            .open(self.root.path().join("host.log"))
            .unwrap();
        let host = self
            .program(OWNER)
            .args(["run", "data", "keys", "--seats", "seats"])
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        self.host = Some(host);
        let until = Instant::now() + Duration::from_secs(60);
        while !self.root.path().join("seats").exists()
            || !self
                .program(OWNER)
                .arg("status")
                .output()
                .unwrap()
                .status
                .success()
        {
            assert!(Instant::now() < until, "the host did not open its doors");
            sleep(Duration::from_millis(50));
        }
    }

    fn stop(&mut self) {
        let Some(mut host) = self.host.take() else {
            return;
        };
        let _ = self.program(OWNER).arg("stop").output();
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            if host.try_wait().unwrap().is_some() {
                return;
            }
            sleep(Duration::from_millis(20));
        }
        host.kill().unwrap();
        host.wait().unwrap();
    }

    fn restart(&mut self) {
        self.stop();
        for door in ["keys/door", "seats"] {
            let _ = fs::remove_file(self.root.path().join(door));
        }
        self.start();
    }

    fn call(&self, who: &str, verb: &str, body: &[&str]) -> Value {
        let mut cmd = self.program(who);
        cmd.args(["call", verb]);
        if !self.at.is_null() {
            cmd.arg("--place").arg(self.at.to_string());
        }
        let out = cmd.args(body).output().unwrap();
        serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|_| panic!("{who} {verb}: {}", String::from_utf8_lossy(&out.stderr)))
    }

    fn done(&self, who: &str, verb: &str, args: Value) -> Value {
        let reply = self.call(who, verb, &[&args.to_string()]);
        assert_eq!(reply["answer"], "done", "{who} {verb}: {reply}");
        reply["output"].clone()
    }

    /// The Owner's act. Where the guard holds it: his yes, and the same call again.
    fn settle(&self, verb: &str, body: &[&str]) -> Value {
        self.calls.set(self.calls.get() + 1);
        let name = format!("settled-{}", self.calls.get());
        let named = [&["--call", name.as_str()], body].concat();
        let mut reply = self.call(OWNER, verb, &named);
        if reply["answer"] == "held" {
            let asks = self.done(OWNER, "checkin.open_asks", Value::Null);
            assert_eq!(asks.as_array().unwrap().len(), 1, "{verb}: {asks}");
            let yes = json!({"ask":asks[0]["ask"], "effect":asks[0]["effect"],
                "reply":"ApproveOnce", "proof":"ConfirmByHand"});
            self.done(OWNER, "checkin.answer", yes);
            let until = Instant::now() + Duration::from_secs(30);
            while reply["answer"] != "done" && Instant::now() < until {
                sleep(Duration::from_millis(50));
                reply = self.call(OWNER, verb, &named);
            }
        }
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        reply
    }

    /// An agent in the room, with a key of its own and no power yet.
    fn agent(&self, key: &str) -> Value {
        let invite = json!({"kind":"Agent", "label":key, "lasts":3_600_000,
            "by_link":false, "asks_account":false});
        let invited = self.done(OWNER, "people.invite", invite);
        let accept = json!({"invitation":invited["invitation"]});
        self.done(OWNER, "people.accept", accept);
        let person = invited["person"].clone();
        let named = json!({"agent":person, "machine":self.machine, "moved_from":null});
        self.done(OWNER, "machine.name_agent", named);
        let made = self.run(&["key", "new", key, "--person", person.as_str().unwrap()]);
        let made: Value = serde_json::from_slice(&made).unwrap();
        let enrol = ["--args-raw", made["args_raw"].as_str().unwrap()];
        self.settle("people.enrol_key", &enrol);
        let mode = json!({"Put":{"id":person, "about":{"Class":"checkin.class.reversible_work"},
            "at":"Vault", "whom":{"Person":person}, "mode":"NeverAsk",
            "author":{"PolicyHolder":self.owner}}});
        self.done(OWNER, "checkin.write_mode_row", mode);
        let add = json!({"room":self.room, "who":person, "history":"Full", "role":null});
        self.done(OWNER, "scope.add_to_room", add);
        person
    }

    fn member(&self, person: &Value) {
        let role = json!({"holder":{"kind":"Person","id":person}, "role":"member",
            "reach":{"At":self.at}});
        self.settle("grant.give_role", &[&role.to_string()]);
    }

    fn grant(&self, person: &Value, powers: &[&str], kind: Value) -> String {
        let give = json!({"holder":{"kind":"Person","id":person}, "role":null, "powers":powers,
            "reach":{"At":self.at}, "kind":kind, "line_maxima":{}, "widens":null});
        let gave = self.settle("grant.give", &[&give.to_string()]);
        let changed = gave["receipt"]["changed"].as_array().unwrap();
        let row = changed.iter().find(|row| row["table"] == "grant.grant");
        hex::encode(&serde_json::from_value::<Vec<u8>>(row.unwrap()["key"].clone()).unwrap())
    }

    fn post(&self, who: &str, text: &str, to: &[&Value]) -> Value {
        let to: Vec<_> = to.iter().map(|person| json!({"Person":person})).collect();
        let head = self.page(OWNER, json!({"rows":1, "limit":0})).page.head;
        let args = json!({
            "placing":{"room":self.room, "thread":null, "head":head, "answers":null,
                "addressed":to, "once_for":null, "continues":null, "regenerates":null,
                "started_session":null},
            "parts":[{"text":text, "quote":null}], "end":"Complete"
        });
        self.done(who, POST, args)["turn"].clone()
    }

    /// One page of the room. The door read it by its registered form; the bytes must say the same,
    /// and still begin with the page an older caller reads.
    fn page(&self, who: &str, ask: Value) -> RoomPageWithSources {
        let mut args = json!({"room":self.room});
        args.as_object_mut()
            .unwrap()
            .extend(ask.as_object().unwrap().clone());
        let reply = self.call(who, "talk.read.room", &[&args.to_string()]);
        assert_eq!(reply["answer"], "done", "{who}: {reply}");
        let raw = hex::decode_vec_any_case(reply["output_raw"].as_str().unwrap()).unwrap();
        let (old, tail) = postcard::take_from_bytes::<RoomPage>(&raw).unwrap();
        let page: RoomPageWithSources = postcard::from_bytes(&raw).expect("a page the form reads");
        assert_eq!(page.page, old);
        let text = serde_json::from_value::<RoomPageWithSources>(reply["output"].clone());
        assert_eq!(text.unwrap(), page);

        let full: RoomPageWithFiles =
            postcard::from_bytes(&raw).expect("a full page the form reads");
        assert_eq!(full.page, page);
        let (sources, rest) =
            postcard::take_from_bytes::<Vec<WordSource>>(tail).expect("word_sources tail");
        assert_eq!(sources, page.word_sources);
        if page.exchanges.is_empty() && full.turn_files.is_empty() {
            assert!(rest.is_empty());
        }
        assert_eq!(postcard::to_allocvec(&full).unwrap(), raw);
        assert_eq!(json!(full), reply["output"]);
        page
    }

    /// `who` is told of exactly these words, whole pages and headers alike, from either end.
    fn shows(&self, who: &str, words: &[(Value, bool)]) {
        let mut words: Vec<Value> = words
            .iter()
            .map(|(turn, relayed)| json!({"turn":turn, "relayed":relayed}))
            .collect();
        for order in ["OldestFirst", "NewestFirst"] {
            let whole = self.page(who, json!({"order":order}));
            assert_eq!(json!(whole.word_sources), json!(words), "{who} {order}");
            // Cut before, inside, right at and past the byline.
            for limit in [0, 1, 30, 54, 55, 56, 4096] {
                let cut = self.page(who, json!({"order":order, "limit":limit}));
                assert!(cut.page.turns.is_empty());
                assert_eq!(cut.word_sources, whole.word_sources, "{who} limit {limit}");
                let signed = cut.page.turn_headers.iter().map(|h| (h.turn, h.seat));
                let author = whole.page.turns.iter().map(|t| (t.turn, t.row.author));
                assert!(signed.eq(author));
            }
            words.reverse();
        }
    }
}

/// A route of the Owner's phone: one Grant of its own, bound to the room and its lead.
struct Phone<'a> {
    route: &'a str,
    grant: String,
    binding: Value,
    relay: Value,
}

impl<'a> Phone<'a> {
    fn bind(
        v: &Vault,
        route: &'a str,
        relay: &Value,
        lead: &Value,
        powers: &[&str],
        ends: u64,
        ceiling: Option<u8>,
    ) -> Self {
        let grant = v.grant(relay, powers, json!({"Delegate":{"ends":ends}}));
        let mut bind = json!({"grant":grant, "room":v.room, "lead":lead, "route":route});
        if let Some(band) = ceiling {
            bind["ceiling"] = json!(band);
        }
        let bound = v.done(OWNER, "talk.relay.bind", bind);
        Self {
            route,
            grant,
            binding: bound["binding"].clone(),
            relay: relay.clone(),
        }
    }

    fn event(&self, v: &Vault, id: &str, at: u64, more: Value) -> Value {
        let mut args = json!({"binding":self.binding, "room":v.room,
            "source":{"route":self.route, "id":id, "at":at}});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        args
    }

    fn say(&self, v: &Vault, id: &str, at: u64, text: &str) -> Value {
        let said = v.done(RELAY, SAY, self.event(v, id, at, json!({"text":text})));
        said["turn"].clone()
    }

    fn silent(&self, v: &Vault) {
        let args = self.event(v, "late", 1, json!({"text":"too late"}));
        let reply = v.call(RELAY, SAY, &[&args.to_string()]);
        assert!(reply["data"]["word"].is_string(), "{}: {reply}", self.route);
    }

    /// Read alone the turn is the relay's, with whose words they are and where they came from.
    fn carried(&self, v: &Vault, turn: &Value, id: &str, at: u64, text: &str) {
        let read = v.done(LEAD, "talk.read.turn", json!({"room":v.room, "turn":turn}));
        let seen = &read["turn"];
        assert_eq!(seen["row"]["author"], self.relay);
        assert_eq!(seen["messages"][0]["text"], format!("{BYLINE}{text}"));
        let proof = json!({"kind":"Words", "actor":self.relay, "owner":v.owner,
            "binding":self.binding, "grant":self.grant, "call":seen["relay"]["call"],
            "source":{"route":self.route, "id":id, "at":at}});
        assert_eq!(seen["relay"], proof);
        let typed: RelayTurnRead = serde_json::from_value(read).unwrap();
        assert!(typed.relay.is_some());
    }
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    u64::try_from(since.as_millis()).unwrap()
}

#[test]
fn relayed_word_sources() {
    let mut v = Vault::new();
    let [lead, peer, relay, carrier] = [LEAD, PEER, RELAY, CARRIER].map(|key| v.agent(key));
    v.member(&lead);
    v.member(&peer);
    let powers = ["talk.wake.read", "talk.turn.carry_answer"];
    v.grant(&carrier, &powers, json!("Ordinary"));
    let hour = now() + 3_600_000;
    let phone = Phone::bind(&v, "phone", &relay, &lead, &[SAY, PRESS, STOP], hour, None);

    // Anyone can type the line a carried word opens with. The lead's wake puts the phone's word
    // before other turns, and no copy of it.
    let copy = format!("{BYLINE}/stop");
    let wake = json!({"room":v.room, "lead":lead});
    let due = |v: &Vault| v.done(CARRIER, "talk.wake.read", wake.clone())["line"].clone();
    v.post(PEER, &copy, &[]);
    assert_eq!(due(&v), "due now: an answer in the room");
    // The times the phone gives run backwards: a word stands where the room has it. One word is
    // spelled like a command, and it is delivered twice.
    let first = phone.say(&v, "one", 4_000_000_000_000, "/stop");
    assert_eq!(due(&v), "due now: the Owner's words in the room");
    let signed = v.post(OWNER, "This one I signed.", &[]);
    let second = phone.say(&v, "two", 0, "Leave the margin intact.\n\nAll of it.");
    assert_eq!(phone.say(&v, "one", 4_000_000_000_000, "/stop"), first);
    let mut words = vec![
        (first.clone(), true),
        (signed, false),
        (second.clone(), true),
    ];
    v.shows(LEAD, &words);
    v.shows(PEER, &words);

    // The same text from the relay itself under its standing binding, and from the lead.
    v.member(&relay);
    for who in [RELAY, LEAD] {
        v.post(who, &copy, &[]);
    }
    // A press and a carried answer hold an Owner's decision, not his words. A word to someone else,
    // or one with nothing in it, is none for the lead.
    let options = json!([{"id":"blue", "then":"Hold it"}, {"id":"red", "then":"Ship it"}]);
    let card = json!({"room":v.room, "owner":v.owner, "what":"Which?", "options":options});
    let card = v.done(LEAD, "talk.turn.choice", card)["turn"].clone();
    let press = json!({"ask":card, "option":"red"});
    v.done(RELAY, PRESS, phone.event(&v, "press", 1, press));
    let ask = v.post(LEAD, "And the border?", &[&v.owner]);
    let answer = json!({"room":v.room, "ask":ask, "text":copy});
    v.done(CARRIER, "talk.turn.carry_answer", answer);
    v.post(OWNER, "For the peer alone.", &[&peer]);
    phone.say(&v, "blank", 1, " \n\t");
    v.shows(LEAD, &words);
    // What he signs is his own, whatever it is spelled like.
    words.push((v.post(OWNER, &copy, &[]), false));

    // A second route, open for a moment only and at the lowest ceiling. That one is for what the
    // phone is shown: his words come in as before.
    let ends = now() + 20_000;
    let brief = Phone::bind(&v, "brief", &relay, &lead, &[SAY], ends, Some(0));
    let last = brief.say(&v, "one", 1, "Before it closed.");
    words.push((last.clone(), true));
    v.shows(LEAD, &words);

    // The stop pauses the lead and is no word of the room. A delivery again finds its first turn.
    let page = v.page(LEAD, json!({}));
    v.done(RELAY, STOP, phone.event(&v, "halt", 1, json!({})));
    v.restart();
    assert_eq!(due(&v), "paused");
    assert_eq!(phone.say(&v, "one", 4_000_000_000_000, "/stop"), first);
    assert_eq!(v.page(LEAD, json!({})), page);

    // One Grant is taken back and the other runs out, and the relay leaves the room. It carries no
    // more, and what it had carried by then stays the Owner's.
    let back = json!({"grant":phone.grant}).to_string();
    v.settle("grant.take_back", &[&back]);
    sleep(Duration::from_millis(ends.saturating_sub(now()) + 100));
    phone.silent(&v);
    brief.silent(&v);
    let gone = json!({"room":v.room, "who":relay});
    v.done(OWNER, "scope.remove_from_room", gone);
    for restarted in [false, true] {
        if restarted {
            v.restart();
        }
        assert_eq!(v.page(LEAD, json!({})), page);
        v.shows(LEAD, &words);
        phone.carried(&v, &first, "one", 4_000_000_000_000, "/stop");
        let margin = "Leave the margin intact.\n\nAll of it.";
        phone.carried(&v, &second, "two", 0, margin);
        brief.carried(&v, &last, "one", 1, "Before it closed.");
        assert_eq!(due(&v), "paused");
    }

    // One turn a page, headers alone: each word is told on the page its turn is on, and only there.
    let mut told = Vec::new();
    let mut after = Value::Null;
    loop {
        let one = v.page(LEAD, json!({"rows":1, "limit":0, "after":after}));
        told.extend(one.word_sources.iter().map(|s| (json!(s.turn), s.relayed)));
        let Some(next) = one.page.next_after else {
            break;
        };
        after = json!(next);
    }
    assert_eq!(told, words);
}
