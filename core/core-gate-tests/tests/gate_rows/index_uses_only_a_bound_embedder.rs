//! What the index embeds goes to the embedder this host installed, at home: in this process, beside it or on a paired
//! machine of the Owner's, never elsewhere. It is handed the present words of a row alone; without one the word search
//! stays whole and nothing waits in a circle.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_gate::core_body::part_a::memory::*;
use core_gate::core_body::part_b::machine::{ANSWER, AnswerArgs};
use core_gate::host::model_channel::{ChannelKind, ModelPath, Transport};
use core_gate::tables::ports::{EMBEDDER, MODEL_SLOT};
use core_gate::{Gate, Ports};
use core_machine::{MachineClass, MachineId};
use core_memory::index::{Embedder, WORK_VECTOR, encode_row_key, unnamed_space};
use core_memory::shapes::{KIND_RECORD, RecordBody};
use core_memory::stored::{Body, bytes};
use core_memory::{NewRecord, Source, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::PortCall;
use core_replica::{CarriedRow, MergeRule, Unit};
use core_rows::memory::{RecordId, TABLE_RECORD};
use core_rows::scope::level;
use core_rows::store::*;
use laboratory::*;
use std::sync::{Arc, Mutex};

/// An embedder that keeps the texts it was handed and answers one vector, or none.
struct Recording {
    space: Id,
    vector: Mutex<Option<Vec<f32>>>,
    seen: Mutex<Vec<String>>,
}

impl Embedder for Recording {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        self.seen.lock().unwrap().push(text.into());
        self.vector.lock().unwrap().clone()
    }
    fn space(&self) -> Id {
        self.space
    }
}

const NOTES: Name = Name::new("notes");
/// A record with these words, indexed; then the same row with another field and its index as it was.
const KEEP: Name = Name::new("notes.keep");
const TOUCH: Name = Name::new("notes.touch");
/// A read that tells what its body is told of an embedder.
const BOUND: Name = Name::new("notes.bound");
const NOTE: Name = Name::new("notes.note");

fn note_kind() -> KindDecl {
    let mut kind = KindDecl::new(NOTE, TABLE_RECORD, Shape::Record);
    kind.indexed.words = true;
    kind.indexed.vector = true;
    kind
}

