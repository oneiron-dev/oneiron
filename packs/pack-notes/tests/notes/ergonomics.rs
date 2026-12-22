//! Row notes-create-defaults-edit-find-excerpt, through the real Gate: a note from a kind, a title and a text
//! alone, a note's text written anew by its id, the excerpt of a hit, a list without the Engine's own start notes.
//! What a caller writes is JSON here where the door's reading of it is the point: the form reads it and the call
//! carries the form's bytes, as `host_node::forms` does.

use crate::set_up::{
    a_note, an_id, create, create_locked, done_as, elsewhere, home, locked, note_key, vault,
};
use core_gate::core_body::part_a::memory::{DocumentAt, DocumentSeen, READ_DOCUMENT_AT};
use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::rows::memory::{EntityId, Source, Stake, TABLE_ENTITY, claim_of_key};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::RowKey;
use pack_document_editing::forms::{AnchorArgs, AnchorSeen};
use pack_notes::find_excerpt::{EXCERPT_BYTES, excerpt_around};
use pack_notes::forms::{
    BriefView, CiteArgs, Cited, ClaimNamed, CreateArgs, Created, EditArgs, Edited, FindArgs,
};
use pack_notes::forms::{
    ListArgs, ListOrder, NoteFound, NoteNamed, NoteSeen, NoteState, Overrides,
};
use pack_notes::forms::{PadLineArgs, PadOpenArgs, PadState, Status};
use pack_notes::leans_on::START_BOOKKEEPING_TAGS;
use pack_notes::note_kinds::{Extraction, Level, Retention};
use pack_notes::{body, declaration, keys, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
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
fn notes_create_with_a_kind_a_title_and_a_text_alone_writes_a_persons_note_and_an_agents() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let alone: CreateArgs = written(
        json!({ "kind": "observation", "title": "Garden", "text": "the tomatoes ripen in august" }),
    );
    let owners: Created = vault.owner(verbs::CREATE, &alone, home());
    let agents = vault.call_as(&scout.key, verbs::CREATE, &alone, home());
    vault.done_or_confirmed(agents, &verbs::CREATE);
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert_eq!(
        listed
            .iter()
            .filter(|note| note.writer == scout.person.0)
            .count(),
        1,
        "{listed:?}"
    );
    assert!(
        listed
            .iter()
            .any(|note| note.note == owners.note && note.pin == owners.pin),
        "{listed:?}"
    );
    for note in listed {
        assert_eq!(
            (note.kind.as_str(), note.title.as_str(), note.status),
            ("observation", "Garden", Status::Active)
        );
        assert!(note.tags.is_empty() && note.about.is_empty(), "{note:?}");
        assert_eq!(
            view(&mut vault, note.note).text,
            "the tomatoes ripen in august"
        );
    }
}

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

/// The form of `notes.create` before a field of it had a default: every field is named.
#[derive(Debug, Serialize, Deserialize)]
struct EveryFieldNamed {
    kind: String,
    title: String,
    text: String,
    tags: Vec<String>,
    about: Vec<Id>,
    overrides: Overrides,
    source: Source,
    written_from: Vec<RowKey>,
    origin: Option<Vec<u8>>,
}

fn every_field_named() -> impl Strategy<Value = EveryFieldNamed> {
    let overrides = (
        proptest::option::of(Just(Extraction::AfterSeal)),
        proptest::option::of(prop_oneof![
            Just(Level::WriterOnly),
            Just(Level::ExplicitOnly)
        ]),
        proptest::option::of(Just(Retention::ArchiveAfterDays)),
        proptest::option::of(any::<u32>()),
    );
    let overrides =
        overrides.prop_map(
            |(extraction, level, retention, archive_after_days)| Overrides {
                extraction,
                level,
                retention,
                archive_after_days,
            },
        );
    let source = proptest::sample::select(vec![
        Source::UserStated,
        Source::Observed,
        Source::Inferred,
        Source::Generated,
        Source::PeerStated,
        Source::Imported,
        Source::ToolOutput,
    ]);
    let ids = || proptest::collection::vec("[a-z]{0,8}".prop_map(|of| an_id(&of)), 0..3);
    let rows = ids().prop_map(|ids| ids.into_iter().map(note_key).collect());
    let origin = proptest::option::of(proptest::collection::vec(any::<u8>(), 0..6));
    let tags = proptest::collection::vec(any::<String>(), 0..3);
    let words = (any::<String>(), any::<String>(), any::<String>());
    (words, tags, ids(), overrides, source, rows, origin).prop_map(
        |((kind, title, text), tags, about, overrides, source, written_from, origin)| {
            EveryFieldNamed {
                kind,
                title,
                text,
                tags,
                about,
                overrides,
                source,
                written_from,
                origin,
            }
        },
    )
}

