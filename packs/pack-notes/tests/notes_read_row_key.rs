//! Read answers carry each note's exact entity row key, and that key erases that note alone.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_notes::forms::names;
use pack_notes::forms::{
    BriefView, CreateArgs, Created, DiaryRead, DiaryReadArgs, FindArgs, ListArgs, NoteForReview,
    NoteFound, NoteNamed, NoteSeen, Overrides, ReviewNextArgs,
};
use pack_notes::note_kinds::Level;
use pack_notes::{body, declaration, verbs, words};
use proofs_host::{Build, LetIn, Vault};

const TEST: Purpose = Purpose::new("notes.read_row_key");

/// The pin of `declaration()` at VERSION 0.3.0, the line `declaration_pin` already holds.
const PIN: &str = "0.7.0 ed71149778401ecbc9df09987cdd2c87c35c48ff3bce11d381ead27bb7036dd5";

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

fn open_vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn note_args(kind: &str, title: &str, text: &str) -> CreateArgs {
    CreateArgs {
        kind: kind.into(),
        title: title.into(),
        text: text.into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides::default(),
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    }
}

fn create(vault: &mut Vault, kind: &str, title: &str, text: &str, place: Place) -> Id {
    let created: Created = vault.owner(verbs::CREATE, &note_args(kind, title, text), place);
    created.note
}

fn row_key(note: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, note)
}

fn listed(vault: &mut Vault, place: Place) -> Vec<NoteSeen> {
    vault.owner(verbs::LIST, &ListArgs::default(), place)
}

fn listed_by(vault: &mut Vault, who: &LetIn, place: Place) -> Vec<NoteSeen> {
    vault.done_by(Some(who.key), verbs::LIST, &ListArgs::default(), place)
}

fn found(vault: &mut Vault, words: &str, place: Place) -> Vec<NoteFound> {
    let args = FindArgs {
        words: words.into(),
        kind: None,
        count: None,
    };
    vault.owner(verbs::FIND, &args, place)
}

fn found_by(vault: &mut Vault, who: &LetIn, words: &str, place: Place) -> Vec<NoteFound> {
    let args = FindArgs {
        words: words.into(),
        kind: None,
        count: None,
    };
    vault.done_by(Some(who.key), verbs::FIND, &args, place)
}

fn assert_exact_keys(notes: &[NoteSeen]) {
    for note in notes {
        assert_eq!(
            note.key,
            row_key(note.note),
            "a listed note carries its entity row key"
        );
    }
}

fn ids_of(notes: &[NoteSeen]) -> Vec<Id> {
    let mut ids: Vec<Id> = notes.iter().map(|note| note.note).collect();
    ids.sort();
    ids
}

fn sorted(notes: &[Id]) -> Vec<Id> {
    let mut notes = notes.to_vec();
    notes.sort();
    notes
}

fn no_key_of(notes: &[NoteSeen], hidden: Id) {
    assert!(
        notes
            .iter()
            .all(|note| note.note != hidden && note.key != row_key(hidden)),
        "an invisible note's id and key are absent"
    );
}

fn no_found_key(found: &[NoteFound], hidden: Id) {
    assert!(
        found
            .iter()
            .all(|item| item.note.note != hidden && item.note.key != row_key(hidden)),
        "a find gives no key of an invisible note"
    );
}

