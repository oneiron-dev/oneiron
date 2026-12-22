//! What only two machines that have not met can show. Rule: the same rows give the same state on every machine,
//! nothing is decided by the order of arrival or by a machine's own clock, and what a read has shown as settled
//! or finished is not undone unsaid. Each test pairs the second machine of the one test set-up, acts on both before
//! they meet, exchanges, and reads BOTH machines.

use super::harness::{project};
use core_pack_api::base::fingerprint::Id;
use pack_tasks::forms::{TaskRef, TaskSeen};
use pack_tasks::{verbs};
use proofs_host::Vault;

fn get(vault: &mut Vault, who: &super::harness::Member, task: Id) -> TaskSeen {
    vault.done_by(Some(who.key), verbs::GET, &TaskRef { task }, project())
}
