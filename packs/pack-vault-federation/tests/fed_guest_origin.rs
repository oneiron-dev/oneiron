//! Real Gate calls on a rooted vault. Delivery admission is upstream of this projection. For
//! tests with deliveries, give the Gate a fixture declaration with the guest kind (the Store
//! hides undeclared kinds) and one write for already admitted rows. All shipped verbs run the
//! real FedBody. The shipped declaration and body are tested separately, without the fixture.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{GuestPower, Holder, PactParty, PactShare, PactTerms, Reach};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, entity_draft};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Expected, KindDecl, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, Undo, VerbDecl, Version,
};
use core_vault::log::log_place;
use pack_vault_federation::delivery_ledger::{
    Delivery, attribute_foreign_claim, guest_actor_id, guest_entity_body, parse_guest_entity,
    project_delivery_origin,
};
use pack_vault_federation::forms::{
    GuestActorSeen, GuestOrigin, InviteAnswer, InviteRef, LinkAnswer, LinkArgs, LinkStateSeen,
    OfferAnswer, OfferArgs, ReadAnswer, names,
};
use pack_vault_federation::received_place::project_received_guests;
use pack_vault_federation::{EFFECT_ROWS, FedBody, body, declaration, kinds, others, verbs, words};
use proofs_host::{Build, Vault, refused};
use proptest::prelude::*;

type Admitted = Delivery<Place, Id, Id>;
const DELIVER: Name = Name::new("fed.fixture.deliver");

fn fixture_declaration() -> Declaration {
    let mut fixture = declaration();
    fixture.kinds.push(KindDecl::new(
        kinds::GUEST_ACTOR,
        TABLE_ENTITY,
        Shape::Entity { document: None },
    ));
    fixture.verbs.push(VerbDecl::write(
        DELIVER,
        Name::new("fed.fixture.delivery"),
        names::NOTHING,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[EFFECT_ROWS],
    ));
    fixture
}

struct WithDeliveries(FedBody);

