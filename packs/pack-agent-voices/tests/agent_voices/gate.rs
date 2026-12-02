//! The sentences of the gate (the brief's section 6), one test each, through the base host and the real Gate.

use super::stand_in_cloner::{Answers, ProviderVoice, TABLE_VOICES};
use super::{captured, designed, holds, home, make, name, priced, voice_for, vault_with};
use core_gate::CallAnswer;
use core_grant::Reach;
use core_line::HoldStage;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_agent_voices::forms::{RefAdded, RefRemove, TargetDrop, TargetDropped, TargetLook, TargetLooked, TargetRow, TargetState, TargetStateSeen, VoiceGiven};
use pack_agent_voices::{kinds, verbs, words};
use proofs_host::{decode, done, refused};

fn look(voice: &str) -> TargetLook {
    TargetLook { voice: voice.into(), provider: name("example-provider") }
}

#[test]
fn s1_with_a_designed_voice_and_an_offer_that_takes_a_clip_with_each_call_voice_for_hands_the_clip() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let added: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-one"), home());
    assert_eq!((added.clips, added.crossed.len()), (1, 0));
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", true), home());
    let VoiceGiven::Clips { voice, register, clips } = given else { panic!("an offer that takes a clip each call gets the clip") };
    assert_eq!((voice.as_str(), register.as_str(), clips), ("narrator", "calm", vec![super::clip("designed-one")]));
    // The same voice for an offer that renders in a voice made there: none is made, so there is no voice.
    let none = refused(vault.owner_answer(verbs::VOICE_FOR, &voice_for("narrator", false), home()));
    assert_eq!(none.word, words::NO_VOICE, "{none}");
}

#[test]
fn s2_the_owners_make_holds_the_price_once_on_the_payers_line_and_the_look_settles_making_to_verified() {
    let mut vault = vault_with(Answers::NotYet);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-two"), home());
    let first: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(first.state, TargetState::Making, "the filler's request has not been answered: the pointer is making");
    // The look, a verb that declares no money, settles the pointer; asked again it changes nothing.
    for _ in 0..2 {
        let looked: TargetLooked = vault.owner(verbs::TARGET_LOOK, &look("narrator"), home());
        assert_eq!(looked, TargetLooked::Stands { state: TargetState::Verified, crossed: Vec::new() });
    }
    // A second make on the standing pointer is refused: no second make leaves and no second price is spent.
    let again = refused(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()));
    assert_eq!(again.word, words::TARGET_EXISTS, "{again}");
    let line = holds(&mut vault);
    let spent: Vec<_> = line.iter().filter(|hold| hold.stage == HoldStage::Spent).collect();
    assert_eq!(spent.len(), 1, "one hold of the price, settled once, after make, look, look and a refused make: {line:?}");
    assert_eq!((spent[0].amount, spent[0].charged), (500, 500));
    // The refused make's own hold was taken and given back before anything was sent: two rows, none left Held.
    let given_back = line.iter().filter(|hold| hold.stage == HoldStage::GivenBack).count();
    assert_eq!((line.len(), given_back), (2, 1), "the make's hold spent, the refused make's given back: {line:?}");
    vault.reopen();
    assert_eq!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).len(), 1, "one voice at the provider: no second make was sent");
    vault.reopen();
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", false), home());
    assert!(matches!(given, VoiceGiven::Target { ref provider_voice_id } if provider_voice_id.starts_with("stand-in-voice-")), "{given:?}");
}

#[test]
fn s2_a_stewards_make_on_the_line_they_pay_is_held_for_an_ask_and_sends_nothing() {
    let mut vault = super::vault_with_no_line(Answers::AtOnce(TargetState::Verified));
    let steward = vault.let_in("member-1", None);
    vault.give(Holder::person(steward.person.id()), Some(roles::STEWARD), &[], Reach::At(home()));
    let unit = proofs_host::Unit::new(proofs_host::UnitClass::Credit, pack_agent_voices::UNIT_PRICE);
    vault.open_line_with_cap(steward.person, unit, home(), 10_000);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("guide", "calm", "designed-two-guide"), home());
    let asked = vault.call(Some(steward.key.clone()), verbs::TARGET_MAKE, priced(&make("guide"), 500), home());
    assert!(matches!(asked, CallAnswer::Held { .. }), "the steward's make is held for an ask: {asked:?}");
    assert!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty(), "the held make sent nothing");
    vault.reopen();
    // One yes covers the make's own chain: the filler's make (the same class, a fill) goes under it with no second ask.
    let (receipts, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "{refusals:?}");
    assert_eq!(receipts.iter().filter(|r| r.verb == verbs::TARGET_MAKE && r.end == core_gate::ReceiptEnd::Applied).count(), 1, "{receipts:?}");
    assert!(vault.open_asks().is_empty(), "no second ask");
    assert_eq!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).len(), 1, "after the yes one voice is made at the provider");
    vault.reopen();
    let line = holds(&mut vault);
    assert_eq!(line.iter().filter(|hold| hold.stage == HoldStage::Spent).map(|hold| hold.charged).collect::<Vec<_>>(), vec![500], "one price on the steward's line: {line:?}");
}

