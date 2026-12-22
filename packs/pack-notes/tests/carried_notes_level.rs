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
