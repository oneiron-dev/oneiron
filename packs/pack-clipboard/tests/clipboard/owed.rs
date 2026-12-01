//! The tests every pack owes (the guide, part 6) that the gate's sentences do not already carry: the installed pack
//! used with no step by hand, and a close, reopen and tick, are sentence 3's test.

use crate::gate::{TEST, holding, home, index_rows_naming, list, three_captured};
use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use pack_clipboard::forms::{ClipFound, ClipSeen, FindArgs, ListArgs};
use pack_clipboard::{PACK, verbs};
use proofs_host::{decode, done, holds, refused};

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another person's clipboard"]))
}

/// A person with no Grant is refused at the clips' place; a member whose reach is another place, who holds the
/// pack's powers there, is refused at the clips' place and finds none from her own.
#[test]
fn a_second_reader_who_must_not_see_does_not_see() {
    let mut vault = three_captured();
    let all = ListArgs { before: None, limit: 100 };
    let gus = vault.let_in("Gus", None).key;
    assert_eq!(refused(vault.call_as(&gus, verbs::LIST, &all, home())).word.as_str(), "grant.missing_power");
    let mia = vault.let_in("Mia", Some(elsewhere())).key;
    assert!(!matches!(vault.call_as(&mia, verbs::LIST, &all, home()), CallAnswer::Done { .. }), "her reach is not the clips' place");
    let (bytes, _) = done(vault.call_as(&mia, verbs::LIST, &all, elsewhere()), &verbs::LIST);
    assert_eq!(decode::<Vec<ClipSeen>>(&bytes), Vec::new(), "she holds the power at her own place and sees no clip there");
    let (bytes, _) = done(vault.call_as(&mia, verbs::FIND, &FindArgs { words: "heron".into(), limit: 10 }, elsewhere()), &verbs::FIND);
    assert!(decode::<Vec<ClipFound>>(&bytes).is_empty());
    assert_eq!(list(&mut vault).len(), 3, "the person whose clips they are sees all three");
}

/// The Owner's erase of a clip reaches its record, its index entries and every row that names it, with the pack
/// switched off.
#[test]
fn an_erase_reaches_every_row_of_a_clip_with_the_body_switched_off() {
    let mut vault = three_captured();
    let sandpiper = list(&mut vault).into_iter().find(|c| c.text.starts_with("sandpiper")).expect("captured").clip;
    assert!(!holding(&mut vault, b"sandpiper").is_empty() && !index_rows_naming(&mut vault, sandpiper).is_empty(), "the clip is stored and indexed");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&record_key(RecordId(sandpiper)), home());
    let held = holding(&mut vault, b"sandpiper");
    assert!(held.is_empty(), "rows that still hold the erased clip's words: {held:?}");
    let id = sandpiper.to_stored();
    let naming: Vec<String> = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| key.table.as_str().starts_with("memory.") && row.kind.as_str() != "memory.erase_mark" && (holds(&key.key, &id) || holds(&row.body, &id)))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect();
    assert!(naming.is_empty(), "rows of Memory left of the erased clip: {naming:?}");
}
