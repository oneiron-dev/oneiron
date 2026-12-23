//! `memory.open_held`: notes moved into the vault under a lock follow their kind's level once the Owner opens them;
//! what a holder locked by their own act stays locked, and only its holder opens it.

mod laboratory;

use core_gate::core_body::part_a::memory::{
    DELETE_OWN, FieldMatch, OPEN_HELD, OWNER_ACCESS, OpenHeldArgs, OpenHeldDone,
};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{OwnerAccess, Source, TABLE_HOLDERS};
use core_pack_api::rows::store::RowKey;
use laboratory::*;
use pack_notes::forms::{CreateArgs, EditArgs, Edited, KindNamed};
use pack_notes::note_kinds::Level;
use pack_notes::{kinds, verbs, words};
use proofs_host::{decode, done, refused};

/// What the Owner's command asks for a held note: open it as an ordinary one when it was carried in and its kind is
/// open today.
fn carried(note: Id) -> OpenHeldArgs {
    OpenHeldArgs {
        key: key(note),
        open_kind: Some(kinds::NOTE),
        clear_writer_only_field: Some("level".into()),
        only_if_source: Some(Source::Imported),
        only_if_field_in: Some(FieldMatch {
            field: "kind".into(),
            values: vec!["memory".into(), "document".into(), "plan".into()],
        }),
    }
}

fn opened(n: &mut Notes, who: Who, args: &OpenHeldArgs) -> Result<bool, String> {
    let frame = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    };
    let answer = n.v.call(who.map(|who| who.key), OPEN_HELD, frame, home());
    if let core_gate::types::CallAnswer::Refused { refusal, .. } = answer {
        return Err(refusal.word.to_string());
    }
    Ok(decode::<OpenHeldDone>(&done(answer, &OPEN_HELD).0).opened)
}

#[test]
fn owner_command_opens_carried_notes_preserves_locked_is_idempotent_and_keeps_writer() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    for (name, level) in [
        ("memory", Level::Vault),
        ("document", Level::Vault),
        ("plan", Level::Vault),
        ("journal", Level::WriterOnly),
    ] {
        let _: KindNamed = n.call(None, verbs::KIND_REGISTER, &kind(name, level));
    }
    let (resident, reader) = (n.member("Resident"), n.member("Reader"));
    let mut seed = |kind: &str, source, word: &str| {
        let note = locked(kind, word, &format!("carried {word}"));
        n.write(Some(resident), &CreateArgs { source, ..note })
    };
    let moved = [("memory", "harbour"), ("document", "anchor")];
    let moved = moved.map(|(kind, word)| (seed(kind, Source::Imported, word), word));
    let kept = [
        (seed("diary", Source::UserStated, "lantern"), "lantern"),
        (seed("memory", Source::UserStated, "compass"), "compass"),
        (seed("plan", Source::Observed, "tiller"), "tiller"),
        (seed("journal", Source::Imported, "ballast"), "ballast"),
    ];
    let all = moved.iter().chain(&kept);
    assert!(n.listed(Some(reader)).is_empty());
    for round in 0..2 {
        for (note, word) in all.clone() {
            let opens = round == 0 && moved.iter().any(|(own, _)| own == note);
            assert_eq!(
                opened(&mut n, None, &carried(*note)),
                Ok(opens),
                "{word}, round {round}"
            );
        }
    }
    for (note, word) in moved {
        let view = n.view(Some(reader), note);
        assert_eq!(
            (view.text, view.note.writer),
            (format!("carried {word}"), resident.person.0)
        );
        assert_eq!(
            n.found(Some(reader), word),
            [note],
            "it is in the shared index"
        );
    }
    for (note, word) in kept {
        assert_eq!(
            n.no(Some(reader), verbs::BRIEF_VIEW, &named(note)),
            words::NO_SUCH_NOTE
        );
        assert!(n.found(Some(reader), word).is_empty());
        assert_eq!(n.view(Some(resident), note).text, format!("carried {word}"));
    }
    // The Owner opened them without reading one, and no holders row is left beside an open note.
    let access: Vec<OwnerAccess> = n.call(None, OWNER_ACCESS, &None::<RowKey>);
    assert!(access.is_empty());
    assert_eq!(n.rows(TABLE_HOLDERS), kept.len());

    // Its writer edits and deletes an opened note as before; a locked one is opened by its holder alone.
    let (first, tiller) = (moved[0].0, kept[2].0);
    let text = "revised".into();
    let _: Edited = n.call(Some(resident), verbs::EDIT, &EditArgs { note: first, text });
    assert_eq!(n.view(Some(reader), first).text, "revised");
    let delete = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&key(first)).unwrap(),
        ..ActInput::default()
    };
    done(
        n.v.call(Some(resident.key), DELETE_OWN, delete, home()),
        &DELETE_OWN,
    );
    let gone = refused(n.v.call_as(&reader.key, verbs::BRIEF_VIEW, &named(first), home()));
    assert_eq!(gone.word, words::NO_SUCH_NOTE);
    let own = OpenHeldArgs {
        only_if_source: None,
        only_if_field_in: None,
        ..carried(tiller)
    };
    assert_eq!(
        opened(&mut n, Some(reader), &own),
        Err("memory.not_shown".into())
    );
    assert_eq!(opened(&mut n, Some(resident), &own), Ok(true));
    assert_eq!(n.found(Some(reader), "tiller"), [tiller]);
}

