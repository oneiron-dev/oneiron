//! The twin-vault test over every read verb (design chapter 6, "The one test: twin vaults"; NI-1 and NI-12).
//!
//! The verbs are not listed here: they are every verb the core's own declaration and the notes pack's declaration
//! give the class "read" (`proofs_gate::read_verbs`). For each, two readers ask in three vaults that started as one:
//! `plain`, its `control` with the same acts, and `woven` with acts the reader may not read. The test prints one
//! table; `cargo test -p proofs-gate --test every_read_verb -- --nocapture` shows it.
//!
//! A verb is covered when a reader of the bench got an answer and every question ended in the same bytes in the
//! three vaults: the answer, the refusal and the receipt. Anything else fails the test, but for the lines of
//! [`KNOWN_FAULTS`]: each names one question of one verb and how each vault answers it today, and excuses nothing else.

use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SearchQuery, TableSelection, TimeSelection};
use core_gate::core_body::part_a::project as project_verbs;
use core_gate::core_body::part_a::setting::{self as setting_verbs, ItemKey};
use core_gate::core_body::part_b::line::{self as line_verbs, LineArgs};
use core_pack_api::VerbDecl;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, TABLE_RECORD};
use core_pack_api::rows::scope::Window;
use pack_notes::forms::{DigestArgs, FindArgs, ListArgs};
use proofs_gate::scene::{ReaderOf, Scene};
use proofs_gate::{Difference, encode, id, read_verbs, vault_place};
use proofs_harness::twin_vaults::Twins;
use std::collections::{BTreeMap, BTreeSet};

/// A difference that stands today, named exactly. Nothing else of its verb is excused.
struct KnownFault {
    verb: &'static str,
    /// Which question of the verb (its place in [`questions`]).
    question: usize,
    /// How the plain vault's answer starts, and the woven one's.
    plain: &'static str,
    woven: &'static str,
    why: &'static str,
}

const LINE: &str = "NI-1: a body of the core is handed the whole view (core-gate-read, view.rs, `gives`: `BodyOf::Core => true`), and the body of line.read (core-gate-bodies, core_body/line.rs, `read_line`) reads the line by its id without asking whether the caller's Grant reaches the line's place; a holder of the billing power at one place reads a line of another world";
const PROJECT: &str = "NI-1: the bodies of the three project reads (core-gate-bodies, core_body/project.rs) read a project by its id from the whole view a body of the core is handed (core-gate-read, view.rs, `gives`), without asking whether the caller's Grant reaches the project's place; a reader of one thread of one world reads the seats, the next revision and the parents of a project of another world";

// Question 1 of each is the line, or the project, that only the woven vault holds. `applied:\0` is an answer of
// "nothing" and `applied:\x01` an answer of "something" (the first byte of an optional value in its stored form).
const KNOWN_FAULTS: &[KnownFault] = &[
    KnownFault { verb: "line.read", question: 1, plain: "refused:gate.row_missing", woven: "applied:", why: LINE },
    KnownFault { verb: "project.draft_revision", question: 1, plain: "refused:project.unknown_project", woven: "applied:", why: PROJECT },
    KnownFault { verb: "project.read_parent_chain", question: 1, plain: "refused:project.unknown_project", woven: "applied:", why: PROJECT },
    KnownFault { verb: "project.read_seats", question: 1, plain: "applied:\0", woven: "applied:\x01", why: PROJECT },
];

