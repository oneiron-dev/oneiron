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
        id: ReceiptId(Id::of(
            Purpose::new("test.gate.receipt_signature"),
            &[&at.to_le_bytes()],
        )),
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
        carried: None,
        cost: None,
        partial: false,
        versions_beside: Vec::new(),
    }
}

/// A view that holds one row and nothing else.
struct HoldingRow(RowKey, Row);

impl View for HoldingRow {
    fn get(&self, key: &RowKey) -> Option<Row> {
        (key == &self.0).then(|| self.1.clone())
    }
    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        1
    }
}

/// An access record of the Owner's that a commit puts and then deletes names nothing: it leaves together with every
/// line that names one, so no receipt line is written about one that leaves (`changed`).
#[test]
fn an_owner_access_row_put_then_deleted_in_one_commit_is_not_named() {
    let (store, _) = core_store::Store::open_in_memory();
    let id = Id::of(Purpose::new("test.gate.receipt_signature"), &[b"x"]);
    let stamp = Stamp { who: id, when: Moment(1), basis: id, machine: id };
    let key = RowKey::new(core_rows::memory::TABLE_OWNER_ACCESS, b"one".to_vec());
    let row = Row::new(Name::new("test.row"), Place::whole_world(id), stamp, vec![42]);
    let ops = [Op::Put { key: key.clone(), row }, Op::Delete { key }];
    assert!(changed(&store.snapshot(), &ops).is_empty());
}

/// An access record deleted from where it stood and put again in one commit is named once, by the put: the line
/// sits at the put row's place, not at the deleted row's.
#[test]
fn an_owner_access_row_deleted_then_put_again_is_named_by_the_put() {
    let id = Id::of(Purpose::new("test.gate.receipt_signature"), &[b"x"]);
    let stamp = Stamp { who: id, when: Moment(1), basis: id, machine: id };
    let key = RowKey::new(core_rows::memory::TABLE_OWNER_ACCESS, b"one".to_vec());
    let before = HoldingRow(key.clone(), Row::new(Name::new("test.row"), Place::whole_world(id), stamp, vec![1]));
    let put_place = Place::whole_world(Id::of(Purpose::new("test.gate.receipt_signature"), &[b"another"]));
    let row = Row::new(Name::new("test.row"), put_place, stamp, vec![2]);
    let ops = [Op::Delete { key: key.clone() }, Op::Put { key: key.clone(), row }];
    let lines = changed(&before, &ops);
    assert_eq!(lines.len(), 1);
    assert_eq!((&lines[0].key, lines[0].place), (&key, put_place));
}

#[test]
fn repeated_keys_keep_the_last_place_and_receipt_bytes() {
    let (store, _) = core_store::Store::open_in_memory();
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let mut r = receipt(10, &ks.public(&key).unwrap());
    let stamp = Stamp { who: r.machine, when: r.at, basis: r.id.0, machine: r.machine };
    let table = Name::new("notes.note");
    let key = RowKey::new(table.clone(), b"one".to_vec());
    let other = Place::whole_world(r.id.0);
    let put = |place| Op::Put {
        key: key.clone(),
        row: Row::new(table.clone(), place, stamp, vec![42; 1024]),
    };
    let drop = || Op::Delete { key: key.clone() };
    let ops = [put(r.place), put(other), drop(), drop()];
    let lines = changed(&store.snapshot(), &ops);
    assert_eq!(lines.len(), 1);
    assert_eq!((&lines[0].key, lines[0].place), (&key, other));
    let head = core_rows::form::encode(&r).unwrap();
    r.changed.push(key.clone());
    r.versions_beside.push(key);
    let (stored, _) = rows(&r, &lines, &stamp, &Register::<KindDecl>::empty("kinds"));
    assert_eq!(stored[0].1.body, head);
    assert_eq!(stored[1].1.body, postcard::to_allocvec(&line_of(&r, &lines[0])).unwrap());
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
    let (signed, _) = sign_receipt(&first, &[], &ks, &key).expect("kept here");
    assert_eq!(
        signed.parts_named(),
        &[SignaturePart::Classical, SignaturePart::Lattice]
    );
    assert_eq!(
        verify_receipt(&first, &signed, &pinned),
        SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87)
    );
    assert_eq!(
        verify_receipt(&receipt(2, &pinned.classical), &signed, &pinned),
        SignatureVerdict::Refused,
        "another receipt"
    );
    let changed = Receipt {
        end: ReceiptEnd::Refused,
        ..first.clone()
    };
    assert_eq!(
        verify_receipt(&changed, &signed, &pinned),
        SignatureVerdict::Refused,
        "a changed head"
    );
    let others = ks.signer_keys(&other).expect("kept here");
    assert_eq!(
        verify_receipt(&first, &signed, &others),
        SignatureVerdict::Refused,
        "another machine's pins"
    );
    assert!(
        sign_receipt(&first, &[], &ks, &other).is_none(),
        "no key signs another machine's receipt"
    );
    let of_other = receipt(1, &others.classical);
    let hash_dual = ks
        .sign_for_use(
            &other,
            SignatureUse::Root,
            PURPOSE_RECEIPT_SIGNATURE,
            &head_bytes(&of_other),
        )
        .expect("kept here");
    let not_a_receipts = ReceiptSignature {
        receipt: of_other.id,
        signer: others.classical,
        signature: hash_dual,
        lines: None,
        place_commitments: Vec::new(),
    };
    assert_eq!(
        verify_receipt(&of_other, &not_a_receipts, &others),
        SignatureVerdict::Refused,
        "Ed25519 + SLH-DSA is no dual receipt"
    );
    let stamp = Stamp {
        who: first.machine,
        when: Moment(1),
        basis: first.machine,
        machine: first.machine,
    };
    let (_, head) = rows(&first, &[], &stamp, &Register::<KindDecl>::empty("kinds")).0.remove(0);
    assert_eq!(
        head.body,
        head_bytes(&first),
        "the head's row holds the bytes the signature is over"
    );
}

/// The promise for an old receipt: an Ed25519-only signature over the same head still verifies, and its verdict is
/// the legacy, classical-only mark, which never meets the rule of receipts and is never reported as a new one.
#[test]
fn an_old_ed25519_only_receipt_still_verifies_marked_legacy() {
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let pinned = ks.signer_keys(&key).expect("kept here");
    let old = receipt(3, &pinned.classical);
    let signature = ks
        .sign(&key, PURPOSE_RECEIPT_SIGNATURE, &head_bytes(&old))
        .expect("kept here");
    let signed = ReceiptSignature {
        receipt: old.id,
        signer: pinned.classical,
        signature,
        lines: None,
        place_commitments: Vec::new(),
    };
    let verdict = verify_receipt(&old, &signed, &pinned);
    assert_eq!(
        (verdict, signed.parts_named()),
        (
            SignatureVerdict::LegacyClassicalOnly,
            &[SignaturePart::Classical][..]
        )
    );
    assert!(verdict.is_legacy() && !verdict.meets(core_secret::rule_of(SignatureUse::Receipt)));
    assert_ne!(
        verdict,
        verify_receipt(
            &old,
            &sign_receipt(&old, &[], &ks, &key).expect("kept here").0,
            &pinned
        )
    );
}

/// The promise of the second readings of the switch's join 4 (MED receipt.rs:53,144): what the head's place holds of a
/// receipt's lines names no other place and confirms no guessed key there. The signature row holds no id of a place
/// where a line travels and no unsalted digest of that place's lines; a place's commitment opens only with the opening
/// stored at that place, and only over that place and its own lines.
#[test]
fn the_heads_place_learns_no_other_place_of_a_receipts_lines_and_each_place_opens_its_own() {
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let pinned = ks.signer_keys(&key).expect("kept here");
    let first = receipt(5, &pinned.classical);
    let facet = Id::of(
        Purpose::new("test.gate.receipt_signature"),
        &[b"a facet the head's place does not hold"],
    );
    let elsewhere = Place {
        facet: core_rows::scope::Axis::One(facet),
        ..first.place
    };
    let line = |place: Place, key: &[u8]| {
        (
            place,
            ReceiptLine {
                receipt: first.id,
                key: RowKey::new(Name::new("test.rows"), key.to_vec()),
                kind: Name::new("test.row"),
                read_class: None,
            },
        )
    };
    let travelling = [
        line(first.place, b"here"),
        line(elsewhere, b"a guessed key"),
        line(elsewhere, b"another"),
    ];
    let stamp = Stamp {
        who: first.machine,
        when: Moment(1),
        basis: first.machine,
        machine: first.machine,
    };
    let rows = signature_rows(&first, &travelling, &ks, &key, &stamp, &head_bytes(&first));
    let [(_, signature), at_head, at_elsewhere] = rows.as_slice() else {
        panic!("a signature and one opening for each of two places: {rows:?}")
    };
    assert_eq!(signature.place, first.place);
    let holds = |bytes: &[u8]| {
        signature
            .body
            .windows(bytes.len())
            .any(|window| window == bytes)
    };
    assert!(
        !holds(&facet.to_stored()),
        "the head's place names the other place"
    );
    let others: Vec<&ReceiptLine> = travelling[1..].iter().map(|(_, line)| line).collect();
    assert!(
        !holds(&lines_digest(others.clone()).to_stored()),
        "an unsalted digest of the other place's lines"
    );
    let signed: ReceiptSignature = core_rows::form::decode(&signature.body).expect("a signature");
    assert_eq!(
        signed.place_commitments.len(),
        2,
        "the number of places, and nothing else of them"
    );
    let (place, opening) = [at_head, at_elsewhere]
        .into_iter()
        .map(|(_, row)| {
            (
                row.place,
                core_rows::form::decode::<PlaceOpening>(&row.body).expect("an opening"),
            )
        })
        .find(|(place, _)| *place == elsewhere)
        .expect("an opening at the other place");
    assert!(
        signed.place_commitments.contains(&place_commitment(
            &opening.salt,
            &first.id,
            &place,
            others.clone()
        )),
        "the place's copy opens its commitment"
    );
    assert!(
        !signed.place_commitments.contains(&place_commitment(
            &[0; 32],
            &first.id,
            &place,
            others.clone()
        )),
        "a guess without the opening confirms nothing"
    );
    assert!(
        !signed.place_commitments.contains(&place_commitment(
            &opening.salt,
            &first.id,
            &first.place,
            others
        )),
        "an opening counts at its own place only"
    );
}

