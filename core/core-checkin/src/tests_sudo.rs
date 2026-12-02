//! Card T23-FIRST-KEY (the owner's ruling of 2 Dec 2026): a fresh login, or a key of the person's own, opens a sudo
//! mode in which every risky change goes without another login, until it lapses after its length without use.

use super::*;

const HOUR: u64 = 3_600_000;

fn owner_place() -> Place {
    project_place("vault")
}

/// The default length of the mode, as its declaration gives it to every vault.
fn default_idle() -> u64 {
    let decl = setting_keys().into_iter().find(|k| k.name == keys::SUDO_IDLE_MS).expect("Check-in declares the sudo length");
    assert!(decl.set_by == core_decls::setting::SetBy::Risky, "its length is a risky Setting");
    u64::try_from(decl.default.as_int().expect("a length")).expect("not below 0")
}

/// The promise "a fresh login enters sudo mode; you don't log in again per setting": after one fresh login, risky
/// changes go one after another without another login while each comes within the length of the last; the mode
/// lapses two hours (the default) after its last use, and the refusal names what opens it again.
#[test]
fn a_fresh_login_opens_a_sudo_mode_that_lapses_two_hours_after_its_last_use() {
    let idle = default_idle();
    assert_eq!(idle, 2 * HOUR);
    let mut v = Vault::new();
    let owner = person("owner1");
    assert_eq!(sudo_in_force(&v.view(), owner, Moment(0), idle), None, "no mode before a fresh login");
    v.apply(open_sudo(&v.view(), owner, ProofKind::FreshLogin, Moment(0), owner_place()).unwrap()).unwrap();
    for at in [HOUR, 2 * HOUR + HOUR / 2, 4 * HOUR] {
        v.apply(use_sudo(&v.view(), owner, Moment(at), idle, owner_place()).unwrap()).unwrap();
    }
    assert_eq!(read_sudo(&v.view(), owner).map(|row| (row.opened_by, row.last_use)), Some((ProofKind::FreshLogin, Moment(4 * HOUR))));
    let lapsed = use_sudo(&v.view(), owner, Moment(6 * HOUR), idle, owner_place());
    assert_eq!(word(lapsed), words::SUDO_LAPSED, "two hours without use end the mode");
    assert_eq!(sudo_in_force(&v.view(), person("owner2"), Moment(4 * HOUR), idle), None, "a mode is one person's");
}

/// A key of the person's own (a passkey is one) opens the same mode; a plain confirm, a quorum, a delay window or a
/// model's judgement opens none: they prove no login.
#[test]
fn a_key_of_ones_own_opens_the_same_sudo_mode_and_no_other_proof_opens_one() {
    let mut v = Vault::new();
    let owner = person("owner1");
    v.apply(open_sudo(&v.view(), owner, ProofKind::HolderKey, Moment(10), owner_place()).unwrap()).unwrap();
    assert!(sudo_in_force(&v.view(), owner, Moment(10 + HOUR), 2 * HOUR).is_some());
    for by in [ProofKind::ConfirmByHand, ProofKind::Quorum, ProofKind::DelayWindow, ProofKind::ModelJudgement] {
        assert_eq!(word(open_sudo(&v.view(), person("owner2"), by, Moment(10), owner_place())), words::NOT_A_SUDO_PROOF, "{by:?}");
    }
}

/// CK23 for the mode: an erased person's sudo row is deleted with the rest of what Check-in keeps of them.
#[test]
fn an_erased_persons_sudo_mode_is_deleted() {
    let mut v = Vault::new();
    let owner = person("owner1");
    v.apply(open_sudo(&v.view(), owner, ProofKind::FreshLogin, Moment(0), owner_place()).unwrap()).unwrap();
    v.apply(erase_person(&v.view(), owner)).unwrap();
    assert_eq!(read_sudo(&v.view(), owner), None);
}
