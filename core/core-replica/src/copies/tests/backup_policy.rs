//! The switch review's second HIGH (the switch's design, part 15, R7), Replica's share: a backup landed into an empty
//! place says which revision of the policy of encryption its log states, so that the Owner who joins the copy on his
//! word is shown what the backup held before he states the policy again.

use super::*;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::{SettingActPayload, SettingPlace, SlotWrite};

/// The promise: the report of a landing names the highest revision an act of the image's log states, with that act's
/// moment; an image whose log states none names none (revision 1, the build's default, stood).
#[test]
fn a_backup_landed_into_an_empty_place_names_the_revision_of_its_policy_of_encryption() {
    let custody = KeyCustody::default();
    let kinds = kinds_here();
    let facts = RestoreFacts { kinds: &kinds, custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let mut s = source();
    let key = FileKey::generate();
    let landed = land_into_empty(&new_store("copy one").0.snapshot(), &image_of(&s.store, &key), &key, &facts).expect("lands");
    assert_eq!(landed.report.backup_policy, None, "no act states a policy");

    let view = s.store.snapshot();
    let signer = s.ks.public(&s.owner).expect("the owner's key");
    let seq = core_vault::log::signer_seq(&view, &signer).map_or(0, |seq| seq.last) + 1;
    let revision_2 = Policy::default_of_the_build().next_revision();
    let write = SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, &revision_2.to_value(), Vec::new());
    let payload = SettingActPayload { writes: vec![write] }.encode();
    let body = ActBody { vault: Some(s.vault), kind: core_setting::ACT_SET, payload, signer, seq, parents: core_vault::log::heads(&view), at: Moment(7), actor: None };
    let act = SignedAct::sign(body, &s.ks, &s.owner).expect("signed");
    let (log, _) = core_vault::log::append_many(&view, std::slice::from_ref(&act)).expect("the act enters the log");
    apply(&mut s.wh, log);
    let landed = land_into_empty(&new_store("copy two").0.snapshot(), &image_of(&s.store, &key), &key, &facts).expect("lands");
    assert_eq!(landed.report.backup_policy, Some((2, Moment(7))), "revision 2, stated at the act's moment");
}
