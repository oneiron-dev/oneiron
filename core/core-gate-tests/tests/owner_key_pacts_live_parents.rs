//! Regression tests for causal liveness at parents (`known_live_at_parents`) on delegated pact
//! moves:
//! 1. Peer-ended (`Disconnected` / `Dissolved`) pacts (both in-order and out-of-order) refuse
//!    delegated `PACT_RESIGN` and delegated local `PACT_END_V2` (`PACT_NOT_STANDING`) without
//!    mutating `pact.moves` or advancing `epoch`, under both `Named` and `SettingOpen` openings.
//! 2. Unrelated / unmatching peer-proof endings do not kill a live pact.
//! 3. Suspended pacts (conflicting signed terms at the highest known epoch) refuse delegated moves
//!    until a higher epoch resolves the suspension.
//! 4. Legacy `pact_make` pacts respect `d.history`: blind disconnect refuses `PACT_NOT_STANDING`,
//!    concurrent Owner `PACT_END` + delegated `PACT_END_V2` converge identically in both fold
//!    orders, and a delegated `PACT_END_V2` knowing `PACT_END` refuses `PACT_NOT_STANDING`.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{
    GrantId, GuestPower, OwnerAccess, PURPOSE_PACT_ENDING, PURPOSE_PACT_TERMS, PactEndKind,
    PactEnding, PactId, PactParty, PactProof, PactShare, PactState, PactTerms,
};
use core_grant::fold::{
    FirstGrants, Handed, PactEnd, PactMake, SignerProves, act_kinds, fold_act_proved_rooted_opened,
    payload,
};
use core_grant::pact::{PactEndProof, PactEndV2, PactSignedTerms};
use core_grant::role_table::default_role_table;
use core_grant::{GrantPart, words};
use core_people::{HowProved, PeoplePart, PersonId, PersonKind, Rooting};
use core_rows::scope::{Moment, Place};
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore};
use core_vault::{ActBody, ActId, SignedAct};
use std::collections::BTreeSet;

const P: Purpose = Purpose::new("grant.pact.live_parents_regression");

fn tid(label: &str) -> Id {
    Id::of(P, &[label.as_bytes()])
}

struct Fixture {
    part: GrantPart,
    people: PeoplePart,
    ks: Keystore,
    owner: PersonId,
    owner_key: KeyHandle,
    delegate: PersonId,
    delegate_key: KeyHandle,
    peer_key: KeyHandle,
    stranger_key: KeyHandle,
    ours: Id,
    peer: Id,
    first_act: ActId,
    seq: u64,
}

impl Fixture {
    fn new() -> Self {
        let mut ks = Keystore::in_memory();
        let owner_key = ks.generate();
        let delegate_key = ks.generate();
        let peer_key = ks.generate();
        let stranger_key = ks.generate();
        let owner = PersonId(tid("owner"));
        let delegate = PersonId(tid("delegate"));
        let mut people = PeoplePart::default();
        people.admit(owner, PersonKind::Human);
        people.admit(delegate, PersonKind::Human);
        let mut fx = Self {
            part: GrantPart::default(),
            people,
            ks,
            owner,
            owner_key,
            delegate,
            delegate_key,
            peer_key,
            stranger_key,
            ours: tid("vault-a"),
            peer: tid("vault-b"),
            first_act: ActId(tid("placeholder")),
            seq: 0,
        };
        let first = fx.sign(
            owner_key,
            act_kinds::FIRST_GRANTS,
            payload(&FirstGrants::of_build(owner, vec![])),
        );
        fx.first_act = first.id();
        fx.fold_as(&first, owner, &BTreeSet::new(), || OwnerAccess::Closed)
            .expect("first grants");
        fx
    }

