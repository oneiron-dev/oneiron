//! `web` at the door of the real program. The Owner installs it with `oneiron install web` and connects the keys of two
//! search providers. A member then searches at Tavily, which nobody had to choose, and at Exa once the Owner's Setting
//! names it, and reads a page of a web server. The providers and the web server are stand-ins on this machine's
//! loopback: `run --reach` leads the names the pack asks for to them.

use core_pack_api::Declaration;
use core_pack_api::base::hex;
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::forms::named_by;
use host_home as _;
use host_node::door;
use pack_web_access::{keys, provider_account_id};
use proofs_host::{Machine, output_of};
use proofs_outside_service::{Answer, Route, Service};
use serde_json::{Value, json};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(20);

const TAVILY_KEY: &str = "made-up-tavily-key-7c01d4e2";
const EXA_KEY: &str = "made-up-exa-key-93b8f0a6";
const QUERY: &str = "where do night herons roost";
const TAVILY: &str = r#"{"results": [{"title": "Night herons", "url": "https://herons.example.org/roost",
    "content": "in the willows by the lock"}], "usage": {"credits": 2}}"#;
const EXA: &str = r#"{"results": [{"title": "Heron roosts", "url": "https://birds.example.org/herons",
    "highlights": ["in the alders", "by the mill"]}], "costDollars": {"total": 0.007}}"#;

/// Long enough for the plain read to be taken (`web.fetch.min_text_bytes`).
const PAGE: &str = "<html><head><title>Herons</title></head><body><article><p>The grey heronry by the weir \
    is counted each spring by the people of the village, who walk up from the mill before the sun is over the \
    alders and write down every nest that holds a bird.</p><p>A second paragraph tells of the herons that fish \
    the shallows below the mill race in the early morning, standing still for a long time before they strike at \
    the water and carry what they catch back to the tall trees.</p></article></body></html>";

/// The program serving one vault, each name `--reach` was given led to its stand-in.
struct Home<'a> {
    vault: &'a Machine,
    host: Child,
    /// Where the accounts are connected and the member holds her role.
    place: String,
}

/// A person of the vault, and the folder that holds a key of her own.
struct Member {
    id: Value,
    folder: String,
}

fn make() -> Machine {
    let vault = Machine::new();
    let made = output_of(
        Command::new(PROGRAM)
            .arg("make")
            .arg(vault.data())
            .arg(vault.keys())
            .args(["--first-person", "Ann"]),
    );
    assert!(made.status.success(), "make: {made:?}");
    vault
}

/// What the program printed as a client of `side` of the door: the answer, or the refusal.
fn oneiron(side: &Path, args: &[&str]) -> Value {
    let out = output_of(Command::new(PROGRAM).args(args).env(door::DOOR_VAR, side));
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{args:?} ({e}): {out:?}"))
}

/// The word a call was refused with.
fn refused(reply: &Value) -> &str {
    let word = reply["data"]["word"].as_str();
    word.unwrap_or_else(|| panic!("a refusal: {reply}"))
}