/// List, find, brief view and review next each return the entity row key.
/// Handing the listed key to `memory.erase` removes that note and no other.
#[test]
fn a_read_returns_the_row_key_and_erasing_that_key_removes_that_note_and_leaves_the_other() {
    let mut vault = open_vault();
    let alpha = create(
        &mut vault,
        "observation",
        "Alpha",
        "alpha tomatoes in the glasshouse",
        home(),
    );
    let beta = create(
        &mut vault,
        "observation",
        "Beta",
        "beta beans on the south wall",
        home(),
    );

    let notes = listed(&mut vault, home());
    assert_exact_keys(&notes);
    assert_eq!(ids_of(&notes), sorted(&[alpha, beta]));
    let key = notes
        .iter()
        .find(|note| note.note == alpha)
        .expect("alpha is listed")
        .key
        .clone();
    assert_eq!(key, row_key(alpha));

    let by_find = found(&mut vault, "glasshouse", home());
    assert_eq!(by_find.len(), 1);
    assert_eq!(by_find[0].note.note, alpha);
    assert_eq!(by_find[0].note.key, key);
    let beta_found = found(&mut vault, "beans", home());
    assert_eq!(beta_found.len(), 1);
    assert_eq!(beta_found[0].note.key, row_key(beta));

    let alpha_view: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note: alpha }, home());
    assert_eq!(alpha_view.note.key, key);
    let beta_view: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note: beta }, home());
    assert_eq!(beta_view.note.key, row_key(beta));
    assert_eq!(beta_view.text, "beta beans on the south wall");

    let review: Vec<NoteForReview> =
        vault.owner(verbs::REVIEW_NEXT, &ReviewNextArgs::default(), home());
    for note in [alpha, beta] {
        let one = review
            .iter()
            .find(|item| item.note == note)
            .expect("a reviewable observation");
        assert_eq!(one.key, row_key(note));
    }
    assert_eq!(
        review
            .iter()
            .find(|item| item.note == alpha)
            .expect("alpha is owed")
            .key,
        key
    );

    vault.erase(&key, home());

    let after = listed(&mut vault, home());
    assert_exact_keys(&after);
    assert_eq!(ids_of(&after), vec![beta]);
    no_key_of(&after, alpha);
    let still: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note: beta }, home());
    assert_eq!(still.note.key, row_key(beta));
    assert_eq!(still.text, "beta beans on the south wall");
    let gone = proofs_host::refused(vault.owner_answer(
        verbs::BRIEF_VIEW,
        &NoteNamed { note: alpha },
        home(),
    ));
    assert_eq!(gone.word, words::NO_SUCH_NOTE);
    assert!(
        found(&mut vault, "glasshouse", home()).is_empty(),
        "the erased note is not found"
    );
    let beta_still = found(&mut vault, "beans", home());
    assert_eq!(beta_still.len(), 1);
    assert_eq!(beta_still[0].note.note, beta);
    assert_eq!(beta_still[0].note.key, row_key(beta));
}