fn test_vault(tag: &[u8]) -> core_vault::VaultId {
    core_vault::VaultId(Id::of(
        Purpose::new("test.gate.receipt_batch"),
        &[b"vault", tag],
    ))
}

fn test_line(receipt_id: ReceiptId, place: Place, key: &[u8]) -> (Place, ReceiptLine) {
    (
        place,
        ReceiptLine {
            receipt: receipt_id,
            key: RowKey::new(Name::new("test.batch.rows"), key.to_vec()),
            kind: Name::new("test.batch.row"),
            read_class: None,
        },
    )
}

fn flip_classical_part(sig: &Signature) -> Signature {
    let mut stored = sig.to_stored();
    assert_eq!(stored[0], core_secret::SIGNATURE_FORMAT_DUAL);
    // Record layout after format byte: magic(4) + ver(2) + suite(2) + purpose(2) + epoch(8) = 18.
    let signer_len = usize::from(stored[1 + 18]);
    let entry0 = 1 + 18 + 1 + signer_len + 2; // + body_tag(1) + count(1)
    let key_id_len = usize::from(stored[entry0 + 2]);
    let sig_len_off = entry0 + 3 + key_id_len;
    let sig_len = u32::from_be_bytes(
        stored[sig_len_off..sig_len_off + 4]
            .try_into()
            .expect("4-byte len"),
    ) as usize;
    assert_eq!(sig_len, 64, "entry 0 must be the 64-byte Ed25519 signature");
    let ed_sig_start = sig_len_off + 4;
    stored[ed_sig_start] ^= 0x01;
    Signature::from_stored(&stored).expect("valid stored envelope")
}

fn flip_pq_part(sig: &Signature) -> Signature {
    let mut stored = sig.to_stored();
    assert_eq!(stored[0], core_secret::SIGNATURE_FORMAT_DUAL);
    *stored.last_mut().expect("non-empty signature") ^= 0x80;
    Signature::from_stored(&stored).expect("valid stored envelope")
}

/// Acceptance proof: 1, 2, 3, 17, and duplicate-content leaf fixtures across BOTH suites
/// (`Ed25519 + SLH-DSA-SHA2-256s` and `Ed25519 + ML-DSA-87`), verifying canonical wire round-trips,
/// deterministic odd-node Merkle shapes, and exact cached batch signing counts (1 signature per
/// batch, 1 PQ key derivation per suite across all batches).
#[test]
fn batch_fixtures_1_2_3_17_and_duplicate_content_verify_across_both_suites_and_count_cached_calls()
{
    use core_secret::signing::{CachedSigningStats, MlDsa87ProviderId};

    let mut ks = Keystore::in_memory();
    ks.set_mldsa87_provider(MlDsa87ProviderId::FastPq);
    let key = ks.generate();
    let pinned = ks.signer_keys(&key).expect("kept here");
    let machine = core_machine::MachineId::of_key(&pinned.classical).0;
    let vault = test_vault(b"sizes");

    // Pre-pinning derived both PQ keys once; zero dual signatures signed so far.
    assert_eq!(
        ks.cached_signing_stats(&key),
        Some(CachedSigningStats {
            pq_derivations: 2,
            slhdsa_signs: 0,
            mldsa87_signs: 0,
        })
    );

    let history = BatchPolicyHistory::seed_only(1).with_epoch(BatchPolicyEpoch::with_suites(
        2,
        vec![DualSuite::Ed25519MlDsa87],
    ));

    let mut expected_slh_signs = 0usize;
    let mut expected_ml_signs = 0usize;

    for (suite, policy_revision) in [
        (DualSuite::Ed25519SlhDsa, 1u64),
        (DualSuite::Ed25519MlDsa87, 2u64),
    ] {
        // Sizes 1, 2, 3, 17.
        for (seq, size) in [1usize, 2, 3, 17].into_iter().enumerate() {
            let receipts: Vec<Receipt> = (0..size)
                .map(|i| receipt((seq as u64 + 1) * 100 + i as u64, &pinned.classical))
                .collect();
            let payloads: Vec<Id> = (0..size)
                .map(|i| payload_commitment(&format!("payload-{size}-{i}").into_bytes()))
                .collect();
            let lines_per_leaf: Vec<Vec<(Place, ReceiptLine)>> = receipts
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    vec![test_line(
                        r.id,
                        r.place,
                        format!("row-{size}-{i}").as_bytes(),
                    )]
                })
                .collect();
            let inputs: Vec<BatchLeafInput<'_>> = (0..size)
                .map(|i| BatchLeafInput {
                    logical_write_id: receipts[i].id.0,
                    receipt: &receipts[i],
                    payload_commitment: payloads[i],
                    travelling_lines: &lines_per_leaf[i],
                })
                .collect();
            let meta = BatchMetadata {
                vault,
                machine,
                term_or_cut: 1,
                batch_seq: seq as u64 + 1,
                suite,
                policy_revision,
            };
            let bundle = build_and_sign_receipt_batch(meta, &inputs, &ks, &key, Some(&pinned))
                .expect("build and sign batch");
            match suite {
                DualSuite::Ed25519SlhDsa => expected_slh_signs += 1,
                DualSuite::Ed25519MlDsa87 => expected_ml_signs += 1,
            }
            // Confirm exactly ONE dual signature call per batch (even for 17 leaves) and ZERO extra derivations.
            assert_eq!(
                ks.cached_signing_stats(&key),
                Some(CachedSigningStats {
                    pq_derivations: 2,
                    slhdsa_signs: expected_slh_signs,
                    mldsa87_signs: expected_ml_signs,
                }),
                "size={size} suite={suite:?}"
            );

            // Canonical round-trip of batch head and signed batch.
            let head_wire = encode_batch_head(&bundle.signed_batch.head).expect("encode head");
            assert_eq!(head_wire[0], RECEIPT_BATCH_FORMAT_V2);
            assert_eq!(
                decode_batch_head(&head_wire).expect("decode head"),
                bundle.signed_batch.head
            );

            let batch_wire =
                encode_signed_batch(&bundle.signed_batch).expect("encode signed batch");
            assert_eq!(batch_wire[0], RECEIPT_BATCH_FORMAT_V2);
            let decoded_batch = decode_signed_batch(&batch_wire).expect("decode signed batch");
            assert_eq!(decoded_batch, bundle.signed_batch);

            // Verify EVERY leaf 0..size with exact sibling-path length & cross-provider ML-DSA-87 parity.
            for idx in 0..size {
                let leaf_idx = idx as u32;
                let proof = bundle.full_inclusion_proof(leaf_idx).expect("proof");
                assert_eq!(
                    Some(proof.sibling_path.len()),
                    expected_sibling_count(leaf_idx, size as u32)
                );
                let leaf_wire = encode_batch_leaf(&proof.leaf).expect("encode leaf");
                assert_eq!(
                    decode_batch_leaf(&leaf_wire).expect("decode leaf"),
                    proof.leaf
                );
                let proof_wire = encode_inclusion_proof(&proof).expect("encode proof");
                assert_eq!(
                    decode_inclusion_proof(&proof_wire).expect("decode proof"),
                    proof
                );

                let ctx = BatchVerifyContext {
                    expected_vault: Some(vault),
                    expected_payload_commitment: Some(payloads[idx]),
                    expected_term_or_cut: Some(1),
                    ..BatchVerifyContext::full_sight(&history, &lines_per_leaf[idx])
                };
                let attr = verify_batch_inclusion_with_provider(
                    MlDsa87ProviderId::RustCrypto,
                    &receipts[idx],
                    &decoded_batch,
                    &proof,
                    Some(&pinned),
                    &ctx,
                )
                .expect("valid inclusion proof");
                assert_eq!(attr.suite, suite);
                assert_eq!(attr.policy_revision, policy_revision);
                assert_eq!(attr.leaf_index, leaf_idx);
                assert_eq!(attr.tree_size, size as u32);
                assert_eq!(attr.logical_write_id, receipts[idx].id.0);
                assert!(attr.all_places_here);
            }
        }

        // Duplicate-content leaf fixture: 3 leaves with identical receipt head, identical payload,
        // identical travelling lines, identical logical_write_id, and even identical place salt.
        // Leaf indices MUST still produce distinct digests and non-interchangeable proofs!
        let dup_receipt = receipt(999, &pinned.classical);
        let dup_payload = payload_commitment(b"duplicate content");
        let dup_lines = vec![test_line(dup_receipt.id, dup_receipt.place, b"same-row")];
        let dup_inputs = vec![
            BatchLeafInput {
                logical_write_id: dup_receipt.id.0,
                receipt: &dup_receipt,
                payload_commitment: dup_payload,
                travelling_lines: &dup_lines,
            },
            BatchLeafInput {
                logical_write_id: dup_receipt.id.0,
                receipt: &dup_receipt,
                payload_commitment: dup_payload,
                travelling_lines: &dup_lines,
            },
            BatchLeafInput {
                logical_write_id: dup_receipt.id.0,
                receipt: &dup_receipt,
                payload_commitment: dup_payload,
                travelling_lines: &dup_lines,
            },
        ];
        let mut det_draw = |out: &mut [u8]| {
            out.fill(0x5a);
            Ok(())
        };
        let dup_meta = BatchMetadata {
            vault,
            machine,
            term_or_cut: 1,
            batch_seq: 99,
            suite,
            policy_revision,
        };
        let dup_bundle = build_and_sign_receipt_batch_from(
            dup_meta,
            &dup_inputs,
            &ks,
            &key,
            Some(&pinned),
            |_, _| [0x33u8; 32],
            &mut det_draw,
        )
        .expect("duplicate-content batch");
        match suite {
            DualSuite::Ed25519SlhDsa => expected_slh_signs += 1,
            DualSuite::Ed25519MlDsa87 => expected_ml_signs += 1,
        }
        assert_eq!(
            dup_bundle.leaf_count(),
            3,
            "duplicate leaves must never be deduplicated"
        );
        let d0 = merkle_leaf_digest(&dup_bundle.leaves[0]);
        let d1 = merkle_leaf_digest(&dup_bundle.leaves[1]);
        let d2 = merkle_leaf_digest(&dup_bundle.leaves[2]);
        assert_ne!(
            d0, d1,
            "identical content at index 0 vs 1 must hash distinctly"
        );
        assert_ne!(
            d1, d2,
            "identical content at index 1 vs 2 must hash distinctly"
        );
        assert_ne!(
            d0, d2,
            "identical content at index 0 vs 2 must hash distinctly"
        );

        let ctx = BatchVerifyContext::full_sight(&history, &dup_lines);
        for idx in 0..3u32 {
            let p = dup_bundle.full_inclusion_proof(idx).expect("proof");
            assert!(
                verify_batch_inclusion(
                    &dup_receipt,
                    &dup_bundle.signed_batch,
                    &p,
                    Some(&pinned),
                    &ctx
                )
                .is_ok()
            );
        }
        // Re-labeling index 0's proof as index 1 (with either leaf_index or both mutated) MUST fail.
        let mut relabeled = dup_bundle.full_inclusion_proof(0).expect("proof 0");
        relabeled.leaf_index = 1;
        assert_eq!(
            verify_batch_inclusion(
                &dup_receipt,
                &dup_bundle.signed_batch,
                &relabeled,
                Some(&pinned),
                &ctx
            ),
            Err(BatchVerifyError::LeafIndexMismatch)
        );
        relabeled.leaf.leaf_index = 1;
        assert_eq!(
            verify_batch_inclusion(
                &dup_receipt,
                &dup_bundle.signed_batch,
                &relabeled,
                Some(&pinned),
                &ctx
            ),
            Err(BatchVerifyError::MerkleRootMismatch)
        );
    }
}

