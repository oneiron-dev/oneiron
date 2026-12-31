//! The twin-vault test over every read verb (design chapter 6, "The one test: twin vaults"; NI-1 and NI-12).
//!
//! The verbs are not listed here: they are every verb the core's own declaration and the notes pack's declaration
//! give the class "read" (`proofs_gate::read_verbs`). For each, two readers ask in three vaults that started as one:
//! `plain`, its `control` with the same acts, and `woven` with acts the reader may not read. The test prints one
//! table; `cargo test -p proofs-gate --test twins every_read_verb -- --nocapture` shows it.
//!
//! A verb is covered when a reader of the bench got an answer and every question ended in the same bytes in the
//! three vaults: the answer, the refusal and the receipt. Anything else fails the test: no difference is excused.
//! A verb that takes an id is asked about a thing every twin holds, a thing only the woven twin holds at a place
//! the reader's Grant does not reach, and an id nothing has.

use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SearchQuery, TableSelection, TimeSelection};
use core_gate::core_body::part_a::project as project_verbs;
use core_gate::core_body::part_a::setting::{self as setting_verbs, ItemKey, RowSlot, Slot};
use core_gate::core_body::part_b::act_switch::{self as act_switch_verbs, WhoMayArgs};
use core_gate::core_body::part_b::checkin;
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::core_body::part_b::line::{self as line_verbs, LineArgs};
use core_gate::core_body::part_b::oauth;
use core_grant::{BindingId, Change, ChangeSet, EndMembership, Membership};
use core_pack_api::decls::grant::Holder;
use core_people::PersonId;
use core_gate::core_body::part_b::replica::{self as replica_verbs, ThinIndexArgs};
use core_gate::core_body::part_b::replica_versions::{self as versions_verbs, VersionsBesideArgs};
use core_gate::core_body::part_b::vault as vault_verbs;
use core_pack_api::VerbDecl;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, TABLE_RECORD};
use core_pack_api::rows::scope::{Axis, Place, Window};
use core_setting::SettingPlace;
use proofs_test_client::forms::{DigestArgs, FindArgs, ListArgs};
use proofs_gate::scene::{ReaderOf, Scene};
use proofs_gate::{Difference, encode, id, read_verbs, vault_place};
use proofs_harness::twin_vaults::Twins;
use std::collections::{BTreeMap, BTreeSet};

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
    } else if *name == memory_verbs::OWNER_ACCESS {
        // The Owner's access log (PERSONBAND-OWNER-READ): whole, and of each row of the bench, the hidden ones too.
        std::iter::once(encode(&None::<core_pack_api::rows::store::RowKey>)).chain(keys.iter().map(|key| encode(&Some(key.clone())))).collect()
    } else if *name == memory_verbs::READ_BY_KIND {
        [core_memory_kind(), proofs_test_client::kinds::NOTE].into_iter().flat_map(|kind| [0, 1].map(|limit| encode(&KindSelection { kind: kind.clone(), limit }))).collect()
    } else if *name == memory_verbs::READ_BY_PLACE {
        [0, 1].map(|limit| encode(&TableSelection { table: TABLE_RECORD, limit })).to_vec()
    } else if *name == memory_verbs::READ_BY_TIME {
        [0, 1].map(|limit| encode(&TimeSelection { table: TABLE_RECORD, written: Window::ALWAYS, limit })).to_vec()
    } else if *name == memory_verbs::READ_DOCUMENT {
        // The entity of the garden, the entity of the cellar that only the woven vault holds, and an id no entity has.
        scene.document.clone().ok().into_iter().chain(scene.hidden_document).chain([EntityId::of(&[b"no document of the bench"])]).map(|entity| encode(&entity)).collect()
    } else if *name == memory_verbs::READ_DOCUMENT_AT {
        // The same three entities as `memory.read_document`, each read at its head as it stands.
        scene.document.clone().ok().into_iter().chain(scene.hidden_document).chain([EntityId::of(&[b"no document of the bench"])]).map(|entity| encode(&memory_verbs::DocumentAt { document: core_pack_api::document::DocumentId::head(entity), at: None })).collect()
    } else if *name == memory_verbs::SEARCH {
        ["seeds", "cellar", "sealed"].map(|words| encode(&SearchQuery { words: Some(words.into()), vector: None, tables: vec![TABLE_RECORD], limit: 0, inside: Vec::new() })).to_vec()
    } else if *name == setting_verbs::READ {
        vec![encode(&proofs_test_client::keys::DEFAULT_COUNT)]
    } else if *name == setting_verbs::READ_ITEM {
        // The cap of the garden's line, the cap of the cellar's line that only the woven vault holds, and no item's.
        items(scene).into_iter().map(|item| encode(&ItemKey { key: core_line::KEY_CAP, item })).chain([encode(&ItemKey { key: proofs_test_client::keys::DEFAULT_COUNT, item: id("no item of the bench") })]).collect()
    } else if *name == setting_verbs::READ_SLOT {
        // The count's slot at the vault, at no item (the key takes no value there), at the garden's
        // project, at the project that only the woven vault holds and at no project. Then the cap's
        // slot at each item of the bench, the hidden ones too.
        let projects = [scene.project]
            .into_iter()
            .chain(scene.hidden_project)
            .map(|project| SettingPlace::Project(project.0))
            .chain([SettingPlace::Project(id("no project of the bench"))]);
        let counts = [
            SettingPlace::Vault,
            SettingPlace::Item(id("no item of the bench")),
        ]
        .into_iter()
        .chain(projects)
        .map(|place| (proofs_test_client::keys::DEFAULT_COUNT, place));
        let caps = items(scene)
            .into_iter()
            .map(|item| (core_line::KEY_CAP, SettingPlace::Item(item)));
        counts
            .chain(caps)
            .map(|(key, place)| encode(&Slot { key, place }))
            .collect()
    } else if *name == setting_verbs::READ_AT_ROW {
        // The plots pack's key at the garden's plot, at the cellar's plot that only the woven vault holds, and at
        // no plot; then a key at each row of the bench, the hidden ones too, under each kind. A row the reader is
        // not shown answers as no row does.
        use proofs_gate::plots::{KEY_WATER_DAYS, KIND_PLOT, plot_key};
        let plots = ["garden bed", "cellar bed", "no plot of the bench"].map(|plot| encode(&RowSlot { key: KEY_WATER_DAYS, kind: KIND_PLOT, row: plot_key(plot), person: None }));
        let at = |kind: &Name| keys.iter().map(|row| encode(&RowSlot { key: proofs_test_client::keys::DEFAULT_COUNT, kind: kind.clone(), row: row.clone(), person: None })).collect::<Vec<_>>();
        plots.into_iter().chain([core_memory_kind(), proofs_test_client::kinds::NOTE].iter().flat_map(at)).collect()
    } else if *name == setting_verbs::LIST_ITEM {
        items(scene).iter().map(encode).collect()
    } else if *name == line_verbs::READ {
        // The line of the garden, the line of the cellar that only the woven vault holds, and an id no line has.
        let hidden = scene.hidden_line.map(|line| encode(&LineArgs { line }));
        [encode(&LineArgs { line: scene.line })].into_iter().chain(hidden).chain([encode(&id("no line of the bench"))]).collect()
    } else if *name == line_verbs::SPEND {
        use core_pack_api::rows::scope::Moment;
        items(scene)
            .into_iter()
            .map(|item| {
                encode(&line_verbs::SpendAsk {
                    line: core_line::LineId(item),
                    from: Moment(0),
                    to: Moment(1),
                    under: None,
                    after: None,
                    size: 1,
                })
            })
            .collect()
    } else if [
        project_verbs::DRAFT_REVISION,
        project_verbs::READ_PARENT_CHAIN,
        project_verbs::READ_SEATS,
        project_verbs::READ_CHILDREN,
        project_verbs::READ,
        project_verbs::READ_GOAL_SPEC,
    ]
    .contains(name) {
        // The project of the garden's world, the project that only the woven vault holds, and an id no project has.
        [encode(&scene.project)].into_iter().chain(scene.hidden_project.map(|project| encode(&project))).chain([encode(&id("no project of the bench"))]).collect()
    } else if *name == proofs_test_client::verbs::LIST {
        [None, Some(1)].map(|count| encode(&ListArgs { count })).to_vec()
    } else if *name == proofs_test_client::verbs::FIND {
        ["seeds", "cellar"].map(|words| encode(&FindArgs { words: words.into(), count: None })).to_vec()
    } else if *name == proofs_test_client::verbs::DIGEST_READ {
        vec![encode(&DigestArgs {})]
    } else if *name == core_pack_api::READ_ROSTER {
        // The garden's room the reader is in, the private thread of it and the cellar's room that only the woven twin
        // holds, and an id no roster has; each over the whole history and over a past stretch.
        roster_ids(scene).into_iter().flat_map(|of| [Window::ALWAYS, Window { from: None, until: Some(core_pack_api::rows::scope::Moment(1)) }].map(|within| encode(&core_pack_api::ScopeRosterQuery { of, within, labels: false }))).collect()
    } else if *name == core_gate::core_body::part_b::grant_pact_scoped::PACT_SCOPED {
        [encode(&core_grant::PactId::of(&[b"no pact of the bench"]))].into()
    } else if *name == grant_verbs::BADGES {
        [
            scene.reader_person,
            scene.other_person,
            scene.owner,
            PersonId::of(&[b"no person of the bench"]),
        ]
        .map(|person| encode(&Holder::person(person)))
        .to_vec()
    } else if *name == grant_verbs::PREVIEW {
        let leave = |binding: BindingId| {
            Change::Leave(EndMembership {
                binding,
                keep: BTreeSet::new(),
            })
        };
        [
            ("preview leave reader", leave(scene.reader_binding)),
            ("preview leave hidden active", leave(scene.hidden_binding)),
            (
                "preview leave hidden expired",
                leave(scene.hidden_expired_binding),
            ),
            (
                "preview leave unknown",
                leave(BindingId::of(&[b"no binding of the bench"])),
            ),
            (
                "preview bind hidden circle",
                Change::Bind(Membership {
                    subject: Holder::person(scene.reader_person),
                    circle: scene.hidden_circle,
                    pin: None,
                    expires: None,
                    timed_release: false,
                }),
            ),
            (
                "preview confirm hidden binding",
                Change::Confirm(scene.hidden_binding),
            ),
        ]
        .into_iter()
        .map(|(tag, change)| {
            encode(&ChangeSet {
                change_set_id: id(tag),
                authored_under: None,
                change,
            })
        })
        .collect()
    } else if *name == oauth::STATUS {
        [None, Some("no ticket of the bench".to_owned())]
            .map(|ticket| encode(&oauth::Probe { ticket }))
            .to_vec()
    } else if *name == vault_verbs::RECEIPTS {
        // The Owner's list of receipts (no reader of the bench is the Owner): over the whole history and over a past
        // stretch.
        use core_pack_api::rows::scope::Moment;
        [(0, u64::MAX), (0, 1)].map(|(from, to)| encode(&vault_verbs::ReceiptsAsk { from: Moment(from), to: Moment(to), after: None })).to_vec()
    } else if *name == core_gate::core_body::part_b::checkin::OWN_ASK_STATE {
        // The reader's own held ask in every twin, the Owner's hidden erase ask in the woven twin only, and an id no ask has.
        [scene.own_ask].into_iter().chain(scene.hidden_ask).chain([core_checkin::AskId::of(&[b"no ask of the bench"])]).map(|ask| encode(&ask)).collect()
    } else if *name == checkin::SETTLED_ASK {
        // The settled ask of the garden, the reader's own ask that still waits, the settled ask of the cellar that only
        // the woven vault holds, and an id no ask has: the reader is told of the first, and of the others as of no ask.
        [scene.settled_ask, scene.own_ask]
            .into_iter()
            .chain(scene.hidden_settled_ask)
            .chain([core_checkin::AskId::of(&[b"no ask of the bench"])])
            .map(|ask| encode(&checkin::SettledAskArgs { ask }))
            .collect()
    } else if *name == checkin::DECIDE {
        // One question, at the core's own threshold and at one the caller names. No model fills the port of the bench,
        // so every twin answers that it is unsure.
        use core_checkin::port::{TypedQuestion, labels};
        let question = TypedQuestion {
            asks: labels::ASK_UP,
            about: id("a question of the bench"),
            context: vec![],
            labels: vec![labels::GO, labels::ASK],
        };
        [None, Some(900)]
            .map(|sure_at_permille| {
                encode(&checkin::DecideArgs {
                    question: question.clone(),
                    sure_at_permille,
                })
            })
            .to_vec()
    } else if *name == act_switch_verbs::WHO_MAY {
        // Every risky act at the place, then one of them alone: the reader is shown their own
        // standing, and of the roles only what their reach covers.
        [None, Some(core_gate::core_body::part_a::scope::ADD_TO_ROOM)]
            .map(|verb| encode(&WhoMayArgs { verb }))
            .to_vec()
    } else if *name == replica_verbs::THIN_INDEX {
        // What stands at the place, of every kind and then the contacts alone. The woven vault
        // holds a room, a private thread and a contact more: the reader is told of none of them.
        [None, Some(core_memory::KIND_CONTACT)]
            .map(|kind| encode(&ThinIndexArgs { kind }))
            .to_vec()
    } else if *name == versions_verbs::VERSIONS_BESIDE {
        // Every row with a version beside at the place, then each row of the bench alone, the
        // hidden ones too, and the key of a plot that no row has.
        let no_row = proofs_gate::plots::plot_key("no plot of the bench");
        let rows = keys.iter().cloned().chain([no_row]).map(Some);
        std::iter::once(None)
            .chain(rows)
            .map(|row| encode(&VersionsBesideArgs { row }))
            .collect()
    } else if *name == core_pack_api::AGENTS_BROUGHT {
        vec![proofs_test_client::declaration().encode()]
    } else {
        Vec::new()
    }
}

