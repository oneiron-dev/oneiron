//! The declaration, and the pack's rules on values: what a narrowing may do against a ceiling, an epoch's order,
//! the terms an offer keeps, and the two halves of the gate's sentence 6 that no row can prove before a delivery
//! exists. Grant's own fold of a pact is not reachable from a pack's contract and its moves are filled only by
//! signed acts, so these properties hold the pack's functions to the fold's stated rule, not to its code.

use crate::declaration;
use crate::delivery_ledger::{Delivery, peer_delete_admitted};
use crate::diverged_copy_ask::{
    DIVERGED_COPY_PRODUCER, OpenAsk, ask_event, ask_event_typed, copy_of_ask_event,
    parse_ask_event_typed, settled_asks, settled_asks_for_producer,
};
use crate::guest_envelope::{
    CHUNK_MAX_BYTES, ChunkStreamVerifier, ENVELOPE_MAX_BYTES, ENVELOPE_V2_VERSION, EnvelopeBody,
    EnvelopeHeaderV2, HEADER_MAX_BYTES, SIGNATURE_ALGORITHM_MAX_BYTES, SIGNATURE_BYTES_MAX,
    SIGNATURE_PARTS_MAX, SIGNING_DOMAIN_V2, SignaturePart, SignedEnvelope, SignedHeaderV2,
    compute_chunks_merkle_root, decode_and_check_header_v2, decode_envelope, encode_body,
    encode_envelope, encode_header_v2, encode_signed_header_v2, signing_bytes_v2,
};
use crate::inquiry_edge::{
    JoinRecord, JoinRetryProof, JoinStep, RecordedAnswer, answer_for_records, join_step_verified,
};
use crate::key_succession::{
    CompromiseRevocation, DeviceCert, KeySuccessionChain, KeySuccessionLink, MAX_SUCCESSION_HOPS,
    SuccessionError, VerifyKey, WitnessAttestation, device_cert_signing_bytes, link_signing_bytes,
    pop_signing_bytes, witness_signing_bytes,
};
use crate::pact_terms::{
    CeilingIndex, TermsFault, check_narrow, check_rescope, check_terms, covered, offer_id,
};
use crate::received_place::{
    ForeignClaimAdmission, PactPlaces, StaleMark, StaleReason, admit_foreign_claim, marks_due,
    reads_stale_in_snapshot,
};
use crate::unsend::{Arrival, Choice, DeliveryState, ReplySetting, check_answer, land_reply};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{GuestPower, PactParty, PactShare, PactState, PactTerms};
use core_pack_api::rows::scope::{Axis, Place};
use proptest::prelude::*;
use std::collections::BTreeSet;

