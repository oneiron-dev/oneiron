//! Item 9 of "What a bare node can do": "Take the whole vault out in an open form, from a machine
//! that holds a full copy, with the rows of packs that are not installed and a list of anything
//! missing; take one in (A32)."
//!
//! The archive is Replica's open form (`core_replica::copies::take_out`): one JSON-lines file per
//! kind (`kinds/<kind>.jsonl`, each row's key and stored bytes in hex beside its open form), the
//! authority log, the catalogue of every declaration, and `manifest.json` (signed by the key that
//! took it out), whose `missing` list says what the archive lacks. `call` hands the files to the
//! host and keeps none of them (C74).

use super::bench::*;
use super::item_10_packs::{install_walknote, start_a_with_walknote, write_note};
use super::test_pack::{self, PACK};
use crate::Gate;
use crate::core_body::part_b::replica::ImportArgs;
use crate::core_body::part_b::secret::{PutArgs, PutDone};
use crate::open::Start;
use core_checkin::{Author, Mode, ModeRow, Subject, Whom};
use core_grant::Reach;
use core_replica::copies::VaultArchive;
use core_secret::broker::{Binding, Destination, Placement};
use core_rows::store::View;
use std::collections::BTreeMap;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A of start A (its rooting made it a full copy with a Grant to hold the vault, J3) with the rows
/// of `walknote` left behind by its removal, and one secret kept (an export without secrets lists
/// it as missing).
fn full_copy_with_a_removed_pack_and_a_secret(f: &Folders) -> (Gate, core_secret::SecretId) {
    let mut gate = start_a_with_walknote(f);
    let me = owner(&gate);
    install_walknote(&mut gate);
    done(write_note(&mut gate, "note", "left behind", at(7_200)));
    done(call(&mut gate, me, "remove", "pack.remove", &PACK, vault_place(), at(7_300)));
    let binding = Binding { account: id("an account"), destination: Destination { host: "mail.example".into(), subdomains: false }, purpose: core_base::register::Name::new("walknote.write") };
    let put = PutArgs { bindings: vec![binding], placement: Placement::BearerHeader, paid: false, value: b"the token".to_vec() };
    let kept: PutDone = done_as(call(&mut gate, me, "put", "secret.put", &put, vault_place(), at(7_400)));
    (gate, kept.secret)
}

fn export(gate: &mut Gate, name: &str, t: crate::Times) -> BTreeMap<String, Vec<u8>> {
    let me = owner(gate);
    done_as(call(gate, me, name, "replica.export", &(), vault_place(), t))
}

fn text(files: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(files.get(name).unwrap_or_else(|| panic!("the archive has {name}")).clone()).expect("an open form is text")
}

/// 9.1 Take the whole vault out in an open form, from a machine that holds a full copy (the first
/// machine, the only copy), with the rows of a pack that is not installed (removed: its kind's
/// file holds its row, key and bytes) and a list of anything missing (the manifest's `missing`:
/// the secret kept, which an export without secrets does not open). The archive verifies whole,
/// signed by the key that took it out.
#[test]
fn item_9_the_whole_vault_is_taken_out_with_the_rows_of_packs_not_installed_and_what_is_missing() {
    let f = Folders::new();
    let (mut gate, secret) = full_copy_with_a_removed_pack_and_a_secret(&f);
    let files = export(&mut gate, "export", at(8_000));
    let manifest = text(&files, "manifest.json");
    assert!(manifest.contains("\"full_copy\": true"), "from a copy proved full: {manifest}");
    // The removed pack's row, in its kind's file.
    let note = test_pack::note_key("left behind");
    let kind_file = text(&files, &format!("kinds/{}.jsonl", gate.store.snapshot().get(&note).expect("the row").kind));
    assert!(kind_file.contains(&format!("\"key\":\"{}\"", hex(&note.key))), "the removed pack's row is in the archive");
    // The list of what is missing names the secret that was not opened.
    assert!(manifest.contains("\"missing\""), "a list of anything missing");
    assert!(manifest.contains("SecretNotOpened") && manifest.contains(&secret.0.to_hex()), "the kept secret is listed: {manifest}");
    let made_by = core_replica::copies::verify_archive(&VaultArchive::from_files(files)).expect("the archive verifies whole");
    assert_eq!(Some(made_by), gate.signing_key.and_then(|k| gate.keystore.public(&k)), "signed by the key that took it out");
}