/// Acceptance proof: modifying sibling path, tree size, order, term, purpose, signer, or EITHER
/// signature part (classical Ed25519 OR post-quantum SLH-DSA / ML-DSA-87) MUST fail verification
/// across both suites, and unknown wire versions are refused.
#[test]
fn batch_tampering_sibling_size_order_term_purpose_signer_and_either_sig_part_fails() {
    let mut ks = Keystore::in_memory();
    let (key, other) = (ks.generate(), ks.generate());
    let pinned = ks.signer_keys(&key).expect("kept here");
    let other_pinned = ks.signer_keys(&other).expect("kept here");
    let machine = core_machine::MachineId::of_key(&pinned.classical).0;
    let vault = test_vault(b"tamper");
    let history = BatchPolicyHistory::seed_only(1).with_epoch(BatchPolicyEpoch::with_suites(
        2,
        vec![DualSuite::Ed25519MlDsa87],
    ));

    let receipts = [
        receipt(10, &pinned.classical),
        receipt(11, &pinned.classical),
        receipt(12, &pinned.classical),
    ];
    let payloads = [
        payload_commitment(b"p0"),
        payload_commitment(b"p1"),
        payload_commitment(b"p2"),
    ];
    let lines = [
        vec![test_line(receipts[0].id, receipts[0].place, b"k0")],
        vec![test_line(receipts[1].id, receipts[1].place, b"k1")],
        vec![test_line(receipts[2].id, receipts[2].place, b"k2")],
    ];
    let inputs: Vec<BatchLeafInput<'_>> = (0..3)
        .map(|i| BatchLeafInput {
            logical_write_id: receipts[i].id.0,
            receipt: &receipts[i],
            payload_commitment: payloads[i],
            travelling_lines: &lines[i],
        })
        .collect();

    // Non-matching key cannot sign another machine's batch.
    let bad_meta = BatchMetadata {
        vault,
        machine,
        term_or_cut: 7,
        batch_seq: 1,
        suite: DualSuite::Ed25519SlhDsa,
        policy_revision: 1,
    };
    assert_eq!(
        build_and_sign_receipt_batch(bad_meta, &inputs, &ks, &other, Some(&other_pinned)),
        Err(BatchBuildError::SignUnavailable(
            core_secret::signing::DualSignUnavailable::SignerMismatch
        ))
    );

    for (suite, policy_revision) in [
        (DualSuite::Ed25519SlhDsa, 1u64),
        (DualSuite::Ed25519MlDsa87, 2u64),
    ] {
        let meta = BatchMetadata {
            vault,
            machine,
            term_or_cut: 7,
            batch_seq: 1,
            suite,
            policy_revision,
        };
        let bundle = build_and_sign_receipt_batch(meta, &inputs, &ks, &key, Some(&pinned))
            .expect("valid batch");
        let batch = &bundle.signed_batch;
        let proof0 = bundle.full_inclusion_proof(0).expect("proof 0");
        let ctx0 = BatchVerifyContext {
            expected_vault: Some(vault),
            expected_payload_commitment: Some(payloads[0]),
            expected_term_or_cut: Some(7),
            ..BatchVerifyContext::full_sight(&history, &lines[0])
        };
        assert!(verify_batch_inclusion(&receipts[0], batch, &proof0, Some(&pinned), &ctx0).is_ok());

        // 1. Modified sibling path: bit flip, swapped siblings, truncated, extended.
        let mut bad_sib_flip = proof0.clone();
        bad_sib_flip.sibling_path[0] = Id::of(Purpose::new("test.gate.tamper"), &[b"wrong sib"]);
        assert_eq!(
            verify_batch_inclusion(&receipts[0], batch, &bad_sib_flip, Some(&pinned), &ctx0),
            Err(BatchVerifyError::MerkleRootMismatch)
        );
        let mut bad_sib_swap = proof0.clone();
        bad_sib_swap.sibling_path.swap(0, 1);
        assert_eq!(
            verify_batch_inclusion(&receipts[0], batch, &bad_sib_swap, Some(&pinned), &ctx0),
            Err(BatchVerifyError::MerkleRootMismatch)
        );
        let mut bad_sib_short = proof0.clone();
        bad_sib_short.sibling_path.pop();
        assert_eq!(
            verify_batch_inclusion(&receipts[0], batch, &bad_sib_short, Some(&pinned), &ctx0),
            Err(BatchVerifyError::SiblingShapeMismatch)
        );
        let mut bad_sib_long = proof0.clone();
        bad_sib_long.sibling_path.push(bad_sib_flip.sibling_path[0]);
        assert_eq!(
            verify_batch_inclusion(&receipts[0], batch, &bad_sib_long, Some(&pinned), &ctx0),
            Err(BatchVerifyError::SiblingShapeMismatch)
        );

        // 2. Modified tree size (in proof alone, and in head + proof together).
        let mut bad_size_proof = proof0.clone();
        bad_size_proof.tree_size = 4;
        assert_eq!(
            verify_batch_inclusion(&receipts[0], batch, &bad_size_proof, Some(&pinned), &ctx0),
            Err(BatchVerifyError::TreeSizeMismatch)
        );
        let mut bad_size_batch = batch.clone();
        bad_size_batch.head.count = 4;
        bad_size_batch.head.logical_write_ids.push(receipts[0].id.0);
        assert_eq!(
            verify_batch_inclusion(
                &receipts[0],
                &bad_size_batch,
                &bad_size_proof,
                Some(&pinned),
                &ctx0
            ),
            Err(BatchVerifyError::InvalidSignature)
        );

        // 3. Modified order (swapped logical_write_ids, mismatched receipt vs leaf).
        let mut swapped_order = batch.clone();
        swapped_order.head.logical_write_ids.swap(0, 1);
        assert_eq!(
            verify_batch_inclusion(&receipts[0], &swapped_order, &proof0, Some(&pinned), &ctx0),
            Err(BatchVerifyError::LogicalWriteIdMismatch)
        );
        assert_eq!(
            verify_batch_inclusion(&receipts[1], batch, &proof0, Some(&pinned), &ctx0),
            Err(BatchVerifyError::ReceiptIdMismatch)
        );

        // 4. Modified term, batch_seq, vault, payload, or receipt head.
        let mut bad_term = batch.clone();
        bad_term.head.term_or_cut = 8;
        assert_eq!(
            verify_batch_inclusion(
                &receipts[0],
                &bad_term,
                &proof0,
                Some(&pinned),
                &BatchVerifyContext::full_sight(&history, &lines[0])
            ),
            Err(BatchVerifyError::InvalidSignature)
        );
        let mut bad_seq = batch.clone();
        bad_seq.head.batch_seq = 999;
        assert_eq!(
            verify_batch_inclusion(&receipts[0], &bad_seq, &proof0, Some(&pinned), &ctx0),
            Err(BatchVerifyError::InvalidSignature)
        );
        let mut bad_vault = batch.clone();
        bad_vault.head.vault = test_vault(b"other-vault");
        assert_eq!(
            verify_batch_inclusion(
                &receipts[0],
                &bad_vault,
                &proof0,
                Some(&pinned),
                &BatchVerifyContext::full_sight(&history, &lines[0])
            ),
            Err(BatchVerifyError::InvalidSignature)
        );
        let changed_receipt = Receipt {
            end: ReceiptEnd::Refused,
            ..receipts[0].clone()
        };
        assert_eq!(
            verify_batch_inclusion(&changed_receipt, batch, &proof0, Some(&pinned), &ctx0),
            Err(BatchVerifyError::HeadDigestMismatch)
        );

        // 5. Wrong signing purpose (signed under direct v1 PURPOSE_RECEIPT_SIGNATURE instead of v2 batch purpose).
        let wrong_purpose_sig = ks
            .sign_batch_root(
                &key,
                suite,
                Some(&pinned),
                PURPOSE_RECEIPT_SIGNATURE,
                &batch_root_digest(&batch.head).to_stored(),
            )
            .expect("signed under wrong purpose");
        let wrong_purpose_batch = SignedReceiptBatch {
            signature: wrong_purpose_sig,
            ..batch.clone()
        };
        assert_eq!(
            verify_batch_inclusion(
                &receipts[0],
                &wrong_purpose_batch,
                &proof0,
                Some(&pinned),
                &ctx0
            ),
            Err(BatchVerifyError::InvalidSignature)
        );

        // 6. Wrong signer / wrong pinned keys.
        assert_eq!(
            verify_batch_inclusion(&receipts[0], batch, &proof0, Some(&other_pinned), &ctx0),
            Err(BatchVerifyError::SignerMismatch)
        );
        let mut bad_signer = batch.clone();
        bad_signer.signer = other_pinned.classical;
        assert_eq!(
            verify_batch_inclusion(&receipts[0], &bad_signer, &proof0, Some(&pinned), &ctx0),
            Err(BatchVerifyError::SignerMismatch)
        );

        // 7. Tampered classical Ed25519 signature part alone MUST fail.
        let bad_classical_sig = flip_classical_part(&batch.signature);
        assert!(
            !core_secret::classical_part_verifies(
                &pinned.classical,
                PURPOSE_RECEIPT_BATCH_SIGNATURE,
                &batch_root_digest(&batch.head).to_stored(),
                &bad_classical_sig
            ),
            "classical part must be broken"
        );
        let bad_classical_batch = SignedReceiptBatch {
            signature: bad_classical_sig,
            ..batch.clone()
        };
        assert_eq!(
            verify_batch_inclusion(
                &receipts[0],
                &bad_classical_batch,
                &proof0,
                Some(&pinned),
                &ctx0
            ),
            Err(BatchVerifyError::InvalidSignature)
        );

        // 8. Tampered post-quantum signature part alone (while classical Ed25519 stays 100% valid!) MUST fail.
        let bad_pq_sig = flip_pq_part(&batch.signature);
        assert!(
            core_secret::classical_part_verifies(
                &pinned.classical,
                PURPOSE_RECEIPT_BATCH_SIGNATURE,
                &batch_root_digest(&batch.head).to_stored(),
                &bad_pq_sig
            ),
            "classical part must remain intact when only PQ bytes are tampered"
        );
        let bad_pq_batch = SignedReceiptBatch {
            signature: bad_pq_sig,
            ..batch.clone()
        };
        assert_eq!(
            verify_batch_inclusion(&receipts[0], &bad_pq_batch, &proof0, Some(&pinned), &ctx0),
            Err(BatchVerifyError::InvalidSignature)
        );

        // 9. Format-1 classical-only signature stuffed into a v2 batch MUST fail.
        let classical_only_sig = ks
            .sign(
                &key,
                PURPOSE_RECEIPT_BATCH_SIGNATURE,
                &batch_root_digest(&batch.head).to_stored(),
            )
            .expect("format 1 sig");
        let downgraded_batch = SignedReceiptBatch {
            signature: classical_only_sig,
            ..batch.clone()
        };
        assert_eq!(
            verify_batch_inclusion(
                &receipts[0],
                &downgraded_batch,
                &proof0,
                Some(&pinned),
                &ctx0
            ),
            Err(BatchVerifyError::InvalidSignature)
        );
    }

    // Unknown or empty stored wire version bytes are refused.
    assert_eq!(
        decode_stored_receipt_proof(&[]),
        Err(BatchCodecError::Empty)
    );
    for bad_ver in [0u8, 3, 99, 255] {
        assert_eq!(
            decode_stored_receipt_proof(&[bad_ver, 0x00]),
            Err(BatchCodecError::UnknownWireVersion(bad_ver))
        );
    }
}

