//! Who reads what lands, and whose a source, an upload and a batch are (the brief's section 1: "readable by no more
//! people than the source allowed"; its role presets: a Member holds the run and the read).

use crate::fixtures::{TEST, folder, home, installed, run, stored_documents, upload, zip_of};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::{Axis, Place};
use pack_source_import::forms::{Adapter, Attach, BatchNamed, Format, Ran, Run, SourceNamed, SourceStated, UploadNamed, UploadPut, Uploaded};
use pack_source_import::{kinds, verbs, words};
use proofs_host::{done, refused};

const LEDGER: [(&str, &[u8]); 1] = [("ledgers/curlew.md", b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty.\n")];

/// One desk of the study: a place inside it.
fn desk() -> Place {
    Place { facet: Axis::One(Id::of(TEST, &[b"a desk"])), ..home() }
}

/// A document lands at the place of the source and the upload it comes from: a file handed in at a narrower place
/// is no upload of a wider source, and a run called at a wider place lands nothing there. (Its lineage to its
/// source waits for the core: the pack's need SI-ENTITY-FROM-OWN-ROW.)
#[test]
fn a_document_lands_at_the_place_of_its_source_and_a_file_handed_in_at_a_narrower_place_never_becomes_a_row_of_a_wider_one() {
    let mut vault = installed();
    let wide = folder(&mut vault, false);
    let at_the_desk: Uploaded = vault.owner(verbs::UPLOAD_PUT, &UploadPut { bytes: zip_of(&LEDGER, &[]) }, desk());
    // The source of the whole study does not take the desk's file.
    assert_eq!(refused(vault.owner_answer(verbs::RUN, &Run { source: wide, upload: Some(at_the_desk.upload), file_stem: None, lose_unlanded: false }, home())).word, words::NO_SUCH_UPLOAD);
    assert!(stored_documents(&mut vault).is_empty(), "nothing of the desk's file stands at the study");

    // A source attached at the desk, run by a call at the whole study: every row of the run stands at the desk.
    let narrow: SourceStated = vault.owner(verbs::SOURCE_ATTACH, &Attach { adapter: Adapter::Shipped(Format::TextFolder), standing: false }, desk());
    let ran: Ran = vault.owner(verbs::RUN, &Run { source: narrow.source, upload: Some(at_the_desk.upload), file_stem: None, lose_unlanded: false }, home());
    assert_eq!(ran.counts.landed, 1);
    let rows = vault.stored_rows();
    vault.reopen();
    let documents: Vec<_> = rows.iter().filter(|(_, row)| row.kind == kinds::DOCUMENT).collect();
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0].1.place, desk(), "the document stands at the place of its source, not at the wider place of the call");
    let of_the_run = |kind: &core_pack_api::base::register::Name| rows.iter().filter(|(_, row)| &row.kind == kind).map(|(_, row)| row.place).collect::<Vec<_>>();
    assert_eq!([of_the_run(&kinds::BATCH), of_the_run(&kinds::ITEM), of_the_run(&kinds::LANDED)].concat(), [desk(), desk(), desk()], "and so do its batch, its item and the hash of its words");
}

/// The role presets are the brief's: a Member holds the run and the read, no more. A file handed in is taken by a
/// run of the person who handed it in or of an Owner; a detach, a discard and an undo are the importer's own or an
/// Owner's, whoever else holds the verb.
#[test]
fn a_member_holds_the_run_and_the_read_alone_and_a_detach_a_discard_and_an_undo_are_the_importers_own_or_an_owners() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let ran = run(&mut vault, source, &zip_of(&LEDGER, &[]), None);
    let handed = upload(&mut vault, &zip_of(&[("dunlin.txt", b"a dunlin on the mud")], &[]));
    let member = vault.let_in("a member of the place", Some(home()));
    vault.never_ask_for_reversible_work();
    let missing = core_grant::words::MISSING_POWER;
    assert_eq!(refused(vault.call_signed(&member.key, verbs::UPLOAD_PUT, &UploadPut { bytes: b"a page".to_vec() }, home())).word, missing);
    let deny_held = |vault: &mut proofs_host::Vault, ans: core_gate::types::CallAnswer| {
        let core_gate::types::CallAnswer::Held { held, .. } = ans else {
            panic!("missing act power must enter Check-in as Held: {ans:?}");
        };
        let snap = vault.host().gate().store.snapshot();
        let (hrow, _) = core_gate::call::read_held(&snap, &held).unwrap();
        vault.deny_power_ask(hrow.ask);
        vault.tick_after(86_400_001);
        vault.ticks(4);
    };
    let call_discard = |v: &mut proofs_host::Vault, key| {
        v.call_signed(key, verbs::UPLOAD_DISCARD, &UploadNamed { upload: handed }, home())
    };
    let call_detach = |v: &mut proofs_host::Vault, key| {
        v.call_signed(key, verbs::SOURCE_DETACH, &SourceNamed { source }, home())
    };
    let call_undo = |v: &mut proofs_host::Vault, key| {
        v.call_signed(key, verbs::BATCH_UNDO, &BatchNamed { batch: ran.batch }, home())
    };
    let a = call_discard(&mut vault, &member.key);
    deny_held(&mut vault, a);
    let a = call_detach(&mut vault, &member.key);
    deny_held(&mut vault, a);
    let a = call_undo(&mut vault, &member.key);
    deny_held(&mut vault, a);
    // Turn off shipped `import.power.run` on `member`: then running another person's file holds for power.
    vault.set_role_power(
        &verbs::RUN,
        core_pack_api::decls::grant::roles::MEMBER,
        core_grant::Reach::Vault,
        false,
    );
    let foreign_run = Run {
        source,
        upload: Some(handed),
        file_stem: None,
        lose_unlanded: false,
    };
    let a = vault.call_signed(&member.key, verbs::RUN, &foreign_run, home());
    deny_held(&mut vault, a);

    // A third person holds the three ordinary verbs by a Grant of the Owner's that names them: without the
    // privileged act powers, what another person imported still enters Check-in and leaves the upload standing.
    let holder = vault.let_in("a holder of three verbs", Some(home()));
    vault.give(Holder::person(holder.person), None, &[verbs::UPLOAD_DISCARD, verbs::SOURCE_DETACH, verbs::BATCH_UNDO], core_grant::Reach::At(home()));
    let a = call_discard(&mut vault, &holder.key);
    deny_held(&mut vault, a);
    done(vault.owner_answer(verbs::ARCHIVE_CHECK, &UploadNamed { upload: handed }, home()), &verbs::ARCHIVE_CHECK);
    let a = call_detach(&mut vault, &holder.key);
    deny_held(&mut vault, a);
    let a = call_undo(&mut vault, &holder.key);
    deny_held(&mut vault, a);
    assert_eq!(stored_documents(&mut vault), ["Godwit ledger"], "nothing of the import changed");
    // The importer's own undo goes.
    done(vault.owner_answer(verbs::BATCH_UNDO, &BatchNamed { batch: ran.batch }, home()), &verbs::BATCH_UNDO);
}