fn known(verb: &Name, question: usize, asked: &proofs_gate::Asked) -> Option<&'static KnownFault> {
    let starts = |told: &proofs_gate::Told, with: &str| told.answer.starts_with(with.as_bytes());
    KNOWN_FAULTS.iter().find(|f| f.verb == verb.as_str() && f.question == question && starts(&asked.plain, f.plain) && starts(&asked.woven, f.woven))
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
    } else if *name == line_verbs::READ {
        // The line of the garden, the line of the cellar that only the woven vault holds, and an id no line has.
        let hidden = scene.hidden_line.map(|line| encode(&LineArgs { line }));
        [encode(&LineArgs { line: scene.line })].into_iter().chain(hidden).chain([encode(&id("no line of the bench"))]).collect()
    } else if [project_verbs::DRAFT_REVISION, project_verbs::READ_PARENT_CHAIN, project_verbs::READ_SEATS].contains(name) {
        // The project of the garden's world, the project that only the woven vault holds, and an id no project has.
        [encode(&scene.project)].into_iter().chain(scene.hidden_project.map(|project| encode(&project))).chain([encode(&id("no project of the bench"))]).collect()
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
    /// The lines of [`KNOWN_FAULTS`] met, by their reason.
    known_faults: BTreeSet<&'static str>,
    /// For each question whose answers a reader can tell apart: how each vault answered, in words.
    told_apart: Vec<String>,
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
        if !self.leaks.is_empty() {
            let what: Vec<String> = self.leaks.iter().map(Difference::to_string).collect();
            return format!("differs: {}", what.join("; "));
        }
        if !self.known_faults.is_empty() {
            return "differs (known fault): a reader gets a row its Grant does not reach".to_string();
        }
        if self.applied == 0 {
            let words: Vec<&str> = self.refused_with.iter().map(String::as_str).collect();
            return format!("not driven: no reader of the bench gets an answer, every question ends in {}", words.join(", "));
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
        self.told_apart.extend(other.told_apart);
        self.known_faults.extend(other.known_faults);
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
    // Every hidden act the bench means to make landed: a refused or held one would leave the twins alike and
    // the comparison empty. Only the two acts no verb can make yet stay unmade (a band, a window).
    assert_eq!(scene.not_woven.len(), 2, "hidden acts that did not land: {:?}", scene.not_woven);
    let hidden = (scene.hidden.len(), scene.hidden_notes.len(), scene.hidden_line.is_some(), scene.hidden_project.is_some());
    assert_eq!(hidden, if reader_of == ReaderOf::OnePlace { (3, 2, true, true) } else { (1, 0, false, false) }, "the hidden rows, notes, line and project of {reader_of:?}");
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
                }
                if let Some(fault) = asked.leak().and_then(|_| known(&decl.name, nth, &asked)) {
                    line.known_faults.insert(fault.why);
                } else if let Some(leak) = asked.leak() {
                    line.leaks.insert(leak);
                    let words = |told: &proofs_gate::Told| String::from_utf8_lossy(&told.answer).chars().take(120).collect::<String>();
                    line.told_apart.push(format!("question {nth}: the plain vault answers `{}`, the woven one `{}`", words(&asked.plain), words(&asked.woven)));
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
    let (mut covered, mut differs, mut not_driven) = (0, 0, 0);
    let mut not_covered = Vec::new();
    for (verb, line) in &table {
        let state = line.state();
        let alone = match (line.applied > 0, line.leaks.iter().any(|leak| leak.answer) || !line.known_faults.is_empty()) {
            (false, _) => "-",
            (true, false) => "the same bytes",
            (true, true) => "differs",
        };
        println!("| {verb} | {} | {} | {} | {alone} | {state} |", line.owner, line.asked, line.applied);
        match state.split(':').next() {
            Some("covered") => covered += 1,
            Some("differs") | Some("differs (known fault)") => differs += 1,
            _ => not_driven += 1,
        }
        if state != "covered" && line.known_faults.is_empty() {
            not_covered.push(format!("{verb}: {state}\n  {}", line.told_apart.join("\n  ")));
        }
    }
    println!("covered {covered} | differs {differs} | not driven {not_driven} | of {}", table.len());
    for fault in KNOWN_FAULTS {
        let stands = table.get(&Name::new(fault.verb)).is_some_and(|line| line.known_faults.contains(fault.why));
        println!("known fault, {}: {} / question {}: {}", if stands { "stands" } else { "no longer met: take its line out" }, fault.verb, fault.question, fault.why);
    }
    assert_eq!(table.len(), read_verbs().len(), "every declared read verb has its line");
    // Gate G1: every read verb is covered. A verb no reader got an answer from, two vaults with the same acts that
    // answer apart, and a reader who can tell the woven vault from the plain one all fail here, the known faults apart.
    assert!(not_covered.is_empty(), "read verbs the twin vaults do not cover:\n{}", not_covered.join("\n"));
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