impl<'a> Home<'a> {
    fn run(vault: &'a Machine, reach: &[(&str, &Service)]) -> Home<'a> {
        let mut run = Command::new(PROGRAM);
        run.arg("run").arg(vault.data()).arg(vault.keys());
        run.arg("--seats").arg(vault.folder().join("seats"));
        for (name, service) in reach {
            let led = format!("{name}={}", service.address());
            run.args(["--reach", &led]);
        }
        let host = run.stdout(Stdio::null()).spawn().expect("start oneiron");
        let place = door::new_world_place();
        let mut home = Home { vault, host, place };
        let sides = [home.door(), home.seats()];
        let start = Instant::now();
        while sides.iter().any(|side| UnixStream::connect(side).is_err()) {
            assert_eq!(home.host.try_wait().unwrap(), None, "host exited early");
            assert!(start.elapsed() < WAIT, "waiting for the door");
            std::thread::sleep(POLL);
        }
        home
    }

    /// The Owner's side of the door.
    fn door(&self) -> PathBuf {
        door::door_in(&self.vault.keys())
    }

    /// The side where a caller is proved by a key of its own.
    fn seats(&self) -> PathBuf {
        self.vault.folder().join("seats")
    }

    /// The Owner's act, confirmed by his own hand where the Gate asks for that: its output.
    fn owner(&self, verb: &str, args: &Value) -> Value {
        let (args, name) = (args.to_string(), format!("{verb} {:?}", Instant::now()));
        let call = ["call", verb, &args, "--place", &self.place, "--call", &name];
        let mut reply = oneiron(&self.door(), &call);
        if reply["answer"] == "held" {
            let asks = self.owner("checkin.open_asks", &Value::Null);
            for ask in asks.as_array().expect("the open asks") {
                let yes = json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                });
                self.owner("checkin.answer", &yes);
            }
            let start = Instant::now();
            while reply["answer"] == "held" {
                assert!(start.elapsed() < WAIT, "waiting for {verb}: {reply}");
                std::thread::sleep(POLL);
                reply = oneiron(&self.door(), &call);
            }
        }
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        reply["output"].take()
    }

    fn set(&self, key: &str, value: Setting) {
        let slot = json!({"key": key, "place": "Vault", "value": value});
        self.owner("setting.set", &slot);
    }

    /// The Owner keeps `key` in custody, typed on the standard input, for the searches of `web` at `host` alone, and
    /// connects it as the account at `provider`.
    fn connect(&self, provider: &str, host: &str, placement: Value, key: &str) {
        let binding = json!({
            "account": provider_account_id(provider),
            "destination": {"host": host, "subdomains": false},
            "purpose": "web.search",
        });
        let put = json!({"bindings": [binding], "placement": placement, "paid": true}).to_string();
        let (typed, mut hand) = std::io::pipe().expect("a pipe");
        hand.write_all(key.as_bytes()).expect("the key is typed");
        drop(hand);
        let kept = output_of(
            Command::new(PROGRAM)
                .args(["call", "secret.put", &put, "--stdin", "value"])
                .env(door::DOOR_VAR, self.door())
                .stdin(typed),
        );
        assert!(kept.status.success(), "secret.put: {kept:?}");
        let kept: Value = serde_json::from_slice(&kept.stdout).expect("JSON");
        let account = json!({"provider": provider, "login": kept["output"]["secret"]});
        let connected = self.owner("web.provider.connect", &account);
        assert_eq!(connected, account, "the account holds the key's handle");
    }

    /// A person the Owner lets in, whose own key he enrols. She holds no Grant yet.
    fn let_in(&self, label: &str) -> Member {
        let invite = json!({
            "kind": "Human",
            "label": label,
            "lasts": 86_400_000,
            "by_link": false,
            "asks_account": false,
        });
        let invited = self.owner("people.invite", &invite);
        let accept = json!({"invitation": invited["invitation"]});
        self.owner("people.accept", &accept);
        let id = invited["person"].clone();
        let folder = self.vault.folder().join(label);
        let folder = folder.to_str().expect("a path in text").to_string();
        let person = id.as_str().expect("an id in text");
        let made = oneiron(&self.door(), &["key", "new", &folder, "--person", person]);
        self.owner("people.enrol_key", &made["enrol_key"]);
        Member { id, folder }
    }

    /// The Owner gives `member` the role `member` at the place: the powers each installed pack asks for that role.
    fn grant_membership(&self, member: &Member) {
        let place: Value = serde_json::from_str(&self.place).expect("a place");
        let give = json!({
            "holder": {"kind": "Person", "id": member.id},
            "role": "member",
            "reach": {"At": place},
        });
        self.owner("grant.give_role", &give);
    }

    /// One call of `member`'s, proved by her own key: the answer, or the refusal.
    fn call(&self, member: &Member, verb: &str, args: &Value) -> Value {
        let args = args.to_string();
        let by = ["--as", &member.folder, "call", verb, &args];
        let call = [&by[..], &["--place", &self.place]].concat();
        oneiron(&self.seats(), &call)
    }

    /// The output of a call of `member`'s that is done, as her own act.
    fn done(&self, member: &Member, verb: &str, args: &Value) -> Value {
        let mut reply = self.call(member, verb, args);
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        assert_eq!(reply["receipt"]["actor"]["id"], member.id, "{reply}");
        reply["output"].take()
    }

    fn stop(mut self) {
        assert_eq!(oneiron(&self.door(), &["stop"])["stopping"], true);
        let start = Instant::now();
        while self.host.try_wait().unwrap().is_none() {
            assert!(start.elapsed() < WAIT, "waiting for host exit");
            std::thread::sleep(POLL);
        }
        assert!(self.host.wait().unwrap().success(), "the host ends well");
    }
}

