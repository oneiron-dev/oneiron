//! The sentences of the pack's gate (the brief, section 6), one test per sentence, named as the sentence.

use crate::set_up::{a_note, create, elsewhere, home, register_brief, vault};
use pack_notes::forms::{BriefView, FindArgs, ListArgs, NoteFound, NoteNamed, NoteSeen, NoteState, Status};
use pack_notes::{verbs, words};
use proofs_host::refused;

fn find(words: &str) -> FindArgs {
    FindArgs { words: words.into(), kind: None, count: None }
}

/// Sentence 1.
#[test]
fn notes_create_writes_one_note_with_its_text_as_the_first_version_of_its_document_and_notes_find_finds_it_by_a_word_of_its_body_and_a_second_and_a_third_note_in_the_same_place_land_too() {
    let mut vault = vault();
    let first = create(&mut vault, "observation", "Garden", "the heirloom tomatoes ripen in august", home());
    let view: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note: first }, home());
    assert_eq!((view.text.as_str(), view.note.title.as_str(), view.note.kind.as_str(), view.note.status), ("the heirloom tomatoes ripen in august", "Garden", "observation", Status::Active));
    let found: Vec<NoteFound> = vault.owner(verbs::FIND, &find("heirloom"), home());
    assert_eq!(found.iter().map(|f| f.note.note).collect::<Vec<_>>(), vec![first], "found by a word of its body");
    let second = create(&mut vault, "observation", "Garden", "the beans climb the fence", home());
    let third = create(&mut vault, "research", "Soil", "compost warms the beds", home());
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.iter().map(|n| n.note).collect::<Vec<_>>(), vec![third, second, first], "three notes in one place, the newest first; two carry one title");
    let beans: Vec<NoteFound> = vault.owner(verbs::FIND, &find("beans"), home());
    assert_eq!(beans.iter().map(|f| f.note.note).collect::<Vec<_>>(), vec![second]);
    let unknown = refused(vault.owner_answer(verbs::CREATE, &a_note("brief", "Plan", "a brief before its kind is registered"), home()));
    assert_eq!(unknown.word, words::KIND_UNKNOWN, "{unknown}");
    register_brief(&mut vault, home());
    let brief = create(&mut vault, "brief", "Plan", "a brief of the registered kind", home());
    let briefs: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs { kind: Some("brief".into()), ..ListArgs::default() }, home());
    assert_eq!(briefs.iter().map(|n| n.note).collect::<Vec<_>>(), vec![brief]);
}

/// Sentence 7.
#[test]
fn a_second_reader_who_may_not_see_the_notes_place_gets_nothing_from_notes_list_notes_find_and_notes_brief_view_and_a_note_with_no_usable_placement_matches_no_selection() {
    let mut vault = vault();
    let note = create(&mut vault, "observation", "Garden", "the heirloom tomatoes ripen in august", home());
    // In the same place without the power: refused by the Gate before the body runs.
    let guest = vault.let_in("Gil", None);
    for verb in [verbs::LIST, verbs::FIND, verbs::BRIEF_VIEW] {
        let no_power = refused(vault.call_as(&guest.key, verb.clone(), &NoteNamed { note }, home()));
        assert_eq!(no_power.word.as_str(), "grant.missing_power", "{verb}: {no_power}");
    }
    // In another place with the power: the view gives her no row of the first place.
    let away = vault.let_in("Ada", Some(elsewhere()));
    let listed: Vec<NoteSeen> = proofs_host::decode(&proofs_host::done(vault.call_as(&away.key, verbs::LIST, &ListArgs::default(), elsewhere()), &verbs::LIST).0);
    assert!(listed.is_empty(), "{listed:?}");
    let found: Vec<NoteFound> = proofs_host::decode(&proofs_host::done(vault.call_as(&away.key, verbs::FIND, &find("heirloom"), elsewhere()), &verbs::FIND).0);
    assert!(found.is_empty(), "{found:?}");
    let not_there = refused(vault.call_as(&away.key, verbs::BRIEF_VIEW, &NoteNamed { note }, elsewhere()));
    assert_eq!(not_there.word, words::NO_SUCH_NOTE, "a note out of reach is one that is not there: {not_there}");
    // The Owner himself, asking at a place the note does not sit in: no selection matches it.
    let elsewhere_listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), elsewhere());
    assert!(elsewhere_listed.is_empty(), "{elsewhere_listed:?}");
    let by_owner = refused(vault.owner_answer(verbs::BRIEF_VIEW, &NoteNamed { note }, elsewhere()));
    assert_eq!(by_owner.word, words::NO_SUCH_NOTE, "{by_owner}");
    // And she sees it where she is a member with the power.
    let here = vault.let_in("Bea", Some(home()));
    let seen: Vec<NoteSeen> = proofs_host::decode(&proofs_host::done(vault.call_as(&here.key, verbs::LIST, &ListArgs::default(), home()), &verbs::LIST).0);
    assert_eq!(seen.iter().map(|n| n.note).collect::<Vec<_>>(), vec![note], "the check can see the note: a member of its place is given it");
}

#[test]
fn an_archived_note_is_out_of_the_lists_and_the_search_and_back_after_notes_restore_and_a_seal_is_set_once() {
    let mut vault = vault();
    let note = create(&mut vault, "handoff", "Shift", "water the seedlings before noon", home());
    let sealed: NoteState = vault.owner(verbs::SEAL, &NoteNamed { note }, home());
    assert_eq!(sealed.status, Status::Sealed);
    let again: NoteState = vault.owner(verbs::SEAL, &NoteNamed { note }, home());
    assert_eq!(again.status, Status::Sealed, "sealing a sealed note keeps the first seal");
    let archived: NoteState = vault.owner(verbs::ARCHIVE, &NoteNamed { note }, home());
    assert_eq!(archived.status, Status::Archived);
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    let found: Vec<NoteFound> = vault.owner(verbs::FIND, &find("seedlings"), home());
    assert!(listed.is_empty() && found.is_empty(), "an archived note is in no list and no search: {listed:?} {found:?}");
    let view: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note }, home());
    assert_eq!((view.note.status, view.text.as_str()), (Status::Archived, "water the seedlings before noon"), "it is still read by its id");
    let restored: NoteState = vault.owner(verbs::RESTORE, &NoteNamed { note }, home());
    assert_eq!(restored.status, Status::Sealed, "the seal stands through the archive");
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.iter().map(|n| (n.note, n.status)).collect::<Vec<_>>(), vec![(note, Status::Sealed)]);
}