impl CompiledBody for WithDeliveries {
    fn pin(&self) -> Pin {
        fixture_declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name != DELIVER {
            return self.0.call(name, cx, view, input, core);
        }
        let frame: ActInput = postcard::from_bytes(input).unwrap();
        let (delivery, label): (Admitted, String) = postcard::from_bytes(&frame.args).unwrap();
        assert_eq!(delivery.place, cx.place);
        let guest = project_delivery_origin(&delivery, &label);
        let draft = entity_draft(guest.actor_id, guest.place, &guest_entity_body(&guest));
        let batch = Batch::new()
            .expect(draft.key.clone(), Expected::Absent)
            .put(draft);
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        if *verb != DELIVER {
            return self.0.reads_input(verb, input);
        }
        postcard::from_bytes::<ActInput>(input)
            .is_ok_and(|frame| postcard::from_bytes::<(Admitted, String)>(&frame.args).is_ok())
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

fn vault() -> Vault {
    let mut vault =
        Vault::open(Build::default().with_pack(fixture_declaration(), WithDeliveries(body())));
    vault.install(&fixture_declaration());
    vault
}

fn id(name: &str) -> Id {
    Id::of(Purpose::new("fed.guest_test"), &[name.as_bytes()])
}

fn delivery(source: Id, place: Place) -> Admitted {
    Delivery {
        record: id("Sam's record"),
        pact: *id("pact").as_bytes(),
        epoch: 1,
        grant: id("grant"),
        source_vault: *source.as_bytes(),
        digest: [7; 32],
        place,
    }
}

fn deliver(vault: &mut Vault, d: &Admitted) {
    let (): () = vault.owner(DELIVER, &(d, "Sam"), d.place);
}

fn expected(d: &Admitted) -> GuestActorSeen {
    let actor_id = guest_actor_id(&d.source_vault, &d.pact, d.grant, d.epoch, "Sam", d.record);
    GuestActorSeen {
        actor_id,
        external_name: "Sam".to_owned(),
        place: d.place,
        record: d.record,
        origin: GuestOrigin {
            origin_vault: d.source_vault,
            pact: d.pact,
            grant: d.grant,
            grant_epoch: d.epoch,
        },
        attributed_to: actor_id,
    }
}

fn read(vault: &mut Vault, place: Place) -> ReadAnswer {
    vault.owner(verbs::READ, &(), place)
}

#[test]
fn same_name_and_record_from_two_vaults_have_distinct_guests_and_claims() {
    let mut v = vault();
    let here = v.let_in("Sam", Some(log_place())).person;
    let first = delivery(id("east"), log_place());
    let second = delivery(id("west"), log_place());
    let mut both = vec![expected(&first), expected(&second)];
    both.sort_by_key(|guest| (guest.origin, guest.actor_id));
    assert_ne!(both[0].actor_id, both[1].actor_id);
    assert_ne!(kinds::GUEST_ACTOR, others::PERSON);
    for d in [&first, &second] {
        deliver(&mut v, d);
        let guest = project_delivery_origin(d, "Sam");
        let claim = attribute_foreign_claim(&guest, Name::new("test.color"), "blue".into());
        assert_eq!(claim.origin, guest.origin);
        assert_eq!(claim.attributed_to, expected(d).actor_id);
        assert_ne!(claim.attributed_to, EntityId(here.0));
        assert_ne!(claim.attributed_to, EntityId(id("relay")));
        assert_ne!(claim.attributed_to, EntityId(id("local agent")));
    }
    v.reopen();
    assert_eq!(read(&mut v, log_place()).guests, both);
}

#[test]
fn a_later_epoch_and_a_confirmed_person_link_leave_the_earlier_guest_intact() {
    let mut v = vault();
    let source = id("east");
    let early = delivery(source, log_place());
    let later = Delivery {
        epoch: 2,
        ..early.clone()
    };
    deliver(&mut v, &early);
    let original = read(&mut v, log_place());
    assert_eq!(original.guests, [expected(&early)]);
    deliver(&mut v, &later);
    let link = LinkArgs {
        here: v.let_in("Sam", Some(log_place())).person.0,
        vault: source,
        there: early.record,
    };
    let put: LinkAnswer = v.owner(verbs::LINK_PUT, &link, log_place());
    assert_eq!(put.state, LinkStateSeen::Proposed);
    let confirmed: LinkAnswer = v.owner(verbs::LINK_CONFIRM, &link, log_place());
    assert_eq!(confirmed.state, LinkStateSeen::ConfirmedHere);
    let now = read(&mut v, log_place());
    assert_eq!(now.links.len(), 1);
    assert_eq!(now.links[0].persons, link);
    assert_eq!(now.links[0].state, confirmed.state);
    assert_eq!(now.guests, [original.guests[0].clone(), expected(&later)]);
    assert_ne!(now.guests[0].actor_id, now.guests[1].actor_id);
}

#[test]
fn only_the_owner_reads_guests_and_only_in_the_requested_place() {
    let mut v = vault();
    let a = v.start_project("garden", log_place().world);
    let b = v.start_project("orchard", log_place().world);
    let inside = delivery(id("east"), a);
    let outside = delivery(id("west"), b);
    let rows = [
        (inside.clone(), "Sam".into()),
        (outside.clone(), "Sam".into()),
    ];
    let guests = project_received_guests(&rows, &a);
    assert_eq!(guests, [project_delivery_origin(&inside, "Sam")]);
    deliver(&mut v, &inside);
    deliver(&mut v, &outside);
    let member = v.let_in("reader", Some(log_place()));
    v.give(
        Holder::person(member.person),
        None,
        &[verbs::READ],
        Reach::Vault,
    );
    let denied = refused(v.call_signed(&member.key, verbs::READ, &(), log_place()));
    assert_eq!(denied.word, words::OWNER_ONLY);
    assert_eq!(read(&mut v, log_place()).guests.len(), 2);
    assert_eq!(read(&mut v, a).guests, [expected(&inside)]);
    assert_eq!(read(&mut v, b).guests, [expected(&outside)]);
}

#[test]
fn shipped_pin_and_the_three_original_read_fields_stay_intact() {
    let pin = declaration().pin();
    assert_eq!(pin, body().pin());
    assert_eq!(pin.version, Version::new(0, 1, 0));
    assert_eq!(
        hex::encode(&pin.hash.0),
        "a3abce2e26a1d34791ad19d3cf0cfc9cfcb87d3506b0a5a29e2dbd5c35357d32"
    );
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    let place = v.start_project("garden", log_place().world);
    let share = PactShare {
        place,
        powers: [GuestPower::Read].into(),
    };
    let party = |vault| PactParty {
        vault,
        key: Vec::new(),
    };
    let terms = PactTerms::new(
        id("opening"),
        1,
        (party(id("east")), [share].into()),
        (party(id("west")), Default::default()),
    );
    let made: OfferAnswer = v.owner(verbs::OFFER_MAKE, &OfferArgs { terms }, log_place());
    let invite = InviteRef { link: id("invite") };
    let invited: InviteAnswer = v.owner(verbs::INVITE_MAKE, &invite, log_place());
    let link = LinkArgs {
        here: v.let_in("Sam", Some(log_place())).person.0,
        vault: id("east"),
        there: id("Sam there"),
    };
    let put: LinkAnswer = v.owner(verbs::LINK_PUT, &link, log_place());
    let shown = read(&mut v, log_place());
    assert_eq!(shown.offers[0].offer, made.offer);
    assert_eq!(shown.invites[0].link, invited.link);
    assert_eq!(shown.links[0].persons, link);
    assert_eq!(shown.links[0].state, put.state);
    assert!(shown.guests.is_empty());
}

proptest! {
    #[test]
    fn guest_facts_round_trip_only_under_their_own_key(
        vault in any::<[u8; 32]>(),
        pact in any::<[u8; 32]>(),
        epoch in any::<u64>(),
        name in any::<String>(),
    ) {
        let d = Admitted {
            source_vault: vault,
            pact,
            epoch,
            ..delivery(id("east"), log_place())
        };
        let guest = project_delivery_origin(&d, &name);
        let body = guest_entity_body(&guest);
        let seen = parse_guest_entity(guest.actor_id, d.place, &body).unwrap();
        prop_assert_eq!(seen.external_name, name);
        prop_assert_eq!(seen.origin, expected(&d).origin);
        prop_assert_eq!(seen.attributed_to, guest.actor_id);
        prop_assert_eq!(seen.record, d.record);
        let changed = body.with("grant_epoch", (epoch ^ 1).to_string());
        prop_assert!(parse_guest_entity(guest.actor_id, d.place, &changed).is_none());
    }
}
