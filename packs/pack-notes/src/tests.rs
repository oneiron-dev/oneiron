//! The declaration, and the properties of the body's pure parts (the ported rules carry theirs in their modules).

use crate::body::hooks::{Anchor, AnchoredEdit, EditArgs, Placement, WriteWholeArgs, sealed_head};
use crate::body::note::{EXTRACTIONS, LEVELS, Note, RETENTIONS, fields_of, hangs_on, hex_of_id, id_of_hex, of_word, word_of};
use crate::body::pad::with_line_marked;
use crate::brief_citation::edit_crosses_cited_span;
use crate::note_kinds::{Extraction, KindDefaults, Level, NoteOverrides, Retention, check_kind_registration, check_person_registration};
use crate::pad_lines::{PadMark, pad_lines};
use crate::{declaration, kinds, leans_on};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::document::{DocumentId, OpId, TextCursor, Version};
use core_pack_api::rows::memory::{EntityBody, EntityId};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey, Stamp, View};
use core_pack_api::{HookOutcome, HookPoint, Phase};
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("notes.unit_test");

fn id(of: u64) -> Id {
    Id::of(TEST, &[&of.to_le_bytes()])
}

fn a_row(kind: Name, body: Vec<u8>) -> Row {
    Row::new(kind, Place::whole_world(id(0)), Stamp { who: id(1), when: Moment(7), basis: id(2), machine: id(3) }, body)
}

#[test]
fn the_declaration_pins_the_same_twice_and_every_undo_and_every_job_names_a_declared_verb() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    for verb in &d.verbs {
        if let core_pack_api::Access::Write { undo, .. } = &verb.access {
            if let Some(by) = undo.verb() {
                assert!(d.verbs.iter().any(|v| &v.name == by), "{} names the undo {by}, which is no verb of the pack", verb.name);
            }
        }
    }
    for job in &d.jobs {
        assert!(d.verbs.iter().any(|v| v.name == job.name) && d.grant_asked.powers.contains(&job.name), "the job {} is a verb and a power the pack asks for", job.name);
    }
    // Every key is NORMAL (the brief's ruling).
    assert!(d.keys.iter().all(|key| key.set_by.is_normal()));
    // `notes.create` calls no model and no other pack: it declares no port its body may call, and the Gate lets a
    // body call no port its verb does not declare. The pack declares none at all, and offers none.
    assert!(d.verbs.iter().all(|verb| verb.ports.is_empty()), "no verb of the pack calls a port");
    // The two reads the Gate records are the diary's and the archive's, into the pack's own table.
    let logged: Vec<&Name> = d.verbs.iter().filter(|verb| verb.logged_in.is_some()).map(|verb| &verb.name).collect();
    assert_eq!(logged, vec![&crate::verbs::ARCHIVED_VIEW, &crate::verbs::DIARY_READ]);
    assert!(d.verbs.iter().all(|verb| verb.logged_in.as_ref().is_none_or(|kind| kind == &kinds::READ_RECORD)));
    // No job deletes: the pack asks for no power to delete or erase a row of Memory's.
    assert!(d.grant_asked.powers.iter().all(|power| !matches!(power.as_str(), "memory.delete" | "memory.delete_own" | "memory.erase")), "{:?}", d.grant_asked.powers);
}

/// A view of one row, for the hook: the seal's row of one note, or nothing.
struct Rows(Vec<(RowKey, Row)>);

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, row)| row.clone())
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.iter().filter(|(k, _)| &k.table == table && k.key.starts_with(prefix)).map(|(k, row)| (k.key.clone(), row.clone())).collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

/// The rule of the hook `notes.sealed_head` (FIX 2401), on the forms `document-editing` hands a hook: an edit of
/// the head of a sealed note is not run; an edit of a fork of it, of an unsealed note, an edit that moves nothing
/// and another verb continue.
#[test]
fn fix_2401_an_edit_of_a_sealed_notes_head_is_stopped_and_an_edit_of_its_fork_and_of_an_unsealed_note_continue() {
    let (sealed, open) = (id(10), id(11));
    let view = Rows(vec![(hangs_on(kinds::SEAL, sealed, "/seal"), a_row(kinds::SEAL, Vec::new()))]);
    let anchor = |document| Anchor { document, version: Version::default(), from: TextCursor { after: None }, to: TextCursor { after: None }, quote: String::new(), quote_hash: [0; 32] };
    let edit = |document: DocumentId, edits: usize| HookPoint { verb: leans_on::DOCUMENTS_EDIT, phase: Phase::Before, args: postcard::to_allocvec(&EditArgs { document, edits: (0..edits).map(|_| AnchoredEdit { placement: Placement::InsertAfterAnchor, anchor: anchor(document), text: "more".into() }).collect(), sources: Vec::new() }).expect("plain data"), result: None };
    let whole = |entity| HookPoint { verb: leans_on::DOCUMENTS_WRITE_WHOLE, phase: Phase::Before, args: postcard::to_allocvec(&WriteWholeArgs { entity: EntityId(entity), base: None, text: "all new".into(), reason: None, sources: Vec::new() }).expect("plain data"), result: None };
    let head = |entity| DocumentId::head(EntityId(entity));
    let fork = DocumentId { entity: EntityId(sealed), fork: Some(OpId::of(&[b"a fork"])) };
    let stopped = |point: &HookPoint| matches!(sealed_head(&view, point), HookOutcome::Skip { .. });
    assert!(stopped(&edit(head(sealed), 1)) && stopped(&whole(sealed)), "the sealed head does not move");
    assert!(!stopped(&edit(fork, 1)), "a fork of a sealed note is edited");
    assert!(!stopped(&edit(head(open), 1)) && !stopped(&whole(open)), "an unsealed note is edited");
    assert!(!stopped(&edit(head(sealed), 0)), "an edit that moves nothing continues");
    assert!(!stopped(&HookPoint { verb: Name::new("documents.read"), ..edit(head(sealed), 1) }), "another verb continues");
}