#[test]
fn s8_money_leaving_a_make_with_no_line_to_hold_on_sends_nothing_and_writes_no_target() {
    let mut vault = super::vault_with_no_line(Answers::AtOnce(TargetState::Verified));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-eight"), home());
    let refusal = refused(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()));
    assert_eq!(refusal.word.as_str(), "gate.no_line_of_place", "{refusal}");
    assert!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty(), "nothing reached the provider");
    vault.reopen();
    assert!(super::rows_in_form::<TargetRow>(&mut vault, &kinds::DESIGNED_TARGET).is_empty(), "no pointer is written");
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

#[test]
fn s4_drop_the_pointer_and_make_it_again_the_same_clips_a_new_pointer_and_the_vaults_clips_unchanged() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-four"), home());
    let clips_before: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::DESIGNED_REF).collect();
    assert_eq!(clips_before.len(), 1, "the designed pack sits in its table");
    vault.reopen();
    let made: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(made.state, TargetState::Verified);
    let first: Vec<TargetRow> = super::rows_in_form(&mut vault, &kinds::DESIGNED_TARGET);
    vault.reopen();
    let first_at_provider = vault.rows_of::<ProviderVoice>(&TABLE_VOICES);
    vault.reopen();
    let dropped: TargetDropped = vault.owner(verbs::TARGET_DROP, &TargetDrop { voice: "narrator".into(), provider: name("example-provider") }, home());
    assert_eq!(dropped, TargetDropped { asked_provider: true, deleted: Some(true), word: String::new() });
    assert!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty(), "the provider was asked to delete its copy");
    vault.reopen();
    let _: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()), &verbs::TARGET_MAKE).0);
    let second: Vec<TargetRow> = super::rows_in_form(&mut vault, &kinds::DESIGNED_TARGET);
    assert_eq!((first.len(), second.len()), (1, 1));
    assert_ne!(first[0].provider_voice_id, second[0].provider_voice_id, "a new pointer");
    assert_eq!(first[0].clips_digest, second[0].clips_digest, "the pointer names the same clips");
    vault.reopen();
    let at_provider = vault.rows_of::<ProviderVoice>(&TABLE_VOICES);
    assert_eq!((first_at_provider.len(), at_provider.len()), (1, 1));
    assert_eq!(at_provider[0].clips_print, first_at_provider[0].clips_print, "the provider was sent the same clip bytes");
    let clips_after: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::DESIGNED_REF).collect();
    assert_eq!(clips_before, clips_after, "the vault's clips are unchanged");
}

#[test]
fn s6_a_member_who_may_not_read_the_person_a_clip_was_captured_from_gets_neither_the_clip_nor_its_row() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let subject = vault.let_in("member-1", None);
    let other = vault.let_in("member-2", Some(home()));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", subject.person.id(), "captured-six"), home());
    // The Owner, who reads member-1, gets the clip: the row is there and the read gives it.
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("guide", true), home());
    assert!(matches!(given, VoiceGiven::Clips { .. }));
    // member-2, a member here who may not read member-1, gets no voice from it.
    let refusal = refused(vault.call_as(&other.key, verbs::VOICE_FOR, &voice_for("guide", true), home()));
    assert_eq!(refusal.word, words::NO_VOICE, "{refusal}");
    // Nor can member-2 remove it: the row is not shown to them.
    let refusal = refused(vault.call_as(&other.key, verbs::REF_REMOVE, &RefRemove { voice: "guide".into(), register: "calm".into() }, home()));
    assert_eq!(refusal.word, words::NO_SUCH_REF, "{refusal}");
    // Nor overwrite it: a pack of their own at the same voice and register is refused, and the clip stays. The check
    // that refuses is the person check of ref.add: member-2 is not shown member-1's row (`ref_invalid`).
    let overwrite = vault.call_as(&other.key, verbs::REF_ADD, &captured("guide", "calm", subject.person.id(), "captured-six-over"), home());
    let refusal = refused(overwrite);
    assert_eq!(refusal.word, words::REF_INVALID, "{refusal}");
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("guide", true), home());
    assert!(matches!(given, VoiceGiven::Clips { ref clips, .. } if clips == &vec![super::clip("captured-six")]), "{given:?}");
}

#[test]
fn s7_erase_the_person_the_captured_clips_and_the_targets_made_from_them_are_gone_with_the_body_switched_off() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let subject = vault.let_in("member-1", None);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", subject.person.id(), "captured-seven"), home());
    let _: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("guide"), 500), home()), &verbs::TARGET_MAKE).0);
    let marker = b"captured-seven-audio";
    assert_eq!(vault.tables_holding(marker), vec![format!("{} ({})", kinds::REF, kinds::REF)], "before the erase the clip sits in the pack's row");
    vault.reopen();
    assert_eq!(super::rows_in_form::<TargetRow>(&mut vault, &kinds::TARGET).len(), 1, "one pointer made from the clip");
    vault.reopen();
    // The erase reaches everything with the pack's body switched off: it is the core's, by the rows' sources.
    let off = super::name("pack.switch_off");
    let switched = vault.owner_answer(off.clone(), &pack_agent_voices::PACK, core_vault::log::log_place());
    vault.done_or_confirmed(switched, &off);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, subject.person.id()), core_vault::log::log_place());
    assert!(vault.tables_holding(marker).is_empty(), "no stored row holds the clip's audio");
    vault.reopen();
    assert!(vault.tables_holding(b"words of captured-seven").is_empty(), "no stored row holds the clip's words");
    vault.reopen();
    assert!(super::rows_in_form::<TargetRow>(&mut vault, &kinds::TARGET).is_empty(), "the pointer made from it is gone");
}
