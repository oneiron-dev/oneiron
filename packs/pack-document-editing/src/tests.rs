//! The declaration and the pure parts on their own. The ported rules are tested beside their code
//! (`anchored_edit`, `anchor_resolution`, `fork_settlement`, `receipt_admission`).

use crate::body::{OffsetsOfARead, entity_key, fork_key, head_move_key, proposal_key, smallest_change, strict_decode};
use crate::forms::{AcceptArgs, AcceptHow, Anchor, EditArgs, ForkRef, ForkState};
use crate::forms::{EditFile, EditOf, ForkArgs, ForkFile, ForkOf, Replace, ShippedFile};
use crate::{body, declaration, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::base::register::Name;
use core_pack_api::document::{CharId, DocumentId, DocumentRead, OpId, TextCursor, Version};
use core_pack_api::layout::DocumentLayout;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::ReaderRule;
use core_pack_api::{Access, CompiledBody, Undo};
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("documents.unit_test");

fn entity(n: &[u8]) -> EntityId {
    EntityId(Id::of(TEST, &[n]))
}

fn fork_of(entity: EntityId, n: &[u8]) -> DocumentId {
    DocumentId { entity, fork: Some(OpId(Id::of(TEST, &[n]))) }
}

#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_key_is_normal() {
    let d = declaration();
    core_pack::validate(&d).expect("the documents pack's declaration validates");
    assert_eq!(body().pin(), d.pin());
    assert_eq!(declaration().pin(), d.pin(), "the same declaration, the same pin");
    for name in [keys::DIFF_WAIT, keys::REVIEW_EACH_FORK, keys::ALLOW_REPLACE] {
        let key = d.keys.iter().find(|k| k.name == name).unwrap();
        assert_eq!(key.clone().risky() == *key, name == keys::ALLOW_REPLACE);
    }
    assert_eq!(d.keys.iter().find(|k| k.name == keys::DIFF_WAIT).map(|k| k.default.clone()), Some(Value::Int(2000)), "today's wait is the default");
    assert_eq!(d.keys.iter().find(|k| k.name == keys::REVIEW_EACH_FORK).map(|k| k.default.clone()), Some(Value::Bool(false)));
    assert!(d.requests.shapes.is_empty() && d.ports_offered.is_empty() && d.jobs.is_empty(), "no request, no port, no job");
}

/// A declaration that is true: every undo names a verb of this pack that is a write, the three kinds are cut by
/// the readers of their sources, and the one write that answers content is not kept.
#[test]
fn every_undo_names_a_write_of_this_pack_and_only_the_edit_answers_content() {
    let d = declaration();
    let writes: Vec<_> = d.verbs.iter().filter_map(|v| if let Access::Write { undo, .. } = &v.access { Some((v, undo)) } else { None }).collect();
    assert_eq!(writes.len(), 10);
    for (verb, undo) in &writes {
        let Undo::ByVerb { verb: undo } = undo else { panic!("{} names its undo", verb.name) };
        assert!(writes.iter().any(|(v, _)| &v.name == undo), "the undo of {} is a write of this pack", verb.name);
        assert_eq!(verb.answer_not_kept, verb.name == verbs::EDIT, "{}", verb.name);
    }
    assert_eq!(d.kinds.len(), 4);
    let (texts, tables): (Vec<_>, Vec<_>) = d.kinds.iter().partition(|k| k.name == kinds::TEXT);
    assert!(
        tables.iter().all(|k| k.readers == ReaderRule::ReadersOfSources && k.table == k.name),
        "each kind is a table of its own read by the readers of its entity"
    );
    let trees: Vec<_> = texts.iter().map(|k| k.document_layout).collect();
    assert_eq!(trees, [Some(DocumentLayout::Tree)], "the guide's forks are a text entity's");
    assert!(d.words.error_words.contains(&words::BASE_MOVED) && d.words.error_words.contains(&words::ANCHOR_DETACHED) && d.words.error_words.contains(&words::NOT_A_FORK));
}

/// Every row of the pack's sits under its entity's stored id and a part that begins with `/`: a scan by the
/// entity finds them, and no row of another entity.
#[test]
fn every_row_of_the_pack_is_keyed_under_its_entity() {
    let (a, b) = (entity(b"a"), entity(b"b"));
    let fork = fork_of(a, b"fork");
    let id = Id::of(TEST, &[b"an id"]);
    let prefix = [entity_key(a).key.as_slice(), b"/"].concat();
    for key in [fork_key(fork).expect("a fork has a row"), proposal_key(a, id), head_move_key(a, id)] {
        assert!(key.key.starts_with(&prefix), "{key:?}");
        assert!(!key.key.starts_with(&[entity_key(b).key.as_slice(), b"/"].concat()));
    }
    assert_eq!(fork_key(DocumentId::head(a)), None, "the head has no fork row");
    assert_eq!((fork_key(fork).unwrap().table, proposal_key(a, id).table, head_move_key(a, id).table), (kinds::FORK, kinds::PROPOSAL, kinds::HEAD_MOVE));
}

