//! A question with no shared words can only match a stored row through its vector.

use crate::embed::{entry, provider};
use core_gate::core_body::part_a::memory::{
    PUT_RECORD, PutRecordInput, SEARCH, SearchHit, SearchQuery, VECTOR_STATUS, VectorCounts,
};
use core_memory::index::PURPOSE_SPACE;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use host_node::forms::Forms;
use host_node::outside::home_embedder::ROLE;
use pack_model_routing::forms::{
    CallKind, Locality, LoginHandle, Named, Provider, RowsChanged, Season,
};
use pack_model_routing::{keys, verbs};
use pack_model_wire::Wire;
use pack_recall_ranking::forms::{AskArgs, Read, Reply};
use pack_recall_ranking::verbs::ASK;
use proofs_host::openings::{at, plain};
use proofs_host::program::wait_for;
use proofs_host::{Build, Vault, decode, done, models::id};
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

// The supervised process keeps requests beside its control files.
const STAND_IN: &str = r#"
import json, os, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

host, port, folder = sys.argv[1], int(sys.argv[2]), sys.argv[3]
MEANINGS = [
    ["schooner", "harbour", "vessel", "sailing"],
    ["loaf", "oven", "bread", "baking"],
    ["orchard", "pruned", "fruit", "trees"],
]

def file(name):
    return os.path.join(folder, name)

def words_of(name):
    try:
        with open(file(name)) as held:
            return held.read().split()
    except FileNotFoundError:
        return []

def vector(model, text):
    # The model "other" lays the same meanings on other axes: its vectors say nothing beside the first one's.
    axes = [0.0] * 4
    for n, meaning in enumerate(MEANINGS):
        axes[(n + (model == "other")) % 3] = float(sum(word in meaning for word in text.split()))
    axes[3] = 0.0 if any(axes) else 1.0
    return axes

class Embeds(BaseHTTPRequestHandler):
    def do_POST(self):
        sent = self.rfile.read(int(self.headers["Content-Length"]))
        with open(file("bodies"), "ab") as log:
            log.write(sent + b"\n")
        asked = json.loads(sent)
        texts = asked["input"]
        with open(file("asked"), "a") as log:
            log.write("".join(text + "\n" for text in texts))
        if any(len(text) > int(most) for most in words_of("most") for text in texts):
            self.send_error(400)
            return
        while os.path.exists(file("silent")) or any(
            word in text.split() for word in words_of("holds") for text in texts
        ):
            time.sleep(0.01)
        found = [{"index": n, "embedding": vector(asked["model"], t)} for n, t in enumerate(texts)]
        body = json.dumps({"data": found}).encode()
        self.send_response(200 if self.path == "/v1/embeddings" else 404)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass

server = ThreadingHTTPServer((host, port), Embeds)
with open(file("pid.tmp"), "w") as pid:
    pid.write(str(os.getpid()))
os.replace(file("pid.tmp"), file("pid"))
server.serve_forever()
"#;

const BOAT: &str = "the schooner left the harbour at dawn";
const BREAD: &str = "a loaf rests beside the warm oven";
const TREES: &str = "we pruned the old orchard in march";
const WHICH_VESSEL: &str = "which vessel goes sailing";

fn home() -> Place {
    Place::whole_world(id("home"))
}

/// The same two packs exercise a supervised loopback process and a remote service.
/// Only the loopback fixture supplies a program at host startup.
struct Lab<T = Local> {
    vault: Vault,
    server: T,
}

struct Local {
    folder: tempfile::TempDir,
    port: u16,
}

impl<T> Lab<T> {
    fn new(build: Build, server: T) -> Self {
        let routes = pack_model_routing::declaration();
        let ranking = pack_recall_ranking::declaration();
        let mut vault = Vault::open(
            build
                .with_pack(routes.clone(), pack_model_routing::body())
                .with_pack(ranking.clone(), pack_recall_ranking::body()),
        );
        vault.install(&routes);
        vault.install(&ranking);
        Self { vault, server }
    }

    fn catalogue(&mut self, provider: &Provider, names: &[&str]) {
        self.put(verbs::PROVIDER_PUT, provider);
        for &name in names {
            let (model, offer) = entry(provider, name);
            self.put(verbs::MODEL_PUT, &model);
            self.put(verbs::OFFER_PUT, &offer.offer());
        }
    }

    fn put(&mut self, verb: Name, row: &impl Serialize) {
        let _: RowsChanged = self.vault.owner(verb, row, home());
    }

    fn name(&mut self, offer: &str) {
        let offers = Value::List(vec![Value::Text(offer.into())]);
        self.vault.put_setting(
            keys::ROLES,
            Value::Map(BTreeMap::from([(ROLE.into(), offers)])),
        );
        self.vault.tick_after(10);
    }

