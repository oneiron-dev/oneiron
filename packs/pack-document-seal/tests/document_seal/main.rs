//! The pack `seal` in a real, rooted vault through the base host and the Gate: install, call and tick only. Each
//! sentence of the pack's gate (brief section 6) that the core as it is reaches is one test, named as the sentence;
//! the port `esign.seal` is called by a stand-in of its offerer (`esign_stand_in`) as `esign`'s NAMES say.

mod esign_stand_in;

use core_grant::words::MISSING_POWER;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use esign_stand_in::{CALL_SEAL, CALL_VERIFY, esign_stand_in};
use pack_document_seal::forms::{Identities, IdentityReadArgs, IdentityRow, IdentityWritten, PdfArgs};
use pack_document_seal::seal_port::{SealAnswer, SealProfile, SealRequest, Unable, VerifyAnswer, VerifyRequest};
use pack_document_seal::{PACK, body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, done, refused};

const TEST: Purpose = Purpose::new("seal.real_vault_test");
/// A PDF's bytes, distinctive: looked for in every stored row after it was handed in.
const PDF: &[u8] = b"%PDF-1.7 stand-in frozen lease of the orchard cottage, page one";
/// The identity's name, distinctive: the positive control of the scan of stored rows.
const IDENTITY: &str = "stand-in owner seal identity 0001";

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

/// A rooted vault with the pack and the stand-in of `esign`, each installed with the core's verb and one tick.
fn vault() -> Vault {
    let (esign, esign_body) = esign_stand_in();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(esign.clone(), esign_body));
    vault.install(&declaration());
    vault.install(&esign);
    vault
}

fn identity() -> IdentityRow {
    IdentityRow { name: IDENTITY.to_string(), chain: vec![b"stand-in signer certificate DER".to_vec()], anchors: vec![b"stand-in root certificate DER".to_vec()], key: Id::of(TEST, &[b"stand-in key handle"]) }
}

fn set_identity(vault: &mut Vault) {
    let written: IdentityWritten = vault.owner(verbs::IDENTITY_SET, &identity(), home());
    assert_eq!(written.name, IDENTITY);
}

fn seal_request() -> SealRequest {
    SealRequest { operation: Id::of(TEST, &[b"item 0 of request 1"]), profile: SealProfile::BaselineT, original: PDF.to_vec(), fields: Vec::new(), evidence_lines: vec!["viewed".to_string()], chain_head: [7; 32] }
}

fn retried_with(word: &Name) -> Unable {
    Unable::Retryable { stage: PACK.as_str().to_string(), code: word.as_str().to_string(), retry_after_ms: None }
}

/// Sentence 7 IN PART: the "no identity" half runs through a stand-in of `esign` calling the port (`esign` has not
/// landed). The "no organ" half is a constant today: every machine answers `seal.organ_not_here` (G72, G32), so it
/// is NOT PASSED until an organ can be there; the test keeps the answer as it stands.
#[test]
fn s7_part_through_a_stand_in_of_esign_no_identity_answers_no_identity_and_generates_none_no_organ_is_a_constant_today() {
    let mut vault = vault();
    let answer: SealAnswer = vault.owner(CALL_SEAL, &seal_request(), home());
    assert_eq!(answer, SealAnswer::Unable(retried_with(&words::NO_IDENTITY)));
    assert!(!vault.stored_rows().iter().any(|(key, _)| key.table == kinds::IDENTITY), "no identity is generated");
    vault.reopen();
    // An identity row alone is not one the Owner chose: the Setting names none yet.
    set_identity(&mut vault);
    let answer: SealAnswer = vault.owner(CALL_SEAL, &seal_request(), home());
    assert_eq!(answer, SealAnswer::Unable(retried_with(&words::NO_IDENTITY)));
    // Named by the risky Setting: the identity holds, and on a machine with no organ the answer is organ_not_here.
    done(vault.set(None, keys::IDENTITY_DEFAULT, Value::Text(IDENTITY.to_string())), &Name::new("setting.set"));
    let answer: SealAnswer = vault.owner(CALL_SEAL, &seal_request(), home());
    assert_eq!(answer, SealAnswer::Unable(retried_with(&words::ORGAN_NOT_HERE)));
    let answer: VerifyAnswer = vault.owner(CALL_VERIFY, &VerifyRequest { pdf: PDF.to_vec() }, home());
    assert_eq!(answer, VerifyAnswer::Unable(retried_with(&words::ORGAN_NOT_HERE)));
    assert_eq!(refused(vault.owner_answer(verbs::VERIFY, &PdfArgs { pdf: PDF.to_vec() }, home())).word, words::ORGAN_NOT_HERE);
}

#[test]
fn s5_installed_and_used_with_no_step_by_hand_after_a_close_a_reopen_and_a_tick_the_identity_row_is_there() {
    let mut vault = vault();
    set_identity(&mut vault);
    let before: Identities = vault.owner(verbs::IDENTITY_READ, &IdentityReadArgs {}, home());
    assert_eq!(before.identities, vec![identity()]);
    vault.close();
    vault.reopen();
    vault.ticks(1);
    let after: Identities = vault.owner(verbs::IDENTITY_READ, &IdentityReadArgs {}, home());
    assert_eq!(after, before, "the same row, once");
}