const TEST: Purpose = Purpose::new("fed.unit_test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

/// A place of one of three facets, whole or at one of two projects of it: a project's place is inside its facet's.
fn place(facet: u8, project: Option<u8>) -> Place {
    let project = project.map_or(Axis::Whole, |p| Axis::One(id(&format!("project-{p}"))));
    Place {
        world: id("world"),
        facet: Axis::One(id(&format!("facet-{facet}"))),
        relationship: Axis::Whole,
        project,
    }
}

fn party(name: &str) -> PactParty {
    PactParty {
        vault: id(name),
        key: Vec::new(),
    }
}

fn terms_of(epoch: u64, a: BTreeSet<PactShare>, b: BTreeSet<PactShare>) -> PactTerms {
    PactTerms::new(
        id("opening"),
        epoch,
        (party("vault-a"), a),
        (party("vault-b"), b),
    )
}

fn powers() -> impl Strategy<Value = BTreeSet<GuestPower>> {
    prop_oneof![
        Just([GuestPower::Read].into()),
        Just([GuestPower::Propose].into()),
        Just([GuestPower::Read, GuestPower::Propose].into())
    ]
}

fn share() -> impl Strategy<Value = PactShare> {
    (0u8..3, proptest::option::of(0u8..2), powers()).prop_map(|(facet, project, powers)| {
        PactShare {
            place: place(facet, project),
            powers,
        }
    })
}

fn side() -> impl Strategy<Value = BTreeSet<PactShare>> {
    proptest::collection::btree_set(share(), 0..5)
}

/// A share that asks no more than `of`: the same place or a project inside it, and some of its powers.
fn narrower(of: &PactShare, deeper: bool, one_power: bool) -> PactShare {
    let mut place = of.place;
    if deeper && place.project == Axis::Whole {
        place.project = Axis::One(id("project-0"));
    }
    let powers = if one_power {
        of.powers.iter().take(1).copied().collect()
    } else {
        of.powers.clone()
    };
    PactShare { place, powers }
}

proptest! {
    /// Old FIX 7933: a narrowing is free within the signed ceiling. Dropping shares, going deeper into a shared
    /// place and dropping powers never leaves the ceiling, on either side.
    #[test]
    fn a_narrowing_that_drops_shares_goes_deeper_or_drops_powers_stays_within_the_ceiling(a in side(), b in side(), keep in proptest::collection::vec(any::<(bool, bool, bool)>(), 10)) {
        let ceiling = terms_of(1, a.clone(), b.clone());
        let pick = |from: &BTreeSet<PactShare>, offset: usize| -> BTreeSet<PactShare> {
            from.iter().enumerate().filter(|(i, _)| keep[i + offset].0).map(|(i, s)| narrower(s, keep[i + offset].1, keep[i + offset].2)).collect()
        };
        let narrowed = terms_of(1, pick(&a, 0), pick(&b, 5));
        prop_assert_eq!(check_narrow(&narrowed, &ceiling), Ok(()));
        prop_assert_eq!(check_narrow(&ceiling, &ceiling), Ok(()));
    }

    /// A narrowing never widens: one share more at a place no side of the ceiling holds is refused on either side,
    /// whatever its powers (the strategy's ceilings sit at facets 0 to 2; this place is of another facet, so the
    /// expected answer needs no call of the rule under test).
    #[test]
    fn a_share_at_a_place_the_ceiling_does_not_hold_is_no_narrowing(a in side(), b in side(), powers in powers(), project in proptest::option::of(0u8..2)) {
        let ceiling = terms_of(1, a.clone(), b.clone());
        let outside = PactShare { place: place(7, project), powers };
        let with = |side: &BTreeSet<PactShare>| side.iter().cloned().chain([outside.clone()]).collect::<BTreeSet<_>>();
        prop_assert!(check_narrow(&terms_of(1, with(&a), b.clone()), &ceiling).is_err());
        prop_assert!(check_narrow(&terms_of(1, a.clone(), with(&b)), &ceiling).is_err());
    }

    /// A narrowing names the signed terms' own pact, epoch and parties: the same shares under another epoch or
    /// opening are not a narrowing of these terms.
    #[test]
    fn the_same_shares_under_another_epoch_or_opening_are_no_narrowing(a in side(), b in side(), epoch in 2u64..9) {
        let ceiling = terms_of(1, a.clone(), b.clone());
        prop_assert!(check_narrow(&terms_of(epoch, a.clone(), b.clone()), &ceiling).is_err());
        let other = PactTerms { opening: id("another opening"), ..ceiling.clone() };
        prop_assert!(check_narrow(&other, &ceiling).is_err());
    }

    /// An epoch's order: a widening is prepared for the next epoch and no other, and an ended pact takes none.
    #[test]
    fn a_rescope_is_for_the_next_epoch_only_and_never_for_an_ended_pact(current in prop_oneof![0u64..5, Just(u64::MAX)], offered in prop_oneof![0u64..7, Just(u64::MAX)]) {
        for state in [PactState::Offered, PactState::Live, PactState::Suspended] {
            prop_assert_eq!(check_rescope(state, current, offered).is_ok(), current.checked_add(1) == Some(offered));
        }
        for ended in [PactState::Disconnected, PactState::Dissolved] {
            prop_assert!(check_rescope(ended, current, offered).is_err());
        }
    }

    /// The same terms are the same offer and the same pact, whichever party writes them first; terms that hold
    /// are kept; an epoch of 0, a vault with itself and a base place are not (old FIX 3016).
    #[test]
    fn terms_are_one_offer_whoever_writes_them_and_are_kept_only_when_they_hold(a in side(), b in side(), epoch in 1u64..9) {
        let ours = terms_of(epoch, a.clone(), b.clone());
        let theirs = PactTerms::new(id("opening"), epoch, (party("vault-b"), b.clone()), (party("vault-a"), a.clone()));
        prop_assert_eq!(offer_id(&ours), offer_id(&theirs));
        prop_assert_eq!(ours.pact_id(), theirs.pact_id());
        prop_assert_eq!(check_terms(&ours), Ok(()));
        prop_assert!(matches!(check_terms(&terms_of(0, a.clone(), b.clone())), Err(TermsFault::Malformed(_))));
        let alone = PactTerms { parties: [party("vault-a"), party("vault-a")], ..ours.clone() };
        prop_assert!(matches!(check_terms(&alone), Err(TermsFault::Malformed(_))));
        let mut base = a.clone();
        base.insert(PactShare { place: Place::whole_world(id("world")), powers: [GuestPower::Read].into() });
        prop_assert!(matches!(check_terms(&terms_of(epoch, base, b)), Err(TermsFault::Malformed(_))));
    }

    /// Indexed lattice lookup matches reference scan over arbitrary 4-axis places and power sets.
    #[test]
    fn ceiling_index_matches_reference_covered_across_all_four_axes(
        ceiling in proptest::collection::btree_set(four_axis_share(), 0..16),
        queries in proptest::collection::vec(four_axis_share(), 1..16),
    ) {
        let index = CeilingIndex::from_shares(&ceiling);
        for query in &queries {
            prop_assert_eq!(index.covers(query), covered(query, &ceiling));
        }
    }

    /// `marks_due` is strictly permutation-invariant over arbitrary pact slices and place orders.
    #[test]
    fn marks_due_is_invariant_under_arbitrary_pact_permutations(
        pacts in proptest::collection::vec(arb_pact_places(), 0..8),
        marked in proptest::collection::btree_set(0u8..8, 0..4),
        seed in any::<u64>(),
    ) {
        let baseline = marks_due(&pacts, &marked);
        let mut permuted = pacts;
        let mut state = seed;
        for i in (1..permuted.len()).rev() {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let j = (state as usize) % (i + 1);
            permuted.swap(i, j);
        }
        for pact in &mut permuted {
            pact.places.reverse();
        }
        prop_assert_eq!(marks_due(&permuted, &marked), baseline);
    }

    /// Producer-fenced ask identities round-trip losslessly for arbitrary `copy` strings
    /// (including `:` and `|`) and never collide across distinct `(producer, copy, owner)` tuples.
    #[test]
    fn diverged_copy_typed_ask_event_roundtrips_without_collision(
        p1 in "[a-z][a-z0-9._-]{0,15}",
        p2 in "[a-z][a-z0-9._-]{0,15}",
        c1 in "[a-z0-9:|/_-]{0,24}",
        c2 in "[a-z0-9:|/_-]{0,24}",
        o1 in "[a-z0-9:|_-]{1,16}",
        o2 in "[a-z0-9:|_-]{1,16}",
    ) {
        let ev1 = ask_event_typed(&p1, &c1, &o1);
        let ev2 = ask_event_typed(&p2, &c2, &o2);
        prop_assert_eq!(parse_ask_event_typed(&ev1), Some((p1.as_str(), c1.as_str(), o1.as_str())));
        prop_assert_eq!(parse_ask_event_typed(&ev2), Some((p2.as_str(), c2.as_str(), o2.as_str())));
        if (p1, c1, o1) != (p2, c2, o2) {
            prop_assert_ne!(ev1, ev2);
        }
    }

    /// Streaming BLAKE3 Merkle verification matches `compute_chunks_merkle_root` and rejects
    /// any single-bit mutation across arbitrary chunk payloads.
    #[test]
    fn envelope_v2_merkle_root_detects_single_bit_mutation(
        chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..64), 1..8),
        target_chunk in any::<prop::sample::Index>(),
        target_byte in any::<prop::sample::Index>(),
        bit in 0u8..8,
    ) {
        let slices: Vec<&[u8]> = chunks.iter().map(Vec::as_slice).collect();
        let root = compute_chunks_merkle_root(&slices);
        let mut mutated = chunks.clone();
        let ci = target_chunk.index(mutated.len());
        let bi = target_byte.index(mutated[ci].len());
        mutated[ci][bi] ^= 1u8 << bit;
        let mutated_slices: Vec<&[u8]> = mutated.iter().map(Vec::as_slice).collect();
        prop_assert_ne!(compute_chunks_merkle_root(&mutated_slices), root);

        // Single-chunk payloads also verify end-to-end through ChunkStreamVerifier.
        let single_root = compute_chunks_merkle_root(&[chunks[0].as_slice()]);
        let header = EnvelopeHeaderV2 {
            version: ENVELOPE_V2_VERSION,
            pact: [1; 32],
            pact_epoch: 1,
            sender_vault: [2; 32],
            sender_key_epoch: 1,
            sender_seq: 1,
            recipient_id: [3; 32],
            selector_digest: [4; 32],
            place_id: [5; 32],
            payload_len: chunks[0].len() as u64,
            chunk_count: 1,
            payload_merkle_root: single_root,
        };
        let mut verifier = ChunkStreamVerifier::new(&header).unwrap();
        verifier.push_chunk(&chunks[0]).unwrap();
        prop_assert_eq!(verifier.finish(), Ok(()));
    }

    /// Compromise revocation forces zero grace (`grace_until_ms == effective_at_ms`) for all
    /// claimed grace windows and query timestamps.
    #[test]
    fn key_succession_compromise_forces_zero_grace_across_timestamps(
        effective_at_ms in 1u64..100_000,
        claimed_grace_until_ms in 0u64..200_000,
        query_ms in 0u64..200_000,
    ) {
        let vault_id = [0x42; 32];
        let witness_id = [0x99; 32];
        let k1 = b"vault-key-epoch-1".to_vec();
        let k2 = b"vault-key-epoch-2".to_vec();
        let mut link = KeySuccessionLink {
            vault_id,
            from_epoch: 1,
            to_epoch: 2,
            from_public_key: k1.clone(),
            to_public_key: k2.clone(),
            effective_at_ms,
            grace_until_ms: claimed_grace_until_ms,
            old_key_sig: None,
            new_key_pop_sig: Vec::new(),
            revocation: Some(CompromiseRevocation {
                reason: "device stolen".into(),
                required_quorum: 1,
                witness_attestations: Vec::new(),
            }),
        };
        let pop_msg = pop_signing_bytes(&link).unwrap();
        link.new_key_pop_sig = test_key_sig(&k2, &pop_msg);
        let witness_msg = witness_signing_bytes(&link, &witness_id).unwrap();
        link.revocation
            .as_mut()
            .unwrap()
            .witness_attestations
            .push(WitnessAttestation {
                witness_id,
                signature: test_witness_sig(&witness_id, &witness_msg),
            });

        let chain = KeySuccessionChain::verify(
            vault_id,
            1,
            k1.clone(),
            1,
            &[link],
            test_succession_verifier,
        )
        .unwrap();
        let superseded = chain.epoch_record(1).unwrap().superseded.unwrap();
        prop_assert!(superseded.compromised);
        prop_assert_eq!(superseded.grace_until_ms, effective_at_ms);

        let res = chain.verify_historical_delivery_key(1, query_ms);
        if query_ms < effective_at_ms {
            prop_assert_eq!(res, Ok(k1.as_slice()));
        } else {
            prop_assert_eq!(res, Err(SuccessionError::KeyRevoked));
        }
    }

    /// Witness-only compromise revocation succeeds if and only if verifier policy is non-zero,
    /// the wire quorum does not downgrade below policy, the wire quorum matches the signed
    /// transcript quorum, and enough distinct valid witnesses signed it.
    #[test]
    fn key_succession_witness_quorum_enforces_policy_floor_and_transcript_binding(
        policy_min in 0u16..=5,
        wire_required in 0u16..=5,
        signed_quorum in 1u16..=5,
        valid_count in 0usize..=5,
    ) {
        let vault_id = [0x43; 32];
        let k1 = b"vault-key-epoch-1".to_vec();
        let k2 = b"vault-key-epoch-2".to_vec();
        let mut link = KeySuccessionLink {
            vault_id,
            from_epoch: 1,
            to_epoch: 2,
            from_public_key: k1.clone(),
            to_public_key: k2.clone(),
            effective_at_ms: 1_000,
            grace_until_ms: 5_000,
            old_key_sig: None,
            new_key_pop_sig: Vec::new(),
            revocation: Some(CompromiseRevocation {
                reason: "compromised".into(),
                required_quorum: signed_quorum,
                witness_attestations: Vec::new(),
            }),
        };
        let pop_msg = pop_signing_bytes(&link).unwrap();
        link.new_key_pop_sig = test_key_sig(&k2, &pop_msg);
        let atts: Vec<WitnessAttestation> = (0..valid_count)
            .map(|i| {
                let wid = [i as u8 + 1; 32];
                let wmsg = witness_signing_bytes(&link, &wid).unwrap();
                WitnessAttestation {
                    witness_id: wid,
                    signature: test_witness_sig(&wid, &wmsg),
                }
            })
            .collect();
        let rev = link.revocation.as_mut().unwrap();
        rev.witness_attestations = atts;
        rev.required_quorum = wire_required;

        let result = KeySuccessionChain::verify(
            vault_id,
            1,
            k1,
            policy_min,
            &[link],
            test_succession_verifier,
        );
        let expected_ok = policy_min > 0
            && wire_required >= policy_min
            && wire_required == signed_quorum
            && valid_count >= usize::from(wire_required.max(policy_min));
        if expected_ok {
            prop_assert!(result.is_ok());
        } else {
            prop_assert_eq!(result, Err(SuccessionError::InsufficientWitnessQuorum));
        }
    }
}

fn axis_opt(tag: &'static str) -> impl Strategy<Value = Axis> {
    proptest::option::of(0u8..3).prop_map(move |v| match v {
        None => Axis::Whole,
        Some(n) => Axis::One(id(&format!("{tag}-{n}"))),
    })
}

fn four_axis_share() -> impl Strategy<Value = PactShare> {
    let power_set = prop_oneof![
        Just(BTreeSet::new()),
        Just([GuestPower::Read].into()),
        Just([GuestPower::Propose].into()),
        Just([GuestPower::Read, GuestPower::Propose].into()),
    ];
    (
        0u8..2,
        axis_opt("f"),
        axis_opt("r"),
        axis_opt("p"),
        power_set,
    )
        .prop_map(|(w, facet, relationship, project, powers)| PactShare {
            place: Place {
                world: id(&format!("w-{w}")),
                facet,
                relationship,
                project,
            },
            powers,
        })
}

fn arb_pact_places() -> impl Strategy<Value = PactPlaces<u8>> {
    let state = prop_oneof![
        Just(PactState::Offered),
        Just(PactState::Live),
        Just(PactState::Suspended),
        Just(PactState::Disconnected),
        Just(PactState::Dissolved),
    ];
    (state, 0u64..5, proptest::collection::vec(0u8..8, 0..6)).prop_map(
        |(state, last_epoch, places)| PactPlaces {
            state,
            last_epoch,
            places,
        },
    )
}

