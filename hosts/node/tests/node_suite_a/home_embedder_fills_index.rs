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
with open(file("pid"), "w") as pid:
    pid.write(str(os.getpid()))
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
    wait_for("the server is gone", || {
        (!lab.answers_at_the_address()).then_some(())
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
