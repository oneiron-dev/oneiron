//! A move of a pointer that is HELD FOR A PERSON, through the base host with a real ask. The Owner's row
//! "reversible work never asks" stands, and beside it his row "a pointer's move always asks": the queue's nested
//! `code.pointer.advance` is then the one act of a step that waits for him. Each guarded move is a piece of the
//! queue's own work with a key of its own: its next try finds the held act and the Owner's answer.

use crate::{change, owner};
use core_pack_api::base::fingerprint::Id;
use pack_merge_queue::forms::{Moved};
use pack_merge_queue::{verbs};
use proofs_host::{Vault};

/// `ticks` ticks, `apart_ms` apart. A try that waits on a held move is refused with the Gate's word, and taken again.
fn pass(vault: &mut Vault, ticks: usize, apart_ms: u64) {
    for _ in 0..ticks {
        vault.machine.later(apart_ms);
        let (_, refused) = vault.ticks_and_refusals(1);
        assert!(refused.iter().all(|refusal| refusal.word.as_str() == "gate.work_entry_guarded"), "{refused:?}");
    }
}

fn enter(vault: &mut Vault, repository: Id, name: &str) -> Moved {
    owner(vault, verbs::ENTER, &change(repository, name, &[], None))
}
