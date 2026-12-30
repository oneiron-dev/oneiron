//! The vault's embedder at home, on a running host: the Owner names it as the role `retrieval_embedder` of the model
//! routes, and the host runs it, proves it, fills the index through it at its ticks and asks it what a question
//! means. The embedder here is a stand-in for a model's server: a real process on 127.0.0.1 that speaks
//! `openai.embed` and `infinity.embed`, which send texts alike, and knows three meanings by their words. A question
//! shares no word with the row it means.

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
    CacheWindows, CallKind, Locality, Model, Named, Offer, PaidBy, Prices, Provider, RowsChanged,
    Season,
};
use pack_model_routing::{keys, verbs};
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

/// The stand-in. It notes each text it is asked and the body of each request. While the file `silent` stands it answers
/// nothing, and while the file `holds` stands, no request with a text that has one of the words in it. While the file
/// `most` stands, a text longer than the number in it is too long for its model: the request is refused.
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

/// A vault on a host that was given the stand-in's program for the provider `home`, whose catalogue offers two models
/// of it, `one` and `other`. The role names neither yet.
struct Lab {
    vault: Vault,
    folder: tempfile::TempDir,
    port: u16,
}

impl Lab {
    fn open() -> Lab {
        Lab::speaking("openai.embed")
    }

    fn speaking(codec: &str) -> Lab {
        let folder = tempfile::tempdir().expect("a folder for the stand-in");
        let script = folder.path().join("stand_in.py");
        std::fs::write(&script, STAND_IN).expect("the stand-in is written");
        let free = TcpListener::bind("127.0.0.1:0").and_then(|socket| socket.local_addr());
        let port = free.expect("a free port").port();
        let (script, own) = (
            script.display().to_string(),
            folder.path().display().to_string(),
        );
        let program = ["python3", &script, "{host}", "{port}", &own]
            .map(String::from)
            .to_vec();
        let build = Build::default()
            .with_pack(
                pack_model_routing::declaration(),
                pack_model_routing::body(),
            )
            .with_pack(
                pack_recall_ranking::declaration(),
                pack_recall_ranking::body(),
            )
            .opening_with(move |opening| {
                opening.embedders.insert("home".into(), program.clone());
            });
        let mut vault = Vault::open(build);
        vault.install(&pack_model_routing::declaration());
        vault.install(&pack_recall_ranking::declaration());
        let mut lab = Lab {
            vault,
            folder,
            port,
        };
        lab.catalogue(codec);
        lab
    }

    fn catalogue(&mut self, codec: &str) {
        let provider = Provider {
            name: "home".into(),
            filler: Name::new("wire_embed"),
            locality: Locality::OwnServer,
            host: Some(format!("127.0.0.1:{}", self.port)),
            base_path: "/v1".into(),
            login: None,
            codecs: BTreeMap::from([(CallKind::Embed, codec.into())]),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: true,
            max_output_tokens: 0,
        };
        self.put(verbs::PROVIDER_PUT, &provider);
        for name in ["one", "other"] {
            let model = Model {
                id: format!("stand-in/{name}"),
                kinds: vec![CallKind::Embed],
                takes_images: false,
                takes_audio: false,
                context_tokens: 2_048,
                max_output_tokens: 0,
                prices: Prices::default(),
                descriptions: ["it knows three meanings", "", "", ""].map(String::from),
                scores: Vec::new(),
                retires_at: None,
                abilities: Vec::new(),
            };
            let offer = Offer {
                name: name.into(),
                model: model.id.clone(),
                provider: "home".into(),
                wire_model: name.into(),
                kinds: vec![CallKind::Embed],
                paid: PaidBy::Free,
            };
            self.put(verbs::MODEL_PUT, &model);
            self.put(verbs::OFFER_PUT, &offer);
        }
    }

    fn put(&mut self, verb: Name, row: &impl Serialize) {
        let _: RowsChanged = self.vault.owner(verb, row, home());
    }

    /// The Owner states the prefixes of the offer `one`, an empty one by leaving it out.
    fn prefix(&mut self, question: &str, document: &str) {
        let mut stated = json!({});
        for (field, prefix) in [("question_prefix", question), ("document_prefix", document)] {
            if !prefix.is_empty() {
                stated[field] = prefix.into();
            }
        }
        self.state(&stated);
    }

    /// The Owner puts the offer `one` as JSON at the door with what `stated` holds beside its six fields, and the host
    /// ticks once.
    fn state(&mut self, stated: &serde_json::Value) {
        let mut offer = json!({
            "name": "one",
            "model": "stand-in/one",
            "provider": "home",
            "wire_model": "one",
            "kinds": ["Embed"],
            "paid": "Free",
        });
        for (field, value) in stated.as_object().expect("the fields it states") {
            offer[field] = value.clone();
        }
        let core = core_gate::tables::core_decl().expect("the core's declaration");
        let routes = [pack_model_routing::declaration()];
        let door = Forms::of(&core, &routes, &[pack_model_routing::forms]);
        let args = door.args(&verbs::OFFER_PUT, &offer.to_string(), None);
        let frame = ActInput {
            args: args.expect("the door has its form").expect("it reads"),
            ..ActInput::default()
        };
        self.call(verbs::OFFER_PUT, frame);
        self.vault.tick_after(10);
    }

    /// The Owner names the vault's embedder, and the host ticks once.
    fn name(&mut self, offer: &str) {
        let offers = Value::List(vec![Value::Text(offer.into())]);
        let roles = Value::Map(BTreeMap::from([(ROLE.to_string(), offers)]));
        self.vault.put_setting(keys::ROLES, roles);
        self.vault.tick_after(10);
    }

    fn unname(&mut self) {
        self.vault.clear_setting(keys::ROLES);
        self.vault.tick_after(10);
    }

