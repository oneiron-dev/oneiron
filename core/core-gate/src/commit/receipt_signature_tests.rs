use super::*;
use core_rows::scope::Moment;
use core_secret::{DualSuite, SignaturePart};

use crate::commit::{
    commit_at,
    tests::{gate, plan, times},
};
use BatchVerifyError as Error;
use DualSuite::{Ed25519MlDsa87 as ML, Ed25519SlhDsa as SLH};
use MixedReceiptVerdict as Verdict;
use core_rows::memory::{KIND_OWNER_ACCESS, OwnerAccess, OwnerAct};
use core_rows::store::{Batch, Draft};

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

fn access() -> Draft {
    let note = crate::commit::tests::note("one", "note");
    let record = OwnerAccess {
        row: note.key,
        act: OwnerAct::Read,
        at: Moment(1),
        call: CallId::of(&[b"access"]).0,
    };
    let key = core_memory::owner_access_key(&record.row, record.call, record.act);
    Draft::of(key, KIND_OWNER_ACCESS, note.place, &record)
}

#[test]
fn an_owner_access_row_put_then_deleted_in_one_commit_is_not_named() {
    let mut g = gate();
    let log = access();
    let key = log.key.clone();
    let batch = Batch::new().put(log).delete(key.clone());
    let done = commit_at(
        &mut g,
        plan("put-delete", ReceiptEnd::Applied, batch),
        times(10),
    )
    .unwrap();
    let view = g.store.snapshot();
    assert!(view.get(&key).is_none());
    assert!(done.receipt.changed.is_empty());
    assert_eq!(read_receipt(&view, &done.receipt.id), Some(done.receipt));
}

#[test]
fn an_owner_access_row_deleted_then_put_again_is_named_by_the_put() {
    let mut g = gate();
    let mut log = access();
    let seed = Batch::new().put(log.clone());
    commit_at(&mut g, plan("seed", ReceiptEnd::Applied, seed), times(1)).unwrap();
    let key = log.key.clone();
    log.place = Place::whole_world(CallId::of(&[b"elsewhere"]).0);
    let place = log.place;
    let batch = Batch::new().delete(key.clone()).put(log);
    let done = commit_at(
        &mut g,
        plan("delete-put", ReceiptEnd::Applied, batch),
        times(2),
    )
    .unwrap();
    let view = g.store.snapshot();
    assert_eq!(done.receipt.changed, vec![key.clone()]);
    assert_eq!(view.get(&key).unwrap().place, place);
    let lines: Vec<_> = [TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE]
        .into_iter()
        .flat_map(|table| view.scan(&table, &done.receipt.id.0.to_stored()))
        .collect();
    assert_eq!(lines.len(), 1);
    let line: ReceiptLine = lines[0].1.read().unwrap();
    assert_eq!((lines[0].1.place, line.key), (place, key));
}

#[test]
fn repeated_keys_keep_the_last_place_and_receipt_bytes() {
    let (store, _) = core_store::Store::open_in_memory();
    let mut ks = Keystore::in_memory();
    let key = ks.generate();
    let mut r = receipt(10, &ks.public(&key).unwrap());
    let stamp = Stamp {
        who: r.machine,
        when: r.at,
        basis: r.id.0,
        machine: r.machine,
    };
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
    assert_eq!(
        stored[1].1.body,
        postcard::to_allocvec(&line_of(&r, &lines[0])).unwrap()
    );
}
fn signer(ks: &mut Keystore) -> (KeyHandle, SignerKeys) {
    let key = ks.generate();
    (key, ks.signer_keys(&key).unwrap())
}

fn pins_for(pins: SignerKeys) -> TrustedPinDirectory {
    let mut dir = TrustedPinDirectory::default();
    dir.insert_machine_key(pins, 1, None);
    dir
}

fn stamp(r: &Receipt) -> Stamp {
    Stamp {
        who: r.machine,
        when: Moment(1),
        basis: r.machine,
        machine: r.machine,
    }
}

#[test]
fn a_new_receipt_is_signed_ed25519_and_ml_dsa_87_and_names_its_parts() {
    let mut ks = Keystore::in_memory();
    let (key, pins) = signer(&mut ks);
    let (other, others) = signer(&mut ks);
    let first = receipt(1, &pins.classical);
    let (signed, _) = sign_receipt(&first, &[], &ks, &key).unwrap();
    assert_eq!(
        signed.parts_named(),
        &[SignaturePart::Classical, SignaturePart::Lattice]
    );
    assert_eq!(
        verify_receipt(&first, &signed, &pins),
        SignatureVerdict::Dual(ML)
    );
    let changed = Receipt {
        end: ReceiptEnd::Refused,
        ..first.clone()
    };
    for (r, pinned) in [
        (&receipt(2, &pins.classical), &pins),
        (&changed, &pins),
        (&first, &others),
    ] {
        assert_eq!(
            verify_receipt(r, &signed, pinned),
            SignatureVerdict::Refused
        );
    }
    assert!(sign_receipt(&first, &[], &ks, &other).is_none());
    let r = receipt(1, &others.classical);
    let signature = ks
        .sign_for_use(
            &other,
            SignatureUse::Root,
            PURPOSE_RECEIPT_SIGNATURE,
            &head_bytes(&r),
        )
        .unwrap();
    let wrong_suite = ReceiptSignature {
        receipt: r.id,
        signer: others.classical,
        signature,
        lines: None,
        place_commitments: vec![],
    };
    assert_eq!(
        verify_receipt(&r, &wrong_suite, &others),
        SignatureVerdict::Refused
    );
    let (stored, _) = rows(
        &first,
        &[],
        &stamp(&first),
        &Register::<KindDecl>::empty("kinds"),
    );
    assert_eq!(stored[0].1.body, head_bytes(&first));
}