/// Acceptance proof: a replica sighted on one place verifies its own write without seeing another
/// place's keys, values, salts, or place IDs; unauthorized openings, erased openings, and tampered
/// travelling lines are rejected cleanly.
#[test]
fn replica_sighted_on_one_place_verifies_own_write_and_rejects_bad_openings() {
    use core_rows::scope::{Axis, Moment, Window, level};
    use core_scope::Sight;
    use core_scope::reader::{Proved, reader_scope};

    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let pinned = ks.signer_keys(&key).expect("kept here");
    let machine = core_machine::MachineId::of_key(&pinned.classical).0;
    let vault = test_vault(b"compartment");
    let history = BatchPolicyHistory::seed_only(1);

    let world = Id::of(Purpose::new("test.gate.receipt_batch"), &[b"shared-world"]);
    let facet_a = Id::of(Purpose::new("test.gate.receipt_batch"), &[b"place-a-facet"]);
    let facet_b = Id::of(
        Purpose::new("test.gate.receipt_batch"),
        &[b"place-b-secret-facet"],
    );
    let place_a = Place {
        world,
        facet: Axis::One(facet_a),
        ..Place::whole_world(world)
    };
    let place_b = Place {
        world,
        facet: Axis::One(facet_b),
        ..Place::whole_world(world)
    };

    let mut r0 = receipt(20, &pinned.classical);
    r0.place = place_a;
    let mut r1 = receipt(21, &pinned.classical);
    r1.place = place_b;
    let mut r2 = receipt(22, &pinned.classical);
    r2.place = place_a;

    let lines_r0_a = vec![test_line(r0.id, place_a, b"replica-a-visible-key")];
    let lines_r0_b = vec![
        test_line(r0.id, place_b, b"secret-place-b-key-1"),
        test_line(r0.id, place_b, b"secret-place-b-value-marker"),
    ];
    let mut lines_r0_all = lines_r0_a.clone();
    lines_r0_all.extend(lines_r0_b.clone());

    let lines_r1_b = vec![test_line(r1.id, place_b, b"other-leaf-place-b-secret")];
    let lines_r2_a = vec![test_line(r2.id, place_a, b"replica-a-only-key")];

    let inputs = [
        BatchLeafInput {
            logical_write_id: r0.id.0,
            receipt: &r0,
            payload_commitment: payload_commitment(b"leaf-0"),
            travelling_lines: &lines_r0_all,
        },
        BatchLeafInput {
            logical_write_id: r1.id.0,
            receipt: &r1,
            payload_commitment: payload_commitment(b"leaf-1"),
            travelling_lines: &lines_r1_b,
        },
        BatchLeafInput {
            logical_write_id: r2.id.0,
            receipt: &r2,
            payload_commitment: payload_commitment(b"leaf-2"),
            travelling_lines: &lines_r2_a,
        },
    ];

    let meta = BatchMetadata {
        vault,
        machine,
        term_or_cut: 1,
        batch_seq: 1,
        suite: DualSuite::Ed25519SlhDsa,
        policy_revision: 1,
    };
    let bundle = build_and_sign_receipt_batch(meta, &inputs, &ks, &key, Some(&pinned))
        .expect("build compartmentalized batch");

    // Replica A sighted ONLY on place_a via real Gate Reader / ScopeValue.
    let replica_a_id = Id::of(Purpose::new("test.gate.receipt_batch"), &[b"replica-a"]);
    let at = Moment(25);
    let replica_a_reader = Reader::Value(reader_scope(
        replica_a_id,
        at,
        Proved::Sights(&[Sight {
            place: place_a,
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }]),
    ));
    assert!(reader_admits_place(&replica_a_reader, &place_a, at));
    assert!(!reader_admits_place(&replica_a_reader, &place_b, at));

    // Project inclusion proof for Leaf 0 (which touched BOTH place_a and place_b) to Replica A.
    let projected_r0 = bundle
        .project_inclusion_proof_for_reader(0, &replica_a_reader, at)
        .expect("project leaf 0");
    assert_eq!(projected_r0.authorized_openings.len(), 1);
    assert_eq!(projected_r0.authorized_openings[0].place, place_a);

    // Wire privacy check: neither the projected proof NOR the signed batch head leaks place_b's
    // facet id, keys, unsalted lines_digest, or salt.
    let projected_wire = encode_inclusion_proof(&projected_r0).expect("encode projected");
    let batch_wire = encode_signed_batch(&bundle.signed_batch).expect("encode batch");
    let contains =
        |haystack: &[u8], needle: &[u8]| haystack.windows(needle.len()).any(|w| w == needle);
    let place_b_opening = bundle
        .all_openings_for_leaf(0)
        .expect("openings")
        .iter()
        .find(|o| o.place == place_b)
        .expect("place_b opening");
    let place_b_unsalted = lines_digest(lines_r0_b.iter().map(|(_, l)| l)).to_stored();
    for wire in [&projected_wire, &batch_wire] {
        assert!(
            !contains(wire, &facet_b.to_stored()),
            "must not leak place_b facet id"
        );
        assert!(
            !contains(wire, b"secret-place-b-key-1"),
            "must not leak place_b key"
        );
        assert!(
            !contains(wire, b"secret-place-b-value-marker"),
            "must not leak place_b value"
        );
        assert!(
            !contains(wire, &place_b_unsalted),
            "must not leak unsalted digest of place_b"
        );
        assert!(
            !contains(wire, &place_b_opening.opening.salt),
            "must not leak place_b salt"
        );
    }

    // Replica A verifies Leaf 0 using ONLY place_a's travelling lines.
    let attr_r0 = verify_batch_inclusion_for_reader(
        &r0,
        &bundle.signed_batch,
        &projected_r0,
        Some(&pinned),
        &history,
        &replica_a_reader,
        at,
        &lines_r0_a,
    )
    .expect("replica A verifies its own write without place_b");
    assert_eq!(attr_r0.opened_places, vec![place_a]);
    assert_eq!(attr_r0.total_place_commitments, 2);
    assert!(
        !attr_r0.all_places_here,
        "place_b is not opened on replica A"
    );

    // Replica A verifies Leaf 2 (touched only place_a): all_places_here == true.
    let projected_r2 = bundle
        .project_inclusion_proof_for_reader(2, &replica_a_reader, at)
        .expect("project leaf 2");
    let attr_r2 = verify_batch_inclusion_for_reader(
        &r2,
        &bundle.signed_batch,
        &projected_r2,
        Some(&pinned),
        &history,
        &replica_a_reader,
        at,
        &lines_r2_a,
    )
    .expect("replica A verifies leaf 2");
    assert!(attr_r2.all_places_here);

    // Unauthorized opening: handing Replica A the unprojected full proof (which includes place_b)
    // MUST fail with UnauthorizedOpening(place_b).
    let unprojected_r0 = bundle.full_inclusion_proof(0).expect("full proof");
    assert_eq!(
        verify_batch_inclusion_for_reader(
            &r0,
            &bundle.signed_batch,
            &unprojected_r0,
            Some(&pinned),
            &history,
            &replica_a_reader,
            at,
            &lines_r0_a,
        ),
        Err(BatchVerifyError::UnauthorizedOpening(place_b))
    );

    // Erased opening: projecting with place_a marked erased omits place_a's opening; verifying when
    // Replica A holds place_a's lines (or requires place_a) MUST fail with MissingOpeningForPlace.
    let erased_r0 = bundle
        .project_inclusion_proof_excluding_erased(0, |p| *p == place_a, |p| *p == place_a)
        .expect("projected excluding erased");
    assert!(erased_r0.authorized_openings.is_empty());
    assert_eq!(
        verify_batch_inclusion_for_reader(
            &r0,
            &bundle.signed_batch,
            &erased_r0,
            Some(&pinned),
            &history,
            &replica_a_reader,
            at,
            &lines_r0_a,
        ),
        Err(BatchVerifyError::MissingOpeningForPlace(place_a))
    );
    let allow_a = |p: &Place| *p == place_a;
    let ctx_require_a = BatchVerifyContext {
        expected_vault: Some(vault),
        expected_payload_commitment: None,
        expected_term_or_cut: None,
        policy_history: &history,
        held_travelling_lines: &[],
        opening_authorized: &allow_a,
        required_places: &[place_a],
        v1_place_openings: &[],
    };
    assert_eq!(
        verify_batch_inclusion(
            &r0,
            &bundle.signed_batch,
            &erased_r0,
            Some(&pinned),
            &ctx_require_a
        ),
        Err(BatchVerifyError::MissingOpeningForPlace(place_a))
    );

    // Tampered travelling line at place_a MUST fail commitment verification.
    let tampered_lines_a = vec![test_line(r0.id, place_a, b"tampered-key")];
    assert_eq!(
        verify_batch_inclusion_for_reader(
            &r0,
            &bundle.signed_batch,
            &projected_r0,
            Some(&pinned),
            &history,
            &replica_a_reader,
            at,
            &tampered_lines_a,
        ),
        Err(BatchVerifyError::OpeningCommitmentMismatch(place_a))
    );
}