/// A form is read strictly: a byte past it refuses the call, and the forms other packs send read back as sent.
#[test]
fn a_form_reads_back_as_sent_and_a_byte_past_it_is_refused() {
    let page = entity(b"page");
    let cursor = |index| TextCursor { after: Some(CharId { op: OpId(Id::of(TEST, &[b"op"])), index }) };
    let anchor = Anchor { document: DocumentId::head(page), version: Version::of([OpId(Id::of(TEST, &[b"op"]))]), from: cursor(3), to: cursor(8), quote: "heron".into(), quote_hash: crate::anchored_edit::quote_hash("heron") };
    let edit = EditArgs { document: DocumentId::head(page), edits: vec![crate::forms::AnchoredEdit { placement: crate::forms::Placement::ReplaceQuotedSpan, anchor, text: "egret".into() }], sources: Vec::new() };
    let bytes = postcard::to_allocvec(&edit).unwrap();
    assert_eq!(strict_decode::<EditArgs>(&bytes).unwrap(), edit);
    let accept = AcceptArgs::Fork { fork: fork_of(page, b"fork"), how: AcceptHow::Switch };
    let mut bytes = postcard::to_allocvec(&accept).unwrap();
    assert_eq!(strict_decode::<AcceptArgs>(&bytes).unwrap(), accept);
    bytes.push(0);
    assert_eq!(strict_decode::<AcceptArgs>(&bytes).unwrap_err().word, words::INPUT_UNREADABLE);
    assert_eq!(strict_decode::<ForkRef>(&[]).unwrap_err().word, words::INPUT_UNREADABLE);
    assert!(ForkState::Rejected.is_archived() && ForkState::Withdrawn.is_archived());
    assert!(![ForkState::Open, ForkState::Merged, ForkState::Switched].iter().any(|s| s.is_archived()), "a merged or a switched fork is an end, never opened again");
}

/// A call that names a document or an entity has the bytes it always had. One that names a file reads back from its
/// bytes and from JSON and is never taken for the other, and one that names both, or neither, is no call.
#[test]
fn a_call_by_file_reads_back_and_a_plain_one_keeps_its_bytes() {
    let page = entity(b"page");
    let document = DocumentId::head(page);
    let edit = EditArgs { document, edits: Vec::new(), sources: vec![entity_key(page)] };
    let old = postcard::to_allocvec(&edit).unwrap();
    let read = strict_decode::<EditOf>(&old).unwrap();
    assert_eq!(postcard::to_allocvec(&read).unwrap(), old);
    assert!(matches!(read, EditOf::Document(call) if call.plain == edit && call.layout.is_none()));
    let fork = ForkArgs { entity: page, at: None, proposal: None, reason: Some("mine".into()) };
    let old = postcard::to_allocvec(&fork).unwrap();
    let read = strict_decode::<ForkOf>(&old).unwrap();
    assert_eq!(postcard::to_allocvec(&read).unwrap(), old);
    assert!(matches!(read, ForkOf::Document(call) if call.plain == fork && call.layout.is_none()));

    let file = ShippedFile { pack: Name::new("dreamer"), path: "programs/pass.md".into() };
    let replace = vec![Replace { quote: "ten".into(), text: "nine".into() }];
    let edit = EditOf::File(EditFile { file: file.clone(), replace, sources: Vec::new() });
    let mut bytes = postcard::to_allocvec(&edit).unwrap();
    assert_eq!(strict_decode::<EditOf>(&bytes).unwrap(), edit);
    bytes.push(0);
    assert!(strict_decode::<EditOf>(&bytes).is_err(), "a byte past the form refuses the call");
    let mut json = serde_json::to_value(&edit).unwrap();
    assert_eq!(serde_json::from_value::<EditOf>(json.clone()).unwrap(), edit);
    json["document"] = serde_json::to_value(document).unwrap();
    assert!(serde_json::from_value::<EditOf>(json).is_err(), "a document and a file");

    let fork = ForkOf::File(ForkFile { file, proposal: None, reason: Some("mine".into()) });
    let bytes = postcard::to_allocvec(&fork).unwrap();
    assert_eq!(strict_decode::<ForkOf>(&bytes).unwrap(), fork);
    let json = serde_json::to_value(&fork).unwrap();
    assert_eq!(serde_json::from_value::<ForkOf>(json).unwrap(), fork);
    let neither = serde_json::json!({ "reason": "mine" });
    assert!(serde_json::from_value::<ForkOf>(neither).is_err(), "neither an entity nor a file");
}

