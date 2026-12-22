//! The program `oneiron` (the host's door, run 2, piece 2c): the packs it links are handed to the Gate at every
//! open, and a linked pack's verbs come into force with the Owner's `oneiron install <pack>` at the door. Each test
//! runs the real program as a second process. The arguments travel in the form's plain bytes (`--args-raw`), the
//! notes pack's own Rust forms in postcard, until the door reads them as text.

use host_home as _;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::rows::memory::Source;
use pack_notes::forms::{CreateArgs, Created, FindArgs, NoteFound, Overrides};
use proofs_host::output_of;
use proofs_outside_service::{Answer, Route, Service};
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

/// Two folders in a temporary directory, and the door of the vault made there.
struct Folders {
    dir: tempfile::TempDir,
}

impl Folders {
    fn new() -> Folders {
        Folders { dir: tempfile::tempdir().expect("a temporary folder") }
    }
    fn data(&self) -> PathBuf {
        self.dir.path().join("vault")
    }
    fn keys(&self) -> PathBuf {
        self.dir.path().join("keys")
    }
    fn door(&self) -> PathBuf {
        self.keys().join("door")
    }
    fn make(&self) {
        let made = output_of(Command::new(PROGRAM).arg("make").arg(self.data()).arg(self.keys()).args(["--first-person", "Ann"]));
        assert!(made.status.success() && text(&made.stdout).starts_with("made vault "), "make: {} {}", text(&made.stdout), text(&made.stderr));
    }
    /// `oneiron run` on the made vault, once its door answers.
    fn run(&self) -> Child {
        self.run_with(&[])
    }
    /// The same, with more flags of `run`.
    fn run_with(&self, flags: &[&str]) -> Child {
        let mut child = Command::new(PROGRAM).arg("run").arg(self.data()).arg(self.keys()).args(flags).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("the host starts");
        let start = Instant::now();
        while UnixStream::connect(self.door()).is_err() {
            if let Some(ended) = child.try_wait().expect("the host's state") {
                let out = child.wait_with_output().expect("the host's output");
                panic!("the host ended before its door answered ({ended}): {} {}", text(&out.stdout), text(&out.stderr));
            }
            assert!(start.elapsed() < Duration::from_secs(30), "the door answers within 30 s");
            std::thread::sleep(Duration::from_millis(20));
        }
        child
    }
    /// The program as a client of this door.
    fn client(&self, args: &[&str]) -> Output {
        output_of(Command::new(PROGRAM).args(args).env("ONEIRON_DOOR", self.door()))
    }
    /// One call with the arguments in the form's plain bytes, at `place`.
    fn call<T: serde::Serialize>(&self, verb: &str, args: &T, place: &str) -> Output {
        let raw = hex::encode(&postcard::to_allocvec(args).expect("plain data"));
        self.client(&["call", verb, "--args-raw", &raw, "--place", place])
    }
    /// Stops the host through the door and waits for its end; what it printed.
    fn stop(&self, mut host: Child) -> String {
        let stopped = self.client(&["stop"]);
        assert!(stopped.status.success(), "stop is answered: {}", text(&stopped.stderr));
        let start = Instant::now();
        while host.try_wait().expect("the host's state").is_none() {
            assert!(start.elapsed() < Duration::from_secs(30), "the host ends within 30 s of the stop");
            std::thread::sleep(Duration::from_millis(20));
        }
        let out = host.wait_with_output().expect("the host's output");
        assert!(out.status.success() && text(&out.stdout).contains("closed at commit"), "the host ends well: {} {}", text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_str(text(&output.stdout).trim()).unwrap_or_else(|e| panic!("the answer is JSON ({e}): {} {}", text(&output.stdout), text(&output.stderr)))
}

/// A done call's output, read as its form.
fn done<O: serde::de::DeserializeOwned>(output: &Output, what: &str) -> O {
    assert!(output.status.success(), "{what} is done: {} {}", text(&output.stdout), text(&output.stderr));
    let answer = json(output);
    assert_eq!(answer["answer"], "done", "{what}: {answer}");
    let raw = hex::decode_vec_any_case(answer["output_raw"].as_str().expect("the output in hex")).expect("hex");
    postcard::from_bytes(&raw).unwrap_or_else(|e| panic!("{what}'s output reads as its form ({e}): {answer}"))
}

fn a_place() -> String {
    let id = output_of(&mut Command::new(PROGRAM).arg("id"));
    assert!(id.status.success(), "id: {}", text(&id.stderr));
    text(&id.stdout).trim().to_string()
}

fn find(words: &str) -> FindArgs {
    FindArgs { words: words.into(), kind: None, count: None }
}

fn install_notes(f: &Folders) {
    let installed = f.client(&["install", "notes"]);
    assert!(installed.status.success(), "install notes: {} {}", text(&installed.stdout), text(&installed.stderr));
    assert_eq!(json(&installed)["answer"], "done", "the Owner's install is done: {}", text(&installed.stdout));
}

/// The door's `linked` lists the packs the program links; a linked pack's verb is no verb of the vault until the
/// Owner installs it with `oneiron install`, and then it answers; a pack the program does not link is not installed.
#[test]
fn a_linked_pack_answers_no_such_verb_until_the_owner_installs_it_at_the_door() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let place = a_place();
    let linked = host_node::door::ask(&f.door(), "linked", &serde_json::json!({})).expect("the door answers");
    let names: Vec<&str> = linked["result"]["packs"].as_array().expect("the linked packs").iter().filter_map(|p| p["name"].as_str()).collect();
    for pack in ["talk", "notes", "recall", "consolidate", "dreamer", "model", "wire_chat", "extract"] {
        assert!(names.contains(&pack), "{pack} is linked: {names:?}");
    }

    let before = f.call("notes.find", &find("heirloom"), &place);
    assert_eq!(before.status.code(), Some(1), "refused before the install: {}", text(&before.stdout));
    assert_eq!(json(&before)["data"]["word"], "gate.no_such_verb", "{}", text(&before.stdout));

    let stranger = f.client(&["install", "no_such_pack"]);
    assert_eq!(stranger.status.code(), Some(1));
    assert!(text(&stranger.stderr).contains("host.not_linked"), "{}", text(&stranger.stderr));

    install_notes(&f);
    let found: Vec<NoteFound> = done(&f.call("notes.find", &find("heirloom"), &place), "notes.find after the install");
    assert!(found.is_empty(), "an empty vault finds nothing: {found:?}");
    f.stop(host);
}

/// A note written at the door is found by a word of it; after `stop` and a new `run` on the same folders it is
/// found again, and the install holds without a second one.
#[test]
fn a_note_is_found_again_after_a_stop_and_a_start() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let place = a_place();
    install_notes(&f);
    let note = CreateArgs {
        kind: "observation".into(),
        title: "Garden".into(),
        text: "the heirloom tomatoes ripen in august".into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides::default(),
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    };
    let created: Created = done(&f.call("notes.create", &note, &place), "notes.create");
    let found: Vec<NoteFound> = done(&f.call("notes.find", &find("heirloom"), &place), "notes.find");
    assert_eq!(found.iter().map(|n| n.note.note).collect::<Vec<_>>(), vec![created.note], "found by a word of its body");
    f.stop(host);

