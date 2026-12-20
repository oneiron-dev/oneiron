//! Both inward verbs through a real vault. The Agent owns its own key and
//! no role; the Owner never signs a delivery. Every call gets a fresh call id.
use core_pack_api::base::hex;
use pack_talk::forms::{RelayEvidence, RelayTurnRead, TurnRead};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const OWNER: &str = "owner";
const LEAD: &str = "lead-P";
const CARRIER: &str = "carrier-P";
const RELAY: &str = "courier";
const BYLINE: &str = "Words carried from the Owner (not signed by the Owner):\n";
const SAY: &str = "talk.relay.say";
const STOP: &str = "notes.relay_stop";

// As in clock_controls, use the existing offline seats fixture and confirmations.
const HOST: &str = r#"
umask 077
. tools/m3/carrier.sh
. tools/m2/seat.sh
m1_config
trap 'stop_b; stop_a' EXIT
new_key() {
    oa key new "$T/$1" --person "$agent" > "$T/key" || return 1
    local raw call
    raw=$(jget "$T/key" args_raw) || return 1
    call="enrol-$1-${agent:0:12}"
    oa call people.enrol_key --call "$call" --args-raw "$raw" > "$T/a.enrol" || return 1
    if [ "$(jget "$T/a.enrol" answer)" = held ]
    then
        owners_confirm "$call" "$raw"
    else
        [ "$(jget "$T/a.enrol" answer)" = done ]
    fi
}
setup() {
    need_a && need_pack notes && need_b || return 1
    PA=$M1_PROGRAM
    DOOR_A=$T/a.keys/door
    PB=$TB/o
    DOOR_B=$TB/b.keys/door
    FA=$T
    SEAT_A=$T/a.seat
    SEAT_B=$TB/b.seat
    attach Q && attach P && carrier_make P || return 1
    oa call people.invite "$(fill "$M2_INVITE" NAME courier)" > "$T/invite" || return 1
    unwrap < "$T/invite" > "$T/inv" || return 1
    agent=$(jget "$T/inv" person) || return 1
    inv=$(jget "$T/inv" invitation) || return 1
    oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
    oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$agent" MACHINE "$A_MACHINE")" || return 1
    new_key courier || return 1
    oa call scope.add_to_room --place "$COMPANY" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$agent")" || return 1
    mode=$(fill "$M3_CARRIER_MODE" ID "$agent" PERSON "$agent" OWNER "$OWNER")
    oa call checkin.write_mode_row "$mode" || return 1
    printf 'person=%s\nowner=%s\n' "$agent" "$OWNER" > "$T/courier.made"
}
setup </dev/null >/dev/null || exit 1
echo ready
while read -r step arg
do
    if [ "$step" = restart ]
    then
        stop_b && stop_a && start_a >/dev/null || exit 2
    else
        [ "$step" = revoke ] || exit 3
        data="{\"grant\":\"$arg\"}"
        owner_told "$T/remove" grant.take_back "back-$arg" "$data" >/dev/null || exit 4
    fi
    echo "$step"
done
"#;

struct Vault {
    root: PathBuf,
    program: PathBuf,
    host: Child,
}

impl Drop for Vault {
    fn drop(&mut self) {
        drop(self.host.stdin.take());
        self.host.wait().unwrap();
        fs::remove_dir_all(&self.root).unwrap();
    }
}