#[test]
fn an_old_ed25519_only_receipt_still_verifies_marked_legacy() {
    let mut ks = Keystore::in_memory();
    let (key, pins) = signer(&mut ks);
    let old = receipt(3, &pins.classical);
    let signature = ks
        .sign(&key, PURPOSE_RECEIPT_SIGNATURE, &head_bytes(&old))
        .unwrap();
    let signed = ReceiptSignature {
        receipt: old.id,
        signer: pins.classical,
        signature,
        lines: None,
        place_commitments: vec![],
    };
    let verdict = verify_receipt(&old, &signed, &pins);
    assert_eq!(verdict, SignatureVerdict::LegacyClassicalOnly);
    assert_eq!(signed.parts_named(), &[SignaturePart::Classical]);
    assert!(verdict.is_legacy() && !verdict.meets(core_secret::rule_of(SignatureUse::Receipt)));
    let (dual, _) = sign_receipt(&old, &[], &ks, &key).unwrap();
    assert_ne!(verdict, verify_receipt(&old, &dual, &pins));
}

#[test]
fn the_heads_place_learns_no_other_place_of_a_receipts_lines_and_each_place_opens_its_own() {
    let mut ks = Keystore::in_memory();
    let (key, pins) = signer(&mut ks);
    let r = receipt(5, &pins.classical);
    let facet = Id::of(
        Purpose::new("test.gate.receipt_signature"),
        &[b"hidden facet"],
    );
    let other = Place {
        facet: core_rows::scope::Axis::One(facet),
        ..r.place
    };
    let travelling = [
        test_line(r.id, r.place, b"here"),
        test_line(r.id, other, b"a guessed key"),
        test_line(r.id, other, b"another"),
    ];
    let rows = signature_rows(&r, &travelling, &ks, &key, &stamp(&r), &head_bytes(&r));
    let [(_, signature), first, second] = rows.as_slice() else {
        panic!("missing place opening")
    };
    assert_eq!(signature.place, r.place);
    let hidden = || travelling[1..].iter().map(|(_, line)| line);
    for bytes in [facet.to_stored(), lines_digest(hidden()).to_stored()] {
        assert!(!signature.body.windows(bytes.len()).any(|w| w == bytes));
    }
    let signed: ReceiptSignature = core_rows::form::decode(&signature.body).unwrap();
    assert_eq!(signed.place_commitments.len(), 2);
    let (_, row) = [first, second]
        .into_iter()
        .find(|(_, row)| row.place == other)
        .unwrap();
    let opening: PlaceOpening = core_rows::form::decode(&row.body).unwrap();
    let opens = |salt: &[u8; 32], place| {
        signed
            .place_commitments
            .contains(&place_commitment(salt, &r.id, &place, hidden()))
    };
    assert!(opens(&opening.salt, other));
    assert!(!opens(&[0; 32], other));
    assert!(!opens(&opening.salt, r.place));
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

const SUITES: [(DualSuite, u64); 2] = [(SLH, 1), (ML, 2)];

fn history() -> BatchPolicyHistory {
    BatchPolicyHistory::seed_only(1).with_epoch(BatchPolicyEpoch::with_suites(2, vec![ML]))
}

fn metadata(tag: &[u8], pins: &SignerKeys) -> BatchMetadata {
    BatchMetadata {
        vault: test_vault(tag),
        machine: core_machine::MachineId::of_key(&pins.classical).0,
        term_or_cut: 1,
        batch_seq: 1,
        suite: SLH,
        policy_revision: 1,
    }
}

type Lines = [(Place, ReceiptLine)];

fn input<'a>(
    receipt: &'a Receipt,
    payload: &[u8],
    travelling_lines: &'a Lines,
) -> BatchLeafInput<'a> {
    BatchLeafInput {
        logical_write_id: receipt.id.0,
        receipt,
        payload_commitment: payload_commitment(payload),
        travelling_lines,
    }
}

struct Write {
    receipt: Receipt,
    lines: Vec<(Place, ReceiptLine)>,
}

impl Write {
    fn new(at: u64, pins: &SignerKeys) -> Self {
        let receipt = receipt(at, &pins.classical);
        let lines = vec![test_line(
            receipt.id,
            receipt.place,
            format!("row-{at}").as_bytes(),
        )];
        Self { receipt, lines }
    }

    fn leaf(&self) -> BatchLeafInput<'_> {
        input(&self.receipt, &self.receipt.at.0.to_le_bytes(), &self.lines)
    }

    fn context<'a>(
        &'a self,
        history: &'a BatchPolicyHistory,
        meta: BatchMetadata,
    ) -> BatchVerifyContext<'a> {
        BatchVerifyContext {
            expected_vault: Some(meta.vault),
            expected_term_or_cut: Some(meta.term_or_cut),
            expected_payload_commitment: Some(payload_commitment(&self.receipt.at.0.to_le_bytes())),
            ..BatchVerifyContext::full_sight(history, &self.lines)
        }
    }
}

