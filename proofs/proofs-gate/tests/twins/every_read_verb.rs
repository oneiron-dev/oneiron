//! NI-1 and NI-12. Drive every declared read against a control with identical acts
//! and a twin with additional hidden acts. Compare the complete answer and receipt.

use core_checkin::AskId;
use core_checkin::port::{TypedQuestion, labels};
use core_gate::core_body::part_a::{memory, project, scope, setting};
use core_gate::core_body::part_b::{act_switch, checkin, grant, grant_pact_scoped, line, oauth, replica, replica_versions, vault};
use core_grant::{BindingId, Change, ChangeSet, EndMembership, Membership};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::{EntityId, TABLE_RECORD};
use core_pack_api::rows::scope::{Axis, Moment, Place, Window};
use core_pack_api::{ScopeRosterQuery, VerbDecl};
use core_people::PersonId;
use core_setting::SettingPlace;
use proofs_gate::plots::{KEY_WATER_DAYS, KIND_PLOT, plot_key};
use proofs_gate::scene::{ReaderOf, Scene};
use proofs_gate::{Asked, Difference, Told, encode, id, read_verbs, vault_place};
use proofs_harness::twin_vaults::Twins;
use proofs_test_client::forms::{DigestArgs, FindArgs, ListArgs};
use proofs_test_client::{keys::DEFAULT_COUNT, kinds::NOTE, verbs};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

type Inputs = Vec<Vec<u8>>;

fn forms<I: IntoIterator, T: Serialize>(items: I, form: impl Fn(I::Item) -> T) -> Inputs {
    items.into_iter().map(|item| encode(&form(item))).collect()
}

fn examples<T>(shared: T, hidden: Option<T>, missing: T) -> impl Iterator<Item = T> {
    [Some(shared), hidden, Some(missing)].into_iter().flatten()
}

fn previews(scene: &Scene) -> Inputs {
    let leave = |binding| Change::Leave(EndMembership { binding, keep: BTreeSet::new() });
    let bind = Membership {
        subject: Holder::person(scene.reader_person), circle: scene.hidden_circle,
        pin: None, expires: None, timed_release: false,
    };
    let changes = [
        ("preview leave reader", leave(scene.reader_binding)),
        ("preview leave hidden active", leave(scene.hidden_binding)),
        ("preview leave hidden expired", leave(scene.hidden_expired_binding)),
        ("preview leave unknown", leave(BindingId::of(&[b"no binding of the bench"]))),
        ("preview bind hidden circle", Change::Bind(bind)),
        ("preview confirm hidden binding", Change::Confirm(scene.hidden_binding)),
    ];
    forms(changes, |(tag, change)| ChangeSet { change_set_id: id(tag), authored_under: None, change })
}

