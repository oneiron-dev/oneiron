//! Control for planned rotation, distinct from loss of the only credential. Synthetic People fold, not a door test.
use super::*;

#[test]
fn the_next_key_of_an_agent_proves_the_same_person_after_the_first_is_retired() {
    let (mut v, owner, _) = start_a();
    let agent = v.invite_and_accept(&owner, v.first, PersonKind::Agent);
    let power = v.with_power();
    let (old, old_public) = v.enrol(&owner, agent, KeyClass::Device, &power).expect("initial enrollment");
    let (new, _) = v.enrol(&old, agent, KeyClass::Device, &power).expect("live agent key vouches");
    let remove = remove_key(&v.part, agent, old_public).expect("retire the former key");
    v.fold(&new, remove, &power).expect("the replacement authorizes retirement");
    let ch = challenge(3);
    assert_eq!(prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&new, &ch)).expect("replacement proof").person, agent);
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&old, &ch))), words::KEY_NOT_BOUND);
}
