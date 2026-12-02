//! The owner's ruling T23-FIRST-KEY through the Gate's door, on a vault our host roots: an Owner who holds no key
//! proves a risky change by a FRESH LOGIN, which opens a sudo mode ("Fresh login enters Sudo mode you don't relogin
//! per setting"); while it lasts every risky change goes through with no other login, and the fold of each signed
//! change takes the mode's mark in place of a key; it lapses after its length without use.

use crate::vault_place;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_gate::core_body::part_b::checkin::{OPEN_SUDO, OpenSudoArgs};
use core_gate::tables::keys::RECOVERY_WAIT_MS;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use proofs_host::{Build, Vault, done, refused};

fn recovery_wait(vault: &mut Vault) -> Value {
    let read: setting_verbs::ValueInForce = vault.owner(setting_verbs::READ, &RECOVERY_WAIT_MS, vault_place());
    read.value
}

/// Our host's attestation of a fresh login of the Owner now, as its sign-in code makes it right after it judged the
/// password (or the outside provider's login) again.
fn attested_login(vault: &mut Vault) -> core_people::proof::FreshLogin {
    let (owner, at) = (vault.owner_person(), Moment(vault.now()));
    vault.host().gate().attest_fresh_login(owner, at).expect("our host's key is kept on the hosted machine")
}

fn open_with(vault: &mut Vault, login: Option<core_people::proof::FreshLogin>) -> core_gate::types::CallAnswer {
    vault.owner_answer(OPEN_SUDO, &OpenSudoArgs { by: core_checkin::ProofKind::FreshLogin, login }, vault_place())
}

/// The fresh login: the host's attestation, handed in by the Owner's own call.
fn fresh_login(vault: &mut Vault) {
    let login = attested_login(vault);
    let opened = open_with(vault, Some(login));
    vault.done_or_confirmed(opened, &OPEN_SUDO);
}

#[test]
fn an_owner_with_no_key_makes_risky_changes_in_a_sudo_mode_a_fresh_login_opened_until_it_lapses() {
    let mut vault = Vault::open_hosted(Build::default());
    let before = refused(vault.set(None, RECOVERY_WAIT_MS, Value::Int(0)));
    assert_eq!(before.word, core_checkin::words::SUDO_LAPSED, "the refusal asks for a fresh login: {}", before.why);
    assert!(before.why.contains("checkin.sudo_idle_ms"), "it names the Setting of the mode's length: {}", before.why);
    fresh_login(&mut vault);
    done(vault.set(None, RECOVERY_WAIT_MS, Value::Int(0)), &setting_verbs::SET);
    done(vault.set(None, RECOVERY_WAIT_MS, Value::Int(3_600_000)), &setting_verbs::SET);
    assert_eq!(recovery_wait(&mut vault), Value::Int(3_600_000), "both risky changes landed with one login");
    vault.reopen();
    assert_eq!(recovery_wait(&mut vault), Value::Int(3_600_000), "the fold of the log counts them after a close and an open");
    // Two hours without use: the mode lapses, and the next risky change asks for a fresh login again.
    vault.tick_after(2 * 3_600_000);
    let after = refused(vault.set(None, RECOVERY_WAIT_MS, Value::Int(0)));
    assert_eq!(after.word, core_checkin::words::SUDO_LAPSED, "{}", after.why);
    assert_eq!(recovery_wait(&mut vault), Value::Int(3_600_000), "nothing changed");
}