    let host = f.run();
    let again: Vec<NoteFound> = done(&f.call("notes.find", &find("heirloom"), &place), "notes.find after a stop and a start");
    assert_eq!(again.iter().map(|n| n.note.note).collect::<Vec<_>>(), vec![created.note], "the same note, found again");
    f.stop(host);
}

/// The hosts the request tables of the linked packs name, read from the door's `linked`: a marker is no host.
fn declared_hosts(f: &Folders) -> BTreeSet<String> {
    let linked = host_node::door::ask(&f.door(), "linked", &serde_json::json!({})).expect("the door answers");
    let packs = linked["result"]["packs"].as_array().expect("the linked packs").clone();
    let mut hosts = BTreeSet::new();
    for pack in &packs {
        let raw = hex::decode_vec_any_case(pack["declaration_raw"].as_str().expect("the declaration in hex")).expect("hex");
        let declaration = core_pack_api::Declaration::decode(&raw).unwrap_or_else(|refusal| panic!("a linked declaration reads: {refusal}"));
        hosts.extend(
            declaration.requests.shapes.iter().map(|shape| shape.host.clone())
                .filter(|host| !host.starts_with('@') && host != "linux-scope.host"),
        );
    }
    hosts
}

/// The network table the running program wrote holds every host the linked packs declare, each resolved at port 443
/// and reached over TLS, and the Owner's own server under the name and at the address `--reach` gave; nothing else.
#[test]
fn the_network_table_holds_the_hosts_the_linked_packs_declare() {
    let f = Folders::new();
    f.make();
    let host = f.run_with(&["--reach", "model.home=127.0.0.1:9"]);
    let declared = declared_hosts(&f);
    for host in ["api.openai.com", "openrouter.ai"] {
        assert!(declared.contains(host), "the chat wire declares {host}: {declared:?}");
    }
    let printed = f.stop(host);
    let reaches: Vec<&str> = printed.lines().filter(|line| line.starts_with("reaches ")).collect();
    for host in &declared {
        assert!(reaches.contains(&format!("reaches {host}, resolved at port 443, over TLS").as_str()), "{host} is in the table: {reaches:?}");
    }
    assert!(reaches.contains(&"reaches model.home at 127.0.0.1:9, in the clear"), "the Owner's own server is in the table: {reaches:?}");
    assert_eq!(reaches.len(), declared.len() + 1, "nothing else is reached, and a marker is no host: {reaches:?}");
    assert!(
        !reaches.iter().any(|line| line.contains("linux-scope.host")),
        "linux-scope.host is not in the table: {reaches:?}"
    );
}

