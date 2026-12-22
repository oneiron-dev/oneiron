//! Row notes-create-defaults-edit-find-excerpt, through the real Gate: a note from a kind, a title and a text
//! alone, a note's text written anew by its id, the excerpt of a hit, a list without the Engine's own start notes.
//! What a caller writes is JSON here where the door's reading of it is the point: the form reads it and the call
//! carries the form's bytes, as `host_node::forms` does.

use crate::set_up::{create, home, vault};
use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::{EntityId, Source, Stake, claim_of_key};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::RowKey;
use pack_document_editing::forms::{AnchorArgs, AnchorSeen};
use pack_notes::find_excerpt::excerpt_around;
use pack_notes::forms::{
    BriefView, CiteArgs, Cited, ClaimNamed, CreateArgs, EditArgs, Edited, FindArgs,
};
use pack_notes::forms::{NoteFound, NoteNamed};
use pack_notes::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode, done};
use proptest::prelude::*;
use serde_json::{Value, json};

/// A call's arguments as the form reads them of a caller's JSON.
fn written<T: serde::de::DeserializeOwned>(args: Value) -> T {
    serde_json::from_value(args.clone()).unwrap_or_else(|why| panic!("{args}: {why}"))
}

fn view(vault: &mut Vault, note: Id) -> BriefView {
    vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note }, home())
}

fn find(words: &str, count: Option<u32>) -> FindArgs {
    FindArgs {
        words: words.into(),
        kind: None,
        count,
    }
}

fn found(vault: &mut Vault, words: &str) -> Vec<Id> {
    let hits: Vec<NoteFound> = vault.owner(verbs::FIND, &find(words, None), home());
    hits.into_iter().map(|hit| hit.note.note).collect()
}

fn new_text(note: Id, text: &str) -> EditArgs {
    EditArgs {
        note,
        text: text.into(),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// `notes.create`: what may be left out.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn notes_create_still_needs_a_kind_a_title_and_a_text_and_no_default_stands_for_a_wrong_value() {
    let whole =
        json!({ "kind": "observation", "title": "Garden", "text": "the tomatoes ripen in august" });
    let shown_to_a_model = host_node::shape::schema::<CreateArgs>();
    assert_eq!(
        shown_to_a_model["required"],
        json!(["kind", "title", "text"]),
        "{shown_to_a_model}"
    );
    for needed in ["kind", "title", "text"] {
        for given in [None, Some(Value::Null)] {
            let mut args = whole.clone();
            match given {
                None => drop(args.as_object_mut().expect("an object").remove(needed)),
                Some(null) => args[needed] = null,
            }
            assert!(
                serde_json::from_value::<CreateArgs>(args.clone()).is_err(),
                "{args}"
            );
        }
    }
    let wrong = [
        ("tags", json!("garden")),
        ("tags", json!([null])),
        ("about", json!(["no id"])),
        ("overrides", json!({ "level": "nobody" })),
        ("source", json!("Nobody")),
        ("written_from", json!({})),
    ];
    for (field, value) in wrong {
        let mut args = whole.clone();
        args[field] = value;
        assert!(
            serde_json::from_value::<CreateArgs>(args.clone()).is_err(),
            "{args}"
        );
    }
}

proptest! {}

// ---------------------------------------------------------------------------------------------------------------
// `notes.edit`.
// ---------------------------------------------------------------------------------------------------------------

/// What the two texts share at their ends keeps its characters. The words an edit took out are cited no more.
#[test]
fn notes_edit_leaves_a_citation_beside_the_change_on_its_words() {
    let documents = pack_document_editing::declaration();
    let mut vault = Vault::open(
        Build::default()
            .with_pack(declaration(), body())
            .with_pack(documents.clone(), pack_document_editing::body()),
    );
    vault.install(&declaration());
    vault.install(&documents);
    let text = "sow the beans in april and the leeks in march";
    let note = create(&mut vault, "observation", "Beds", text, home());
    let says = StateClaimInput {
        kind: Name::new("memory.claim"),
        subject: EntityId(note),
        predicate: Name::new("garden.says"),
        value: "beans want a warm soil".into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: b"the claim cited".to_vec(),
    };
    let says = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&says).expect("plain data"),
        ..ActInput::default()
    };
    let stated = done(vault.owner_frame(STATE_CLAIM, says, home()), &STATE_CLAIM);
    let key: RowKey = decode(&stated.0);
    let (subject, claim) = claim_of_key(&key).expect("a claim's key");
    let claims = vec![ClaimNamed {
        subject: subject.0,
        claim: claim.0,
    }];
    let mut cite = |passage: &str| -> Id {
        let start = text.find(passage).expect("a passage of the text") as u32;
        let span = AnchorArgs::Make {
            document: DocumentId::head(EntityId(note)),
            at: None,
            start,
            end: start + passage.len() as u32,
        };
        let made: AnchorSeen = vault.owner(pack_document_editing::verbs::ANCHOR, &span, home());
        let AnchorSeen::Made(anchor) = made else {
            panic!("an anchor of {passage}: {made:?}")
        };
        let args = CiteArgs {
            note,
            version: anchor.version,
            from: anchor.from,
            to: anchor.to,
            claims: claims.clone(),
        };
        let cited: Cited = vault.owner(verbs::CITE, &args, home());
        cited.citation
    };
    let (before, within, after) = (cite("the beans"), cite("april"), cite("the leeks"));
    let _: Edited = vault.owner(
        verbs::EDIT,
        &new_text(note, "sow the beans in late may and the leeks in march"),
        home(),
    );
    let view = view(&mut vault, note);
    let cited = |citation: Id| {
        view.citations
            .iter()
            .find(|shown| shown.citation == citation)
            .expect("the citation stands")
    };
    for (citation, passage) in [(before, "the beans"), (after, "the leeks")] {
        let shown = cited(citation);
        let (from, to) = shown.span.expect("its passage did not change");
        assert_eq!(&view.text[from as usize..to as usize], passage);
        assert!(!shown.drifted && !shown.stale && !shown.hidden, "{shown:?}");
    }
    assert!(
        cited(within).drifted && cited(within).span.is_none(),
        "{:?}",
        cited(within)
    );
}