#[test]
fn an_identity_set_under_a_name_that_stands_is_refused_and_replaces_nothing_a_new_name_is_a_new_row() {
    let mut vault = vault();
    set_identity(&mut vault);
    // Another key and chain under the same name: refused with the pack's own word, the old identity kept whole.
    let other = IdentityRow { chain: vec![b"stand-in second signer certificate DER".to_vec()], key: Id::of(TEST, &[b"stand-in second key handle"]), ..identity() };
    assert_eq!(refused(vault.owner_answer(verbs::IDENTITY_SET, &other, home())).word, words::IDENTITY_EXISTS);
    assert_eq!(refused(vault.owner_answer(verbs::IDENTITY_SET, &identity(), home())).word, words::IDENTITY_EXISTS, "the same content again is refused too");
    let kept: Identities = vault.owner(verbs::IDENTITY_READ, &IdentityReadArgs {}, home());
    assert_eq!(kept.identities, vec![identity()], "the old identity stays, so that its seals verify");
    // A new key or algorithm is an identity of a new name: a row of its own beside the old one.
    let second = IdentityRow { name: "stand-in owner seal identity 0002".to_string(), ..other };
    let written: IdentityWritten = vault.owner(verbs::IDENTITY_SET, &second, home());
    assert_eq!(written.name, second.name);
    let both: Identities = vault.owner(verbs::IDENTITY_READ, &IdentityReadArgs {}, home());
    assert_eq!(both.identities.len(), 2);
    assert!(both.identities.contains(&identity()) && both.identities.contains(&second));
}

#[test]
fn with_no_anchor_handed_in_the_anchor_is_the_chains_last_certificate() {
    let mut vault = vault();
    let chain = vec![b"stand-in signer certificate DER".to_vec(), b"stand-in issuing certificate DER".to_vec()];
    let written: IdentityWritten = vault.owner(verbs::IDENTITY_SET, &IdentityRow { chain: chain.clone(), anchors: Vec::new(), ..identity() }, home());
    assert_eq!(written.name, IDENTITY);
    let read: Identities = vault.owner(verbs::IDENTITY_READ, &IdentityReadArgs {}, home());
    assert_eq!(read.identities[0].anchors, vec![chain[1].clone()], "old seal_worker.rs: the chain's last, or the signer's own");
    let mut alone = crate::vault();
    let signer_only = IdentityRow { anchors: Vec::new(), ..identity() };
    let _: IdentityWritten = alone.owner(verbs::IDENTITY_SET, &signer_only, home());
    let read: Identities = alone.owner(verbs::IDENTITY_READ, &IdentityReadArgs {}, home());
    assert_eq!(read.identities[0].anchors, signer_only.chain, "a chain of the signer alone: the signer's own");
}

#[test]
fn s6_a_reader_with_no_power_gets_nothing_from_identity_read_inspect_and_verify() {
    let mut vault = vault();
    set_identity(&mut vault);
    // No Grant at all: each read is refused by the Gate's own word for a missing power, before the body.
    let stranger = vault.let_in("stranger", None);
    for (verb, refusal) in [
        (verbs::IDENTITY_READ, refused(vault.call_as(&stranger.key, verbs::IDENTITY_READ, &IdentityReadArgs {}, home()))),
        (verbs::INSPECT, refused(vault.call_as(&stranger.key, verbs::INSPECT, &PdfArgs { pdf: PDF.to_vec() }, home()))),
        (verbs::VERIFY, refused(vault.call_as(&stranger.key, verbs::VERIFY, &PdfArgs { pdf: PDF.to_vec() }, home()))),
    ] {
        assert_eq!(refusal.word, MISSING_POWER, "{verb} is refused by the Gate, not by the body: {refusal:?}");
    }
    // A member, by the pack's preset, at another place: the identity of home is not there for him.
    let member = vault.let_in("member", Some(elsewhere()));
    let (output, _) = done(vault.call_as(&member.key, verbs::IDENTITY_READ, &IdentityReadArgs {}, elsewhere()), &verbs::IDENTITY_READ);
    let shown: Identities = postcard::from_bytes(&output).expect("the form");
    assert!(shown.identities.is_empty());
    // At home, where he is no member: refused.
    assert_eq!(refused(vault.call_as(&member.key, verbs::IDENTITY_READ, &IdentityReadArgs {}, home())).word, MISSING_POWER);
    // A member may not set the identity: it is an Owner's.
    let at_home = vault.let_in("member at home", Some(home()));
    assert_eq!(refused(vault.call_as(&at_home.key, verbs::IDENTITY_SET, &identity(), home())).word, MISSING_POWER);
}

#[test]
fn s8_part_a_pdf_handed_to_the_port_or_to_verify_stays_in_no_stored_row() {
    let mut vault = vault();
    set_identity(&mut vault);
    done(vault.set(None, keys::IDENTITY_DEFAULT, Value::Text(IDENTITY.to_string())), &Name::new("setting.set"));
    // The scan sees this pack's rows: the identity's name is there.
    vault.close();
    assert!(vault.machine.a_stored_row_holds(IDENTITY.as_bytes()), "the positive control: the scan sees the identity row");
    vault.reopen();
    let _: SealAnswer = vault.owner(CALL_SEAL, &seal_request(), home());
    let _: VerifyAnswer = vault.owner(CALL_VERIFY, &VerifyRequest { pdf: PDF.to_vec() }, home());
    let _ = vault.owner_answer(verbs::VERIFY, &PdfArgs { pdf: PDF.to_vec() }, home());
    vault.close();
    assert!(!vault.machine.a_stored_row_holds(PDF), "no row, receipt or kept answer holds the PDF");
    assert!(!vault.machine.a_stored_body_holds(PDF), "no large bytes hold the PDF");
}