impl Vault {
    fn new() -> Self {
        let tmp = Command::new("mktemp").arg("-d").output().unwrap();
        assert!(tmp.status.success());
        let root = PathBuf::from(String::from_utf8(tmp.stdout).unwrap().trim());
        for seat in [OWNER, LEAD, CARRIER, RELAY] {
            fs::create_dir(root.join(format!("home-{seat}"))).unwrap();
        }
        let program = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let exe = std::env::current_exe().unwrap();
                exe.parent().unwrap().parent().unwrap().join("oneiron")
            });
        assert!(program.is_file());
        let host = Command::new("/bin/bash")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["-c", HOST])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("M1_PROGRAM", &program)
            .env("M1_CONFIG", "/dev/null")
            .env("HOME", root.join("home-owner"))
            .env("T", &root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut v = Self {
            root,
            program,
            host,
        };
        v.stage("ready");
        v
    }

    fn stage(&mut self, step: &str) {
        if step != "ready" {
            writeln!(self.host.stdin.as_mut().unwrap(), "{step}").unwrap();
        }
        let mut line = String::new();
        BufReader::new(self.host.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim(), step.split_whitespace().next().unwrap());
    }

    fn call(&self, who: &str, at: &Value, verb: &str, args: Value) -> Value {
        let mut cmd = Command::new(&self.program);
        let door = if who == OWNER {
            "a.keys/door"
        } else {
            cmd.arg("--as").arg(self.root.join(who));
            "a.seat"
        };
        let out = cmd
            .current_dir(&self.root)
            .env_clear()
            .env("HOME", self.root.join(format!("home-{who}")))
            .env("ONEIRON_DOOR", self.root.join(door))
            .args(["call", verb, "--place", &at.to_string(), &args.to_string()])
            .output()
            .unwrap();
        let reply: Value = serde_json::from_slice(&out.stdout).expect("door answer");
        assert_eq!(
            out.status.success(),
            reply["data"]["word"].is_null(),
            "{verb}: {reply}"
        );
        reply
    }

    fn done(&self, who: &str, at: &Value, verb: &str, args: Value) -> Value {
        let reply = self.call(who, at, verb, args);
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        reply["output"].clone()
    }

    fn refused(&self, at: &Value, verb: &str, args: Value) -> Value {
        let reply = self.call(RELAY, at, verb, args);
        assert!(reply["data"]["word"].is_string(), "{verb}: {reply}");
        reply["data"]["word"].clone()
    }

    fn field(&self, seat: &str, field: &str) -> String {
        let record = fs::read_to_string(self.root.join(format!("{seat}.made"))).unwrap();
        record
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{field}=")))
            .unwrap()
            .to_owned()
    }
}

struct Company {
    at: Value,
    room: String,
    lead: String,
}

impl Company {
    fn load(v: &Vault, seat: &str) -> Self {
        let at: Value = serde_json::from_str(&v.field(seat, "place")).unwrap();
        for axis in ["project", "facet", "relationship"] {
            assert_eq!(at[axis], "Whole");
        }
        Self {
            at,
            room: v.field(seat, "room"),
            lead: v.field(seat, "person"),
        }
    }

    fn wake(&self, v: &Vault, take: bool) -> Value {
        let verb = if take {
            "talk.wake.take"
        } else {
            "talk.wake.read"
        };
        v.done(
            CARRIER,
            &self.at,
            verb,
            json!({"room":self.room,"lead":self.lead}),
        )
    }

    fn page(&self, v: &Vault) -> Value {
        v.done(
            OWNER,
            &self.at,
            "talk.read.room",
            json!({"room":self.room,"rows":64,"after":null}),
        )
    }

    fn turn(&self, v: &Vault, turn: &Value) -> Value {
        let reply = v.call(
            OWNER,
            &self.at,
            "talk.read.turn",
            json!({"room":self.room,"turn":turn}),
        );
        assert_eq!(reply["answer"], "done", "{reply}");
        let raw = hex::decode_vec_any_case(reply["output_raw"].as_str().unwrap()).unwrap();
        let (prefix, tail) = postcard::take_from_bytes::<TurnRead>(&raw).unwrap();
        let read: RelayTurnRead = postcard::from_bytes(&raw).unwrap();
        assert_eq!(read.turn, prefix.turn);
        assert_eq!(json!(prefix.exchange), reply["output"]["exchange"]);
        if read.relay.is_some() {
            let (proof, rest) = postcard::take_from_bytes::<Option<RelayEvidence>>(tail).unwrap();
            assert!(rest.is_empty());
            assert_eq!(proof, read.relay);
            assert!(postcard::from_bytes::<RelayTurnRead>(&raw[..raw.len() - 1]).is_err());
        } else {
            assert!(tail.is_empty());
        }
        assert_eq!(postcard::to_allocvec(&read).unwrap(), raw);
        assert_eq!(json!(read), reply["output"]);
        assert_eq!(
            serde_json::from_value::<RelayTurnRead>(reply["output"].clone()).unwrap(),
            read
        );
        reply["output"].clone()
    }

