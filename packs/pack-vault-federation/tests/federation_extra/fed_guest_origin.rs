//! Real Gate calls on a rooted vault. Delivery admission is upstream of this projection. For
//! tests with deliveries, give the Gate a fixture declaration with the guest kind (the Store
//! hides undeclared kinds) and one write for already admitted rows. All shipped verbs run the
//! real FedBody. The shipped declaration and body are tested separately, without the fixture.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::memory::{TABLE_ENTITY, entity_draft};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Expected, KindDecl, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin, Undo,
    VerbDecl,
};
use core_vault::log::log_place;
use pack_vault_federation::delivery_ledger::{
    Delivery, guest_actor_id, guest_entity_body, parse_guest_entity, project_delivery_origin,
};
use pack_vault_federation::forms::{GuestActorSeen, GuestOrigin, ReadAnswer, names};
use pack_vault_federation::{EFFECT_ROWS, FedBody, body, declaration, kinds, verbs};
use proofs_host::{Build, Vault};

type Admitted = Delivery<Place, Id, Id>;
const DELIVER: Name = Name::new("fed.fixture.deliver");

fn vault() -> Vault {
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
    let deliveries = WithDeliveries {
        pin: fixture.pin(),
        fed: body(),
    };
    let mut vault = Vault::open(Build::default().with_pack(fixture.clone(), deliveries));
    vault.install(&fixture);
    vault
}

struct WithDeliveries {
    pin: Pin,
    fed: FedBody,
}

impl CompiledBody for WithDeliveries {
    fn pin(&self) -> Pin {
        self.pin.clone()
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
            return self.fed.call(name, cx, view, input, core);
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
            return self.fed.reads_input(verb, input);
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
        self.fed.hook(hook, cx, view, point)
    }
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

/// Who made a delivery is kept as its facts say, one guest for each vault, epoch and record, and shown at its place.
#[test]
fn a_guest_is_the_facts_of_a_delivery_and_is_shown_at_its_place() {
    let mut v = vault();
    let [garden, orchard] =
        ["garden", "orchard"].map(|name| v.start_project(name, log_place().world));
    let east = delivery(id("east"), garden);
    let later = Delivery {
        epoch: 2,
        ..east.clone()
    };
    let west = delivery(id("west"), garden);
    let elsewhere = delivery(id("east"), orchard);
    for d in [&east, &later, &west] {
        let (): () = v.owner(DELIVER, &(d, "Sam"), d.place);
    }
    v.reopen();
    let mut here = [&east, &later, &west].map(expected).to_vec();
    here.sort_by_key(|guest| (guest.origin, guest.actor_id));
    assert_eq!(read(&mut v, garden).guests, here);
    assert_eq!(read(&mut v, log_place()).guests, here);
    assert!(read(&mut v, orchard).guests.is_empty());

    // A body speaks for the guest of its own key alone, with every fact as it was delivered.
    let guest = project_delivery_origin(&elsewhere, "Sam");
    let body = guest_entity_body(&guest);
    let seen = |id, body: &_| parse_guest_entity(id, orchard, body);
    assert_eq!(seen(guest.actor_id, &body), Some(expected(&elsewhere)));
    assert_eq!(seen(expected(&west).actor_id, &body), None);
    for (fact, other) in [
        ("grant_epoch", "2".to_string()),
        ("record", id("another").to_hex()),
        ("pact", "not hex".into()),
    ] {
        let changed = body.clone().with(fact, other);
        assert_eq!(seen(guest.actor_id, &changed), None, "{fact}");
    }
    let mut renamed = body.clone();
    renamed.label = "Robin".into();
    assert_eq!(seen(guest.actor_id, &renamed), None);
}