    fn call(&mut self, verb: Name, frame: ActInput) -> Vec<u8> {
        done(self.vault.owner_frame(verb.clone(), frame, home()), &verb).0
    }

    fn row(&mut self, text: &str) -> RowKey {
        self.vault.keep_record(text, home())
    }

    fn search(&mut self, query: &SearchQuery) -> Vec<RowKey> {
        self.search_at(home(), query)
    }

    fn search_at(&mut self, place: Place, query: &SearchQuery) -> Vec<RowKey> {
        let hits: Vec<SearchHit> = self.vault.owner(SEARCH, query, place);
        hits.into_iter().map(|hit| hit.key).collect()
    }

    fn meant_by(&mut self, text: &str) -> Vec<RowKey> {
        wait_for("semantic match", || {
            Some(self.search(&words(text))).filter(|found| !found.is_empty())
        })
    }

    fn ask(&mut self, args: &AskArgs) -> Reply {
        decode(&self.call(ASK, at(home(), args)))
    }

    fn assert_meaning(&mut self, boat: &RowKey) {
        assert_eq!(self.meant_by(WHICH_VESSEL), std::slice::from_ref(boat));
        let reply = wait_for("recall reads by meaning", || {
            Some(self.ask(&question(WHICH_VESSEL))).filter(read_by_meaning)
        });
        assert_eq!(reply.rows.first().map(|row| &row.key), Some(boat));
    }

    fn counts(&mut self) -> Option<VectorCounts> {
        self.vault.owner(VECTOR_STATUS, &(), home())
    }

    fn filled(&mut self) -> VectorCounts {
        wait_for("every row has its vector", || {
            self.vault.tick_after(10);
            self.counts().filter(|counts| counts.owed == 0)
        })
    }
}

impl Lab {
    fn open() -> Lab {
        Lab::speaking("openai.embed")
    }

    fn speaking(codec: &str) -> Lab {
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("stand_in.py");
        std::fs::write(&script, STAND_IN).unwrap();
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let program = vec![
            "python3".into(),
            script.display().to_string(),
            "{host}".into(),
            "{port}".into(),
            folder.path().display().to_string(),
        ];
        let build = Build::default().opening_with(move |opening| {
            opening.embedders.insert("home".into(), program.clone());
        });
        let mut lab = Lab::new(build, Local { folder, port });
        let local = provider("home", &format!("127.0.0.1:{port}"), codec, None);
        lab.catalogue(&local, &["one", "other"]);
        lab
    }

    fn unname(&mut self) {
        self.vault.clear_setting(keys::ROLES);
        self.vault.tick_after(10);
    }

    fn prefix(&mut self, question: &str, document: &str) {
        let mut stated = json!({});
        for (field, prefix) in [("question_prefix", question), ("document_prefix", document)] {
            if !prefix.is_empty() {
                stated[field] = prefix.into();
            }
        }
        self.state(&stated);
    }

    fn state(&mut self, stated: &serde_json::Value) {
        let mut offer = json!({
            "name": "one", "model": "stand-in/one", "provider": "home",
            "wire_model": "one", "kinds": ["Embed"], "paid": "Free",
        });
        offer
            .as_object_mut()
            .unwrap()
            .extend(stated.as_object().unwrap().clone());
        let core = core_gate::tables::core_decl().unwrap();
        let routes = [pack_model_routing::declaration()];
        let door = Forms::of(&core, &routes, &[pack_model_routing::forms]);
        let args = door
            .args(&verbs::OFFER_PUT, &offer.to_string(), None)
            .unwrap()
            .unwrap();
        self.call(
            verbs::OFFER_PUT,
            ActInput {
                args,
                ..ActInput::default()
            },
        );
        self.vault.tick_after(10);
    }

    fn flag(&self, name: &str, words: &str) {
        std::fs::write(self.server.folder.path().join(name), words).unwrap();
    }

    fn lift(&self, name: &str) {
        std::fs::remove_file(self.server.folder.path().join(name)).unwrap();
    }

    fn asked(&self) -> Vec<String> {
        self.noted("asked")
    }

    fn noted(&self, name: &str) -> Vec<String> {
        match std::fs::read_to_string(self.server.folder.path().join(name)) {
            Ok(log) => log.lines().map(str::to_owned).collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => panic!("read {name}: {e}"),
        }
    }

    fn answers_at_the_address(&self) -> bool {
        TcpStream::connect(("127.0.0.1", self.server.port)).is_ok()
    }

    fn process(&self) -> String {
        std::fs::read_to_string(self.server.folder.path().join("pid")).unwrap()
    }
}