#[test]
fn batch_fixtures_1_2_3_17_and_duplicate_content_verify_across_both_suites_and_count_cached_calls()
{
    use core_secret::signing::{CachedSigningStats, MlDsa87ProviderId};
    let mut ks = Keystore::in_memory();
    ks.set_mldsa87_provider(MlDsa87ProviderId::FastPq);
    let (key, pins) = signer(&mut ks);
    let mut stats = CachedSigningStats {
        pq_derivations: 2,
        ..Default::default()
    };
    assert_eq!(ks.cached_signing_stats(&key), Some(stats));
    let history = history();
    for (suite, policy_revision) in SUITES {
        let base = BatchMetadata {
            suite,
            policy_revision,
            ..metadata(b"sizes", &pins)
        };
        let mut one_signature = || {
            match suite {
                SLH => stats.slhdsa_signs += 1,
                ML => stats.mldsa87_signs += 1,
            }
            assert_eq!(ks.cached_signing_stats(&key), Some(stats));
        };
        for (i, size) in [1, 2, 3, 17].into_iter().enumerate() {
            let batch_seq = i as u64 + 1;
            let meta = BatchMetadata { batch_seq, ..base };
            let writes: Vec<_> = (0..size)
                .map(|j| Write::new(100 * batch_seq + u64::from(j), &pins))
                .collect();
            let leaves: Vec<_> = writes.iter().map(Write::leaf).collect();
            let bundle =
                build_and_sign_receipt_batch(meta, &leaves, &ks, &key, Some(&pins)).unwrap();
            one_signature();

            let head = encode_batch_head(&bundle.signed_batch.head).unwrap();
            assert_eq!(head[0], RECEIPT_BATCH_FORMAT_V2);
            assert_eq!(decode_batch_head(&head).unwrap(), bundle.signed_batch.head);
            let bytes = encode_signed_batch(&bundle.signed_batch).unwrap();
            assert_eq!(bytes[0], RECEIPT_BATCH_FORMAT_V2);
            let batch = decode_signed_batch(&bytes).unwrap();
            assert_eq!(batch, bundle.signed_batch);
            for (idx, write) in (0..size).zip(&writes) {
                let proof = bundle.full_inclusion_proof(idx).unwrap();
                assert_eq!(
                    Some(proof.sibling_path.len()),
                    expected_sibling_count(idx, size)
                );
                let leaf_bytes = encode_batch_leaf(&proof.leaf).unwrap();
                assert_eq!(decode_batch_leaf(&leaf_bytes).unwrap(), proof.leaf);
                let wire = encode_inclusion_proof(&proof).unwrap();
                assert_eq!(decode_inclusion_proof(&wire).unwrap(), proof);
                let ctx = write.context(&history, meta);
                let attr = verify_batch_inclusion_with_provider(
                    MlDsa87ProviderId::RustCrypto,
                    &write.receipt,
                    &batch,
                    &proof,
                    Some(&pins),
                    &ctx,
                )
                .unwrap();
                assert_eq!(attr.suite, suite);
                assert_eq!(attr.policy_revision, policy_revision);
                assert_eq!(attr.leaf_index, idx);
                assert_eq!(attr.tree_size, size);
                assert_eq!(attr.logical_write_id, write.receipt.id.0);
                assert!(attr.all_places_here);
            }
        }

        let r = receipt(999, &pins.classical);
        let lines = [test_line(r.id, r.place, b"same-row")];
        let repeated = vec![input(&r, b"duplicate content", &lines); 3];
        // Fix both salts and signature randomness so identical inputs differ only by index.
        let bundle = build_and_sign_receipt_batch_from(
            BatchMetadata {
                batch_seq: 99,
                ..base
            },
            &repeated,
            &ks,
            &key,
            Some(&pins),
            |_, _| [0x33; 32],
            &mut |out| {
                out.fill(0x5a);
                Ok(())
            },
        )
        .unwrap();
        one_signature();
        assert_eq!(bundle.leaf_count(), 3);
        assert_eq!(
            bundle
                .leaves
                .iter()
                .map(merkle_leaf_digest)
                .collect::<BTreeSet<_>>()
                .len(),
            3
        );
        let ctx = BatchVerifyContext::full_sight(&history, &lines);
        let verify = |proof: &ReceiptInclusionProof| {
            verify_batch_inclusion(&r, &bundle.signed_batch, proof, Some(&pins), &ctx)
        };
        for idx in 0..3 {
            verify(&bundle.full_inclusion_proof(idx).unwrap()).unwrap();
        }
        let mut relabeled = bundle.full_inclusion_proof(0).unwrap();
        relabeled.leaf_index = 1;
        assert_eq!(verify(&relabeled), Err(Error::LeafIndexMismatch));
        relabeled.leaf.leaf_index = 1;
        assert_eq!(verify(&relabeled), Err(Error::MerkleRootMismatch));
    }
}