fn text() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop_oneof![Just('a'), Just('b'), Just(' '), Just('é'), Just('\n')], 0..40).prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    /// The one change of a whole new text: made on its base it gives the text, it takes out and puts in nothing
    /// that both texts share at its ends, and a text equal to its base changes nothing.
    #[test]
    fn the_smallest_change_of_a_whole_text_gives_the_text_and_is_the_smallest(base in text(), new in text()) {
        let (start, end, insert) = smallest_change(&base, &new);
        let chars: Vec<char> = base.chars().collect();
        prop_assert!(start <= end && end <= chars.len());
        let made: String = chars[..start].iter().copied().chain(insert.chars()).chain(chars[end..].iter().copied()).collect();
        prop_assert_eq!(&made, &new);
        let (out, put): (Vec<char>, Vec<char>) = (chars[start..end].to_vec(), insert.chars().collect());
        if let (Some(a), Some(b)) = (out.first(), put.first()) {
            prop_assert_ne!(a, b, "a shared first character would be taken out and put in again");
        }
        if let (Some(a), Some(b)) = (out.last(), put.last()) {
            prop_assert_ne!(a, b, "a shared last character would be taken out and put in again");
        }
        prop_assert_eq!(smallest_change(&base, &base), (chars.len(), chars.len(), String::new()));
    }
}

proptest! {
    /// The index an edit call builds once, for the cursors it names, answers as the read's own `offset`, for every
    /// cursor of the read (a text whose places come from several operations, in any order) and for a place the read
    /// does not hold.
    #[test]
    fn the_offsets_of_a_read_answer_as_its_own_offset_for_every_cursor_and_none_for_a_place_it_lacks(ops in proptest::collection::vec((0u8..4, 0u32..64), 0..40)) {
        let mut places: Vec<CharId> = ops.iter().map(|(op, index)| CharId { op: OpId(Id::of(TEST, &[&[*op]])), index: *index }).collect();
        // Keep the first occurrence in read order, even when duplicates are far apart.
        // Rejecting whole reads for those repeats exhausts the budget at 5,000 cases.
        let mut seen = std::collections::BTreeSet::new();
        places.retain(|place| seen.insert(*place));
        let read = DocumentRead { text: "x".repeat(places.len()), places, ..DocumentRead::default() };
        let lacking = TextCursor { after: Some(CharId { op: OpId(Id::of(TEST, &[b"no such operation"])), index: 0 }) };
        let cursors: Vec<TextCursor> = (0..=read.places.len() + 1).map(|at| read.cursor(at)).chain([lacking]).collect();
        let offsets = OffsetsOfARead::of(&read, &cursors);
        for cursor in &cursors {
            prop_assert_eq!(offsets.of_cursor(cursor), read.offset(cursor));
        }
        prop_assert_eq!((offsets.of_cursor(&lacking), read.offset(&lacking)), (None, None));
        // Named alone, each cursor reads the same: the index holds what the call names, nothing it does not.
        for cursor in &cursors {
            prop_assert_eq!(OffsetsOfARead::of(&read, [cursor]).of_cursor(cursor), read.offset(cursor));
        }
    }
}

proptest! {
    /// A span read through the index of the offsets a call names is the span the characters give, and one past the
    /// text is out of bounds, as `quote_of_span` was before the index.
    #[test]
    fn a_span_read_through_the_index_of_the_named_offsets_is_the_span_of_the_characters(text in "[a-zé😀 ]{0,24}", a in 0usize..30, b in 0usize..30) {
        let chars: Vec<char> = text.chars().collect();
        let index = crate::anchored_edit::CharIndex::at(&text, [a, b]);
        let expected = (a <= b && b <= chars.len()).then(|| chars[a..b].iter().collect::<String>());
        prop_assert_eq!(index.span(a, b).ok().map(str::to_owned), expected);
    }
}

/// The version rose (0.1.0 landed, 0.2.0 here: three error words, a stored field, the meaning of a whole text on a
/// moved base), and a proposal row of the LANDED form reads in the new one as opened by a writer of unknown class
/// (`opener_class: None`); a verdict from that same actor is judged by the class Memory proves for it now
/// (`verdict_is_not_the_openers`). The install of 0.2.0
/// OVER a vault holding 0.1.0 rows is NOT PASSED: CODEH-N4 (the core's upgrade of an installed pack) is not here.
#[test]
fn a_landed_proposal_row_reads_as_of_unknown_class_and_the_install_over_the_landed_version_waits_for_codeh_n4() {
    use core_pack_api::decls::grant::Holder;
    #[derive(serde::Serialize)]
    struct LandedProposalRow {
        proposal: Id,
        opener: Holder,
        reason: Option<String>,
    }
    assert!(crate::VERSION > core_pack_api::Version::new(0, 1, 0), "the declaration changed: its version rose");
    let opener = Holder { kind: core_pack_api::decls::grant::HolderKind::Person, id: Id::of(Purpose::new("documents.test"), &[b"an opener"]) };
    let landed = LandedProposalRow { proposal: Id::of(Purpose::new("documents.test"), &[b"a proposal"]), opener, reason: Some("a reason".into()) };
    let read: crate::forms::ProposalRow = core_pack_api::rows::form::decode(&core_pack_api::rows::form::encode(&landed).unwrap()).expect("a landed row reads");
    assert_eq!((read.opener, read.reason.as_deref(), read.opener_class), (opener, Some("a reason"), None));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.6.0 12915a764b0ab46ec5dee94aa272aa2fa5da14e75513d9e9af936b1d2248a9ad");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