    /// What a call of the Owner's answers, as its bytes.
    fn call(&mut self, verb: Name, frame: ActInput) -> Vec<u8> {
        done(self.vault.owner_frame(verb.clone(), frame, home()), &verb).0
    }

    fn row(&mut self, text: &str) -> RowKey {
        let new = PutRecordInput {
            kind: KIND_RECORD,
            text: text.into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: self.vault.now().to_le_bytes().to_vec(),
            occurred: None,
        };
        decode(&self.call(PUT_RECORD, at(home(), &new)))
    }

    fn search(&mut self, query: &SearchQuery) -> Vec<RowKey> {
        let hits: Vec<SearchHit> = decode(&self.call(SEARCH, plain(query)));
        hits.into_iter().map(|hit| hit.key).collect()
    }

    /// What a question that shares no word with a row finds by its meaning. One whose vector takes too long finds
    /// nothing: on a busy machine it is asked again.
    fn meant_by(&mut self, question: &str) -> Vec<RowKey> {
        wait_for("its meaning finds the row", || {
            Some(self.search(&words(question))).filter(|found| !found.is_empty())
        })
    }

    fn ask(&mut self, args: &AskArgs) -> Reply {
        decode(&self.call(ASK, at(home(), args)))
    }

    fn counts(&mut self) -> Option<VectorCounts> {
        decode(&self.call(VECTOR_STATUS, plain(&())))
    }

    /// Ticks until no row is owed a vector: the counts then.
    fn filled(&mut self) -> VectorCounts {
        wait_for("every row has its vector", || {
            self.vault.tick_after(10);
            self.counts().filter(|counts| counts.owed == 0)
        })
    }

    fn flag(&self, name: &str, words: &str) {
        std::fs::write(self.folder.path().join(name), words).expect("the flag is written");
    }

    fn lift(&self, name: &str) {
        std::fs::remove_file(self.folder.path().join(name)).expect("the flag is lifted");
    }

    /// Every text the stand-in was asked, in order.
    fn asked(&self) -> Vec<String> {
        self.noted("asked")
    }

    fn noted(&self, name: &str) -> Vec<String> {
        let log = std::fs::read_to_string(self.folder.path().join(name)).unwrap_or_default();
        log.lines().map(str::to_string).collect()
    }

    fn answers_at_the_address(&self) -> bool {
        TcpStream::connect(("127.0.0.1", self.port)).is_ok()
    }

