//! The tests every pack owes (the guide, part 6) that no sentence of the gate carries, and the pack's other doors.

use crate::fixtures::{document, documents_of, elsewhere, folder, home, installed, read, run, stored_documents, zip_of};
use core_pack_api::rows::memory::{EntityId, Source, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_source_import::forms::{Counts, Read, ReadAnswer, Run, SourceStated, Uploaded};
use pack_source_import::{verbs, words};
use proofs_host::{decode, done, refused};

const LEDGER: [(&str, &[u8]); 1] = [("ledgers/curlew.md", b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty.\n")];

/// A second reader who must not see does not see: with no Grant every verb is refused; a member of another place
/// is refused at the import's place and is given nothing of it from the other place; a member of the place reads it.
#[test]
fn a_reader_with_no_grant_is_refused_a_member_of_another_place_is_given_nothing_of_the_import_and_a_member_of_its_place_reads_it() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let ran = run(&mut vault, source, &zip_of(&LEDGER, &[]), None);
    let ledger = documents_of(&mut vault, ran.batch)[0];
    let reads = [Read::Sources, Read::Batches { source: None }, Read::Items { batch: ran.batch }, Read::Document { document: ledger }];

    let stranger = vault.let_in("a person with no Grant", None).key;
    for what in &reads {
        assert_eq!(refused(vault.call_as(&stranger, verbs::READ, what, home())).word, core_grant::words::MISSING_POWER);
    }
    let neighbour = vault.let_in("a member of another place", Some(elsewhere())).key;
    assert_eq!(refused(vault.call_as(&neighbour, verbs::READ, &Read::Document { document: ledger }, home())).word, core_grant::words::MISSING_POWER, "the reach of that member is not the import's place");
    let from_their_place = |vault: &mut proofs_host::Vault, what: &Read| vault.call_as(&neighbour, verbs::READ, what, elsewhere());
    assert_eq!(decode::<ReadAnswer>(&done(from_their_place(&mut vault, &Read::Sources), &verbs::READ).0), ReadAnswer::Sources(Vec::new()));
    assert_eq!(decode::<ReadAnswer>(&done(from_their_place(&mut vault, &Read::Batches { source: None }), &verbs::READ).0), ReadAnswer::Batches(Vec::new()));
    assert_eq!(refused(from_their_place(&mut vault, &Read::Items { batch: ran.batch })).word, words::NO_SUCH_BATCH, "a batch out of that member's reach is one that is not there");
    assert_eq!(refused(from_their_place(&mut vault, &Read::Document { document: ledger })).word, words::NO_SUCH_DOCUMENT);
    // A run of that member's own, from the other place, cannot name the source, and the undo is not a member's.
    vault.never_ask_for_reversible_work();
    assert_eq!(refused(vault.call_signed(&neighbour, verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, elsewhere())).word, words::NO_SUCH_SOURCE);
    assert_eq!(refused(vault.call_signed(&neighbour, verbs::BATCH_UNDO, &pack_source_import::forms::BatchNamed { batch: ran.batch }, elsewhere())).word, core_grant::words::MISSING_POWER, "a member holds no undo");
    assert_eq!(stored_documents(&mut vault), ["Godwit ledger"], "nothing of the import changed");

    let member = vault.let_in("a member of the place", Some(home())).key;
    let ReadAnswer::Document(seen) = decode(&done(vault.call_as(&member, verbs::READ, &Read::Document { document: ledger }, home()), &verbs::READ).0) else { panic!("a document") };
    assert!(seen.text.contains("sandpiper"), "a member of the place reads it, by the role preset");
}

/// A source is run by the person who attached it or by an Owner, whoever else holds the run and the handing in of a
/// file. A second member with both cannot run the Owner's standing source with a one-file archive: a complete read
/// of that archive would retract every other document of the source, and a Member holds no undo. The run is
/// refused, nothing is archived, and the member's run of a source of their own lands under the member's stamp.
#[test]
fn a_second_member_who_holds_the_run_and_the_handing_in_cannot_run_another_importers_standing_source_and_nothing_is_archived() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let first = run(&mut vault, source, &zip_of(&LEDGER, &[]), None);
    let old = documents_of(&mut vault, first.batch)[0];
    let member = vault.let_in("a member of the place", Some(home()));
    // A member holds the run and the read; the Owner gives that member the handing in of a file by a Grant that names it.
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[verbs::UPLOAD_PUT, verbs::SOURCE_ATTACH], core_grant::Reach::At(home()));
    vault.never_ask_for_reversible_work();
    let other = zip_of(&[("dunlin.txt", b"a dunlin on the mud")], &[]);
    let handed: Uploaded = decode(&done(vault.call_signed(&member.key, verbs::UPLOAD_PUT, &pack_source_import::forms::UploadPut { bytes: other }, home()), &verbs::UPLOAD_PUT).0);
    // Turn off the shipped `import.power.run` role default for `member` so the member holds only ordinary `import.run`.
    vault.set_role_power(
        &verbs::RUN,
        core_pack_api::decls::grant::roles::MEMBER,
        core_grant::Reach::Vault,
        false,
    );
    let run_of_the_member = |vault: &mut proofs_host::Vault, source| vault.call_signed(&member.key, verbs::RUN, &Run { source, upload: Some(handed.upload), file_stem: None, lose_unlanded: false }, home());
    let core_gate::CallAnswer::Held { held, .. } = run_of_the_member(&mut vault, source) else {
        panic!("the Owner's source requires import.power.run once turned off on member");
    };
    let snap = vault.host().gate().store.snapshot();
    let (hrow, _) = core_gate::call::read_held(&snap, &held).unwrap();
    vault.deny_power_ask(hrow.ask);
    assert!(document(&mut vault, old).text.contains("sandpiper"), "the Owner's document still stands: nothing was retracted");
    assert_eq!(stored_documents(&mut vault), ["Godwit ledger"], "and nothing of the member's file landed");
    let ReadAnswer::Batches(batches) = read(&mut vault, Read::Batches { source: None }) else { panic!("batches") };
    assert_eq!(batches.len(), 1, "no batch stands for the refused run");
    // A source the member attached is the member's to run: what lands names the member by its stamp.
    let own: SourceStated = decode(&done(vault.call_signed(&member.key, verbs::SOURCE_ATTACH, &pack_source_import::forms::Attach { adapter: pack_source_import::forms::Adapter::Shipped(pack_source_import::forms::Format::TextFolder), standing: false }, home()), &verbs::SOURCE_ATTACH).0);
    let ran: pack_source_import::forms::Ran = decode(&done(run_of_the_member(&mut vault, own.source), &verbs::RUN).0);
    assert_eq!(ran.counts, Counts { seen: 1, landed: 1, ..Counts::default() });
    let new = documents_of(&mut vault, ran.batch)[0];
    assert_eq!(document(&mut vault, new).imported_by, member.person.0, "the document is the member's by the stamp");
    // The Owner runs the member's source: an Owner runs any.
    let again = run(&mut vault, own.source, &zip_of(&[("dunlin.txt", b"a dunlin on the mud")], &[]), None);
    assert_eq!(again.counts, Counts { seen: 1, known: 1, ..Counts::default() });
}