    fn sign(&mut self, key: KeyHandle, kind: Name, payload: Vec<u8>) -> SignedAct {
        self.seq += 1;
        let body = ActBody {
            vault: None,
            kind,
            payload,
            signer: self.ks.public(&key).expect("pub"),
            seq: self.seq,
            parents: vec![],
            at: Moment(100 + self.seq),
            actor: None,
        };
        SignedAct::sign(body, &self.ks, &key).expect("sign")
    }

    fn fold_into(
        &self,
        part: &mut GrantPart,
        act: &SignedAct,
        actor: PersonId,
        history: &BTreeSet<ActId>,
        opening: impl FnOnce() -> OwnerAccess,
    ) -> Result<(), Refusal> {
        let role_table = default_role_table();
        let chain = ParentChain::default();
        let handed = Handed {
            people: &self.people,
            role_table: &role_table,
            chain: &chain,
            history,
            rooting: Rooting::None,
        };
        let proves = SignerProves::Person {
            actor,
            by: HowProved::OwnKey,
            owner_grade: true,
        };
        fold_act_proved_rooted_opened(part, act, &proves, &handed, Some(self.owner), opening)
    }

    fn fold_as(
        &mut self,
        act: &SignedAct,
        actor: PersonId,
        history: &BTreeSet<ActId>,
        opening: impl FnOnce() -> OwnerAccess,
    ) -> Result<(), Refusal> {
        let mut next = self.part.clone();
        self.fold_into(&mut next, act, actor, history, opening)?;
        self.part = next;
        Ok(())
    }

    fn terms_at(&self, tag: &str, epoch: u64, world_label: &str) -> PactTerms {
        let ours_party = PactParty {
            vault: self.ours,
            key: self
                .ks
                .public(&self.owner_key)
                .unwrap()
                .to_stored()
                .to_vec(),
        };
        let peer_party = PactParty {
            vault: self.peer,
            key: self.ks.public(&self.peer_key).unwrap().to_stored().to_vec(),
        };
        let share: BTreeSet<PactShare> = [PactShare {
            place: Place::whole_world(tid(world_label)),
            powers: [GuestPower::Read].into(),
        }]
        .into();
        PactTerms::new(
            tid(tag),
            epoch,
            (ours_party, share.clone()),
            (peer_party, share),
        )
    }

    fn terms(&self, tag: &str, epoch: u64) -> PactTerms {
        self.terms_at(tag, epoch, "world-a")
    }

    fn signed_terms(&self, terms: PactTerms) -> PactSignedTerms {
        let msg = terms.signed_bytes();
        let p_ours = PactProof {
            vault: self.ours,
            signature: self
                .ks
                .sign(&self.owner_key, PURPOSE_PACT_TERMS, &msg)
                .unwrap()
                .to_stored(),
        };
        let p_peer = PactProof {
            vault: self.peer,
            signature: self
                .ks
                .sign(&self.peer_key, PURPOSE_PACT_TERMS, &msg)
                .unwrap()
                .to_stored(),
        };
        PactSignedTerms {
            peer_vault: self.peer,
            terms,
            proofs: [p_ours, p_peer],
        }
    }

    fn peer_end_act(
        &mut self,
        pact: PactId,
        kind: PactEndKind,
        signing_key: KeyHandle,
    ) -> SignedAct {
        let ending = PactEnding { pact, kind };
        let sig = self
            .ks
            .sign(&signing_key, PURPOSE_PACT_ENDING, &ending.signed_bytes())
            .unwrap()
            .to_stored();
        self.sign(
            self.delegate_key,
            act_kinds::PACT_END_V2,
            payload(&PactEndV2 {
                peer_vault: self.peer,
                ending,
                proof: Some(PactEndProof {
                    proof: PactProof {
                        vault: self.peer,
                        signature: sig,
                    },
                    key: self.ks.public(&signing_key).unwrap().to_stored().to_vec(),
                }),
            }),
        )
    }