// ---------------------------------------------------------------------------------------------------------------
// `notes.find`: the excerpt of a hit.
// ---------------------------------------------------------------------------------------------------------------

/// The excerpt `notes.find` gives of `note` for `asked`: one and the same with and without a cut.
fn shown(vault: &mut Vault, note: Id, asked: &str) -> String {
    let mut excerpt = |count| {
        let hits: Vec<NoteFound> = vault.owner(verbs::FIND, &find(asked, count), home());
        let hit = hits.into_iter().find(|hit| hit.note.note == note);
        hit.unwrap_or_else(|| panic!("{asked} finds no such note"))
            .excerpt
    };
    let uncut = excerpt(None);
    assert_eq!(excerpt(Some(20)), uncut, "{asked}");
    uncut
}

/// The law of the excerpt, held against the index itself: a word of a text is shown for a word asked for only where
/// the search finds the note by it, and a regular ending of an English word is shown wherever the search finds it.
#[test]
fn a_word_is_shown_for_the_word_asked_for_exactly_where_the_search_finds_the_note_by_it() {
    let mut vault = vault();
    let english = [
        "rivers", "running", "stories", "boxes", "changing", "hoping", "hopping", "caring", "cars",
        "staring", "starring", "agreed", "seeds", "used", "band", "banks", "golf", "coat",
        "category", "glasses",
    ];
    let runs = [
        "人",
        "人人",
        "人々",
        "漢字を変換する",
        "変換した文字",
        "東京都庁",
        "京都",
    ];
    let mut notes = Vec::new();
    for word in english.into_iter().chain(runs) {
        let text = format!("the old map shows {word} on it");
        notes.push((
            create(&mut vault, "observation", "Map", &text, home()),
            text,
        ));
    }
    let bases = [
        "river", "run", "story", "box", "change", "hope", "hop", "care", "car", "stare", "star",
        "agree", "see", "seed", "use", "bank", "gold", "coal", "cat", "glass", "stores",
    ];
    for asked in bases {
        let found = found(&mut vault, asked);
        for (note, text) in &notes {
            let shows = excerpt_around(text, asked).is_some();
            assert_eq!(shows, found.contains(note), "{asked}: {text}");
        }
    }
    for asked in [
        "人",
        "人人",
        "人々",
        "漢字",
        "変換",
        "漢字変換",
        "東京都",
        "京都",
    ] {
        let found = found(&mut vault, asked);
        for (note, text) in &notes {
            let shows = excerpt_around(text, asked).is_some();
            assert!(!shows || found.contains(note), "{asked}: {text}");
            assert!(shows || !text.contains(asked), "{asked}: {text}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// `notes.list`: the notes the Engine keeps of its own starts.
// ---------------------------------------------------------------------------------------------------------------
