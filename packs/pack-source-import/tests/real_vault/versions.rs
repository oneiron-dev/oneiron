//! A live session imported again as it grows (TURN-AFTER-SUPERSEDE): a history whose turns only grew keeps ONE
//! document, which gains a version at each import, so a reference to one of its turns reads the same words after
//! the next import. A history rewritten inside (a turn changed or taken out) lands a new document, and says so.

use crate::fixtures::{attach, documents_of, installed, read, run, turns};
use crate::models::session_log;
use core_pack_api::base::fingerprint::Id;
use pack_source_import::forms::{Adapter, Format, Ran, Read, ReadAnswer, VersionSeen};
use proofs_host::Vault;

const LIVE: [(&str, &str, Option<&str>); 6] = [
    ("user", "Write the harbour note", None),
    ("assistant", "Here is the harbour note with every berth named.", Some("stand-in-model-a")),
    ("user", "Now the tide table", None),
    ("assistant", "High water at six.", Some("stand-in-model-a")),
    ("user", "And the pilot's hours", None),
    ("assistant", "The pilot boards from seven.", Some("stand-in-model-b")),
];

/// One import of the first `turns` lines of the live session.
fn import(vault: &mut Vault, source: Id, turns: usize) -> Ran {
    run(vault, source, session_log(&LIVE[..turns]).as_bytes(), Some("s-1"))
}

fn versions(vault: &mut Vault, document: Id) -> Vec<(u32, Option<Id>, u32)> {
    let ReadAnswer::Versions(seen) = read(vault, Read::Versions { document }) else { panic!("versions") };
    assert_eq!(seen.document, document);
    seen.versions.into_iter().map(|VersionSeen { version, batch, turns }| (version, batch, turns)).collect()
}

/// A reference to a turn of version 1 (its segment id) reads the same turn, byte for byte, at version 3: the same
/// speaker, time, words and model, under the same segment id of the same document.
#[test]
fn a_reference_to_a_turn_of_version_1_reads_the_same_bytes_at_version_3() {
    let mut vault = installed();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let first = import(&mut vault, source, 2);
    let document = documents_of(&mut vault, first.batch)[0];
    let at_first = turns(&mut vault, document).turns;
    let referenced = at_first[1].clone();
    import(&mut vault, source, 4);
    import(&mut vault, source, 6);
    let at_third = turns(&mut vault, document).turns;
    let found = at_third.iter().find(|turn| turn.segment == referenced.segment).expect("the referenced turn reads at version 3");
    assert_eq!(postcard::to_allocvec(found).unwrap(), postcard::to_allocvec(&referenced).unwrap(), "the same bytes");
    assert_eq!(at_third[..2], at_first[..], "every turn of version 1 reads on");
}
