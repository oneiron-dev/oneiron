//! Sentence 6 of the gate: a reference made by one reader and resolved by a second reader who may not read the row
//! answers `lens.not_visible`, the same as for a missing row; after the text changed it answers `lens.stale_ref`.

use crate::pages;
use crate::set_up::{elsewhere, home, note, vault, vault_with_pages};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use pack_lens::forms::{LensRef, Locator, RefMakeArgs, RefResolved};
use pack_lens::{keys, verbs, words};
use proofs_host::{refused};

#[test]
fn a_reference_made_by_one_reader_and_resolved_by_a_second_who_may_not_read_the_row_answers_not_visible_as_for_a_missing_row() {
    let mut vault = vault();
    let row = note(&mut vault, None, home(), "the heron flew over the marsh at dusk");
    let made: LensRef = vault.owner(verbs::REF_MAKE, &RefMakeArgs { row: row.clone(), locator: Locator::TextSpan { from: 4, to: 9 } }, home());
    // The reader who made it reads it again: the words the span covers.
    let resolved: RefResolved = vault.owner(verbs::REF_RESOLVE, &made, home());
    assert_eq!(resolved.snippet, "heron");
    // The reference names the row and pins what it covered; it carries none of the words (the old fix 9894).
    let token = postcard::to_allocvec(&made).expect("a reference encodes");
    assert!(!String::from_utf8_lossy(&token).contains("heron"));

    // A member of another world holds the verb and is not shown the row: in his own world, and at the row's.
    let ben = vault.let_in("Ben", Some(elsewhere()));
    let in_his_world = refused(vault.call_as(&ben.key, verbs::REF_RESOLVE, &made, elsewhere()));
    assert_eq!(in_his_world.word, words::NOT_VISIBLE);
    // A reference to a row that was never there answers the same word and the same sentence: the token tells nothing.
    let missing = LensRef { row: RowKey::by_id(TABLE_RECORD, Id::of(pack_lens::PURPOSE_REF, &[b"no such row"])), ..made.clone() };
    let no_row = refused(vault.call_as(&ben.key, verbs::REF_RESOLVE, &missing, elsewhere()));
    assert_eq!((no_row.word.clone(), no_row.why.clone()), (in_his_world.word, in_his_world.why));
    let owner_no_row = refused(vault.owner_answer(verbs::REF_RESOLVE, &missing, home()));
    assert_eq!((owner_no_row.word, owner_no_row.why), (no_row.word, no_row.why));
    // At the row's own world he holds no power at all: the Gate refuses him before this pack runs.
    let at_the_rows_world = refused(vault.call_as(&ben.key, verbs::REF_RESOLVE, &made, home()));
    assert_eq!(at_the_rows_world.word, core_grant::words::MISSING_POWER);
    // A token grants nothing: he cannot make a reference to the row either.
    let made_by_him = refused(vault.call_as(&ben.key, verbs::REF_MAKE, &RefMakeArgs { row, locator: Locator::Whole }, elsewhere()));
    assert_eq!(made_by_him.word, words::NOT_VISIBLE);
}

#[test]
fn a_reference_answers_stale_ref_after_the_text_changed() {
    let mut vault = vault_with_pages();
    let write = |vault: &mut proofs_host::Vault, text: &str| -> Id { vault.owner(pages::WRITE, &pages::Page { name: "marsh".into(), text: text.into(), level: level::PRIVATE }, home()) };
    let id = write(&mut vault, "the first reading of the page");
    let row = RowKey::by_id(TABLE_ENTITY, id);
    let made: LensRef = vault.owner(verbs::REF_MAKE, &RefMakeArgs { row, locator: Locator::TextSpan { from: 4, to: 9 } }, home());
    let resolved: RefResolved = vault.owner(verbs::REF_RESOLVE, &made, home());
    assert_eq!(resolved.snippet, "first");

    assert_eq!(write(&mut vault, "the other reading of the page"), id, "the same page, its text written again");
    let stale = refused(vault.owner_answer(verbs::REF_RESOLVE, &made, home()));
    assert_eq!(stale.word, words::STALE_REF);
    // A reference made from the text as it reads now resolves.
    let fresh: LensRef = vault.owner(verbs::REF_MAKE, &RefMakeArgs { row: made.row.clone(), locator: Locator::TextSpan { from: 4, to: 9 } }, home());
    let resolved: RefResolved = vault.owner(verbs::REF_RESOLVE, &fresh, home());
    assert_eq!(resolved.snippet, "other");
}

