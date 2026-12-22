//! Proof for row `carried-notes-follow-their-kinds-level`:
//! - Seeds a vault moved in under the old `writer_only` move tool with 50 `memory` notes and
//!   20 `document` work texts plus holder-locked notes (a `diary` note and explicitly writer-locked
//!   `memory` and `plan` notes).
//! - Confirms a second member at the same place cannot read those 70 notes before the Owner command.
//! - Runs the Owner command once -> confirms the second member lists, reads whole, and searches
//!   all 70 notes (id, text, and original writer preserved), all holder-locked notes remain
//!   untouched, and zero `memory.owner_access` records were written.
//! - Runs the Owner command a second time -> confirms idempotency (`0` modified, every row version
//!   unchanged, all 70 still identical and readable).
//! - Confirms the original writer still lists, edits (`notes.edit`), and deletes
//!   (`memory.delete_own`) the opened notes as before.
//! - Also confirms a holder can open its own locked note directly through `memory.open_held` while
//!   a non-holder non-Owner is refused.

use core_gate::core_body::part_a::memory::{
    DELETE_OWN, FieldMatch, OPEN_HELD, OWNER_ACCESS, OpenHeldArgs, OpenHeldDone, READ_BY_PLACE,
    SeenRow, TableSelection,
};
use core_gate::core_body::part_a::setting::{
    Change as SettingChange, READ_AT_ROW, RowSlot, RowSlotValue, SET_AT_ROW, ValueInForce,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    OwnerAccess, Source, TABLE_ENTITY, TABLE_HOLDERS, TABLE_OWNER_ACCESS,
};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
const AS_THE_KIND_SAYS: &str = "kind";
use core_pack_api::ActInput;
use pack_notes::forms::{
    BriefView, CreateArgs, Created, EditArgs, Edited, FindArgs, KindArgs, KindNamed, KindSeen,
    ListArgs, NoteFound, NoteNamed, NoteSeen, Overrides,
};
use pack_notes::note_kinds::{Extraction, Level, Retention};
use pack_notes::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("notes.carried_notes_level");

fn place() -> Place {
    Place::whole_world(Id::of(TEST, &[b"resident place"]))
}

fn note_key(note: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, note)
}

fn holders_key(row: &RowKey) -> RowKey {
    RowKey::new(
        TABLE_HOLDERS,
        postcard::to_allocvec(row).expect("key encodes"),
    )
}

fn kind_keys_for(kind: &str, at: &Place) -> Vec<RowKey> {
    let mut keys = Vec::new();
    let world = at.world.to_stored();
    if let Axis::One(project) = at.project {
        keys.push(RowKey::new(
            kinds::KIND,
            [kind.as_bytes(), &[0], &world, &[0], &project.to_stored()].concat(),
        ));
    }
    keys.push(RowKey::new(
        kinds::KIND,
        [kind.as_bytes(), &[0], &world, &[0]].concat(),
    ));
    keys.push(RowKey::new(
        kinds::KIND,
        [kind.as_bytes(), &[0], &world].concat(),
    ));
    keys.push(RowKey::new(kinds::KIND, kind.as_bytes().to_vec()));
    keys
}

fn frame_at<T: serde::Serialize>(args: &T, at: Place) -> ActInput {
    ActInput {
        place: Some(at),
        args: postcard::to_allocvec(args).expect("args encode"),
        ..ActInput::default()
    }
}

fn list_all(v: &mut Vault, who: LetIn, at: Place) -> Vec<NoteSeen> {
    v.done_by(
        Some(who.key),
        verbs::LIST,
        &ListArgs {
            kind: None,
            tag: None,
            about: None,
            count: Some(200),
            order: None,
            since: None,
        },
        at,
    )
}

fn brief_view(v: &mut Vault, who: LetIn, at: Place, note: Id) -> BriefView {
    v.done_by(Some(who.key), verbs::BRIEF_VIEW, &NoteNamed { note }, at)
}

fn find_notes(v: &mut Vault, who: LetIn, at: Place, words_query: &str) -> Vec<NoteFound> {
    v.done_by(
        Some(who.key),
        verbs::FIND,
        &FindArgs {
            words: words_query.into(),
            kind: None,
            count: Some(20),
        },
        at,
    )
}

