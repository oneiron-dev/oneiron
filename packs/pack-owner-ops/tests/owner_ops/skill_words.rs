//! A skill names the core's verb through which the Owner acts, and promises nothing the engine does not do: every
//! verb a file of this pack names is a verb in force in a vault with the core alone.

use super::vault_place;
use core_gate::core_body::part_a::pack::{self as pack_verbs, VerbListed};
use pack_owner_ops::{PACK_FILE, declaration, skills};
use proofs_host::{Build, Vault};

/// The names in backticks with a dot (`grant.give`), each with what stands just before it.
fn named(text: &str) -> Vec<(String, bool)> {
    let parts: Vec<&str> = text.split('`').collect();
    (1..parts.len())
        .step_by(2)
        .filter(|&i| parts[i].contains('.') && parts[i].bytes().all(|b| b.is_ascii_lowercase() || b"._-".contains(&b)))
        .map(|i| (parts[i].to_string(), parts[i - 1].trim_end().ends_with("Setting")))
        .collect()
}

#[test]
fn every_core_verb_a_file_of_the_pack_names_is_a_verb_in_force() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &pack_verbs::Nothing, vault_place());
    let files = std::iter::once((PACK_FILE.0, PACK_FILE.1)).chain(skills::ALL.iter().map(|(_, path, bytes)| (*path, *bytes)));
    let mut checked = 0;
    for (path, bytes) in files {
        for (name, is_a_setting) in named(std::str::from_utf8(bytes).unwrap()) {
            // A Setting's key is no verb; `notes.note.put` is the verb of the pack `notes`, not in this vault.
            if is_a_setting || name.starts_with("notes.") {
                continue;
            }
            assert!(verbs.iter().any(|verb| verb.name.as_str() == name), "{path} names {name}, which is no verb in force");
            checked += 1;
        }
    }
    assert!(checked >= 8, "the files name the core's verbs: {checked} checked");
}