    fn local_disconnect_act(&mut self, pact: PactId) -> SignedAct {
        self.sign(
            self.delegate_key,
            act_kinds::PACT_END_V2,
            payload(&PactEndV2 {
                peer_vault: self.peer,
                ending: PactEnding {
                    pact,
                    kind: PactEndKind::Disconnect,
                },
                proof: None,
            }),
        )
    }

    fn openings(&self) -> [OwnerAccess; 2] {
        [
            OwnerAccess::Named {
                grant: GrantId::of(&[b"named-opening"]),
                giver: self.owner,
            },
            OwnerAccess::SettingOpen,
        ]
    }
}

fn check_peer_ended_pacts_refuse_delegated_moves() {
    for kind in [PactEndKind::Disconnect, PactEndKind::Dissolve] {
        let expected_state = match kind {
            PactEndKind::Disconnect => PactState::Disconnected,
            PactEndKind::Dissolve => PactState::Dissolved,
        };
        for out_of_order in [false, true] {
            let mut fx = Fixture::new();
            let base_hist: BTreeSet<ActId> = [fx.first_act].into();
            let tag = format!("peer-end-{kind:?}-{out_of_order}");
            let t1 = fx.terms(&tag, 1);
            let pid = t1.pact_id();
            let match_act = fx.sign(
                fx.owner_key,
                act_kinds::PACT_MATCH,
                payload(&fx.signed_terms(t1)),
            );
            let peer_end = fx.peer_end_act(pid, kind, fx.peer_key);

            if out_of_order {
                fx.fold_as(&peer_end, fx.delegate, &base_hist, || OwnerAccess::Closed)
                    .expect("out-of-order peer-proof end folds");
                fx.fold_as(&match_act, fx.owner, &base_hist, || OwnerAccess::Closed)
                    .expect("match folds after peer-proof end");
            } else {
                fx.fold_as(&match_act, fx.owner, &base_hist, || OwnerAccess::Closed)
                    .expect("match folds");
                let after_match: BTreeSet<ActId> = [fx.first_act, match_act.id()].into();
                fx.fold_as(&peer_end, fx.delegate, &after_match, || OwnerAccess::Closed)
                    .expect("in-order peer-proof end folds");
            }

            let view_before = fx.part.pact_view(&pid).expect("pact view");
            assert_eq!(view_before.state, expected_state);
            assert_eq!(view_before.epoch, 1);
            let pact_before = fx.part.pact(&pid).expect("pact").clone();
            let knows_both: BTreeSet<ActId> = [fx.first_act, match_act.id(), peer_end.id()].into();

            for opening in fx.openings() {
                let t2 = fx.terms(&tag, 2);
                let resign = fx.sign(
                    fx.delegate_key,
                    act_kinds::PACT_RESIGN,
                    payload(&fx.signed_terms(t2)),
                );
                let err = fx
                    .fold_as(&resign, fx.delegate, &knows_both, || opening.clone())
                    .expect_err("peer-ended pact must refuse delegated PACT_RESIGN");
                assert_eq!(err.word, words::PACT_NOT_STANDING);
                assert_eq!(fx.part.pact_view(&pid).unwrap(), view_before);
                assert_eq!(fx.part.pact(&pid).unwrap().moves, pact_before.moves);

                let local_disc = fx.local_disconnect_act(pid);
                let err = fx
                    .fold_as(&local_disc, fx.delegate, &knows_both, || opening.clone())
                    .expect_err("peer-ended pact must refuse delegated local PACT_END_V2");
                assert_eq!(err.word, words::PACT_NOT_STANDING);
                assert_eq!(fx.part.pact_view(&pid).unwrap(), view_before);
                assert_eq!(fx.part.pact(&pid).unwrap().moves, pact_before.moves);
            }
        }
    }
}