/// Every file under `folder`, read whole.
fn files(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).expect("the folder reads").flatten() {
        let path = entry.path();
        if path.is_dir() {
            all.extend(files(&path));
        } else if let Ok(bytes) = std::fs::read(&path) {
            all.push((path, bytes));
        }
    }
    all
}

fn holds(bytes: &[u8], value: &[u8]) -> bool {
    bytes.windows(value.len()).any(|w| w == value)
}

/// A provider's key put at the door from the standard input (`secret.put --stdin value`) and used for one request to
/// the provider's host (`secret.use`) reaches the service `--reach` names for that host in its header, once; and
/// its bytes are in no answer, in no line the host printed and in no file of the data folder.
#[test]
fn a_provider_key_put_at_the_door_reaches_the_service_in_its_header_once_and_is_in_no_row() {
    const KEY: &str = "made-up-provider-key-5e19c0a7";
    const PROVIDER: &str = "api.openai.com";
    const PATH: &str = "/v1/chat/completions";
    let service = Service::start(vec![Route::new("POST", PATH, |_| Answer::new(200, "{}"))]);
    let f = Folders::new();
    f.make();
    let host = f.run_with(&["--reach", &format!("{PROVIDER}={}", service.address())]);

    let account = Id::of(Purpose::new("host.home.test"), &[b"the provider's account"]).to_hex();
    let binding = format!(r#"{{"account":"{account}","destination":{{"host":"{PROVIDER}","subdomains":false}},"purpose":"secret.use"}}"#);
    let put = format!(r#"{{"bindings":[{binding}],"placement":"BearerHeader","paid":false}}"#);
    let mut client = Command::new(PROGRAM)
        .args(["call", "secret.put", &put, "--stdin", "value"])
        .env("ONEIRON_DOOR", f.door())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the client starts");
    client.stdin.take().expect("its input").write_all(KEY.as_bytes()).expect("written");
    let kept = client.wait_with_output().expect("the client ends");
    assert!(kept.status.success(), "secret.put: {} {}", text(&kept.stdout), text(&kept.stderr));
    assert!(!holds(&kept.stdout, KEY.as_bytes()), "the put's answer does not give the key back");
    let secret = json(&kept)["output"]["secret"].clone();
    assert!(secret.is_string(), "the put answers the secret's id: {}", text(&kept.stdout));

    let using = format!(r#"{{"secret":{secret},"binding":{binding},"request":{{"host":"{PROVIDER}","method":"POST","path":"{PATH}"}}}}"#);
    let used = f.client(&["call", "secret.use", &using]);
    assert!(used.status.success(), "secret.use: {} {}", text(&used.stdout), text(&used.stderr));
    assert!(!holds(&used.stdout, KEY.as_bytes()), "the use's answer does not give the key");

    let start = Instant::now();
    while service.seen().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(30), "the request leaves within 30 s of the use");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(500));
    let printed = f.stop(host);
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "the request left once");
    assert_eq!((seen[0].method.as_str(), seen[0].path.as_str()), ("POST", PATH));
    assert_eq!(seen[0].header("authorization"), Some(format!("Bearer {KEY}").as_str()), "the key is in its header");
    assert_eq!(seen[0].header("host"), Some(PROVIDER), "the request names the provider's host");

    assert!(!holds(printed.as_bytes(), KEY.as_bytes()), "a line the host printed holds the key: {printed}");
    let stored = files(&f.data());
    assert!(!stored.is_empty(), "the vault is on disk");
    let holding: Vec<_> = stored.iter().filter(|(_, bytes)| holds(bytes, KEY.as_bytes())).map(|(path, _)| path.display().to_string()).collect();
    assert!(holding.is_empty(), "files of the data folder hold the key: {holding:?}");
}