fn holders_key(row: &RowKey) -> RowKey {
    RowKey::new(
        TABLE_HOLDERS,
        postcard::to_allocvec(row).expect("key encodes"),
    )
}

#[test]
fn non_writer_cannot_strip_open_note_field_via_open_held() {
    use core_pack_api::rows::memory::EntityBody;

    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let _: KindNamed = n.call(None, verbs::KIND_REGISTER, &kind("plan", Level::Vault));
    let (resident, reader) = (n.member("Resident"), n.member("Reader"));

    // Resident creates an already-open note whose `tags` field equals `"writer_only"`.
    let open_note = n.write(
        Some(resident),
        &CreateArgs {
            tags: vec!["writer_only".into()],
            ..note("plan", "Open Plan", "Open note with writer_only tag.")
        },
    );
    let open_key = key(open_note);
    let before_row =
        n.v.rows_and_reopen()
            .into_iter()
            .find(|(k, _)| *k == open_key)
            .expect("open note row")
            .1;

    // Non-writer member attempts `memory.open_held` with `clear_writer_only_field: Some("tags")`.
    let args = OpenHeldArgs {
        key: open_key.clone(),
        open_kind: None,
        clear_writer_only_field: Some("tags".into()),
        only_if_source: None,
        only_if_field_in: None,
    };
    assert_eq!(opened(&mut n, Some(reader), &args), Ok(false));

    let after_row =
        n.v.rows_and_reopen()
            .into_iter()
            .find(|(k, _)| *k == open_key)
            .expect("open note row")
            .1;
    assert_eq!(
        after_row.version(),
        before_row.version(),
        "already-open note must not be mutated or re-stamped"
    );
    let body: EntityBody = postcard::from_bytes(&after_row.body).expect("entity body");
    assert_eq!(
        body.fields.get("tags").map(String::as_str),
        Some("writer_only"),
        "tag field must remain untouched"
    );
}

#[test]
fn nested_pack_call_to_open_held_is_refused() {
    use core_pack_api::decls::grant::{pack_holder, powers};
    use proofs_host::{Build, calling_pack};

    let (caller_decl, caller_body) = calling_pack::calling(OPEN_HELD);
    let mut n = Notes::beside(Build::default().with_pack(caller_decl, caller_body));
    n.v.never_ask_for_reversible_work();
    n.v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[calling_pack::CALL, powers::SHARE_OWN, powers::READ],
        core_grant::Reach::At(home()),
    );
    let (resident, reader) = (n.member("Resident"), n.member("Reader"));

    let diary = n.write(
        Some(resident),
        &locked("diary", "Private Diary", "Must not open via nested pack."),
    );
    let nested_args = OpenHeldArgs {
        key: key(diary),
        open_kind: Some(kinds::NOTE),
        clear_writer_only_field: Some("level".into()),
        only_if_source: None,
        only_if_field_in: None,
    };
    let called: calling_pack::Called = n.call(None, calling_pack::CALL, &nested_args);
    assert_eq!(
        called.refused.as_deref(),
        Some("gate.direct_only"),
        "nested pack call to memory.open_held must be refused with gate.direct_only"
    );
    assert_eq!(
        n.no(Some(reader), verbs::BRIEF_VIEW, &named(diary)),
        words::NO_SUCH_NOTE
    );
}