/// 9.1, "never held back" (step 3, 1.13: "It is never held back from him"), first half: the
/// Owner's export needs no ask: it goes at once and writes Replica's record, with its receipt.
#[test]
fn item_9_the_owners_own_export_needs_no_ask() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let answer = call(&mut gate, me, "export", "replica.export", &(), vault_place(), at(2_200));
    let (files, receipt): (Vec<u8>, _) = done(answer);
    assert_eq!(receipt.end, crate::types::ReceiptEnd::Applied, "applied, not held");
    assert!(!files.is_empty());
    let me = owner(&gate);
    assert!(open_asks(&mut gate, me, "asks", at(2_300)).is_empty(), "no ask was opened");
}

/// 9.1, "never held back", second half: not even by a policy row. With a row of the Owner's own
/// that makes his reversible work always ask, his export (a verb of that class) must still go.
///
/// WHAT HAPPENS: the export is held for an ask (another reversible verb is held too, so the row
/// bites as it should elsewhere). `replica.export` is declared of the class `reversible_work`
/// and reaches no guarded effect, so Check-in decides it by the mode in force like any act;
/// Check-in's `OwnerOwnAct::OwnExport` lets the Owner go unasked only past the guarded ask of
/// "secrets out in bulk" (`decide.rs`: `guarded.iter().all(|g| *g == SecretsOutInBulk)`). Since
/// card T10 was joined the Gate hands `owner_own` for a proved Owner from the guarded effects the
/// act reaches, so his `replica.export_with_secrets` goes with a receipt; the plain export reaches
/// none and is still held by his own row.
/// WHERE: `core_checkin::decide_with_guards` (the Owner's own export is read only inside the
/// branch of an act that reaches a guarded effect; an act that reaches none goes by the mode).
/// WHOSE: DESIGN (whether the Owner's own policy row may hold his own export: step 3, 1.13 says
/// never) and JOIN (judge x Check-in: `OwnExport` is never handed). TRIAL[gate-jb-6].
#[test]
#[ignore = "DESIGN x JOIN judge/Check-in: a policy row of the Owner's own holds his export for an ask (Check-in's OwnExport skips only the guarded ask; judge.rs hands owner_own: None)"]
fn item_9_the_owners_own_export_is_held_back_by_no_policy_row() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let ann = first_person(&gate);
    let about = Subject::Class(core_checkin::classes::REVERSIBLE_WORK);
    let whom = Whom::Person(ann);
    let author = Author::PolicyHolder(ann);
    let row = ModeRow { id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode: Mode::AlwaysAsk, author };
    done(call(&mut gate, me, "always ask", "checkin.write_mode_row", &crate::core_body::part_b::checkin::ModeChange::Put(row), vault_place(), at(2_000)));
    let here = core_machine::MachineId(gate.machine);
    let other = call(&mut gate, me, "home", "machine.pick_home", &crate::core_body::part_b::machine::MachineArgs { machine: here }, vault_place(), at(2_100));
    assert!(matches!(other, crate::CallAnswer::Held { .. }), "the row bites on other reversible work: {other:?}");
    let files = export(&mut gate, "export", at(2_200));
    assert!(files.contains_key("manifest.json"), "the owner's export goes out unasked");
}