fn words(words: &str) -> SearchQuery {
    SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: Vec::new(),
        limit: 0,
        inside: Vec::new(),
    }
}

fn question(question: &str) -> AskArgs {
    AskArgs {
        question: question.into(),
        ..AskArgs::default()
    }
}

fn read_by_meaning(reply: &Reply) -> bool {
    reply.reads.iter().any(|made| made.read == Read::Vector)
}

#[test]
fn owner_binds_and_unbinds_supervised_loopback_home_embedder() {
    let mut lab = Lab::open();
    lab.row(BOAT);
    lab.vault.ticks(3);
    assert_eq!(
        lab.counts(),
        None,
        "no embedder is bound before the role names one"
    );
    assert!(!lab.answers_at_the_address(), "and no program runs");

    lab.name("one");
    let filled = lab.filled();
    assert_eq!((filled.owed, filled.standing), (0, 1));
    assert!(
        lab.answers_at_the_address(),
        "its server runs on this machine's loopback"
    );

    lab.unname();
    assert_eq!(lab.counts(), None, "a cleared role leaves none bound");
    wait_for("its process ends", || {
        (!lab.answers_at_the_address()).then_some(())
    });

    // The role may be named by the season in force as well, and ends with it.
    let roles = BTreeMap::from([(ROLE.to_string(), vec!["one".to_string()])]);
    let season = Season {
        name: "latest".into(),
        roles,
        replaced: None,
    };
    lab.put(verbs::SEASON_PUT, &season);
    assert_eq!(lab.filled(), filled, "the vectors of the model stand");
    lab.put(verbs::SEASON_REMOVE, &Named { name: season.name });
    lab.vault.tick_after(10);
    assert_eq!(lab.counts(), None);
    wait_for("its process ends", || {
        (!lab.answers_at_the_address()).then_some(())
    });
}

#[test]
fn pre_and_post_binding_rows_fill_on_ticks_and_writes_never_block_when_silent() {
    let mut lab = Lab::open();
    lab.row(BOAT);
    lab.name("one");
    assert_eq!(
        lab.filled().standing,
        1,
        "a row from before the binding has its vector"
    );

    // Silent: it takes what it is handed and answers nothing.
    lab.flag("silent", "");
    let since = Instant::now();
    let bread = lab.row(BREAD);
    lab.vault.tick_after(10);
    assert_eq!(
        lab.search(&words("oven")),
        [bread],
        "the write stands, and its words are found"
    );
    assert!(
        since.elapsed() < Duration::from_secs(5),
        "nothing waited: {:?}",
        since.elapsed()
    );
    wait_for("the silent server holds the text", || {
        lab.asked().contains(&BREAD.into()).then_some(())
    });
    lab.vault.tick_after(10);
    let counts = lab.counts().expect("one is bound");
    assert_eq!(
        (counts.owed, counts.standing),
        (1, 1),
        "the vector stays owed"
    );
    lab.lift("silent");
    assert_eq!(
        lab.filled().standing,
        2,
        "a row from after the binding has its vector"
    );

    // Gone: a write lands all the same, and the host starts the program again.
    let before = lab.process();
    let killed = std::process::Command::new("kill")
        .args(["-9", &before])
        .status();
    assert!(killed.expect("kill runs").success());
    wait_for("the killed server is gone or replaced", || {
        let now = lab.process();
        (!lab.answers_at_the_address() || (!now.is_empty() && now != before)).then_some(())
    });
    lab.row(TREES);
    assert_eq!(lab.filled().standing, 3);
    assert_ne!(lab.process(), before, "by another process");
}

#[test]
fn memory_search_and_recall_ask_find_zero_word_overlap_by_meaning_and_caller_vector_wins() {
    let mut lab = Lab::open();
    let (boat, bread) = (lab.row(BOAT), lab.row(BREAD));
    let handed = SearchQuery {
        vector: Some(vec![0.0, 1.0, 0.0, 0.0]),
        ..words(WHICH_VESSEL)
    };
    let now = lab.vault.now();
    let unbound = |lab: &mut Lab| {
        let searches = [words(WHICH_VESSEL), words("oven"), handed.clone()];
        let asks = [question(WHICH_VESSEL), question("oven")];
        let mut answers: Vec<Vec<u8>> = searches
            .iter()
            .map(|query| lab.call(SEARCH, plain(query)))
            .collect();
        answers.extend(asks.iter().map(|args| {
            // A row's age is part of its score: both times are asked at one moment.
            lab.vault.machine.at(now);
            lab.call(ASK, at(home(), args))
        }));
        answers
    };
    let before = unbound(&mut lab);
    assert!(
        lab.search(&words(WHICH_VESSEL)).is_empty(),
        "no row has a word of the question"
    );

    lab.name("one");
    let space = lab.filled().space;
    lab.assert_meaning(&boat);

    // The caller's own vector stands before the words' meaning: the embedder is not asked.
    let asked = lab.asked();
    assert_eq!(
        lab.call(SEARCH, plain(&handed)),
        before[2],
        "it is of the caller's own space"
    );
    let (vector, vector_space) = (handed.vector.clone(), Some(space));
    let reply = lab.ask(&AskArgs {
        vector,
        vector_space,
        ..question(WHICH_VESSEL)
    });
    assert_eq!(
        reply.rows.first().map(|row| &row.key),
        Some(&bread),
        "{reply:?}"
    );
    assert_eq!(lab.asked(), asked);

    lab.unname();
    assert_eq!(
        unbound(&mut lab),
        before,
        "with none bound, every answer is what it was"
    );
}

