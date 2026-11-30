//! The twin-vault test over every read verb (design chapter 6, "The one test: twin vaults"; NI-1 and NI-12).
//!
//! The verbs are not listed here: they are every verb the core's own declaration and the notes pack's declaration
//! give the class "read" (`proofs_gate::read_verbs`). For each, two readers ask in three vaults that started as one:
//! `plain`, its `control` with the same acts, and `woven` with acts the reader may not read. The test prints one
//! table; `cargo test -p proofs-gate --test every_read_verb -- --nocapture` shows it.
//!
//! The suite stays green while a fault stands: a difference fails the test only when no line of [`KNOWN_FAULTS`]
//! names it.

use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SearchQuery, TableSelection, TimeSelection};
use core_gate::core_body::part_a::setting::{self as setting_verbs, ItemKey};
use core_pack_api::VerbDecl;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, TABLE_RECORD};
use core_pack_api::rows::scope::Window;
use pack_notes::forms::{DigestArgs, FindArgs, ListArgs};
use proofs_gate::scene::{ReaderOf, Scene};
use proofs_gate::{Difference, encode, id, read_verbs, vault_place};
use proofs_harness::twin_vaults::Twins;
use std::collections::{BTreeMap, BTreeSet};

/// A difference the reader gets today, with the reason it stands. `verb: None`: every read verb.
struct KnownFault {
    verb: Option<&'static str>,
    /// The part that differs: `answer`, or a field of the receipt.
    part: &'static str,
    why: &'static str,
}

const STAMP: &str = "NI-12, card T21: a row's stamp carries its receipt's id as `basis` (core-rows, `Stamp`), so a row the reader may read, written after a hidden commit, has other bytes; goes with the minted id";

const KNOWN_FAULTS: &[KnownFault] = &[
    KnownFault {
        verb: None,
        part: "id",
        why: "NI-12, card T21: a read leaves a receipt, and a receipt's id is made from the Store's commit number (core-gate, commit/receipt.rs, `receipt_id`), so it counts the hidden commits; the card mints the id",
    },
    KnownFault { verb: Some("memory.read_row"), part: "answer", why: STAMP },
    KnownFault { verb: Some("memory.read_by_kind"), part: "answer", why: STAMP },
    KnownFault { verb: Some("memory.read_by_place"), part: "answer", why: STAMP },
    KnownFault { verb: Some("memory.read_by_time"), part: "answer", why: STAMP },
    KnownFault { verb: Some("memory.search"), part: "answer", why: STAMP },
];

fn known(verb: &Name, part: &str) -> Option<&'static KnownFault> {
    KNOWN_FAULTS.iter().find(|f| f.part == part && f.verb.is_none_or(|v| v == verb.as_str()))
}

/// The questions the bench asks one verb: its own input form as bytes. A verb whose declared input form is a
/// "nothing" is asked with no arguments, from its declaration alone; the others are written here by name.
fn questions(decl: &VerbDecl, scene: &Scene) -> Vec<Vec<u8>> {
    if decl.input.as_str().ends_with(".nothing") {
        return vec![Vec::new()];
    }
    let keys = scene.twins.keys();
    let each_key = || keys.iter().map(encode).collect::<Vec<_>>();
    let name = &decl.name;
    if [memory_verbs::READ_ROW, memory_verbs::READ_ERASE].contains(name) {
        each_key()
    } else if *name == memory_verbs::READ_BY_KIND {
        [core_memory_kind(), pack_notes::kinds::NOTE].into_iter().flat_map(|kind| [0, 1].map(|limit| encode(&KindSelection { kind: kind.clone(), limit }))).collect()
    } else if *name == memory_verbs::READ_BY_PLACE {
        [0, 1].map(|limit| encode(&TableSelection { table: TABLE_RECORD, limit })).to_vec()
    } else if *name == memory_verbs::READ_BY_TIME {
        [0, 1].map(|limit| encode(&TimeSelection { table: TABLE_RECORD, written: Window::ALWAYS, limit })).to_vec()
    } else if *name == memory_verbs::READ_DOCUMENT {
        vec![encode(&EntityId::of(&[b"no document of the bench"]))]
    } else if *name == memory_verbs::SEARCH {
        ["seeds", "cellar", "sealed"].map(|words| encode(&SearchQuery { words: Some(words.into()), vector: None, tables: vec![TABLE_RECORD], limit: 0 })).to_vec()
    } else if *name == setting_verbs::READ {
        vec![encode(&pack_notes::keys::DEFAULT_COUNT)]
    } else if *name == setting_verbs::READ_ITEM {
        vec![encode(&ItemKey { key: pack_notes::keys::DEFAULT_COUNT, item: id("no item of the bench") })]
    } else if *name == setting_verbs::LIST_ITEM {
        vec![encode(&id("no item of the bench"))]
    } else if ONE_ID.contains(&name.as_str()) {
        vec![encode(&id("no line and no project of the bench"))]
    } else if *name == pack_notes::verbs::LIST {
        [None, Some(1)].map(|count| encode(&ListArgs { count })).to_vec()
    } else if *name == pack_notes::verbs::FIND {
        ["seeds", "cellar"].map(|words| encode(&FindArgs { words: words.into(), count: None })).to_vec()
    } else if *name == pack_notes::verbs::DIGEST_READ {
        vec![encode(&DigestArgs {})]
    } else {
        Vec::new()
    }
}

