//! The sentences of the pack's gate (the table in NOTES.md). The pack has no body: it is installed with the core's
//! verb and one tick, nothing by hand, and every assertion reads the vault through the Gate or by a scan of every
//! stored row. What an agent writes with the skills is a note of the `notes` pack (`// CHOICE[AB-1]`) at a project
//! the Owner started in the rooted vault; the brief's artifact waits for the pack `artifacts` (`// NAMES[artifacts]`).

use core_gate::types::Receipt;
use core_gate::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack::catalogue::{CatalogueRow, row_key};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::rows::memory::{TABLE_RECORD};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{Declaration};
use pack_agent_buyers::{PACK, declaration};
use proofs_test_client::forms::{DigestArgs, FindArgs, ListArgs, NoteSeen, PutArgs};
use proofs_host::{Build, LetIn, Vault, refused_with_receipt};

/// Words no other row of a test vault holds: the description an agent writes.
const DESCRIPTION: &str = "For agents: Quillmoor Ledger keeps a small studio's invoices. It costs 12 EUR a month per studio. \
     Call it at the address of its interface for agents; pay by the studio's own card.";

/// The world the projects of these tests keep their rows in.
fn world() -> Id {
    Id::of(Purpose::new("agent_buyers.gate_test"), &[b"the studio's world"])
}

/// A vault with `notes` and this pack installed through the core's verb, and a project the Owner started there with
/// Project's verbs: the place the description is written at.
fn vault_with_notes_and_a_project() -> (Vault, Place) {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&proofs_test_client::declaration());
    vault.install(&declaration());
    let project = vault.start_project("the studio's product", world());
    (vault, project)
}

/// An agent, a member at the project by `notes`' preset, puts the description there. An agent's write waits for a
/// person's yes (the core's Check-in; the skills say to stop and tell the owner): the Owner answers the one open
/// ask through the core's own verb and the ticks resume the put. The record's key is read from the put's receipt,
/// so no read verb keeps an answer that holds the words. No receipt of the call or of the ticks in which the put ran
/// is of an act of this pack.
fn agent_writes_the_description(vault: &mut Vault, project: Place) -> (LetIn, RowKey) {
    let agent = vault.let_in_agent("an agent of the studio", Some(project));
    let answer = vault.call_as(&agent.key, proofs_test_client::verbs::PUT, &PutArgs { text: DESCRIPTION.into() }, project);
    let CallAnswer::Held { receipt, .. } = answer else { panic!("an agent's write waits for a person's yes: {answer:?}") };
    assert_eq!(receipt.verb, proofs_test_client::verbs::PUT);
    assert!(!of_this_pack(&receipt), "the agent's call is not an act of this pack");
    let receipts = vault.confirm_the_one_open_ask();
    assert!(!receipts.iter().any(of_this_pack), "no receipt of the ticks in which the put ran is of this pack");
    let put = receipts.iter().find(|r| r.verb == proofs_test_client::verbs::PUT && r.end == ReceiptEnd::Applied).expect("the put is applied once confirmed");
    let record = put.changed.iter().find(|k| k.table == TABLE_RECORD).expect("the put wrote one record").clone();
    (agent, record)
}

/// The Owner's whole read of the notes at a place.
fn notes_at(vault: &mut Vault, place: Place) -> Vec<NoteSeen> {
    vault.owner(proofs_test_client::verbs::LIST, &ListArgs::default(), place)
}

/// The pack's catalogue row, as stored, with the row it was read from.
fn stored_catalogue(vault: &mut Vault) -> (Row, CatalogueRow) {
    let key = row_key(&PACK);
    let (_, row) = vault.stored_rows().into_iter().find(|(k, _)| *k == key).expect("the pack's catalogue row is stored");
    let catalogue = row.read::<CatalogueRow>().expect("the catalogue row reads");
    (row, catalogue)
}

/// The declaration in force, as the catalogue holds it.
fn pinned(vault: &mut Vault) -> Declaration {
    let (_, row) = stored_catalogue(vault);
    row.declaration(&row.pin_in_force().expect("a pin in force").hash).expect("the pinned declaration is held")
}

/// A receipt is of an act of this pack when its verb is under the pack's name, or its actor or the one it was for
/// is the pack's own holder.
fn of_this_pack(receipt: &Receipt) -> bool {
    let pack = pack_holder(&PACK);
    receipt.verb.is_under(&PACK) || receipt.actor == pack || receipt.for_whom == pack
}

/// Sentence 5, what is proved while it waits for AB-G1 (an erase of a whole project) and `artifacts`, and the third
/// and fourth of the four every pack owes: two projects in one world; a person let in with no place, whose one Grant
/// (the Owner's, at the project) names `notes`' writes and not its reads (her own put there is judged and, on the
/// Owner's yes, done), and a member of the other project, are refused every read of `notes` at the project (the
/// list, the find and the digest's read); the latter's list at her own project is empty; after the core's erase of
/// the description's row the exact record is not stored, the Owner's read is empty, and no stored row holds its words.
#[test]
fn one_with_a_grant_at_the_project_without_the_read_power_reads_no_note_and_after_its_erase_no_row_holds_it() {
    let (mut vault, project) = vault_with_notes_and_a_project();
    let other = vault.start_project("another product", world());
    let (_, record) = agent_writes_the_description(&mut vault, project);
    let writes_only = vault.let_in("a person whose Grant at the project names the writes alone", None);
    vault.give(Holder::person(writes_only.person), None, &[proofs_test_client::verbs::PUT, proofs_test_client::verbs::ARCHIVE], Reach::At(project));
    let her_note = PutArgs { text: "a member's own note".into() };
    let her_put = vault.call_as(&writes_only.key, proofs_test_client::verbs::PUT, &her_note, project);
    vault.done_or_confirmed(her_put, &proofs_test_client::verbs::PUT);
    let of_the_other = vault.let_in("a member of the other project", Some(other));
    let find = FindArgs { words: "Quillmoor".into(), count: None };
    for reader in [&writes_only, &of_the_other] {
        let reads = [
            (proofs_test_client::verbs::LIST, vault.call_as(&reader.key, proofs_test_client::verbs::LIST, &ListArgs::default(), project)),
            (proofs_test_client::verbs::FIND, vault.call_as(&reader.key, proofs_test_client::verbs::FIND, &find, project)),
            (proofs_test_client::verbs::DIGEST_READ, vault.call_as(&reader.key, proofs_test_client::verbs::DIGEST_READ, &DigestArgs {}, project)),
        ];
        for (verb, answer) in reads {
            let (refusal, _) = refused_with_receipt(answer);
            assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}: {}", verb.as_str(), refusal.why);
        }
    }
    let theirs: Vec<NoteSeen> = vault.done_by(Some(of_the_other.key), proofs_test_client::verbs::LIST, &ListArgs::default(), other);
    assert!(theirs.is_empty(), "with the power at the other project, the description is not given");
    let words = b"Quillmoor Ledger";
    assert!(vault.stored_rows().iter().any(|(key, row)| *key == record && row.place == project), "the record is stored at the project");
    assert!(!vault.tables_holding(words).is_empty(), "the scan below can see the words");
    vault.reopen();
    vault.erase(&record, project);
    vault.ticks(8);
    let left: Vec<String> = notes_at(&mut vault, project).into_iter().map(|n| n.text).collect();
    assert_eq!(left, vec![her_note.text], "the Owner reads her note at the project and not the description");
    assert!(vault.stored_rows().iter().all(|(key, _)| *key != record), "the exact record is not stored");
    assert_eq!(vault.tables_holding(words), Vec::<String>::new(), "rows that still hold the erased description's words");
}