/// A search waits for the embedder no longer than half of the deadline its frame carries: one that leaves less than a
/// question takes asks it nothing.
#[test]
fn a_search_by_a_tight_deadline_does_not_wait_for_the_embedder() {
    let mut lab = Lab::open();
    let boat = lab.row(BOAT);
    lab.name("one");
    lab.filled();
    let tight = ActInput {
        deadline_ms: Some(8),
        ..plain(&words("harbour"))
    };
    lab.call(SEARCH, tight);
    assert!(!lab.asked().contains(&"harbour".into()));
    assert_eq!(lab.search(&words("harbour")), [boat]);
    assert!(lab.asked().contains(&"harbour".into()), "with no deadline");
}

#[test]
fn vector_status_read_reports_owed_and_standing_counts_and_receipt_names_vector_read() {
    let mut lab = Lab::open();
    for text in [BOAT, BREAD] {
        lab.row(text);
    }
    assert!(!read_by_meaning(&lab.ask(&question(WHICH_VESSEL))));
    lab.flag("holds", "harbour oven");
    lab.name("one");
    wait_for("the server holds the text of a row", || {
        lab.vault.tick_after(10);
        let asked = lab.asked();
        let rows = |text: &String| text == BOAT || text == BREAD;
        asked.iter().any(rows).then_some(())
    });
    let held = lab.counts().expect("one is bound");
    assert_eq!(
        (held.owed, held.standing),
        (2, 0),
        "it counts and waits for nothing"
    );
    lab.lift("holds");
    let filled = lab.filled();
    assert_eq!(
        filled,
        VectorCounts {
            space: held.space,
            owed: 0,
            standing: 2
        }
    );
    wait_for("the reply names the read by meaning", || {
        read_by_meaning(&lab.ask(&question(WHICH_VESSEL))).then_some(())
    });
}

#[test]
fn changing_embedder_space_reowes_vectors_never_compares_across_spaces_and_words_keep_answering() {
    let mut lab = Lab::open();
    let boat = lab.row(BOAT);
    lab.row(BREAD);
    lab.row(TREES);
    lab.name("one");
    let first = lab.filled();
    assert_eq!(first.standing, 3);

    // In the other model's space the question lies where the first model laid the bread.
    lab.flag("holds", "harbour oven orchard");
    lab.name("other");
    let owed = lab.counts().expect("the other is bound");
    assert_ne!(owed.space, first.space);
    assert_eq!(
        (owed.owed, owed.standing),
        (3, 0),
        "every vector is owed again"
    );
    wait_for("the other model answers a question", || {
        lab.vault.tick_after(10);
        let found = lab.search(&words(WHICH_VESSEL));
        assert!(
            found.is_empty(),
            "no vector of another space is compared: {found:?}"
        );
        lab.asked().contains(&WHICH_VESSEL.into()).then_some(())
    });
    assert_eq!(
        lab.search(&words("harbour")),
        [boat.clone()],
        "the words answer meanwhile"
    );
    assert_eq!(lab.ask(&question("harbour")).rows[0].key, boat);

    lab.lift("holds");
    let second = lab.filled();
    assert_eq!((second.space, second.standing), (owed.space, 3));
    assert_eq!(lab.meant_by(WHICH_VESSEL), [boat]);
}