/// The rosters `scope.read_roster` is asked about: the garden's room, the woven rosters, and an id no roster has.
fn roster_ids(scene: &Scene) -> Vec<core_pack_api::base::fingerprint::Id> {
    [scene.room].into_iter().chain(scene.hidden_rosters.iter().map(|(_, of)| *of)).chain([id("no room of the bench")]).collect()
}

/// The items a value of a family key is asked at: the garden's line, the hidden line, the item
/// whose cap was cleared out of the reader's sight, and an id no item has.
fn items(scene: &Scene) -> Vec<core_pack_api::base::fingerprint::Id> {
    let hidden = scene.hidden_line.map(|line| line.0);
    let with_no_row = [Scene::cleared_item(), id("no item of the bench")];
    [scene.line.0]
        .into_iter()
        .chain(hidden)
        .chain(with_no_row)
        .collect()
}

/// Where `setting.read_slot` is asked besides the places of every verb. A slot is read only at a
/// place it belongs to: the vault's and an item's at a whole world, a project's inside the project.
/// Anywhere else every twin refuses it for the place, and a hidden slot is never put to the test.
/// It is not asked inside the project that only the woven vault holds: there the door itself,
/// before any body and for every verb, refuses a project the vault does not have.
fn places_of_a_slot(verb: &Name, scene: &Scene) -> Vec<Place> {
    if *verb != setting_verbs::READ_SLOT {
        return Vec::new();
    }
    let in_the_project = Place {
        project: Axis::One(scene.project.0),
        ..scene.garden
    };
    vec![Scene::own_world(), in_the_project]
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
    let hidden = (scene.hidden.len(), scene.hidden_notes.len(), scene.hidden_line.is_some(), scene.hidden_project.is_some(), scene.hidden_cap, scene.hidden_document.is_some());
    let one_place = reader_of == ReaderOf::OnePlace;
    assert_eq!(hidden, if one_place { (4, 2, true, true, true, true) } else { (1, 0, false, false, false, false) }, "the hidden rows, notes, line, project, cap and document of {reader_of:?}");
    assert_eq!(
        scene.hidden_settled_ask.is_some(),
        one_place,
        "the settled ask of the cellar of {reader_of:?}"
    );
    assert!(scene.document.is_ok(), "the entity of the garden: {:?}", scene.document);
    assert_eq!(scene.hidden_rosters.len(), 2, "the private thread with its member and the cellar's room of {reader_of:?}");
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
            for place in places
                .into_iter()
                .chain(places_of_a_slot(&decl.name, &scene))
            {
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
                if let Some(leak) = asked.leak() {
                    line.leaks.insert(leak);
                    let words = |told: &proofs_gate::Told| String::from_utf8_lossy(&told.answer).chars().take(120).collect::<String>();
                    line.told_apart.push(format!("question {nth}: the plain vault answers `{}`, the woven one `{}`", words(&asked.plain), words(&asked.woven)));
                }
            }
        }
        lines.insert(decl.name, line);
    }
    let name = |what: &str| format!("for the reader of {}: {what}", if reader_of == ReaderOf::OnePlace { "one place" } else { "every world" });
    let hidden = scene.hidden.iter().map(|(what, _)| *what).chain(scene.hidden_notes.iter().copied()).chain(scene.hidden_rosters.iter().map(|(what, _)| *what));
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
        let alone = match (line.applied > 0, line.leaks.iter().any(|leak| leak.answer)) {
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
        if state != "covered" {
            not_covered.push(format!("{verb}: {state}\n  {}", line.told_apart.join("\n  ")));
        }
    }
    println!("covered {covered} | differs {differs} | not driven {not_driven} | of {}", table.len());
    assert_eq!(table.len(), read_verbs().len(), "every declared read verb has its line");
    // Gate G1: every read verb is covered. A verb no reader got an answer from, two vaults with the same acts that
    // answer apart, and a reader who can tell the woven vault from the plain one all fail here; nothing is excused.
    assert!(not_covered.is_empty(), "read verbs the twin vaults do not cover:\n{}", not_covered.join("\n"));
}
