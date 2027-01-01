//! A carried lock can be opened by the Owner. A personal lock belongs to its writer.
mod laboratory;

use core_gate::core_body::part_a::memory::{
    DELETE_OWN, DocumentEditForm, EDIT_DOCUMENT, FieldMatch, OPEN_HELD, OWNER_ACCESS, OpenHeldArgs,
    OpenHeldDone,
};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{EntityBody, EntityId, OwnerAccess, Source, TABLE_HOLDERS};
use core_pack_api::rows::store::RowKey;
use core_pack_api::rows::words::TABLE_LINEAGE;
use laboratory::*;
use pack_notes::forms::{BriefView, CreateArgs, EditArgs, Edited, KindNamed};
use pack_notes::note_kinds::Level;
use pack_notes::{kinds, verbs, words};
use proofs_host::{Build, LetIn, calling_pack, decode, done, models::encode};
use std::collections::BTreeMap;

fn setup(others: Build, kinds: &[(&str, Level)]) -> (Notes, LetIn, LetIn) {
    let mut n = Notes::beside(others);
    n.v.never_ask_for_reversible_work();
    for &(name, level) in kinds {
        let _: KindNamed = n.call(None, verbs::KIND_REGISTER, &kind(name, level));
    }
    let resident = n.member("Resident");
    let reader = n.member("Reader");
    (n, resident, reader)
}

fn unlock(note: Id) -> OpenHeldArgs {
    OpenHeldArgs {
        key: key(note),
        open_kind: Some(kinds::NOTE),
        clear_writer_only_field: Some("level".into()),
        only_if_source: None,
        only_if_field_in: None,
    }
}

fn carried(note: Id) -> OpenHeldArgs {
    OpenHeldArgs {
        only_if_source: Some(Source::Imported),
        only_if_field_in: Some(FieldMatch {
            field: "kind".into(),
            values: vec!["memory".into(), "document".into(), "plan".into()],
        }),
        ..unlock(note)
    }
}

fn opened(n: &mut Notes, who: Who, args: &OpenHeldArgs) -> Result<bool, String> {
    let answer = n.v.call_at(who, OPEN_HELD, args, n.at);
    if let CallAnswer::Refused { refusal, .. } = answer {
        return Err(refusal.word.to_string());
    }
    Ok(decode::<OpenHeldDone>(&done(answer, &OPEN_HELD).0).opened)
}

#[test]
fn owner_command_opens_carried_notes_preserves_locked_is_idempotent_and_keeps_writer() {
    use Source::{Imported, Observed, UserStated};
    let (mut n, resident, reader) = setup(
        Build::default(),
        &[
            ("memory", Level::Vault),
            ("document", Level::Vault),
            ("plan", Level::Vault),
            ("journal", Level::WriterOnly),
        ],
    );
    let writer = Some(resident);
    let reader = Some(reader);
    let cases = [
        ("memory", Imported, "harbour", true),
        ("document", Imported, "anchor", true),
        ("diary", UserStated, "lantern", false),
        ("memory", UserStated, "compass", false),
        ("plan", Observed, "tiller", false),
        ("journal", Imported, "ballast", false),
        ("plan", Imported, "lighthouse", true),
    ]
    .map(|(kind, source, word, opens)| {
        let text = format!("carried {word}");
        let args = CreateArgs {
            source,
            ..locked(kind, word, &text)
        };
        (n.write(writer, &args), word, opens)
    });
    assert!(n.listed(reader).is_empty());
    for round in 0..2 {
        for (note, word, opens) in cases {
            let expected = round == 0 && opens;
            assert_eq!(
                opened(&mut n, None, &carried(note)),
                Ok(expected),
                "{word}, round {round}"
            );
        }
    }
    for (note, word, opens) in cases {
        let text = format!("carried {word}");
        if opens {
            let view = n.view(reader, note);
            assert_eq!((view.text, view.note.writer), (text, resident.person.0));
            assert_eq!(n.found(reader, word), [note]);
        } else {
            assert_eq!(
                n.no(reader, verbs::BRIEF_VIEW, &named(note)),
                words::NO_SUCH_NOTE
            );
            assert!(n.found(reader, word).is_empty());
            assert_eq!(n.view(writer, note).text, text);
        }
    }

    let access: Vec<OwnerAccess> = n.call(None, OWNER_ACCESS, &None::<RowKey>);
    assert!(access.is_empty());
    assert_eq!(n.rows(TABLE_HOLDERS), 4);
    let (first, tiller) = (cases[0].0, cases[4].0);
    let edit = EditArgs {
        note: first,
        text: "revised".into(),
    };
    let _: Edited = n.call(writer, verbs::EDIT, &edit);
    assert_eq!(n.view(reader, first).text, edit.text);
    done(
        n.v.call_at(writer, DELETE_OWN, &key(first), n.at),
        &DELETE_OWN,
    );
    assert_eq!(
        n.no(reader, verbs::BRIEF_VIEW, &named(first)),
        words::NO_SUCH_NOTE
    );
    let own = unlock(tiller);
    assert_eq!(opened(&mut n, reader, &own), Err("memory.not_shown".into()));
    assert_eq!(opened(&mut n, writer, &own), Ok(true));
    assert_eq!(n.found(reader, "tiller"), [tiller]);
}