fn check_concurrent_peer_end_dag_confluence() {
    for kind in [PactEndKind::Disconnect, PactEndKind::Dissolve] {
        let mut fx = Fixture::new();
        let base_hist: BTreeSet<ActId> = [fx.first_act].into();
        let tag = format!("concurrent-peer-{kind:?}");
        let t1 = fx.terms(&tag, 1);
        let pid = t1.pact_id();
        let match_act = fx.sign(
            fx.owner_key,
            act_kinds::PACT_MATCH,
            payload(&fx.signed_terms(t1)),
        );
        let peer_end = fx.peer_end_act(pid, kind, fx.peer_key);
        let t2 = fx.terms(&tag, 2);
        let resign = fx.sign(
            fx.delegate_key,
            act_kinds::PACT_RESIGN,
            payload(&fx.signed_terms(t2)),
        );
        let knows_match_only: BTreeSet<ActId> = [fx.first_act, match_act.id()].into();

        // Three causal orders where the delegate only knew PACT_MATCH (concurrent with peer_end).
        let orders: [[(&SignedAct, PersonId, &BTreeSet<ActId>, OwnerAccess); 3]; 3] = [
            [
                (&match_act, fx.owner, &base_hist, OwnerAccess::Closed),
                (
                    &resign,
                    fx.delegate,
                    &knows_match_only,
                    OwnerAccess::SettingOpen,
                ),
                (&peer_end, fx.delegate, &base_hist, OwnerAccess::Closed),
            ],
            [
                (&match_act, fx.owner, &base_hist, OwnerAccess::Closed),
                (&peer_end, fx.delegate, &base_hist, OwnerAccess::Closed),
                (
                    &resign,
                    fx.delegate,
                    &knows_match_only,
                    OwnerAccess::SettingOpen,
                ),
            ],
            [
                (&peer_end, fx.delegate, &base_hist, OwnerAccess::Closed),
                (&match_act, fx.owner, &base_hist, OwnerAccess::Closed),
                (
                    &resign,
                    fx.delegate,
                    &knows_match_only,
                    OwnerAccess::SettingOpen,
                ),
            ],
        ];
        let mut results = Vec::new();
        for seq in &orders {
            let mut part = fx.part.clone();
            for (act, actor, hist, opening) in seq {
                fx.fold_into(&mut part, act, *actor, hist, || opening.clone())
                    .expect("concurrent delegated resign folds in every order");
            }
            assert!(!part.pact(&pid).unwrap().standing);
            assert!(part.pact_view(&pid).unwrap().state.is_ended());
            results.push((
                part.pact(&pid).unwrap().clone(),
                part.pact_view(&pid).unwrap(),
            ));
        }
        assert_eq!(results[0], results[1]);
        assert_eq!(results[1], results[2]);
    }
}