fn all_permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..items.len() {
        let mut rest = items.to_vec();
        let head = rest.remove(i);
        for mut tail in all_permutations(&rest) {
            tail.insert(0, head.clone());
            out.push(tail);
        }
    }
    out
}

#[test]
fn received_place_marks_due_is_permutation_invariant_and_envelope_bounds_signatures() {
    // 1. Split-brain order-independent StaleMark across ALL 4! = 24 permutations.
    let pacts = vec![
        PactPlaces {
            state: PactState::Live,
            last_epoch: 1,
            places: vec![1, 2, 3],
        },
        PactPlaces {
            state: PactState::Dissolved,
            last_epoch: 3,
            places: vec![2, 3, 4],
        },
        PactPlaces {
            state: PactState::Disconnected,
            last_epoch: 3,
            places: vec![3, 4, 5],
        },
        PactPlaces {
            state: PactState::Dissolved,
            last_epoch: 7,
            places: vec![5, 6],
        },
    ];
    let marked: BTreeSet<u8> = [6].into();
    let expected = vec![
        (
            2,
            StaleMark {
                reason: StaleReason::Dissolved,
                epoch: 3,
            },
        ),
        (
            3,
            StaleMark {
                reason: StaleReason::Disconnected,
                epoch: 3,
            },
        ),
        (
            4,
            StaleMark {
                reason: StaleReason::Disconnected,
                epoch: 3,
            },
        ),
        (
            5,
            StaleMark {
                reason: StaleReason::Disconnected,
                epoch: 3,
            },
        ),
    ];

    let perms = all_permutations(&pacts);
    assert_eq!(perms.len(), 24);
    for mut perm in perms {
        assert_eq!(marks_due(&perm, &marked), expected);
        for pact in &mut perm {
            pact.places.reverse();
        }
        assert_eq!(marks_due(&perm, &marked), expected);
    }

    // 2. Bounded signature metadata and zero-allocation canonical check in guest_envelope.
    let body = EnvelopeBody {
        version: 1,
        pact: [1; 32],
        recipient: "g".into(),
        selector: vec![],
        place: "p".into(),
        update: vec![],
    };
    let canon_body = encode_body(&body).expect("canonical body");

    // Boundary valid case: algorithm len == 32, bytes len == 4_096, and distinct multi-part algos.
    let max_part = SignaturePart {
        algorithm: "a".repeat(SIGNATURE_ALGORITHM_MAX_BYTES),
        bytes: vec![0x5a; SIGNATURE_BYTES_MAX],
    };
    let second_part = SignaturePart {
        algorithm: "b".into(),
        bytes: vec![1],
    };
    let valid_env = SignedEnvelope {
        body: canon_body.clone(),
        signature: vec![max_part.clone(), second_part],
    };
    let valid_wire =
        encode_envelope(&valid_env).expect("max-bounded distinct signature parts pass");
    assert_eq!(decode_envelope(&valid_wire), Ok((valid_env, body.clone())));

    // Both encode_envelope and raw-wire decode_envelope must reject invalid signature parts.
    let assert_rejected = |sig: Vec<SignaturePart>, label: &str| {
        let bad = SignedEnvelope {
            body: canon_body.clone(),
            signature: sig,
        };
        assert!(
            encode_envelope(&bad).is_err(),
            "encode_envelope must reject {label}"
        );
        let raw = postcard::to_allocvec(&bad).expect("raw postcard");
        assert!(
            decode_envelope(&raw).is_err(),
            "decode_envelope must reject {label}"
        );
    };

    assert_rejected(
        vec![SignaturePart {
            algorithm: String::new(),
            bytes: vec![1],
        }],
        "empty algorithm",
    );
    assert_rejected(
        vec![SignaturePart {
            algorithm: "a".repeat(SIGNATURE_ALGORITHM_MAX_BYTES + 1),
            bytes: vec![1],
        }],
        "algorithm over 32 bytes",
    );
    assert_rejected(
        vec![SignaturePart {
            algorithm: "ed25519".into(),
            bytes: vec![],
        }],
        "empty signature bytes",
    );
    assert_rejected(
        vec![SignaturePart {
            algorithm: "ed25519".into(),
            bytes: vec![7; SIGNATURE_BYTES_MAX + 1],
        }],
        "signature bytes over 4,096 bytes",
    );
    assert_rejected(
        vec![
            SignaturePart {
                algorithm: "ed25519".into(),
                bytes: vec![1; 64],
            },
            SignaturePart {
                algorithm: "ed25519".into(),
                bytes: vec![2; 64],
            },
        ],
        "duplicate signature algorithm",
    );
    assert_rejected(
        (0..=SIGNATURE_PARTS_MAX)
            .map(|i| SignaturePart {
                algorithm: format!("alg-{i}"),
                bytes: vec![1],
            })
            .collect(),
        "more than 8 signature parts",
    );

    // Non-canonical EnvelopeBody (overlong varint [0x80, 0x00] for empty selector) is rejected.
    let mut non_canon_body = Vec::new();
    non_canon_body.push(1u8); // version = 1
    non_canon_body.extend_from_slice(&[1u8; 32]); // pact
    non_canon_body.extend_from_slice(&[1, b'g']); // recipient = "g"
    non_canon_body.extend_from_slice(&[0x80, 0x00]); // selector = [] with overlong varint 0
    non_canon_body.extend_from_slice(&[1, b'p']); // place = "p"
    non_canon_body.push(0); // update = []
    assert_eq!(
        postcard::take_from_bytes::<EnvelopeBody>(&non_canon_body),
        Ok((body, &[][..]))
    );
    let non_canon_inner_env = SignedEnvelope {
        body: non_canon_body,
        signature: vec![max_part],
    };
    let non_canon_inner_wire = postcard::to_allocvec(&non_canon_inner_env).unwrap();
    assert!(
        decode_envelope(&non_canon_inner_wire).is_err(),
        "overlong varint in EnvelopeBody must be rejected as non-canonical",
    );

    // Non-canonical outer SignedEnvelope (overlong varint for body length) is rejected too.
    let mut non_canon_outer = Vec::new();
    let body_len = canon_body.len();
    assert!(body_len < 128);
    non_canon_outer.push((body_len as u8) | 0x80);
    non_canon_outer.push(0x00); // overlong varint for body.len()
    non_canon_outer.extend_from_slice(&canon_body);
    non_canon_outer.push(1); // 1 signature part
    non_canon_outer.extend_from_slice(&[1, b'a']); // algorithm = "a"
    non_canon_outer.extend_from_slice(&[1, 9]); // bytes = [9]
    assert!(postcard::take_from_bytes::<SignedEnvelope>(&non_canon_outer).is_ok());
    assert!(
        decode_envelope(&non_canon_outer).is_err(),
        "overlong varint in SignedEnvelope must be rejected as non-canonical",
    );
}

fn test_key_sig(public_key: &[u8], message: &[u8]) -> Vec<u8> {
    let mut h = core_pack_api::base::fingerprint::FileHasher::new();
    h.update(b"test-vault-sig:");
    h.update(&(public_key.len() as u64).to_le_bytes());
    h.update(public_key);
    h.update(message);
    h.finish().to_vec()
}

fn test_witness_sig(witness_id: &[u8; 32], message: &[u8]) -> Vec<u8> {
    let mut h = core_pack_api::base::fingerprint::FileHasher::new();
    h.update(b"test-witness-sig:");
    h.update(witness_id);
    h.update(message);
    h.finish().to_vec()
}

fn test_succession_verifier(subject: VerifyKey<'_>, message: &[u8], sig: &[u8]) -> bool {
    match subject {
        VerifyKey::VaultKey(pk) => test_key_sig(pk, message) == sig,
        VerifyKey::Witness(wid) => test_witness_sig(wid, message) == sig,
    }
}