/// Acceptance proof: legacy byte-for-byte parity, strict wire-version dispatch (never by currently
/// configured suite, keeping SLH-as-direct-v1 rejected), replay across key rotation, policy suite
/// overrides (seed default, authorized Owner/Grant override, unauthorized override), and truthful
/// mixed-history verdicts (including pending/unproved and intentionally unreceipted).
#[test]
fn replay_across_key_rotation_mixed_history_wire_dispatch_and_policy_suite_overrides() {
    use core_decls::setting::{SetBy, Value};
    use core_gate_read::crypto_policy::{
        BATCH_SUITE_ED25519_MLDSA87, KEY_BATCH_RECEIPT_SUITE, judge_batch_suite_override,
    };
    use core_setting::{Caller, OwnerGrant};

    let mut ks = Keystore::in_memory();
    let (key_term1, key_term2, key_unpinned) = (ks.generate(), ks.generate(), ks.generate());
    let pins_term1 = ks.signer_keys(&key_term1).expect("k1 pins");
    let pins_term2 = ks.signer_keys(&key_term2).expect("k2 pins");
    let pins_unpinned = ks.signer_keys(&key_unpinned).expect("unpinned pins");
    let machine1 = core_machine::MachineId::of_key(&pins_term1.classical).0;
    let machine2 = core_machine::MachineId::of_key(&pins_term2.classical).0;
    let vault = test_vault(b"rotation-mixed");

    // Policy overrides:
    // - Rev 1: seed default -> Ed25519 + SLH-DSA-SHA2-256s.
    // - Rev 2: authorized Owner override -> Ed25519 + ML-DSA-87.
    // - Rev 3: authorized Owner Grant override -> Ed25519 + ML-DSA-87.
    // - Unauthorized caller attempting ML-DSA-87 at Rev 4 -> refused; fallback stays SLH-DSA.
    let non_owner = Caller {
        is_owner: false,
        owner_grants: &[],
    };
    let owner = Caller {
        is_owner: true,
        owner_grants: &[],
    };
    let grant_id = Id::of(Purpose::new("test.gate.receipt_batch"), &[b"suite-grant"]);
    let grants = [OwnerGrant {
        grant: grant_id,
        keys: vec![KEY_BATCH_RECEIPT_SUITE],
    }];
    let granted = Caller {
        is_owner: false,
        owner_grants: &grants,
    };
    let ml_val = Value::Text(BATCH_SUITE_ED25519_MLDSA87.into());

    let rev1 = judge_batch_suite_override(&Value::Absent, SetBy::Risky, &non_owner, 1);
    let rev2 = judge_batch_suite_override(&ml_val, SetBy::Risky, &owner, 2);
    let rev3 = judge_batch_suite_override(&ml_val, SetBy::Risky, &granted, 3);
    let rev4_unauth = judge_batch_suite_override(&ml_val, SetBy::Risky, &non_owner, 4);
    assert!(rev1.is_authorized() && rev1.effective_suite() == DualSuite::Ed25519SlhDsa);
    assert!(rev2.is_authorized() && rev2.effective_suite() == DualSuite::Ed25519MlDsa87);
    assert!(rev3.is_authorized() && rev3.effective_suite() == DualSuite::Ed25519MlDsa87);
    assert!(
        !rev4_unauth.is_authorized() && rev4_unauth.effective_suite() == DualSuite::Ed25519SlhDsa
    );

    let history = BatchPolicyHistory::from_epochs([
        rev1.policy_epoch(),
        rev2.policy_epoch(),
        rev3.policy_epoch(),
        // Unauthorized override at rev 4 preserves revision 4 without clobbering rev 1
        // and never authorizes ML-DSA-87.
        rev4_unauth.policy_epoch(),
    ]);

    // Trusted pin directory across key rotation:
    // key_term1 stands in terms 1..=1; rotated key_term2 stands in terms 2..
    let mut dir = TrustedPinDirectory::default();
    dir.insert_machine_key(pins_term1.clone(), 1, Some(1));
    dir.insert_machine_key(pins_term2.clone(), 2, None);

    // 1. Legacy classical-only v1 fixture: byte-for-byte parity with `core_rows::form::encode`.
    let r_legacy = receipt(1, &pins_term1.classical);
    let legacy_lines = Some(commitments_digest(&[]));
    let legacy_sig = ReceiptSignature {
        receipt: r_legacy.id,
        signer: pins_term1.classical,
        signature: ks
            .sign(
                &key_term1,
                PURPOSE_RECEIPT_SIGNATURE,
                &signed_bytes(&r_legacy, legacy_lines),
            )
            .expect("legacy sign"),
        lines: legacy_lines,
        place_commitments: Vec::new(),
    };
    let legacy_form_bytes = core_rows::form::encode(&legacy_sig).expect("form encode");
    let legacy_stored_bytes =
        encode_stored_receipt_proof(&StoredReceiptProof::DirectV1(legacy_sig.clone()))
            .expect("stored encode");
    assert_eq!(
        legacy_stored_bytes, legacy_form_bytes,
        "legacy fixture stays byte-for-byte identical"
    );
    assert_eq!(
        wire_version_of_stored_proof(&legacy_stored_bytes),
        Some(ReceiptWireVersion::DirectV1)
    );

    // 2. Direct v1 Ed25519 + ML-DSA-87 fixture: byte-for-byte parity.
    let r_v1 = receipt(2, &pins_term1.classical);
    let v1_lines = vec![test_line(r_v1.id, r_v1.place, b"v1-row")];
    let (v1_sig, v1_openings_raw) =
        sign_receipt(&r_v1, &v1_lines, &ks, &key_term1).expect("v1 sign");
    let v1_form_bytes = core_rows::form::encode(&v1_sig).expect("form encode");
    let v1_stored_bytes =
        encode_stored_receipt_proof(&StoredReceiptProof::DirectV1(v1_sig)).expect("stored encode");
    assert_eq!(
        v1_stored_bytes, v1_form_bytes,
        "direct v1 fixture stays byte-for-byte identical"
    );
    let v1_openings: Vec<AuthorizedPlaceOpening> = v1_openings_raw
        .into_iter()
        .map(|(place, opening)| AuthorizedPlaceOpening { place, opening })
        .collect();

    // 3. Direct v1 SLH-DSA negative fixture MUST stay refused through strict wire-v1 dispatch,
    //    even though rev 1 batch policy IS Ed25519 + SLH-DSA!
    let r_bad_v1_slh = receipt(3, &pins_term1.classical);
    let bad_v1_slh_lines = Some(commitments_digest(&[]));
    let bad_v1_slh = ReceiptSignature {
        receipt: r_bad_v1_slh.id,
        signer: pins_term1.classical,
        signature: ks
            .sign_for_use(
                &key_term1,
                SignatureUse::Root,
                PURPOSE_RECEIPT_SIGNATURE,
                &signed_bytes(&r_bad_v1_slh, bad_v1_slh_lines),
            )
            .expect("slh sig"),
        lines: bad_v1_slh_lines,
        place_commitments: Vec::new(),
    };
    let bad_v1_slh_bytes =
        encode_stored_receipt_proof(&StoredReceiptProof::DirectV1(bad_v1_slh)).expect("encode");

    // 4. Term 1 v2 batch (key_term1, policy rev 1, seed default SLH-DSA).
    let r_batch_t1 = receipt(4, &pins_term1.classical);
    let t1_lines = vec![test_line(r_batch_t1.id, r_batch_t1.place, b"t1-row")];
    let b_t1 = build_and_sign_receipt_batch(
        BatchMetadata {
            vault,
            machine: machine1,
            term_or_cut: 1,
            batch_seq: 1,
            suite: rev1.effective_suite(),
            policy_revision: 1,
        },
        &[BatchLeafInput {
            logical_write_id: r_batch_t1.id.0,
            receipt: &r_batch_t1,
            payload_commitment: payload_commitment(b"t1"),
            travelling_lines: &t1_lines,
        }],
        &ks,
        &key_term1,
        Some(&pins_term1),
    )
    .expect("term 1 batch");
    let b_t1_record = b_t1.project_proof_record(0, |_| true).expect("record");
    let b_t1_bytes = encode_stored_receipt_proof(&StoredReceiptProof::GroupBatchV2(b_t1_record))
        .expect("encode v2 t1");
    assert_eq!(
        wire_version_of_stored_proof(&b_t1_bytes),
        Some(ReceiptWireVersion::GroupBatchV2)
    );

    // 5. Term 2 v2 batch after key rotation (key_term2, policy rev 2, authorized ML-DSA-87 override).
    let r_batch_t2 = receipt(5, &pins_term2.classical);
    let t2_lines = vec![test_line(r_batch_t2.id, r_batch_t2.place, b"t2-row")];
    let b_t2 = build_and_sign_receipt_batch(
        BatchMetadata {
            vault,
            machine: machine2,
            term_or_cut: 2,
            batch_seq: 1,
            suite: rev2.effective_suite(),
            policy_revision: 2,
        },
        &[BatchLeafInput {
            logical_write_id: r_batch_t2.id.0,
            receipt: &r_batch_t2,
            payload_commitment: payload_commitment(b"t2"),
            travelling_lines: &t2_lines,
        }],
        &ks,
        &key_term2,
        Some(&pins_term2),
    )
    .expect("term 2 batch");
    let b_t2_record = b_t2.project_proof_record(0, |_| true).expect("record");
    let b_t2_bytes = encode_stored_receipt_proof(&StoredReceiptProof::GroupBatchV2(b_t2_record))
        .expect("encode v2 t2");

    // 6. Unauthorized suite override attempt: signing ML-DSA-87 under rev 4 (where only SLH-DSA
    //    stands) MUST be refused by policy epoch validation.
    let r_unauth_suite = receipt(6, &pins_term2.classical);
    let b_unauth = build_and_sign_receipt_batch(
        BatchMetadata {
            vault,
            machine: machine2,
            term_or_cut: 2,
            batch_seq: 2,
            suite: DualSuite::Ed25519MlDsa87,
            policy_revision: 4,
        },
        &[BatchLeafInput {
            logical_write_id: r_unauth_suite.id.0,
            receipt: &r_unauth_suite,
            payload_commitment: payload_commitment(b"unauth"),
            travelling_lines: &[],
        }],
        &ks,
        &key_term2,
        Some(&pins_term2),
    )
    .expect("signed with unauthorized suite for rev 4");
    assert_eq!(
        verify_batch_inclusion_with_directory(
            &r_unauth_suite,
            &b_unauth.signed_batch,
            &b_unauth.full_inclusion_proof(0).unwrap(),
            &dir,
            &BatchVerifyContext::full_sight(&history, &[]),
        ),
        Err(BatchVerifyError::PolicyEpochNotAllowed)
    );
    // Valid fallback SLH-DSA batch under rev 4 verifies cleanly through rev4_unauth.policy_epoch().
    let r_rev4_fallback = receipt(60, &pins_term2.classical);
    let b_rev4_fallback = build_and_sign_receipt_batch(
        BatchMetadata {
            vault,
            machine: machine2,
            term_or_cut: 2,
            batch_seq: 20,
            suite: rev4_unauth.effective_suite(),
            policy_revision: 4,
        },
        &[BatchLeafInput {
            logical_write_id: r_rev4_fallback.id.0,
            receipt: &r_rev4_fallback,
            payload_commitment: payload_commitment(b"rev4-fallback"),
            travelling_lines: &[],
        }],
        &ks,
        &key_term2,
        Some(&pins_term2),
    )
    .expect("rev 4 fallback SLH-DSA batch");
    let rev4_attr = verify_batch_inclusion_with_directory(
        &r_rev4_fallback,
        &b_rev4_fallback.signed_batch,
        &b_rev4_fallback.full_inclusion_proof(0).unwrap(),
        &dir,
        &BatchVerifyContext::full_sight(&history, &[]),
    )
    .expect("valid fallback SLH-DSA batch at rev 4 must verify");
    assert_eq!(rev4_attr.suite, DualSuite::Ed25519SlhDsa);
    assert_eq!(rev4_attr.policy_revision, 4);

    // 7. Out-of-window key-rotation replay attacks MUST be refused:
    //    retired key_term1 signing a Term 2 batch, and new key_term2 backdating a Term 1 batch.
    let r_retired_in_t2 = receipt(7, &pins_term1.classical);
    let b_retired_in_t2 = build_and_sign_receipt_batch(
        BatchMetadata {
            vault,
            machine: machine1,
            term_or_cut: 2,
            batch_seq: 3,
            suite: DualSuite::Ed25519MlDsa87,
            policy_revision: 2,
        },
        &[BatchLeafInput {
            logical_write_id: r_retired_in_t2.id.0,
            receipt: &r_retired_in_t2,
            payload_commitment: payload_commitment(b"retired"),
            travelling_lines: &[],
        }],
        &ks,
        &key_term1,
        Some(&pins_term1),
    )
    .expect("signed by retired key");
    assert_eq!(
        verify_batch_inclusion_with_directory(
            &r_retired_in_t2,
            &b_retired_in_t2.signed_batch,
            &b_retired_in_t2.full_inclusion_proof(0).unwrap(),
            &dir,
            &BatchVerifyContext::full_sight(&history, &[]),
        ),
        Err(BatchVerifyError::TermOutOfKeyWindow)
    );

    // 8. Replay the entire mixed history and assert every truthful verdict.
    let empty_ctx = BatchVerifyContext::full_sight(&history, &[]);
    assert_eq!(
        judge_receipt_history_entry(
            &r_legacy,
            ReceiptProofState::StoredBytes(&legacy_stored_bytes),
            &dir,
            &empty_ctx
        ),
        MixedReceiptVerdict::LegacyClassicalOnly
    );
    let v1_ctx = BatchVerifyContext {
        v1_place_openings: &v1_openings,
        ..BatchVerifyContext::full_sight(&history, &v1_lines)
    };
    assert_eq!(
        judge_receipt_history_entry(
            &r_v1,
            ReceiptProofState::StoredBytes(&v1_stored_bytes),
            &dir,
            &v1_ctx
        ),
        MixedReceiptVerdict::DirectV1Dual {
            suite: DualSuite::Ed25519MlDsa87,
            all_places_here: true,
        }
    );
    assert_eq!(
        judge_receipt_history_entry(
            &r_bad_v1_slh,
            ReceiptProofState::StoredBytes(&bad_v1_slh_bytes),
            &dir,
            &empty_ctx
        ),
        MixedReceiptVerdict::Refused,
        "SLH-as-direct-v1 stays refused regardless of batch suite policy"
    );
    assert_eq!(
        judge_receipt_history_entry(
            &r_batch_t1,
            ReceiptProofState::StoredBytes(&b_t1_bytes),
            &dir,
            &BatchVerifyContext::full_sight(&history, &t1_lines),
        ),
        MixedReceiptVerdict::BatchV2Dual {
            suite: DualSuite::Ed25519SlhDsa,
            policy_revision: 1,
            all_places_here: true,
        }
    );
    assert_eq!(
        judge_receipt_history_entry(
            &r_batch_t2,
            ReceiptProofState::StoredBytes(&b_t2_bytes),
            &dir,
            &BatchVerifyContext::full_sight(&history, &t2_lines),
        ),
        MixedReceiptVerdict::BatchV2Dual {
            suite: DualSuite::Ed25519MlDsa87,
            policy_revision: 2,
            all_places_here: true,
        }
    );

    // Pending/unproved and intentionally unreceipted verdicts: never fabricated as verified.
    let mut r_arrival = receipt(8, &pins_term2.classical);
    r_arrival.end = ReceiptEnd::Received;
    let v_arrival = judge_receipt_history_entry(
        &r_arrival,
        ReceiptProofState::Pending(PendingProofReason::AwaitingBatchSeal),
        &dir,
        &empty_ctx,
    );
    assert_eq!(
        v_arrival,
        MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ArrivalStaysLocal)
    );
    assert!(!v_arrival.is_dual_verified());

    let v_plain_read = judge_receipt_history_entry(
        &r_batch_t2,
        ReceiptProofState::IntentionallyUnreceipted(UnreceiptedReason::PlainReadLeavesNothing),
        &dir,
        &empty_ctx,
    );
    assert_eq!(
        v_plain_read,
        MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::PlainReadLeavesNothing)
    );
    assert!(!v_plain_read.is_dual_verified());

    let v_pending = judge_receipt_history_entry(
        &r_batch_t2,
        ReceiptProofState::Pending(PendingProofReason::AwaitingBatchSeal),
        &dir,
        &empty_ctx,
    );
    assert_eq!(
        v_pending,
        MixedReceiptVerdict::PendingUnproved(PendingProofReason::AwaitingBatchSeal)
    );
    assert!(!v_pending.is_dual_verified());

    assert_eq!(
        judge_receipt_history_entry(
            &r_batch_t2,
            ReceiptProofState::DetachedV2 {
                batch: None,
                proof: None
            },
            &dir,
            &empty_ctx,
        ),
        MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingBatchHead)
    );
    assert_eq!(
        judge_receipt_history_entry(
            &r_batch_t2,
            ReceiptProofState::DetachedV2 {
                batch: Some(&b_t2.signed_batch),
                proof: None,
            },
            &dir,
            &empty_ctx,
        ),
        MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingInclusionProof)
    );

    // Unpinned signer yields MissingTrustedPin; pin lacking required suite yields MissingRequiredSuitePin.
    let r_unpinned = receipt(9, &pins_unpinned.classical);
    let b_unpinned = build_and_sign_receipt_batch(
        BatchMetadata {
            vault,
            machine: core_machine::MachineId::of_key(&pins_unpinned.classical).0,
            term_or_cut: 1,
            batch_seq: 1,
            suite: DualSuite::Ed25519SlhDsa,
            policy_revision: 1,
        },
        &[BatchLeafInput {
            logical_write_id: r_unpinned.id.0,
            receipt: &r_unpinned,
            payload_commitment: payload_commitment(b"unpinned"),
            travelling_lines: &[],
        }],
        &ks,
        &key_unpinned,
        Some(&pins_unpinned),
    )
    .expect("unpinned batch");
    assert_eq!(
        judge_receipt_history_entry(
            &r_unpinned,
            ReceiptProofState::DetachedV2 {
                batch: Some(&b_unpinned.signed_batch),
                proof: Some(&b_unpinned.full_inclusion_proof(0).unwrap()),
            },
            &dir,
            &empty_ctx,
        ),
        MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingTrustedPin)
    );
    let mut partial_dir = TrustedPinDirectory::default();
    partial_dir.insert_machine_key(
        SignerKeys {
            classical: pins_unpinned.classical,
            hash_based: None,
            lattice: pins_unpinned.lattice.clone(),
        },
        1,
        None,
    );
    assert_eq!(
        judge_receipt_history_entry(
            &r_unpinned,
            ReceiptProofState::DetachedV2 {
                batch: Some(&b_unpinned.signed_batch),
                proof: Some(&b_unpinned.full_inclusion_proof(0).unwrap()),
            },
            &partial_dir,
            &empty_ctx,
        ),
        MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingRequiredSuitePin(
            DualSuite::Ed25519SlhDsa
        ))
    );
}