struct OwnerCommandReport {
    kinds_updated: usize,
    opened: usize,
}

/// The Owner command (matching `tools/m3/open_carried_notes.sh`):
/// 1. For legacy `memory` and `document` kinds standing at `writer_only` with no explicit
///    `notes.kind.level` Setting (still `"kind"`), sets `notes.kind.level = "vault"` at their
///    `notes.kind` row via `setting.set_at_row`.
/// 2. Reads every kind in force whose `notes.kind.level` today is not `writer_only`.
/// 3. Lists held `notes.private_note` entities in `at` via `memory.read_by_place` and calls the
///    Gate's `memory.open_held` move with `open_kind = notes.note`,
///    `clear_writer_only_field = "level"`, `only_if_source = Source::Imported`, and
///    `only_if_field_in = ("kind", open_kinds)`.
fn run_owner_command(v: &mut Vault, at: Place) -> OwnerCommandReport {
    let mut kinds_updated = 0usize;
    let listed_before: Vec<KindSeen> = v.owner(verbs::KIND_LIST, &(), at);
    for legacy_kind in ["memory", "document"] {
        let is_writer_only = listed_before
            .iter()
            .any(|k| k.kind == legacy_kind && k.level == Level::WriterOnly);
        if !is_writer_only {
            continue;
        }
        for row_key in kind_keys_for(legacy_kind, &at) {
            let slot = RowSlot {
                key: keys::KIND_LEVEL,
                kind: kinds::KIND,
                row: row_key,
                person: None,
            };
            let ans = v.owner_answer(READ_AT_ROW, &slot, at);
            if let core_gate::CallAnswer::Done { output, .. } = ans {
                let in_force: ValueInForce =
                    postcard::from_bytes(&output).expect("ValueInForce decodes");
                if in_force.value.as_text() == Some(AS_THE_KIND_SAYS) {
                    let _: SettingChange = v.owner(
                        SET_AT_ROW,
                        &RowSlotValue {
                            at: slot,
                            value: Value::Text("vault".into()),
                        },
                        at,
                    );
                    kinds_updated += 1;
                }
                break;
            }
        }
    }

    let listed_after: Vec<KindSeen> = v.owner(verbs::KIND_LIST, &(), at);
    let open_kinds: Vec<String> = listed_after
        .into_iter()
        .filter(|k| k.level != Level::WriterOnly)
        .map(|k| k.kind)
        .collect();

    let entities: Vec<SeenRow> = decode(
        &done(
            v.owner_frame(
                READ_BY_PLACE,
                frame_at(
                    &TableSelection {
                        table: TABLE_ENTITY,
                        limit: 0,
                    },
                    at,
                ),
                at,
            ),
            &READ_BY_PLACE,
        )
        .0,
    );
    let mut opened = 0usize;
    for seen in entities
        .into_iter()
        .filter(|seen| seen.row.kind == kinds::PRIVATE_NOTE)
    {
        let open_args = OpenHeldArgs {
            key: seen.key,
            open_kind: Some(kinds::NOTE),
            clear_writer_only_field: Some("level".into()),
            only_if_source: Some(Source::Imported),
            only_if_field_in: Some(FieldMatch {
                field: "kind".into(),
                values: open_kinds.clone(),
            }),
        };
        let opened_done: OpenHeldDone = decode(
            &done(
                v.owner_frame(OPEN_HELD, frame_at(&open_args, at), at),
                &OPEN_HELD,
            )
            .0,
        );
        let done = opened_done;
        if done.opened {
            opened += 1;
        }
    }

    OwnerCommandReport {
        kinds_updated,
        opened,
    }
}