#[test]
fn envelope_v2_rejects_oversize_header_and_verifies_chunked_merkle_stream() {
    assert_eq!(ENVELOPE_V2_VERSION, 2);
    assert_eq!(SIGNING_DOMAIN_V2, b"oneiron/federation/guest-envelope/v2");
    assert_eq!(HEADER_MAX_BYTES, 8_192);
    assert_eq!(CHUNK_MAX_BYTES, 256 * 1024);

    // Stage 1 rejects oversize header frames immediately before deserialization.
    let oversize_frame = vec![0xAB; HEADER_MAX_BYTES + 1];
    assert!(decode_and_check_header_v2(&oversize_frame).is_err());

    // Build a multi-chunk payload (2 full 256 KiB chunks + 137-byte tail = 524,425 bytes).
    let c0 = vec![0x11u8; CHUNK_MAX_BYTES];
    let c1 = vec![0x22u8; CHUNK_MAX_BYTES];
    let c2 = vec![0x33u8; 137];
    let chunks: [&[u8]; 3] = [&c0, &c1, &c2];
    let payload_len = (c0.len() + c1.len() + c2.len()) as u64;
    let merkle_root = compute_chunks_merkle_root(&chunks);

    let header = EnvelopeHeaderV2 {
        version: ENVELOPE_V2_VERSION,
        pact: [0x10; 32],
        pact_epoch: 7,
        sender_vault: [0x20; 32],
        sender_key_epoch: 3,
        sender_seq: 42,
        recipient_id: [0x30; 32],
        selector_digest: [0x40; 32],
        place_id: [0x50; 32],
        payload_len,
        chunk_count: 3,
        payload_merkle_root: merkle_root,
    };
    let header_bytes = encode_header_v2(&header).expect("valid v2 header encodes");
    assert!(signing_bytes_v2(&header_bytes).starts_with(SIGNING_DOMAIN_V2));

    let signed = SignedHeaderV2 {
        header_bytes: header_bytes.clone(),
        signature: vec![SignaturePart {
            algorithm: "ed25519".into(),
            bytes: vec![0x7Au8; 64],
        }],
    };
    let raw_frame = encode_signed_header_v2(&signed).expect("valid signed v2 header encodes");
    assert!(raw_frame.len() <= HEADER_MAX_BYTES);
    assert_eq!(
        decode_and_check_header_v2(&raw_frame),
        Ok((signed.clone(), header.clone())),
    );

    // Stage 2: stream chunks one by one through ChunkStreamVerifier without buffering payload.
    let mut verifier = ChunkStreamVerifier::new(&header).expect("admitted header starts stream");
    for chunk in chunks {
        verifier.push_chunk(chunk).expect("valid chunk streams");
        assert!(verifier.merkle_stack_depth() <= 33);
    }
    assert_eq!(verifier.bytes_seen(), payload_len);
    assert_eq!(verifier.chunks_seen(), 3);
    assert_eq!(verifier.finish(), Ok(()));

    // Empty 0-byte payload (chunk_count == 0) is valid end-to-end.
    let empty_header = EnvelopeHeaderV2 {
        payload_len: 0,
        chunk_count: 0,
        payload_merkle_root: compute_chunks_merkle_root(&[]),
        ..header.clone()
    };
    let empty_frame = encode_signed_header_v2(&SignedHeaderV2 {
        header_bytes: encode_header_v2(&empty_header).unwrap(),
        signature: signed.signature.clone(),
    })
    .unwrap();
    let (_, decoded_empty) = decode_and_check_header_v2(&empty_frame).unwrap();
    assert_eq!(
        ChunkStreamVerifier::new(&decoded_empty).unwrap().finish(),
        Ok(()),
    );

    // 64 MiB ceiling boundary is accepted at 256 chunks, rejected above ceiling or wrong count.
    let max_header = EnvelopeHeaderV2 {
        payload_len: ENVELOPE_MAX_BYTES as u64,
        chunk_count: 256,
        ..header.clone()
    };
    let max_frame = encode_signed_header_v2(&SignedHeaderV2 {
        header_bytes: encode_header_v2(&max_header).unwrap(),
        signature: signed.signature.clone(),
    })
    .unwrap();
    assert!(decode_and_check_header_v2(&max_frame).is_ok());

    let raw_of = |h: &EnvelopeHeaderV2, sigs: Vec<SignaturePart>| {
        postcard::to_allocvec(&SignedHeaderV2 {
            header_bytes: postcard::to_allocvec(h).unwrap(),
            signature: sigs,
        })
        .unwrap()
    };

    // Wrong version, over-ceiling payload_len, and inconsistent chunk_count all fail Stage 1.
    assert!(
        decode_and_check_header_v2(&raw_of(
            &EnvelopeHeaderV2 {
                version: 1,
                ..header.clone()
            },
            signed.signature.clone(),
        ))
        .is_err()
    );
    assert!(
        decode_and_check_header_v2(&raw_of(
            &EnvelopeHeaderV2 {
                payload_len: ENVELOPE_MAX_BYTES as u64 + 1,
                chunk_count: 257,
                ..header.clone()
            },
            signed.signature.clone(),
        ))
        .is_err()
    );
    for (bad_len, bad_chunks) in [
        (0u64, 1u32),
        (100, 0),
        (100, 2),
        (CHUNK_MAX_BYTES as u64 + 1, 1),
        (ENVELOPE_MAX_BYTES as u64, 255),
    ] {
        assert!(
            decode_and_check_header_v2(&raw_of(
                &EnvelopeHeaderV2 {
                    payload_len: bad_len,
                    chunk_count: bad_chunks,
                    ..header.clone()
                },
                signed.signature.clone(),
            ))
            .is_err(),
            "inconsistent ({bad_len}, {bad_chunks}) must be rejected",
        );
    }

    // Trailing bytes and non-canonical varints (outer SignedHeaderV2 and inner EnvelopeHeaderV2).
    let mut trailing = raw_frame.clone();
    trailing.push(0);
    assert!(decode_and_check_header_v2(&trailing).is_err());

    let hb_len = header_bytes.len();
    assert!((128..16384).contains(&hb_len));
    let mut non_canon_outer = Vec::new();
    non_canon_outer.push(((hb_len & 0x7F) as u8) | 0x80);
    non_canon_outer.push((((hb_len >> 7) & 0x7F) as u8) | 0x80);
    non_canon_outer.push(0x00);
    non_canon_outer.extend_from_slice(&header_bytes);
    non_canon_outer.push(1);
    non_canon_outer.extend_from_slice(&[7]);
    non_canon_outer.extend_from_slice(b"ed25519");
    non_canon_outer.push(64);
    non_canon_outer.extend_from_slice(&[0x7Au8; 64]);
    assert!(postcard::take_from_bytes::<SignedHeaderV2>(&non_canon_outer).is_ok());
    assert!(decode_and_check_header_v2(&non_canon_outer).is_err());

    // Inner non-canonical varint on pact_epoch (byte index 33 after version + 32-byte pact).
    let mut non_canon_inner_hb = Vec::new();
    non_canon_inner_hb.extend_from_slice(&header_bytes[..33]);
    assert_eq!(header_bytes[33], 7);
    non_canon_inner_hb.push(7 | 0x80);
    non_canon_inner_hb.push(0x00);
    non_canon_inner_hb.extend_from_slice(&header_bytes[34..]);
    assert!(postcard::take_from_bytes::<EnvelopeHeaderV2>(&non_canon_inner_hb).is_ok());
    let non_canon_inner_frame = postcard::to_allocvec(&SignedHeaderV2 {
        header_bytes: non_canon_inner_hb,
        signature: signed.signature.clone(),
    })
    .unwrap();
    assert!(decode_and_check_header_v2(&non_canon_inner_frame).is_err());

    // Signature bounds: 0 parts, > SIGNATURE_PARTS_MAX, duplicate algorithm, oversize part.
    assert!(decode_and_check_header_v2(&raw_of(&header, vec![])).is_err());
    let dup_sigs = vec![
        SignaturePart {
            algorithm: "ed25519".into(),
            bytes: vec![1; 64],
        },
        SignaturePart {
            algorithm: "ed25519".into(),
            bytes: vec![2; 64],
        },
    ];
    assert!(decode_and_check_header_v2(&raw_of(&header, dup_sigs)).is_err());
    let too_many_sigs: Vec<SignaturePart> = (0..=SIGNATURE_PARTS_MAX)
        .map(|i| SignaturePart {
            algorithm: format!("alg-{i}"),
            bytes: vec![1; 8],
        })
        .collect();
    assert!(decode_and_check_header_v2(&raw_of(&header, too_many_sigs)).is_err());
    let oversize_sig = vec![SignaturePart {
        algorithm: "ed25519".into(),
        bytes: vec![1; SIGNATURE_BYTES_MAX + 1],
    }];
    assert!(decode_and_check_header_v2(&raw_of(&header, oversize_sig)).is_err());

    // Stage 2 rejects oversize chunk, tampered chunk, truncated stream, and extra chunk.
    let mut oversize_v = ChunkStreamVerifier::new(&header).unwrap();
    assert!(
        oversize_v
            .push_chunk(&vec![0u8; CHUNK_MAX_BYTES + 1])
            .is_err()
    );
    assert!(oversize_v.push_chunk(&[]).is_err());

    let mut tampered_v = ChunkStreamVerifier::new(&header).unwrap();
    let mut bad_c1 = c1.clone();
    bad_c1[100] ^= 0x01;
    tampered_v.push_chunk(&c0).unwrap();
    tampered_v.push_chunk(&bad_c1).unwrap();
    tampered_v.push_chunk(&c2).unwrap();
    assert!(tampered_v.finish().is_err());

    let mut truncated_v = ChunkStreamVerifier::new(&header).unwrap();
    truncated_v.push_chunk(&c0).unwrap();
    truncated_v.push_chunk(&c1).unwrap();
    assert!(truncated_v.finish().is_err());

    let mut extra_v = ChunkStreamVerifier::new(&header).unwrap();
    extra_v.push_chunk(&c0).unwrap();
    extra_v.push_chunk(&c1).unwrap();
    extra_v.push_chunk(&c2).unwrap();
    assert!(extra_v.push_chunk(&[0x44]).is_err());

    // v1 SignedEnvelope remains 100% backward-compatible.
    let v1_body = EnvelopeBody {
        version: 1,
        pact: [1; 32],
        recipient: "guest-1".into(),
        selector: vec![1, 2],
        place: "shared/trip".into(),
        update: vec![9; 16],
    };
    let v1_signed = SignedEnvelope {
        body: encode_body(&v1_body).unwrap(),
        signature: signed.signature,
    };
    let v1_bytes = encode_envelope(&v1_signed).unwrap();
    assert_eq!(decode_envelope(&v1_bytes), Ok((v1_signed, v1_body)));
}