// Declarations determine which verbs run. These are just input forms for verbs with arguments.
fn questions(scene: &Scene) -> BTreeMap<Name, Inputs> {
    use setting::{ItemKey, RowSlot, Slot};
    const KINDS: [Name; 2] = [core_memory::shapes::KIND_RECORD, NOTE];
    let keys = scene.twins.keys();
    let docs = || examples(
        *scene.document.as_ref().expect("the entity of the garden"),
        scene.hidden_document,
        EntityId::of(&[b"no document of the bench"]),
    );
    let projects = || examples(
        scene.project, scene.hidden_project, core_project::ProjectId(id("no project of the bench")),
    );
    let no_item = id("no item of the bench");
    let items = || [scene.line.0].into_iter().chain(scene.hidden_line.map(|l| l.0))
        .chain([Scene::cleared_item(), no_item]);
    let caps = forms(items(), |item| ItemKey { key: core_line::KEY_CAP, item });
    let missing = encode(&ItemKey { key: DEFAULT_COUNT, item: no_item });
    let places = [SettingPlace::Vault, SettingPlace::Item(no_item)].into_iter()
        .chain(projects().map(|p| SettingPlace::Project(p.0)));
    let mut slots = forms(places, |place| Slot { key: DEFAULT_COUNT, place });
    slots.extend(forms(items(), |item| Slot { key: core_line::KEY_CAP, place: SettingPlace::Item(item) }));
    let plots = ["garden bed", "cellar bed", "no plot of the bench"];
    let mut rows = forms(plots, |plot| RowSlot {
        key: KEY_WATER_DAYS, kind: KIND_PLOT, row: plot_key(plot), person: None,
    });
    let mut by_kind = Vec::new();
    for kind in KINDS {
        by_kind.extend(forms([0, 1], |limit| memory::KindSelection { kind: kind.clone(), limit }));
        rows.extend(forms(&keys, |row| RowSlot {
            key: DEFAULT_COUNT, kind: kind.clone(), row: row.clone(), person: None,
        }));
    }
    let mut lines = forms([scene.line].into_iter().chain(scene.hidden_line), |line| line::LineArgs { line });
    lines.push(encode(&id("no line of the bench")));

    let roster_ids = [scene.room].into_iter()
        .chain(scene.hidden_rosters.iter().map(|(_, room)| *room))
        .chain([id("no room of the bench")]);
    let windows = [Window::ALWAYS, Window { from: None, until: Some(Moment(1)) }];
    let rosters = roster_ids.flat_map(|of| forms(windows, |within| ScopeRosterQuery { of, within, labels: false }));
    let people = [scene.reader_person, scene.other_person, scene.owner, PersonId::of(&[b"no person of the bench"])];
    let no_ask = AskId::of(&[b"no ask of the bench"]);
    let own = examples(scene.own_ask, scene.hidden_ask, no_ask);
    let settled = [scene.settled_ask, scene.own_ask].into_iter().chain(scene.hidden_settled_ask).chain([no_ask]);
    let question = TypedQuestion {
        asks: labels::ASK_UP, about: id("a question of the bench"),
        context: vec![], labels: vec![labels::GO, labels::ASK],
    };

    let mut inputs = BTreeMap::from([
        (memory::READ_ROW, keys.iter().map(encode).collect()),
        (memory::READ_ERASE, keys.iter().map(encode).collect()),
        (memory::OWNER_ACCESS, forms([None].into_iter().chain(keys.iter().map(Some)), |key| key)),
        (memory::READ_BY_KIND, by_kind),
        (memory::READ_BY_PLACE, forms([0, 1], |limit| memory::TableSelection { table: TABLE_RECORD, limit })),
        (memory::READ_BY_TIME, forms([0, 1], |limit| memory::TimeSelection {
            table: TABLE_RECORD, written: Window::ALWAYS, limit,
        })),
        (memory::READ_DOCUMENT, docs().map(|entity| encode(&entity)).collect()),
        (memory::READ_DOCUMENT_AT, forms(docs(), |entity| memory::DocumentAt {
            document: DocumentId::head(entity), at: None,
        })),
        (memory::SEARCH, forms(["seeds", "cellar", "sealed"], |words| memory::SearchQuery {
            words: Some(words.into()), vector: None, tables: vec![TABLE_RECORD], limit: 0, inside: Vec::new(),
        })),
        (setting::READ, vec![encode(&DEFAULT_COUNT)]),
        (setting::READ_ITEM, caps.into_iter().chain([missing]).collect()),
        (setting::READ_SLOT, slots),
        (setting::READ_AT_ROW, rows),
        (setting::LIST_ITEM, items().map(|item| encode(&item)).collect()),
        (line::READ, lines),
        (line::SPEND, forms(items(), |item| line::SpendAsk {
            line: core_line::LineId(item), from: Moment(0), to: Moment(1), under: None, after: None, size: 1,
        })),
        (verbs::LIST, forms([None, Some(1)], |count| ListArgs { count })),
        (verbs::FIND, forms(["seeds", "cellar"], |words| FindArgs { words: words.into(), count: None })),
        (verbs::DIGEST_READ, vec![encode(&DigestArgs {})]),
        (core_pack_api::READ_ROSTER, rosters.collect()),
        (grant_pact_scoped::PACT_SCOPED, vec![encode(&core_grant::PactId::of(&[b"no pact of the bench"]))]),
        (grant::BADGES, forms(people, Holder::person)),
        (grant::PREVIEW, previews(scene)),
        (oauth::STATUS, forms([None, Some("no ticket of the bench".to_owned())], |ticket| oauth::Probe { ticket })),
        (vault::RECEIPTS, forms([u64::MAX, 1], |to| vault::ReceiptsAsk {
            from: Moment(0), to: Moment(to), after: None,
        })),
        (checkin::OWN_ASK_STATE, own.map(|ask| encode(&ask)).collect()),
        (checkin::SETTLED_ASK, forms(settled, |ask| checkin::SettledAskArgs { ask })),
        (checkin::DECIDE, forms([None, Some(900)], |sure_at_permille| checkin::DecideArgs {
            question: question.clone(), sure_at_permille,
        })),
        (act_switch::WHO_MAY, forms([None, Some(scope::ADD_TO_ROOM)], |verb| act_switch::WhoMayArgs { verb })),
        (replica::THIN_INDEX, forms([None, Some(core_memory::KIND_CONTACT)], |kind| replica::ThinIndexArgs { kind })),
        (replica_versions::VERSIONS_BESIDE, forms(
            [None].into_iter().chain(keys.into_iter().chain([plot_key("no plot of the bench")]).map(Some)),
            |row| replica_versions::VersionsBesideArgs { row },
        )),
        (core_pack_api::AGENTS_BROUGHT, vec![proofs_test_client::declaration().encode()]),
    ]);
    for verb in [
        project::DRAFT_REVISION, project::READ_PARENT_CHAIN, project::READ_SEATS,
        project::READ_CHILDREN, project::READ, project::READ_GOAL_SPEC,
    ] {
        inputs.insert(verb, projects().map(|project| encode(&project)).collect());
    }
    inputs
}

