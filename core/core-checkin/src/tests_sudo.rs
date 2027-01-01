use super::*;
use ProofKind::*;

const HOUR: u64 = 3_600_000;

fn fresh(v: &Vault, login: Option<u64>, now: u64) -> Result<Batch, Refusal> {
    open_sudo(
        &v.view(), person("owner1"), FreshLogin, Strength::HostWord,
        login.map(Moment), Moment(now), project_place("vault"),
    )
}

#[test]
fn a_key_of_ones_own_opens_the_same_sudo_mode_and_no_other_proof_opens_one() {
    let mut v = Vault::new();
    let place = project_place("vault");
    let owner = person("owner1");
    v.apply(open_sudo(&v.view(), owner, HolderKey, Strength::Key, None, Moment(10), place).unwrap()).unwrap();
    assert!(sudo_in_force(read_sudo(&v.view(), owner), Moment(10 + HOUR), 2 * HOUR).is_some());
    let check = |proof, strength| open_sudo(&v.view(), person("owner2"), proof, strength, None, Moment(10), place);
    for proof in [ConfirmByHand, Quorum, DelayWindow, ModelJudgement] {
        assert_eq!(word(check(proof, Strength::Key)), words::NOT_A_SUDO_PROOF, "{proof:?}");
    }
    assert_eq!(word(check(HolderKey, Strength::HostWord)), words::NOT_A_SUDO_PROOF);
    check(HolderKey, Strength::LimitedKey).unwrap();
}

#[test]
fn a_fresh_login_opens_the_mode_once_and_only_within_five_minutes_of_its_moment() {
    let mut v = Vault::new();
    let expires = HOUR + FRESH_LOGIN_WINDOW_MS;
    for (login, now) in [(None, HOUR), (Some(HOUR), expires + 1), (Some(HOUR + 1), HOUR)] {
        assert_eq!(word(fresh(&v, login, now)), words::NOT_A_SUDO_PROOF);
    }
    fresh(&v, Some(HOUR), expires).unwrap();
    v.apply(fresh(&v, Some(HOUR), HOUR + 1_000).unwrap()).unwrap();
    assert_eq!(word(fresh(&v, Some(HOUR), HOUR + 2_000)), words::NOT_A_SUDO_PROOF);
    v.apply(fresh(&v, Some(HOUR + 3_000), HOUR + 4_000).unwrap()).unwrap();
}

#[test]
fn a_sudo_mode_is_not_in_force_at_its_length_or_with_a_length_of_zero() {
    let mut v = Vault::new();
    v.apply(fresh(&v, Some(5 * HOUR), 5 * HOUR).unwrap()).unwrap();
    let row = || read_sudo(&v.view(), person("owner1"));
    assert!(sudo_in_force(row(), Moment(5 * HOUR), 2 * HOUR).is_some());
    for (now, idle) in [(HOUR, 2 * HOUR), (7 * HOUR, 2 * HOUR), (5 * HOUR, 0)] {
        assert_eq!(sudo_in_force(row(), Moment(now), idle), None, "{now} {idle}");
    }
}
