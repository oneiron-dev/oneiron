use crate::vault_place;
use core_gate::core_body::part_b::checkin::{OPEN_SUDO, OpenSudoArgs};
use core_gate::tables::keys::RECOVERY_WAIT_MS;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use proofs_host::{Build, Vault, refused};

#[test]
fn an_attestation_made_for_another_person_opens_no_sudo_mode() {
    let mut vault = Vault::open_hosted(Build::default());
    let bea = vault.let_in("Bea", None);
    let at = Moment(vault.now());
    let login = vault
        .host()
        .gate()
        .attest_fresh_login(bea.person, at)
        .expect("hosted machine key");
    let request = OpenSudoArgs {
        by: core_checkin::ProofKind::FreshLogin,
        login: Some(login),
    };
    let refusal = refused(vault.owner_answer(OPEN_SUDO, &request, vault_place()));
    assert_eq!(
        refusal.word,
        core_people::words::BAD_PROOF,
        "{}",
        refusal.why
    );
    let change = vault.set(None, RECOVERY_WAIT_MS, Value::Int(0));
    assert_eq!(refused(change).word, core_checkin::words::SUDO_LAPSED);
}