#[test]
fn key_succession_enforces_zero_grace_compromise_revocation_and_device_cert() {
    assert_eq!(MAX_SUCCESSION_HOPS, 16);

    let vault_id = [0xAA; 32];
    let k1 = b"vault-pub-epoch-1".to_vec();
    let k2 = b"vault-pub-epoch-2".to_vec();
    let k3 = b"vault-pub-epoch-3".to_vec();
    let w1 = [0x01; 32];
    let w2 = [0x02; 32];

    let sign_normal = |from_epoch: u64,
                       to_epoch: u64,
                       from_pk: &[u8],
                       to_pk: &[u8],
                       effective_at_ms: u64,
                       grace_until_ms: u64| {
        let mut link = KeySuccessionLink {
            vault_id,
            from_epoch,
            to_epoch,
            from_public_key: from_pk.to_vec(),
            to_public_key: to_pk.to_vec(),
            effective_at_ms,
            grace_until_ms,
            old_key_sig: None,
            new_key_pop_sig: Vec::new(),
            revocation: None,
        };
        let link_msg = link_signing_bytes(&link).unwrap();
        let pop_msg = pop_signing_bytes(&link).unwrap();
        link.old_key_sig = Some(test_key_sig(from_pk, &link_msg));
        link.new_key_pop_sig = test_key_sig(to_pk, &pop_msg);
        link
    };

    // 1. Contiguous epochs & dual-signature checks.
    let gap = sign_normal(1, 3, &k1, &k2, 1_000, 5_000);
    assert_eq!(
        KeySuccessionChain::verify(vault_id, 1, k1.clone(), 2, &[gap], test_succession_verifier),
        Err(SuccessionError::NonContiguousEpoch),
    );
    let mut missing_old_sig = sign_normal(1, 2, &k1, &k2, 1_000, 5_000);
    missing_old_sig.old_key_sig = None;
    assert_eq!(
        KeySuccessionChain::verify(
            vault_id,
            1,
            k1.clone(),
            2,
            &[missing_old_sig],
            test_succession_verifier,
        ),
        Err(SuccessionError::MissingOldKeySignature),
    );
    let mut bad_pop = sign_normal(1, 2, &k1, &k2, 1_000, 5_000);
    bad_pop.new_key_pop_sig[0] ^= 0xFF;
    assert_eq!(
        KeySuccessionChain::verify(
            vault_id,
            1,
            k1.clone(),
            2,
            &[bad_pop],
            test_succession_verifier
        ),
        Err(SuccessionError::InvalidNewKeyPopSignature),
    );
    let bad_grace = sign_normal(1, 2, &k1, &k2, 5_000, 4_999);
    assert_eq!(
        KeySuccessionChain::verify(
            vault_id,
            1,
            k1.clone(),
            2,
            &[bad_grace],
            test_succession_verifier,
        ),
        Err(SuccessionError::InvalidGraceWindow),
    );

    // 2. Normal scheduled rotation: epoch 1 -> 2, grace [1_000, 5_000].
    let link_1_2 = sign_normal(1, 2, &k1, &k2, 1_000, 5_000);
    let mut chain = KeySuccessionChain::verify(
        vault_id,
        1,
        k1.clone(),
        2,
        &[link_1_2],
        test_succession_verifier,
    )
    .expect("valid scheduled rotation verifies");
    assert_eq!(chain.latest_epoch(), 2);
    assert_eq!(chain.latest_public_key(), k2.as_slice());
    // Outbound work must use latest epoch only (never epoch 1, even during grace).
    assert!(!chain.can_sign_outbound(1));
    assert!(chain.can_sign_outbound(2));
    // Old epoch 1 remains valid for in-flight deliveries during [1_000, 5_000], expires at 5_001.
    assert_eq!(
        chain.verify_inbound_delivery_key(1, 1_000),
        Ok(k1.as_slice())
    );
    assert_eq!(
        chain.verify_inbound_delivery_key(1, 3_000),
        Ok(k1.as_slice())
    );
    assert_eq!(
        chain.verify_inbound_delivery_key(1, 5_000),
        Ok(k1.as_slice())
    );
    assert_eq!(
        chain.verify_inbound_delivery_key(1, 5_001),
        Err(SuccessionError::GraceExpired),
    );

    // 3. Compromise revocation with emergency witness quorum: epoch 2 -> 3 at t = 4_000.
    // Even though link.grace_until_ms is set to 99_000, revocation MUST force zero grace (4_000).
    let build_compromise = |witnesses: &[([u8; 32], bool)], required_quorum: u16| {
        let mut link = KeySuccessionLink {
            vault_id,
            from_epoch: 2,
            to_epoch: 3,
            from_public_key: k2.clone(),
            to_public_key: k3.clone(),
            effective_at_ms: 4_000,
            grace_until_ms: 99_000,
            old_key_sig: None,
            new_key_pop_sig: Vec::new(),
            revocation: Some(CompromiseRevocation {
                reason: "laptop compromised".into(),
                required_quorum,
                witness_attestations: Vec::new(),
            }),
        };
        let pop_msg = pop_signing_bytes(&link).unwrap();
        link.new_key_pop_sig = test_key_sig(&k3, &pop_msg);
        let atts: Vec<WitnessAttestation> = witnesses
            .iter()
            .map(|(wid, valid)| {
                let wmsg = witness_signing_bytes(&link, wid).unwrap();
                let mut sig = test_witness_sig(wid, &wmsg);
                if !valid {
                    sig[0] ^= 0xFF;
                }
                WitnessAttestation {
                    witness_id: *wid,
                    signature: sig,
                }
            })
            .collect();
        link.revocation.as_mut().unwrap().witness_attestations = atts;
        link
    };

    // Insufficient quorum & duplicate witness fail closed.
    assert_eq!(
        chain.append_link(
            &build_compromise(&[(w1, true)], 2),
            test_succession_verifier
        ),
        Err(SuccessionError::InsufficientWitnessQuorum),
    );
    assert_eq!(
        chain.append_link(
            &build_compromise(&[(w1, true), (w1, true)], 2),
            test_succession_verifier,
        ),
        Err(SuccessionError::DuplicateWitness),
    );
    assert_eq!(
        chain.append_link(
            &build_compromise(&[(w1, true), (w2, false)], 2),
            test_succession_verifier,
        ),
        Err(SuccessionError::InsufficientWitnessQuorum),
    );

    // Valid 2-of-2 emergency witness quorum succeeds and forces zero grace.
    let link_2_3 = build_compromise(&[(w1, true), (w2, true)], 2);
    assert_eq!(link_2_3.effective_grace_until_ms(), 4_000);
    chain
        .append_link(&link_2_3, test_succession_verifier)
        .expect("quorum-backed compromise revocation succeeds");
    let rec2 = chain.epoch_record(2).unwrap().superseded.unwrap();
    assert!(rec2.compromised);
    assert_eq!(rec2.grace_until_ms, 4_000);

    // Revoked epoch 2 is rejected immediately at t = 4_000 (zero grace!), while historical
    // deliveries stamped strictly before 4_000 remain verifiable.
    assert_eq!(
        chain.verify_inbound_delivery_key(2, 4_000),
        Err(SuccessionError::KeyRevoked),
    );
    assert_eq!(
        chain.verify_inbound_delivery_key(2, 4_001),
        Err(SuccessionError::KeyRevoked),
    );
    assert_eq!(
        chain.verify_historical_delivery_key(2, 3_999),
        Ok(k2.as_slice()),
    );
    assert_eq!(
        chain.verify_historical_delivery_key(2, 4_000),
        Err(SuccessionError::KeyRevoked),
    );

    // Reusing a compromised or earlier key is forbidden.
    let reuse_k2 = sign_normal(3, 4, &k3, &k2, 4_500, 6_000);
    assert_eq!(
        chain.append_link(&reuse_k2, test_succession_verifier),
        Err(SuccessionError::KeyUnchangedOrReused),
    );

    // 4. DeviceCert verification & EndpointId decoupling from VaultId and PactId.
    let make_cert = |key_epoch: u64, pk: &[u8], endpoint_id: [u8; 32], from: u64, until: u64| {
        let mut cert = DeviceCert {
            vault_id,
            key_epoch,
            endpoint_id,
            valid_from_ms: from,
            valid_until_ms: until,
            signature: Vec::new(),
        };
        let msg = device_cert_signing_bytes(&cert).unwrap();
        cert.signature = test_key_sig(pk, &msg);
        cert
    };

    // DeviceCert under compromised epoch 2 is rejected immediately at t = 4_000 even if its
    // own valid_until_ms extends to 10_000.
    let revoked_cert = make_cert(2, &k2, [0xD1; 32], 1_500, 10_000);
    assert_eq!(
        chain.verify_device_cert(&revoked_cert, 3_999, test_succession_verifier),
        Ok(()),
    );
    assert_eq!(
        chain.verify_device_cert(&revoked_cert, 4_000, test_succession_verifier),
        Err(SuccessionError::KeyRevoked),
    );

    // Valid DeviceCerts under epoch 3 authorize rotating transport endpoints while VaultId and
    // PactId remain completely invariant.
    let pact_terms = terms_of(
        1,
        [PactShare {
            place: place(0, Some(0)),
            powers: [GuestPower::Read].into(),
        }]
        .into(),
        BTreeSet::new(),
    );
    let pact_id_before = pact_terms.pact_id();

    let cert_ep_a = make_cert(3, &k3, [0xE1; 32], 4_000, 8_000);
    assert_eq!(
        chain.verify_device_cert(&cert_ep_a, 4_000, test_succession_verifier),
        Ok(()),
    );
    assert_eq!(
        chain.verify_device_cert(&cert_ep_a, 8_000, test_succession_verifier),
        Ok(()),
    );
    assert_eq!(
        chain.verify_device_cert(&cert_ep_a, 3_999, test_succession_verifier),
        Err(SuccessionError::CertOutsideValidityWindow),
    );
    assert_eq!(
        chain.verify_device_cert(&cert_ep_a, 8_001, test_succession_verifier),
        Err(SuccessionError::CertOutsideValidityWindow),
    );
    let mut forged_cert = cert_ep_a.clone();
    forged_cert.signature[0] ^= 0xFF;
    assert_eq!(
        chain.verify_device_cert(&forged_cert, 5_000, test_succession_verifier),
        Err(SuccessionError::InvalidDeviceCertSignature),
    );

    // Rotate device transport endpoint_id -> new DeviceCert verifies; VaultId & PactId unchanged.
    let cert_ep_b = make_cert(3, &k3, [0xE2; 32], 5_000, 12_000);
    assert_ne!(cert_ep_a.endpoint_id, cert_ep_b.endpoint_id);
    assert_eq!(
        chain.verify_device_cert(&cert_ep_b, 6_000, test_succession_verifier),
        Ok(()),
    );
    assert_eq!(chain.vault_id(), vault_id);
    assert_eq!(pact_terms.pact_id(), pact_id_before);

    // 5. Bounded chain walk: exactly MAX_SUCCESSION_HOPS (16) succeeds; 17th hop is rejected.
    let mut hop_links = Vec::new();
    let mut prev_pk = b"hop-key-0".to_vec();
    for hop in 0..MAX_SUCCESSION_HOPS {
        let next_pk = format!("hop-key-{}", hop + 1).into_bytes();
        let t = ((hop as u64) + 1) * 1_000;
        hop_links.push(sign_normal(
            hop as u64,
            (hop + 1) as u64,
            &prev_pk,
            &next_pk,
            t,
            t + 500,
        ));
        prev_pk = next_pk;
    }
    let mut max_chain = KeySuccessionChain::verify(
        vault_id,
        0,
        b"hop-key-0".to_vec(),
        2,
        &hop_links,
        test_succession_verifier,
    )
    .expect("16 hops must succeed");
    assert_eq!(max_chain.hops(), MAX_SUCCESSION_HOPS);

    let extra_hop = sign_normal(
        MAX_SUCCESSION_HOPS as u64,
        (MAX_SUCCESSION_HOPS + 1) as u64,
        &prev_pk,
        b"hop-key-17",
        20_000,
        21_000,
    );
    assert_eq!(
        max_chain.append_link(&extra_hop, test_succession_verifier),
        Err(SuccessionError::MaxHopsExceeded),
    );
    hop_links.push(extra_hop);
    assert_eq!(
        KeySuccessionChain::verify(
            vault_id,
            0,
            b"hop-key-0".to_vec(),
            2,
            &hop_links,
            test_succession_verifier,
        ),
        Err(SuccessionError::MaxHopsExceeded),
    );
}