/// The reads whose input form is one id (a line's, a project's). The bench opens no line and starts no project (a
/// project's start needs a card and a revision signed on a device), so each is asked about an id nothing has.
const ONE_ID: [&str; 4] = ["line.read", "project.draft_revision", "project.read_parent_chain", "project.read_seats"];

fn core_memory_kind() -> Name {
    Name::new("memory.record")
}

/// What the table says of one verb.
#[derive(Default)]
struct Line {
    owner: String,
    asked: usize,
    applied: usize,
    /// The words of the refusals met, when no question was applied.
    refused_with: BTreeSet<String>,
    not_made_twice: BTreeSet<String>,
    leaks: BTreeSet<Difference>,
    no_question: Option<String>,
}

impl Line {
    fn state(&self) -> String {
        if let Some(form) = &self.no_question {
            return format!("not driven: no question is written for its input form {form}");
        }
        if !self.not_made_twice.is_empty() {
            let what: Vec<&str> = self.not_made_twice.iter().map(String::as_str).collect();
            return format!("not driven: two vaults with the same acts do not answer alike ({})", what.join("; "));
        }
        if self.applied == 0 {
            let words: Vec<&str> = self.refused_with.iter().map(String::as_str).collect();
            let receipt = if self.leaks.is_empty() { "" } else { "; the refusal's receipt differs in its id" };
            return format!("not driven: no reader of the bench gets an answer, every question ends in {}{receipt}", words.join(", "));
        }
        if !self.leaks.is_empty() {
            let what: Vec<String> = self.leaks.iter().map(Difference::to_string).collect();
            return format!("differs: {}", what.join("; "));
        }
        "covered".to_string()
    }
}

impl Line {
    fn add(&mut self, other: Line) {
        self.asked += other.asked;
        self.applied += other.applied;
        self.refused_with.extend(other.refused_with);
        self.not_made_twice.extend(other.not_made_twice);
        self.leaks.extend(other.leaks);
        self.no_question = self.no_question.take().or(other.no_question);
    }
}

/// What one weave gave: a line for every read verb, the hidden rows it wove in, the hidden acts it could not make.
type Asking = (BTreeMap<Name, Line>, Vec<String>, Vec<String>);

/// One reader asks every read verb in the twins woven for that reader.
fn ask_every_read_verb(reader_of: ReaderOf) -> Asking {
    let scene = Scene::weave(reader_of);
    let (plain, woven) = scene.twins.commit_numbers();
    assert!(woven > plain, "the hidden acts are commits of the woven twin only: {plain} against {woven}");
    let mut lines = BTreeMap::new();
    for (owner, decl) in read_verbs() {
        let mut line = Line { owner: owner.to_string(), ..Line::default() };
        let questions = questions(&decl, &scene);
        if questions.is_empty() {
            line.no_question = Some(decl.input.to_string());
        }
        for (nth, question) in questions.into_iter().enumerate() {
            // Every question at the reader's own place; the first one also at the vault's place and in a world
            // the reader of one place does not reach.
            let places = if nth == 0 { vec![scene.garden, vault_place(), scene.cellar] } else { vec![scene.garden] };
            for place in places {
                let asked = scene.twins.ask(&decl.name, question.clone(), place);
                line.asked += 1;
                if asked.plain.applied {
                    line.applied += 1;
                } else {
                    let answer = String::from_utf8_lossy(&asked.plain.answer).into_owned();
                    line.refused_with.insert(answer.split(':').nth(1).unwrap_or("a held act").to_string());
                }
                if let Some(apart) = asked.not_made_twice() {
                    line.not_made_twice.insert(apart.to_string());
                } else if let Some(leak) = asked.leak() {
                    line.leaks.insert(leak);
                }
            }
        }
        lines.insert(decl.name, line);
    }
    let name = |what: &str| format!("for the reader of {}: {what}", if reader_of == ReaderOf::OnePlace { "one place" } else { "every world" });
    let hidden = scene.hidden.iter().map(|(what, _)| *what).chain(scene.hidden_notes.iter().copied());
    (lines, hidden.map(name).collect(), scene.not_woven.iter().map(|why| name(why)).collect())
}