fn seed_old_move_vault() -> (
    Vault,
    Place,
    LetIn,
    LetIn,
    Vec<(Id, String, String, String)>,
    Vec<(Id, String, String)>,
) {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v.never_ask_for_reversible_work();
    let at = place();

    // Old move tool registered `memory` and `document` at `writer_only`.
    let _: KindNamed = v.owner(
        verbs::KIND_REGISTER,
        &KindArgs {
            kind: "memory".into(),
            name: "Memory".into(),
            extraction: Extraction::Allowed,
            level: Level::WriterOnly,
            retention: Retention::Durable,
            archive_after_days: None,
        },
        at,
    );
    let _: KindNamed = v.owner(
        verbs::KIND_REGISTER,
        &KindArgs {
            kind: "document".into(),
            name: "Document".into(),
            extraction: Extraction::Disabled,
            level: Level::WriterOnly,
            retention: Retention::Durable,
            archive_after_days: None,
        },
        at,
    );
    let _: KindNamed = v.owner(
        verbs::KIND_REGISTER,
        &KindArgs {
            kind: "plan".into(),
            name: "Plan".into(),
            extraction: Extraction::Allowed,
            level: Level::Vault,
            retention: Retention::Durable,
            archive_after_days: None,
        },
        at,
    );
    let _: KindNamed = v.owner(
        verbs::KIND_REGISTER,
        &KindArgs {
            kind: "private_journal".into(),
            name: "Private Journal".into(),
            extraction: Extraction::PrivateOnly,
            level: Level::WriterOnly,
            retention: Retention::Durable,
            archive_after_days: None,
        },
        at,
    );

    let resident = v.let_in("Resident", Some(at));
    let reader = v.let_in("Reader", Some(at));

    let writer_only_override = Overrides {
        level: Some(Level::WriterOnly),
        ..Overrides::default()
    };

    // Seed 50 memory notes and 20 work texts (document notes) carried in under the old
    // `writer_only` move tool (`source: Imported`, `overrides.level: writer_only`).
    let mut carried = Vec::with_capacity(70);
    for i in 1..=50 {
        let title = format!("carried memory/mem-{i:02}.md");
        let text = format!(
            "Memory note {i:02} carried from old seat — unique token memtoken{i:02} harbour record."
        );
        let created: Created = v.done_by(
            Some(resident.key),
            verbs::CREATE,
            &CreateArgs {
                kind: "memory".into(),
                title: title.clone(),
                text: text.clone(),
                tags: Vec::new(),
                about: Vec::new(),
                overrides: writer_only_override.clone(),
                source: Source::Imported,
                written_from: Vec::new(),
                origin: None,
            },
            at,
        );
        carried.push((created.note, "memory".to_string(), title, text));
    }
    for i in 1..=20 {
        let title = format!("carried work/doc-{i:02}.md");
        let text = format!(
            "Work text {i:02} carried from old seat — unique token doctoken{i:02} specification."
        );
        let created: Created = v.done_by(
            Some(resident.key),
            verbs::CREATE,
            &CreateArgs {
                kind: "document".into(),
                title: title.clone(),
                text: text.clone(),
                tags: Vec::new(),
                about: Vec::new(),
                overrides: writer_only_override.clone(),
                source: Source::Imported,
                written_from: Vec::new(),
                origin: None,
            },
            at,
        );
        carried.push((created.note, "document".to_string(), title, text));
    }

    // Seed locked notes that MUST NOT be touched:
    // 1. A holder-locked `diary` note (`source: UserStated`, locked by the holder's own act even
    //    though `diary` now ships open).
    // 2. An explicitly writer-locked `memory` note written by the holder (`source: UserStated`).
    // 3. An explicitly writer-locked `plan` note written by the holder (`source: Observed`).
    // 4. A carried `private_journal` note (`source: Imported`) whose kind's level in the vault
    //    today is `writer_only`.
    let mut locked = Vec::new();
    let diary_text = "Private diary entry with secret token diarysecret99.".to_string();
    let diary: Created = v.done_by(
        Some(resident.key),
        verbs::CREATE,
        &CreateArgs {
            kind: "diary".into(),
            title: "resident private diary".into(),
            text: diary_text.clone(),
            tags: Vec::new(),
            about: Vec::new(),
            overrides: writer_only_override.clone(),
            source: Source::UserStated,
            written_from: Vec::new(),
            origin: None,
        },
        at,
    );
    locked.push((diary.note, "diary".to_string(), diary_text));

    let locked_mem_text =
        "Holder explicitly locked memory with secret token lockedmemsecret88.".to_string();
    let locked_mem: Created = v.done_by(
        Some(resident.key),
        verbs::CREATE,
        &CreateArgs {
            kind: "memory".into(),
            title: "resident private memory".into(),
            text: locked_mem_text.clone(),
            tags: Vec::new(),
            about: Vec::new(),
            overrides: writer_only_override.clone(),
            source: Source::UserStated,
            written_from: Vec::new(),
            origin: None,
        },
        at,
    );
    locked.push((locked_mem.note, "memory".to_string(), locked_mem_text));

    let locked_plan_text =
        "Holder explicitly locked plan with secret token lockedplansecret77.".to_string();
    let locked_plan: Created = v.done_by(
        Some(resident.key),
        verbs::CREATE,
        &CreateArgs {
            kind: "plan".into(),
            title: "resident private plan".into(),
            text: locked_plan_text.clone(),
            tags: Vec::new(),
            about: Vec::new(),
            overrides: writer_only_override.clone(),
            source: Source::Observed,
            written_from: Vec::new(),
            origin: None,
        },
        at,
    );
    locked.push((locked_plan.note, "plan".to_string(), locked_plan_text));

    let carried_private_text =
        "Carried note of a writer_only kind with secret token privatejournalsecret66.".to_string();
    let carried_private: Created = v.done_by(
        Some(resident.key),
        verbs::CREATE,
        &CreateArgs {
            kind: "private_journal".into(),
            title: "carried private_journal.md".into(),
            text: carried_private_text.clone(),
            tags: Vec::new(),
            about: Vec::new(),
            overrides: writer_only_override,
            source: Source::Imported,
            written_from: Vec::new(),
            origin: None,
        },
        at,
    );
    locked.push((
        carried_private.note,
        "private_journal".to_string(),
        carried_private_text,
    ));

    (v, at, resident, reader, carried, locked)
}

