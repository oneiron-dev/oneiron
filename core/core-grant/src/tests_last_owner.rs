//! GR-5's refusal points the way out: the take-back of the vault's last Owner's Grant ends with People's words for
//! every refusal of the lock-out guard (the owner's ruling on the lock-out guard: no Setting lets it through, and a
//! vault is ended by deleting it).

use super::*;

/// The door of the last Owner's Grant: its take-back is refused with `grant.last_owner`, and the refusal says that
/// no Setting lets it through and that the vault is deleted instead.
#[test]
fn gr_5_the_last_owners_take_back_is_refused_and_points_to_deleting_the_vault() {
    let mut v = Log::new(&["alice"]);
    let grant = v.part.standing_of(&v.holder("alice"))[0].id;
    let act = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant }), vec![v.root]);
    let refusal = v.fold(&act).unwrap_err();
    assert_eq!(refusal.word, words::LAST_OWNER);
    assert!(refusal.why.ends_with(core_people::start::LOCK_OUT_WAY), "{}", refusal.why);
}