#[test]
fn key_succession_rejects_wire_quorum_downgrade_below_verifier_policy() {
    let vault_id = [0xBB; 32];
    let k1 = b"vault-policy-epoch-1".to_vec();
    let k2 = b"vault-policy-epoch-2".to_vec();
    let w1 = [0x11; 32];
    let w2 = [0x22; 32];

    let build_revocation = |witnesses: &[[u8; 32]], required_quorum: u16, sign_old: bool| {
        let mut link = KeySuccessionLink {
            vault_id,
            from_epoch: 1,
            to_epoch: 2,
            from_public_key: k1.clone(),
            to_public_key: k2.clone(),
            effective_at_ms: 2_000,
            grace_until_ms: 9_000,
            old_key_sig: None,
            new_key_pop_sig: Vec::new(),
            revocation: Some(CompromiseRevocation {
                reason: "key compromise".into(),
                required_quorum,
                witness_attestations: Vec::new(),
            }),
        };
        let pop_msg = pop_signing_bytes(&link).unwrap();
        link.new_key_pop_sig = test_key_sig(&k2, &pop_msg);
        if sign_old {
            let link_msg = link_signing_bytes(&link).unwrap();
            link.old_key_sig = Some(test_key_sig(&k1, &link_msg));
        }
        let atts: Vec<WitnessAttestation> = witnesses
            .iter()
            .map(|wid| {
                let wmsg = witness_signing_bytes(&link, wid).unwrap();
                WitnessAttestation {
                    witness_id: *wid,
                    signature: test_witness_sig(wid, &wmsg),
                }
            })
            .collect();
        link.revocation.as_mut().unwrap().witness_attestations = atts;
        link
    };

    // Verifier policy requires at least 2 witnesses for witness-only compromise revocation.
    let mut chain_min2 =
        KeySuccessionChain::new_genesis(vault_id, 1, k1.clone(), 2).expect("genesis");
    assert_eq!(chain_min2.min_witness_quorum(), 2);

    // Wire link tries to downgrade required_quorum to 1 with 1 valid witness -> rejected.
    let downgraded = build_revocation(&[w1], 1, false);
    assert_eq!(
        chain_min2.append_link(&downgraded, test_succession_verifier),
        Err(SuccessionError::InsufficientWitnessQuorum),
    );

    // Wire link declares a higher quorum (3) than verifier policy (2) with only 2 witnesses -> rejected.
    let unmet_higher = build_revocation(&[w1, w2], 3, false);
    assert_eq!(
        chain_min2.append_link(&unmet_higher, test_succession_verifier),
        Err(SuccessionError::InsufficientWitnessQuorum),
    );

    // Verifier policy min_witness_quorum = 0 fails closed for witness-only compromise takeovers.
    let mut chain_min0 =
        KeySuccessionChain::new_genesis(vault_id, 1, k1.clone(), 0).expect("genesis");
    assert_eq!(chain_min0.min_witness_quorum(), 0);
    assert_eq!(
        chain_min0.append_link(&downgraded, test_succession_verifier),
        Err(SuccessionError::InsufficientWitnessQuorum),
    );

    // Owner-signed compromise self-revocation still enforces declared witness quorum when > 0,
    // and succeeds cleanly when required_quorum == 0 with no witness attestations.
    let owner_unmet = build_revocation(&[w1], 2, true);
    assert_eq!(
        chain_min0.append_link(&owner_unmet, test_succession_verifier),
        Err(SuccessionError::InsufficientWitnessQuorum),
    );
    let owner_self = build_revocation(&[], 0, true);
    chain_min0
        .append_link(&owner_self, test_succession_verifier)
        .expect("owner-signed self-revocation with required_quorum == 0 succeeds");
    assert_eq!(chain_min0.latest_epoch(), 2);
    assert_eq!(
        chain_min0.verify_inbound_delivery_key(1, 2_000),
        Err(SuccessionError::KeyRevoked),
    );

    // A 2-witness link with required_quorum == 2 succeeds under min_witness_quorum == 2.
    let valid_two = build_revocation(&[w1, w2], 2, false);
    chain_min2
        .append_link(&valid_two, test_succession_verifier)
        .expect("2-witness compromise revocation satisfies min_witness_quorum == 2");
    assert_eq!(chain_min2.latest_epoch(), 2);
    assert_eq!(
        chain_min2.verify_inbound_delivery_key(1, 2_000),
        Err(SuccessionError::KeyRevoked),
    );
}

#[test]
fn key_succession_rejects_in_transit_required_quorum_tampering() {
    let vault_id = [0xCC; 32];
    let k1 = b"vault-tamper-epoch-1".to_vec();
    let k2 = b"vault-tamper-epoch-2".to_vec();
    let w1 = [0x31; 32];
    let w2 = [0x32; 32];

    let mut link = KeySuccessionLink {
        vault_id,
        from_epoch: 1,
        to_epoch: 2,
        from_public_key: k1.clone(),
        to_public_key: k2.clone(),
        effective_at_ms: 3_000,
        grace_until_ms: 10_000,
        old_key_sig: None,
        new_key_pop_sig: Vec::new(),
        revocation: None,
    };

    // witness_signing_bytes rejects missing revocation, blank reason, and required_quorum == 0.
    assert_eq!(
        witness_signing_bytes(&link, &w1),
        Err(SuccessionError::EmptyRevocationReason),
    );
    link.revocation = Some(CompromiseRevocation {
        reason: "   ".into(),
        required_quorum: 2,
        witness_attestations: Vec::new(),
    });
    assert_eq!(
        witness_signing_bytes(&link, &w1),
        Err(SuccessionError::EmptyRevocationReason),
    );
    link.revocation = Some(CompromiseRevocation {
        reason: "hardware key stolen".into(),
        required_quorum: 0,
        witness_attestations: Vec::new(),
    });
    assert_eq!(
        witness_signing_bytes(&link, &w1),
        Err(SuccessionError::InsufficientWitnessQuorum),
    );

    // Honest witness w1 signs a compromise link constructed with required_quorum == 2.
    link.revocation = Some(CompromiseRevocation {
        reason: "hardware key stolen".into(),
        required_quorum: 2,
        witness_attestations: Vec::new(),
    });
    let pop_msg = pop_signing_bytes(&link).unwrap();
    link.new_key_pop_sig = test_key_sig(&k2, &pop_msg);
    let w1_msg = witness_signing_bytes(&link, &w1).unwrap();
    link.revocation
        .as_mut()
        .unwrap()
        .witness_attestations
        .push(WitnessAttestation {
            witness_id: w1,
            signature: test_witness_sig(&w1, &w1_msg),
        });

    // Verifier policy min_witness_quorum = 1 proves transcript binding independently of policy floor.
    let mut chain = KeySuccessionChain::new_genesis(vault_id, 1, k1.clone(), 1).expect("genesis");

    // Attacker rewrites required_quorum from 2 to 1 in transit without re-signing -> rejected.
    let mut tampered_witness_link = link.clone();
    tampered_witness_link
        .revocation
        .as_mut()
        .unwrap()
        .required_quorum = 1;
    assert_eq!(
        chain.append_link(&tampered_witness_link, test_succession_verifier),
        Err(SuccessionError::InsufficientWitnessQuorum),
    );

    // Owner-signed revocation link commits to required_quorum inside LinkTranscript.
    let mut owner_link = link;
    let w2_msg = witness_signing_bytes(&owner_link, &w2).unwrap();
    owner_link
        .revocation
        .as_mut()
        .unwrap()
        .witness_attestations
        .push(WitnessAttestation {
            witness_id: w2,
            signature: test_witness_sig(&w2, &w2_msg),
        });
    let owner_msg = link_signing_bytes(&owner_link).unwrap();
    owner_link.old_key_sig = Some(test_key_sig(&k1, &owner_msg));

    // Mutating required_quorum on the owner-signed revocation link invalidates old_key_sig.
    let mut tampered_owner_to_1 = owner_link.clone();
    tampered_owner_to_1
        .revocation
        .as_mut()
        .unwrap()
        .required_quorum = 1;
    assert_eq!(
        chain.append_link(&tampered_owner_to_1, test_succession_verifier),
        Err(SuccessionError::InvalidOldKeySignature),
    );
    let mut tampered_owner_to_0 = owner_link.clone();
    tampered_owner_to_0
        .revocation
        .as_mut()
        .unwrap()
        .required_quorum = 0;
    assert_eq!(
        chain.append_link(&tampered_owner_to_0, test_succession_verifier),
        Err(SuccessionError::InvalidOldKeySignature),
    );

    // Untampered owner-signed link succeeds cleanly.
    chain
        .append_link(&owner_link, test_succession_verifier)
        .expect("untampered owner-signed revocation succeeds");
    assert_eq!(chain.latest_epoch(), 2);
}

