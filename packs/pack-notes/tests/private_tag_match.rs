//! A writer can find private tags without adding them to shared search.

use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_notes::forms::{CreateArgs, Created, FindArgs, NoteFound, Overrides};
use pack_notes::note_kinds::Level;
use pack_notes::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault};

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("notes.private_tag_match"), &[b"home"]))
}

fn write(vault: &mut Vault, who: &LetIn, kind: &str, title: &str, text: &str, tags: &[&str]) -> Id {
    let args = CreateArgs {
        kind: kind.into(),
        title: title.into(),
        text: text.into(),
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        about: Vec::new(),
        overrides: Overrides {
            level: (kind == "diary").then_some(Level::WriterOnly),
            ..Overrides::default()
        },
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    };
    let created: Created = vault.done_by(Some(who.key), verbs::CREATE, &args, home());
    created.note
}

fn find(
    vault: &mut Vault,
    who: &LetIn,
    words: &str,
    kind: Option<&str>,
    count: Option<u32>,
) -> Vec<NoteFound> {
    let args = FindArgs {
        words: words.into(),
        kind: kind.map(str::to_owned),
        count,
    };
    vault.done_by(Some(who.key), verbs::FIND, &args, home())
}

#[test]
fn private_tag_match() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    let bea = vault.let_in("Bea", Some(home()));
    let cal = vault.let_in("Cal", Some(home()));
    let shared = write(
        &mut vault,
        &cal,
        "observation",
        "Garden",
        "Saffron blooms",
        &[],
    );
    let best = write(
        &mut vault,
        &bea,
        "diary",
        "Evening",
        "Moonrise",
        &["saffron", "Wild-IRIS"],
    );

    let hers = find(&mut vault, &bea, "iris", None, None);
    assert_eq!(hers.len(), 1);
    assert_eq!((hers[0].note.note, hers[0].score), (best, 1.0));
    assert!(find(&mut vault, &cal, "iris", None, None).is_empty());
    assert!(find(&mut vault, &bea, "iris", Some("reflection"), None).is_empty());

    let mixed = find(&mut vault, &bea, "saffron", None, None);
    assert_eq!(mixed.len(), 2);
    assert!(mixed.iter().any(|hit| hit.note.note == best));
    assert!(mixed.iter().any(|hit| hit.note.note == shared));

    // Even the writer's own view of the shared index must not find her diary.
    vault.give(
        Holder::person(bea.person),
        None,
        &[powers::READ],
        Reach::At(home()),
    );
    let search = |vault: &mut Vault, word: &str| -> Vec<SearchHit> {
        let query = SearchQuery {
            words: Some(word.into()),
            vector: None,
            tables: vec![],
            limit: 0,
        };
        vault.done_by(Some(bea.key), SEARCH, &query, home())
    };
    let hits = search(&mut vault, "saffron");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].key, RowKey::by_id(TABLE_ENTITY, shared));
    for word in ["iris", "evening", "moonrise"] {
        assert!(search(&mut vault, word).is_empty(), "shared hit for {word}");
    }

    // Each call advances the test clock. Start two writes at the same instant for an ID tie-break.
    let before = vault.now();
    let repeated = write(
        &mut vault,
        &bea,
        "diary",
        "Iris",
        "Iris",
        &["iris", "blue iris"],
    );
    vault.machine.at(before);
    let tied = write(&mut vault, &bea, "diary", "Sketch", "Leaves", &["saffron"]);
    let newest = write(&mut vault, &bea, "diary", "Today", "Rain", &["iris"]);

    let ranked =
        |vault: &mut Vault, count| find(vault, &bea, "iris saffron iris", Some("diary"), count);
    let all = ranked(&mut vault, None);
    let scores: Vec<_> = all.iter().map(|hit| (hit.note.note, hit.score)).collect();
    assert_eq!(
        scores,
        [
            (best, 1.0),
            (newest, 0.5),
            (repeated.min(tied), 0.5),
            (repeated.max(tied), 0.5),
        ]
    );
    assert!(all[1].note.written > all[2].note.written);
    assert_eq!(all[2].note.written, all[3].note.written);
    assert!(all[3].note.written > all[0].note.written);
    assert_eq!(ranked(&mut vault, Some(3)), all[..3]);
}
