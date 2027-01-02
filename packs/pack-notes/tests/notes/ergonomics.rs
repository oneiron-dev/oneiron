//! What a caller may leave out of a note, its text written anew, and the excerpt of a hit.

use crate::laboratory::*;
use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
use core_pack_api::base::register::Name;
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::{EntityId, Source, Stake, claim_of_key};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::RowKey;
use pack_document_editing::forms::{AnchorArgs, AnchorSeen};
use pack_notes::find_excerpt::excerpt_around;
use pack_notes::forms::*;
use pack_notes::verbs;
use proofs_host::Build;
use serde_json::{Value, json};

#[test]
fn notes_create_still_needs_a_kind_a_title_and_a_text_and_no_default_stands_for_a_wrong_value() {
    let whole = json!({"kind": "observation", "title": "Garden", "text": "tomatoes"});
    let reads = |args: &Value| serde_json::from_value::<CreateArgs>(args.clone()).is_ok();
    assert!(reads(&whole));
    let shown = host_node::shape::schema::<CreateArgs>();
    assert_eq!(shown["required"], json!(["kind", "title", "text"]));
    for needed in ["kind", "title", "text"] {
        let mut without = whole.clone();
        without.as_object_mut().unwrap().remove(needed);
        assert!(!reads(&without), "{needed}");
    }
    for (field, value) in [
        ("title", Value::Null),
        ("tags", json!("garden")),
        ("about", json!(["no id"])),
        ("overrides", json!({"level": "nobody"})),
        ("source", json!("Nobody")),
        ("written_from", json!({})),
    ] {
        let mut wrong = whole.clone();
        wrong[field] = value;
        assert!(!reads(&wrong), "{field}");
    }
}

#[test]
fn a_source_left_out_is_none_and_a_source_named_is_kept_apart_from_it() {
    let source = |given: Option<Value>| {
        let mut args = json!({"kind": "observation", "title": "Garden", "text": "tomatoes"});
        if let Some(given) = given {
            args["source"] = given;
        }
        serde_json::from_value::<CreateArgs>(args).map(|args| args.source)
    };
    assert_eq!(source(None).unwrap(), None);
    assert_eq!(source(Some(Value::Null)).unwrap(), None);
    for (word, label) in [
        ("Observed", Source::Observed),
        ("UserStated", Source::UserStated),
        ("Generated", Source::Generated),
    ] {
        assert_eq!(source(Some(json!(word))).unwrap(), Some(label));
    }
    assert!(source(Some(json!("Nobody"))).is_err());
    // The form's bytes keep the two apart as well.
    for source in [None, Some(Source::Observed)] {
        let args = CreateArgs {
            source,
            ..note("observation", "Garden", "tomatoes")
        };
        let bytes = postcard::to_allocvec(&args).unwrap();
        assert_eq!(postcard::from_bytes::<CreateArgs>(&bytes).unwrap(), args);
    }
}

/// What the two texts share at their ends keeps its citations; the words an edit took out are cited no more.
#[test]
fn notes_edit_leaves_a_citation_beside_the_change_on_its_words() {
    let documents = pack_document_editing::declaration();
    let build = Build::default().with_pack(documents, pack_document_editing::body());
    let mut n = Notes::beside(build);
    let text = "sow the beans in april and the leeks in march";
    let id = n.write(None, &note("observation", "Beds", text));
    let says = StateClaimInput {
        kind: Name::new("memory.claim"),
        subject: EntityId(id),
        predicate: Name::new("garden.says"),
        value: "beans want a warm soil".into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: b"the claim cited".to_vec(),
    };
    let claimed: RowKey = n.v.owner_at(STATE_CLAIM, &says, home());
    let (subject, claim) = claim_of_key(&claimed).unwrap();
    let claims = vec![ClaimNamed {
        subject: subject.0,
        claim: claim.0,
    }];
    let passages = ["the beans", "april", "the leeks"];
    let cited = passages.map(|passage| {
        let start = text.find(passage).unwrap() as u32;
        let make = AnchorArgs::Make {
            document: DocumentId::head(EntityId(id)),
            at: None,
            start,
            end: start + passage.len() as u32,
        };
        let made: AnchorSeen = n.call(None, pack_document_editing::verbs::ANCHOR, &make);
        let AnchorSeen::Made(anchor) = made else {
            panic!("{made:?}")
        };
        let cite = CiteArgs {
            note: id,
            version: anchor.version,
            from: anchor.from,
            to: anchor.to,
            claims: claims.clone(),
        };
        let cited: Cited = n.call(None, verbs::CITE, &cite);
        cited.citation
    });
    n.edit(None, id, "sow the beans in late may and the leeks in march");
    let view = n.view(None, id);
    for (citation, passage) in cited.into_iter().zip(passages) {
        let shown = view
            .citations
            .iter()
            .find(|one| one.citation == citation)
            .unwrap();
        let words = shown
            .span
            .map(|(from, to)| &view.text[from as usize..to as usize]);
        let stands = passage != "april";
        assert_eq!((words, shown.drifted), (stands.then_some(passage), !stands));
    }
}

/// The law of the excerpt, held against the index itself: a word of a text is shown for a word asked for only where
/// the search finds the note by it, and a regular ending of an English word wherever it does.
#[test]
fn a_word_is_shown_for_the_word_asked_for_exactly_where_the_search_finds_the_note_by_it() {
    let mut n = Notes::open();
    let english = "rivers running stories boxes changing hoping hopping caring cars staring starring agreed seeds used \
        band banks golf coat category glasses";
    let runs = "人 人人 人々 漢字を変換する 変換した文字 東京都庁 京都";
    let words = english.split_whitespace().chain(runs.split_whitespace());
    let texts = words.map(|word| format!("the old map shows {word} on it"));
    let notes: Vec<_> = texts
        .map(|text| (n.write(None, &note("observation", "Map", &text)), text))
        .collect();
    let bases = "river run story box change hope hop care car stare star agree see seed use bank gold coal cat glass stores";
    let japanese = "人 人人 人々 漢字 変換 漢字変換 東京都 京都";
    for asked in bases.split_whitespace().chain(japanese.split_whitespace()) {
        let found = n.found(None, asked);
        for (id, text) in &notes {
            let shows = excerpt_around(text, asked).is_some();
            let hit = found.contains(id);
            if asked.is_ascii() {
                assert_eq!(shows, hit, "{asked}: {text}");
            } else {
                assert!(!shows || hit, "{asked}: {text}");
                assert!(!text.contains(asked) || shows, "{asked}: {text}");
            }
        }
    }
    let args = FindArgs {
        count: Some(20),
        ..find("river")
    };
    let hits: Vec<NoteFound> = n.call(None, verbs::FIND, &args);
    assert!(hits[0].excerpt.contains("rivers"));
}
