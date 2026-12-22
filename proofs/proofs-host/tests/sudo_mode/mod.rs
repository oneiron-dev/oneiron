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
