//! The third run of the row only its named holders read (Sun 6 Dec 2026), through the real Gate: the second reading's
//! lines (a raw put or an archive mark over a held row, a receipt line of the commit that deleted one) and the Owner's
//! access record (the owner's ruling PERSONBAND-OWNER-READ, its second half: "you can open and read but access gets
//! logged", "they can see the access log if they want to").
//!
//! Since the row `owner-reads-write-no-access-record` the Gate writes no such record, on no read and on no write: a
//! test that held one record an act holds none, under the name it had, and the Owner is given and writes the same
//! rows. What holds of the log itself (who reads it, that no body writes it) is held on a record that stood before
//! ([`a_record_stood`]), as a standing vault keeps its own.

use super::*;
use core_rows::memory::{
    OwnerAccess,
};
use core_rows::store::RowKey;

fn a_page() -> RowKey {
    core_memory::shapes::entity_key(page("a-diary"))
}

/// Every access record the store holds, read through the Store's own view.
fn records(gate: &Gate) -> Vec<OwnerAccess> {
    core_memory::owner_access_of(&gate.store.snapshot(), None)
}

/// The Owner's call of a pack's verb at home.
fn as_owner<T: Serialize>(gate: &mut Gate, name: &str, verb: &Name, form: &T, ms: u64) -> CallAnswer {
    let frame = ActInput { args: postcard::to_allocvec(form).expect("a test form encodes"), ..ActInput::default() };
    call_framed(gate, name, verb, frame, home(), at(ms))
}

/// The Owner's call of a core write ACTING FOR `for_whom` (a member): the act runs under both, the Owner first.
fn owner_acting_for<T: Serialize>(gate: &mut Gate, name: &str, verb: &str, form: &T, for_whom: &Member, ms: u64) -> CallAnswer {
    let call = crate::types::CallId::of(&[name.as_bytes()]);
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(form).expect("a test form encodes"), ..ActInput::default() };
    let presented = gate.present_signing_key(call, at(ms)).expect("this machine keeps the key that signs for the Owner");
    let for_whom = Some(core_decls::grant::Holder { kind: core_decls::grant::HolderKind::Person, id: for_whom.person });
    let verb = Name::parse(verb).expect("a verb name");
    gate.call(crate::types::CallReq { call, verb, input: frame.encode(), presented, for_whom, place: home() }, at(ms))
}

/// Reading 0.2 (the second reading's MED 1): a core verb's write is judged by every PERSON on the act's way, not by
/// its first reader alone. The Owner, whose sight is the widest there is, acting for B, cannot edit, archive or
/// delete A's held page, which B is not shown: each is refused, and A's page reads as A wrote it.
#[test]
fn the_owner_acting_for_b_cannot_edit_archive_or_delete_a_page_b_is_not_shown() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page("a-diary"), offset: 0, remove: 0, insert: "For B. ".into(), source: Source::UserStated, written_from: Vec::new() };
    let tries = [
        owner_acting_for(&mut gate, "the Owner for B edits A's page", "memory.edit_document", &edit, &b, 5_000),
        owner_acting_for(&mut gate, "the Owner for B archives A's page", "memory.archive", &a_page(), &b, 5_100),
        owner_acting_for(&mut gate, "the Owner for B deletes A's page", "memory.delete_own", &a_page(), &b, 5_200),
    ];
    for answer in tries {
        assert!(matches!(answer, CallAnswer::Refused { .. }), "the Owner acting for B wrote A's page: {answer:?}");
    }
    assert_eq!(a_reads(&mut gate, &a), as_a_wrote_it(), "A's page reads as A wrote it");
    assert_eq!(records(&gate), Vec::new(), "nothing was given or written, so nothing is recorded");
}