/// The hook fails SHUT: a call of `documents.edit` or `documents.write_whole` that does not read as the form this
/// pack holds, to its last byte, is not run and the reason names the declared word. So a field `document-editing`
/// adds to a form (as it added `sources`) stops every edit loudly, and never lets a sealed head move in silence.
#[test]
fn a_call_of_documents_edit_or_documents_write_whole_that_the_hook_cannot_read_is_skipped_with_notes_edit_unreadable_and_never_continued() {
    let sealed = id(10);
    let view = Rows(vec![(hangs_on(kinds::SEAL, sealed, "/seal"), a_row(kinds::SEAL, Vec::new()))]);
    let whole = postcard::to_allocvec(&WriteWholeArgs { entity: EntityId(sealed), base: None, text: "all new".into(), reason: None, sources: Vec::new() }).expect("plain data");
    let edit = postcard::to_allocvec(&EditArgs { document: DocumentId::head(EntityId(id(11))), edits: Vec::new(), sources: Vec::new() }).expect("plain data");
    // The form as a later issue might send it: one more field after the last one this copy knows.
    let with_one_more_field = |bytes: &[u8]| [bytes, &[0u8]].concat();
    let without_its_last_field = |bytes: &[u8]| bytes[..bytes.len() - 1].to_vec();
    for (verb, args) in [(leans_on::DOCUMENTS_WRITE_WHOLE, &whole), (leans_on::DOCUMENTS_EDIT, &edit)] {
        for unreadable in [vec![0xff; 3], Vec::new(), with_one_more_field(args), without_its_last_field(args)] {
            let point = HookPoint { verb: verb.clone(), phase: Phase::Before, args: unreadable.clone(), result: None };
            match sealed_head(&view, &point) {
                HookOutcome::Skip { reason } => assert!(reason.starts_with(crate::words::EDIT_UNREADABLE.as_str()), "{reason}"),
                other => panic!("{verb} with {unreadable:?} was not stopped: {other:?}"),
            }
        }
        let readable = HookPoint { verb: verb.clone(), phase: Phase::Before, args: args.clone(), result: None };
        assert_eq!(matches!(sealed_head(&view, &readable), HookOutcome::Skip { .. }), verb == leans_on::DOCUMENTS_WRITE_WHOLE, "the form as it stands reads: the sealed head stops, the empty edit of an open note continues");
    }
    // A verb the hook is not declared before is none of its business, whatever its bytes.
    assert_eq!(sealed_head(&view, &HookPoint { verb: Name::new("documents.read"), phase: Phase::Before, args: vec![0xff; 3], result: None }), HookOutcome::Continue);
    assert!(declaration().words.error_words.contains(&crate::words::EDIT_UNREADABLE), "the word is declared");
}

fn overrides() -> impl Strategy<Value = NoteOverrides> {
    (proptest::option::of(0usize..4), proptest::option::of(0usize..4), proptest::option::of(0usize..3), proptest::option::of(1u32..5000)).prop_map(|(e, l, r, days)| NoteOverrides {
        extraction: e.map(|i| EXTRACTIONS[i].1),
        level: l.map(|i| LEVELS[i].1),
        retention: r.map(|i| RETENTIONS[i].1),
        archive_after_days: days,
    })
}