#[test]
fn owner_command_opens_70_carried_notes_preserves_locked_is_idempotent_and_keeps_writer() {
    let (mut v, at, resident, reader, carried, locked) = seed_old_move_vault();
    assert_eq!(carried.len(), 70);
    assert_eq!(locked.len(), 4);

    // Before the Owner command: resident reads all 74; second member `reader` reads NONE of them.
    assert_eq!(list_all(&mut v, resident, at).len(), 74);
    assert!(
        list_all(&mut v, reader, at).is_empty(),
        "second member must not list any of the 70 carried or 4 locked notes before the command"
    );
    for (id, _, _, _) in &carried {
        let r = refused(v.call_as(&reader.key, verbs::BRIEF_VIEW, &NoteNamed { note: *id }, at));
        assert_eq!(r.word, words::NO_SUCH_NOTE);
    }
    assert!(find_notes(&mut v, reader, at, "memtoken01").is_empty());
    assert!(find_notes(&mut v, reader, at, "doctoken01").is_empty());

    // Run the Owner command ONCE.
    let first = run_owner_command(&mut v, at);
    assert_eq!(
        first.kinds_updated, 2,
        "memory and document kinds updated to vault"
    );
    assert_eq!(first.opened, 70, "all 50 memory + 20 document notes opened");

    // Second member reads ALL 70 carried notes (id, title, kind, writer, exact text, search).
    let reader_list = list_all(&mut v, reader, at);
    assert_eq!(
        reader_list.len(),
        70,
        "second member must see exactly the 70 opened notes"
    );
    let by_id: BTreeMap<Id, NoteSeen> = reader_list.into_iter().map(|n| (n.note, n)).collect();
    for (id, expected_kind, expected_title, expected_text) in &carried {
        let seen = by_id
            .get(id)
            .unwrap_or_else(|| panic!("note {expected_title} missing from second member's list"));
        assert_eq!(seen.kind, *expected_kind);
        assert_eq!(seen.title, *expected_title);
        assert_eq!(
            seen.writer, resident.person.0,
            "original writer must be preserved on {expected_title}"
        );
        let view = brief_view(&mut v, reader, at, *id);
        assert_eq!(view.note.note, *id);
        assert_eq!(view.note.writer, resident.person.0);
        assert_eq!(
            view.text, *expected_text,
            "note text must remain byte-for-byte identical on {expected_title}"
        );
    }

    // Shared word index populated: second member finds both memory and document notes by token.
    for (token, expected_id) in [
        ("memtoken01", carried[0].0),
        ("memtoken50", carried[49].0),
        ("doctoken01", carried[50].0),
        ("doctoken20", carried[69].0),
    ] {
        let hits = find_notes(&mut v, reader, at, token);
        assert_eq!(hits.len(), 1, "expected 1 hit for {token}");
        assert_eq!(hits[0].note.note, expected_id);
    }

    // Holder-locked notes remain UNTOUCHED (still held, unreadable by second member, readable by
    // original writer).
    for (id, kind_name, expected_text) in &locked {
        assert!(
            !by_id.contains_key(id),
            "locked {kind_name} note must not be opened"
        );
        let r = refused(v.call_as(&reader.key, verbs::BRIEF_VIEW, &NoteNamed { note: *id }, at));
        assert_eq!(r.word, words::NO_SUCH_NOTE);
        let res_view = brief_view(&mut v, resident, at, *id);
        assert_eq!(res_view.text, *expected_text);
    }
    assert!(find_notes(&mut v, reader, at, "diarysecret99").is_empty());
    assert!(find_notes(&mut v, reader, at, "lockedmemsecret88").is_empty());
    assert!(find_notes(&mut v, reader, at, "lockedplansecret77").is_empty());
    assert!(find_notes(&mut v, reader, at, "privatejournalsecret66").is_empty());

    // Zero `memory.owner_access` records written, and store state matches expectations.
    let owner_log: Vec<OwnerAccess> = v.owner(OWNER_ACCESS, &None::<RowKey>, at);
    assert!(
        owner_log.is_empty(),
        "zero memory.owner_access records via verb"
    );
    let rows_after_first = v.stored_rows();
    assert_eq!(
        rows_after_first
            .iter()
            .filter(|(k, _)| k.table == TABLE_OWNER_ACCESS)
            .count(),
        0,
        "zero memory.owner_access rows in store"
    );
    let version_map: BTreeMap<RowKey, Id> = rows_after_first
        .iter()
        .map(|(k, r)| (k.clone(), r.version()))
        .collect();
    for (id, _, _, _) in &carried {
        let k = note_key(*id);
        let row = rows_after_first
            .iter()
            .find(|(rk, _)| rk == &k)
            .map(|(_, r)| r)
            .expect("opened row in store");
        assert_eq!(row.kind, kinds::NOTE);
        assert!(row.readers.is_none());
        assert!(!version_map.contains_key(&holders_key(&k)));
    }
    for (id, _, _) in &locked {
        let k = note_key(*id);
        let row = rows_after_first
            .iter()
            .find(|(rk, _)| rk == &k)
            .map(|(_, r)| r)
            .expect("locked row in store");
        assert_eq!(row.kind, kinds::PRIVATE_NOTE);
        assert!(row.readers.is_some());
        assert!(version_map.contains_key(&holders_key(&k)));
    }
    v.reopen();

    // Run the Owner command a SECOND time -> idempotent (`0` modified, every row version identical).
    let second = run_owner_command(&mut v, at);
    assert_eq!(second.kinds_updated, 0, "second run updates 0 kinds");
    assert_eq!(second.opened, 0, "second run modifies 0 notes");

    let rows_after_second = v.stored_rows();
    assert_eq!(
        rows_after_second
            .iter()
            .filter(|(k, _)| k.table == TABLE_OWNER_ACCESS)
            .count(),
        0,
        "still zero memory.owner_access rows after second run"
    );
    let version_map_2: BTreeMap<RowKey, Id> = rows_after_second
        .iter()
        .map(|(k, r)| (k.clone(), r.version()))
        .collect();
    for (id, _, _, _) in &carried {
        let k = note_key(*id);
        assert_eq!(version_map_2.get(&k), version_map.get(&k));
    }
    for (id, _, _) in &locked {
        let k = note_key(*id);
        assert_eq!(version_map_2.get(&k), version_map.get(&k));
    }
    v.reopen();
    assert_eq!(list_all(&mut v, reader, at).len(), 70);

    // Original writer (`resident`) still lists, edits, and deletes opened notes as before!
    let res_list = list_all(&mut v, resident, at);
    assert_eq!(res_list.len(), 74);
    assert!(res_list.iter().all(|n| n.writer == resident.person.0));

    let mem_id = carried[0].0;
    let doc_id = carried[50].0;
    let edited_mem: Edited = v.done_by(
        Some(resident.key),
        verbs::EDIT,
        &EditArgs {
            note: mem_id,
            text: "Revised memory text by original writer — updatedtoken01.".into(),
        },
        at,
    );
    assert_eq!(edited_mem.note, mem_id);
    assert_eq!(
        brief_view(&mut v, reader, at, mem_id).text,
        "Revised memory text by original writer — updatedtoken01."
    );

    let edited_doc: Edited = v.done_by(
        Some(resident.key),
        verbs::EDIT,
        &EditArgs {
            note: doc_id,
            text: "Revised document text by original writer — updatedtoken51.".into(),
        },
        at,
    );
    assert_eq!(edited_doc.note, doc_id);
    assert_eq!(
        brief_view(&mut v, reader, at, doc_id).text,
        "Revised document text by original writer — updatedtoken51."
    );

    // Original writer deletes both opened notes via `memory.delete_own` (checks `row.stamp.who`).
    let _: RowKey = decode(
        &done(
            v.call(
                Some(resident.key),
                DELETE_OWN,
                frame_at(&note_key(mem_id), at),
                at,
            ),
            &DELETE_OWN,
        )
        .0,
    );
    let _: RowKey = decode(
        &done(
            v.call(
                Some(resident.key),
                DELETE_OWN,
                frame_at(&note_key(doc_id), at),
                at,
            ),
            &DELETE_OWN,
        )
        .0,
    );
    assert_eq!(list_all(&mut v, reader, at).len(), 68);
    assert_eq!(list_all(&mut v, resident, at).len(), 72);
}