#[test]
fn changing_either_prefix_of_the_bound_offer_leaves_its_space_and_fills_the_index_again() {
    let mut lab = Lab::open();
    let boat = lab.row(BOAT);
    lab.row(BREAD);
    lab.name("one");
    let unprefixed = lab.filled().space;
    let as_before = Id::of(PURPOSE_SPACE, &[b"stand-in/one", b"one"]);
    assert_eq!(unprefixed, as_before);
    let mut spaces = BTreeSet::from([unprefixed]);
    for (question, document) in [("", "passage: "), ("query: ", "passage: ")] {
        lab.flag("holds", "harbour oven");
        lab.prefix(question, document);
        let owed = lab.counts().expect("one is bound");
        assert!(spaces.insert(owed.space), "{question:?} {document:?}");
        assert_eq!((owed.owed, owed.standing), (2, 0), "all are owed again");
        lab.lift("holds");
        let filled = lab.filled();
        assert_eq!((filled.space, filled.standing), (owed.space, 2));
        assert_eq!(lab.meant_by(WHICH_VESSEL), [boat.clone()]);
    }
    lab.prefix("", "");
    assert_eq!(lab.counts().expect("one is bound").space, unprefixed);
}

fn told_by_a_field(question_prefix: &str, document_prefix: &str) -> serde_json::Value {
    json!({
        "question_prefix": question_prefix,
        "document_prefix": document_prefix,
        "question_fields": { "input_type": "\"query\"" },
        "document_fields": { "input_type": "\"passage\"", "truncate": "true" },
    })
}

fn body(role: &str, prefix: &str, text: &str, fields: bool) -> String {
    let mut body = json!({
        "encoding_format": "float",
        "input": [format!("{prefix}{text}")],
    });
    if fields {
        body["input_type"] = role.into();
    }
    body["model"] = "one".into();
    if fields && role == "passage" {
        body["truncate"] = true.into();
    }
    body.to_string()
}

#[test]
fn requests_preserve_the_role_prefix_and_fields_on_both_codecs() {
    for codec in ["openai.embed", "infinity.embed"] {
        for fields in [false, true] {
            let mut lab = Lab::speaking(codec);
            let boat = lab.row(BOAT);
            lab.name("one");
            let mut seen = 0;
            if fields {
                // Adding fields alone must invalidate the unprefixed index.
                lab.filled();
                seen = lab.noted("bodies").len();
            }
            for (query, passage) in [("", ""), ("query: ", "passage: ")] {
                if fields {
                    lab.state(&told_by_a_field(query, passage));
                } else {
                    lab.prefix(query, passage);
                }
                lab.filled();
                assert_eq!(lab.meant_by(WHICH_VESSEL), [boat.clone()]);
                let bodies = lab.noted("bodies");
                assert_eq!(
                    bodies[seen..].iter().cloned().collect::<BTreeSet<_>>(),
                    BTreeSet::from([
                        body("query", query, WHICH_VESSEL, fields),
                        body("passage", passage, BOAT, fields),
                        body("passage", passage, "ready", fields),
                    ]),
                    "{codec} fields={fields} prefix={query:?}",
                );
                seen = bodies.len();
            }
        }
    }
}

#[test]
fn shorter_requests_keep_the_whole_prefix_and_role_fields() {
    let (row, query) = ([BOAT; 20].join(" "), [WHICH_VESSEL; 30].join(" "));
    for fields in [false, true] {
        let mut lab = Lab::open();
        lab.flag("most", "150");
        if fields {
            lab.state(&told_by_a_field("query: ", "passage: "));
        } else {
            lab.prefix("query: ", "passage: ");
        }
        let boat = lab.row(&row);
        lab.name("one");
        lab.filled();
        assert_eq!(lab.meant_by(&query), [boat]);

        // Repeat requests are allowed when a query times out. First attempts must
        // halve only the text, once per retry, in the original order.
        let mut seen = BTreeSet::new();
        let sent = lab
            .noted("bodies")
            .into_iter()
            .filter(|body| seen.insert(body.clone()))
            .collect::<Vec<_>>();
        let mut expected = vec![body("passage", "passage: ", "ready", fields)];
        for (role, text) in [("passage", &row), ("query", &query)] {
            for cut in 0..4 {
                expected.push(body(
                    role,
                    &format!("{role}: "),
                    &text[..text.len() >> cut],
                    fields,
                ));
            }
        }
        assert_eq!(sent, expected);
    }
}

#[test]
fn an_offer_that_states_a_field_the_request_holds_itself_is_not_served() {
    let mut lab = Lab::open();
    lab.row(BOAT);
    lab.name("one");
    let filled = lab.filled();
    let sent = lab.noted("bodies");
    for stated in [
        json!({ "question_fields": { "input": "[\"another\"]" } }),
        json!({ "document_fields": { "input_type": "\"passage\"", "model": "\"other\"" } }),
        json!({ "question_fields": { "messages": "[]" } }),
    ] {
        lab.state(&stated);
        assert_eq!(lab.counts(), None, "{stated}");
        lab.vault.ticks(3);
    }
    assert_eq!(lab.noted("bodies"), sent);
    lab.state(&json!({}));
    assert_eq!(lab.filled(), filled);
}