fn notes() -> Pack {
    let mut d = declared(NOTES, &[BOUND]);
    d.kinds = vec![note_kind()];
    d.verbs
        .extend([KEEP, TOUCH].iter().map(|v| writes(&NOTES, v)));
    pack_of(d, |run| {
        if *run.verb == BOUND {
            return Ok(says(&run.core.has_embedder()));
        }
        let mut answer = says(&());
        if *run.verb == KEEP {
            let writer = Writer {
                id: run.cx.actor.id,
                class: WriterClass::Human,
            };
            let cx = WriteContext {
                writer,
                at: run.cx.at,
            };
            let text: String = run.args();
            let new = NewRecord {
                place: run.cx.place,
                origin: run.cx.act.to_stored().to_vec(),
                text,
                fields: Default::default(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                occurred: None,
            };
            let kept = run
                .core
                .memory()
                .put_record(run.view, &note_kind(), &cx, new)?;
            answer = says(&record_key(kept.0));
            answer.batch = kept.1;
            return Ok(answer);
        }
        let key: RowKey = run.args();
        let row = run.view.get(&key).unwrap();
        let mut body = row.body::<RecordBody>().unwrap();
        body.fields.insert("touched".into(), "yes".into());
        let touched = core_memory::stored::draft(key, NOTE, row.place, &body);
        answer.batch = Batch::new().put(touched);
        Ok(answer)
    })
}

struct Indexed {
    lab: Lab,
    embedder: Arc<Recording>,
}

impl Indexed {
    fn new(space: Id) -> Indexed {
        let embedder = Arc::new(Recording {
            space,
            vector: Mutex::new(Some(vec![1.0, 0.0])),
            seen: Mutex::default(),
        });
        let installed = embedder.clone();
        let ports = move || Ports {
            embedder: Some(installed.clone()),
            ..Ports::default()
        };
        let lab = Lab::open_on(Rooting::Rooted, vec![notes()], Arc::new(ports));
        Indexed { lab, embedder }
    }

    fn at_home(&self) -> ModelPath {
        let runtime = Transport::Runtime(Arc::new(EchoRuntime));
        model_path(PortCall::new(EMBEDDER, WORK_VECTOR), runtime)
    }

    fn bind(&mut self, kind: ChannelKind) -> bool {
        let link = self.lab.model_link(self.at_home(), kind);
        self.lab
            .gate
            .bind_index_embedder(self.embedder.clone(), link)
    }

    /// The vector of a row owed once more, as the work after a commit owes it.
    fn owe_again(&mut self, key: &RowKey) {
        let owed = Batch::new().owe(WORK_VECTOR, encode_row_key(key));
        self.lab.plant(owed);
    }

    fn keep(&mut self, text: &str) -> RowKey {
        self.lab.read(OWNER, KEEP, &text)
    }

    /// The texts handed over in a tick, after which nothing is owed that could be done.
    fn embeds(&mut self) -> Vec<String> {
        let report = self.lab.tick();
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert!(
            !self.lab.gate.owes_work() && !report.more,
            "it does not spin"
        );
        std::mem::take(&mut *self.embedder.seen.lock().unwrap())
    }

    fn found(&mut self, words: Option<&str>, vector: Option<Vec<f32>>) -> Vec<RowKey> {
        let query = SearchQuery {
            words: words.map(Into::into),
            vector,
            tables: Vec::new(),
            limit: 16,
            inside: Vec::new(),
        };
        let hits: Vec<SearchHit> = self.lab.read(OWNER, SEARCH, &query);
        hits.into_iter().map(|hit| hit.key).collect()
    }
}

fn owed(gate: &Gate) -> usize {
    gate.store_snapshot().markers(&WORK_VECTOR).len()
}

#[test]
fn index_uses_only_a_bound_embedder() {
    let mut vault = Indexed::new(unnamed_space());
    let first = vault.keep("obsidian lantern");
    assert!(vault.embeds().is_empty(), "installed and bound to nothing");
    assert_eq!(vault.found(Some("obsidian"), None), [first.clone()]);

    // Not bound: another embedder than the installed one, another port, a path that reaches outside, another place.
    let home = vault.at_home();
    let another = Indexed::new(unnamed_space()).embedder;
    let link = vault.lab.model_link(home.clone(), ChannelKind::InProcess);
    assert!(!vault.lab.gate.bind_index_embedder(another, link));
    let mut other_port = home.clone();
    other_port.call.port = MODEL_SLOT;
    let link = vault.lab.model_link(other_port, ChannelKind::InProcess);
    let embedder = vault.embedder.clone();
    assert!(!vault.lab.gate.bind_index_embedder(embedder.clone(), link));
    let mut leaks = home;
    leaks
        .outside
        .push(PortCall::new(Name::new("far"), Name::new("far.send")));
    let link = vault.lab.model_link(leaks, ChannelKind::InProcess);
    vault.lab.gate.bind_index_embedder(embedder, link);
    assert!(vault.embeds().is_empty());
    vault.bind(ChannelKind::External(id("a cloud")));
    assert!(vault.embeds().is_empty());

    // Bound at home, what waited is embedded, once.
    assert!(vault.bind(ChannelKind::InProcess));
    assert_eq!(vault.embeds(), ["obsidian lantern"]);
    assert_eq!(vault.found(None, Some(vec![1.0, 0.0])), [first.clone()]);
    vault.owe_again(&first);
    assert!(vault.embeds().is_empty(), "the kept vector is used again");
    assert_eq!(owed(&vault.lab.gate), 0);

    // An embedder with no answer is not asked in a circle, and is asked again once it is bound anew.
    let vector = vault.embedder.vector.lock().unwrap().take();
    vault.keep("a quiet draft");
    assert_eq!(vault.embeds(), ["a quiet draft"]);
    assert!(vault.embeds().is_empty());
    *vault.embedder.vector.lock().unwrap() = vector;
    vault.bind(ChannelKind::Supervised);
    assert_eq!(vault.embeds(), ["a quiet draft"]);

    // Vectors of a space of their own are no answer to a question of the unnamed one.
    let mut spaced = Indexed::new(id("a space"));
    spaced.bind(ChannelKind::Supervised);
    spaced.keep("cobalt compass");
    assert_eq!(spaced.embeds(), ["cobalt compass"]);
    assert!(spaced.found(None, Some(vec![1.0, 0.0])).is_empty());
}

/// A body is told that an embedder is bound at home, by the binding alone: one that gives no vector is bound, and one
/// installed and bound to nothing, or bound to a place that is not home, is not.
#[test]
fn a_body_is_told_whether_an_embedder_is_bound_at_home() {
    let mut vault = Indexed::new(unnamed_space());
    let told = |vault: &mut Indexed| vault.lab.read::<_, bool>(OWNER, BOUND, &());
    assert!(!told(&mut vault));
    vault.bind(ChannelKind::External(id("a cloud")));
    assert!(!told(&mut vault));
    vault.embedder.vector.lock().unwrap().take();
    assert!(vault.bind(ChannelKind::Supervised));
    assert!(told(&mut vault));
    vault.lab.gate.unbind_index_embedder();
    assert!(!told(&mut vault));
}

#[test]
fn a_paired_embedder_is_used_while_its_machine_is_the_owners() {
    let mut vault = Indexed::new(unnamed_space());
    let machine = MachineId(vault.lab.pair().machine());
    assert!(vault.bind(ChannelKind::Paired(machine)));
    vault.keep("cedar notebook");
    assert_eq!(vault.embeds(), ["cedar notebook"]);
    let owner = vault.lab.owner;
    for class in [MachineClass::Work, MachineClass::Hosted] {
        let answer = AnswerArgs {
            machine,
            owner,
            class,
        };
        vault.lab.owner(ANSWER, &answer);
        let key = vault.keep(&format!("birch memo {class:?}"));
        assert!(vault.embeds().is_empty());
        assert_eq!(vault.found(Some(&format!("{class:?}")), None), [key]);
    }
}

/// The words of a row that changed or went before the tick never reach the embedder; nor do words whose index entry is
/// not of the row as it stands, after a restart or owed again.
#[test]
fn only_the_present_words_of_a_row_are_embedded() {
    let mut vault = Indexed::new(unnamed_space());
    let place = core_gate::open::vault_place();
    let mut record = |text| vault.lab.keep(OWNER, KIND_RECORD, text, place);
    let [redacted, erased] = ["the old words", "a secret"].map(&mut record);
    let new = "the new words".to_string();
    let args = Redaction {
        key: redacted,
        text: new.clone(),
    };
    vault.lab.owner(REDACT, &args);
    vault.lab.owner(ERASE, &erased);
    // A row another machine wrote.
    let machine = MachineId(vault.lab.pair().machine());
    let body = RecordBody {
        writer: Writer {
            id: vault.lab.owner.0,
            class: WriterClass::Human,
        },
        text: "from the other machine".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        occurred: None,
    };
    let t = vault.lab.next();
    let stamp = Stamp {
        who: vault.lab.owner.0,
        when: t.recording,
        basis: id("the other machine's act"),
        machine: machine.0,
    };
    let row = Row::new(KIND_RECORD, place, stamp, bytes(&body));
    let key = record_key(RecordId(id("its row")));
    let carried = CarriedRow::new(key, row, MergeRule::LaterStamp, Vec::new());
    let unit = core_replica::encode(&Unit::Row(carried));
    assert_eq!(vault.lab.gate.receive(machine, vec![unit], t).taken, 1);

    let [touched, whole] = ["touched words", "whole words"].map(|text| vault.keep(text));
    vault.lab.owner(TOUCH, &touched);
    vault.embeds();
    vault.lab = vault.lab.reopen();
    assert!(vault.bind(ChannelKind::InProcess));
    let mut seen = vault.embeds();
    seen.sort();
    assert_eq!(
        seen,
        ["from the other machine", "the new words", "whole words"]
    );
    assert_eq!(
        owed(&vault.lab.gate),
        1,
        "the touched row waits for an entry of its own"
    );
    vault.owe_again(&touched);
    assert!(vault.embeds().is_empty());
    assert_eq!(vault.found(Some("whole"), None), [whole]);
}
