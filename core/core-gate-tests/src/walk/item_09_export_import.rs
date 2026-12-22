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
use crate::Gate;
use crate::core_body::part_b::replica::ImportArgs;
use crate::open::Start;
use core_rows::store::View;
use std::collections::BTreeMap;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn export(gate: &mut Gate, name: &str, t: crate::Times) -> BTreeMap<String, Vec<u8>> {
    let me = owner(gate);
    done_as(call(gate, me, name, "replica.export", &(), vault_place(), t))
}

fn text(files: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(files.get(name).unwrap_or_else(|| panic!("the archive has {name}")).clone()).expect("an open form is text")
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