#[test]
fn batch_tampering_sibling_size_order_term_purpose_signer_and_either_sig_part_fails() {
    let mut ks = Keystore::in_memory();
    let (key, pins) = signer(&mut ks);
    let (other, others) = signer(&mut ks);
    let history = history();
    let writes = [10, 11, 12].map(|at| Write::new(at, &pins));
    let leaves: Vec<_> = writes.iter().map(Write::leaf).collect();
    let base = BatchMetadata {
        term_or_cut: 7,
        ..metadata(b"tamper", &pins)
    };
    assert_eq!(
        build_and_sign_receipt_batch(base, &leaves, &ks, &other, Some(&others)),
        Err(BatchBuildError::SignUnavailable(
            core_secret::signing::DualSignUnavailable::SignerMismatch
        ))
    );

    for (suite, policy_revision) in SUITES {
        let meta = BatchMetadata {
            suite,
            policy_revision,
            ..base
        };
        let bundle = build_and_sign_receipt_batch(meta, &leaves, &ks, &key, Some(&pins)).unwrap();
        let batch = &bundle.signed_batch;
        let proof = bundle.full_inclusion_proof(0).unwrap();
        let r = &writes[0].receipt;
        let ctx = writes[0].context(&history, meta);
        let check = |b: &SignedReceiptBatch, p: &ReceiptInclusionProof| {
            verify_batch_inclusion(r, b, p, Some(&pins), &ctx)
        };
        check(batch, &proof).unwrap();

        let wrong = Id::of(Purpose::new("test.gate.tamper"), &[b"wrong sib"]);
        let mut flip = proof.clone();
        flip.sibling_path[0] = wrong;
        let mut swap = proof.clone();
        swap.sibling_path.swap(0, 1);
        let mut short = proof.clone();
        short.sibling_path.pop();
        let mut long = proof.clone();
        long.sibling_path.push(wrong);
        for p in [flip, swap] {
            assert_eq!(check(batch, &p), Err(Error::MerkleRootMismatch));
        }
        for p in [short, long] {
            assert_eq!(check(batch, &p), Err(Error::SiblingShapeMismatch));
        }
        let mut size = proof.clone();
        size.tree_size = 4;
        assert_eq!(check(batch, &size), Err(Error::TreeSizeMismatch));
        let mut larger = batch.clone();
        larger.head.count = 4;
        larger.head.logical_write_ids.push(r.id.0);
        assert_eq!(check(&larger, &size), Err(Error::InvalidSignature));
        let mut reordered = batch.clone();
        reordered.head.logical_write_ids.swap(0, 1);
        assert_eq!(
            check(&reordered, &proof),
            Err(Error::LogicalWriteIdMismatch)
        );

        let changed = Receipt {
            end: ReceiptEnd::Refused,
            ..r.clone()
        };
        for (other, error) in [
            (&writes[1].receipt, Error::ReceiptIdMismatch),
            (&changed, Error::HeadDigestMismatch),
        ] {
            assert_eq!(
                verify_batch_inclusion(other, batch, &proof, Some(&pins), &ctx),
                Err(error)
            );
        }
        let mut term = batch.clone();
        term.head.term_or_cut = 8;
        let mut vault = batch.clone();
        vault.head.vault = test_vault(b"other-vault");
        let full = BatchVerifyContext::full_sight(&history, &writes[0].lines);
        for changed in [term, vault] {
            assert_eq!(
                verify_batch_inclusion(r, &changed, &proof, Some(&pins), &full),
                Err(Error::InvalidSignature)
            );
        }
        let mut seq = batch.clone();
        seq.head.batch_seq = 999;
        assert_eq!(check(&seq, &proof), Err(Error::InvalidSignature));
        assert_eq!(
            verify_batch_inclusion(r, batch, &proof, Some(&others), &ctx),
            Err(Error::SignerMismatch)
        );
        let mut signer = batch.clone();
        signer.signer = others.classical;
        assert_eq!(check(&signer, &proof), Err(Error::SignerMismatch));

        let root = batch_root_digest(&batch.head).to_stored();
        let purpose = PURPOSE_RECEIPT_BATCH_SIGNATURE;
        let classical = flip_classical_part(&batch.signature);
        let pq = flip_pq_part(&batch.signature);
        assert!(!core_secret::classical_part_verifies(
            &pins.classical,
            purpose,
            &root,
            &classical
        ));
        assert!(core_secret::classical_part_verifies(
            &pins.classical,
            purpose,
            &root,
            &pq
        ));
        let wrong_purpose = ks
            .sign_batch_root(&key, suite, Some(&pins), PURPOSE_RECEIPT_SIGNATURE, &root)
            .unwrap();
        let single = ks.sign(&key, purpose, &root).unwrap();
        for signature in [classical, pq, wrong_purpose, single] {
            let bad = SignedReceiptBatch {
                signature,
                ..batch.clone()
            };
            assert_eq!(check(&bad, &proof), Err(Error::InvalidSignature));
        }
    }
    assert_eq!(
        decode_stored_receipt_proof(&[]),
        Err(BatchCodecError::Empty)
    );
    for version in [0, 3, 99, 255] {
        assert_eq!(
            decode_stored_receipt_proof(&[version, 0]),
            Err(BatchCodecError::UnknownWireVersion(version))
        );
    }
}

