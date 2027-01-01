//! The pact checks mirror the contract of Grant's fold. These tests can
//! exercise the value rules before a delivery or a signed pact exists.

mod delivery;
mod envelopes;
mod succession;

use crate::declaration;
use crate::delivery_ledger::{Delivery, peer_delete_admitted};
use crate::diverged_copy_ask::{
    DIVERGED_COPY_PRODUCER, OpenAsk, ask_event, ask_event_typed, copy_of_ask_event,
    parse_ask_event_typed, settled_asks, settled_asks_for_producer,
};
use crate::inquiry_edge::{
    JoinRecord, JoinRetryProof, JoinStep, RecordedAnswer, answer_for_records, join_step_verified,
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
    #[test]
    fn a_narrowing_that_drops_shares_goes_deeper_or_drops_powers_stays_within_the_ceiling(
        a in side(), b in side(), keep in proptest::collection::vec(any::<(bool, bool, bool)>(), 10)
    ) {
        let ceiling = terms_of(1, a.clone(), b.clone());
        let pick = |from: &BTreeSet<PactShare>, offset: usize| -> BTreeSet<PactShare> {
            from.iter()
                .zip(&keep[offset..])
                .filter_map(|(share, &(retain, deeper, drop_power))| {
                    retain.then(|| narrower(share, deeper, drop_power))
                })
                .collect()
        };
        let narrowed = terms_of(1, pick(&a, 0), pick(&b, 5));
        prop_assert_eq!(check_narrow(&narrowed, &ceiling), Ok(()));
        prop_assert_eq!(check_narrow(&ceiling, &ceiling), Ok(()));
    }

    #[test]
    fn a_share_at_a_place_the_ceiling_does_not_hold_is_no_narrowing(
        a in side(), b in side(), powers in powers(), project in proptest::option::of(0u8..2)
    ) {
        let ceiling = terms_of(1, a.clone(), b.clone());
        let outside = PactShare {
            place: place(7, project),
            powers,
        };
        let with = |side: &BTreeSet<PactShare>| {
            side.iter()
                .cloned()
                .chain([outside.clone()])
                .collect::<BTreeSet<_>>()
        };
        prop_assert!(check_narrow(&terms_of(1, with(&a), b.clone()), &ceiling).is_err());
        prop_assert!(check_narrow(&terms_of(1, a.clone(), with(&b)), &ceiling).is_err());
    }

    #[test]
    fn the_same_shares_under_another_epoch_or_opening_are_no_narrowing(a in side(), b in side(), epoch in 2u64..9) {
        let ceiling = terms_of(1, a.clone(), b.clone());
        prop_assert!(check_narrow(&terms_of(epoch, a.clone(), b.clone()), &ceiling).is_err());
        let other = PactTerms {
            opening: id("another opening"),
            ..ceiling.clone()
        };
        prop_assert!(check_narrow(&other, &ceiling).is_err());
    }

    #[test]
    fn a_rescope_is_for_the_next_epoch_only_and_never_for_an_ended_pact(
        current in prop_oneof![0u64..5, Just(u64::MAX)],
        offered in prop_oneof![0u64..7, Just(u64::MAX)]
    ) {
        for state in [PactState::Offered, PactState::Live, PactState::Suspended] {
            prop_assert_eq!(
                check_rescope(state, current, offered).is_ok(),
                current.checked_add(1) == Some(offered)
            );
        }
        for ended in [PactState::Disconnected, PactState::Dissolved] {
            prop_assert!(check_rescope(ended, current, offered).is_err());
        }
    }

    #[test]
    fn terms_are_one_offer_whoever_writes_them_and_are_kept_only_when_they_hold(
        a in side(), b in side(), epoch in 1u64..9
    ) {
        let ours = terms_of(epoch, a.clone(), b.clone());
        let theirs = PactTerms::new(
            id("opening"),
            epoch,
            (party("vault-b"), b.clone()),
            (party("vault-a"), a.clone()),
        );
        prop_assert_eq!(offer_id(&ours), offer_id(&theirs));
        prop_assert_eq!(ours.pact_id(), theirs.pact_id());
        prop_assert_eq!(check_terms(&ours), Ok(()));
        prop_assert!(matches!(
            check_terms(&terms_of(0, a.clone(), b.clone())),
            Err(TermsFault::Malformed(_))
        ));
        let alone = PactTerms {
            parties: [party("vault-a"), party("vault-a")],
            ..ours.clone()
        };
        prop_assert!(matches!(check_terms(&alone), Err(TermsFault::Malformed(_))));
        let mut base = a.clone();
        base.insert(PactShare {
            place: Place::whole_world(id("world")),
            powers: [GuestPower::Read].into(),
        });
        prop_assert!(matches!(
            check_terms(&terms_of(epoch, base, b)),
            Err(TermsFault::Malformed(_))
        ));
    }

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

    #[test]
    fn marks_due_is_invariant_under_arbitrary_pact_permutations(
        pacts in proptest::collection::vec(arb_pact_places(), 0..8),
        marked in proptest::collection::btree_set(0u8..8, 0..4),
        order in proptest::collection::vec(any::<prop::sample::Index>(), 8),
    ) {
        let baseline = marks_due(&pacts, &marked);
        let mut permuted = pacts;
        for i in (1..permuted.len()).rev() {
            permuted.swap(i, order[i].index(i + 1));
        }
        for pact in &mut permuted {
            pact.places.reverse();
        }
        prop_assert_eq!(marks_due(&permuted, &marked), baseline);
    }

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
}