#[test]
fn edge_guards_fence_diverged_producer_scrub_task_only_answers_and_snapshot_stale() {
    // 1. diverged_copy_ask (FIX 11074): legacy compatibility + producer-fenced collision-free ids.
    assert_eq!(DIVERGED_COPY_PRODUCER, "fed.diverged_copy");
    assert_eq!(ask_event("copy-a", "owner-1"), "copy-a:owner-1");
    assert_eq!(copy_of_ask_event("a:b:owner-1", "owner-1"), "a:b");

    let ev_ab_c = ask_event_typed(DIVERGED_COPY_PRODUCER, "a:b", "c");
    let ev_a_bc = ask_event_typed(DIVERGED_COPY_PRODUCER, "a", "b:c");
    assert_eq!(ev_ab_c, "fed.diverged_copy|3:a:b|c");
    assert_eq!(ev_a_bc, "fed.diverged_copy|1:a|b:c");
    assert_ne!(ev_ab_c, ev_a_bc);
    assert_eq!(
        parse_ask_event_typed(&ev_ab_c),
        Some((DIVERGED_COPY_PRODUCER, "a:b", "c")),
    );
    assert_eq!(
        parse_ask_event_typed(&ev_a_bc),
        Some((DIVERGED_COPY_PRODUCER, "a", "b:c")),
    );

    let tricky = ask_event_typed(DIVERGED_COPY_PRODUCER, "proj:1|sub:2", "owner:1");
    assert_eq!(
        parse_ask_event_typed(&tricky),
        Some((DIVERGED_COPY_PRODUCER, "proj:1|sub:2", "owner:1")),
    );
    assert_eq!(parse_ask_event_typed("legacy:owner-1"), None);
    assert_eq!(
        parse_ask_event_typed("fed.diverged_copy|03:abc|owner-1"),
        None
    );
    assert_eq!(
        parse_ask_event_typed("fed.diverged_copy|99:abc|owner-1"),
        None
    );
    assert_eq!(parse_ask_event_typed("fed.diverged_copy|1:é|owner-1"), None);

    let open = vec![
        // 0: our producer, still waiting -> keep open
        OpenAsk {
            event: ask_event_typed(DIVERGED_COPY_PRODUCER, "a:b", "owner-1"),
            owner: Some("owner-1".into()),
            acknowledged: false,
        },
        // 1: our producer, settled (not in waiting) -> CLOSE
        OpenAsk {
            event: ask_event_typed(DIVERGED_COPY_PRODUCER, "a:b:gone", "owner-1"),
            owner: Some("owner-1".into()),
            acknowledged: false,
        },
        // 2: unrelated producer, not in waiting -> MUST NEVER CLOSE
        OpenAsk {
            event: ask_event_typed("other.producer", "a:b:gone", "owner-1"),
            owner: Some("owner-1".into()),
            acknowledged: false,
        },
        // 3: legacy untyped event, not in waiting -> MUST NEVER CLOSE under typed producer fence
        OpenAsk {
            event: ask_event("a:b:gone", "owner-1"),
            owner: Some("owner-1".into()),
            acknowledged: false,
        },
        // 4: our producer, acknowledged already -> keep
        OpenAsk {
            event: ask_event_typed(DIVERGED_COPY_PRODUCER, "a:b:gone", "owner-2"),
            owner: Some("owner-2".into()),
            acknowledged: true,
        },
        // 5: our producer, row owner mismatches encoded owner -> MUST NEVER CLOSE
        OpenAsk {
            event: ask_event_typed(DIVERGED_COPY_PRODUCER, "a:b:gone", "owner-1"),
            owner: Some("owner-2".into()),
            acknowledged: false,
        },
    ];
    assert_eq!(
        settled_asks_for_producer(&open, &["a:b".to_owned()], DIVERGED_COPY_PRODUCER),
        vec![1],
    );
    // Legacy settled_asks still works on legacy OpenAsk lists.
    let legacy_open = vec![OpenAsk {
        event: ask_event("copy-x", "owner-1"),
        owner: Some("owner-1".into()),
        acknowledged: false,
    }];
    assert_eq!(settled_asks(&legacy_open, &[]), vec![0]);

    // 2. inquiry_edge: verified join retry proof & transport scrubbing of task-only answers.
    let proof = JoinRetryProof {
        invitee_seat: [0x11; 32],
        first_receipt_id: [0x22; 32],
        terms_digest: [0x33; 32],
    };
    assert_eq!(
        join_step_verified(&JoinRecord::Pending, &proof),
        Ok(JoinStep::Apply),
    );
    assert!(join_step_verified(&JoinRecord::AcceptedWithoutLog, &proof).is_err());

    let accepted = JoinRecord::Accepted(proof.clone());
    assert_eq!(
        join_step_verified(&accepted, &proof),
        Ok(JoinStep::AnswerAgain),
    );
    // Mismatch on any single field fails closed.
    assert!(
        join_step_verified(
            &accepted,
            &JoinRetryProof {
                invitee_seat: [0x99; 32],
                ..proof.clone()
            },
        )
        .is_err()
    );
    assert!(
        join_step_verified(
            &accepted,
            &JoinRetryProof {
                first_receipt_id: [0x99; 32],
                ..proof.clone()
            },
        )
        .is_err()
    );
    assert!(
        join_step_verified(
            &accepted,
            &JoinRetryProof {
                terms_digest: [0x99; 32],
                ..proof
            },
        )
        .is_err()
    );

    let secret_marker = "private-task-only-statement-9225";
    let task_only = RecordedAnswer {
        statements: vec![secret_marker.to_owned()],
        statements_withheld: false,
        kept_for_asking_task_only: true,
    };
    let scrubbed = task_only.scrub_for_transport();
    assert!(scrubbed.statements.is_empty());
    assert!(scrubbed.statements_withheld);
    assert!(scrubbed.kept_for_asking_task_only);
    let wire_bytes = postcard::to_allocvec(&scrubbed).unwrap();
    assert!(
        !wire_bytes
            .windows(secret_marker.len())
            .any(|w| w == secret_marker.as_bytes()),
        "scrubbed transport buffer must never carry task-only statements",
    );

    let shareable = RecordedAnswer {
        statements: vec!["public-statement".to_owned()],
        statements_withheld: false,
        kept_for_asking_task_only: false,
    };
    assert_eq!(shareable.scrub_for_transport(), shareable);
    let recorded_kept = answer_for_records(vec![secret_marker.to_owned()], true);
    assert!(recorded_kept.statements.is_empty() && recorded_kept.statements_withheld);
    assert!(recorded_kept.kept_for_asking_task_only);

    // 3. received_place (FIX 4312 & FIX 4383): snapshot-derived stale check & machine-sig gate.
    let mark = StaleMark {
        reason: StaleReason::Disconnected,
        epoch: 4,
    };
    let empty_live: BTreeSet<u32> = BTreeSet::new();
    let other_live: BTreeSet<u32> = [20].into();
    let reshared_live: BTreeSet<u32> = [10, 20].into();
    assert!(reads_stale_in_snapshot(&10, Some(&mark), &empty_live));
    assert!(reads_stale_in_snapshot(&10, Some(&mark), &other_live));
    assert!(!reads_stale_in_snapshot(&10, Some(&mark), &reshared_live));
    assert!(!reads_stale_in_snapshot(&10, None, &empty_live));

    assert_eq!(admit_foreign_claim(true), ForeignClaimAdmission::Withhold);
    assert_eq!(admit_foreign_claim(false), ForeignClaimAdmission::Land);
}

fn delivered(record: u32, sender: u8, grant: u8) -> Delivery<u8, u32, u8> {
    Delivery {
        record,
        pact: [1; 32],
        epoch: 1,
        grant,
        source_vault: [sender; 32],
        digest: [0; 32],
        place: 10,
    }
}

