//! Receipts through the switch (the owner's ruling ENC-SWITCH-SIGNATURES): a new receipt is signed Ed25519 +
//! ML-DSA-87 and names the parts that signed it; an Ed25519-only one still verifies, marked legacy; the signature is
//! over the head's stored bytes, so no byte of a receipt changes.

use super::*;
use core_rows::scope::Moment;
use core_secret::{DualSuite, SignaturePart};

/// A receipt of the machine whose key is `machine`.
fn receipt(at: u64, machine: &PublicKey) -> Receipt {
    let id = Id::of(Purpose::new("test.gate.receipt_signature"), &[b"x"]);
    let holder = core_decls::grant::Holder::person(core_people::PersonId(id));
    Receipt {
        id: ReceiptId(Id::of(Purpose::new("test.gate.receipt_signature"), &[&at.to_le_bytes()])),
        call: CallId::of(&[b"a call"]),
        verb: Name::new("gate.receive"),
        actor: holder,
        for_whom: holder,
        place: Place::whole_world(id),
        at: Moment(at),
        machine: core_machine::MachineId::of_key(machine).0,
        under: Vec::new(),
        end: ReceiptEnd::Applied,
        word: None,
        changed: Vec::new(),
        acts: Vec::new(),
        outer: None,
        proved: None,
        made_with: None,
    }
}

/// The promise: a new receipt is signed Ed25519 + ML-DSA-87 by default, its signature names those two parts, and
/// the verdict against the machine's pins says the same. The door: another receipt, a changed head, another
/// machine's pins, a head that names another machine and a dual record that is not the receipts' (Ed25519 + SLH-DSA)
/// are refused, and no key signs a receipt of another machine. The head's row is written byte for byte as signed.
#[test]
fn a_new_receipt_is_signed_ed25519_and_ml_dsa_87_and_names_its_parts() {
    let mut ks = Keystore::in_memory();
    let (key, other) = (ks.generate(), ks.generate());
    let pinned = ks.signer_keys(&key).expect("kept here");
    let first = receipt(1, &pinned.classical);
    let signed = sign_receipt(&first, &[], &ks, &key).expect("kept here");
    assert_eq!(signed.parts_named(), &[SignaturePart::Classical, SignaturePart::Lattice]);
    assert_eq!(verify_receipt(&first, &signed, &pinned), SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87));
    assert_eq!(verify_receipt(&receipt(2, &pinned.classical), &signed, &pinned), SignatureVerdict::Refused, "another receipt");
    let changed = Receipt { end: ReceiptEnd::Refused, ..first.clone() };
    assert_eq!(verify_receipt(&changed, &signed, &pinned), SignatureVerdict::Refused, "a changed head");
    let others = ks.signer_keys(&other).expect("kept here");
    assert_eq!(verify_receipt(&first, &signed, &others), SignatureVerdict::Refused, "another machine's pins");
    assert!(sign_receipt(&first, &[], &ks, &other).is_none(), "no key signs another machine's receipt");
    let of_other = receipt(1, &others.classical);
    let hash_dual = ks.sign_for_use(&other, SignatureUse::Root, PURPOSE_RECEIPT_SIGNATURE, &head_bytes(&of_other)).expect("kept here");
    let not_a_receipts = ReceiptSignature { receipt: of_other.id, signer: others.classical, signature: hash_dual, lines: None, places: Vec::new() };
    assert_eq!(verify_receipt(&of_other, &not_a_receipts, &others), SignatureVerdict::Refused, "Ed25519 + SLH-DSA is no dual receipt");
    let stamp = Stamp { who: first.machine, when: Moment(1), basis: first.machine, machine: first.machine };
    let (_, head) = rows(&first, &[], &stamp, &Register::<KindDecl>::empty("kinds")).remove(0);
    assert_eq!(head.body, head_bytes(&first), "the head's row holds the bytes the signature is over");
}

/// The promise for an old receipt: an Ed25519-only signature over the same head still verifies, and its verdict is
/// the legacy, classical-only mark, which never meets the rule of receipts and is never reported as a new one.
#[test]
fn an_old_ed25519_only_receipt_still_verifies_marked_legacy() {
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let pinned = ks.signer_keys(&key).expect("kept here");
    let old = receipt(3, &pinned.classical);
    let signature = ks.sign(&key, PURPOSE_RECEIPT_SIGNATURE, &head_bytes(&old)).expect("kept here");
    let signed = ReceiptSignature { receipt: old.id, signer: pinned.classical, signature, lines: None, places: Vec::new() };
    let verdict = verify_receipt(&old, &signed, &pinned);
    assert_eq!((verdict, signed.parts_named()), (SignatureVerdict::LegacyClassicalOnly, &[SignaturePart::Classical][..]));
    assert!(verdict.is_legacy() && !verdict.meets(core_secret::rule_of(SignatureUse::Receipt)));
    assert_ne!(verdict, verify_receipt(&old, &sign_receipt(&old, &[], &ks, &key).expect("kept here"), &pinned));
}