proptest! {
    /// A note's facts read back from its entity's fields as they were written; a fact that is empty is left out.
    #[test]
    fn a_notes_kind_tags_targets_run_and_overrides_read_back_from_its_fields(kind in "[a-z]{1,12}(/[a-z]{1,8})?", tags in proptest::collection::vec("[a-zA-Z0-9 _-]{1,16}", 0..5), about in proptest::collection::vec(any::<u64>(), 0..5), run in proptest::option::of(any::<u64>()), overrides in overrides()) {
        let about: Vec<Id> = about.into_iter().map(id).collect();
        let fields = fields_of(&kind, &tags, &about, &overrides, run.map(id));
        prop_assert!(fields.values().all(|value| !value.is_empty()));
        let body = EntityBody { fields, ..EntityBody::new(kinds::NOTE, "a title") };
        let note = Note { id: id(9), row: a_row(kinds::NOTE, Vec::new()), body };
        prop_assert_eq!(note.kind(), kind.as_str());
        prop_assert_eq!(note.tags(), tags);
        prop_assert_eq!(note.about(), about);
        prop_assert_eq!(note.overrides(), overrides);
        prop_assert_eq!(note.body.fields.get("run").and_then(|hex| id_of_hex(hex)), run.map(id));
    }

    /// An id reads back from its hex, and a word that is no id's hex reads as none.
    #[test]
    fn an_id_reads_back_from_the_hex_a_field_holds(of in any::<u64>(), noise in "[g-z]{0,70}") {
        prop_assert_eq!(id_of_hex(&hex_of_id(&id(of))), Some(id(of)));
        prop_assert_eq!(id_of_hex(&noise), None);
    }

    /// Marking one line of a pad changes that line's head and nothing else: every other line stays byte for byte,
    /// the line's own text stays, the count of lines stays; a line past the end changes nothing.
    #[test]
    fn marking_a_line_of_a_pad_keeps_every_other_line_and_the_lines_own_text(lines in proptest::collection::vec("[a-zA-Z0-9][a-zA-Z0-9 ,.]{0,30}", 1..8), pick in 0u32..10, mark in proptest::option::of(any::<bool>()), pin in any::<bool>()) {
        let text: String = lines.iter().map(|line| format!("[-] {}\n", line.trim())).collect();
        let mark = mark.map(|keep| if keep { PadMark::Keep } else { PadMark::Scratch });
        let marked = with_line_marked(&text, pick, mark, pin).expect("a line that holds text is marked");
        if pick as usize >= lines.len() {
            prop_assert_eq!(marked, None);
        } else {
            let marked = marked.expect("the pad has the line");
            let (before, after): (Vec<_>, Vec<_>) = (pad_lines(&text).collect(), pad_lines(&marked).collect());
            prop_assert_eq!(before.len(), after.len());
            for (i, (was, is)) in before.iter().zip(&after).enumerate() {
                prop_assert_eq!(was.text, is.text);
                if i == pick as usize {
                    prop_assert_eq!((is.mark, is.pin), (mark, pin));
                } else {
                    prop_assert_eq!((is.mark, is.pin), (was.mark, was.pin));
                }
            }
        }
    }

    /// An edit crosses a cited passage exactly where a replaced character is a cited one; the order of an edit's
    /// two ends does not matter.
    #[test]
    fn an_edit_crosses_a_cited_span_exactly_where_they_share_a_character(a in 0u32..40, b in 0u32..40, from in 0u32..40, len in 1u32..20) {
        let cited = (from, from + len);
        let shares = (a.min(b)..a.max(b)).any(|at| cited.0 <= at && at < cited.1);
        if a != b {
            prop_assert_eq!(edit_crosses_cited_span((a, b), cited), shares);
        }
        prop_assert_eq!(edit_crosses_cited_span((a, b), cited), edit_crosses_cited_span((b, a), cited));
    }

    /// A person registers what a pack may register under its own name, and also a plain name; neither registers
    /// days without the retention that names them, nor a shipped kind with other defaults.
    #[test]
    fn a_persons_registration_takes_every_kind_a_pack_may_register_and_refuses_days_that_do_not_agree(tag in "[a-z]{1,10}", e in 0usize..4, l in 0usize..4, r in 0usize..3, days in proptest::option::of(0u32..400)) {
        let defaults = KindDefaults { extraction: EXTRACTIONS[e].1, level: LEVELS[l].1, retention: RETENTIONS[r].1, archive_after_days: days };
        let agree = (defaults.retention == Retention::ArchiveAfterDays) == days.is_some_and(|days| days > 0);
        let under_pack = format!("planner/{tag}");
        prop_assert_eq!(check_kind_registration("planner", &under_pack, &defaults).is_ok(), agree);
        prop_assert_eq!(check_person_registration(&under_pack, &defaults).is_ok(), agree);
        prop_assert!(check_kind_registration("planner", &tag, &defaults).is_err() || crate::note_kinds::shipped_kind_defaults(&tag).is_some(), "a pack registers no plain name");
        if crate::note_kinds::shipped_kind_defaults(&tag).is_none() {
            prop_assert_eq!(check_person_registration(&tag, &defaults).is_ok(), agree);
        }
    }

    /// The word of each of a kind's three values reads back, and a word that is none reads as none.
    #[test]
    fn the_words_of_a_kinds_values_read_back(e in 0usize..4, l in 0usize..4, r in 0usize..3, noise in "[A-Z]{1,8}") {
        prop_assert_eq!(of_word(&EXTRACTIONS, word_of(&EXTRACTIONS, EXTRACTIONS[e].1)), Some(EXTRACTIONS[e].1));
        prop_assert_eq!(of_word(&LEVELS, word_of(&LEVELS, LEVELS[l].1)), Some(LEVELS[l].1));
        prop_assert_eq!(of_word(&RETENTIONS, word_of(&RETENTIONS, RETENTIONS[r].1)), Some(RETENTIONS[r].1));
        prop_assert_eq!(of_word::<Extraction>(&EXTRACTIONS, &noise), None);
        prop_assert_eq!(of_word::<Level>(&LEVELS, &noise), None);
    }
}