#[test]
fn replica_sighted_on_one_place_verifies_own_write_and_rejects_bad_openings() {
    use core_rows::scope::{Axis, Window, level};
    use core_scope::Sight;
    use core_scope::reader::{Proved, reader_scope};
    let mut ks = Keystore::in_memory();
    let (key, pins) = signer(&mut ks);
    let meta = metadata(b"compartment", &pins);
    let history = BatchPolicyHistory::seed_only(1);
    let id = |label: &[u8]| Id::of(Purpose::new("test.gate.receipt_batch"), &[label]);
    let world = Place::whole_world(id(b"shared-world"));
    let facet = id(b"place-b-secret-facet");
    let a = Place {
        facet: Axis::One(id(b"place-a-facet")),
        ..world
    };
    let b = Place {
        facet: Axis::One(facet),
        ..world
    };
    let at_place = |at, place| Receipt {
        place,
        ..receipt(at, &pins.classical)
    };
    let (r0, r1, r2) = (at_place(20, a), at_place(21, b), at_place(22, a));
    let visible = [test_line(r0.id, a, b"replica-a-visible-key")];
    let hidden = [
        test_line(r0.id, b, b"secret-place-b-key-1"),
        test_line(r0.id, b, b"secret-place-b-value-marker"),
    ];
    let all = [visible.as_slice(), &hidden].concat();
    let other = [test_line(r1.id, b, b"other-leaf-place-b-secret")];
    let local = [test_line(r2.id, a, b"replica-a-only-key")];
    let inputs = [
        input(&r0, b"leaf-0", &all),
        input(&r1, b"leaf-1", &other),
        input(&r2, b"leaf-2", &local),
    ];
    let bundle = build_and_sign_receipt_batch(meta, &inputs, &ks, &key, Some(&pins)).unwrap();
    let batch = &bundle.signed_batch;

    let at = Moment(25);
    let reader = Reader::Value(reader_scope(
        id(b"replica-a"),
        at,
        Proved::Sights(&[Sight {
            place: a,
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }]),
    ));
    assert!(reader_admits_place(&reader, &a, at));
    assert!(!reader_admits_place(&reader, &b, at));
    let project = |i| {
        bundle
            .project_inclusion_proof_for_reader(i, &reader, at)
            .unwrap()
    };
    let projected = project(0);
    assert_eq!(projected.authorized_openings.len(), 1);
    assert_eq!(projected.authorized_openings[0].place, a);
    let secret = bundle
        .all_openings_for_leaf(0)
        .unwrap()
        .iter()
        .find(|o| o.place == b)
        .unwrap();
    let unsalted = lines_digest(hidden.iter().map(|(_, line)| line)).to_stored();
    for wire in [
        encode_inclusion_proof(&projected).unwrap(),
        encode_signed_batch(batch).unwrap(),
    ] {
        for bytes in [
            facet.to_stored().as_slice(),
            b"secret-place-b-key-1",
            b"secret-place-b-value-marker",
            &unsalted,
            &secret.opening.salt,
        ] {
            assert!(
                !wire.windows(bytes.len()).any(|w| w == bytes),
                "disclosed {bytes:?}"
            );
        }
    }

    let verify = |r: &Receipt, p: &ReceiptInclusionProof, lines: &Lines| {
        verify_batch_inclusion_for_reader(r, batch, p, Some(&pins), &history, &reader, at, lines)
    };
    let attr = verify(&r0, &projected, &visible).unwrap();
    assert_eq!(attr.opened_places, vec![a]);
    assert_eq!(attr.total_place_commitments, 2);
    assert!(!attr.all_places_here);
    assert!(verify(&r2, &project(2), &local).unwrap().all_places_here);
    let full = bundle.full_inclusion_proof(0).unwrap();
    assert_eq!(
        verify(&r0, &full, &visible),
        Err(Error::UnauthorizedOpening(b))
    );
    let allow = |p: &Place| *p == a;
    let erased = bundle
        .project_inclusion_proof_excluding_erased(0, allow, allow)
        .unwrap();
    assert!(erased.authorized_openings.is_empty());
    assert_eq!(
        verify(&r0, &erased, &visible),
        Err(Error::MissingOpeningForPlace(a))
    );
    let ctx = BatchVerifyContext {
        expected_vault: Some(meta.vault),
        opening_authorized: &allow,
        required_places: &[a],
        ..BatchVerifyContext::full_sight(&history, &[])
    };
    assert_eq!(
        verify_batch_inclusion(&r0, batch, &erased, Some(&pins), &ctx),
        Err(Error::MissingOpeningForPlace(a))
    );
    let changed = [test_line(r0.id, a, b"tampered-key")];
    assert_eq!(
        verify(&r0, &projected, &changed),
        Err(Error::OpeningCommitmentMismatch(a))
    );
}

fn direct(
    ks: &Keystore,
    key: &KeyHandle,
    r: &Receipt,
    lines: &Lines,
) -> (ReceiptSignature, Vec<AuthorizedPlaceOpening>) {
    let (signature, openings) = sign_receipt(r, lines, ks, key).unwrap();
    let authorized = openings
        .into_iter()
        .map(|(place, opening)| AuthorizedPlaceOpening { place, opening })
        .collect();
    (signature, authorized)
}