#[test]
fn non_writer_cannot_strip_open_note_field_via_open_held() {
    let (mut n, resident, reader) = setup(Build::default(), &[("plan", Level::Vault)]);
    let mut plan = note("plan", "Open Plan", "Open note with writer_only tag.");
    plan.tags.push("writer_only".into());
    let note = n.write(Some(resident), &plan);
    let row = |n: &mut Notes| {
        n.v.rows_and_reopen()
            .into_iter()
            .find(|(k, _)| *k == key(note))
            .unwrap()
            .1
    };
    let before = row(&mut n);
    let args = OpenHeldArgs {
        open_kind: None,
        clear_writer_only_field: Some("tags".into()),
        ..unlock(note)
    };
    assert_eq!(opened(&mut n, Some(reader), &args), Ok(false));
    let after = row(&mut n);
    assert_eq!(after.version(), before.version());
    let body: EntityBody = after.read().unwrap();
    assert_eq!(body.fields["tags"], "writer_only");
}

#[test]
fn nested_pack_call_to_open_held_is_refused() {
    use core_pack_api::decls::grant::{pack_holder, powers};
    let (decl, body) = calling_pack::calling(OPEN_HELD);
    let (mut n, resident, reader) = setup(Build::default().with_pack(decl, body), &[]);
    n.v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[calling_pack::CALL, powers::SHARE_OWN, powers::READ],
        core_grant::Reach::At(home()),
    );
    let diary = n.write(Some(resident), &locked("diary", "Private Diary", "Secret"));
    let called: calling_pack::Called = n.call(None, calling_pack::CALL, &unlock(diary));
    assert_eq!(called.refused.as_deref(), Some("gate.direct_only"));
    assert!(called.done.is_none());
    assert_eq!(
        n.no(Some(reader), verbs::BRIEF_VIEW, &named(diary)),
        words::NO_SUCH_NOTE
    );
}

#[test]
fn held_note_whose_document_edit_references_another_held_note_is_refused() {
    let (mut n, resident, reader) = setup(Build::default(), &[("memory", Level::Vault)]);
    let writer = Some(resident);
    let diary = n.write(
        writer,
        &locked("diary", "Secret Diary", "Contains diarysecret99."),
    );
    let mut note = locked("memory", "Carried Note", "Initial imported words.");
    note.source = Source::Imported;
    let held = n.write(writer, &note);
    let edit = DocumentEditForm::splice(
        EntityId(held),
        23,
        0,
        " Carrying diarysecret99.".into(),
        Source::UserStated,
        vec![key(diary)],
    );
    done(
        n.v.call_at(writer, EDIT_DOCUMENT, &edit, n.at),
        &EDIT_DOCUMENT,
    );
    assert_eq!(
        opened(&mut n, None, &carried(held)),
        Err("memory.source_not_shown".into())
    );
    assert!(n.found(Some(reader), "diarysecret99").is_empty());
}

#[test]
fn replicated_opened_note_clears_peer_lineage_readers_and_allows_peer_edits() {
    let (mut n, resident, reader) = setup(Build::default(), &[("memory", Level::Vault)]);
    let mut peer = n.v.pair_a_second_machine();
    n.v.give_a_full_copy(&mut peer);
    let source = n.write(
        Some(resident),
        &note("memory", "Open Source", "Shared source background."),
    );
    let mut derived = locked("memory", "Derived Carried", "Derived held note words.");
    derived.source = Source::Imported;
    derived.written_from.push(key(source));
    let held = n.write(Some(resident), &derived);
    let record = key(held);
    let lineage = RowKey::new(TABLE_LINEAGE, encode(&record));
    let holders = RowKey::new(TABLE_HOLDERS, encode(&record));
    n.v.exchange_with(&mut peer);
    let before: BTreeMap<_, _> = peer.rows_and_reopen().into_iter().collect();
    assert!(before[&lineage].readers.is_some() && before.contains_key(&holders));
    assert_eq!(opened(&mut n, None, &carried(held)), Ok(true));
    n.v.exchange_with(&mut peer);
    let after: BTreeMap<_, _> = peer.rows_and_reopen().into_iter().collect();
    assert_eq!(after[&record].kind, kinds::NOTE);
    assert!(after[&record].readers.is_none() && after[&lineage].readers.is_none());
    assert!(!after.contains_key(&holders));
    let edit = EditArgs {
        note: held,
        text: "Edited on peer after replication open.".into(),
    };
    let changed: Edited = peer.done_by(Some(resident.key), verbs::EDIT, &edit, n.at);
    assert_eq!(changed.note, held);
    let view: BriefView = peer.done_by(Some(reader.key), verbs::BRIEF_VIEW, &named(held), n.at);
    assert_eq!(view.text, edit.text);
}