#[test]
fn a_reference_shows_all_it_covers_until_the_owner_sets_how_many_characters() {
    let mut vault = vault();
    let words = ["the heron flew over the marsh at dusk."; 100].join(" ");
    let row = note(&mut vault, None, home(), &words);
    let whole = RefMakeArgs {
        row,
        locator: Locator::Whole,
    };
    let made: LensRef = vault.owner(verbs::REF_MAKE, &whole, home());
    let resolved: RefResolved = vault.owner(verbs::REF_RESOLVE, &made, home());
    assert_eq!(resolved.snippet, words);

    vault.put_setting(keys::REF_SNIPPET_CHARS, Value::Int(9));
    let resolved: RefResolved = vault.owner(verbs::REF_RESOLVE, &made, home());
    assert_eq!(resolved.snippet, "the heron");
}

#[test]
fn lens_ref_inform_slices_exact_subfield_and_decodes_claim_turn_message() {
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::conversation::{
        ConversationId, MessageBody, MessageId, SessionId, TABLE_MESSAGE, TABLE_TURN, TurnBody,
        TurnId, message_key, turn_key,
    };
    use core_pack_api::rows::memory::{
        ApprovalState, BeliefState, ClaimBody, ClaimId, EntityId, Source, TABLE_CLAIM, Writer,
        WriterClass, claim_key,
    };
    use core_pack_api::rows::scope::Window;
    use core_pack_api::rows::store::Draft;
    use pack_lens::forms::{RenderArgs, RenderWhat, Rendered, Slot};
    use proofs_host::decode;
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp};

    let at = stamp("reading");
    let claim = ClaimBody {
        subject: EntityId(id("venue")),
        predicate: Name::new("name"),
        value: "Le café bleu".into(),
        holds: Window::ALWAYS,
        believed: Window::ALWAYS,
        writer: Writer {
            id: at.who,
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: level::PRIVATE,
        belief: BeliefState::Believed,
        approval: ApprovalState::Approved,
        supersedes: None,
        replaced_by: None,
    };
    let conversation = ConversationId(id("room"));
    let turn = TurnId(id("turn"));
    let said = TurnBody {
        conversation,
        session: SessionId(id("session")),
        author: at.who,
        at: at.when,
        follows: None,
        thread: None,
        text: "Au café demain ?".into(),
        level: level::PRIVATE,
        kept: vec![255],
    };
    let later = MessageBody {
        conversation,
        turn,
        order: 0,
        text: "Un café à midi".into(),
        level: level::PRIVATE,
        kept: vec![254],
    };
    let fact = claim_key(claim.subject, ClaimId(id("fact")));
    let first = turn_key(conversation, turn);
    let next = message_key(conversation, turn, MessageId(id("later")));
    let rows = Rows(
        [
            Draft::of(fact.clone(), TABLE_CLAIM, home(), &claim).stamped(&at),
            Draft::in_form(first.clone(), TABLE_TURN, home(), &said)
                .unwrap()
                .stamped(&at),
            Draft::in_form(next.clone(), TABLE_MESSAGE, home(), &later)
                .unwrap()
                .stamped(&at),
        ]
        .into(),
    );
    let body = pack_lens::body();
    let cx = call_of_a_person(home(), 2, Default::default());
    let lab = BodyAlone::new(&body, cx, rows, []);
    let draw = RenderArgs {
        what: RenderWhat::Slot(Slot {
            pack: pages::PACK,
            view: "overview".into(),
        }),
        surface: String::new(),
        if_none_match: None,
    };
    let drawn: Rendered = decode(&lab.call(&verbs::RENDER, encode(&draw)).unwrap().output);
    for (row, expected) in [
        (fact, claim.value),
        (first.clone(), said.text),
        (next, later.text),
    ] {
        assert!(drawn.render.contains(&expected));
        let whole = RefMakeArgs {
            row: row.clone(),
            locator: Locator::Whole,
        };
        let whole: LensRef = decode(&lab.call(&verbs::REF_MAKE, encode(&whole)).unwrap().output);
        assert!(drawn.refs.iter().any(|r| r.reference == whole));
        let resolved: RefResolved = decode(
            &lab.call(&verbs::REF_RESOLVE, encode(&whole))
                .unwrap()
                .output,
        );
        assert_eq!(resolved.snippet, expected);

        let locator = Locator::InForm {
            form: row.table.clone(),
            bytes: encode(&(3u64, 8u64)),
        };
        let args = RefMakeArgs { row, locator };
        let part: LensRef = decode(&lab.call(&verbs::REF_MAKE, encode(&args)).unwrap().output);
        let read: RefResolved =
            decode(&lab.call(&verbs::REF_RESOLVE, encode(&part)).unwrap().output);
        assert_eq!(read.snippet, "café");
        assert_ne!(part.pinned, whole.pinned);
        let key = &args.row;
        let exact = Id::of(
            pack_lens::PURPOSE_REF,
            &[
                key.table.as_str().as_bytes(),
                &key.key,
                &encode(&args.locator),
                "café".as_bytes(),
                &[],
            ],
        );
        assert_eq!(part.pinned, exact);
    }
    for (form, bytes) in [
        (TABLE_MESSAGE, encode(&(3u64, 8u64))),
        (TABLE_TURN, vec![3]),
        (TABLE_TURN, vec![3, 8, 0]),
        (TABLE_TURN, encode(&(3u64, 7u64))), // inside é
        (TABLE_TURN, encode(&(8u64, 3u64))),
        (TABLE_TURN, encode(&(3u64, u64::MAX))),
    ] {
        let args = RefMakeArgs {
            row: first.clone(),
            locator: Locator::InForm { form, bytes },
        };
        let error = lab.call(&verbs::REF_MAKE, encode(&args)).unwrap_err();
        assert_eq!(error.word, words::INPUT_UNREADABLE);
    }
}