fn places(scene: &Scene, verb: &Name, nth: usize) -> Vec<Place> {
    let mut places = vec![scene.garden];
    if nth == 0 {
        places.extend([vault_place(), scene.cellar]);
    }
    // Slots only reach their body at a whole world or inside a known project.
    if *verb == setting::READ_SLOT {
        let project = Place { project: Axis::One(scene.project.0), ..scene.garden };
        places.extend([Scene::own_world(), project]);
    }
    places
}

fn words(told: &Told) -> String {
    String::from_utf8_lossy(&told.answer).chars().take(120).collect()
}

#[derive(Default)]
struct Line {
    asked: usize,
    applied: usize,
    refusals: BTreeSet<String>,
    controls: BTreeSet<String>,
    leaks: BTreeSet<Difference>,
    details: Vec<String>,
    missing: bool,
}

impl Line {
    fn record(&mut self, nth: usize, asked: Asked) {
        self.asked += 1;
        if asked.plain.applied {
            self.applied += 1;
        } else {
            let answer = String::from_utf8_lossy(&asked.plain.answer);
            self.refusals.insert(answer.split(':').nth(1).unwrap_or("a held act").into());
        }
        if let Some(apart) = asked.not_made_twice() {
            self.controls.insert(apart.to_string());
        }
        if let Some(leak) = asked.leak() {
            self.leaks.insert(leak);
            let (plain, woven) = (words(&asked.plain), words(&asked.woven));
            self.details.push(format!("question {nth}: the plain vault answers `{plain}`, the woven one `{woven}`"));
        }
    }

    fn add(&mut self, other: Line) {
        self.asked += other.asked;
        self.applied += other.applied;
        self.refusals.extend(other.refusals);
        self.controls.extend(other.controls);
        self.leaks.extend(other.leaks);
        self.details.extend(other.details);
        self.missing |= other.missing;
    }
}