mod remote {
    use super::*;
    use base64::Engine as _;
    use core_gate::model_routes::{self, Endpoint, KEY_MODEL_ROUTES};
    use core_memory::index::WORK_VECTOR;
    use host_node::outside::home_embedder::remote_target;
    use host_node::outside::{Address, Reached, Resolver};
    use proofs_host::{Answer, Authority, Route, Service};
    use std::net::Ipv4Addr;

    const REMOTE: &str = "embed.example.test";
    const SECRET: &str = "embed-secret-never-leak-9f8e7d6c";
    const OPENAI: &str = "openai.embed";

    fn embed_route(token: Option<&'static str>) -> Route {
        Route::new("POST", "/v1/embeddings", move |seen| {
            if let Some(token) = token {
                assert_eq!(
                    seen.header("authorization"),
                    Some(format!("Bearer {token}").as_str())
                );
            }
            let asked: serde_json::Value = serde_json::from_slice(&seen.body).unwrap();
            let data: Vec<_> = asked["input"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(index, input)| {
                    let text = input.as_str().unwrap();
                    let axis = if ["schooner", "harbour", "vessel", "sailing"]
                        .iter()
                        .any(|word| text.contains(word))
                    {
                        0
                    } else {
                        3
                    };
                    let mut vector = [0.0; 4];
                    vector[axis] = 1.0;
                    json!({"index": index, "embedding": vector})
                })
                .collect();
            Answer::new(200, json!({"data": data}).to_string())
        })
    }

    fn service(authority: &Authority, host: &str, route: Route) -> Service {
        Service::start_over_tls(vec![route], authority.certificate_for(host))
    }

    fn remote(token: Option<&'static str>) -> Lab<Service> {
        let ca = Authority::new();
        let service = service(&ca, REMOTE, embed_route(token));
        Lab::new(
            Build::default().reaching_over_tls(REMOTE, &service, &ca),
            service,
        )
    }

    fn other() -> Place {
        Place::whole_world(id("unlisted"))
    }

    impl Lab<Service> {
        fn offer(&mut self, provider: &Provider) -> Id {
            self.catalogue(provider, &[&provider.name]);
            remote_target(provider, &provider.codecs[&CallKind::Embed]).unwrap()
        }

        fn route(&mut self, target: Id, floor: Option<u8>) {
            let empty = Value::Map(BTreeMap::new());
            let (routes, _) =
                model_routes::preview(&empty, &WORK_VECTOR, target, &[(home(), floor)], &[])
                    .unwrap();
            self.vault.put_setting(KEY_MODEL_ROUTES, routes);
            self.vault.tick_after(10);
        }

        fn sent(&self) -> String {
            self.server
                .seen()
                .into_iter()
                .map(|s| String::from_utf8(s.body).unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        }

        fn check_rows(&mut self, standing: u64, owed: u64) {
            let counts = wait_for("permitted vectors", || {
                self.vault.tick_after(10);
                self.counts().filter(|c| c.standing == standing)
            });
            assert_eq!(counts.owed, owed);
            self.vault.ticks(5);
        }

        fn login(&mut self, host: &str, purpose: Name) -> LoginHandle {
            let account = id("remote-embed-account");
            let login = self
                .vault
                .keep_login(account, host, &[purpose], SECRET.as_bytes());
            LoginHandle { login, account }
        }
    }

    #[test]
    fn remote_https_embedder_with_kept_login_fills_permitted_rows_without_local_program() {
        let mut lab = remote(Some(SECRET));
        let handle = lab.login(REMOTE, Wire::Embed.serve());
        let target = lab.offer(&provider("remote", REMOTE, OPENAI, Some(handle)));
        assert_eq!(
            target,
            model_routes::target(
                &WORK_VECTOR,
                &Endpoint {
                    provider: "remote",
                    filler: "wire_embed",
                    codec: OPENAI,
                    scheme: "https",
                    host: REMOTE,
                    port: 443,
                    base_path: "/v1",
                    account: Some(&handle.account.to_hex()),
                    custody: Some(&handle.login.to_hex()),
                    server: None,
                }
            )
        );
        let boat = lab.row(BOAT);
        lab.route(target, None);
        lab.name("remote");
        let filled = lab.filled();
        assert_eq!(filled.standing, 1);
        assert!(lab.sent().contains(BOAT));
        lab.assert_meaning(&boat);

        let infinity = Provider {
            locality: Locality::ThirdParty,
            ..provider("remote-inf", REMOTE, "infinity.embed", Some(handle))
        };
        let target = lab.offer(&infinity);
        lab.route(target, None);
        lab.name("remote-inf");
        let changed = lab.filled();
        assert_ne!(changed.space, filled.space);
        assert_eq!(changed.standing, 1);
        assert!(lab.server.seen().iter().all(|req| {
            req.path == "/v1/embeddings"
                && req.header("authorization") == Some(format!("Bearer {SECRET}").as_str())
        }));
    }