/// A diary its writer locked and a note in another place stay out of list and find.
/// The caller is given no key of either note.
#[test]
fn a_caller_with_no_sight_of_a_note_gets_no_key_of_it_from_list_or_find() {
    let mut vault = open_vault();
    let shown = create(
        &mut vault,
        "observation",
        "Shown",
        "the shown note about irrigation",
        home(),
    );
    let bea = vault.let_in("Bea", Some(home()));
    let mut private = note_args("diary", "Private", "a private diary line about frostsecret");
    private.overrides.level = Some(Level::WriterOnly);
    let hidden: Created = vault.done_by(Some(bea.key), verbs::CREATE, &private, home());
    let away = create(
        &mut vault,
        "observation",
        "Away",
        "a note in another place about quinoaplace",
        elsewhere(),
    );
    let ada = vault.let_in("Ada", Some(elsewhere()));

    let owner_home = listed(&mut vault, home());
    assert_exact_keys(&owner_home);
    assert_eq!(ids_of(&owner_home), vec![shown]);
    no_key_of(&owner_home, hidden.note);
    no_key_of(&owner_home, away);
    no_found_key(&found(&mut vault, "frostsecret", home()), hidden.note);
    assert!(found(&mut vault, "frostsecret", home()).is_empty());
    assert!(found(&mut vault, "quinoaplace", home()).is_empty());
    let shown_found = found(&mut vault, "irrigation", home());
    assert_eq!(shown_found.len(), 1);
    assert_eq!(shown_found[0].note.key, row_key(shown));

    let hers = listed_by(&mut vault, &bea, home());
    assert_exact_keys(&hers);
    assert_eq!(ids_of(&hers), sorted(&[shown, hidden.note]));
    no_key_of(&hers, away);
    let her_find = found_by(&mut vault, &bea, "frostsecret", home());
    assert_eq!(her_find.len(), 1);
    assert_eq!(her_find[0].note.note, hidden.note);
    assert_eq!(her_find[0].note.key, row_key(hidden.note));

    let read: DiaryRead = vault.owner(
        verbs::DIARY_READ,
        &DiaryReadArgs {
            note: hidden.note,
            reason: "checking the private note".into(),
        },
        home(),
    );
    assert_eq!(read.note.note, hidden.note);
    assert_eq!(read.note.key, row_key(hidden.note));

    let review: Vec<NoteForReview> =
        vault.owner(verbs::REVIEW_NEXT, &ReviewNextArgs::default(), home());
    assert!(
        review
            .iter()
            .any(|item| item.note == shown && item.key == row_key(shown))
    );
    assert!(
        review
            .iter()
            .all(|item| item.note != hidden.note && item.key != row_key(hidden.note))
    );
    assert!(
        review
            .iter()
            .all(|item| item.note != away && item.key != row_key(away))
    );

    let owner_away = listed(&mut vault, elsewhere());
    assert_exact_keys(&owner_away);
    assert_eq!(ids_of(&owner_away), vec![away]);
    no_key_of(&owner_away, shown);
    no_key_of(&owner_away, hidden.note);
    assert!(found(&mut vault, "irrigation", elsewhere()).is_empty());
    assert!(found(&mut vault, "frostsecret", elsewhere()).is_empty());

    let adas = listed_by(&mut vault, &ada, elsewhere());
    assert_exact_keys(&adas);
    assert_eq!(ids_of(&adas), vec![away]);
    assert_eq!(adas[0].key, row_key(away));
    no_key_of(&adas, shown);
    no_key_of(&adas, hidden.note);
    let ada_find = found_by(&mut vault, &ada, "quinoaplace", elsewhere());
    assert_eq!(ada_find.len(), 1);
    assert_eq!(ada_find[0].note.key, row_key(away));
    assert!(found_by(&mut vault, &ada, "irrigation", elsewhere()).is_empty());
    assert!(found_by(&mut vault, &ada, "frostsecret", elsewhere()).is_empty());
}

/// The declaration pin is the one already pinned, and the read forms still walk as their types.
#[test]
fn the_declaration_pin_is_unchanged_and_the_forms_walk_the_read_answers() {
    let decl = declaration();
    let pin = decl.pin();
    assert_eq!(pin.version, pack_notes::VERSION);
    let line = format!(
        "{} {}",
        pin.version,
        core_pack_api::base::hex::encode(&pin.hash.0)
    );
    assert_eq!(line, PIN, "declaration().pin() is unchanged");
    assert_eq!(decl.pin(), declaration().pin());

    let mut walked = core_pack_api::FormNames::default();
    pack_notes::forms(&mut walked);
    walked
        .against(&decl)
        .expect("forms walk cleanly against the declaration");
    assert!(form_type(&walked, &names::NOTES).contains("NoteSeen"));
    assert!(form_type(&walked, &names::FOUND).contains("NoteFound"));
    assert!(form_type(&walked, &names::BRIEF_VIEW).contains("BriefView"));
    assert!(form_type(&walked, &names::DIARY_READ).contains("DiaryRead"));
    assert!(form_type(&walked, &names::NOTES_FOR_REVIEW).contains("NoteForReview"));
}

fn form_type(walked: &core_pack_api::FormNames, name: &Name) -> String {
    match walked
        .0
        .iter()
        .find(|(walked_name, _)| walked_name == name)
        .map(|(_, how)| how)
    {
        Some(core_pack_api::forms::Walked::Form(ty)) => (*ty).to_owned(),
        other => panic!("{} was not walked as a type: {other:?}", name.as_str()),
    }
}