fn ask(reader: ReaderOf, verbs: &[(Name, VerbDecl)]) -> (Vec<Line>, Vec<String>, Vec<String>) {
    let scene = Scene::weave(reader);
    let (plain, woven) = scene.twins.commit_numbers();
    assert!(woven > plain, "the hidden acts are commits of the woven twin only: {plain} against {woven}");
    // Only the band and window cannot be woven. A refused fixture would make the comparison vacuous.
    assert_eq!(scene.not_woven.len(), 2, "hidden acts that did not land: {:?}", scene.not_woven);
    let one = reader == ReaderOf::OnePlace;
    assert_eq!((scene.hidden.len(), scene.hidden_notes.len()), if one { (4, 2) } else { (1, 0) });
    assert_eq!(scene.hidden_line.is_some(), one);
    assert_eq!(scene.hidden_project.is_some(), one);
    assert_eq!(scene.hidden_cap, one);
    assert_eq!(scene.hidden_document.is_some(), one);
    assert_eq!(scene.hidden_settled_ask.is_some(), one);
    assert_eq!(scene.hidden_rosters.len(), 2);

    let mut inputs = questions(&scene);
    let mut lines = Vec::new();
    for (_, decl) in verbs {
        let questions = if decl.input.as_str().ends_with(".nothing") {
            vec![Vec::new()]
        } else {
            inputs.remove(&decl.name).unwrap_or_default()
        };
        let mut line = Line { missing: questions.is_empty(), ..Line::default() };
        for (nth, question) in questions.into_iter().enumerate() {
            for place in places(&scene, &decl.name, nth) {
                line.record(nth, scene.twins.ask(&decl.name, question.clone(), place));
            }
        }
        lines.push(line);
    }
    let reach = if one { "one place" } else { "every world" };
    let name = |what: &str| format!("for the reader of {reach}: {what}");
    let hidden = scene.hidden.iter().map(|(what, _)| *what)
        .chain(scene.hidden_notes.iter().copied()).chain(scene.hidden_rosters.iter().map(|(what, _)| *what));
    (lines, hidden.map(name).collect(), scene.not_woven.iter().map(|why| name(why)).collect())
}

#[test]
fn h4_every_read_verb_answers_the_same_bytes_in_twin_vaults() {
    let verbs = read_verbs();
    let ((one, mut hidden, mut missing), (every, extra, rest)) = std::thread::scope(|s| {
        let first = s.spawn(|| ask(ReaderOf::OnePlace, &verbs));
        let every = ask(ReaderOf::EveryWorld, &verbs);
        (first.join().expect("the reader of one place asked"), every)
    });
    assert_eq!(one.len(), verbs.len(), "every declared read verb has its line");
    assert_eq!(every.len(), verbs.len(), "every declared read verb has its line");
    hidden.extend(extra);
    missing.extend(rest);
    println!("\nTWIN VAULTS OVER THE REAL GATE: every declared read verb ({} verbs, two readers)", verbs.len());
    println!("hidden rows woven in: {}", hidden.join("; "));
    println!("hidden acts not made: {}", missing.join("; "));
    println!("| verb | declared by | questions asked | answered | the answer without its receipt | state |");
    println!("|---|---|---|---|---|---|");

    let mut failures = Vec::new();
    let mut differs = 0;
    for ((owner, decl), (mut line, other)) in verbs.iter().zip(one.into_iter().zip(every)) {
        let verb = &decl.name;
        line.add(other);
        let problem = if line.missing {
            Some(format!("not driven: no question is written for its input form {}", decl.input))
        } else if !line.controls.is_empty() {
            let what = Vec::from_iter(line.controls).join("; ");
            Some(format!("not driven: two vaults with the same acts do not answer alike ({what})"))
        } else if !line.leaks.is_empty() {
            differs += 1;
            let what = line.leaks.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
            Some(format!("differs: {what}"))
        } else if line.applied == 0 {
            let words = Vec::from_iter(line.refusals).join(", ");
            Some(format!("not driven: no reader of the bench gets an answer, every question ends in {words}"))
        } else {
            None
        };
        let alone = match (line.applied > 0, line.leaks.iter().any(|leak| leak.answer)) {
            (false, _) => "-",
            (true, false) => "the same bytes",
            (true, true) => "differs",
        };
        let state = problem.as_deref().unwrap_or("covered");
        println!("| {verb} | {owner} | {} | {} | {alone} | {state} |", line.asked, line.applied);
        if problem.is_some() {
            failures.push(format!("{verb}: {state}\n  {}", line.details.join("\n  ")));
        }
    }
    let covered = verbs.len() - failures.len();
    let not_driven = failures.len() - differs;
    println!("covered {covered} | differs {differs} | not driven {not_driven} | of {}", verbs.len());
    assert!(failures.is_empty(), "read verbs the twin vaults do not cover:\n{}", failures.join("\n"));
}