fn check_suspended_pact_refuses_until_resolved() {
    let mut fx = Fixture::new();
    let base_hist: BTreeSet<ActId> = [fx.first_act].into();
    let t1a = fx.terms_at("suspend-pact", 1, "world-a");
    let t1b = fx.terms_at("suspend-pact", 1, "world-b");
    let pid = t1a.pact_id();
    assert_eq!(pid, t1b.pact_id());
    assert_ne!(t1a, t1b);

    let m1a = fx.sign(
        fx.owner_key,
        act_kinds::PACT_MATCH,
        payload(&fx.signed_terms(t1a)),
    );
    let m1b = fx.sign(
        fx.owner_key,
        act_kinds::PACT_MATCH,
        payload(&fx.signed_terms(t1b)),
    );
    fx.fold_as(&m1a, fx.owner, &base_hist, || OwnerAccess::Closed)
        .unwrap();
    fx.fold_as(&m1b, fx.owner, &base_hist, || OwnerAccess::Closed)
        .unwrap();
    assert_eq!(fx.part.pact_view(&pid).unwrap().state, PactState::Suspended);

    let pact_before = fx.part.pact(&pid).unwrap().clone();
    let knows_both: BTreeSet<ActId> = [fx.first_act, m1a.id(), m1b.id()].into();
    let t2 = fx.terms("suspend-pact", 2);
    let del_resign = fx.sign(
        fx.delegate_key,
        act_kinds::PACT_RESIGN,
        payload(&fx.signed_terms(t2.clone())),
    );
    assert_eq!(
        fx.fold_as(&del_resign, fx.delegate, &knows_both, || {
            OwnerAccess::SettingOpen
        })
        .unwrap_err()
        .word,
        words::PACT_NOT_STANDING
    );
    let del_disc = fx.local_disconnect_act(pid);
    assert_eq!(
        fx.fold_as(&del_disc, fx.delegate, &knows_both, || {
            OwnerAccess::SettingOpen
        })
        .unwrap_err()
        .word,
        words::PACT_NOT_STANDING
    );
    assert_eq!(fx.part.pact(&pid).unwrap().moves, pact_before.moves);

    // Owner lifts suspension at epoch 2; delegated resign at epoch 3 now succeeds.
    let owner_r2 = fx.sign(
        fx.owner_key,
        act_kinds::PACT_RESIGN,
        payload(&fx.signed_terms(t2)),
    );
    fx.fold_as(&owner_r2, fx.owner, &knows_both, || OwnerAccess::Closed)
        .unwrap();
    assert_eq!(fx.part.pact_view(&pid).unwrap().state, PactState::Live);
    let knows_r2: BTreeSet<ActId> = [fx.first_act, m1a.id(), m1b.id(), owner_r2.id()].into();
    let t3 = fx.terms("suspend-pact", 3);
    let del_r3 = fx.sign(
        fx.delegate_key,
        act_kinds::PACT_RESIGN,
        payload(&fx.signed_terms(t3)),
    );
    fx.fold_as(&del_r3, fx.delegate, &knows_r2, || OwnerAccess::SettingOpen)
        .expect("delegated resign succeeds once suspension is resolved");
    assert_eq!(fx.part.pact_view(&pid).unwrap().epoch, 3);
}

fn check_unmatching_peer_proof_does_not_kill_live_pact() {
    for out_of_order in [false, true] {
        for kind in [PactEndKind::Disconnect, PactEndKind::Dissolve] {
            let mut fx = Fixture::new();
            let base_hist: BTreeSet<ActId> = [fx.first_act].into();
            let tag = format!("foreign-peer-{kind:?}-{out_of_order}");
            let t1 = fx.terms(&tag, 1);
            let pid = t1.pact_id();
            let match_act = fx.sign(
                fx.owner_key,
                act_kinds::PACT_MATCH,
                payload(&fx.signed_terms(t1)),
            );
            // Valid signature by stranger_key (not the peer_key recorded in terms).
            let foreign_end = fx.peer_end_act(pid, kind, fx.stranger_key);

            if out_of_order {
                fx.fold_as(&foreign_end, fx.delegate, &base_hist, || {
                    OwnerAccess::Closed
                })
                .expect("foreign peer-proof end folds inertly");
                fx.fold_as(&match_act, fx.owner, &base_hist, || OwnerAccess::Closed)
                    .expect("match folds");
            } else {
                fx.fold_as(&match_act, fx.owner, &base_hist, || OwnerAccess::Closed)
                    .expect("match folds");
                fx.fold_as(&foreign_end, fx.delegate, &base_hist, || {
                    OwnerAccess::Closed
                })
                .expect("foreign peer-proof end folds inertly");
            }

            assert_eq!(fx.part.pact_view(&pid).unwrap().state, PactState::Live);
            let knows_both: BTreeSet<ActId> =
                [fx.first_act, match_act.id(), foreign_end.id()].into();
            let t2 = fx.terms(&tag, 2);
            let resign = fx.sign(
                fx.delegate_key,
                act_kinds::PACT_RESIGN,
                payload(&fx.signed_terms(t2)),
            );
            let named_opening = fx.openings()[0].clone();
            fx.fold_as(&resign, fx.delegate, &knows_both, || named_opening)
                .expect("unmatching peer proof must not block delegated resign");
            assert_eq!(fx.part.pact_view(&pid).unwrap().epoch, 2);
            assert_eq!(fx.part.pact_view(&pid).unwrap().state, PactState::Live);

            let local_disc = fx.local_disconnect_act(pid);
            fx.fold_as(&local_disc, fx.delegate, &knows_both, || {
                OwnerAccess::SettingOpen
            })
            .expect("unmatching peer proof must not block delegated local disconnect");
            assert_eq!(
                fx.part.pact_view(&pid).unwrap().state,
                PactState::Disconnected
            );
        }
    }
}

