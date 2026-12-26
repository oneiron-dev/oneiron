//! The declaration, and the properties of the body's pure parts (the ported rules carry theirs in their modules).

use crate::body::hooks::sealed_head;
use crate::body::note::{
    EXTRACTIONS, LEVELS, Note, RETENTIONS, SEALS, fields_of, hangs_on, hex_of_id, id_of_hex,
    of_word, word_of,
};
use crate::body::pad::with_line_marked;
use crate::body::reads::record_for_the_writer;
use crate::brief_citation::edit_crosses_cited_span;
use crate::forms::{DiaryReadArgs, NoteNamed, ReadRecord, ReviewNextArgs};
use crate::note_kinds::{
    Extraction, KindDefaults, Level, NoteOverrides, Retention, Seal, check_kind_registration,
    check_person_registration,
};
use crate::pad_lines::{PadMark, pad_lines};
use crate::{declaration, kinds, leans_on};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::document::{DocumentId, OpId};
use core_pack_api::rows::memory::{EntityBody, EntityId};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey, Stamp, View};
use core_pack_api::{ActInput, HookOutcome, HookPoint, Phase, ReadLogged};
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
    // The Gate records EVERY call of a verb it logs, so the reads that open notes are none of them: it logs the view of
    // an archived note, and the one verb this pack's own body calls where the log of opens is on. Into the pack's own table.
    let logged: Vec<&Name> = d.verbs.iter().filter(|verb| verb.logged_in.is_some()).map(|verb| &verb.name).collect();
    assert_eq!(
        logged,
        vec![
            &crate::verbs::ARCHIVED_VIEW,
            &crate::verbs::LOCKED_ACCESS_RECORD,
        ]
    );
    assert!(d.verbs.iter().all(|verb| verb.logged_in.as_ref().is_none_or(|kind| kind == &kinds::READ_RECORD)));
    // No job deletes: the pack asks for no power to delete or erase a row of Memory's.
    assert!(d.grant_asked.powers.iter().all(|power| !matches!(power.as_str(), "memory.delete" | "memory.delete_own" | "memory.erase")), "{:?}", d.grant_asked.powers);
}

/// A row of `notes.read_record` as the Gate leaves it: `reader` called `verb` with `asked` at `at`.
fn a_recorded_read<T: serde::Serialize>(verb: Name, reader: Id, at: u64, asked: &T) -> Row {
    let asked = postcard::to_allocvec(asked).expect("plain data");
    let (actor, at) = (Holder::person(reader), Moment(at));
    let logged = ReadLogged { verb, actor, for_whom: actor, at, asked };
    let body = core_pack_api::rows::form::encode(&logged).expect("a stored form");
    a_row(kinds::READ_RECORD, body)
}