/// A chat-completions server on the loopback that answers every request with one sentence about a pear tree.
fn a_model_server() -> Service {
    let body = r#"{"id":"chatcmpl-1","object":"chat.completion","model":"own-model","choices":[{"index":0,"message":{"role":"assistant","content":"The pear tree was pruned in february and set fruit in may."},"finish_reason":"stop"}]}"#;
    Service::start(vec![Route::new("POST", "/v1/chat/completions", move |_| Answer::new(200, body))])
}

/// A call at the door with its arguments as JSON text, under the call's name `call`.
fn told(f: &Folders, verb: &str, args: &str, place: &str, call: &str) -> Output {
    f.client(&["call", verb, args, "--place", place, "--call", call])
}

fn done_at_the_door(output: &Output, what: &str) -> Value {
    assert!(output.status.success(), "{what} is done: {} {}", text(&output.stdout), text(&output.stderr));
    let answer = json(output);
    assert_eq!(answer["answer"], "done", "{what}: {answer}");
    answer
}

/// Step 5 of M1 through the door of the real program, against the loopback service: the Owner's `dreamer.pass` is
/// answered held (its one request leaves at the host's next turn); the SAME call told again, with the same name,
/// arguments and place, answers its kept end, `PassDone`; the note it names reads as a `dreamer.note`; and the
/// service saw exactly one request.
#[test]
fn a_held_call_told_again_at_the_door_with_the_same_id_answers_its_kept_end() {
    let service = a_model_server();
    let server = service.address().to_string();
    let f = Folders::new();
    f.make();
    let host = f.run_with(&["--reach", &format!("{server}={server}")]);
    let place = a_place();
    for pack in ["notes", "model", "wire_chat", "dreamer"] {
        let installed = f.client(&["install", pack]);
        assert!(installed.status.success(), "install {pack}: {} {}", text(&installed.stdout), text(&installed.stderr));
    }
    let model = pack_dreamer::model::row(&pack_dreamer::model_switch::FIRST).expect("the switch's first position has its row").model.to_string();
    let set_server = format!(r#"{{"key":"wire_chat.own_server","place":"Vault","value":{{"Text":"{server}"}}}}"#);
    let provider = format!(r#"{{"name":"own-server","filler":"wire_chat","locality":"OwnServer","host":"{server}","base_path":"/v1","login":null,"codecs":{{"Generate":"openai.chat"}},"requests_a_minute":0,"cache":{{"warm_secs":0,"long_warm_secs":0,"blocks":0}},"prepaid":false,"sends_output_cap":false,"max_output_tokens":0}}"#);
    let model_row = format!(r#"{{"id":"own/{model}","kinds":["Generate"],"takes_images":false,"takes_audio":false,"context_tokens":32768,"max_output_tokens":4096,"prices":{{"input":0,"output":0,"cache_read":0,"cache_write":0,"image":0,"audio_in_second":0,"audio_out_second":0}},"descriptions":["a model of our own","","",""],"scores":[],"retires_at":null,"abilities":[]}}"#);
    let offer = format!(r#"{{"name":"offer-own-server","model":"own/{model}","provider":"own-server","wire_model":"{model}","kinds":["Generate"],"paid":"Free"}}"#);
    let roles = r#"{"key":"model.roles","place":"Vault","value":{"Map":{"dreamer.model.first":{"List":[{"Text":"offer-own-server"}]}}}}"#;
    let note = r#"{"kind":"observation","title":"Orchard","text":"the pear tree was pruned in february and set fruit in may","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"UserStated","written_from":[],"origin":null}"#;
    done_at_the_door(&f.client(&["call", "setting.set", &set_server]), "setting.set of wire_chat.own_server");
    done_at_the_door(&told(&f, "model.provider.put", &provider, &place, "provider"), "model.provider.put");
    done_at_the_door(&told(&f, "model.model.put", &model_row, &place, "model"), "model.model.put");
    done_at_the_door(&told(&f, "model.offer.put", &offer, &place, "offer"), "model.offer.put");
    done_at_the_door(&f.client(&["call", "setting.set", roles]), "setting.set of model.roles");
    done_at_the_door(&told(&f, "model.here.report", "null", &place, "here"), "model.here.report");
    let created = done_at_the_door(&told(&f, "notes.create", note, &place, "note"), "notes.create");
    let source = hex::decode_vec_any_case(created["output"]["note"].as_str().expect("the note's id")).expect("hex");
    let pass = format!(r#"{{"rows":[{{"table":"memory.entity","key":{}}}]}}"#, serde_json::to_string(&source).expect("bytes"));

    let first = told(&f, "dreamer.pass", &pass, &place, "the pass");
    assert!(first.status.success(), "dreamer.pass: {} {}", text(&first.stdout), text(&first.stderr));
    assert_eq!(json(&first)["answer"], "held", "the pass waits for the model's answer: {}", text(&first.stdout));

    let start = Instant::now();
    let ended = loop {
        let again = told(&f, "dreamer.pass", &pass, &place, "the pass");
        assert!(again.status.success(), "the same call told again is not refused: {} {}", text(&again.stdout), text(&again.stderr));
        let answer = json(&again);
        if answer["answer"] == "done" {
            break answer;
        }
        assert_eq!(answer["answer"], "held", "{answer}");
        assert!(start.elapsed() < Duration::from_secs(30), "the held pass ends within 30 s: {answer}");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(ended["output"]["sources"], 1, "the kept end is PassDone: {ended}");
    let dreamt = hex::decode_vec_any_case(ended["output"]["note"].as_str().expect("PassDone names its note")).expect("hex");
    let read = done_at_the_door(&told(&f, "memory.read_row", &format!(r#"{{"table":"memory.entity","key":{}}}"#, serde_json::to_string(&dreamt).expect("bytes")), &place, "read"), "memory.read_row of the Dreamer's note");
    assert!(read.to_string().contains("dreamer.note"), "the row PassDone names is a dreamer.note: {read}");
    f.stop(host);
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "the model server saw one request: {seen:?}");
    assert_eq!((seen[0].method.as_str(), seen[0].path.as_str()), ("POST", "/v1/chat/completions"));
}

/// Step 4 of M1 through the door of the real program: the Owner makes a room at the door (`scope.make_room` at the
/// place answers the room's id; its roster stands with him in it), posts a turn in it and a reply in that turn's
/// thread; `talk.read.room` gives the turn with its words, and `talk.read.thread` of the turn gives the reply.
#[test]
fn a_turn_posted_in_a_room_made_at_the_door_is_read_back_with_its_thread() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let place = a_place();
    let installed = f.client(&["install", "talk"]);
    assert!(installed.status.success(), "install talk: {} {}", text(&installed.stdout), text(&installed.stderr));

    let made = done_at_the_door(&told(&f, "scope.make_room", "null", &place, "the room"), "scope.make_room");
    let room = made["output"].as_str().expect("scope.make_room answers the room's id").to_string();
    let post = |thread: &str, words: &str| {
        format!(r#"{{"placing":{{"room":"{room}","thread":{thread},"head":{thread},"answers":null,"addressed":[],"once_for":null,"continues":null,"regenerates":null,"started_session":null}},"parts":[{{"text":"{words}","quote":null}}],"end":"Complete"}}"#)
    };
    let first = done_at_the_door(&told(&f, "talk.turn.post", &post("null", "shall we plant the beans this week"), &place, "the turn"), "talk.turn.post");
    let turn = first["output"]["turn"].as_str().expect("the post answers its turn").to_string();
    let reply = done_at_the_door(&told(&f, "talk.turn.post", &post(&format!(r#""{turn}""#), "yes, after the rain on thursday"), &place, "the reply"), "talk.turn.post of a reply in the thread");
    let reply = reply["output"]["turn"].as_str().expect("the reply answers its turn").to_string();

    let trunk = done_at_the_door(&told(&f, "talk.read.room", &format!(r#"{{"room":"{room}","after":null,"rows":null}}"#), &place, "the room read"), "talk.read.room")["output"].to_string();
    assert!(trunk.contains(&turn) && trunk.contains("shall we plant the beans this week"), "the room read back holds the turn and its words: {trunk}");
    let thread = format!(r#"{{"room":"{room}","thread":"{turn}","after":null,"rows":null}}"#);
    let read = done_at_the_door(&told(&f, "talk.read.thread", &thread, &place, "the thread read"), "talk.read.thread")["output"].to_string();
    for part in [turn.as_str(), reply.as_str(), "yes, after the rain on thursday"] {
        assert!(read.contains(part), "the turn's thread read back holds {part}: {read}");
    }
    f.stop(host);
}

mod in_one_host {
    use super::a_model_server;
    use core_gate::core_body::part_a::memory::{SearchHit, SearchQuery};
    use core_gate::core_body::part_a::setting::SET;
    use core_gate::types::{CallAnswer, CallId};
    use core_pack_api::ActInput;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::RowKey;
    use pack_model_routing::forms::{CacheWindows, CallKind, Locality, Model, OfferRow, PaidBy, Prices, Provider, RowsChanged};
    use pack_model_wire::Wire;
    use pack_notes::forms::{CreateArgs, Created, Overrides};
    use proofs_host::{Build, Vault, decode};
    use std::collections::BTreeMap;

    const SERVER: &str = "model.home.arpa";
    const OFFER: &str = "offer-own-server";

    fn home() -> Place {
        Place::whole_world(Id::of(Purpose::new("host.home.test"), &[b"the home world"]))
    }

    /// The Gate's T1 with the Dreamer's pass, in one host with the real packs of step 5 and the loopback service:
    /// the Owner's pass answers held and nothing has left; after the ticks the service has seen one request; the
    /// same call with the same id and bytes answers done with `PassDone`; and its caller's `memory.search` finds
    /// the note.
    #[test]
    fn the_note_of_a_held_pass_is_found_by_its_caller_after_the_ticks() {
        let service = a_model_server();
        let packs = || [pack_notes::declaration(), pack_model_routing::declaration(), pack_model_wire::declaration(Wire::Chat), pack_dreamer::declaration()];
        let build = Build::default()
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
            .with_pack(pack_model_wire::declaration(Wire::Chat), pack_model_wire::body(Wire::Chat))
            .with_pack(pack_dreamer::declaration(), pack_dreamer::body())
            .reaching(SERVER, &service);
        let mut vault = Vault::open(build);
        for declaration in packs() {
            vault.install(&declaration);
        }
        let set = vault.set(None, pack_model_wire::keys::CHAT_OWN_SERVER, Value::Text(SERVER.to_string()));
        vault.done_or_confirmed(set, &SET);
        let provider = Provider {
            name: "own-server".to_string(),
            filler: Name::new("wire_chat"),
            locality: Locality::OwnServer,
            host: Some(SERVER.to_string()),
            base_path: "/v1".to_string(),
            login: None,
            codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: false,
            max_output_tokens: 0,
        };
        let wire_model = pack_dreamer::model::row(&pack_dreamer::model_switch::FIRST).expect("the switch's first position has its row").model.to_string();
        let model = Model {
            id: format!("own/{wire_model}"),
            kinds: vec![CallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: 32_768,
            max_output_tokens: 4_096,
            prices: Prices::default(),
            descriptions: ["a model of our own".to_string(), String::new(), String::new(), String::new()],
            scores: Vec::new(),
            retires_at: None,
            abilities: Vec::new(),
        };
        let offer = OfferRow { name: OFFER.to_string(), model: model.id.clone(), provider: provider.name.clone(), wire_model, kinds: vec![CallKind::Generate], paid: PaidBy::Free, outside_agent: false };
        let _: RowsChanged = vault.owner(pack_model_routing::verbs::PROVIDER_PUT, &provider, home());
        let _: RowsChanged = vault.owner(pack_model_routing::verbs::MODEL_PUT, &model, home());
        let _: RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &offer, home());
        let roles = Value::Map(BTreeMap::from([(pack_dreamer::model_switch::FIRST.as_str().to_string(), Value::List(vec![Value::Text(OFFER.to_string())]))]));
        let set = vault.set(None, pack_model_routing::keys::ROLES, roles);
        vault.done_or_confirmed(set, &SET);
        let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), home());
        let note = CreateArgs {
            kind: "observation".into(),
            title: "Orchard".into(),
            text: "the pear tree was pruned in february and set fruit in may".into(),
            tags: Vec::new(),
            about: Vec::new(),
            overrides: Overrides::default(),
            source: Source::UserStated,
            written_from: Vec::new(),
            origin: None,
        };
        let created: Created = vault.owner(Name::new("notes.create"), &note, home());

        let call = CallId::of(&[b"the pass"]);
        let asked = pack_dreamer::forms::PassAsked { rows: vec![RowKey::by_id(TABLE_ENTITY, created.note)] };
        let input = ActInput { args: postcard::to_allocvec(&asked).expect("plain data"), ..ActInput::default() }.encode();
        vault.machine.later(10);
        let first = vault.host().call_with_this_machines_key(call, pack_dreamer::verbs::PASS, input.clone(), home()).expect("this machine keeps the Owner's key");
        assert!(matches!(first, CallAnswer::Held { .. }), "the pass waits on the model's answer: {first:?}");
        assert!(service.seen().is_empty(), "nothing leaves inside the call");

        let (receipts, refused) = vault.ticks_and_refusals(8);
        assert!(refused.is_empty(), "the ticks refuse nothing: {refused:?}");
        assert_eq!(service.seen().len(), 1, "one request left at the ticks: {receipts:?}");

        vault.machine.later(10);
        let again = vault.host().call_with_this_machines_key(call, pack_dreamer::verbs::PASS, input, home()).expect("this machine keeps the Owner's key");
        let CallAnswer::Done { output, .. } = again else { panic!("the same call with the same id and bytes answers its kept end: {again:?}; the ticks landed {receipts:?}") };
        let passed: pack_dreamer::forms::PassDone = decode(&output);
        assert_eq!(passed.sources, 1, "the note is written from the one row");
        assert_eq!(service.seen().len(), 1, "the repeat sends nothing");

        vault.ticks(3);
        let query = SearchQuery { words: Some("pear".into()), vector: None, tables: Vec::new(), limit: 0 };
        let hits: Vec<SearchHit> = vault.owner(Name::new("memory.search"), &query, home());
        let found: Vec<&SearchHit> = hits.iter().filter(|hit| hit.row.kind == pack_dreamer::kinds::NOTE).collect();
        assert_eq!(found.iter().map(|hit| hit.key.clone()).collect::<Vec<_>>(), vec![RowKey::by_id(TABLE_ENTITY, passed.note.0)], "the caller's search finds the Dreamer's note: {:?}", hits.iter().map(|hit| (&hit.key, &hit.row.kind)).collect::<Vec<_>>());
    }
}