/// 9.2 Take one in: the archive taken out on A is brought into a second, empty store, opened with
/// `Start::Joining` (its first commit is its store row alone: Replica's empty place, J3), as the
/// owner's one act, proved by the owner's key (held on his device: A's keystore here) against the
/// archive's own log (`Gate::bring_in_archive`, join B): C holds the vault, its log and A's row with
/// the stamp it had on A, the same Owners, and is "restored, not joined" (step 3, 1.13).
#[test]
fn item_9_a_vault_taken_out_is_taken_in() {
    let fa = Folders::new();
    let mut a = start_a(&fa);
    let me = owner(&a);
    done(call(&mut a, me, "a note", "memory.put_record", &record_input("taken out and in"), home(), at(2_000)));
    let row = core_rows::memory::record_key(core_memory::record_id(&core_memory::shapes::KIND_RECORD, b"the walk's record for item 9"));
    let files = export(&mut a, "export", at(8_000));
    let key = a.signing_key.expect("the owner's key, on the owner's device");
    let fc = Folders::new();
    let mut c = opened(open_in(&fc, Start::Joining, at(9_000)));
    let call_id = crate::CallId::of(&[b"bring the archive in"]);
    let presented = core_people::Presented::Key {
        key: a.keystore.public(&key).expect("the owner's key"),
        signature: a.keystore.sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &c.challenge_for(call_id, at(9_100)).message()).expect("it signs"),
    };
    let report = c.bring_in_archive(files, call_id, &presented, at(9_100)).unwrap_or_else(|r| panic!("the owner's archive comes in: {r}"));
    assert!(report.own && report.acts > 0, "{report:?}");
    assert_eq!(c.folded.vault.vault(), a.folded.vault.vault(), "C holds the vault");
    assert_eq!(c.folded.owners(), a.folded.owners(), "with its Owners");
    assert_eq!(c.store.snapshot().get(&row), a.store.snapshot().get(&row), "A's row, its first stamp kept");
    assert!(!c.copy.joined, "restored, not joined");
    assert!(receipts(&c).iter().any(|r| r.verb.as_str() == "replica.import"), "the act's receipt");
}

/// 9.2 through `call`: the same act called as `replica.import` on the empty store.
///
/// WHAT HAPPENS: `call` refuses it before any hand runs: `people.key_not_bound`. `judge.rs` proves a
/// caller only against this store's fold, and an empty store folds nobody; Replica's
/// `BringIn::owner_keys` asks for "the key the acting owner proved now, where the fold (of this
/// vault, or of the archive's own log on an empty store) says it is an owner's", and the archive is
/// the act's input, which the judgement does not read. Join B built that proof as a step of its own
/// (`Gate::bring_in_archive`, the test above). Behind it, `call/hands.rs` (`Step::Import`) refuses
/// an archive that carries secrets or files (TRIAL[gate-j1-9]); none can be taken out with secrets
/// anyway (TRIAL[gate-j1-8]).
/// WHERE: `judge.rs` `prove_presented` on an empty store.
/// WHOSE: JOIN of `judge` (G3) and Replica's bring-in. TRIAL[gate-jb-11]. (Not a sentence of its
/// own: the second path of 9.2.)
#[test]
#[ignore = "JOIN judge x Replica bring_in: on an empty store call proves nobody (people.key_not_bound); the proof against the archive's own log is built beside call (Gate::bring_in_archive, gate-jb-11)"]
fn item_9_a_vault_is_taken_in_through_call_on_an_empty_store() {
    let fa = Folders::new();
    let mut a = start_a(&fa);
    let files = export(&mut a, "export", at(8_000));
    let key = a.signing_key.expect("the owner's key, on the owner's device");
    let fc = Folders::new();
    let mut c = opened(open_in(&fc, Start::Joining, at(9_000)));
    let answer = call_signed(&mut c, &a.keystore, &key, "import", "replica.import", &ImportArgs { files }, vault_place(), at(9_100));
    let (_, receipt) = done(answer);
    assert_eq!(receipt.end, crate::types::ReceiptEnd::Applied);
    assert_eq!(c.folded.vault.vault(), a.folded.vault.vault(), "C holds the vault");
}

fn record_input(text: &str) -> crate::core_body::part_a::memory::PutRecordInput {
    crate::core_body::part_a::memory::PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: BTreeMap::new(),
        source: core_rows::memory::Source::UserStated,
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: b"the walk's record for item 9".to_vec(),
    }
}