proptest! {
    /// A call that names every field is read as it was, of its JSON and of its bytes, and bytes that end early
    /// are no call: the defaults act on what a caller leaves out of the JSON and on nothing else.
    #[test]
    fn a_create_that_names_every_field_is_read_as_it_was_and_one_that_leaves_some_out_or_null_takes_their_defaults(named in every_field_named(), left in proptest::collection::vec(0..3u8, 6)) {
        let mut text = serde_json::to_value(&named).expect("plain data");
        let bytes = postcard::to_allocvec(&named).expect("plain data");
        let read: CreateArgs = written(text.clone());
        prop_assert_eq!(&serde_json::to_value(&read).expect("plain data"), &text);
        prop_assert_eq!(&postcard::to_allocvec(&read).expect("plain data"), &bytes);
        let of = |bytes: &[u8]| postcard::from_bytes::<CreateArgs>(bytes);
        prop_assert_eq!(&of(&bytes).expect("the bytes read"), &read);
        for end in 0..bytes.len() {
            prop_assert!(of(&bytes[..end]).is_err(), "{end} bytes of {}", bytes.len());
        }
        let defaults = [
            ("tags", json!([])),
            ("about", json!([])),
            ("overrides", json!({ "extraction": null, "level": null, "retention": null, "archive_after_days": null })),
            ("source", json!("Observed")),
            ("written_from", json!([])),
            ("origin", Value::Null),
        ];
        let mut expected = text.clone();
        for ((field, default), left) in defaults.into_iter().zip(left) {
            match left {
                0 => continue,
                1 => drop(text.as_object_mut().expect("an object").remove(field)),
                _ => text[field] = Value::Null,
            }
            expected[field] = default;
        }
        let read: CreateArgs = written(text);
        prop_assert_eq!(serde_json::to_value(&read).expect("plain data"), expected);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// `notes.edit`.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn notes_edit_takes_a_note_and_its_new_text_and_the_note_stays_the_note_it_was() {
    let mut vault = vault();
    let args = CreateArgs {
        tags: vec!["garden".into()],
        about: vec![an_id("the garden")],
        ..a_note("research", "Beds", "sow the beans in april")
    };
    let made: Created = vault.owner(verbs::CREATE, &args, home());
    let before = view(&mut vault, made.note).note;
    vault.machine.later(1_000);
    let args: EditArgs = written(json!({ "note": made.note, "text": "sow the beans in may" }));
    let edited: Edited = vault.owner(verbs::EDIT, &args, home());
    let after = view(&mut vault, made.note);
    assert_eq!(
        (after.text.as_str(), edited.note, edited.bytes),
        ("sow the beans in may", made.note, 20)
    );
    assert!(
        edited.pin.is_some() && edited.pin != made.pin && edited.pin == after.note.pin,
        "{edited:?}"
    );
    assert!(after.note.edited > before.edited);
    let moved = NoteSeen {
        edited: after.note.edited,
        version: after.note.version.clone(),
        pin: after.note.pin,
        ..before
    };
    assert_eq!(
        after.note, moved,
        "its title, kind, tags, writer and birth are as they were"
    );
    assert_eq!(
        (found(&mut vault, "may"), found(&mut vault, "april")),
        (vec![made.note], vec![]),
        "the search reads the new text"
    );
    let first = DocumentAt {
        document: DocumentId::head(EntityId(made.note)),
        at: Some(Version::of(made.pin)),
    };
    let earlier: Option<DocumentSeen> = vault.owner(READ_DOCUMENT_AT, &first, home());
    assert_eq!(
        earlier.expect("its pin reads").text,
        "sow the beans in april",
        "the text before it stays readable at its pin"
    );
    // The text the note has already: the same answer, and no row of the note's is written.
    let (output, receipt) = done(vault.owner_answer(verbs::EDIT, &args, home()), &verbs::EDIT);
    assert_eq!(decode::<Edited>(&output), edited);
    assert!(
        receipt
            .changed
            .iter()
            .all(|key| !key.table.as_str().starts_with("memory.")),
        "{:?}",
        receipt.changed
    );
    // A note of no text takes one, and gives it up again.
    let empty = create(&mut vault, "observation", "Later", "", home());
    for text in ["water the leeks", ""] {
        let edited: Edited = vault.owner(verbs::EDIT, &new_text(empty, text), home());
        let after = view(&mut vault, empty);
        assert_eq!(
            (after.text.as_str(), after.note.pin, edited.bytes),
            (text, edited.pin, text.len() as u64)
        );
    }
}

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

/// What refuses an edit of a note's text by its other doors, or a text at a note's birth, refuses it here too.
#[test]
fn notes_edit_of_a_sealed_an_archived_or_an_unseen_note_or_over_the_cap_is_refused() {
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    let guest = vault.let_in("Gil", None);
    let text = "the frost came early";
    let open = create(&mut vault, "observation", "Open", text, home());
    let sealed = create(&mut vault, "handoff", "Shut", text, home());
    let _: NoteState = vault.owner(verbs::SEAL, &NoteNamed { note: sealed }, home());
    let archived = create(&mut vault, "handoff", "Away", text, home());
    let _: NoteState = vault.owner(verbs::ARCHIVE, &NoteNamed { note: archived }, home());
    let diary = create_locked(&mut vault, "diary", "Mine", text, home());
    done(
        vault.set(None, keys::NOTE_MAX_BYTES, SettingValue::Int(64)),
        &Name::new("setting.set"),
    );
    let missing_power = Name::new("grant.missing_power");
    let (late, long) = ("the frost came late", "x".repeat(65));
    let cases: [(Option<&LetIn>, Id, &str, Place, Name); 9] = [
        (None, sealed, late, home(), words::SEALED),
        (None, sealed, text, home(), words::SEALED),
        (None, archived, late, home(), words::ARCHIVED),
        (None, an_id("none"), late, home(), words::NO_SUCH_NOTE),
        (None, open, late, elsewhere(), words::NO_SUCH_NOTE),
        (None, open, &long, home(), words::TOO_LONG),
        (Some(&bea), diary, late, home(), words::NO_SUCH_NOTE),
        (Some(&bea), archived, &long, home(), words::ARCHIVED),
        (Some(&guest), open, late, home(), missing_power),
    ];
    for (who, note, text, place, word) in cases {
        let answer = match who {
            Some(who) => vault.call_as(&who.key, verbs::EDIT, &new_text(note, text), place),
            None => vault.owner_answer(verbs::EDIT, &new_text(note, text), place),
        };
        let refusal = refused(answer);
        assert_eq!(refusal.word, word, "{refusal}");
    }
    let sealed_head = refused(vault.owner_answer(verbs::EDIT, &new_text(sealed, "late"), home()));
    assert!(
        sealed_head.why.contains("documents.fork"),
        "it names the way that is open: {sealed_head}"
    );
    let _: NoteState = vault.owner(verbs::RESTORE, &NoteNamed { note: archived }, home());
    for note in [open, sealed, archived, diary] {
        assert_eq!(view(&mut vault, note).text, text);
    }
    let _: Edited = vault.owner(verbs::EDIT, &new_text(archived, &"x".repeat(64)), home());
}

#[test]
fn a_member_edits_another_members_shared_note_and_an_edited_locked_diary_stays_its_writers_alone() {
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    let cal = vault.let_in("Cal", Some(home()));
    let shared: Created = done_as(
        &mut vault,
        &bea,
        verbs::CREATE,
        &a_note("observation", "Beds", "sow the beans"),
        home(),
    );
    let _: Edited = done_as(
        &mut vault,
        &cal,
        verbs::EDIT,
        &new_text(shared.note, "sow the quinces"),
        home(),
    );
    let after = view(&mut vault, shared.note);
    assert_eq!(
        (after.text.as_str(), after.note.writer, after.note.editor),
        ("sow the quinces", bea.person.0, cal.person.0)
    );
    let diary: Created = done_as(
        &mut vault,
        &bea,
        verbs::CREATE,
        &locked(a_note("diary", "Mine", "a long day")),
        home(),
    );
    let _: Edited = done_as(
        &mut vault,
        &bea,
        verbs::EDIT,
        &new_text(diary.note, "a long day of quinces"),
        home(),
    );
    let by_the_owner = vault.owner_answer(verbs::EDIT, &new_text(diary.note, "his"), home());
    assert_eq!(refused(by_the_owner).word, words::NO_SUCH_NOTE);
    let hers: Vec<NoteFound> = done_as(
        &mut vault,
        &bea,
        verbs::FIND,
        &find("quinces", None),
        home(),
    );
    assert_eq!(
        hers.iter()
            .map(|hit| hit.note.note)
            .collect::<std::collections::BTreeSet<_>>(),
        [shared.note, diary.note].into()
    );
    let his: Vec<NoteFound> = done_as(
        &mut vault,
        &cal,
        verbs::FIND,
        &find("quinces", None),
        home(),
    );
    assert_eq!(
        his.iter().map(|hit| hit.note.note).collect::<Vec<_>>(),
        vec![shared.note]
    );
    // Nor is the held row in the shared index after its edit: the core's own search gives it to nobody.
    let query = SearchQuery {
        words: Some("quinces".into()),
        vector: None,
        tables: vec![TABLE_ENTITY],
        limit: 0,
    };
    let hits: Vec<SearchHit> = vault.owner(SEARCH, &query, home());
    let keys: Vec<RowKey> = hits.into_iter().map(|hit| hit.key).collect();
    assert_eq!(keys, vec![note_key(shared.note)], "the shared note alone");
}

/// The shortest length of an agent's note is asked at its birth alone.
#[test]
fn an_agent_edits_its_note_to_a_short_text_and_an_edited_pad_takes_its_next_line() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let args: CreateArgs = written(
        json!({ "kind": "observation", "title": "Seen", "text": "the owner waters the beds at dawn" }),
    );
    let made = vault.call_as(&scout.key, verbs::CREATE, &args, home());
    vault.done_or_confirmed(made, &verbs::CREATE);
    let [note] = found(&mut vault, "waters")[..] else {
        panic!("the agent's one note")
    };
    let edited = vault.call_as(&scout.key, verbs::EDIT, &new_text(note, "at noon"), home());
    vault.done_or_confirmed(edited, &verbs::EDIT);
    let after = view(&mut vault, note);
    assert_eq!(
        (after.text.as_str(), after.note.editor),
        ("at noon", scout.person.0)
    );
    let pad: PadState = vault.owner(
        verbs::PAD_OPEN,
        &PadOpenArgs {
            run: an_id("a run"),
        },
        home(),
    );
    let line = |text: &str| PadLineArgs {
        pad: pad.pad,
        text: text.into(),
        mark: None,
        pin: false,
    };
    let _: PadState = vault.owner(verbs::PAD_LINE, &line("ask about mulch"), home());
    let _: Edited = vault.owner(
        verbs::EDIT,
        &new_text(pad.pad, "[keep] ask about compost\n"),
        home(),
    );
    let two: PadState = vault.owner(verbs::PAD_LINE, &line("the fence is low"), home());
    assert_eq!(two.lines, 2);
    assert_eq!(
        view(&mut vault, pad.pad).text,
        "[keep] ask about compost\n[-] the fence is low\n"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// `notes.find`: the excerpt of a hit.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn every_hit_of_notes_find_shows_a_short_excerpt_around_the_words_asked_for() {
    let mut vault = vault();
    let filler = "compost warms the beds and nothing grows there yet ".repeat(12);
    let text = format!(
        "{filler}so the frost forecast for april stands. {filler}水は低い所に流れる。漢字を変換する。three rivers meet here. {filler}"
    );
    let shared = create(&mut vault, "observation", "Weather", &text, home());
    let held = create_locked(&mut vault, "diary", "Mine", &text, home());
    let tagged = CreateArgs {
        tags: vec!["orchard rows".into()],
        ..a_note("research", "The almanac of 1911", &filler)
    };
    let tagged: Created = vault.owner(verbs::CREATE, &tagged, home());
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    let both = vec![shared, held];
    // The words of a held note are matched whole, in the pack's own body, as they were: neither a stem nor a
    // character of a run finds it.
    let one = vec![shared];
    for (asked, holds, notes) in [
        ("Frost forecast", "the frost forecast for april", &both),
        ("april", "forecast for april stands.", &both),
        ("漢字", "漢字を変換する", &one),
        ("river", "three rivers meet here.", &one),
    ] {
        for count in [None, Some(1), Some(9)] {
            let hits: Vec<NoteFound> = vault.owner(verbs::FIND, &find(asked, count), home());
            let given = notes.len().min(count.map_or(usize::MAX, |n| n as usize));
            assert_eq!(hits.len(), given, "{asked} {count:?}: {hits:?}");
            for hit in hits {
                assert!(notes.contains(&hit.note.note), "{hit:?}");
                assert!(listed.contains(&hit.note), "as the list gives it: {hit:?}");
                let excerpt = hit.excerpt;
                assert!(excerpt.contains(holds), "{asked}: {excerpt}");
                assert!(text.contains(&excerpt), "a piece of the text: {excerpt}");
                assert!(excerpt.len() <= EXCERPT_BYTES, "{excerpt}");
            }
        }
    }
    // Where the word stands in the title, in a tag or in the kind alone, that.
    for (asked, excerpt) in [
        ("almanac", "The almanac of 1911"),
        ("orchard", "orchard rows"),
        ("research", "research"),
    ] {
        let hits: Vec<NoteFound> = vault.owner(verbs::FIND, &find(asked, None), home());
        let [hit] = &hits[..] else {
            panic!("one note has {asked}: {hits:?}")
        };
        assert_eq!(hit.note.note, tagged.note);
        assert!(
            !hit.excerpt.is_empty() && excerpt.starts_with(&hit.excerpt),
            "{asked}: {}",
            hit.excerpt
        );
        assert!(
            hit.excerpt.contains(asked),
            "the excerpt names what matched, {asked}: {}",
            hit.excerpt
        );
    }
}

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

#[test]
fn a_hit_shows_the_word_that_was_asked_for_and_never_one_that_only_looks_like_it() {
    let mut vault = vault();
    let far = " ".repeat(200);
    let gold = format!("golf coat{far}gold");
    let people = format!("人。{far}人人");
    let marked = format!("人。{far}人々");
    // The index finds the shared note, the pack's own match of whole words the locked one: one rule shows both.
    for held in [false, true] {
        for (title, text, asked, excerpt) in [
            ("Bank", "The band played.", "bank", "Bank"),
            ("Mine", &gold, "gold coal", "gold"),
            ("Street", &people, "人人", "人人"),
            ("Square", &marked, "人々", "人々"),
        ] {
            let write = if held { create_locked } else { create };
            let note = write(&mut vault, "observation", title, text, home());
            let given = shown(&mut vault, note, asked);
            assert_eq!(given, excerpt, "{asked}, held: {held}");
        }
    }
}

#[test]
fn a_hit_shows_the_word_itself_before_its_stem_then_its_kind_and_else_the_start_of_the_text() {
    let mut vault = vault();
    let filler = "compost warms the beds and nothing grows there yet ".repeat(12);
    let rivers = format!("{filler}three rivers meet here.");
    let itself = create(&mut vault, "observation", "River", &rivers, home());
    let stem = create(&mut vault, "observation", "Weather", &rivers, home());
    assert_eq!(shown(&mut vault, itself, "river"), "River");
    let excerpt = shown(&mut vault, stem, "river");
    assert!(excerpt.ends_with("three rivers meet here."), "{excerpt}");
    // The kind says the least of a note: a word of the text goes before it, and nothing else does.
    let named = create(&mut vault, "handoff", "Beds", &rivers, home());
    assert_eq!(shown(&mut vault, named, "handoff"), "handoff");
    let excerpt = shown(&mut vault, named, "handoff rivers");
    assert!(excerpt.ends_with("three rivers meet here."), "{excerpt}");
    // The index files a note under its own level too, which no part of the note shows its reader.
    let hidden = CreateArgs {
        overrides: Overrides {
            level: Some(Level::Vault),
            ..Overrides::default()
        },
        ..a_note("observation", "Beds", &filler)
    };
    let hidden: Created = vault.owner(verbs::CREATE, &hidden, home());
    let excerpt = shown(&mut vault, hidden.note, "vault");
    assert!(
        !excerpt.is_empty() && filler.starts_with(&excerpt),
        "{excerpt}"
    );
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

#[test]
fn notes_list_leaves_out_the_notes_the_engine_keeps_of_its_starts_unless_their_tag_is_asked_for() {
    assert_eq!(
        START_BOOKKEEPING_TAGS,
        [
            host_node::hook::START_MAP_TAG,
            host_node::hook::ENDED_NO_TURN_TAG
        ],
        "the tags the start hook writes"
    );
    let mut vault = vault();
    // A note as the start hook writes it, or with no level of its own.
    let mut keep = |title: &str, tags: &[&str], level: Option<&str>| -> Id {
        vault.machine.later(1_000);
        let args: CreateArgs = written(json!({
            "kind": "research", "title": title, "text": "session: 7\nbegan: at dawn", "tags": tags, "about": [],
            "overrides": { "extraction": null, "level": level, "retention": null, "archive_after_days": null },
            "source": "Observed", "written_from": [], "origin": null,
        }));
        let made: Created = vault.owner(verbs::CREATE, &args, home());
        made.note
    };
    let [first, last] = ["Charter", "Ledger"].map(|title| keep(title, &["charter"], None));
    let map = keep(
        "the whole map of your newest long start",
        &["start-map"],
        Some("explicit_only"),
    );
    let ended = keep(
        "a start mark of this seat ended with no turn: 7",
        &["start-mark-ended"],
        Some("explicit_only"),
    );
    let open = keep("a map any list gave", &["start-map", "charter"], None);
    let mut ids = |kind: Option<&str>, tag: Option<&str>, count, (order, since)| -> Vec<Id> {
        let args = ListArgs {
            kind: kind.map(Into::into),
            tag: tag.map(Into::into),
            about: None,
            count,
            order,
            since,
        };
        let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &args, home());
        listed.into_iter().map(|note| note.note).collect()
    };
    let orders = [None, Some(ListOrder::Written), Some(ListOrder::Edited)];
    for how in orders
        .into_iter()
        .flat_map(|order| [(order, None), (order, Some(Moment(0)))])
    {
        // The cut at a count comes after them: they take no place in it.
        for count in [None, Some(1), Some(2), Some(9)] {
            let cut = |notes: &[Id]| {
                notes[..count.map_or(notes.len(), |n| notes.len().min(n as usize))].to_vec()
            };
            for (kind, tag) in [
                (None, None),
                (Some("research"), None),
                (None, Some("charter")),
                (Some("research"), Some("charter")),
            ] {
                assert_eq!(
                    ids(kind, tag, count, how),
                    cut(&[last, first]),
                    "{kind:?} {tag:?} {count:?} {how:?}"
                );
            }
            // Asked for by their tag they are given as they were: one that is read only by name needs its kind too.
            assert_eq!(
                ids(Some("research"), Some("start-map"), count, how),
                cut(&[open, map]),
                "{count:?} {how:?}"
            );
            assert_eq!(
                ids(Some("research"), Some("start-mark-ended"), count, how),
                cut(&[ended]),
                "{count:?} {how:?}"
            );
            assert_eq!(
                ids(None, Some("start-map"), count, how),
                cut(&[open]),
                "{count:?} {how:?}"
            );
            assert_eq!(
                ids(None, Some("start-mark-ended"), count, how),
                vec![],
                "{count:?} {how:?}"
            );
        }
    }
    assert_eq!(
        view(&mut vault, map).note.tags,
        ["start-map"],
        "and each is read by its id as before"
    );
}