fn axis_opt(tag: &'static str) -> impl Strategy<Value = Axis> {
    proptest::option::of(0u8..3).prop_map(move |v| match v {
        None => Axis::Whole,
        Some(n) => Axis::One(id(&format!("{tag}-{n}"))),
    })
}

fn four_axis_share() -> impl Strategy<Value = PactShare> {
    let power_set = prop_oneof![1=>Just(BTreeSet::new()),3=>powers()];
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

fn share_at(
    world: Id,
    facet: Axis,
    relationship: Axis,
    project: Axis,
    powers: &BTreeSet<GuestPower>,
) -> PactShare {
    PactShare {
        place: Place {
            world,
            facet,
            relationship,
            project,
        },
        powers: powers.clone(),
    }
}

#[test]
fn a_ceiling_must_cover_all_powers_with_one_share() {
    use Axis::{One, Whole};
    let [a, b] = ["a", "b"].map(id);
    let [f, g, r, s, p, q] = ["f", "g", "r", "s", "p", "q"].map(|label| One(id(label)));
    let read = [GuestPower::Read].into();
    let propose = [GuestPower::Propose].into();
    let both = [GuestPower::Read, GuestPower::Propose].into();
    let none = BTreeSet::new();
    let ceiling = [
        share_at(a, f, Whole, Whole, &read),
        share_at(a, f, Whole, Whole, &propose),
        share_at(a, g, r, Whole, &both),
        share_at(a, Whole, s, p, &read),
        share_at(b, f, r, q, &none),
    ]
    .into();
    let index = CeilingIndex::from_shares(&ceiling);
    assert!(index.covers(&share_at(a, f, r, p, &read)));
    assert!(index.covers(&share_at(a, f, r, p, &propose)));
    assert!(!index.covers(&share_at(a, f, r, p, &both)));
    for world in [a, b] {
        for facet in [Whole, f, g] {
            for relationship in [Whole, r, s] {
                for project in [Whole, p, q] {
                    for powers in [&none, &read, &propose, &both] {
                        let query = share_at(world, facet, relationship, project, powers);
                        assert_eq!(index.covers(&query), covered(&query, &ceiling), "{query:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn pact_terms_ceiling_index_handles_max_shares_fast_and_enforces_outbound_only_narrow() {
    use crate::pact_terms::{SHARES_MAX, check_narrow_for_party};
    use Axis::{One, Whole};
    let [a, b] = ["a", "b"].map(id);
    let rel = One(id("relationship"));
    let read = [GuestPower::Read].into();
    let propose = [GuestPower::Propose].into();
    let both = [GuestPower::Read, GuestPower::Propose].into();
    let mut ceiling = terms_of(1, BTreeSet::new(), BTreeSet::new());
    let mut narrower = ceiling.clone();
    let x = ceiling.party_of(&id("vault-a")).unwrap();
    let y = 1 - x;
    for i in 0..64 {
        let f = One(id(&format!("facet-{i}")));
        for j in 0..64 {
            let p = One(id(&format!("project-{j}")));
            let r = if (i + j) % 2 == 0 { rel } else { Whole };
            let powers = if j % 3 == 0 { &read } else { &both };
            ceiling.shows[x].insert(share_at(a, f, Whole, p, &both));
            ceiling.shows[y].insert(share_at(b, f, Whole, p, &both));
            narrower.shows[x].insert(share_at(a, f, r, p, powers));
            narrower.shows[y].insert(share_at(b, f, rel, p, &propose));
        }
    }
    assert!(ceiling.shows.iter().all(|s| s.len() == SHARES_MAX));
    assert_eq!(check_terms(&ceiling), Ok(()));
    let start = std::time::Instant::now();
    assert_eq!(check_narrow(&narrower, &ceiling), Ok(()));
    assert!(start.elapsed().as_secs() < 5);

    let allowed = |terms: &PactTerms, party| check_narrow_for_party(terms, &ceiling, party).is_ok();
    for (side, count) in [(x, 10), (x, 0), (y, 5)] {
        let mut outbound = ceiling.clone();
        outbound.shows[side] = ceiling.shows[side].iter().take(count).cloned().collect();
        assert!(allowed(&ceiling, side));
        assert!(allowed(&outbound, side));
        assert!(!allowed(&outbound, 1 - side));
        assert!(!allowed(&narrower, side));
        outbound.epoch = 2;
        assert!(!allowed(&outbound, side));
        outbound.epoch = 1;
        outbound.opening = id("other");
        assert!(!allowed(&outbound, side));
    }
    assert!(!allowed(&ceiling, 2) && !allowed(&ceiling, usize::MAX));
    let outside = share_at(a, One(id("outside")), Whole, Whole, &read);
    let mut wide = ceiling.clone();
    wide.shows[x].insert(outside.clone());
    assert!(!allowed(&wide, x));
    wide.shows[x] = narrower.shows[x].clone();
    wide.shows[x].insert(outside);
    assert!(check_narrow(&wide, &ceiling).is_err());
    wide.shows[x].remove(narrower.shows[x].last().unwrap());
    assert_eq!(wide.shows[x].len(), SHARES_MAX);
    assert!(!allowed(&wide, x));
    assert!(check_narrow(&wide, &ceiling).is_err());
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
fn stale_marks_choose_the_same_reason_across_all_pact_and_place_orders() {
    let pact = |state, last_epoch, places| PactPlaces {
        state,
        last_epoch,
        places,
    };
    let pacts = [
        pact(PactState::Live, 1, vec![1, 2, 3]),
        pact(PactState::Dissolved, 3, vec![2, 3, 4]),
        pact(PactState::Disconnected, 3, vec![3, 4, 5]),
        pact(PactState::Dissolved, 7, vec![5, 6]),
    ];
    let marked: BTreeSet<u8> = [6].into();
    let expected = [2, 3, 4, 5].map(|p| {
        let reason = if p == 2 {
            StaleReason::Dissolved
        } else {
            StaleReason::Disconnected
        };
        (p, StaleMark { reason, epoch: 3 })
    });
    let orders = all_permutations(&pacts);
    assert_eq!(orders.len(), 24);
    for mut order in orders {
        assert_eq!(marks_due(&order, &marked), expected);
        for p in &mut order {
            p.places.reverse();
        }
        assert_eq!(marks_due(&order, &marked), expected);
    }

    let mark = StaleMark {
        reason: StaleReason::Disconnected,
        epoch: 4,
    };
    let stale =
        |mark, live: &[u32]| reads_stale_in_snapshot(&10, mark, &live.iter().copied().collect());
    assert!(stale(Some(&mark), &[]));
    assert!(stale(Some(&mark), &[20]));
    assert!(!stale(Some(&mark), &[10, 20]));
    assert!(!stale(None, &[]));
    assert_eq!(admit_foreign_claim(true), ForeignClaimAdmission::Withhold);
    assert_eq!(admit_foreign_claim(false), ForeignClaimAdmission::Land);
}

#[test]
fn a_diverged_copy_ask_belongs_to_its_producer_and_owner() {
    let producer = DIVERGED_COPY_PRODUCER;
    assert_eq!(producer, "fed.diverged_copy");
    assert_eq!(ask_event("copy-a", "owner-1"), "copy-a:owner-1");
    assert_eq!(copy_of_ask_event("a:b:owner-1", "owner-1"), "a:b");
    for (copy, owner, expected) in [
        ("a:b", "c", "fed.diverged_copy|3:a:b|c"),
        ("a", "b:c", "fed.diverged_copy|1:a|b:c"),
        (
            "proj:1|sub:2",
            "owner:1",
            "fed.diverged_copy|12:proj:1|sub:2|owner:1",
        ),
    ] {
        assert_eq!(ask_event_typed(producer, copy, owner), expected);
        assert_eq!(
            parse_ask_event_typed(expected),
            Some((producer, copy, owner))
        );
    }
    for invalid in [
        "legacy:owner-1",
        "fed.diverged_copy|03:abc|owner-1",
        "fed.diverged_copy|99:abc|owner-1",
        "fed.diverged_copy|1:é|owner-1",
    ] {
        assert_eq!(parse_ask_event_typed(invalid), None);
    }
    let ask = |event, owner: &str, acknowledged| OpenAsk {
        event,
        owner: Some(owner.into()),
        acknowledged,
    };
    let gone = |p, o| ask_event_typed(p, "a:b:gone", o);
    let open = [
        ask(
            ask_event_typed(producer, "a:b", "owner-1"),
            "owner-1",
            false,
        ),
        ask(gone(producer, "owner-1"), "owner-1", false),
        ask(gone("other.producer", "owner-1"), "owner-1", false),
        ask(ask_event("a:b:gone", "owner-1"), "owner-1", false),
        ask(gone(producer, "owner-2"), "owner-2", true),
        ask(gone(producer, "owner-1"), "owner-2", false),
    ];
    assert_eq!(
        settled_asks_for_producer(&open, &["a:b".into()], producer),
        [1]
    );
    assert_eq!(settled_asks(&open[3..4], &[]), [0]);
}

#[test]
fn join_replay_binds_the_seat_receipt_and_terms() {
    let proof = JoinRetryProof {
        invitee_seat: [0x11; 32],
        first_receipt_id: [0x22; 32],
        terms_digest: [0x33; 32],
    };
    assert_eq!(
        join_step_verified(&JoinRecord::Pending, &proof),
        Ok(JoinStep::Apply)
    );
    assert!(join_step_verified(&JoinRecord::AcceptedWithoutLog, &proof).is_err());
    let accepted = JoinRecord::Accepted(proof.clone());
    assert_eq!(
        join_step_verified(&accepted, &proof),
        Ok(JoinStep::AnswerAgain)
    );
    for different in [
        JoinRetryProof {
            invitee_seat: [0x99; 32],
            ..proof.clone()
        },
        JoinRetryProof {
            first_receipt_id: [0x99; 32],
            ..proof.clone()
        },
        JoinRetryProof {
            terms_digest: [0x99; 32],
            ..proof
        },
    ] {
        assert!(join_step_verified(&accepted, &different).is_err());
    }
}

#[test]
fn task_only_statements_are_absent_from_records_and_transport_bytes() {
    let marker = "private-task-only-statement-9225";
    for private in [false, true] {
        let answer: RecordedAnswer<String> = RecordedAnswer {
            statements: vec![marker.into()],
            statements_withheld: false,
            kept_for_asking_task_only: private,
        };
        let scrubbed = answer.scrub_for_transport();
        assert_eq!(scrubbed.statements_withheld, private);
        assert_eq!(scrubbed.kept_for_asking_task_only, private);
        assert_eq!(scrubbed.statements.is_empty(), private);
        assert_eq!(
            scrubbed,
            answer_for_records(answer.statements.clone(), private)
        );
        let bytes = postcard::to_allocvec(&scrubbed).unwrap();
        assert_eq!(
            bytes.windows(marker.len()).any(|w| w == marker.as_bytes()),
            !private
        );
        if !private {
            assert_eq!(scrubbed, answer);
        }
    }
}

fn delivered<R>(record: R, sender: u8) -> Delivery<u8, R, u8> {
    Delivery {
        record,
        pact: [1; 32],
        epoch: 1,
        grant: 1,
        source_vault: [sender; 32],
        digest: [0; 32],
        place: 10,
    }
}

#[test]
fn a_delete_asked_by_a_peer_for_a_row_that_peer_did_not_deliver_is_refused_on_values() {
    let ledger = [delivered(1u32, 7), delivered(2, 8)];
    let admit = |record, grant, only_own| {
        peer_delete_admitted(&ledger, &[7; 32], &grant, &record, only_own)
    };
    assert_eq!(admit(1, 1, true), Ok(()));
    for (record, grant) in [(2, 1), (1, 2), (3, 1)] {
        let refusal = admit(record, grant, true).unwrap_err();
        assert!(refusal.contains("fed.peer_delete.only_own_delivery"));
    }
    assert_eq!(admit(2, 1, false), Ok(()));
}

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
fn the_question_before_a_hold_reads_every_declared_verbs_form_and_nothing_longer() {
    use crate::forms::{AcceptArgs, EndArgs, InviteRef, LinkArgs, OfferArgs, OfferRef, RedeemArgs};
    use crate::verbs;
    use core_pack_api::CompiledBody;
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::grant::PactEndKind;
    use core_pack_api::forms::{FormNames, Walked};
    use proofs_host::openings::plain;
    let mut probe = FormNames::default();
    crate::forms(&mut probe);
    let d = declaration();
    probe.against(&d).unwrap();
    for (name, kind) in probe.0 {
        assert!(matches!(kind, Walked::Form(_)), "{name} needs a typed form");
    }

    let shown = PactShare {
        place: place(0, Some(0)),
        powers: [GuestPower::Read].into(),
    };
    let terms = terms_of(1, [shown].into(), BTreeSet::new());
    let link = LinkArgs {
        here: id("here"),
        vault: id("vault-b"),
        there: id("there"),
    };
    let invite = InviteRef { link: id("link") };
    let offer = id("offer");
    let make = |terms| plain(&OfferArgs { terms });
    let redeem = |terms| {
        plain(&RedeemArgs {
            link: invite.link,
            terms,
        })
    };
    let end = EndArgs {
        pact: terms.pact_id(),
        kind: PactEndKind::Disconnect,
    };
    let forms = [
        (verbs::OFFER_MAKE, make(terms.clone())),
        (verbs::OFFER_WITHDRAW, plain(&OfferRef { offer })),
        (verbs::INVITE_MAKE, plain(&invite)),
        (verbs::INVITE_REVOKE, plain(&invite)),
        (verbs::INVITE_REDEEM, redeem(terms.clone())),
        (verbs::ACCEPT, plain(&AcceptArgs { offer })),
        (verbs::END, plain(&end)),
        (verbs::LINK_PUT, plain(&link)),
        (verbs::LINK_CONFIRM, plain(&link)),
        (verbs::LINK_REMOVE, plain(&link)),
        (verbs::READ, plain(&())),
    ];
    let body = crate::body();
    assert_eq!(body.pin(), d.pin());
    assert_eq!(forms.len(), d.verbs.len());
    for ((name, mut frame), verb) in forms.into_iter().zip(d.verbs) {
        assert_eq!(name, verb.name);
        assert!(body.reads_input(&name, &frame.encode()), "{name}");
        frame.args.push(7);
        assert!(
            !body.reads_input(&name, &frame.encode()),
            "{name} with trailing data"
        );
    }
    let mut keyed = terms;
    keyed.parties[0].key = vec![7];
    for bad in [keyed, terms_of(1, BTreeSet::new(), BTreeSet::new())] {
        assert!(!body.reads_input(&verbs::OFFER_MAKE, &make(bad.clone()).encode()));
        assert!(!body.reads_input(&verbs::INVITE_REDEEM, &redeem(bad).encode()));
    }
    assert!(!body.reads_input(&Name::new("fed.no_such_verb"), &plain(&()).encode()));
}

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
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::{GrantBasis, GrantId};
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
    use core_pack_api::{BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall};
    use proofs_host::models::{Rows, call_of_a_person};
    use proofs_host::openings::plain;
    struct Owner {
        nested: bool,
    }
    impl CoreCalls for Owner {
        fn grant_basis(&self) -> GrantBasis {
            GrantBasis::Owner {
                grant: GrantId(super::id("grant")),
            }
        }
        fn called_by_a_body(&self) -> bool {
            self.nested
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
            unreachable!()
        }
        fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            unreachable!()
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!()
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!()
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!()
        }
    }
    // The Gate rejects nested selection earlier. Exercise the compiled body
    // directly to check its independent Owner decision as well.
    #[test]
    fn a_nested_bodys_read_of_offers_invites_and_links_is_not_the_owners_own_call() {
        let place = Place::whole_world(super::id("world"));
        let cx = call_of_a_person(place, 1, Default::default());
        let frame = plain(&()).encode();
        let read = |nested| {
            body().call(
                &verbs::READ,
                &cx,
                &Rows::default(),
                &frame,
                &Owner { nested },
            )
        };
        assert_eq!(read(true).unwrap_err().word, words::OWNER_ONLY);
        assert!(read(false).is_ok());
    }
}