#[test]
fn holder_opens_own_locked_note_and_non_holder_is_refused() {
    let (mut v, at, resident, reader, _, locked) = seed_old_move_vault();
    let diary_id = locked[0].0;
    let locked_plan_id = locked[2].0;
    let locked_plan_text = locked[2].2.clone();

    // Non-holder non-Owner (`reader`) calling `memory.open_held` on resident's diary is refused.
    let err = refused(v.call(
        Some(reader.key),
        OPEN_HELD,
        frame_at(
            &OpenHeldArgs {
                key: note_key(diary_id),
                open_kind: Some(kinds::NOTE),
                clear_writer_only_field: Some("level".into()),
                only_if_source: None,
                only_if_field_in: None,
            },
            at,
        ),
        at,
    ));
    assert_eq!(
        err.word,
        core_pack_api::base::register::Name::new("memory.not_shown")
    );

    // Holder (`resident`) directly opens its own locked `plan` note without the Owner.
    let done: OpenHeldDone = decode(
        &done(
            v.call(
                Some(resident.key),
                OPEN_HELD,
                frame_at(
                    &OpenHeldArgs {
                        key: note_key(locked_plan_id),
                        open_kind: Some(kinds::NOTE),
                        clear_writer_only_field: Some("level".into()),
                        only_if_source: None,
                        only_if_field_in: None,
                    },
                    at,
                ),
                at,
            ),
            &OPEN_HELD,
        )
        .0,
    );
    assert!(done.opened);

    // Second member can now list, view, and search the holder-opened note.
    let view = brief_view(&mut v, reader, at, locked_plan_id);
    assert_eq!(view.text, locked_plan_text);
    assert_eq!(view.note.writer, resident.person.0);
    let hits = find_notes(&mut v, reader, at, "lockedplansecret77");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].note.note, locked_plan_id);
}
