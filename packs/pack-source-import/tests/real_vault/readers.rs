use crate::fixtures::{
    MARCH, deny_now, desk, folder, home, installed, ledger, request, run, stored_documents, upload,
    zip_of,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use pack_source_import::forms::{
    Adapter, Attach, BatchNamed, Format, Ran, SourceNamed, SourceStated, UploadNamed, UploadPut,
    Uploaded,
};
use pack_source_import::{kinds, verbs, words};
use proofs_host::{KeyHandle, Vault, done, refused};

#[test]
fn a_document_lands_at_the_place_of_its_source_and_a_file_handed_in_at_a_narrower_place_never_becomes_a_row_of_a_wider_one()
 {
    let mut vault = installed();
    let wide = folder(&mut vault, false);
    let place = desk(b"ledger");
    let file = UploadPut {
        bytes: ledger(MARCH),
    };
    let handed: Uploaded = vault.owner(verbs::UPLOAD_PUT, &file, place);
    let run_at_home = |v: &mut Vault, source| {
        let args = request(source, Some(handed.upload), None);
        v.owner_answer(verbs::RUN, &args, home())
    };
    assert_eq!(
        refused(run_at_home(&mut vault, wide)).word,
        words::NO_SUCH_UPLOAD
    );
    assert!(stored_documents(&mut vault).is_empty());

    let args = Attach {
        adapter: Adapter::Shipped(Format::TextFolder),
        standing: false,
    };
    let narrow: SourceStated = vault.owner(verbs::SOURCE_ATTACH, &args, place);
    let ran: Ran =
        proofs_host::decode(&done(run_at_home(&mut vault, narrow.source), &verbs::RUN).0);
    assert_eq!(ran.counts.landed, 1);
    let rows = vault.rows_and_reopen();
    for kind in [kinds::DOCUMENT, kinds::BATCH, kinds::ITEM, kinds::LANDED] {
        let places: Vec<_> = rows
            .iter()
            .filter(|(_, row)| row.kind == kind)
            .map(|(_, row)| row.place)
            .collect();
        assert_eq!(places, [place], "{kind} belongs at the source");
    }
}

fn deny(v: &mut Vault, key: &KeyHandle, verb: Name, args: &impl serde::Serialize) {
    let answer = v.call_signed(key, verb.clone(), args, home());
    deny_now(v, answer, verb);
    v.tick_after(86_400_001);
    v.ticks(4);
}

#[test]
fn a_member_holds_the_run_and_the_read_alone_and_a_detach_a_discard_and_an_undo_are_the_importers_own_or_an_owners()
 {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let ran = run(&mut vault, source, &ledger(MARCH), None);
    let handed = upload(
        &mut vault,
        &zip_of(&[("dunlin.txt", b"a dunlin on the mud")], &[]),
    );
    let member = vault.let_in("a member of the place", Some(home()));
    vault.never_ask_for_reversible_work();
    let missing = core_grant::words::MISSING_POWER;
    assert_eq!(
        refused(vault.call_signed(
            &member.key,
            verbs::UPLOAD_PUT,
            &UploadPut {
                bytes: b"a page".to_vec()
            },
            home()
        ))
        .word,
        missing
    );
    let discard = UploadNamed { upload: handed };
    let batch = BatchNamed { batch: ran.batch };
    let check = |v: &mut Vault, key: &KeyHandle| {
        deny(v, key, verbs::UPLOAD_DISCARD, &discard);
        done(
            v.owner_answer(verbs::ARCHIVE_CHECK, &discard, home()),
            &verbs::ARCHIVE_CHECK,
        );
        deny(v, key, verbs::SOURCE_DETACH, &SourceNamed { source });
        deny(v, key, verbs::BATCH_UNDO, &batch);
    };
    check(&mut vault, &member.key);
    // Turn off shipped `import.power.run` on `member`: then running another person's file holds for power.
    vault.set_role_power(
        &verbs::RUN,
        core_pack_api::decls::grant::roles::MEMBER,
        core_grant::Reach::Vault,
        false,
    );
    let foreign_run = request(source, Some(handed), None);
    deny(&mut vault, &member.key, verbs::RUN, &foreign_run);

    let holder = vault.let_in("a holder of three verbs", Some(home()));
    vault.give(
        Holder::person(holder.person),
        None,
        &[
            verbs::UPLOAD_DISCARD,
            verbs::SOURCE_DETACH,
            verbs::BATCH_UNDO,
        ],
        core_grant::Reach::At(home()),
    );
    check(&mut vault, &holder.key);
    assert_eq!(
        stored_documents(&mut vault),
        ["Godwit ledger"],
        "nothing of the import changed"
    );
    done(
        vault.owner_answer(verbs::BATCH_UNDO, &batch, home()),
        &verbs::BATCH_UNDO,
    );
}