#[test]
fn held_note_whose_document_edit_references_another_held_note_is_refused() {
    use core_gate::core_body::part_a::memory::{DocumentEditForm, EDIT_DOCUMENT};
    use core_pack_api::rows::memory::EntityId;

    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let _: KindNamed = n.call(None, verbs::KIND_REGISTER, &kind("memory", Level::Vault));
    let (resident, reader) = (n.member("Resident"), n.member("Reader"));

    let diary = n.write(
        Some(resident),
        &locked("diary", "Secret Diary", "Contains diarysecret99."),
    );
    let carried_mem = n.write(
        Some(resident),
        &CreateArgs {
            source: Source::Imported,
            ..locked("memory", "Carried Note", "Initial imported words.")
        },
    );

    let edit_frame = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&DocumentEditForm::splice(
            EntityId(carried_mem),
            23,
            0,
            " Carrying diarysecret99.".into(),
            Source::UserStated,
            vec![key(diary)],
        ))
        .expect("args"),
        ..ActInput::default()
    };
    done(
        n.v.call(Some(resident.key), EDIT_DOCUMENT, edit_frame, home()),
        &EDIT_DOCUMENT,
    );

    assert_eq!(
        opened(&mut n, None, &carried(carried_mem)),
        Err("memory.source_not_shown".into())
    );
    assert!(n.found(Some(reader), "diarysecret99").is_empty());
}

#[test]
fn replicated_opened_note_clears_peer_lineage_readers_and_allows_peer_edits() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let _: KindNamed = n.call(None, verbs::KIND_REGISTER, &kind("memory", Level::Vault));
    let (resident, reader) = (n.member("Resident"), n.member("Reader"));

    let mut peer = n.v.pair_a_second_machine();
    n.v.give_a_full_copy(&mut peer);

    let source_note = n.write(
        Some(resident),
        &note("memory", "Open Source", "Shared source background."),
    );
    let held_note = n.write(
        Some(resident),
        &CreateArgs {
            source: Source::Imported,
            written_from: vec![key(source_note)],
            ..locked("memory", "Derived Carried", "Derived held note words.")
        },
    );
    let held_key = key(held_note);
    let lkey = RowKey::new(
        core_pack_api::rows::words::TABLE_LINEAGE,
        postcard::to_allocvec(&held_key).expect("key encodes"),
    );
    n.v.exchange_with(&mut peer);

    let peer_before = peer.rows_and_reopen();
    assert!(
        peer_before
            .iter()
            .find(|(k, _)| *k == lkey)
            .expect("peer lineage before open")
            .1
            .readers
            .is_some()
    );
    assert!(
        peer_before
            .iter()
            .any(|(k, _)| *k == holders_key(&held_key))
    );

    assert_eq!(opened(&mut n, None, &carried(held_note)), Ok(true));
    n.v.exchange_with(&mut peer);

    let peer_after = peer.rows_and_reopen();
    let peer_note_row = peer_after
        .iter()
        .find(|(k, _)| *k == held_key)
        .expect("peer note")
        .1
        .clone();
    let peer_lin_row = peer_after
        .iter()
        .find(|(k, _)| *k == lkey)
        .expect("peer lineage after open")
        .1
        .clone();
    assert_eq!(peer_note_row.kind, kinds::NOTE);
    assert_eq!(peer_note_row.readers, None);
    assert_eq!(
        peer_lin_row.readers, None,
        "peer lineage row must have readers cleared to None"
    );
    assert!(!peer_after.iter().any(|(k, _)| *k == holders_key(&held_key)));

    let edited: Edited = peer.done_by(
        Some(resident.key),
        verbs::EDIT,
        &EditArgs {
            note: held_note,
            text: "Edited on peer after replication open.".into(),
        },
        home(),
    );
    assert_eq!(edited.note, held_note);
    let view: pack_notes::forms::BriefView = peer.done_by(
        Some(reader.key),
        verbs::BRIEF_VIEW,
        &named(held_note),
        home(),
    );
    assert_eq!(view.text, "Edited on peer after replication open.");
}
