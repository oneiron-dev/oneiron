//! The declaration, and the pack's rules on values: what a narrowing may do against a ceiling, an epoch's order,
//! the terms an offer keeps, and the two halves of the gate's sentence 6 that no row can prove before a delivery
//! exists. Grant's own fold of a pact is not reachable from a pack's contract and its moves are filled only by
//! signed acts, so these properties hold the pack's functions to the fold's stated rule, not to its code.

use crate::declaration;
use crate::delivery_ledger::{Delivery, peer_delete_admitted};
use crate::pact_terms::{TermsFault, check_narrow, check_rescope, check_terms, offer_id};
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
        "0.4.0 be85c085b1bcd4505937e6fcf073a1b21ec1015704135131eaf9febd19bf5bbd",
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
