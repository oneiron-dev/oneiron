//! The told end (`agentvoice.cloner.told`): a filler's make or delete leaves after its act's commit, and the filler
//! tells its end from an act of its own (the stand-in's job, as the wire's outcome entry does). Through the base host.

use super::stand_in_cloner::Answers;
use super::{designed, home, make, name, priced};
use pack_agent_voices::forms::{RefAdded, TargetDrop, TargetDropped, TargetLook, TargetLooked, TargetRow, TargetState, TargetStateSeen, ToldMakeRow};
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

/// The told makes that wait for an act shown their pointer (a read of the stored rows: the vault is opened again).
fn told_makes(vault: &mut Vault) -> Vec<ToldMakeRow> {
    let told = super::rows_in_form::<ToldMakeRow>(vault, &kinds::TOLD_MAKE);
    vault.reopen();
    told
}

/// A designed voice whose make leaves after the commit; the stand-in's job tells its end.
fn made_then_told(answers: Answers) -> (Vault, TargetRow) {
    let mut vault = super::vault_with(answers);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-told-make"), home());
    assert_eq!(made(&mut vault).state, TargetState::Making);
    let first = pointer(&mut vault).expect("the make's pointer");
    vault.ticks(4);
    (vault, first)
}

#[test]
fn a_make_told_not_done_lets_the_voice_be_made_again_and_its_told_row_goes_in_that_act() {
    let (mut vault, first) = made_then_told(Answers::ToldNotMade);
    assert_eq!(told_makes(&mut vault).len(), 1, "the end waits in its told row");
    assert_eq!(made(&mut vault).state, TargetState::Making, "the voice is made again");
    let again = pointer(&mut vault).expect("the second make's pointer");
    assert_ne!(again.made_by_act, first.made_by_act, "the pointer told not done went in the second make's act");
    assert!(told_makes(&mut vault).is_empty(), "the told row goes in the act that settled its pointer");
}

#[test]
fn a_make_told_done_is_verified_at_the_next_look_with_no_request_to_the_provider() {
    let (mut vault, _) = made_then_told(Answers::ToldMade);
    assert_eq!(look(&mut vault), TargetLooked::Stands { state: TargetState::Verified, crossed: Vec::new() }, "a look the stand-in is asked is refused");
    let settled = pointer(&mut vault).expect("the pointer stands");
    assert!(settled.provider_voice_id.is_some_and(|id| !id.is_empty()), "the told id is kept");
    assert!(told_makes(&mut vault).is_empty(), "the told row goes in the look's act");
}

/// TODAY'S TRUTH (need AV-5): the told entry, reached from the filler's own act, is shown no row of
/// `agentvoice.designed_target` (a table under a reader rule), so it cannot settle the pointer itself and its end
/// waits in a told row. When the core gives AV-5 the entry settles the pointer in its own act and this door turns.
#[test]
fn todays_truth_av5_the_told_entry_from_the_fillers_own_act_is_shown_no_pointer_so_the_end_waits_in_a_told_row() {
    let (mut vault, first) = made_then_told(Answers::ToldMade);
    assert_eq!(pointer(&mut vault), Some(first), "the told entry settled nothing");
    let told = told_makes(&mut vault);
    assert_eq!(told.len(), 1);
    assert!(told[0].done && told[0].provider_voice_id.is_some() && told[0].word.is_empty());
}
