use super::bench::*;
use crate::core_body::part_b::replica::ImportArgs;
use crate::open::Start;

#[test]
#[ignore = "JOIN judge x Replica bring_in: on an empty store call proves nobody (people.key_not_bound); the proof against the archive's own log is built beside call (Gate::bring_in_archive, gate-jb-11)"]
fn item_9_a_vault_is_taken_in_through_call_on_an_empty_store() {
    let fa = Folders::new();
    let mut a = start_a(&fa);
    let me = owner(&a);
    let files = done_as(call(&mut a, me, "export", "replica.export", &(), vault_place(), at(8_000)));
    let key = a.signing_key.expect("the owner's key, on the owner's device");
    let fc = Folders::new();
    let mut c = opened(open_in(&fc, Start::Joining, at(9_000)));
    let answer = call_signed(&mut c, &a.keystore, &key, "import", "replica.import", &ImportArgs { files }, vault_place(), at(9_100));
    let (_, receipt) = done(answer);
    assert_eq!(receipt.end, crate::types::ReceiptEnd::Applied);
    assert_eq!(c.folded.vault.vault(), a.folded.vault.vault(), "C holds the vault");
}
