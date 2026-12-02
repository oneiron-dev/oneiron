//! The reads of a pack's own key beside the values handed with its act (`CoreCalls::setting_at`,
//! `setting_of_person`, `setting_origin`), from a pack's seat, through the real Gate on a rooted vault: what each
//! gives and what the core refuses. The `library` pack's one key is kept at the vault and at a shelf, so a person's
//! value and the place above an act's own are shown at Setting's own edge (`core-setting`, `tests/body_read.rs`);
//! here the doors are.

use super::home;
use super::library::{KEY_LOAN_DAYS, LOAN_DAYS_DEFAULT, verbs};
use super::memory_from_a_body::{elsewhere, vault};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place};
use proofs_host::refused;

/// The door: a body's three calls. The promise: the body is answered for its own key inside the place its act was
/// judged at, a project the vault holds included, and no further: a place in another world, a project beside the
/// judged one, a project the vault does not hold, a key the pack did not declare, and a person's value of a key kept
/// at no person's place are each refused in the core's own word. A project that is nowhere and one beyond the judged
/// place answer the same word at the same point, with the pack's own key and with a key that is not its own: a body
/// cannot probe whether a project id exists.
#[test]
fn a_body_reads_its_own_key_beside_its_act_and_is_refused_outside_the_place_it_was_judged_at() {
    let mut vault = vault();
    let someone = Id::of(Purpose::new("proofs.example_packs"), &[b"someone"]);
    let world = home().world;
    let (shelf_room, reading_room) = (vault.start_project("shelf room", world), vault.start_project("reading room", world));
    let nowhere = Place { project: Axis::One(Id::of(Purpose::new("proofs.example_packs"), &[b"a project nowhere"])), ..home() };
    let set = vault.set_signed(None, KEY_LOAN_DAYS, Value::Int(21));
    vault.done_or_confirmed(set, &core_gate::core_body::part_a::setting::SET);
    let read = |vault: &mut proofs_host::Vault, which: u8, place: Place| -> (i64, bool, u64) { vault.owner(verbs::LOAN_DAYS_BESIDE, &(which, place, someone), home()) };
    assert_eq!(read(&mut vault, 0, home()), (21, false, 0), "the key at the act's own place");
    assert_eq!(read(&mut vault, 0, shelf_room), (21, false, 0), "a job judged at the world reads a project the vault holds inside it");
    // The key says `sync: install` (a value kept on the machine it was set on): Setting folds no signed act of one
    // machine's own choice, so the origin names none (`SettingOrigin::acts`).
    assert_eq!(read(&mut vault, 2, home()), (21, false, 0), "the value with a normal key's mark, and no act named for a key of one machine");
    assert_ne!(LOAN_DAYS_DEFAULT, 21);
    let word = |vault: &mut proofs_host::Vault, which: u8, asked: Place, judged: Place| refused(vault.owner_answer(verbs::LOAN_DAYS_BESIDE, &(which, asked, someone), judged)).word.as_str().to_string();
    assert_eq!(word(&mut vault, 0, elsewhere(), home()), "setting.outside_the_judged_place", "another world");
    assert_eq!(word(&mut vault, 0, reading_room, shelf_room), "setting.outside_the_judged_place", "a project beside the judged one");
    assert_eq!(word(&mut vault, 0, nowhere, home()), "setting.outside_the_judged_place", "a project the vault does not hold: the same word");
    assert_eq!(word(&mut vault, 0, nowhere, shelf_room), "setting.outside_the_judged_place", "nowhere, asked from inside a project: the same word");
    assert_eq!(word(&mut vault, 3, home(), home()), "setting.unknown_key", "a key the pack did not declare");
    assert_eq!(word(&mut vault, 3, reading_room, shelf_room), "setting.unknown_key", "a key not its own, at a project beyond the judged place: the key is checked first");
    assert_eq!(word(&mut vault, 3, nowhere, shelf_room), "setting.unknown_key", "a key not its own, at a project that is nowhere: the same word at the same point");
    assert_eq!(word(&mut vault, 1, home(), home()), "setting.place_not_admitted", "a key kept at no person's place");
}