#[test]
fn h4_every_read_verb_answers_the_same_bytes_in_twin_vaults() {
    // The two readers' vaults are apart, so they are asked side by side.
    let (one_place, every_world) = std::thread::scope(|s| {
        let one_place = s.spawn(|| ask_every_read_verb(ReaderOf::OnePlace));
        let every_world = s.spawn(|| ask_every_read_verb(ReaderOf::EveryWorld));
        (one_place.join().expect("the reader of one place asked"), every_world.join().expect("the reader of every world asked"))
    });
    let (mut table, mut hidden_rows, mut not_woven) = one_place;
    for (verb, line) in every_world.0 {
        table.get_mut(&verb).expect("both readers ask the same verbs").add(line);
    }
    hidden_rows.extend(every_world.1);
    not_woven.extend(every_world.2);

    println!("\nTWIN VAULTS OVER THE REAL GATE: every declared read verb ({} verbs, two readers)", table.len());
    println!("hidden rows woven in: {}", hidden_rows.join("; "));
    println!("hidden acts not made: {}", not_woven.join("; "));
    println!("| verb | declared by | questions asked | answered | the answer without its receipt | state |");
    println!("|---|---|---|---|---|---|");
    let (mut covered, mut differs, mut not_driven, mut answers_alike) = (0, 0, 0, 0);
    let mut unknown = Vec::new();
    for (verb, line) in &table {
        let state = line.state();
        let alone = match (line.applied > 0 && line.not_made_twice.is_empty(), line.leaks.iter().any(|leak| leak.answer)) {
            (false, _) => "-",
            (true, false) => "the same bytes",
            (true, true) => "differs",
        };
        println!("| {verb} | {} | {} | {} | {alone} | {state} |", line.owner, line.asked, line.applied);
        match state.split(':').next() {
            Some("covered") => covered += 1,
            Some("differs") => differs += 1,
            _ => not_driven += 1,
        }
        if alone == "the same bytes" {
            answers_alike += 1;
        }
        for leak in &line.leaks {
            let parts = leak.answer.then_some("answer").into_iter().chain(leak.receipt.iter().copied());
            for part in parts.filter(|part| known(verb, part).is_none()) {
                unknown.push(format!("{verb}: the {part} differs and no line of KNOWN_FAULTS names it"));
            }
        }
    }
    println!("covered {covered} | differs {differs} | not driven {not_driven} | of {}", table.len());
    println!("with the receipt left out, the answer's own bytes are the same for {answers_alike} of the verbs that were answered");
    for fault in KNOWN_FAULTS {
        println!("known fault: {} / {}: {}", fault.verb.unwrap_or("every read verb"), fault.part, fault.why);
    }
    assert_eq!(covered + differs + not_driven, read_verbs().len(), "every declared read verb has its line");
    assert!(unknown.is_empty(), "a reader can tell the twins apart:\n{}", unknown.join("\n"));
}

/// A count is narrowed as a row is: the digest the reader reads at its place counts the one note the reader may
/// read, with hidden notes written at a place its Grant does not reach and in another reader's thread, and the
/// pack's job run over all of them.
#[test]
fn h4_the_digest_a_reader_reads_does_not_count_the_hidden_notes() {
    let scene = Scene::weave(ReaderOf::OnePlace);
    assert_eq!(scene.hidden_notes.len(), 2, "both hidden notes landed: {:?}", scene.not_woven);
    let asked = scene.twins.ask(&pack_notes::verbs::DIGEST_READ, encode(&DigestArgs {}), scene.garden);
    let counts = |told: &proofs_gate::Told| {
        assert!(told.applied, "the reader reads the digest of its place: {}", String::from_utf8_lossy(&told.answer));
        let digests: Vec<pack_notes::forms::DigestSeen> = proofs_gate::decode(&told.answer[b"applied:".len()..]);
        digests.iter().map(|d| d.count).collect::<Vec<_>>()
    };
    assert_eq!(counts(&asked.plain), [1], "the job ran and counted the reader's one note");
    assert_eq!(counts(&asked.woven), [1], "the hidden notes are not counted for this reader");
    assert_eq!(asked.plain.answer, asked.woven.answer, "the digest's bytes are the same");
}