fn v1(signature: ReceiptSignature) -> Vec<u8> {
    let original = core_rows::form::encode(&signature).unwrap();
    let bytes = encode_stored_receipt_proof(&StoredReceiptProof::DirectV1(signature)).unwrap();
    assert_eq!(bytes, original);
    assert_eq!(
        wire_version_of_stored_proof(&bytes),
        Some(ReceiptWireVersion::DirectV1)
    );
    bytes
}

fn v2(record: ReceiptBatchProofRecord) -> Vec<u8> {
    let bytes = encode_stored_receipt_proof(&StoredReceiptProof::GroupBatchV2(record)).unwrap();
    assert_eq!(
        wire_version_of_stored_proof(&bytes),
        Some(ReceiptWireVersion::GroupBatchV2)
    );
    bytes
}

#[track_caller]
fn check_stored(
    r: &Receipt,
    bytes: &[u8],
    dir: &TrustedPinDirectory,
    ctx: &BatchVerifyContext<'_>,
    expected: Verdict,
) {
    let result = verify_stored_receipt_proof_bytes(r, bytes, dir, ctx);
    assert_eq!(result, expected);
    assert_eq!(
        judge_receipt_history_entry(r, ReceiptProofState::StoredBytes(bytes), dir, ctx),
        expected
    );
    assert_eq!(
        result.is_dual_verified(),
        matches!(
            expected,
            Verdict::DirectV1Dual { .. } | Verdict::BatchV2Dual { .. }
        )
    );
}

const DIRECT: Verdict = Verdict::DirectV1Dual {
    suite: ML,
    all_places_here: true,
};