impl Drop for Home<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.host.kill();
            let _ = self.host.wait();
        }
    }
}

/// The stand-in of a search provider: every `POST /search` is answered with `hits`.
fn provider(hits: &'static str) -> Service {
    let search = Route::new("POST", "/search", move |_| Answer::new(200, hits));
    Service::start(vec![search])
}

/// The one request `far` saw: a search for [`QUERY`] sent to the provider's own name `host`, its key in `header`.
fn assert_searched_once(far: &Service, host: &str, header: &str, key: &str) {
    let seen = far.seen();
    let [asked] = seen.as_slice() else {
        panic!("one request at {host}: {seen:?}")
    };
    let line = (asked.method.as_str(), asked.path.as_str());
    assert_eq!(line, ("POST", "/search"));
    assert_eq!(asked.header("host"), Some(host));
    assert_eq!(asked.header(header), Some(key));
    let body: Value = serde_json::from_slice(&asked.body).expect("a JSON body");
    assert_eq!(body["query"], QUERY);
}

/// The default floor of `web.fetch` without this machine's loopback, where the stand-ins listen.
fn floor_without_the_loopback() -> Setting {
    let mut declared = pack_web_access::declaration().keys.into_iter();
    let floor = declared.find(|key| key.name == keys::DESTINATIONS_FLOOR);
    let shipped = floor.expect("the floor is a Setting of the pack").default;
    let entries = shipped.as_list().expect("a list");
    let loopback = Setting::Text("127.0.0.0/8".into());
    assert!(entries.contains(&loopback), "{entries:?}");
    let kept = entries.iter().filter(|entry| **entry != loopback);
    Setting::List(kept.cloned().collect())
}

/// The program links `web` once; the declaration it links names Tavily as the default provider; and the door reads
/// every form that declaration names, so none of its verbs is left to a reading by shape.
#[test]
fn the_program_links_web_once_and_its_door_reads_every_form_of_it() {
    let vault = make();
    let home = Home::run(&vault, &[]);
    let linked = door::ask(&home.door(), "linked", &json!({})).expect("the door answers");
    let packs = linked["result"]["packs"].as_array().expect("pack list");
    let named: Vec<&Value> = packs.iter().filter(|pack| pack["name"] == "web").collect();
    let [web] = named.as_slice() else {
        panic!("web is linked {} times", named.len())
    };
    let raw = web["declaration_raw"].as_str().expect("hex text");
    let raw = hex::decode_vec_any_case(raw).expect("hex text");
    let web = Declaration::decode(&raw).expect("a declaration");
    let mut declared = web.keys.iter();
    let provider = declared.find(|key| key.name == keys::SEARCH_PROVIDER);
    let provider = provider.expect("the provider is a Setting of the pack");
    assert_eq!(provider.default, Setting::Text("tavily".into()));
    for form in named_by(&web) {
        let said = oneiron(&home.door(), &["form-schema", form.as_str()]);
        assert!(said["schema"].is_object(), "the door reads {form}: {said}");
    }
    home.stop();
}