#[test]
fn p18_hold_v1_none_lines_refused_and_never_fabricates_dual_verified() {
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let pinned = ks.signer_keys(&key).expect("pinned keys");
    let mut dir = TrustedPinDirectory::default();
    dir.insert_machine_key(pinned.clone(), 1, None);
    let history = BatchPolicyHistory::seed_only(1);

    let r = receipt(101, &pinned.classical);
    let other_receipt = receipt(102, &pinned.classical);
    let tampered_lines = vec![test_line(r.id, r.place, b"tampered-line")];
    let unauthorized_openings = vec![AuthorizedPlaceOpening {
        place: r.place,
        opening: PlaceOpening {
            receipt: other_receipt.id,
            salt: [0x55; 32],
        },
    }];

    // 1. Direct v1 Ed25519 + ML-DSA-87 receipt with `lines: None` (empty or non-empty
    //    `place_commitments`): head signature verifies under `verify_receipt`, yet stored proof
    //    verification MUST refuse and NEVER fabricate `DirectV1Dual { all_places_here: true }`.
    let dual_head_sig = ks
        .sign_for_use(
            &key,
            SignatureUse::Receipt,
            PURPOSE_RECEIPT_SIGNATURE,
            &head_bytes(&r),
        )
        .expect("dual head sign");
    for commitments in [
        Vec::new(),
        vec![Id::of(
            Purpose::new("test.gate.p18_hold"),
            &[b"bogus-commitment"],
        )],
    ] {
        let dual_none = ReceiptSignature {
            receipt: r.id,
            signer: pinned.classical,
            signature: dual_head_sig.clone(),
            lines: None,
            place_commitments: commitments,
        };
        assert_eq!(
            verify_receipt(&r, &dual_none, &pinned),
            SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87),
            "head signature itself is valid so refusal proves `lines: None` rejection"
        );
        let stored = encode_stored_receipt_proof(&StoredReceiptProof::DirectV1(dual_none))
            .expect("encode v1");

        let clean_ctx = BatchVerifyContext::full_sight(&history, &[]);
        let v_clean = verify_stored_receipt_proof_bytes(&r, &stored, &dir, &clean_ctx);
        assert_eq!(v_clean, MixedReceiptVerdict::Refused);
        assert!(!v_clean.is_dual_verified());

        let deny_all = |_: &Place| false;
        let hostile_ctx = BatchVerifyContext {
            expected_vault: None,
            expected_payload_commitment: None,
            expected_term_or_cut: None,
            policy_history: &history,
            held_travelling_lines: &tampered_lines,
            opening_authorized: &deny_all,
            required_places: &[r.place],
            v1_place_openings: &unauthorized_openings,
        };
        let v_hostile = verify_stored_receipt_proof_bytes(&r, &stored, &dir, &hostile_ctx);
        assert_eq!(v_hostile, MixedReceiptVerdict::Refused);
        assert!(!v_hostile.is_dual_verified());
        assert_eq!(
            judge_receipt_history_entry(
                &r,
                ReceiptProofState::StoredBytes(&stored),
                &dir,
                &hostile_ctx
            ),
            MixedReceiptVerdict::Refused
        );

        // Even when the directory only holds a classical pin (missing ML-DSA-87), `lines: None`
        // MUST be Refused rather than PendingUnproved(MissingRequiredSuitePin).
        let mut classical_only_dir = TrustedPinDirectory::default();
        classical_only_dir.insert_machine_key(
            SignerKeys::classical_only(pinned.classical),
            1,
            None,
        );
        assert_eq!(
            verify_stored_receipt_proof_bytes(&r, &stored, &classical_only_dir, &clean_ctx),
            MixedReceiptVerdict::Refused
        );
    }

    // 2. Legacy classical-only direct v1 receipt with `lines: None` MUST also be refused.
    let legacy_none = ReceiptSignature {
        receipt: r.id,
        signer: pinned.classical,
        signature: ks
            .sign(&key, PURPOSE_RECEIPT_SIGNATURE, &head_bytes(&r))
            .expect("legacy head sign"),
        lines: None,
        place_commitments: Vec::new(),
    };
    assert_eq!(
        verify_receipt(&r, &legacy_none, &pinned),
        SignatureVerdict::LegacyClassicalOnly
    );
    let legacy_stored = encode_stored_receipt_proof(&StoredReceiptProof::DirectV1(legacy_none))
        .expect("encode legacy");
    let clean_ctx = BatchVerifyContext::full_sight(&history, &[]);
    let v_legacy = verify_stored_receipt_proof_bytes(&r, &legacy_stored, &dir, &clean_ctx);
    assert_eq!(v_legacy, MixedReceiptVerdict::Refused);
    assert!(!v_legacy.is_dual_verified());

    let deny_all = |_: &Place| false;
    let hostile_ctx = BatchVerifyContext {
        expected_vault: None,
        expected_payload_commitment: None,
        expected_term_or_cut: None,
        policy_history: &history,
        held_travelling_lines: &tampered_lines,
        opening_authorized: &deny_all,
        required_places: &[r.place],
        v1_place_openings: &unauthorized_openings,
    };
    assert_eq!(
        judge_receipt_history_entry(
            &r,
            ReceiptProofState::StoredBytes(&legacy_stored),
            &dir,
            &hostile_ctx,
        ),
        MixedReceiptVerdict::Refused
    );

    // 3. Control: a properly line-committed direct v1 Ed25519 + ML-DSA-87 receipt verifies cleanly.
    let valid_lines = vec![test_line(r.id, r.place, b"valid-line")];
    let (valid_sig, raw_openings) = sign_receipt(&r, &valid_lines, &ks, &key).expect("sign v1");
    let valid_openings: Vec<AuthorizedPlaceOpening> = raw_openings
        .into_iter()
        .map(|(place, opening)| AuthorizedPlaceOpening { place, opening })
        .collect();
    let valid_stored =
        encode_stored_receipt_proof(&StoredReceiptProof::DirectV1(valid_sig)).expect("encode");
    let valid_ctx = BatchVerifyContext {
        v1_place_openings: &valid_openings,
        ..BatchVerifyContext::full_sight(&history, &valid_lines)
    };
    let v_valid = verify_stored_receipt_proof_bytes(&r, &valid_stored, &dir, &valid_ctx);
    assert_eq!(
        v_valid,
        MixedReceiptVerdict::DirectV1Dual {
            suite: DualSuite::Ed25519MlDsa87,
            all_places_here: true,
        }
    );
    assert!(v_valid.is_dual_verified());
}

