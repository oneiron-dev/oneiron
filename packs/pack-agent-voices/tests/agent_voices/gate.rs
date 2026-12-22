//! The sentences of the gate (the brief's section 6), one test each, through the base host and the real Gate.

use super::stand_in_cloner::{Answers, ProviderVoice, TABLE_VOICES};
use super::{designed, holds, home, make, name, priced};
use pack_agent_voices::forms::{RefAdded, TargetLook, TargetRow, TargetState};
use pack_agent_voices::{kinds, verbs};
use proofs_host::{refused};

fn look(voice: &str) -> TargetLook {
    TargetLook { voice: voice.into(), provider: name("example-provider") }
}

#[test]
fn s8_money_leaving_a_make_whose_hold_the_lines_cap_refuses_sends_nothing_and_writes_no_target() {
    let mut vault = super::vault_with_no_line(Answers::AtOnce(TargetState::Verified));
    let payer = vault.owner_person();
    let unit = proofs_host::Unit::new(proofs_host::UnitClass::Credit, pack_agent_voices::UNIT_PRICE);
    vault.open_line_with_cap(payer, unit, home(), 100);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-eight-cap"), home());
    let refusal = refused(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()));
    assert_eq!(refusal.word, core_line::words::OVER_CAP, "the line's cap refuses the hold before the body: {refusal}");
    assert!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty(), "nothing reached the provider");
    vault.reopen();
    assert!(super::rows_in_form::<TargetRow>(&mut vault, &kinds::DESIGNED_TARGET).is_empty(), "no pointer is written");
    let line = holds(&mut vault);
    assert!(line.is_empty(), "the cap refused the hold: no hold row is stored, nothing spent: {line:?}");
}