/// The mode is opened only by a fresh login or a key of the person's own: a key claimed by a call the host's word
/// proves is refused, and so is any other proof kind.
#[test]
fn a_sudo_mode_is_not_opened_by_a_key_the_caller_did_not_present() {
    let mut vault = Vault::open_hosted(Build::default());
    let by_key = refused(vault.owner_answer(OPEN_SUDO, &OpenSudoArgs { by: core_checkin::ProofKind::HolderKey, login: None }, vault_place()));
    assert_eq!(by_key.word, core_checkin::words::NOT_A_SUDO_PROOF, "{}", by_key.why);
    let by_hand = refused(vault.owner_answer(OPEN_SUDO, &OpenSudoArgs { by: core_checkin::ProofKind::ConfirmByHand, login: None }, vault_place()));
    assert_eq!(by_hand.word, core_checkin::words::NOT_A_SUDO_PROOF, "{}", by_hand.why);
    assert_eq!(refused(vault.set(None, RECOVERY_WAIT_MS, Value::Int(0))).word, core_checkin::words::SUDO_LAPSED);
}

/// Card T23-FIRST-KEY: a session's ordinary sign-in is no fresh login. An Owner's call proved by
/// the host's word for the session, naming a fresh login with no attestation of one, opens nothing, and the next
/// risky change still asks for a fresh login.
#[test]
fn an_ordinary_sign_in_does_not_open_a_sudo_mode() {
    let mut vault = Vault::open_hosted(Build::default());
    let claimed = refused(open_with(&mut vault, None));
    assert_eq!(claimed.word, core_checkin::words::NOT_A_SUDO_PROOF, "{}", claimed.why);
    assert_eq!(refused(vault.set(None, RECOVERY_WAIT_MS, Value::Int(0))).word, core_checkin::words::SUDO_LAPSED);
}

/// Card T23-FIRST-KEY through the door: the host's attestation of a fresh login opens the mode once and only within
/// five minutes of the login's moment; the same attestation again, a stale one, or another person's opens nothing.
#[test]
fn a_fresh_login_the_host_attests_opens_the_sudo_mode_once_and_only_while_it_is_new() {
    let mut vault = Vault::open_hosted(Build::default());
    let stale = attested_login(&mut vault);
    vault.tick_after(core_checkin::FRESH_LOGIN_WINDOW_MS + 1);
    assert_eq!(refused(open_with(&mut vault, Some(stale))).word, core_checkin::words::NOT_A_SUDO_PROOF, "an attestation older than five minutes");
    let mut forged = attested_login(&mut vault);
    forged.at = Moment(forged.at.0 + 1);
    assert_eq!(refused(open_with(&mut vault, Some(forged))).word, core_people::words::BAD_PROOF, "a moment the host did not sign");
    let login = attested_login(&mut vault);
    let opened = open_with(&mut vault, Some(login.clone()));
    vault.done_or_confirmed(opened, &OPEN_SUDO);
    done(vault.set(None, RECOVERY_WAIT_MS, Value::Int(0)), &setting_verbs::SET);
    vault.tick_after(2 * 3_600_000);
    assert_eq!(refused(open_with(&mut vault, Some(login))).word, core_checkin::words::NOT_A_SUDO_PROOF, "a used attestation opens nothing again");
    assert_eq!(refused(vault.set(None, RECOVERY_WAIT_MS, Value::Int(3_600_000))).word, core_checkin::words::SUDO_LAPSED);
}

/// MED 16 of the second reading of c-gate-12b: our host's attestation is bound to the PERSON it was made for. One
/// made for another person opens nothing: it is refused as a proof that does not verify, and no mode opens.
#[test]
fn an_attestation_made_for_another_person_opens_no_sudo_mode() {
    let mut vault = Vault::open_hosted(Build::default());
    let bea = vault.let_in("Bea", None);
    let at = Moment(vault.now());
    let for_bea = vault.host().gate().attest_fresh_login(bea.person, at).expect("our host's key is kept on the hosted machine");
    let refusal = refused(open_with(&mut vault, Some(for_bea)));
    assert_eq!(refusal.word, core_people::words::BAD_PROOF, "an attestation made for another person: {}", refusal.why);
    assert_eq!(refused(vault.set(None, RECOVERY_WAIT_MS, Value::Int(0))).word, core_checkin::words::SUDO_LAPSED, "and no mode opened");
}
