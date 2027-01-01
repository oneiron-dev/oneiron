use crate::fixtures::{
    MARCH, batches, deny_now, document, elsewhere, folder, home, installed, ledger, only_document, request, run,
    signed, stored_documents, zip_of,
};
use core_pack_api::rows::memory::{EntityId, Source, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_source_import::forms::{Adapter, Attach, Format, UploadPut, Counts, Read, ReadAnswer, SourceStated, Uploaded};
use pack_source_import::{verbs, words};
use proofs_host::{decode, done, refused};

#[test]
fn a_reader_with_no_grant_is_refused_a_member_of_another_place_is_given_nothing_of_the_import_and_a_member_of_its_place_reads_it() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let ran = run(&mut vault, source, &ledger(MARCH), None);
    let ledger = only_document(&mut vault, ran.batch);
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
    assert_eq!(refused(vault.call_signed(&neighbour, verbs::RUN, &request(source, None, None), elsewhere())).word, words::NO_SUCH_SOURCE);
    assert_eq!(refused(vault.call_signed(&neighbour, verbs::BATCH_UNDO, &pack_source_import::forms::BatchNamed { batch: ran.batch }, elsewhere())).word, core_grant::words::MISSING_POWER, "a member holds no undo");
    assert_eq!(stored_documents(&mut vault), ["Godwit ledger"], "nothing of the import changed");

    let member = vault.let_in("a member of the place", Some(home())).key;
    let ReadAnswer::Document(seen) = decode(&done(vault.call_as(&member, verbs::READ, &Read::Document { document: ledger }, home()), &verbs::READ).0) else { panic!("a document") };
    assert!(seen.text.contains("sandpiper"), "a member of the place reads it, by the role preset");
}

#[test]
fn a_second_member_who_holds_the_run_and_the_handing_in_cannot_run_another_importers_standing_source_and_nothing_is_archived() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let first = run(&mut vault, source, &ledger(MARCH), None);
    let old = only_document(&mut vault, first.batch);
    let member = vault.let_in("a member of the place", Some(home()));
    // A member holds the run and the read; the Owner gives that member the handing in of a file by a Grant that names it.
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[verbs::UPLOAD_PUT, verbs::SOURCE_ATTACH], core_grant::Reach::At(home()));
    vault.never_ask_for_reversible_work();
    let other = zip_of(&[("dunlin.txt", b"a dunlin on the mud")], &[]);
    let handed: Uploaded = signed(&mut vault, Some(member.key), verbs::UPLOAD_PUT, &UploadPut {bytes:other.clone()});
    // Turn off the shipped `import.power.run` role default for `member` so the member holds only ordinary `import.run`.
    vault.set_role_power(
        &verbs::RUN,
        core_pack_api::decls::grant::roles::MEMBER,
        core_grant::Reach::Vault,
        false,
    );
    let run_of_the_member = |vault: &mut proofs_host::Vault, source| vault.call_signed(&member.key, verbs::RUN, &request(source, Some(handed.upload), None), home());
    let held = run_of_the_member(&mut vault, source);
    deny_now(&mut vault, held, verbs::RUN);
    assert!(document(&mut vault, old).text.contains("sandpiper"), "the Owner's document still stands: nothing was retracted");
    assert_eq!(stored_documents(&mut vault), ["Godwit ledger"], "and nothing of the member's file landed");
    assert_eq!(batches(&mut vault, None).len(), 1, "a refused run creates no batch");
    // A source the member attached is the member's to run: what lands names the member by its stamp.
    let attach = Attach {adapter:Adapter::Shipped(Format::TextFolder),standing:false};
    let own: SourceStated = signed(&mut vault,Some(member.key),verbs::SOURCE_ATTACH,&attach);
    let ran: pack_source_import::forms::Ran = decode(&done(run_of_the_member(&mut vault, own.source), &verbs::RUN).0);
    assert_eq!(ran.counts, Counts { seen: 1, landed: 1, ..Counts::default() });
    let new = only_document(&mut vault, ran.batch);
    assert_eq!(document(&mut vault, new).imported_by, member.person.0, "the document is the member's by the stamp");
    // The Owner runs the member's source: an Owner runs any.
    let again = run(&mut vault, own.source, &other, None);
    assert_eq!(again.counts, Counts { seen: 1, known: 1, ..Counts::default() });
}

#[test]
fn the_callers_own_view_is_written_as_an_okf_bundle_with_one_concept_for_each_row_it_is_given_and_none_from_another_place() {
    use pack_source_import::forms::{OkfAsked, OkfWritten};
    use std::io::Read as _;
    let mut vault = installed();
    let source = folder(&mut vault, false);
    let ran = run(&mut vault, source, &ledger(MARCH), None);
    let ledger = only_document(&mut vault, ran.batch);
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