    #[test]
    fn remote_embedder_withholds_rows_not_admitted_by_scope_model_routes_and_sealed_rows() {
        let mut lab = remote(None);
        let target = lab.offer(&provider("remote", REMOTE, OPENAI, None));
        lab.name("remote");

        let allowed = "permitted private schooner on calm harbour";
        let sensitive = "sensitive-band-must-wait-until-admitted";
        let sealed = "sealed-row-must-never-leave-this-machine";
        let unlisted = "unlisted-world-must-never-leave-this-machine";
        lab.row(allowed);
        let mut put = |text: &str, level| {
            let new = PutRecordInput {
                kind: KIND_RECORD,
                text: text.into(),
                fields: BTreeMap::new(),
                source: Source::UserStated,
                level,
                written_from: Vec::new(),
                origin: text.as_bytes().to_vec(),
                occurred: None,
            };
            decode(&lab.call(PUT_RECORD, at(home(), &new)))
        };
        let private = put(sensitive, level::SENSITIVE);
        let hidden = put(sealed, level::SEALED);
        let elsewhere = lab.vault.keep_record(unlisted, other());

        lab.vault.ticks(5);
        assert!(lab.server.seen().is_empty());
        lab.route(id("different-remote-target"), None);
        lab.vault.ticks(5);
        assert!(lab.server.seen().is_empty());

        lab.route(target, None);
        lab.check_rows(1, 3);
        let sent = lab.sent();
        assert!(sent.contains(allowed));
        for withheld in [sensitive, sealed, unlisted] {
            assert!(!sent.contains(withheld), "leaked {withheld}");
        }
        for (place, word, key) in [
            (home(), "sensitive", private),
            (home(), "sealed", hidden),
            (other(), "unlisted", elsewhere),
        ] {
            // A caller vector suppresses remote embedding of the query itself.
            let query = SearchQuery {
                vector: Some(vec![0., 0., 0., 1.]),
                ..words(word)
            };
            assert_eq!(lab.search_at(place, &query), [key]);
        }
        lab.route(target, Some(level::SEALED));
        lab.check_rows(2, 2);
        let sent = lab.sent();
        assert!(sent.contains(sensitive));
        assert!(!sent.contains(sealed) && !sent.contains(unlisted));
    }

    #[test]
    fn remote_embedder_blocks_plaintext_http_off_loopback_and_unlisted_question_place() {
        for resolved in [false, true] {
            let plain = Service::start(vec![embed_route(None)]);
            let mut build = Build::default();
            let host = if resolved {
                build.network.resolver =
                    Resolver::Fixed([(REMOTE.into(), vec![Ipv4Addr::LOCALHOST.into()])].into());
                format!("{REMOTE}:{}", plain.address().port())
            } else {
                build.network.leads_to.insert(
                    REMOTE.into(),
                    Reached {
                        address: Address::Fixed(plain.address()),
                        look_up: None,
                        over_tls: false,
                        leaves_in_the_clear_beyond_this_machine: true,
                    },
                );
                REMOTE.into()
            };
            let mut lab = Lab::new(build, plain);
            let target = lab.offer(&provider("plain", &host, OPENAI, None));
            lab.route(target, None);
            lab.row(BOAT);
            lab.name("plain");
            lab.vault.ticks(5);
            if !resolved {
                assert_eq!(lab.counts(), None);
            }
            assert!(
                lab.server.seen().is_empty(),
                "sent HTTP, resolved={resolved}"
            );
        }

        let mut lab = remote(None);
        let target = lab.offer(&provider("tls", REMOTE, OPENAI, None));
        let boat = lab.row(BOAT);
        let local = lab.vault.keep_record("lantern cedar alcove", other());
        lab.route(target, None);
        lab.name("tls");
        lab.check_rows(1, 1);
        assert_eq!(lab.meant_by(WHICH_VESSEL), [boat]);
        let before = lab.server.seen().len();
        assert!(
            lab.search_at(other(), &words("unlisted-question-zephyr-secret"))
                .is_empty()
        );
        let ask = at(other(), &question("unlisted-ask-quasar-secret"));
        let reply = done(lab.vault.owner_frame(ASK, ask, other()), &ASK).0;
        assert!(!read_by_meaning(&decode(&reply)));
        assert_eq!(lab.search_at(other(), &words("alcove")), [local]);
        assert_eq!(lab.server.seen().len(), before);
        let sent = lab.sent();
        assert!(!sent.contains("zephyr") && !sent.contains("quasar"));
    }

