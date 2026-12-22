//! Card T23-FIRST-KEY (the owner's ruling of 2 Dec 2026): a fresh login, or a key of the person's own, opens a sudo
//! mode in which every risky change goes without another login, until it lapses after its length without use.

use super::*;
use core_people::Strength;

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

/// A key of the person's own (a passkey is one) opens the same mode; a plain confirm, a quorum, a delay window or a
/// model's judgement opens none: they prove no login.
#[test]
fn a_key_of_ones_own_opens_the_same_sudo_mode_and_no_other_proof_opens_one() {
    let mut v = Vault::new();
    let owner = person("owner1");
    v.apply(open_sudo(&v.view(), owner, ProofKind::HolderKey, Strength::Key, None, Moment(10), owner_place()).unwrap()).unwrap();
    assert!(sudo_in_force(read_sudo(&v.view(), owner), Moment(10 + HOUR), 2 * HOUR).is_some());
    for by in [ProofKind::ConfirmByHand, ProofKind::Quorum, ProofKind::DelayWindow, ProofKind::ModelJudgement] {
        assert_eq!(word(open_sudo(&v.view(), person("owner2"), by, Strength::Key, None, Moment(10), owner_place())), words::NOT_A_SUDO_PROOF, "{by:?}");
    }
    let refused = open_sudo(&v.view(), person("owner2"), ProofKind::HolderKey, Strength::HostWord, None, Moment(10), owner_place());
    assert_eq!(word(refused), words::NOT_A_SUDO_PROOF, "a holder key proved only by a host's word is no key of the person's");
    assert!(open_sudo(&v.view(), person("owner2"), ProofKind::HolderKey, Strength::LimitedKey, None, Moment(10), owner_place()).is_ok(), "a passkey opens it");
}

/// Card T23-FIRST-KEY: a fresh login is our host's attestation of a moment, and it opens the
/// mode only within five minutes after that moment and only once; no attestation opens nothing.
#[test]
fn a_fresh_login_opens_the_mode_once_and_only_within_five_minutes_of_its_moment() {
    let mut v = Vault::new();
    let owner = person("owner1");
    let open = |v: &Vault, login: Option<Moment>, at: u64| open_sudo(&v.view(), owner, ProofKind::FreshLogin, Strength::HostWord, login, Moment(at), owner_place());
    assert_eq!(word(open(&v, None, HOUR)), words::NOT_A_SUDO_PROOF, "a session's sign-in");
    assert_eq!(word(open(&v, Some(Moment(HOUR)), HOUR + FRESH_LOGIN_WINDOW_MS + 1)), words::NOT_A_SUDO_PROOF, "too old");
    assert_eq!(word(open(&v, Some(Moment(HOUR + 1)), HOUR)), words::NOT_A_SUDO_PROOF, "later than now");
    v.apply(open(&v, Some(Moment(HOUR)), HOUR + 1_000).unwrap()).unwrap();
    assert_eq!(word(open(&v, Some(Moment(HOUR)), HOUR + 2_000)), words::NOT_A_SUDO_PROOF, "the same login again");
    v.apply(open(&v, Some(Moment(HOUR + 3_000)), HOUR + 4_000).unwrap()).unwrap();
}
