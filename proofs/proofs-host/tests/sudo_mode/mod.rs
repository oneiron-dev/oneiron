//! The owner's ruling T23-FIRST-KEY through the Gate's door, on a vault our host roots: an Owner who holds no key
//! proves a risky change by a FRESH LOGIN, which opens a sudo mode ("Fresh login enters Sudo mode you don't relogin
//! per setting"); while it lasts every risky change goes through with no other login, and the fold of each signed
//! change takes the mode's mark in place of a key; it lapses after its length without use.

use crate::vault_place;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_gate::core_body::part_b::checkin::{OPEN_SUDO, OpenSudoArgs};
use core_gate::tables::keys::RECOVERY_WAIT_MS;
use core_pack_api::decls::setting::Value;
use proofs_host::{Build, Vault, done, refused};

fn recovery_wait(vault: &mut Vault) -> Value {
    let read: setting_verbs::ValueInForce = vault.owner(setting_verbs::READ, &RECOVERY_WAIT_MS, vault_place());
    read.value
}

/// The fresh login, as the host's sign-in code hands it on after it judged the password (or the outside provider's
/// login) again: the Owner's own call, proved by the host's word.
fn fresh_login(vault: &mut Vault) {
    let opened = vault.owner_answer(OPEN_SUDO, &OpenSudoArgs { by: core_checkin::ProofKind::FreshLogin }, vault_place());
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
    let by_key = refused(vault.owner_answer(OPEN_SUDO, &OpenSudoArgs { by: core_checkin::ProofKind::HolderKey }, vault_place()));
    assert_eq!(by_key.word, core_checkin::words::NOT_A_SUDO_PROOF, "{}", by_key.why);
    let by_hand = refused(vault.owner_answer(OPEN_SUDO, &OpenSudoArgs { by: core_checkin::ProofKind::ConfirmByHand }, vault_place()));
    assert_eq!(by_hand.word, core_checkin::words::NOT_A_SUDO_PROOF, "{}", by_hand.why);
    assert_eq!(refused(vault.set(None, RECOVERY_WAIT_MS, Value::Int(0))).word, core_checkin::words::SUDO_LAPSED);
}