/// Sentence 6, its second half, ON VALUES (no row of `fed.delivered` can exist before a delivery does): a delete
/// asked by a peer for a row that peer did not deliver is refused; so is one for a row it delivered under another
/// Grant; its own delivery under the same Grant is admitted; the refusal names the Setting that would admit it.
#[test]
fn a_delete_asked_by_a_peer_for_a_row_that_peer_did_not_deliver_is_refused_on_values() {
    let ledger = [delivered(1, 7, 1), delivered(2, 8, 1)];
    assert_eq!(
        peer_delete_admitted(&ledger, &[7; 32], &1, &1, true),
        Ok(())
    );
    let not_its_own = peer_delete_admitted(&ledger, &[7; 32], &1, &2, true)
        .expect_err("another vault delivered row 2");
    assert!(not_its_own.contains("fed.peer_delete.only_own_delivery"));
    assert!(
        peer_delete_admitted(&ledger, &[7; 32], &2, &1, true).is_err(),
        "the same vault under another Grant"
    );
    assert!(
        peer_delete_admitted(&ledger, &[7; 32], &1, &3, true).is_err(),
        "a row nobody delivered"
    );
    assert_eq!(
        peer_delete_admitted(&ledger, &[7; 32], &1, &2, false),
        Ok(()),
        "the Setting, off, admits it"
    );
}

/// Sentence 6, its first half, ON VALUES (no reply can arrive before a way in exists): an ask answered "decline"
/// with a reason moves the sender's state to declined; the answer deletes nothing and keeps every copy; a decline
/// with no reason is no answer.
#[test]
fn an_ask_answered_decline_with_a_reason_is_declined_at_the_sender_and_erases_nothing_on_values() {
    let decline = ReplySetting::from_value("decline")
        .standing_answer::<u32>(1_000)
        .expect("a standing decline");
    assert_eq!(decline.choice, Choice::Decline);
    assert!(
        decline.reason_code.is_some()
            && decline.delete.is_empty()
            && Choice::Decline.keeps_copies()
    );
    assert_eq!(check_answer(&decline, 1_000), Ok(()));
    let bare = crate::unsend::Answer::<u32>::bare(Choice::Decline, None, Some(2_000));
    assert!(
        check_answer(&bare, 1_000).is_err(),
        "a decline carries its reason"
    );
    assert_eq!(
        land_reply(
            Some(DeliveryState::Delivered),
            Choice::Decline.reply_outcome()
        ),
        (Arrival::Filed, Some(DeliveryState::Declined))
    );
    assert_eq!(
        land_reply(
            Some(DeliveryState::Declined),
            Choice::Decline.reply_outcome()
        ),
        (Arrival::AlreadyFiled, None),
        "the same reply again files nothing"
    );
}

#[test]
fn vault_federation_form_walker_covers_every_declared_verb() {
    use core_pack_api::forms::{FormNames, Walked};

    let mut probe = FormNames::default();
    crate::forms(&mut probe);
    probe.against(&declaration()).unwrap();
    for (name, kind) in probe.0 {
        assert!(matches!(kind, Walked::Form(_)), "{name} needs a typed form");
    }
}

/// The Gate's question before a hold knows EVERY verb of the declaration (a verb with no reading of its own would be
/// refused before every hold): each verb's form, encoded whole, reads; the same with one byte more does not; terms
/// with a key record do not; and a name that is no verb of the pack reads as nothing.
#[test]
fn the_question_before_a_hold_reads_every_declared_verbs_form_and_nothing_longer() {
    use crate::forms::{AcceptArgs, EndArgs, InviteRef, LinkArgs, OfferArgs, OfferRef, RedeemArgs};
    use crate::verbs;
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::grant::PactEndKind;
    use core_pack_api::{ActInput, CompiledBody};
    fn enc<T: serde::Serialize>(value: &T) -> Vec<u8> {
        postcard::to_allocvec(value).expect("plain data")
    }
    let frame = |args: Vec<u8>| {
        ActInput {
            args,
            ..ActInput::default()
        }
        .encode()
    };
    let shown: BTreeSet<PactShare> = [PactShare {
        place: place(0, Some(0)),
        powers: [GuestPower::Read].into(),
    }]
    .into();
    let terms = terms_of(1, shown, BTreeSet::new());
    let (link, invite) = (
        LinkArgs {
            here: id("here"),
            vault: id("vault-b"),
            there: id("there"),
        },
        InviteRef { link: id("link") },
    );
    let forms: Vec<(Name, Vec<u8>)> = vec![
        (
            verbs::OFFER_MAKE,
            enc(&OfferArgs {
                terms: terms.clone(),
            }),
        ),
        (verbs::OFFER_WITHDRAW, enc(&OfferRef { offer: id("offer") })),
        (verbs::INVITE_MAKE, enc(&invite)),
        (verbs::INVITE_REVOKE, enc(&invite)),
        (
            verbs::INVITE_REDEEM,
            enc(&RedeemArgs {
                link: id("link"),
                terms: terms.clone(),
            }),
        ),
        (verbs::ACCEPT, enc(&AcceptArgs { offer: id("offer") })),
        (
            verbs::END,
            enc(&EndArgs {
                pact: terms.pact_id(),
                kind: PactEndKind::Disconnect,
            }),
        ),
        (verbs::LINK_PUT, enc(&link)),
        (verbs::LINK_CONFIRM, enc(&link)),
        (verbs::LINK_REMOVE, enc(&link)),
        (verbs::READ, enc(&())),
    ];
    let declared: Vec<Name> = declaration()
        .verbs
        .into_iter()
        .map(|verb| verb.name)
        .collect();
    assert_eq!(
        forms
            .iter()
            .map(|(verb, _)| verb.clone())
            .collect::<Vec<_>>(),
        declared,
        "every verb of the declaration, in its order"
    );
    let body = crate::body();
    for (verb, args) in forms {
        assert!(
            body.reads_input(&verb, &frame(args.clone())),
            "{verb} reads its own form"
        );
        let longer = [args, vec![7]].concat();
        assert!(
            !body.reads_input(&verb, &frame(longer)),
            "{verb} with a byte past its form"
        );
    }
    let nothing = terms_of(1, BTreeSet::new(), BTreeSet::new());
    assert!(
        !body.reads_input(
            &verbs::OFFER_MAKE,
            &frame(enc(&OfferArgs {
                terms: nothing.clone()
            }))
        ),
        "terms that show nothing are refused before a hold"
    );
    assert!(!body.reads_input(
        &verbs::INVITE_REDEEM,
        &frame(enc(&RedeemArgs {
            link: id("link"),
            terms: nothing
        }))
    ));
    let mut keyed = terms;
    keyed.parties[0].key = vec![7];
    assert!(!body.reads_input(
        &verbs::OFFER_MAKE,
        &frame(enc(&OfferArgs {
            terms: keyed.clone()
        }))
    ));
    assert!(!body.reads_input(
        &verbs::INVITE_REDEEM,
        &frame(enc(&RedeemArgs {
            link: id("link"),
            terms: keyed
        }))
    ));
    assert!(!body.reads_input(&Name::new("fed.no_such_verb"), &frame(enc(&()))));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.5.0 a4de0b7bd9c9526d3a957f1577316f01a477fdad3200482a0c796904cf3f1aa2",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod a_nested_call_is_not_the_owners_own {
    use crate::{body, verbs, words};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::{GrantBasis, GrantId, Holder};
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
    use core_pack_api::{
        ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer,
        PortCall,
    };

    const TEST: Purpose = Purpose::new("fed.test.nested");

    fn test_id(text: &str) -> Id {
        Id::of(TEST, &[text.as_bytes()])
    }

    struct EmptyView;

    impl View for EmptyView {
        fn get(&self, _: &RowKey) -> Option<Row> {
            None
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    /// A core whose call came from the Gate's door or from another body, with the Owner access named.
    struct TestCore {
        nested: bool,
        access: GrantBasis,
    }

    impl CoreCalls for TestCore {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            InnerCall::Refused(Refusal::new(
                Name::new("test.no_call"),
                format!("no verb {verb} in this test"),
            ))
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(Refusal::new(
                Name::new("test.no_call"),
                format!("no port {} in this test", call.port),
            ))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(
                Name::new("test.no_call"),
                "no bytes in this test",
            ))
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(
                Name::new("test.no_call"),
                "no bytes in this test",
            ))
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("this check reaches no Memory move")
        }
        fn owners(&self) -> Result<Vec<Id>, Refusal> {
            Ok(Vec::new())
        }
        fn called_by_a_body(&self) -> bool {
            self.nested
        }
        fn grant_basis(&self) -> GrantBasis {
            self.access.clone()
        }
    }

    fn context(actor: Id, place: Place) -> ActContext {
        let holder = Holder::person(actor);
        ActContext {
            actor: holder,
            for_whom: holder,
            place,
            settings: Default::default(),
            at: Moment(1),
            act: test_id("act"),
            scope: ScopeValue::nothing(actor, Moment(1)),
        }
    }

    // A nested body's arguments are its own, never the owner's decision.
    #[test]
    fn a_nested_bodys_read_of_offers_invites_and_links_is_not_the_owners_own_call() {
        let place = Place::whole_world(test_id("world"));
        let cx = context(test_id("owner"), place);
        let frame = ActInput {
            args: postcard::to_allocvec(&()).expect("plain data"),
            ..ActInput::default()
        }
        .encode();
        let nested = TestCore {
            nested: true,
            access: GrantBasis::Owner {
                grant: GrantId(test_id("grant")),
            },
        };
        let refused = body()
            .call(&verbs::READ, &cx, &EmptyView, &frame, &nested)
            .unwrap_err();
        assert_eq!(refused.word, words::OWNER_ONLY, "{}", refused.why);
        let direct = TestCore {
            nested: false,
            access: GrantBasis::Owner {
                grant: GrantId(test_id("grant")),
            },
        };
        assert!(
            body()
                .call(&verbs::READ, &cx, &EmptyView, &frame, &direct)
                .is_ok(),
            "the owner's own direct read stands"
        );
    }
}