/// The rows a vault holds from before the record was a Setting's, when every `notes.diary.read` and every
/// `notes.review.next` was recorded, still tell a writer who read her note; one with no reason is told like any other.
#[test]
fn a_writer_is_told_of_each_record_of_her_note_with_or_without_a_reason_and_of_the_rows_an_older_version_left() {
    let (note, writer, reader) = (id(10), id(1), id(20));
    let told = |row: &Row| record_for_the_writer(note, writer, Some(Moment(50)), row);
    let record = |at, reason: &str| {
        let (at, reason) = (Moment(at), reason.to_owned());
        Some(ReadRecord { note, reader, at, reason })
    };
    let open = |note, reason: &str| DiaryReadArgs { note, reason: reason.into() };
    for verb in [crate::verbs::LOCKED_ACCESS_RECORD, crate::verbs::DIARY_READ] {
        for (stated, kept) in [("", ""), (" to see ", "to see")] {
            let row = a_recorded_read(verb.clone(), reader, 60, &open(note, stated));
            assert_eq!(told(&row), record(60, kept), "{verb}: {stated:?}");
        }
        let another = a_recorded_read(verb.clone(), reader, 60, &open(id(11), "to see"));
        assert_eq!(told(&another), None, "{verb}: a record of another note");
    }
    // A review's row names no note: it is a read of this one by another, from the note's seal on.
    let asked = ReviewNextArgs::default();
    let review = |by, at| a_recorded_read(crate::verbs::REVIEW_NEXT, by, at, &asked);
    assert_eq!(told(&review(reader, 50)), record(50, crate::verbs::REVIEW_NEXT.as_str()));
    assert_eq!(told(&review(reader, 49)), None, "before the seal it was handed to nobody");
    assert_eq!(told(&review(writer, 60)), None, "her own review");
    let never_handed = record_for_the_writer(note, writer, None, &review(reader, 60));
    assert_eq!(never_handed, None, "a note no review hands out");
    // The archive's own row is the review of the archive's, and a row that does not read tells nothing.
    let archived = a_recorded_read(crate::verbs::ARCHIVED_VIEW, reader, 60, &NoteNamed { note });
    assert_eq!(told(&archived), None);
    assert_eq!(told(&a_row(kinds::READ_RECORD, vec![0xff; 5])), None);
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

/// The hook `notes.sealed_head` reads the Gate's frame, then the LEADING id of the call's arguments and nothing
/// after it (its calls through the real Gate are `tests/notes/sealed_head.rs`). So whatever bytes follow the id (a
/// field `document-editing` adds, as it added `sources` and `proposal`) an edit of an entity with no seal continues
/// and an edit of a sealed head is stopped; only a frame or an id that does not read is stopped as unreadable.
#[test]
fn the_hook_reads_the_frame_and_the_leading_id_alone_so_no_later_byte_stops_an_edit_of_an_unsealed_entity_or_lets_a_sealed_head_move() {
    let (sealed, open) = (id(10), id(11));
    let view = Rows(vec![(hangs_on(kinds::SEAL, sealed, "/seal"), a_row(kinds::SEAL, Vec::new()))]);
    let framed = |verb: &Name, args: Vec<u8>| HookPoint { verb: verb.clone(), phase: Phase::Before, args: ActInput { args, ..ActInput::default() }.encode(), result: None };
    let answer = |verb: &Name, args: Vec<u8>| match sealed_head(&view, &framed(verb, args)) {
        HookOutcome::Continue => "continue",
        HookOutcome::Skip { reason } if reason.starts_with(crate::words::SEALED.as_str()) => "sealed",
        HookOutcome::Skip { reason } if reason.starts_with(crate::words::EDIT_UNREADABLE.as_str()) => "unreadable",
        other => panic!("an outcome the hook does not declare: {other:?}"),
    };
    let fork = DocumentId { entity: EntityId(sealed), fork: Some(OpId::of(&[b"a fork"])) };
    for rest in [Vec::new(), vec![0u8], vec![0xff; 40]] {
        let with = |lead: Vec<u8>| [lead, rest.clone()].concat();
        let document = |document: DocumentId| with(postcard::to_allocvec(&document).expect("plain data"));
        let entity = |entity| with(postcard::to_allocvec(&EntityId(entity)).expect("plain data"));
        assert_eq!((answer(&leans_on::DOCUMENTS_EDIT, document(DocumentId::head(EntityId(open)))), answer(&leans_on::DOCUMENTS_WRITE_WHOLE, entity(open))), ("continue", "continue"), "after the id: {rest:?}");
        assert_eq!((answer(&leans_on::DOCUMENTS_EDIT, document(DocumentId::head(EntityId(sealed)))), answer(&leans_on::DOCUMENTS_WRITE_WHOLE, entity(sealed))), ("sealed", "sealed"), "after the id: {rest:?}");
        assert_eq!(answer(&leans_on::DOCUMENTS_EDIT, document(fork)), "continue", "a fork of a sealed note is edited");
    }
    for verb in [leans_on::DOCUMENTS_EDIT, leans_on::DOCUMENTS_WRITE_WHOLE] {
        assert_eq!(answer(&verb, vec![0xff; 3]), "unreadable", "no id reads");
        assert_eq!(answer(&verb, Vec::new()), "unreadable", "no id at all");
        // The bare form with no frame around it, as no real call carries it: never read as an edit.
        let bare = HookPoint { verb: verb.clone(), phase: Phase::Before, args: postcard::to_allocvec(&DocumentId::head(EntityId(open))).expect("plain data"), result: None };
        assert!(matches!(sealed_head(&view, &bare), HookOutcome::Skip { .. }), "{verb}: bytes that are no frame are stopped");
    }
    // A verb the hook is not declared before is none of its business, whatever its bytes.
    assert_eq!(sealed_head(&view, &HookPoint { verb: Name::new("documents.read"), phase: Phase::Before, args: vec![0xff; 3], result: None }), HookOutcome::Continue);
    assert!(declaration().words.error_words.contains(&crate::words::EDIT_UNREADABLE) && declaration().words.error_words.contains(&crate::words::SEALED), "both words are declared");
}

/// FIX 2419, the review's side: a row of `notes.read_record` that this pack cannot read as a read of one note
/// counts as a read of EVERY note at its moment, so no note is proposed for deletion on a record nobody can read;
/// and a read in the very millisecond of the archive counts.
#[test]
fn a_read_record_that_does_not_decode_counts_as_a_read_of_every_note_from_its_moment_on_and_a_read_in_the_millisecond_of_the_archive_counts() {
    let mut reads = crate::body::reads::RecordedReads::default();
    assert!(!reads.read_since(id(10), Moment(0)), "no record, no read");
    // `a_row` stamps its rows at moment 7.
    reads.count(&a_row(kinds::READ_RECORD, vec![0xff; 5]));
    assert!(reads.read_since(id(10), Moment(3)) && reads.read_since(id(11), Moment(3)), "every note counts as read since an earlier archive");
    assert!(reads.read_since(id(10), Moment(7)), "the same millisecond counts");
    assert!(!reads.read_since(id(10), Moment(8)), "a record from before the archive is no read since it");
}

/// FIX 2419 with a review recorded, as every one was before the record was a Setting's: its row names no note, and a
/// review reads live notes alone, so it is a read of no archived note. A recorded open is a read of the note it names.
#[test]
fn an_older_versions_row_of_a_review_is_no_read_of_an_archived_note_and_a_recorded_open_is_one_of_the_note_it_names() {
    let mut reads = crate::body::reads::RecordedReads::default();
    let review = ReviewNextArgs::default();
    reads.count(&a_recorded_read(crate::verbs::REVIEW_NEXT, id(20), 60, &review));
    assert!(!reads.read_since(id(10), Moment(0)), "a review");
    let opens = [
        (crate::verbs::DIARY_READ, 10),
        (crate::verbs::LOCKED_ACCESS_RECORD, 11),
    ];
    for (verb, note) in opens {
        let open = DiaryReadArgs {
            note: id(note),
            reason: String::new(),
        };
        reads.count(&a_recorded_read(verb, id(20), 60, &open));
        assert!(reads.read_since(id(note), Moment(60)));
        assert!(!reads.read_since(id(note), Moment(61)));
    }
    assert!(!reads.read_since(id(12), Moment(0)), "a note no record names");
}

#[test]
fn with_line_marked_preserves_blank_lines_and_untouched_terminators() {
    let text = "\n[keep] first\r\n \t\r\n[-] second\n\n[-] last";
    let marked = with_line_marked(text, 1, Some(PadMark::Scratch), true).unwrap();
    assert_eq!(
        marked,
        Some(text.replace("[-] second", "[pin scratch] second"))
    );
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
        let defaults = KindDefaults {
            extraction: EXTRACTIONS[e].1,
            level: LEVELS[l].1,
            retention: RETENTIONS[r].1,
            archive_after_days: days,
            seal: Seal::Writer,
        };
        let agree = matches!(
            (defaults.retention, days),
            (Retention::ArchiveAfterDays, Some(1..))
                | (Retention::Durable | Retention::SessionSealed, None)
        );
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
    fn the_words_of_a_kinds_values_read_back(
        e in 0usize..4,
        l in 0usize..4,
        r in 0usize..3,
        s in 0usize..2,
        noise in "[A-Z]{1,8}",
    ) {
        prop_assert_eq!(of_word(&EXTRACTIONS, word_of(&EXTRACTIONS, EXTRACTIONS[e].1)), Some(EXTRACTIONS[e].1));
        prop_assert_eq!(of_word(&LEVELS, word_of(&LEVELS, LEVELS[l].1)), Some(LEVELS[l].1));
        prop_assert_eq!(of_word(&RETENTIONS, word_of(&RETENTIONS, RETENTIONS[r].1)), Some(RETENTIONS[r].1));
        prop_assert_eq!(of_word(&SEALS, word_of(&SEALS, SEALS[s].1)), Some(SEALS[s].1));
        prop_assert_eq!(of_word::<Extraction>(&EXTRACTIONS, &noise), None);
        prop_assert_eq!(of_word::<Level>(&LEVELS, &noise), None);
        prop_assert_eq!(of_word::<Seal>(&SEALS, &noise), None);
    }
}

/// `ListArgs` still decodes the 6-field postcard literal kept in `pack-context-board/presets/start.json`,
/// and defaults `approved_only` and `include_above` to false in both postcard and JSON.
#[test]
fn list_args_decodes_older_six_field_postcard_and_empty_json() {
    let six_fields: &[u8] = &[0, 1, 7, 99, 104, 97, 114, 116, 101, 114, 0, 1, 4, 0, 0];
    let parsed: crate::forms::ListArgs =
        postcard::from_bytes(six_fields).expect("older 6-field ListArgs");
    assert_eq!(parsed.tag.as_deref(), Some("charter"));
    assert_eq!(parsed.count, Some(4));
    assert!(!parsed.approved_only && !parsed.include_above);

    let from_json: crate::forms::ListArgs = serde_json::from_str("{}").expect("empty json");
    assert_eq!(from_json, crate::forms::ListArgs::default());

    let both = crate::forms::ListArgs {
        approved_only: true,
        include_above: true,
        ..crate::forms::ListArgs::default()
    };
    let bytes = postcard::to_allocvec(&both).unwrap();
    let roundtrip: crate::forms::ListArgs = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(roundtrip, both);
}

/// `notes.approve` names the note entity it acts on (readable via `notes.list`) so the Gate holds
/// a call by a reader without `notes.approve` on the Check-in ladder; other verbs and bad bytes return `None`.
#[test]
fn approve_is_made_on_its_note_entity() {
    use core_pack_api::CompiledBody;
    let body = crate::body::NotesBody::new();
    let note_id = Id::of(Purpose::new("test.notes.made_on"), &[b"conduct-1"]);
    let bytes = postcard::to_allocvec(&NoteNamed { note: note_id }).unwrap();
    let on = body
        .made_on(&crate::verbs::APPROVE, &bytes)
        .expect("notes.approve is made on its note");
    assert_eq!(on.read, crate::verbs::LIST);
    assert_eq!(on.rows, vec![crate::body::note::note_key(note_id)]);
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert_eq!(body.made_on(&crate::verbs::APPROVE, &trailing), None);
    assert_eq!(body.made_on(&crate::verbs::APPROVE, &bytes[..4]), None);
    assert_eq!(body.made_on(&crate::verbs::SEAL, &bytes), None);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.15.0 072f76480e389aab420135b370e56d79740559c071c7dffa905977180e24d5d0",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