/// THE ROW'S PROOF, each step a command of the program. The Owner installs `web` and connects a key at each provider. A
/// member with the pack's powers searches: with no Setting changed the hits are Tavily's, and once the Owner's Setting
/// names Exa the same call brings Exa's. She reads a page of a web server. Each stand-in saw its one request, under the
/// name the pack asked for; with no Grant, or while the floor holds the page's address, nothing left; and no row of the
/// vault holds a key.
#[test]
fn a_member_searches_at_tavily_then_at_exa_and_reads_a_page() {
    let (tavily, exa) = (provider(TAVILY), provider(EXA));
    let page = Route::new("GET", "/heron", |_| Answer::new(200, PAGE));
    let web = Service::start(vec![page]);
    let reach = [
        ("api.tavily.com", &tavily),
        ("api.exa.ai", &exa),
        ("pages.example.com", &web),
    ];
    let vault = make();
    let home = Home::run(&vault, &reach);
    let mia = home.let_in("Mia");
    let search = json!({"query": QUERY});

    let before = home.call(&mia, "web.search", &search);
    assert_eq!(refused(&before), "gate.no_such_verb");
    let installed = oneiron(&home.door(), &["install", "web"]);
    assert_eq!(installed["answer"], "done", "{installed}");
    let bearer = json!("BearerHeader");
    home.connect("tavily", "api.tavily.com", bearer, TAVILY_KEY);
    let own_header = json!({"Header": "x-api-key"});
    home.connect("exa", "api.exa.ai", own_header, EXA_KEY);

    let ungranted = home.call(&mia, "web.search", &search);
    assert_eq!(refused(&ungranted), "grant.missing_power");
    assert!(tavily.seen().is_empty() && exa.seen().is_empty());
    home.grant_membership(&mia);

    let found = home.done(&mia, "web.search", &search);
    let hit = json!({
        "title": "Night herons",
        "address": "https://herons.example.org/roost",
        "snippet": "in the willows by the lock",
    });
    let at_tavily = json!({"provider": "tavily", "hits": [hit], "cost_millionths": 16_000});
    assert_eq!(found, at_tavily);
    assert!(exa.seen().is_empty(), "no search left for Exa");

    home.set("web.search.provider", Setting::Text("exa".into()));
    let found = home.done(&mia, "web.search", &search);
    let hit = json!({
        "title": "Heron roosts",
        "address": "https://birds.example.org/herons",
        "snippet": "in the alders by the mill",
    });
    let at_exa = json!({"provider": "exa", "hits": [hit], "cost_millionths": 7_000});
    assert_eq!(found, at_exa);
    let bearer = format!("Bearer {TAVILY_KEY}");
    assert_searched_once(&tavily, "api.tavily.com", "authorization", &bearer);
    assert_searched_once(&exa, "api.exa.ai", "x-api-key", EXA_KEY);

    // The floor judges a server `--reach` names like any other: this one is read once the Owner takes the loopback off
    // it, as he may on a machine of his own.
    let fetch = json!({"address": "http://pages.example.com/heron"});
    let floored = home.call(&mia, "web.fetch", &fetch);
    assert_eq!(refused(&floored), "web.destination_refused");
    assert!(web.seen().is_empty(), "nobody connected to the web server");
    home.set("web.destinations.floor", floor_without_the_loopback());
    let read = home.done(&mia, "web.fetch", &fetch);
    assert_eq!(read["title"], "Herons");
    assert_eq!(read["address"], fetch["address"]);
    assert_eq!(read["renderer"], "plain");
    let text = read["text"].as_str().expect("the page's text");
    assert!(text.contains("The grey heronry by the weir"), "{text}");
    let seen = web.seen();
    let [asked] = seen.as_slice() else {
        panic!("one request at the web server: {seen:?}")
    };
    let line = (asked.method.as_str(), asked.path.as_str());
    assert_eq!(line, ("GET", "/heron"));
    assert_eq!(asked.header("host"), Some("pages.example.com"));

    home.stop();
    for key in [TAVILY_KEY, EXA_KEY] {
        assert!(!vault.a_stored_row_holds(key.as_bytes()), "a row has {key}");
    }
}