#[test]
fn p18_hold_tampered_signer_returns_signer_mismatch_and_refused_through_directory() {
    let mut ks = Keystore::in_memory();
    let (real_key, forged_key, unpinned_key) = (ks.generate(), ks.generate(), ks.generate());
    let real_pins = ks.signer_keys(&real_key).expect("real pins");
    let forged_pins = ks.signer_keys(&forged_key).expect("forged pins");
    let unpinned_pins = ks.signer_keys(&unpinned_key).expect("unpinned pins");
    let real_machine = core_machine::MachineId::of_key(&real_pins.classical).0;
    let vault = test_vault(b"p18-hold-tampered-signer");
    let history = BatchPolicyHistory::seed_only(1);

    let mut dir_with_real = TrustedPinDirectory::default();
    dir_with_real.insert_machine_key(real_pins.clone(), 1, None);
    let empty_dir = TrustedPinDirectory::default();
    let mut dir_mismatched_machine_record = TrustedPinDirectory::default();
    dir_mismatched_machine_record.insert(PinnedKeyRecord {
        machine: real_machine,
        keys: forged_pins.clone(),
        from_term: 1,
        until_term: None,
    });

    // 1. Tampered `batch.signer` on a v2 group-commit batch.
    let r_v2 = receipt(201, &real_pins.classical);
    let v2_lines = vec![test_line(r_v2.id, r_v2.place, b"v2-signer-test")];
    let v2_bundle = build_and_sign_receipt_batch(
        BatchMetadata {
            vault,
            machine: real_machine,
            term_or_cut: 1,
            batch_seq: 1,
            suite: DualSuite::Ed25519SlhDsa,
            policy_revision: 1,
        },
        &[BatchLeafInput {
            logical_write_id: r_v2.id.0,
            receipt: &r_v2,
            payload_commitment: payload_commitment(b"v2-signer"),
            travelling_lines: &v2_lines,
        }],
        &ks,
        &real_key,
        Some(&real_pins),
    )
    .expect("build valid v2 batch");
    let proof_v2 = v2_bundle.full_inclusion_proof(0).expect("proof");
    let ctx_v2 = BatchVerifyContext::full_sight(&history, &v2_lines);

    let mut tampered_v2_batch = v2_bundle.signed_batch.clone();
    tampered_v2_batch.signer = forged_pins.classical;
    let tampered_v2_bytes =
        encode_stored_receipt_proof(&StoredReceiptProof::GroupBatchV2(ReceiptBatchProofRecord {
            version: RECEIPT_BATCH_FORMAT_V2,
            batch: tampered_v2_batch.clone(),
            proof: proof_v2.clone(),
        }))
        .expect("encode tampered v2");

    for dir in [&dir_with_real, &empty_dir] {
        assert_eq!(
            verify_batch_inclusion_with_directory(
                &r_v2,
                &tampered_v2_batch,
                &proof_v2,
                dir,
                &ctx_v2
            ),
            Err(BatchVerifyError::SignerMismatch)
        );
        assert_eq!(
            verify_stored_receipt_proof_bytes(&r_v2, &tampered_v2_bytes, dir, &ctx_v2),
            MixedReceiptVerdict::Refused
        );
        assert_eq!(
            judge_receipt_history_entry(
                &r_v2,
                ReceiptProofState::StoredBytes(&tampered_v2_bytes),
                dir,
                &ctx_v2,
            ),
            MixedReceiptVerdict::Refused
        );
        assert_eq!(
            judge_receipt_history_entry(
                &r_v2,
                ReceiptProofState::DetachedV2 {
                    batch: Some(&tampered_v2_batch),
                    proof: Some(&proof_v2),
                },
                dir,
                &ctx_v2,
            ),
            MixedReceiptVerdict::Refused
        );
    }

    // Directory holding a record for `real_machine` with a mismatched classical key MUST report
    // SignerMismatch / Refused, not MissingTrustedPin.
    let valid_v2_bytes = encode_stored_receipt_proof(&StoredReceiptProof::GroupBatchV2(
        v2_bundle.project_proof_record(0, |_| true).expect("record"),
    ))
    .expect("encode valid v2");
    assert_eq!(
        verify_batch_inclusion_with_directory(
            &r_v2,
            &v2_bundle.signed_batch,
            &proof_v2,
            &dir_mismatched_machine_record,
            &ctx_v2,
        ),
        Err(BatchVerifyError::SignerMismatch)
    );
    assert_eq!(
        verify_stored_receipt_proof_bytes(
            &r_v2,
            &valid_v2_bytes,
            &dir_mismatched_machine_record,
            &ctx_v2,
        ),
        MixedReceiptVerdict::Refused
    );

    // 2. Tampered `signed.signer` on a direct v1 receipt.
    let r_v1 = receipt(202, &real_pins.classical);
    let v1_lines = vec![test_line(r_v1.id, r_v1.place, b"v1-signer-test")];
    let (v1_sig, raw_v1_openings) = sign_receipt(&r_v1, &v1_lines, &ks, &real_key).expect("v1");
    let v1_openings: Vec<AuthorizedPlaceOpening> = raw_v1_openings
        .into_iter()
        .map(|(place, opening)| AuthorizedPlaceOpening { place, opening })
        .collect();
    let ctx_v1 = BatchVerifyContext {
        v1_place_openings: &v1_openings,
        ..BatchVerifyContext::full_sight(&history, &v1_lines)
    };
    let mut tampered_v1_sig = v1_sig.clone();
    tampered_v1_sig.signer = forged_pins.classical;
    let tampered_v1_bytes =
        encode_stored_receipt_proof(&StoredReceiptProof::DirectV1(tampered_v1_sig))
            .expect("encode tampered v1");
    let valid_v1_bytes =
        encode_stored_receipt_proof(&StoredReceiptProof::DirectV1(v1_sig)).expect("encode v1");

    for dir in [&dir_with_real, &empty_dir] {
        assert_eq!(
            verify_stored_receipt_proof_bytes(&r_v1, &tampered_v1_bytes, dir, &ctx_v1),
            MixedReceiptVerdict::Refused
        );
        assert_eq!(
            judge_receipt_history_entry(
                &r_v1,
                ReceiptProofState::StoredBytes(&tampered_v1_bytes),
                dir,
                &ctx_v1,
            ),
            MixedReceiptVerdict::Refused
        );
    }
    assert_eq!(
        verify_stored_receipt_proof_bytes(
            &r_v1,
            &valid_v1_bytes,
            &dir_mismatched_machine_record,
            &ctx_v1,
        ),
        MixedReceiptVerdict::Refused
    );

    // 3. Control: genuinely unpinned machine (whose signer key DOES derive `receipt.machine`)
    //    still truthfully yields MissingTrustedPin for both v2 and v1.
    let r_v1_unpinned = receipt(203, &unpinned_pins.classical);
    let (v1_unpinned_sig, _) =
        sign_receipt(&r_v1_unpinned, &[], &ks, &unpinned_key).expect("v1 unpinned");
    let v1_unpinned_bytes =
        encode_stored_receipt_proof(&StoredReceiptProof::DirectV1(v1_unpinned_sig))
            .expect("encode v1 unpinned");
    assert_eq!(
        verify_stored_receipt_proof_bytes(
            &r_v1_unpinned,
            &v1_unpinned_bytes,
            &dir_with_real,
            &BatchVerifyContext::full_sight(&history, &[]),
        ),
        MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingTrustedPin)
    );
    assert_eq!(
        verify_batch_inclusion_with_directory(
            &r_v2,
            &v2_bundle.signed_batch,
            &proof_v2,
            &empty_dir,
            &ctx_v2,
        ),
        Err(BatchVerifyError::MissingTrustedPin)
    );
    assert_eq!(
        verify_stored_receipt_proof_bytes(&r_v2, &valid_v2_bytes, &empty_dir, &ctx_v2),
        MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingTrustedPin)
    );
}
