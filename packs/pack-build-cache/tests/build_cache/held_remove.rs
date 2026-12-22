//! A remove whose inner delete ALONE is held for a person (the core's held acts in depth, H2D; landing 61's rule
//! that a call that may be held names the rows it takes). The Owner's row lets the storer's own remove go with no
//! ask (its effect `buildcache.rows`); the core's `memory.delete_own` inside it is still asked (`memory.content`).

use super::*;
use core_gate::core_body::part_a::memory as memory_verbs;

/// The row of ids is read by its record's readers alone (READY's line 2): a reader of another project, who may not
/// read the project's record, is shown no row of ids of it, by its key (the core's `memory.read_row`, at the
/// reader's own place) and by a lookup there; the Owner, who reads the record, is served through its row of ids.
#[test]
fn a_reader_who_may_not_read_the_record_is_shown_no_row_of_ids_of_it_by_key_or_by_a_lookup() {
    let mut vault = installed();
    let stored: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    set_reuse_to_any(&mut vault);
    let (ids_at, record_at) = {
        let rows = vault.stored_rows();
        let of = |kind: &Name| rows.iter().find(|(_, row)| &row.kind == kind).map(|(at, _)| at.clone()).expect("the row");
        (of(&kinds::RESULT_IDS), of(&kinds::RESULT))
    };
    vault.reopen();
    let id_text = hex::encode(&stored.result.to_stored());
    let reader = vault.let_in("a member of another project", Some(elsewhere()));
    vault.give(Holder::person(reader.person), None, &[memory_verbs::READ_ROW], Reach::At(elsewhere()));
    let mut readers_answer = Vec::new();
    for at in [&ids_at, &record_at] {
        // The core's read takes its place from the call, not the input.
        let by_key = ActInput { args: postcard::to_allocvec(at).expect("a row's key encodes"), ..ActInput::default() };
        let (output, _) = done(vault.call(Some(reader.key), memory_verbs::READ_ROW, by_key, elsewhere()), &memory_verbs::READ_ROW);
        assert!(!output.windows(id_text.len()).any(|w| w == id_text.as_bytes()), "the reader is shown nothing of {at:?}");
        assert!(!output.windows(at.key.len()).any(|w| w == at.key.as_slice()), "the reader is shown nothing of {at:?}");
        readers_answer.push(output);
    }
    let there: LookupOutput = decode(&done(vault.call(Some(reader.key), verbs::LOOKUP, frame(&asking(stored.key, "tree-1"), elsewhere()), elsewhere()), &verbs::LOOKUP).0);
    assert_eq!(there, LookupOutput::Missed);
    // The Owner reads the record by its key where the reader is shown nothing, and his lookup is served through the
    // row of ids. (The core's read by key gives no row of a table to anyone, the Owner too: a row of ids is reached
    // by the lookup alone.)
    let (output, _) = done(vault.owner_answer(memory_verbs::READ_ROW, &record_at, project()), &memory_verbs::READ_ROW);
    assert_ne!(output, readers_answer[1], "the Owner is shown the record the reader is not");
    assert_eq!(hit(lookup(&mut vault, stored.key, "tree-1")).result, stored.result);
}
