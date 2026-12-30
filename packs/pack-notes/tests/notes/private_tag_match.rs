//! A writer finds their own locked notes by the private tags on them, and the shared search holds none of it.

use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use crate::laboratory::*;
use pack_notes::forms::{CreateArgs, FindArgs, NoteFound};
use pack_notes::verbs;

fn tagged(title: &str, text: &str, tags: &[&str]) -> CreateArgs {
    let tags = tags.iter().map(|tag| tag.to_string()).collect();
    CreateArgs {
        tags,
        ..locked("diary", title, text)
    }
}

#[test]
fn a_locked_note_matches_the_whole_lowercased_word_in_search_and_excerpt() {
    let mut n = Notes::open();
    let bea = n.member("Bea");
    let text = format!("{} ΦΩΣ", "night ".repeat(120));
    let id = n.write(Some(bea), &locked("diary", "Evening", &text));
    let args = FindArgs { words: "φως".into(), kind: Some("diary".into()), count: None };
    let hits: Vec<NoteFound> = n.call(Some(bea), verbs::FIND, &args);
    assert!(hits.iter().any(|hit| hit.note.note == id && hit.excerpt.contains("ΦΩΣ")));
}

#[test]
fn private_tag_match() {
    let mut n = Notes::open();
    let (bea, cal) = (n.member("Bea"), n.member("Cal"));
    let shared = n.write(Some(cal), &note("observation", "Garden", "Saffron blooms"));
    let evening = tagged("Evening", "Moonrise", &["saffron", "Wild-IRIS"]);
    let best = n.write(Some(bea), &evening);
    assert_eq!(n.found(Some(bea), "iris"), [best]);
    assert!(n.found(Some(cal), "iris").is_empty());
    let mixed = n.found(Some(bea), "saffron");
    assert!(mixed.len() == 2 && mixed.contains(&best) && mixed.contains(&shared));

    // Even the writer's own view of the shared index does not find her diary.
    let holder = Holder::person(bea.person);
    n.v.give(holder, None, &[powers::READ], Reach::At(home()));
    for (word, hits) in [("saffron", 1), ("iris", 0), ("evening", 0), ("moonrise", 0)] {
        let query = SearchQuery {
            words: Some(word.into()),
            vector: None,
            tables: Vec::new(),
            limit: 0,
            inside: Vec::new(),
        };
        let found: Vec<SearchHit> = n.call(Some(bea), SEARCH, &query);
        assert_eq!(found.len(), hits, "{word}");
        assert!(found.iter().all(|hit| hit.key == key(shared)));
    }

    // Best first by the words matched, then the newest, then the id: two are written at one moment.
    let before = n.v.now();
    let one = n.write(Some(bea), &tagged("Iris", "Iris", &["iris", "blue iris"]));
    n.v.machine.at(before);
    let two = n.write(Some(bea), &tagged("Sketch", "Leaves", &["saffron"]));
    let newest = n.write(Some(bea), &tagged("Today", "Rain", &["iris"]));
    for (count, shown) in [(None, 4), (Some(3), 3)] {
        let (words, kind) = ("iris saffron iris".into(), Some("diary".into()));
        let args = FindArgs { words, kind, count };
        let hits: Vec<NoteFound> = n.call(Some(bea), verbs::FIND, &args);
        let hits: Vec<(Id, f32)> = hits
            .iter()
            .map(|hit| (hit.note.note, hit.score as f32))
            .collect();
        let all = [
            (best, 1.0),
            (newest, 0.5),
            (one.min(two), 0.5),
            (one.max(two), 0.5),
        ];
        assert_eq!(hits, all[..shown]);
    }
}