/// The OKF file: what the caller's view gives at the call's place is one zip of concepts with the form's indexes;
/// from another place the bundle holds none of it.
#[test]
fn the_callers_own_view_is_written_as_an_okf_bundle_with_one_concept_for_each_row_it_is_given_and_none_from_another_place() {
    use pack_source_import::forms::{OkfAsked, OkfWritten};
    use std::io::Read as _;
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let ran = run(&mut vault, source, &zip_of(&LEDGER, &[]), None);
    let ledger = documents_of(&mut vault, ran.batch)[0];
    let written: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, home());
    assert_eq!(written.concepts, 1, "the one row the view gives at this place");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(written.bundle)).expect("the bundle is a zip");
    let names: Vec<String> = (0..archive.len()).map(|at| archive.by_index(at).expect("an entry").name().to_owned()).collect();
    let concept = format!("import.document/{}.md", ledger.to_hex());
    assert_eq!(names, ["import.document/index.md".to_owned(), concept.clone(), "index.md".to_owned()].iter().cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>());
    let mut text = String::new();
    archive.by_name(&concept).expect("the concept").read_to_string(&mut text).expect("text");
    assert!(text.starts_with("---\ntype: \"Oneiron Import.document\"\ntitle: \"Godwit ledger\"") && text.contains("The sandpiper count was forty."), "the concept holds the document: {text}");
    let mut root = String::new();
    archive.by_name("index.md").expect("the root").read_to_string(&mut root).expect("text");
    assert!(root.contains(pack_source_import::okf_form::LOSS_DECLARATION) && root.contains("- [Import.document](/import.document/index.md) 1 records"));
    let there: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, elsewhere());
    assert_eq!(there.concepts, 0, "another place's bundle holds nothing of the import");

    // A claim about the document, written from it (the core's own verb, by the Owner): one more concept, which
    // links to what it is about and cites what it was written from.
    use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
    use core_pack_api::rows::memory::Stake;
    use core_pack_api::rows::scope::{Window, level};
    let claim = StateClaimInput { kind: core_pack_api::base::register::Name::new("memory.claim"), subject: EntityId(ledger), predicate: core_pack_api::base::register::Name::new("ledger.counted"), value: "forty sandpipers".into(), holds: Window::ALWAYS, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: vec![RowKey::by_id(TABLE_ENTITY, ledger)], origin: b"claim-1".to_vec() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&claim).expect("plain data"), ..core_pack_api::ActInput::default() };
    done(vault.owner_frame(STATE_CLAIM, frame, home()), &STATE_CLAIM);
    let written: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, home());
    assert_eq!(written.concepts, 2);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(written.bundle)).expect("the bundle is a zip");
    let stated = (0..archive.len()).map(|at| archive.by_index(at).expect("an entry").name().to_owned()).find(|name| name.starts_with("memory.claim/") && !name.ends_with("index.md")).expect("the claim's concept");
    let mut text = String::new();
    archive.by_name(&stated).expect("the claim").read_to_string(&mut text).expect("text");
    let link = format!("[Godwit ledger](/{concept})");
    assert!(text.contains("title: \"ledger.counted\"") && text.contains("forty sandpipers"), "the claim's predicate and value: {text}");
    assert!(text.contains(&format!("# Links\n\n- about: {link}")) && text.contains(&format!("# Citations\n\n[1] {link}")), "it links to its subject and cites its source: {text}");
}
