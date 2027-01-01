use crate::body::OffsetsOfARead;
use core_pack_api::rows::text_diff::smallest_change;
use crate::{body, declaration, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{CharId, DocumentRead, OpId, TextCursor};
use core_pack_api::layout::DocumentLayout;
use core_pack_api::rows::store::ReaderRule;
use core_pack_api::{Access, CompiledBody, Undo};
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("documents.unit_test");

#[test]
fn only_replacing_a_path_requires_the_risky_setting() {
    let d = declaration();
    core_pack::validate(&d).expect("the documents pack's declaration validates");
    assert_eq!(body().pin(), d.pin());
    for name in [keys::DIFF_WAIT, keys::REVIEW_EACH_FORK, keys::ALLOW_REPLACE] {
        let key = d.keys.iter().find(|k| k.name == name).unwrap();
        assert_eq!(key.clone().risky() == *key, name == keys::ALLOW_REPLACE);
    }
    assert_eq!(d.keys.iter().find(|k| k.name == keys::DIFF_WAIT).map(|k| k.default.clone()), Some(Value::Int(2000)), "today's wait is the default");
    assert_eq!(d.keys.iter().find(|k| k.name == keys::REVIEW_EACH_FORK).map(|k| k.default.clone()), Some(Value::Bool(false)));
    assert!(d.requests.shapes.is_empty() && d.ports_offered.is_empty() && d.jobs.is_empty(), "no request, no port, no job");
}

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

fn text() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop_oneof![Just('a'), Just('b'), Just(' '), Just('é'), Just('\n')], 0..40).prop_map(|chars| chars.into_iter().collect())

}

proptest! {
    #[test]
    fn the_smallest_change_of_a_whole_text_gives_the_text_and_is_the_smallest(base in text(), new in text()) {
        let (start, end, insert) = smallest_change(&base, &new);
        let chars: Vec<char> = base.chars().collect();
        prop_assert!(start <= end && end <= chars.len());
        let made: String = chars[..start].iter().copied().chain(insert.chars()).chain(chars[end..].iter().copied()).collect();
        prop_assert_eq!(&made, &new);
        let out = &chars[start..end];
        if let (Some(a), Some(b)) = (out.first().copied(), insert.chars().next()) {
            prop_assert_ne!(a, b, "a shared first character would be taken out and put in again");
        }
        if let (Some(a), Some(b)) = (out.last().copied(), insert.chars().next_back()) {
            prop_assert_ne!(a, b, "a shared last character would be taken out and put in again");
        }
        prop_assert_eq!(smallest_change(&base, &base), (chars.len(), chars.len(), String::new()));
    }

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

    #[test]
    fn quoted_spans_count_unicode_scalars_and_refuse_invalid_bounds(text in "[a-zé😀 ]{0,24}", a in 0usize..30, b in 0usize..30) {
        let chars: Vec<char> = text.chars().collect();
        use crate::anchored_edit::{quote_of_span, AnchorRefusal};
        let end = chars.len();
        for (start, stop) in [(a, b), (end, end), (0, end + 1), (end + 1, end + 1), (1, 0), (0, end)] {
            let expected = chars.get(start..stop)
                .map(|span| span.iter().collect::<String>())
                .ok_or(AnchorRefusal::SpanOutOfBounds);
            prop_assert_eq!(quote_of_span(&text, start, stop), expected);
        }
    }
}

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

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.6.0 12915a764b0ab46ec5dee94aa272aa2fa5da14e75513d9e9af936b1d2248a9ad");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
