//! A skill names the core's verb through which the Owner acts, and promises nothing the engine does not do: every
//! verb a file of this pack names is a verb in force, and every Setting it names is a key `setting.list` answers,
//! in a vault with the core alone.

use super::vault_place;
use core_gate::core_body::part_a::pack::{self as pack_verbs, VerbListed};
use core_gate::core_body::part_a::setting::{self as setting_verbs, ValueInForce};
use pack_owner_ops::{PACK_FILE, declaration, skills};
use proofs_host::{Build, Vault};

/// The verb of the pack `notes` a skill writes its note with: declared in `packs/pack-notes/src/lib.rs`
/// (`verbs::PUT`). `notes` is not in this vault, so the name is compared with nothing here.
const NOTE_PUT: &str = "notes.note.put";

/// The names in backticks with a dot (`grant.give`), each with whether the word "Setting" stands just before it.
fn named(text: &str) -> Vec<(String, bool)> {
    let parts: Vec<&str> = text.split('`').collect();
    (1..parts.len())
        .step_by(2)
        .filter(|&i| parts[i].contains('.') && parts[i].bytes().all(|b| b.is_ascii_lowercase() || b"._-".contains(&b)))
        .map(|i| (parts[i].to_string(), parts[i - 1].trim_end().ends_with("Setting")))
        .collect()
}

#[test]
fn every_verb_a_file_of_the_pack_names_is_in_force_and_every_setting_it_names_is_a_key_of_the_same_vault() {
    let mut vault = Vault::open(Build::default());
    vault.install(&declaration());
    let verbs: Vec<VerbListed> = vault.owner(pack_verbs::LIST_VERBS, &pack_verbs::Nothing, vault_place());
    let keys: Vec<ValueInForce> = vault.owner(setting_verbs::LIST, &setting_verbs::Nothing, vault_place());
    let (is_verb, is_key) = (|name: &str| verbs.iter().any(|verb| verb.name.as_str() == name), |name: &str| keys.iter().any(|key| key.key.as_str() == name));
    let files = std::iter::once((PACK_FILE.0, PACK_FILE.1)).chain(skills::ALL.iter().map(|(_, path, bytes)| (*path, *bytes)));
    let (mut verbs_checked, mut settings_checked) = (0, 0);
    for (path, bytes) in files {
        for (name, after_the_word_setting) in named(std::str::from_utf8(bytes).unwrap()).into_iter().filter(|(name, _)| name != NOTE_PUT) {
            // A name after the word "Setting" is a key; a key named again without the word is still a key.
            if after_the_word_setting || is_key(&name) {
                assert!(is_key(&name), "{path} names the Setting {name}, which is no key `setting.list` answers");
                settings_checked += 1;
            } else {
                assert!(is_verb(&name), "{path} names {name}, which is no verb in force");
                verbs_checked += 1;
            }
        }
    }
    assert!(verbs_checked >= 8 && settings_checked >= 3, "the files name the core's verbs and Settings: {verbs_checked} and {settings_checked} checked");
}