#[test]
fn lens_reads_enforce_viewer_visibility_for_narrower_readers() {
    use crate::set_up::{bound, facet, file, notes_read, propose, tree, words as leaf};
    use core_gate::core_body::part_a::memory::SeenRow;
    use core_pack_api::rows::readers::Readers;
    use pack_lens::forms::{RenderArgs, RenderWhat, Rendered, Slot};
    use proofs_host::decode;

    let mut vault = vault();
    let member = vault.let_in("Ben", Some(facet()));
    let visible = note(&mut vault, None, facet(), "the garden opens at nine");
    let private = note(&mut vault, None, facet(), "the gate code");
    let sealed = note(&mut vault, None, facet(), "the alarm code");
    let owner = vault.owner_person().0;
    for (row, readers) in [
        (private, Readers::named([owner])),
        (sealed, Readers::level(level::SEALED)),
    ] {
        let args = RefMakeArgs {
            row: row.clone(),
            locator: Locator::Whole,
        };
        let made: LensRef = vault.owner(verbs::REF_MAKE, &args, facet());
        vault.hold_rows(&[row], readers);
        let make = refused(vault.call_as(&member.key, verbs::REF_MAKE, &args, facet()));
        let resolve = refused(vault.call_as(&member.key, verbs::REF_RESOLVE, &made, facet()));
        assert_eq!(make.word, words::NOT_VISIBLE);
        assert_eq!(resolve, make);
    }
    let args = RefMakeArgs {
        row: visible.clone(),
        locator: Locator::Whole,
    };
    let open: LensRef = vault.done_by(Some(member.key), verbs::REF_MAKE, &args, facet());
    let read: RefResolved = vault.done_by(Some(member.key), verbs::REF_RESOLVE, &open, facet());
    assert_eq!(read.snippet, "the garden opens at nine");
    let draw = RenderArgs {
        what: RenderWhat::Slot(Slot {
            pack: pages::PACK,
            view: "overview".into(),
        }),
        surface: String::new(),
        if_none_match: None,
    };
    let drawn: Rendered = vault.done_by(Some(member.key), verbs::RENDER, &draw, facet());
    assert!(drawn.render.contains(&read.snippet));
    assert!(!drawn.render.contains("the gate code"));
    assert!(!drawn.render.contains("the alarm code"));
    assert_eq!(drawn.refs.len(), 1);
    assert_eq!(drawn.refs[0].reference, open);

    // A named read goes through the Gate with the same reader, not the version's writer.
    let lens = file(
        "ledger",
        tree(bound(leaf("notes", "Notes"), "notes")),
        vec![notes_read("notes", 0)],
        vec![],
    );
    let version = propose(&mut vault, facet(), &lens).version;
    let named = RenderArgs {
        what: RenderWhat::Version(version),
        ..draw
    };
    let drawn: Rendered = vault.done_by(Some(member.key), verbs::RENDER, &named, facet());
    let rows: Vec<SeenRow> = decode(drawn.reads[0].output.as_deref().unwrap());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, visible);
}
