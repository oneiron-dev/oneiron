//! The told end (`agentvoice.cloner.told`): a filler's make or delete leaves after its act's commit, and the filler
//! tells its end from an act of its own (the stand-in's job, as the wire's outcome entry does). Through the base host.

use super::{home, make, name, priced};
use pack_agent_voices::forms::{TargetLook, TargetLooked, TargetRow, TargetStateSeen};
use pack_agent_voices::{kinds, verbs};
use proofs_host::{Vault, decode, done};

fn made(vault: &mut Vault) -> TargetStateSeen {
    decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()), &verbs::TARGET_MAKE).0)
}

/// The voice's pointer (a read of the stored rows closes the vault: it is opened again).
fn pointer(vault: &mut Vault) -> Option<TargetRow> {
    let target = super::rows_in_form::<TargetRow>(vault, &kinds::DESIGNED_TARGET).into_iter().next();
    vault.reopen();
    target
}

fn look(vault: &mut Vault) -> TargetLooked {
    vault.owner(verbs::TARGET_LOOK, &TargetLook { voice: "narrator".into(), provider: name("example-provider") }, home())
}
