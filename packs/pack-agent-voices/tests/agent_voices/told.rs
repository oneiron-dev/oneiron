//! The told end (`agentvoice.cloner.told`): a filler's make or delete leaves after its act's commit, and the filler
//! tells its end from an act of its own (the stand-in's job, as the wire's outcome entry does). Through the base host.

use super::stand_in_cloner::Answers;
use super::{designed, home, make, name, priced};
use pack_agent_voices::forms::{RefAdded, TargetDrop, TargetDropped, TargetLook, TargetLooked, TargetRow, TargetState, TargetStateSeen};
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

/// A verified voice dropped by the Owner (its delete answered "not known"), then the stand-in's job tells (or not).
fn dropped_then_told(end: Option<bool>) -> (TargetDropped, TargetLooked) {
    let mut vault = super::vault_with(Answers::DeleteTold(end));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-told-delete"), home());
    assert_eq!(made(&mut vault).state, TargetState::Verified);
    let dropped: TargetDropped = vault.owner(verbs::TARGET_DROP, &TargetDrop { voice: "narrator".into(), provider: name("example-provider") }, home());
    vault.ticks(4);
    (dropped, look(&mut vault))
}

#[test]
fn a_delete_told_done_reads_deleted_and_the_answer_inside_the_act_reads_not_known_yet() {
    let (dropped, looked) = dropped_then_told(Some(true));
    assert_eq!(dropped, TargetDropped { asked_provider: true, deleted: None, word: String::new() }, "the delete leaves after the commit: not known yet");
    assert_eq!(looked, TargetLooked::Dropped { dropped: TargetDropped { asked_provider: true, deleted: Some(true), word: String::new() } });
}

#[test]
fn a_delete_told_not_done_reads_not_deleted_with_its_word() {
    let (_, looked) = dropped_then_told(Some(false));
    assert_eq!(looked, TargetLooked::Dropped { dropped: TargetDropped { asked_provider: true, deleted: Some(false), word: "voice_in_use".into() } });
}

#[test]
fn a_delete_never_told_reads_not_known_yet() {
    let (_, looked) = dropped_then_told(None);
    assert_eq!(looked, TargetLooked::Dropped { dropped: TargetDropped { asked_provider: true, deleted: None, word: String::new() } });
}

#[test]
fn a_told_for_an_act_no_pointer_waits_for_changes_nothing() {
    let mut vault = super::vault_with(Answers::ToldOtherAct);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-told-other"), home());
    assert_eq!(made(&mut vault).state, TargetState::Making);
    let before = pointer(&mut vault);
    vault.ticks(4);
    assert!(super::rows_in_form::<pack_agent_voices::forms::CloneTold>(&mut vault, &super::stand_in_cloner::TABLE_ENDS).is_empty(), "the end was told");
    vault.reopen();
    assert_eq!(pointer(&mut vault), before, "a told under another act changes nothing");
}