    #[test]
    fn remote_embedder_never_leaks_login_secret_in_logs_or_errors() {
        use core_gate::core_body::part_b::secret::{SecretArgs, TAKE_BACK};
        use core_secret::{SecretId, custody::CustodyReceipt};

        const ECHO: &str = "echo500.example.test";
        const UNTRUSTED: &str = "untrusted.example.test";
        let trusted = Authority::new();
        let ok = service(&trusted, REMOTE, embed_route(Some(SECRET)));
        let echo = service(
            &trusted,
            ECHO,
            Route::new("POST", "/v1/embeddings", |seen| {
                Answer::new(
                    500,
                    format!(
                        "echoed secret error: {}",
                        seen.header("authorization").unwrap()
                    ),
                )
            }),
        );
        let untrusted = service(&Authority::new(), UNTRUSTED, embed_route(Some(SECRET)));
        let mut build = Build::default()
            .reaching_over_tls(REMOTE, &ok, &trusted)
            .reaching_over_tls(ECHO, &echo, &trusted);
        build.network.leads_to.insert(
            UNTRUSTED.into(),
            Reached {
                address: Address::Fixed(untrusted.address()),
                look_up: None,
                over_tls: true,
                leaves_in_the_clear_beyond_this_machine: false,
            },
        );
        let mut lab = Lab::new(build, ok);
        let wrong = lab.login("other.example.test", Wire::Embed.serve());
        let unrelated = lab.login(REMOTE, Name::new("other.unrelated.verb"));
        let missing = LoginHandle {
            login: id("does-not-exist"),
            ..wrong
        };
        for (name, handle) in [
            ("wrong-host", wrong),
            ("wrong-purpose", unrelated),
            ("missing", missing),
        ] {
            let target = lab.offer(&provider(name, REMOTE, OPENAI, Some(handle)));
            lab.route(target, None);
            lab.name(name);
            assert_eq!(lab.counts(), None, "{name}");
            assert!(lab.server.seen().is_empty(), "{name}");
        }
        lab.row(BOAT);
        for (name, host, diagnostic) in [
            ("echo500", ECHO, "HTTP 500"),
            ("untrusted", UNTRUSTED, "outside.certificate_refused"),
        ] {
            let login = lab.login(host, Wire::Embed.serve());
            let target = lab.offer(&provider(name, host, OPENAI, Some(login)));
            lab.route(target, None);
            lab.name(name);
            wait_for(diagnostic, || {
                lab.vault.tick_after(10);
                lab.vault
                    .host()
                    .embedder_diagnostics()
                    .iter()
                    .any(|s| s.contains(diagnostic))
                    .then_some(())
            });
        }
        assert!(!echo.seen().is_empty());
        assert!(untrusted.seen().is_empty());
        let login = lab.login(REMOTE, Wire::Embed.serve());
        let target = lab.offer(&provider("live", REMOTE, OPENAI, Some(login)));
        lab.route(target, None);
        lab.name("live");
        assert_eq!(lab.filled().standing, 1);
        let before = lab.server.seen().len();
        assert!(before > 0);
        let revoke = SecretArgs {
            secret: SecretId(login.login),
        };
        let _: CustodyReceipt = lab
            .vault
            .owner(TAKE_BACK, &revoke, core_vault::log::log_place());
        assert_eq!(lab.counts(), None);
        lab.row(BREAD);
        lab.vault.ticks(5);
        assert_eq!(lab.server.seen().len(), before);

        let forms = [
            SECRET.to_string(),
            base64::engine::general_purpose::STANDARD.encode(SECRET),
            base64::engine::general_purpose::STANDARD_NO_PAD.encode(SECRET),
            core_base::hex::encode(SECRET.as_bytes()),
        ]
        .map(|s| s.to_ascii_lowercase());
        let clean = |where_: &str, bytes: &[u8]| {
            let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
            assert!(
                forms.iter().all(|needle| !text.contains(needle)),
                "secret in {where_}"
            );
        };
        for raw in untrusted.heard_without_a_session() {
            clean("TLS handshake", &raw);
        }
        let diagnostics = lab.vault.host().embedder_diagnostics();
        assert!(diagnostics.len() >= 4, "{diagnostics:?}");
        for line in diagnostics {
            clean("diagnostics", line.as_bytes());
        }
        for (key, row) in lab.vault.stored_rows() {
            clean("row key", &key.key);
            clean("row body", &row.body);
        }
    }
}