#[test]
fn replay_across_key_rotation_mixed_history_wire_dispatch_and_policy_suite_overrides() {
    use PendingProofReason::*;
    use ReceiptProofState as State;
    use UnreceiptedReason::{ArrivalStaysLocal, PlainReadLeavesNothing};
    use Verdict::{IntentionallyUnreceipted, PendingUnproved};
    use core_decls::setting::{SetBy, Value};
    use core_gate_read::crypto_policy::{
        BATCH_SUITE_ED25519_MLDSA87, KEY_BATCH_RECEIPT_SUITE, judge_batch_suite_override,
    };
    use core_setting::{Caller, OwnerGrant};

    let non_owner = Caller {
        is_owner: false,
        owner_grants: &[],
    };
    let owner = Caller {
        is_owner: true,
        owner_grants: &[],
    };
    let grant = OwnerGrant {
        grant: Id::of(Purpose::new("test.gate.receipt_batch"), &[b"suite-grant"]),
        keys: vec![KEY_BATCH_RECEIPT_SUITE],
    };
    let granted = Caller {
        is_owner: false,
        owner_grants: &[grant],
    };
    let ml = Value::Text(BATCH_SUITE_ED25519_MLDSA87.into());
    let epochs = [
        (1, &Value::Absent, &non_owner, true, SLH),
        (2, &ml, &owner, true, ML),
        (3, &ml, &granted, true, ML),
        (4, &ml, &non_owner, false, SLH),
    ]
    .map(|(rev, value, who, allowed, suite)| {
        let policy = judge_batch_suite_override(value, SetBy::Risky, who, rev);
        assert_eq!(policy.is_authorized(), allowed);
        assert_eq!(policy.effective_suite(), suite);
        policy.policy_epoch()
    });
    let history = BatchPolicyHistory::from_epochs(epochs);
    let empty = BatchVerifyContext::full_sight(&history, &[]);
    let mut ks = Keystore::in_memory();
    let (old, first) = signer(&mut ks);
    let (key, current) = signer(&mut ks);
    let (other, unknown) = signer(&mut ks);
    let mut dir = TrustedPinDirectory::default();
    dir.insert_machine_key(first.clone(), 1, Some(1));
    dir.insert_machine_key(current.clone(), 2, None);

    let purpose = PURPOSE_RECEIPT_SIGNATURE;
    let lines = Some(commitments_digest(&[]));
    for (at, expected) in [(1, Verdict::LegacyClassicalOnly), (3, Verdict::Refused)] {
        let r = receipt(at, &first.classical);
        let bytes = signed_bytes(&r, lines);
        let signature = if at == 1 {
            ks.sign(&old, purpose, &bytes)
        } else {
            ks.sign_for_use(&old, SignatureUse::Root, purpose, &bytes)
        }
        .unwrap();
        let stored = v1(ReceiptSignature {
            receipt: r.id,
            signer: first.classical,
            signature,
            lines,
            place_commitments: vec![],
        });
        check_stored(&r, &stored, &dir, &empty, expected);
    }
    let r = receipt(2, &first.classical);
    let lines = [test_line(r.id, r.place, b"v1-row")];
    let (signature, openings) = direct(&ks, &old, &r, &lines);
    let ctx = BatchVerifyContext {
        v1_place_openings: &openings,
        ..BatchVerifyContext::full_sight(&history, &lines)
    };
    check_stored(&r, &v1(signature), &dir, &ctx, DIRECT);

    let meta = |pins: &SignerKeys| metadata(b"rotation-mixed", pins);
    let term1 = meta(&first);
    let term2 = BatchMetadata {
        term_or_cut: 2,
        suite: ML,
        policy_revision: 2,
        ..meta(&current)
    };
    let sign =
        |key: &KeyHandle, pins: &SignerKeys, meta: BatchMetadata, leaf: BatchLeafInput<'_>| {
            build_and_sign_receipt_batch(meta, &[leaf], &ks, key, Some(pins)).unwrap()
        };
    let replay = |at, key: &KeyHandle, pins: &SignerKeys, meta: BatchMetadata, payload: &[u8]| {
        let r = receipt(at, &pins.classical);
        let lines = [test_line(r.id, r.place, payload)];
        let bundle = sign(key, pins, meta, input(&r, payload, &lines));
        let bytes = v2(bundle.project_proof_record(0, |_| true).unwrap());
        let ctx = BatchVerifyContext::full_sight(&history, &lines);
        let expected = Verdict::BatchV2Dual {
            suite: meta.suite,
            policy_revision: meta.policy_revision,
            all_places_here: true,
        };
        check_stored(&r, &bytes, &dir, &ctx, expected);
        (r, bundle.signed_batch)
    };
    replay(4, &old, &first, term1, b"t1");
    let (r, batch) = replay(5, &key, &current, term2, b"t2");

    let unauthorized = BatchMetadata {
        batch_seq: 2,
        policy_revision: 4,
        ..term2
    };
    let fallback = BatchMetadata {
        batch_seq: 20,
        suite: SLH,
        ..unauthorized
    };
    let retired = BatchMetadata {
        machine: term1.machine,
        batch_seq: 3,
        ..term2
    };
    for (at, key, pins, meta, expected) in [
        (
            6,
            &key,
            &current,
            unauthorized,
            Err(Error::PolicyEpochNotAllowed),
        ),
        (60, &key, &current, fallback, Ok((SLH, 4))),
        (7, &old, &first, retired, Err(Error::TermOutOfKeyWindow)),
    ] {
        let entry = receipt(at, &pins.classical);
        let bundle = sign(key, pins, meta, input(&entry, &at.to_le_bytes(), &[]));
        let proof = bundle.full_inclusion_proof(0).unwrap();
        let verdict = verify_batch_inclusion_with_directory(
            &entry,
            &bundle.signed_batch,
            &proof,
            &dir,
            &empty,
        );
        assert_eq!(
            verdict.map(|attr| (attr.suite, attr.policy_revision)),
            expected
        );
    }

    let arrival = Receipt {
        end: ReceiptEnd::Received,
        ..receipt(8, &current.classical)
    };
    let pending = State::Pending(AwaitingBatchSeal);
    for (entry, state, expected) in [
        (
            &arrival,
            pending,
            IntentionallyUnreceipted(ArrivalStaysLocal),
        ),
        (
            &r,
            State::IntentionallyUnreceipted(PlainReadLeavesNothing),
            IntentionallyUnreceipted(PlainReadLeavesNothing),
        ),
        (&r, pending, PendingUnproved(AwaitingBatchSeal)),
        (
            &r,
            State::DetachedV2 {
                batch: None,
                proof: None,
            },
            PendingUnproved(MissingBatchHead),
        ),
        (
            &r,
            State::DetachedV2 {
                batch: Some(&batch),
                proof: None,
            },
            PendingUnproved(MissingInclusionProof),
        ),
    ] {
        let judged = judge_receipt_history_entry(entry, state, &dir, &empty);
        assert_eq!(judged, expected);
        assert!(!judged.is_dual_verified());
    }
    let r = receipt(9, &unknown.classical);
    let bundle = sign(
        &other,
        &unknown,
        meta(&unknown),
        input(&r, b"unpinned", &[]),
    );
    let proof = bundle.full_inclusion_proof(0).unwrap();
    let detached = State::DetachedV2 {
        batch: Some(&bundle.signed_batch),
        proof: Some(&proof),
    };
    let partial = pins_for(SignerKeys {
        hash_based: None,
        ..unknown.clone()
    });
    for (directory, reason) in [
        (&dir, MissingTrustedPin),
        (&partial, MissingRequiredSuitePin(SLH)),
    ] {
        assert_eq!(
            judge_receipt_history_entry(&r, detached, directory, &empty),
            PendingUnproved(reason)
        );
    }
}