    fn bind(&self, v: &Vault, route: &str, powers: &[&str], ends: u64) -> (String, Value) {
        let args = json!({"holder":{"kind":"Person","id":v.field(RELAY,"person")},
            "role":null,"powers":powers,"reach":{"At":self.at},"kind":{"Delegate":{"ends":ends}},
            "line_maxima":{},"widens":null});
        let gave = v.call(OWNER, &self.at, "grant.give", args);
        assert_eq!(gave["answer"], "done", "{gave}");
        let grant = gave["receipt"]["changed"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["table"] == "grant.grant")
            .expect("new grant");
        let grant = hex::encode(&serde_json::from_value::<Vec<u8>>(grant["key"].clone()).unwrap());
        let bound = v.done(
            OWNER,
            &self.at,
            "talk.relay.bind",
            json!({"grant":grant,"room":self.room,"lead":self.lead,"route":route}),
        );
        let input = json!({"room":self.room,"binding":bound["binding"],
            "source":{"route":route,"id":"first","at":123}});
        (grant, input)
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn plan(title: &str, tag: &str) -> Value {
    json!({
        "kind":"plan", "title":title, "tags":[tag], "about":[],
        "text":"the next wake's reason: verify the totals in the ledger",
        "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},
        "source":"Observed", "written_from":[], "origin":null
    })
}

fn post(room: &str, head: &Value) -> Value {
    json!({
        "placing":{"room":room,"thread":null,"head":head,"answers":null,
            "addressed":[],"once_for":null,"continues":null,"regenerates":null,
            "started_session":null},
        "parts":[{"text":"the same answer","quote":null}], "end":"Complete"
    })
}

fn words(input: &Value, id: &str, text: &str) -> Value {
    let mut args = input.clone();
    args["source"]["id"] = json!(id);
    args["text"] = json!(text);
    args
}

fn malformed(v: &Vault, at: &Value, verb: &str, args: &Value) {
    let mut bad = args.clone();
    bad.as_object_mut().unwrap().remove("source");
    assert_eq!(v.refused(at, verb, bad.clone()), "relay.bad_source");
    for source in [
        Value::Null,
        json!(false),
        json!(["letters", "event", 0]),
        json!({}),
        json!({"route":1,"id":"event","at":0}),
        json!({"route":" ","id":"event","at":0}),
        json!({"route":"letters","id":7,"at":0}),
        json!({"route":"letters","id":" ","at":0}),
    ] {
        bad["source"] = source;
        assert_eq!(v.refused(at, verb, bad.clone()), "relay.bad_source");
    }
    bad = args.clone();
    for invalid in [json!(-1), json!("123"), json!(1.25), Value::Null] {
        bad["source"]["at"] = invalid;
        assert_eq!(v.refused(at, verb, bad.clone()), "relay.bad_source");
    }
}

fn check_words(v: &Vault, p: &Company, q: &Company, grant: &str, only: &Value, stop: &Value) {
    let at = &p.at;
    assert_eq!(p.wake(v, false)["line"], "nothing due");
    let args = words(only, "first", "/stop");
    v.refused(at, STOP, only.clone());
    v.refused(at, SAY, words(stop, "first", "no"));
    v.refused(at, "talk.turn.post", post(&p.room, &Value::Null));
    v.refused(
        at,
        "talk.read.room",
        json!({"room":p.room,"after":null,"rows":10}),
    );
    v.refused(at, "notes.create", plan("resumed", "wake-pause"));
    v.refused(at, "talk.wake.take", json!({"room":p.room,"lead":p.lead}));
    assert_eq!(
        v.refused(at, SAY, words(only, " ", "bad")),
        "relay.bad_source"
    );
    let mut route = args.clone();
    route["source"]["route"] = json!("wrong");
    assert_eq!(v.refused(at, SAY, route), "relay.denied");
    malformed(v, at, SAY, &args);
    malformed(v, at, STOP, stop);
    let reply = v.call(RELAY, at, SAY, args.clone());
    assert_eq!(reply["answer"], "done", "{reply}");
    let said = &reply["output"];
    let receipt = &reply["receipt"];
    assert_eq!(receipt["actor"]["id"], v.field(RELAY, "person"));
    assert_eq!(receipt["for_whom"], receipt["actor"]);
    assert_eq!(receipt["under"], json!([grant]));
    let turn = p.turn(v, &said["turn"]);
    let row = &turn["turn"]["row"];
    assert_eq!(row["author"], v.field(RELAY, "person"));
    assert_eq!(row.get("mark"), Some(&Value::Null));
    assert_eq!(row["at"], receipt["at"]);
    assert_ne!(row["at"], args["source"]["at"]);
    assert!(row["asks_again"].is_null());
    assert_eq!(row["end"], "Complete");
    assert!(row["thread"].is_null() && row["answers"].is_null());
    assert_eq!(row["addressed_to"], json!([]));
    let text = turn["turn"]["messages"][0]["text"].as_str().unwrap();
    assert_eq!(text, format!("{BYLINE}/stop"));
    assert!(turn.get("relay").is_none());
    assert_eq!(
        turn["turn"]["relay"],
        json!({"kind":"Words", "source":args["source"],
        "owner":v.field(RELAY,"owner"), "actor":row["author"], "binding":args["binding"],
        "grant":grant,"call":receipt["call"]})
    );
    assert!(
        p.wake(v, false)["line"]
            .as_str()
            .unwrap()
            .starts_with("due now:")
    );
    assert_eq!(p.wake(v, true)["taken"], true);
    assert_eq!(p.wake(v, true)["taken"], false);
    let mut room = args.clone();
    room["room"] = json!(q.room);
    assert_eq!(v.refused(at, SAY, room), "relay.denied");
    v.refused(&q.at, SAY, args.clone());
    let mut changed = args.clone();
    changed["source"]["at"] = json!(124);
    assert_eq!(v.refused(at, SAY, changed), "relay.source_conflict");
    assert_eq!(
        v.refused(at, SAY, words(only, "first", "changed")),
        "relay.source_conflict"
    );
}

fn literal_answer(v: &Vault, p: &Company, only: &Value) {
    let mut request = plan("find a file", "request");
    request["tags"] = json!(["request", "request-fetch"]);
    let created = v.done(LEAD, &p.at, "notes.create", request);
    let request = created["note"].as_str().unwrap();
    let ordinary = v.done(OWNER, &p.at, "notes.brief.view", json!({"note":request}));
    assert!(ordinary["note"].get("relay").is_none());
    let text = format!("answer to request {request} (fetch): keep this\n  /stop  ");
    let said = v.done(RELAY, &p.at, SAY, words(only, "answer", &text));
    let turn = p.turn(v, &said["turn"]);
    assert_eq!(
        turn["turn"]["messages"][0]["text"],
        format!("{BYLINE}{text}")
    );
    let open = v.done(OWNER, &p.at, "talk.read.place_asks", json!({"room":p.room}));
    assert_eq!(open["items"].as_array().unwrap().len(), 1);
    assert_eq!(open["items"][0]["id"], request);
    let direct = v.done(OWNER, &p.at, "talk.turn.post", post(&p.room, &said["turn"]));
    let plain = p.turn(v, &direct["turn"]);
    assert!(plain.get("relay").is_none());
    assert!(plain["turn"].get("relay").is_none());
    assert!(p.turn(v, &created["note"])["turn"].is_null());
    assert_eq!(p.wake(v, true)["taken"], true);
}

fn stopped(v: &Vault, p: &Company, args: &Value, grant: &str) -> Value {
    let page = p.page(v);
    let reply = v.call(RELAY, &p.at, STOP, args.clone());
    assert_eq!(reply["answer"], "done", "{reply}");
    let output = &reply["output"];
    assert_eq!(reply["receipt"]["actor"]["id"], v.field(RELAY, "person"));
    assert_eq!(reply["receipt"]["for_whom"], reply["receipt"]["actor"]);
    assert_eq!(reply["receipt"]["under"], json!([grant]));
    assert_eq!(p.page(v), page);
    let brief = v.done(OWNER, &p.at, "notes.brief.view", output.clone());
    assert_eq!(brief["text"], "The Owner paused the lead by relay.");
    assert!(brief.get("relay").is_none() && brief.get("view").is_none());
    let note = &brief["note"];
    assert_eq!(note["title"], "paused");
    assert_eq!(note["kind"], "plan");
    assert_eq!(note["writer"], v.field(RELAY, "person"));
    assert_eq!(note["tags"], json!(["wake-pause"]));
    assert_eq!(note["written"], reply["receipt"]["at"]);
    assert_eq!(
        note["relay"],
        json!({"kind":"Stop","actor":note["writer"],
        "owner":v.field(RELAY,"owner"),"binding":args["binding"],"grant":grant,
        "call":reply["receipt"]["call"],"source":args["source"]})
    );
    assert_paused(v, p, &output["note"]);
    output.clone()
}

fn assert_paused(v: &Vault, p: &Company, revision: &Value) {
    assert!(!revision.as_str().unwrap().is_empty());
    for take in [false, true] {
        let state = p.wake(v, take);
        assert_eq!(state["line"], "paused");
        assert_eq!(state["taken"], false);
        assert_eq!(state["clock"]["stop_revision"], *revision, "{state}");
        assert!(state["clock"]["due_token"].is_null());
    }
}

fn resume(v: &Vault, p: &Company) {
    let out = v.done(OWNER, &p.at, "notes.create", plan("resumed", "wake-pause"));
    assert_eq!(p.wake(v, false)["clock"]["stop_revision"], out["note"]);
}

fn paused_batch(v: &mut Vault, p: &Company, q: &Company, only: &Value, grant: &str, stop: &Value) {
    let at = &p.at;
    let world = at["world"].as_str().unwrap();
    let rules = json!({"gap_s":{"Int":60},"per_hour":{"Int":9},"deadline_s":{"Int":900}});
    v.done(
        OWNER,
        at,
        "setting.set",
        json!({"key":"talk.wake.clock","place":"Vault",
        "value":{"Map":{(world):{"Map":rules}}}}),
    );
    resume(v, p);
    v.done(
        LEAD,
        at,
        "notes.create",
        plan("wake not before 4102444800", "wake"),
    );
    let future = p.wake(v, false);
    let stopped = stopped(v, p, stop, grant);
    assert_ne!(future["clock"]["stop_revision"], stopped["note"]);
    let other = v.done(
        OWNER,
        &q.at,
        "talk.wake.read",
        json!({"room":q.room,"lead":q.lead}),
    );
    assert_eq!(other["line"], "nothing due");
    let mut turns = Vec::new();
    for id in ["two", "three"] {
        let out = v.done(RELAY, at, SAY, words(only, id, "/stop"));
        turns.push(out["turn"].clone());
    }
    assert_ne!(turns[0], turns[1]);
    v.stage(&format!("revoke {grant}"));
    v.stage("restart");
    assert_paused(v, p, &stopped["note"]);
    assert_ne!(v.refused(at, STOP, stop.clone()), "relay.source_conflict");
    let page = p.page(v);
    let room = page["turns"].as_array().unwrap();
    for (i, turn) in room[room.len() - 2..].iter().enumerate() {
        assert_eq!(turn["turn"], turns[i]);
        assert_eq!(turn["messages"][0]["text"], format!("{BYLINE}/stop"));
    }
    v.done(LEAD, at, "notes.create", plan("resumed", "wake-pause"));
    let blocked = p.wake(v, true);
    assert_eq!(blocked["line"], "paused");
    assert_eq!(blocked["taken"], false);
    assert!(blocked["clock"].is_null());
    resume(v, p);
    let result = p.wake(v, true);
    assert_eq!(result["taken"], true);
    assert_eq!(
        result["takes"].as_u64().unwrap(),
        future["takes"].as_u64().unwrap() + 1
    );
    let quiet = p.wake(v, true);
    assert_eq!(quiet["taken"], false);
    assert_eq!(quiet["line"], future["line"]);
    assert!(
        quiet["line"]
            .as_str()
            .unwrap()
            .starts_with("not before 4102444800:")
    );
}

#[test]
fn relayed_words_wake_and_stop_one_place() {
    let mut v = Vault::new();
    let p = Company::load(&v, LEAD);
    let q = Company::load(&v, "lead-Q");
    let until = now() + 300_000;
    let (say_grant, only) = p.bind(&v, "letters", &[SAY], until);
    let (grant, stop) = p.bind(&v, "controls", &[STOP], until);
    check_words(&v, &p, &q, &say_grant, &only, &stop);
    let page = p.page(&v);
    v.stage("restart");
    let replay = v.done(RELAY, &p.at, SAY, words(&only, "first", "/stop"));
    assert_eq!(replay["turn"], page["head"]);
    assert_eq!(p.page(&v), page);
    assert_eq!(p.wake(&v, true)["taken"], false);
    literal_answer(&v, &p, &only);
    paused_batch(&mut v, &p, &q, &only, &grant, &stop);
    // Revoking the old Grant frees the route, not its committed event ids.
    v.done(
        OWNER,
        &q.at,
        "scope.add_to_room",
        json!({"room":q.room,"who":v.field(RELAY,"person"),"history":"Full","role":null}),
    );
    let (_, rebound) = q.bind(&v, "controls", &[STOP], until);
    assert_eq!(v.refused(&q.at, STOP, rebound), "relay.source_conflict");
    assert_eq!(
        v.done(
            OWNER,
            &q.at,
            "talk.wake.read",
            json!({"room":q.room,"lead":q.lead})
        )["line"],
        "nothing due"
    );
    let (both, shared) = p.bind(&v, "shared", &[SAY, STOP, "talk.relay.read"], until);
    let running = p.wake(&v, false)["clock"]["stop_revision"].clone();
    let out = stopped(&v, &p, &shared, &both);
    let mail = v.done(
        RELAY,
        &p.at,
        "talk.relay.read",
        json!({"binding":shared["binding"],
        "room":p.room,"after":null,"page":null,"rows":5}),
    );
    assert_eq!(
        mail,
        json!({"line":"paused","items":[],"next":null,"mark":null})
    );
    assert_eq!(
        v.refused(&p.at, SAY, words(&shared, "first", "/stop")),
        "relay.source_conflict"
    );
    // A genuine Owner pause is another decision, even when already stopped by relay.
    let direct = v.done(OWNER, &p.at, "notes.create", plan("paused", "wake-pause"));
    assert_ne!(direct["note"], running);
    assert_ne!(direct["note"], out["note"]);
    assert_paused(&v, &p, &direct["note"]);
    v.done(LEAD, &p.at, "notes.create", plan("paused", "wake-pause"));
    let uncertain = p.wake(&v, true);
    assert_eq!(uncertain["line"], "paused");
    assert_eq!(uncertain["taken"], false);
    assert!(uncertain["clock"].is_null());
    resume(&v, &p);
    assert_eq!(v.done(RELAY, &p.at, STOP, shared.clone()), out);
    assert_ne!(p.wake(&v, false)["line"], "paused");
    v.done(RELAY, &p.at, SAY, words(&shared, "another", "words"));
    let mut reused = shared.clone();
    reused["source"]["id"] = json!("another");
    assert_eq!(v.refused(&p.at, STOP, reused), "relay.source_conflict");
    let end = now() + 5000;
    let (short, expiring) = p.bind(&v, "temporary", &[STOP], end);
    let last = stopped(&v, &p, &expiring, &short);
    std::thread::sleep(Duration::from_millis(end.saturating_sub(now()) + 50));
    v.refused(&p.at, STOP, expiring);
    assert_paused(&v, &p, &last["note"]);
    let live = v.done(OWNER, &p.at, "notes.brief.view", last.clone());
    v.done(OWNER, &p.at, "notes.archive", last.clone());
    let denied = v.call(OWNER, &p.at, "notes.brief.view", last.clone());
    assert_eq!(denied["data"]["word"], "notes.archived");
    let archived = v.done(OWNER, &p.at, "notes.archived.view", last);
    assert_eq!(archived["note"]["relay"], live["note"]["relay"]);
    assert_eq!(p.wake(&v, false)["line"], "paused");
}