    fn process(&self) -> String {
        std::fs::read_to_string(self.folder.path().join("pid")).unwrap_or_default()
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
    // A question whose vector takes too long is answered by its words alone: on a busy machine it is asked again.
    let found = wait_for("its meaning finds the row", || {
        Some(lab.search(&words(WHICH_VESSEL))).filter(|found| !found.is_empty())
    });
    assert_eq!(found, [boat.clone()]);
    let reply = wait_for("the ask reads by meaning", || {
        Some(lab.ask(&question(WHICH_VESSEL))).filter(read_by_meaning)
    });
    assert_eq!(
        reply.rows.first().map(|row| &row.key),
        Some(&boat),
        "{reply:?}"
    );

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
    let found = wait_for("the new space finds it by meaning", || {
        Some(lab.search(&words(WHICH_VESSEL))).filter(|found| !found.is_empty())
    });
    assert_eq!(found, [boat]);
}

/// Every request says whether it asks a question or a document. Neither codec has a word for that, so each text goes
/// behind the prefix the Owner stated for it; with none stated, the bytes are the ones that were sent before an offer
/// could state one.
#[test]
fn a_question_and_a_row_go_behind_their_own_prefix_on_both_codecs_and_with_none_as_before() {
    for codec in ["openai.embed", "infinity.embed"] {
        let mut lab = Lab::speaking(codec);
        let boat = lab.row(BOAT);
        lab.name("one");
        let mut seen = 0;
        for (question, document) in [("", ""), ("query: ", "passage: ")] {
            lab.prefix(question, document);
            lab.filled();
            assert_eq!(lab.meant_by(WHICH_VESSEL), [boat.clone()]);
            let bodies = lab.noted("bodies");
            let sent = BTreeSet::from_iter(bodies[seen..].iter().cloned());
            seen = bodies.len();
            let body = |prefix: &str, text: &str| {
                format!(r#"{{"encoding_format":"float","input":["{prefix}{text}"],"model":"one"}}"#)
            };
            let expected = [
                body(question, WHICH_VESSEL),
                body(document, BOAT),
                body(document, "ready"),
            ];
            assert_eq!(sent, BTreeSet::from(expected), "{codec}");
        }
    }
}

/// The prefixes are part of the space. When either changes, no vector from before is compared with a question asked
/// after, and every row is embedded again; with neither, the space is the one the model had before an offer could
/// state one.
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

/// A text the model refuses is asked again by its first half, and again the half of that. What is cut is the text:
/// the prefix of its role stands whole before each.
#[test]
fn a_question_and_a_row_too_long_for_the_model_are_cut_shorter_behind_their_whole_prefix() {
    fn halves(text: &str) -> impl Iterator<Item = &str> {
        (0..4).map(move |times| &text[..text.len() >> times])
    }
    let mut lab = Lab::open();
    let (long_row, long_question) = ([BOAT; 20].join(" "), [WHICH_VESSEL; 30].join(" "));
    lab.flag("most", "150");
    lab.prefix("query: ", "passage: ");
    let boat = lab.row(&long_row);
    lab.name("one");
    lab.filled();
    assert_eq!(lab.meant_by(&long_question), [boat]);

    let asked = lab.asked();
    // Each text that was asked behind `prefix`, once, in the order they were first asked.
    let behind = |prefix: &str| {
        let mut texts: Vec<&str> = Vec::new();
        for text in asked.iter().filter_map(|text| text.strip_prefix(prefix)) {
            if !texts.contains(&text) {
                texts.push(text);
            }
        }
        texts
    };
    let questions: Vec<&str> = halves(&long_question).collect();
    assert_eq!(behind("query: "), questions);
    let documents: Vec<&str> = std::iter::once("ready").chain(halves(&long_row)).collect();
    assert_eq!(behind("passage: "), documents);
    let prefixed = |text: &String| text.starts_with("query: ") || text.starts_with("passage: ");
    assert!(asked.iter().all(prefixed), "{asked:?}");
}

/// What the Owner states for a model whose server reads the role from a field of the body.
fn told_by_a_field(question_prefix: &str, document_prefix: &str) -> serde_json::Value {
    json!({
        "question_prefix": question_prefix,
        "document_prefix": document_prefix,
        "question_fields": { "input_type": "\"query\"" },
        "document_fields": { "input_type": "\"passage\"", "truncate": "true" },
    })
}

/// The body of every request holds the fields the Owner stated for what its texts are, and none of the other role's, on
/// both codecs, alone and beside that role's prefix. An offer that comes to state them has its index filled again.
#[test]
fn a_question_and_a_row_carry_the_body_fields_of_their_role_on_both_codecs() {
    for codec in ["openai.embed", "infinity.embed"] {
        let mut lab = Lab::speaking(codec);
        let boat = lab.row(BOAT);
        lab.name("one");
        lab.filled();
        let mut seen = lab.noted("bodies").len();
        for (question, document) in [("", ""), ("query: ", "passage: ")] {
            lab.state(&told_by_a_field(question, document));
            lab.filled();
            assert_eq!(lab.meant_by(WHICH_VESSEL), [boat.clone()]);
            let bodies = lab.noted("bodies");
            let sent = BTreeSet::from_iter(bodies[seen..].iter().cloned());
            seen = bodies.len();
            let row = |text: &str| {
                json!({
                    "encoding_format": "float",
                    "input": [format!("{document}{text}")],
                    "input_type": "passage",
                    "model": "one",
                    "truncate": true,
                })
            };
            let asked = json!({
                "encoding_format": "float",
                "input": [format!("{question}{WHICH_VESSEL}")],
                "input_type": "query",
                "model": "one",
            });
            let expected = [asked, row(BOAT), row("ready")].map(|body| body.to_string());
            assert_eq!(sent, BTreeSet::from(expected), "{codec}");
        }
    }
}

/// Each shorter try of a text the model refuses is a request like the first: it holds the body fields of its role
/// beside the whole prefix.
#[test]
fn every_shorter_try_of_a_question_and_a_row_carries_the_body_fields_and_the_prefix_of_its_role() {
    let mut lab = Lab::open();
    lab.flag("most", "150");
    lab.state(&told_by_a_field("query: ", "passage: "));
    let boat = lab.row(&[BOAT; 20].join(" "));
    lab.name("one");
    lab.filled();
    assert_eq!(lab.meant_by(&[WHICH_VESSEL; 30].join(" ")), [boat]);

    let mut tries: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for body in lab.noted("bodies") {
        let sent: serde_json::Value = serde_json::from_str(&body).expect("JSON");
        let said = |at: &serde_json::Value| at.as_str().expect("a text").to_string();
        let (role, text) = (said(&sent["input_type"]), said(&sent["input"][0]));
        assert!(text.starts_with(&format!("{role}: ")), "{body}");
        assert_eq!(sent.get("truncate").is_some(), role == "passage", "{body}");
        tries.entry(role).or_default().insert(text);
    }
    // Each text whole, then three times the half of what was asked. The word that proves the server is a document too.
    assert_eq!((tries["query"].len(), tries["passage"].len()), (4, 5));
}

/// A field the request holds itself is refused by its name, whichever role it is stated for, and also where a request
/// for texts alone would let it by: the offer is not served and nothing is sent, until the Owner takes the field away.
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

// ---------------------------------------------------------------------------------------------
// Remote named HTTPS embedders + `scope.model_routes` enforcement (no local program required)
// ---------------------------------------------------------------------------------------------

mod remote_https {
    use super::*;
    use base64::Engine as _;
    pub(super) use core_gate::core_body::part_b::secret::{
        PutArgs, PutDone, SecretArgs, TAKE_BACK,
    };
    use core_gate::model_routes::KEY_MODEL_ROUTES;
    pub(super) use core_gate::model_routes::{self, Endpoint};
    pub(super) use core_memory::index::WORK_VECTOR;
    pub(super) use core_secret::SecretId;
    pub(super) use core_secret::broker::{Binding, Destination, Placement};
    pub(super) use core_vault::log::log_place;
    pub(super) use host_node::outside::home_embedder::remote_target;
    pub(super) use host_node::outside::{Address, Reached, Resolver};
    pub(super) use pack_model_routing::forms::LoginHandle;
    pub(super) use pack_model_wire::Wire;
    pub(super) use proofs_host::{Answer, Authority, Route, Seen, Service};
    pub(super) use std::net::{IpAddr, Ipv4Addr};
    use std::sync::atomic::{AtomicU64, Ordering};

    pub(super) const REMOTE_HOST: &str = "embed.example.test";
    pub(super) const REMOTE_TOKEN: &str = "remote-embed-bearer-token-0001";

    static NEXT_ORIGIN: AtomicU64 = AtomicU64::new(1);

    fn semantic_vector(text: &str) -> Vec<f32> {
        const MEANINGS: [&[&str]; 3] = [
            &["schooner", "harbour", "vessel", "sailing"],
            &["loaf", "oven", "bread", "baking"],
            &["orchard", "pruned", "fruit", "trees"],
        ];
        let mut axes = vec![0.0_f32; 4];
        for (n, meaning) in MEANINGS.iter().enumerate() {
            axes[n] = text
                .split_whitespace()
                .filter(|word| meaning.contains(word))
                .count() as f32;
        }
        if axes.iter().all(|v| *v == 0.0) {
            axes[3] = 1.0;
        }
        axes
    }

    pub(super) fn embed_route(expected_bearer: Option<&'static str>) -> Route {
        Route::new("POST", "/v1/embeddings", move |seen: &Seen| {
            if let Some(token) = expected_bearer {
                let want = format!("Bearer {token}");
                if seen.header("authorization") != Some(want.as_str()) {
                    return Answer::new(401, b"unauthorized");
                }
            }
            let Ok(asked) = serde_json::from_slice::<serde_json::Value>(&seen.body) else {
                return Answer::new(400, b"bad json");
            };
            let Some(texts) = asked.get("input").and_then(|v| v.as_array()) else {
                return Answer::new(400, b"missing input");
            };
            let data: Vec<serde_json::Value> = texts
                .iter()
                .enumerate()
                .map(|(n, item)| {
                    let text = item.as_str().unwrap_or_default();
                    json!({ "index": n, "embedding": semantic_vector(text) })
                })
                .collect();
            let body = serde_json::to_vec(&json!({ "data": data })).expect("encode response");
            Answer::new(200, body)
        })
    }

    pub(super) fn remote_build() -> Build {
        // Zero local `--embedder` programs supplied!
        Build::default()
            .with_pack(
                pack_model_routing::declaration(),
                pack_model_routing::body(),
            )
            .with_pack(
                pack_recall_ranking::declaration(),
                pack_recall_ranking::body(),
            )
    }

    pub(super) fn open_vault(build: Build) -> Vault {
        let mut vault = Vault::open(build);
        vault.install(&pack_model_routing::declaration());
        vault.install(&pack_recall_ranking::declaration());
        vault
    }

    pub(super) fn put_remote_offer(
        vault: &mut Vault,
        place: Place,
        provider_name: &str,
        offer_name: &str,
        locality: Locality,
        host: &str,
        codec: &str,
        login: Option<LoginHandle>,
    ) -> Provider {
        let provider = Provider {
            name: provider_name.into(),
            filler: Wire::Embed.pack(),
            locality,
            host: Some(host.into()),
            base_path: "/v1".into(),
            login,
            codecs: BTreeMap::from([(CallKind::Embed, codec.into())]),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: true,
            max_output_tokens: 0,
        };
        let _: RowsChanged = vault.owner(verbs::PROVIDER_PUT, &provider, place);
        let model = Model {
            id: format!("remote/{offer_name}"),
            kinds: vec![CallKind::Embed],
            takes_images: false,
            takes_audio: false,
            context_tokens: 2_048,
            max_output_tokens: 0,
            prices: Prices::default(),
            descriptions: ["remote embedding model", "", "", ""].map(String::from),
            scores: Vec::new(),
            retires_at: None,
            abilities: Vec::new(),
        };
        let offer = Offer {
            name: offer_name.into(),
            model: model.id.clone(),
            provider: provider_name.into(),
            wire_model: offer_name.into(),
            kinds: vec![CallKind::Embed],
            paid: PaidBy::Free,
        };
        let _: RowsChanged = vault.owner(verbs::MODEL_PUT, &model, place);
        let _: RowsChanged = vault.owner(verbs::OFFER_PUT, &offer, place);
        provider
    }

    pub(super) fn select_embedder_role(vault: &mut Vault, offer: &str) {
        let offers = Value::List(vec![Value::Text(offer.into())]);
        let roles = Value::Map(BTreeMap::from([(ROLE.to_string(), offers)]));
        vault.put_setting(keys::ROLES, roles);
        vault.tick_after(10);
    }

    pub(super) fn set_embedder_routes(
        vault: &mut Vault,
        target: Id,
        bounds: &[(Place, Option<u8>)],
    ) {
        let empty = Value::Map(BTreeMap::new());
        let (authored, _) = model_routes::preview(&empty, &WORK_VECTOR, target, bounds, &[])
            .expect("preview WORK_VECTOR model_routes");
        vault.put_setting(KEY_MODEL_ROUTES, authored);
        vault.tick_after(10);
    }

    pub(super) fn write_record_in(vault: &mut Vault, place: Place, text: &str, band: u8) -> RowKey {
        let origin = NEXT_ORIGIN
            .fetch_add(1, Ordering::Relaxed)
            .to_le_bytes()
            .to_vec();
        let new = PutRecordInput {
            kind: KIND_RECORD,
            text: text.into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: band,
            written_from: Vec::new(),
            origin,
            occurred: None,
        };
        let bytes = done(
            vault.owner_frame(PUT_RECORD, at(place, &new), place),
            &PUT_RECORD,
        )
        .0;
        decode(&bytes)
    }

    pub(super) fn search_in(vault: &mut Vault, place: Place, query: &SearchQuery) -> Vec<RowKey> {
        let bytes = done(vault.owner_frame(SEARCH, plain(query), place), &SEARCH).0;
        let hits: Vec<SearchHit> = decode(&bytes);
        hits.into_iter().map(|hit| hit.key).collect()
    }

    pub(super) fn ask_in(vault: &mut Vault, place: Place, args: &AskArgs) -> Reply {
        let bytes = done(vault.owner_frame(ASK, at(place, args), place), &ASK).0;
        decode(&bytes)
    }

    pub(super) fn counts_in(vault: &mut Vault, place: Place) -> Option<VectorCounts> {
        let bytes = done(
            vault.owner_frame(VECTOR_STATUS, plain(&()), place),
            &VECTOR_STATUS,
        )
        .0;
        decode(&bytes)
    }

    pub(super) fn seen_bodies_text(service: &Service) -> String {
        service
            .seen()
            .into_iter()
            .map(|seen| String::from_utf8_lossy(&seen.body).into_owned())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(super) fn assert_no_secret(label: &str, bytes: &[u8], secret: &str) {
        let text = String::from_utf8_lossy(bytes);
        let b64 = base64::engine::general_purpose::STANDARD.encode(secret.as_bytes());
        let b64_nopad = base64::engine::general_purpose::STANDARD_NO_PAD.encode(secret.as_bytes());
        let hex_lower = core_base::hex::encode(secret.as_bytes());
        for needle in [secret, b64.as_str(), b64_nopad.as_str(), hex_lower.as_str()] {
            assert!(
                !text.contains(needle)
                    && !text
                        .to_ascii_lowercase()
                        .contains(&needle.to_ascii_lowercase()),
                "{label} leaked secret representation ({needle:?}): {text}"
            );
        }
    }
}

#[test]
fn remote_https_embedder_with_kept_login_fills_permitted_rows_without_local_program() {
    use remote_https::*;
    let authority = Authority::new();
    let service = Service::start_over_tls(
        vec![embed_route(Some(REMOTE_TOKEN))],
        authority.certificate_for(REMOTE_HOST),
    );
    let build = remote_build().reaching_over_tls(REMOTE_HOST, &service, &authority);
    let mut vault = open_vault(build);

    let permitted = Place::whole_world(id("remote-permitted"));
    let account = id("remote-embed-account");
    let login = vault.keep_login(
        account,
        REMOTE_HOST,
        &[Wire::Embed.serve()],
        REMOTE_TOKEN.as_bytes(),
    );
    let handle = LoginHandle { login, account };
    let provider = put_remote_offer(
        &mut vault,
        permitted,
        "remote",
        "remote-one",
        Locality::OwnServer,
        REMOTE_HOST,
        "openai.embed",
        Some(handle),
    );
    let expected_target = model_routes::target(
        &WORK_VECTOR,
        &Endpoint {
            provider: "remote",
            filler: "wire_embed",
            codec: "openai.embed",
            scheme: "https",
            host: REMOTE_HOST,
            port: 443,
            base_path: "/v1",
            account: Some(&account.to_hex()),
            custody: Some(&login.to_hex()),
            server: None,
        },
    );
    assert_eq!(
        remote_target(&provider, "openai.embed").expect("remote_target"),
        expected_target
    );

    let boat = write_record_in(&mut vault, permitted, BOAT, level::PRIVATE);
    set_embedder_routes(&mut vault, expected_target, &[(permitted, None)]);
    select_embedder_role(&mut vault, "remote-one");

    let filled = wait_for("remote HTTPS embedder fills permitted row", || {
        vault.tick_after(10);
        counts_in(&mut vault, permitted).filter(|c| c.owed == 0 && c.standing == 1)
    });
    assert_eq!((filled.owed, filled.standing), (0, 1));

    let seen = service.seen();
    assert!(
        !seen.is_empty(),
        "remote HTTPS server received embed request"
    );
    assert!(
        seen.iter().all(|req| {
            req.path == "/v1/embeddings"
                && req.header("authorization") == Some(format!("Bearer {REMOTE_TOKEN}").as_str())
        }),
        "every outbound TLS request carries the broker-placed Bearer header: {seen:?}"
    );
    assert!(seen_bodies_text(&service).contains(BOAT));

    // Semantic search (zero word overlap) and recall.ask both work in permitted place.
    let found = wait_for("permitted question finds boat by meaning", || {
        Some(search_in(&mut vault, permitted, &words(WHICH_VESSEL))).filter(|hits| !hits.is_empty())
    });
    assert_eq!(found, [boat.clone()]);
    let reply = wait_for("recall.ask uses remote embedder in permitted place", || {
        Some(ask_in(&mut vault, permitted, &question(WHICH_VESSEL))).filter(read_by_meaning)
    });
    assert_eq!(reply.rows.first().map(|row| &row.key), Some(&boat));

    // Also works with infinity.embed and ThirdParty locality.
    let provider_inf = put_remote_offer(
        &mut vault,
        permitted,
        "remote-inf",
        "remote-inf-one",
        Locality::ThirdParty,
        REMOTE_HOST,
        "infinity.embed",
        Some(handle),
    );
    let inf_target = remote_target(&provider_inf, "infinity.embed").expect("inf target");
    set_embedder_routes(&mut vault, inf_target, &[(permitted, None)]);
    select_embedder_role(&mut vault, "remote-inf-one");
    let inf_filled = wait_for("infinity.embed remote server fills permitted row", || {
        vault.tick_after(10);
        counts_in(&mut vault, permitted)
            .filter(|c| c.space != filled.space && c.owed == 0 && c.standing == 1)
    });
    assert_eq!((inf_filled.owed, inf_filled.standing), (0, 1));
}

#[test]
fn remote_embedder_withholds_rows_not_admitted_by_scope_model_routes_and_sealed_rows() {
    use remote_https::*;
    let authority = Authority::new();
    let service = Service::start_over_tls(
        vec![embed_route(None)],
        authority.certificate_for(REMOTE_HOST),
    );
    let build = remote_build().reaching_over_tls(REMOTE_HOST, &service, &authority);
    let mut vault = open_vault(build);

    let permitted = Place::whole_world(id("routes-permitted"));
    let unlisted = Place::whole_world(id("routes-unlisted"));
    let provider = put_remote_offer(
        &mut vault,
        permitted,
        "remote",
        "remote-one",
        Locality::OwnServer,
        REMOTE_HOST,
        "openai.embed",
        None,
    );
    let target = remote_target(&provider, "openai.embed").expect("target");
    select_embedder_role(&mut vault, "remote-one");

    let allowed_text = "permitted private schooner on calm harbour";
    let sensitive_text = "sensitive-band-must-wait-until-admitted";
    let sealed_text = "sealed-row-must-never-leave-this-machine";
    let unlisted_text = "unlisted-world-must-never-leave-this-machine";

    let _k_allowed = write_record_in(&mut vault, permitted, allowed_text, level::PRIVATE);
    let k_sensitive = write_record_in(&mut vault, permitted, sensitive_text, level::SENSITIVE);
    let k_sealed = write_record_in(&mut vault, permitted, sealed_text, level::SEALED);
    let k_unlisted = write_record_in(&mut vault, unlisted, unlisted_text, level::PRIVATE);

    // Before scope.model_routes admits anything: ZERO requests leave the machine.
    vault.ticks(5);
    assert!(
        service.seen().is_empty(),
        "zero bytes may leave before scope.model_routes admits the target: {:?}",
        service.seen()
    );

    // Wrong target_id in scope.model_routes: still ZERO requests leave.
    let wrong_target = id("different-remote-target");
    set_embedder_routes(&mut vault, wrong_target, &[(permitted, None)]);
    vault.ticks(5);
    assert!(
        service.seen().is_empty(),
        "zero bytes may leave for a mismatched target_id"
    );

    // Admit ONLY `permitted` at default `PRIVATE` floor for the exact `target`.
    set_embedder_routes(&mut vault, target, &[(permitted, None)]);
    let counts = wait_for("permitted private row embeds remotely", || {
        vault.tick_after(10);
        counts_in(&mut vault, permitted).filter(|c| c.standing == 1)
    });
    assert_eq!(counts.standing, 1);
    assert_eq!(counts.owed, 3);
    vault.ticks(5);

    let sent = seen_bodies_text(&service);
    assert!(
        sent.contains(allowed_text),
        "permitted private row was sent"
    );
    assert!(
        !sent.contains(sensitive_text),
        "SENSITIVE row must be withheld under PRIVATE floor: {sent}"
    );
    assert!(
        !sent.contains(sealed_text),
        "SEALED row must never leave: {sent}"
    );
    assert!(
        !sent.contains(unlisted_text),
        "unlisted place row must never leave: {sent}"
    );

    // Unembedded rows still remain searchable by their words locally (supplying a caller vector
    // keeps word-only lookup from asking the remote embedder for the query).
    let local_word_search = |text: &str| SearchQuery {
        vector: Some(vec![0.0, 0.0, 0.0, 1.0]),
        ..words(text)
    };
    assert_eq!(
        search_in(&mut vault, permitted, &local_word_search("sensitive")),
        [k_sensitive]
    );
    assert_eq!(
        search_in(&mut vault, permitted, &local_word_search("sealed")),
        [k_sealed]
    );
    assert_eq!(
        search_in(&mut vault, unlisted, &local_word_search("unlisted")),
        [k_unlisted]
    );

    // Even if scope.model_routes sets floor = SEALED on `permitted`, SEALED rows STILL never leave!
    set_embedder_routes(&mut vault, target, &[(permitted, Some(level::SEALED))]);
    let after = wait_for(
        "sensitive row now embeds while sealed and unlisted stay blocked",
        || {
            vault.tick_after(10);
            counts_in(&mut vault, permitted).filter(|c| c.standing == 2)
        },
    );
    assert_eq!((after.standing, after.owed), (2, 2));
    vault.ticks(5);
    let sent_after = seen_bodies_text(&service);
    assert!(sent_after.contains(sensitive_text));
    assert!(
        !sent_after.contains(sealed_text),
        "SEALED row must never leave even when route floor is SEALED"
    );
    assert!(
        !sent_after.contains(unlisted_text),
        "unlisted place must never leave"
    );
}

#[test]
fn remote_embedder_blocks_plaintext_http_off_loopback_and_unlisted_question_place() {
    use remote_https::*;
    // Part A1: Plaintext `leads_to` (`over_tls: false`) off loopback is refused before binding,
    // even if `leaves_in_the_clear_beyond_this_machine` is set.
    let plaintext = Service::start(vec![embed_route(None)]);
    let mut build = remote_build();
    build.network.leads_to.insert(
        REMOTE_HOST.into(),
        Reached {
            address: Address::Fixed(plaintext.address()),
            look_up: None,
            over_tls: false,
            leaves_in_the_clear_beyond_this_machine: true,
        },
    );
    let mut vault = open_vault(build);
    let permitted = Place::whole_world(id("plain-permitted"));
    let provider = put_remote_offer(
        &mut vault,
        permitted,
        "remote-plain",
        "plain-one",
        Locality::OwnServer,
        REMOTE_HOST,
        "openai.embed",
        None,
    );
    let target = remote_target(&provider, "openai.embed").expect("target");
    set_embedder_routes(&mut vault, target, &[(permitted, None)]);
    write_record_in(&mut vault, permitted, BOAT, level::PRIVATE);
    select_embedder_role(&mut vault, "plain-one");
    vault.ticks(5);
    assert_eq!(
        counts_in(&mut vault, permitted),
        None,
        "plaintext remote embedder off loopback must not bind"
    );
    assert!(
        plaintext.seen().is_empty(),
        "zero bytes may reach plaintext server off loopback"
    );

    // Part A2: Resolved DNS off loopback targeting a plaintext HTTP server forces TLS handshake
    // and fails before any HTTP request bytes leave.
    let plaintext_resolved = Service::start(vec![embed_route(None)]);
    let host_with_port = format!("{REMOTE_HOST}:{}", plaintext_resolved.address().port());
    let mut resolved_build = remote_build();
    resolved_build.network.resolver = Resolver::Fixed(BTreeMap::from([(
        REMOTE_HOST.into(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    )]));
    let mut resolved_vault = open_vault(resolved_build);
    let provider_res = put_remote_offer(
        &mut resolved_vault,
        permitted,
        "remote-res",
        "res-one",
        Locality::OwnServer,
        &host_with_port,
        "openai.embed",
        None,
    );
    let res_target = remote_target(&provider_res, "openai.embed").expect("res target");
    set_embedder_routes(&mut resolved_vault, res_target, &[(permitted, None)]);
    write_record_in(&mut resolved_vault, permitted, BOAT, level::PRIVATE);
    select_embedder_role(&mut resolved_vault, "res-one");
    resolved_vault.ticks(5);
    assert!(
        plaintext_resolved.seen().is_empty(),
        "TLS handshake fails before any HTTP bytes reach plaintext server"
    );

    // Part B: Working remote HTTPS embedder admits `permitted` questions, and blocks `unlisted`
    // question places before any query bytes leave (words still answer alone).
    let authority = Authority::new();
    let tls_service = Service::start_over_tls(
        vec![embed_route(None)],
        authority.certificate_for(REMOTE_HOST),
    );
    let tls_build = remote_build().reaching_over_tls(REMOTE_HOST, &tls_service, &authority);
    let mut tls_vault = open_vault(tls_build);

    let unlisted = Place::whole_world(id("plain-unlisted"));
    let provider_tls = put_remote_offer(
        &mut tls_vault,
        permitted,
        "remote-tls",
        "tls-one",
        Locality::OwnServer,
        REMOTE_HOST,
        "openai.embed",
        None,
    );
    let tls_target = remote_target(&provider_tls, "openai.embed").expect("tls target");
    let boat = write_record_in(&mut tls_vault, permitted, BOAT, level::PRIVATE);
    let unlisted_row = write_record_in(
        &mut tls_vault,
        unlisted,
        "lantern cedar alcove",
        level::PRIVATE,
    );
    set_embedder_routes(&mut tls_vault, tls_target, &[(permitted, None)]);
    select_embedder_role(&mut tls_vault, "tls-one");

    wait_for("permitted row embeds over TLS", || {
        tls_vault.tick_after(10);
        counts_in(&mut tls_vault, permitted).filter(|c| c.standing == 1)
    });

    // Permitted place question embeds and finds boat by meaning.
    let found = wait_for("permitted question embeds", || {
        Some(search_in(&mut tls_vault, permitted, &words(WHICH_VESSEL)))
            .filter(|hits| !hits.is_empty())
    });
    assert_eq!(found, [boat]);

    let seen_before = tls_service.seen().len();
    // Unlisted place: search and recall.ask MUST send zero query bytes, while words still answer.
    assert!(
        search_in(
            &mut tls_vault,
            unlisted,
            &words("unlisted-question-zephyr-secret"),
        )
        .is_empty()
    );
    let unlisted_reply = ask_in(
        &mut tls_vault,
        unlisted,
        &question("unlisted-ask-quasar-secret"),
    );
    assert!(!read_by_meaning(&unlisted_reply));
    assert_eq!(
        search_in(&mut tls_vault, unlisted, &words("alcove")),
        [unlisted_row],
        "word search still answers in unlisted place"
    );
    assert_eq!(
        tls_service.seen().len(),
        seen_before,
        "zero query requests may leave for an unlisted place"
    );
    let all_bodies = seen_bodies_text(&tls_service);
    assert!(!all_bodies.contains("zephyr"));
    assert!(!all_bodies.contains("quasar"));
}

#[test]
fn remote_embedder_never_leaks_login_secret_in_logs_or_errors() {
    use remote_https::*;
    const SECRET: &str = "embed-secret-never-leak-9f8e7d6c";
    const ECHO500_HOST: &str = "echo500.example.test";
    const UNTRUSTED_HOST: &str = "untrusted.example.test";

    let trusted = Authority::new();
    let untrusted = Authority::new();

    let service_ok = Service::start_over_tls(
        vec![embed_route(Some(SECRET))],
        trusted.certificate_for(REMOTE_HOST),
    );
    // Server that deliberately echoes the Authorization header in a 500 error body.
    let service_echo500 = Service::start_over_tls(
        vec![Route::new("POST", "/v1/embeddings", |seen: &Seen| {
            let auth = seen.header("authorization").unwrap_or("");
            Answer::new(500, format!("echoed secret error: {auth}"))
        })],
        trusted.certificate_for(ECHO500_HOST),
    );
    let service_untrusted = Service::start_over_tls(
        vec![embed_route(Some(SECRET))],
        untrusted.certificate_for(UNTRUSTED_HOST),
    );

    let mut build = remote_build()
        .reaching_over_tls(REMOTE_HOST, &service_ok, &trusted)
        .reaching_over_tls(ECHO500_HOST, &service_echo500, &trusted);
    // Point UNTRUSTED_HOST over TLS without adding `untrusted.root()` to `more_trusted_roots`.
    build.network.leads_to.insert(
        UNTRUSTED_HOST.into(),
        Reached {
            address: Address::Fixed(service_untrusted.address()),
            look_up: None,
            over_tls: true,
            leaves_in_the_clear_beyond_this_machine: false,
        },
    );
    let mut vault = open_vault(build);
    let permitted = Place::whole_world(id("secret-permitted"));
    let account = id("secret-account");

    let put_bound_login = |vault: &mut Vault, host: &str, purpose: Name| -> Id {
        let put = PutArgs {
            bindings: vec![Binding {
                account,
                destination: Destination {
                    host: host.into(),
                    subdomains: false,
                },
                purpose,
            }],
            placement: Placement::BearerHeader,
            paid: false,
            value: SECRET.as_bytes().to_vec(),
        };
        let kept: PutDone = vault.owner(Name::new("secret.put"), &put, log_place());
        kept.secret.0
    };

    // 1. Wrong host binding: refused, zero bytes sent, zero secret in diagnostics.
    let wrong_host_login = put_bound_login(&mut vault, "other.example.test", Wire::Embed.serve());
    put_remote_offer(
        &mut vault,
        permitted,
        "prov-wrong-host",
        "offer-wrong-host",
        Locality::OwnServer,
        REMOTE_HOST,
        "openai.embed",
        Some(LoginHandle {
            login: wrong_host_login,
            account,
        }),
    );
    select_embedder_role(&mut vault, "offer-wrong-host");
    assert_eq!(counts_in(&mut vault, permitted), None);
    assert!(service_ok.seen().is_empty());

    // 2. Wrong purpose binding: refused, zero bytes sent.
    let wrong_purpose_login =
        put_bound_login(&mut vault, REMOTE_HOST, Name::new("other.unrelated.verb"));
    put_remote_offer(
        &mut vault,
        permitted,
        "prov-wrong-purpose",
        "offer-wrong-purpose",
        Locality::OwnServer,
        REMOTE_HOST,
        "openai.embed",
        Some(LoginHandle {
            login: wrong_purpose_login,
            account,
        }),
    );
    select_embedder_role(&mut vault, "offer-wrong-purpose");
    assert_eq!(counts_in(&mut vault, permitted), None);
    assert!(service_ok.seen().is_empty());

    // 3. Missing login handle: refused, zero bytes sent.
    put_remote_offer(
        &mut vault,
        permitted,
        "prov-missing",
        "offer-missing",
        Locality::OwnServer,
        REMOTE_HOST,
        "openai.embed",
        Some(LoginHandle {
            login: id("does-not-exist"),
            account,
        }),
    );
    select_embedder_role(&mut vault, "offer-missing");
    assert_eq!(counts_in(&mut vault, permitted), None);
    assert!(service_ok.seen().is_empty());

    // 4. Server returning HTTP 500 that echoes the Authorization header: error diagnostic must
    // record status without leaking the secret.
    let echo_login = put_bound_login(&mut vault, ECHO500_HOST, Wire::Embed.serve());
    let echo_prov = put_remote_offer(
        &mut vault,
        permitted,
        "prov-echo500",
        "offer-echo500",
        Locality::OwnServer,
        ECHO500_HOST,
        "openai.embed",
        Some(LoginHandle {
            login: echo_login,
            account,
        }),
    );
    let echo_target = remote_target(&echo_prov, "openai.embed").expect("echo target");
    set_embedder_routes(&mut vault, echo_target, &[(permitted, None)]);
    write_record_in(&mut vault, permitted, BOAT, level::PRIVATE);
    select_embedder_role(&mut vault, "offer-echo500");
    wait_for("HTTP 500 diagnostic recorded", || {
        vault.tick_after(10);
        vault
            .host()
            .embedder_diagnostics()
            .into_iter()
            .any(|line| line.contains("HTTP 500"))
            .then_some(())
    });

    // 5. Untrusted TLS certificate: handshake fails before any request/secret bytes leave.
    let untrusted_login = put_bound_login(&mut vault, UNTRUSTED_HOST, Wire::Embed.serve());
    let untrusted_prov = put_remote_offer(
        &mut vault,
        permitted,
        "prov-untrusted",
        "offer-untrusted",
        Locality::OwnServer,
        UNTRUSTED_HOST,
        "openai.embed",
        Some(LoginHandle {
            login: untrusted_login,
            account,
        }),
    );
    let untrusted_target =
        remote_target(&untrusted_prov, "openai.embed").expect("untrusted target");
    set_embedder_routes(&mut vault, untrusted_target, &[(permitted, None)]);
    select_embedder_role(&mut vault, "offer-untrusted");
    wait_for("TLS refusal diagnostic recorded", || {
        vault.tick_after(10);
        vault
            .host()
            .embedder_diagnostics()
            .into_iter()
            .any(|line| line.contains("outside.certificate_refused"))
            .then_some(())
    });
    assert!(
        service_untrusted.seen().is_empty(),
        "no HTTP request may reach an untrusted TLS peer"
    );
    for raw in service_untrusted.heard_without_a_session() {
        assert_no_secret("TLS handshake bytes", &raw, SECRET);
    }

    // 6. Valid login works, then revoking it (`secret.take_back`) immediately unbinds and blocks sends.
    let live_login = put_bound_login(&mut vault, REMOTE_HOST, Wire::Embed.serve());
    let live_prov = put_remote_offer(
        &mut vault,
        permitted,
        "prov-live",
        "offer-live",
        Locality::OwnServer,
        REMOTE_HOST,
        "openai.embed",
        Some(LoginHandle {
            login: live_login,
            account,
        }),
    );
    let live_target = remote_target(&live_prov, "openai.embed").expect("live target");
    set_embedder_routes(&mut vault, live_target, &[(permitted, None)]);
    select_embedder_role(&mut vault, "offer-live");
    wait_for("live remote embedder fills permitted row", || {
        vault.tick_after(10);
        counts_in(&mut vault, permitted).filter(|c| c.owed == 0 && c.standing == 1)
    });
    let seen_before_revoke = service_ok.seen().len();
    let _: core_secret::custody::CustodyReceipt = vault.owner(
        TAKE_BACK,
        &SecretArgs {
            secret: SecretId(live_login),
        },
        log_place(),
    );
    assert_eq!(
        counts_in(&mut vault, permitted),
        None,
        "revoked login immediately unbinds the remote embedder"
    );
    write_record_in(&mut vault, permitted, BREAD, level::PRIVATE);
    vault.ticks(5);
    assert_eq!(
        service_ok.seen().len(),
        seen_before_revoke,
        "no request may leave after login revocation"
    );

    // Check EVERY diagnostic line emitted to stderr and EVERY raw stored row in the vault.
    let diagnostics = vault.host().embedder_diagnostics();
    assert!(
        diagnostics.len() >= 4,
        "expected multiple failure diagnostics to inspect: {diagnostics:?}"
    );
    for line in &diagnostics {
        assert_no_secret("embedder diagnostic", line.as_bytes(), SECRET);
    }
    for (key, row) in vault.stored_rows() {
        assert_no_secret("vault row key", &key.key, SECRET);
        assert_no_secret("vault row body", &row.body, SECRET);
    }
}