#[test]
fn p18_hold_v1_none_lines_refused_and_never_fabricates_dual_verified() {
    let mut ks = Keystore::in_memory();
    let (key, pins) = signer(&mut ks);
    let dir = pins_for(pins.clone());
    let classical = pins_for(SignerKeys::classical_only(pins.classical));
    let history = BatchPolicyHistory::seed_only(1);
    let r = receipt(101, &pins.classical);
    let clean = BatchVerifyContext::full_sight(&history, &[]);
    let tampered = [test_line(r.id, r.place, b"tampered-line")];
    let opening = PlaceOpening {
        receipt: receipt(102, &pins.classical).id,
        salt: [0x55; 32],
    };
    let hostile = BatchVerifyContext {
        opening_authorized: &|_| false,
        required_places: &[r.place],
        v1_place_openings: &[AuthorizedPlaceOpening {
            place: r.place,
            opening,
        }],
        ..BatchVerifyContext::full_sight(&history, &tampered)
    };
    let bytes = head_bytes(&r);
    let purpose = PURPOSE_RECEIPT_SIGNATURE;
    let dual = ks
        .sign_for_use(&key, SignatureUse::Receipt, purpose, &bytes)
        .unwrap();
    let legacy = ks.sign(&key, purpose, &bytes).unwrap();
    let bogus = Id::of(Purpose::new("test.gate.p18_hold"), &[b"bogus-commitment"]);
    for (signature, place_commitments, head) in [
        (dual.clone(), vec![], SignatureVerdict::Dual(ML)),
        (dual, vec![bogus], SignatureVerdict::Dual(ML)),
        (legacy, vec![], SignatureVerdict::LegacyClassicalOnly),
    ] {
        let sig = ReceiptSignature {
            receipt: r.id,
            signer: pins.classical,
            signature,
            lines: None,
            place_commitments,
        };
        assert_eq!(verify_receipt(&r, &sig, &pins), head);
        let stored = v1(sig);
        for (directory, ctx) in [(&dir, &clean), (&dir, &hostile), (&classical, &clean)] {
            check_stored(&r, &stored, directory, ctx, Verdict::Refused);
        }
    }
    let lines = [test_line(r.id, r.place, b"valid-line")];
    let (sig, openings) = direct(&ks, &key, &r, &lines);
    let ctx = BatchVerifyContext {
        v1_place_openings: &openings,
        ..BatchVerifyContext::full_sight(&history, &lines)
    };
    check_stored(&r, &v1(sig), &dir, &ctx, DIRECT);
}

#[test]
fn p18_hold_tampered_signer_returns_signer_mismatch_and_refused_through_directory() {
    let mut ks = Keystore::in_memory();
    let (key, pins) = signer(&mut ks);
    let (_, other) = signer(&mut ks);
    let (untrusted, unknown) = signer(&mut ks);
    let meta = metadata(b"p18-hold-tampered-signer", &pins);
    let history = BatchPolicyHistory::seed_only(1);
    let dir = pins_for(pins.clone());
    let empty = TrustedPinDirectory::default();
    let mut mismatched = TrustedPinDirectory::default();
    mismatched.insert(PinnedKeyRecord {
        machine: meta.machine,
        keys: other.clone(),
        from_term: 1,
        until_term: None,
    });

    let batch_receipt = receipt(201, &pins.classical);
    let batch_lines = [test_line(
        batch_receipt.id,
        batch_receipt.place,
        b"v2-signer-test",
    )];
    let batch_ctx = BatchVerifyContext::full_sight(&history, &batch_lines);
    let leaf = input(&batch_receipt, b"v2-signer", &batch_lines);
    let bundle = build_and_sign_receipt_batch(meta, &[leaf], &ks, &key, Some(&pins)).unwrap();
    let record = bundle.project_proof_record(0, |_| true).unwrap();
    assert_eq!(record.proof, bundle.full_inclusion_proof(0).unwrap());
    let mut changed = record.clone();
    changed.batch.signer = other.classical;
    let verify = |record: &ReceiptBatchProofRecord, dir: &TrustedPinDirectory| {
        verify_batch_inclusion_with_directory(
            &batch_receipt,
            &record.batch,
            &record.proof,
            dir,
            &batch_ctx,
        )
    };
    let r = receipt(202, &pins.classical);
    let lines = [test_line(r.id, r.place, b"v1-signer-test")];
    let (signature, openings) = direct(&ks, &key, &r, &lines);
    let ctx = BatchVerifyContext {
        v1_place_openings: &openings,
        ..BatchVerifyContext::full_sight(&history, &lines)
    };
    let wrong = ReceiptSignature {
        signer: other.classical,
        ..signature.clone()
    };

    for (directory, v1_sig, v2_record) in [
        (&dir, &wrong, &changed),
        (&empty, &wrong, &changed),
        (&mismatched, &signature, &record),
    ] {
        assert_eq!(verify(v2_record, directory), Err(Error::SignerMismatch));
        check_stored(&r, &v1(v1_sig.clone()), directory, &ctx, Verdict::Refused);
        check_stored(
            &batch_receipt,
            &v2(v2_record.clone()),
            directory,
            &batch_ctx,
            Verdict::Refused,
        );
        let detached = ReceiptProofState::DetachedV2 {
            batch: Some(&v2_record.batch),
            proof: Some(&v2_record.proof),
        };
        assert_eq!(
            judge_receipt_history_entry(&batch_receipt, detached, directory, &batch_ctx),
            Verdict::Refused
        );
    }
    let pending = Verdict::PendingUnproved(PendingProofReason::MissingTrustedPin);
    let r = receipt(203, &unknown.classical);
    let (sig, _) = direct(&ks, &untrusted, &r, &[]);
    check_stored(
        &r,
        &v1(sig),
        &dir,
        &BatchVerifyContext::full_sight(&history, &[]),
        pending,
    );
    assert_eq!(verify(&record, &empty), Err(Error::MissingTrustedPin));
    check_stored(&batch_receipt, &v2(record), &empty, &batch_ctx, pending);
}