fn check_legacy_pact_make_blind_concurrent_and_ended() {
    // 1. Legacy pact_make NOT in d.history: delegated local PACT_END_V2 refuses PACT_NOT_STANDING.
    let mut fx = Fixture::new();
    let base_hist: BTreeSet<ActId> = [fx.first_act].into();
    let make_act = fx.sign(
        fx.owner_key,
        act_kinds::PACT_MAKE,
        payload(&PactMake {
            peer_vault: fx.peer,
        }),
    );
    let pid = PactId::of(&[&make_act.id().0.to_stored()]);
    fx.fold_as(&make_act, fx.owner, &base_hist, || OwnerAccess::Closed)
        .expect("pact_make folds");
    assert!(fx.part.pact(&pid).unwrap().standing);
    let before_blind = fx.part.pact(&pid).unwrap().clone();

    for opening in fx.openings() {
        let blind_disc = fx.local_disconnect_act(pid);
        let err = fx
            .fold_as(&blind_disc, fx.delegate, &base_hist, || opening.clone())
            .expect_err("blind delegated disconnect on pact_make must refuse");
        assert_eq!(err.word, words::PACT_NOT_STANDING);
        assert!(fx.part.pact(&pid).unwrap().standing);
        assert_eq!(fx.part.pact(&pid).unwrap(), &before_blind);
    }

    // 2. Legacy pact_make in d.history with concurrent Owner PACT_END NOT in d.history:
    //    both fold orders accept delegate_end_v2 and converge to the exact same pact state.
    let knows_make: BTreeSet<ActId> = [fx.first_act, make_act.id()].into();
    for opening in fx.openings() {
        let del_disc = fx.local_disconnect_act(pid);
        let owner_end = fx.sign(
            fx.owner_key,
            act_kinds::PACT_END,
            payload(&PactEnd { pact: pid }),
        );

        // Order A: [pact_make, delegate_end_v2, owner_pact_end]
        let mut part_a = fx.part.clone();
        fx.fold_into(&mut part_a, &del_disc, fx.delegate, &knows_make, || {
            opening.clone()
        })
        .expect("order A: delegated disconnect accepted");
        fx.fold_into(&mut part_a, &owner_end, fx.owner, &knows_make, || {
            OwnerAccess::Closed
        })
        .expect("order A: owner pact_end accepted");

        // Order B: [pact_make, owner_pact_end, delegate_end_v2]
        let mut part_b = fx.part.clone();
        fx.fold_into(&mut part_b, &owner_end, fx.owner, &knows_make, || {
            OwnerAccess::Closed
        })
        .expect("order B: owner pact_end accepted");
        fx.fold_into(&mut part_b, &del_disc, fx.delegate, &knows_make, || {
            opening.clone()
        })
        .expect("order B: concurrent delegated disconnect accepted");

        let pact_a = part_a.pact(&pid).expect("pact A");
        let pact_b = part_b.pact(&pid).expect("pact B");
        assert!(!pact_a.standing);
        assert!(!pact_b.standing);
        assert_eq!(pact_a, pact_b, "legacy pact_make orders must converge");
        assert_eq!(pact_a.moves, pact_b.moves);
        assert_eq!(part_a.pact_view(&pid), part_b.pact_view(&pid));
        assert_eq!(part_a.pact_view(&pid).unwrap().state, PactState::Dissolved);

        // Even after endings are added to a pact_make pact, peer-proof PACT_END_V2 is still
        // refused (no key record on a pact_make pact).
        let peer_end = fx.peer_end_act(pid, PactEndKind::Dissolve, fx.peer_key);
        let err = fx
            .fold_into(&mut part_a, &peer_end, fx.delegate, &knows_make, || {
                OwnerAccess::Closed
            })
            .expect_err("peer-proof end must stay refused on a pact_make pact");
        assert_eq!(err.word, words::PACT_PROOF_INVALID);
    }

    // 3. Legacy pact_make AND Owner PACT_END both in d.history:
    //    delegated local PACT_END_V2 refuses PACT_NOT_STANDING.
    let owner_end = fx.sign(
        fx.owner_key,
        act_kinds::PACT_END,
        payload(&PactEnd { pact: pid }),
    );
    fx.fold_as(&owner_end, fx.owner, &knows_make, || OwnerAccess::Closed)
        .expect("owner pact_end folds");
    let before_ended = fx.part.pact(&pid).unwrap().clone();
    let view_ended = fx.part.pact_view(&pid).unwrap();
    let knows_make_and_end: BTreeSet<ActId> = [fx.first_act, make_act.id(), owner_end.id()].into();

    for opening in fx.openings() {
        let late_disc = fx.local_disconnect_act(pid);
        let err = fx
            .fold_as(&late_disc, fx.delegate, &knows_make_and_end, || {
                opening.clone()
            })
            .expect_err("delegated disconnect knowing owner pact_end must refuse");
        assert_eq!(err.word, words::PACT_NOT_STANDING);
        assert_eq!(fx.part.pact(&pid).unwrap(), &before_ended);
        assert_eq!(fx.part.pact_view(&pid).unwrap(), view_ended);
    }

    // 4. Second delegated disconnect knowing the first delegated disconnect on a pact_make pact
    //    also refuses PACT_NOT_STANDING.
    let mut fx2 = Fixture::new();
    let base2: BTreeSet<ActId> = [fx2.first_act].into();
    let make2 = fx2.sign(
        fx2.owner_key,
        act_kinds::PACT_MAKE,
        payload(&PactMake {
            peer_vault: fx2.peer,
        }),
    );
    let pid2 = PactId::of(&[&make2.id().0.to_stored()]);
    fx2.fold_as(&make2, fx2.owner, &base2, || OwnerAccess::Closed)
        .unwrap();
    let knows_make2: BTreeSet<ActId> = [fx2.first_act, make2.id()].into();
    let first_disc = fx2.local_disconnect_act(pid2);
    fx2.fold_as(&first_disc, fx2.delegate, &knows_make2, || {
        OwnerAccess::SettingOpen
    })
    .expect("first delegated disconnect on pact_make succeeds");
    assert!(!fx2.part.pact(&pid2).unwrap().standing);
    assert_eq!(
        fx2.part.pact_view(&pid2).unwrap().state,
        PactState::Disconnected
    );
    let knows_first_disc: BTreeSet<ActId> = [fx2.first_act, make2.id(), first_disc.id()].into();
    let second_disc = fx2.local_disconnect_act(pid2);
    assert_eq!(
        fx2.fold_as(&second_disc, fx2.delegate, &knows_first_disc, || {
            OwnerAccess::SettingOpen
        })
        .unwrap_err()
        .word,
        words::PACT_NOT_STANDING
    );
}

#[test]
fn owner_key_pacts_live_parents() {
    check_peer_ended_pacts_refuse_delegated_moves();
    check_concurrent_peer_end_dag_confluence();
    check_suspended_pact_refuses_until_resolved();
    check_unmatching_peer_proof_does_not_kill_live_pact();
    check_legacy_pact_make_blind_concurrent_and_ended();
}
