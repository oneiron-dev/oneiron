//! A rooted vault on disk. Only the account and capacity observations are fixtures;
//! both reads go through the Gate with the same person's proof. No filler is installed.

use core_gate::core_body::part_a::setting::{READ, SET};
use core_gate::types::{CallAnswer, Receipt};
use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::{Id, Purpose, register::Name};
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::{SettingPlace, SlotStanding, Source, Value, ValueInForce};
use core_pack_api::rows::scope::Place;
use pack_model_routing::forms::{
    CallKind, Locality, Model, Offer, OfferAble, OfferRoute, OfferRow, OffersAsked,
    OffersShownOnRoutes, PaidBy, PassedOver, Provider, RowsChanged, Unable,
};
use pack_model_routing::job_offer::*;
use pack_model_routing::{body, declaration, keys, kinds, verbs};
use proofs_host::{Build, LetIn, Vault, done, setting_key_power};
use serde::{Serialize, de::DeserializeOwned};
use std::cell::RefCell;
use std::collections::BTreeMap;

// Route-safe offer keys, requested models and available starts.
const MODELS: [(&str, &str, u32); 6] = [
    ("ember", "ember/Ember 1.1", 8),
    ("grok", "grok/Grok 4.7", 4),
    ("wonder", "wonder/Wonder Full", 6),
    ("astra", "astra/Astra", 8),
    ("opus", "opus/Opus 5.5", 6),
    ("neon", "neon/Neon", 4),
];

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("model-routing.tests"), &[b"house"]))
}

fn list(names: &[&str]) -> Value {
    Value::List(
        names
            .iter()
            .map(|name| Value::Text((*name).into()))
            .collect(),
    )
}

fn rules() -> BTreeMap<String, Value> {
    BTreeMap::from([
        (
            "build.easy".into(),
            list(&["ember", "grok", "wonder", "astra"]),
        ),
        ("build.medium".into(), list(&["wonder", "astra"])),
        ("build.hard".into(), list(&["opus", "neon", "astra"])),
        ("build.hardest".into(), list(&["astra", "opus"])),
    ])
}

fn put(vault: &mut Vault, verb: Name, row: &impl Serialize) {
    let changed: RowsChanged = vault.owner(verb, row, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

fn populate(vault: &mut Vault) {
    let provider = Provider {
        name: "house".into(),
        filler: Name::new("offline"),
        locality: Locality::ThirdParty,
        host: Some("house.invalid".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".into())]),
        requests_a_minute: 0,
        cache: Default::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    put(vault, verbs::PROVIDER_PUT, &provider);
    for (name, model, _) in MODELS {
        let row = Model {
            id: model.into(),
            kinds: vec![CallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: 4096,
            max_output_tokens: 512,
            prices: Default::default(),
            descriptions: [model.into(), String::new(), String::new(), String::new()],
            scores: vec![],
            retires_at: None,
            abilities: vec![],
        };
        put(vault, verbs::MODEL_PUT, &row);
        let offer = Offer {
            name: name.into(),
            model: row.id,
            provider: provider.name.clone(),
            wire_model: name.into(),
            kinds: row.kinds,
            paid: if name == "astra" {
                PaidBy::Plan
            } else {
                PaidBy::Free
            },
        };
        put(vault, verbs::OFFER_PUT, &offer);
    }
}

fn observations(vault: &mut Vault) -> BTreeMap<String, OfferFacts> {
    let mut offers = BTreeMap::new();
    for (key, row) in vault.stored_rows() {
        if key.table != kinds::OFFER {
            continue;
        }
        let offer: OfferRow = row.read_in_form().unwrap();
        let &(family, _, room) = MODELS.iter().find(|m| m.0 == offer.name).unwrap();
        offers.insert(
            offer.name,
            OfferFacts {
                account: format!("account-{family}"),
                revision: row.version(),
                gate_open: true,
                allowed_needs: vec!["source".into()],
                quota_left: 20,
                model_room: room,
                family: family.into(),
                reviewer: Some("review".into()),
                subscription: (offer.paid == PaidBy::Plan).then_some(AccountTime {
                    seconds_left: 6,
                    in_use: 1,
                    concurrent_cap: 4,
                }),
                cost_micro_usd: if offer.paid == PaidBy::Plan { 7 } else { 0 },
            },
        );
    }
    vault.reopen();
    assert_eq!(offers.len(), MODELS.len());
    offers
}

// One writer of one vault slot. Its signed act, not the id of a later read, is the revision.
fn set_rules(vault: &mut Vault, roles: BTreeMap<String, Value>) -> Id {
    let (_, receipt) = done(vault.set(None, keys::ROLES, Value::Map(roles)), &SET);
    let [revision] = receipt.acts.as_slice() else {
        panic!("one signed setting.set: {receipt:?}")
    };
    revision.id()
}

struct House {
    vault: RefCell<Vault>,
    member: LetIn,
    revision: Id,
    offers: BTreeMap<String, OfferFacts>,
    total_room: u32,
}

impl House {
    fn new() -> Self {
        let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
        vault.install(&declaration());
        populate(&mut vault);
        let offers = observations(&mut vault);
        let revision = set_rules(&mut vault, rules());
        let member = vault.let_in("builder", None);
        vault.give(
            Holder::person(member.person),
            None,
            &[
                powers::READ,
                verbs::OFFERS,
                SET,
                setting_key_power(&keys::AGENT_MODELS).unwrap(),
            ],
            Reach::Vault,
        );
        Self {
            vault: RefCell::new(vault),
            member,
            revision,
            offers,
            total_room: 20,
        }
    }

    fn read<T: DeserializeOwned>(
        &self,
        verb: Name,
        args: &impl Serialize,
    ) -> Result<(T, Receipt), PlanRefusal> {
        let input = ActInput {
            args: postcard::to_allocvec(args).unwrap(),
            ..ActInput::default()
        };
        let answer =
            self.vault
                .borrow_mut()
                .call(Some(self.member.key.clone()), verb, input, home());
        let CallAnswer::Done { output, receipt } = answer else {
            return Err(PlanRefusal::NoAnswer);
        };
        assert_eq!(receipt.for_whom, Holder::person(self.member.person));
        assert_eq!(receipt.place, home());
        let (value, []) = postcard::take_from_bytes(&output).map_err(|_| PlanRefusal::NoAnswer)?
        else {
            return Err(PlanRefusal::NoAnswer);
        };
        Ok((value, receipt))
    }
}

impl Catalogue for House {
    fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
        let (setting, receipt): (ValueInForce, _) = self.read(READ, &keys::ROLES)?;
        if setting.key != keys::ROLES
            || setting.source != Source::Row(SettingPlace::Vault)
            || setting.standing != SlotStanding::Settled
        {
            return Err(PlanRefusal::NoAnswer);
        }
        Ok(LiveFacts {
            at: receipt.at,
            person: receipt.for_whom.id,
            roles: setting.value,
            rule_revision: self.revision,
            total_room: self.total_room,
            reviewers: BTreeMap::from([("review".into(), 8)]),
            offers: self.offers.clone(),
        })
    }

    fn offers(&self, asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
        self.read(verbs::OFFERS, asked).map(|(shown, _)| shown)
    }
}

fn ask(tier: Difficulty) -> JobAsk {
    JobAsk {
        role: "build".into(),
        kind: CallKind::Generate,
        need: "source".into(),
        difficulty: Some(tier),
        care: Some(Care::XHigh),
        choice: Choice::Auto,
        children: 3,
        max_ms: 1001,
        hard_cap_micro_usd: 21,
    }
}

#[test]
fn settings_drive_order() {
    let mut house = House::new();
    house.offers.get_mut("ember").unwrap().gate_open = false;
    house.offers.get_mut("opus").unwrap().model_room = 0;
    let easy = ask(Difficulty::Easy);
    let first = plan(&easy, &house).unwrap();
    assert_eq!(first.selected.offer.model, "grok/Grok 4.7");
    assert_eq!(first.selected, first.auto);
    assert_eq!(first.skips, [("ember".into(), Skip::Gate)]);

    let hard = plan(&ask(Difficulty::Hard), &house).unwrap();
    assert_eq!(hard.auto.offer.model, "neon/Neon");
    assert_eq!(hard.skips, [("opus".into(), Skip::Model)]);

    // The same role and gates, but the caller's own signed list now excludes Grok.
    let vault = house.vault.get_mut();
    vault.never_ask_for_reversible_work();
    let narrowed = vault.set_signed_at(
        Some(house.member.key.clone()),
        keys::AGENT_MODELS,
        SettingPlace::Person(house.member.person.id()),
        list(&["ember/Ember 1.1", "wonder/Wonder Full", "astra/Astra"]),
    );
    done(narrowed, &SET);
    let next = plan(&easy, &house).unwrap();
    assert_eq!(next.selected.offer.model, "wonder/Wonder Full");
    assert_eq!(next.rule_revision, first.rule_revision);
    assert_eq!(
        next.skips,
        [
            ("ember".into(), Skip::Gate),
            (
                "grok".into(),
                Skip::Catalogue(PassedOver {
                    offer: "grok".into(),
                    why: Unable::OutsideCallersModels
                })
            ),
        ]
    );
}

#[test]
fn explicit_and_auto() {
    let mut house = House::new();
    house.offers.get_mut("opus").unwrap().model_room = 0;
    let mut job = ask(Difficulty::Hard);
    job.choice = Choice::Explicit("astra".into());
    let before = house.vault.borrow().now();
    let result = plan(&job, &house).unwrap();
    assert_eq!(result.ask, job);
    assert_eq!(result.person, house.member.person.id());
    assert_eq!(result.rule_revision, house.revision);
    assert!(result.at.0 > before && result.at.0 <= house.vault.borrow().now());
    assert_eq!(result.skips, [("opus".into(), Skip::Model)]);
    assert_eq!(result.auto.offer.model, "neon/Neon");
    assert_eq!(result.auto.offer.paid, PaidBy::Free);
    assert_eq!(result.auto.route.route_name, "model.route.neon");
    assert_eq!(result.auto.occupied_seconds, None);
    assert_eq!(result.auto.concurrent_cap, None);
    assert_eq!(
        result.selected,
        Selection {
            offer: OfferAble {
                offer: "astra".into(),
                model: "astra/Astra".into(),
                provider: "house".into(),
                locality: Locality::ThirdParty,
                paid: PaidBy::Plan,
            },
            route: OfferRoute {
                offer: "astra".into(),
                route_name: "model.route.astra".into(),
                host: Some("house.invalid".into()),
            },
            account: "account-astra".into(),
            revision: house.offers["astra"].revision,
            effort: Some(Care::XHigh),
            actual_model: None,
            expected_micro_usd: 21,
            occupied_seconds: Some(6),
            concurrent_cap: Some(4),
        }
    );

    job.choice = Choice::Explicit("opus".into());
    assert_eq!(
        plan(&job, &house),
        Err(PlanRefusal::Ineligible(Skip::Model))
    );
    job.choice = Choice::Explicit("grok".into());
    assert_eq!(plan(&job, &house), Err(PlanRefusal::NotListed));
}

#[test]
fn planned_and_reported() {
    let mut house = House::new();
    let mut job = ask(Difficulty::Medium);
    job.children = 0;
    job.care = None;
    let old = plan(&job, &house).unwrap();
    assert_eq!(old.selected.offer.model, "wonder/Wonder Full");
    assert_eq!(old.rule_revision, house.revision);

    let mut changed = rules();
    changed.insert("build.medium".into(), list(&["astra", "wonder"]));
    house.revision = set_rules(house.vault.get_mut(), changed);
    let new = plan(&job, &house).unwrap();
    assert_ne!(new.rule_revision, old.rule_revision);
    assert_eq!(new.rule_revision, house.revision);
    assert!(new.at > old.at);
    assert_eq!(new.ask.children, 0);
    assert_eq!(new.ask.hard_cap_micro_usd, 21);
    assert_eq!(new.auto, new.selected);
    assert_eq!(new.selected.offer.model, "astra/Astra");
    assert_eq!(new.selected.effort, None);
    assert_eq!(new.selected.actual_model, None);
    assert_eq!(new.selected.occupied_seconds, Some(2));
    assert_eq!(new.selected.expected_micro_usd, 7);
    assert!(new.skips.is_empty());
    assert_eq!(old.selected.offer.offer, "wonder");

    // Reopen the same copy. The change stuck and planning didn't start a walk or spend room.
    let vault = house.vault.get_mut();
    assert!(
        !vault
            .stored_rows()
            .iter()
            .any(|(key, _)| key.table == kinds::FILL)
    );
    vault.reopen();
    assert_eq!(plan(&job, &house).unwrap().selected, new.selected);
}

#[test]
fn exclusions_in_setting_order_and_checked_totals() {
    let mut house = House::new();
    let mut job = ask(Difficulty::Easy);
    let ember = house.offers.get_mut("ember").unwrap();
    ember.allowed_needs.clear();
    ember.gate_open = false;
    house.offers.get_mut("grok").unwrap().reviewer = Some(String::new());
    house.offers.get_mut("wonder").unwrap().quota_left = 2;
    job.hard_cap_micro_usd = 20;
    assert_eq!(
        plan(&job, &house),
        Err(PlanRefusal::Exhausted(vec![
            ("ember".into(), Skip::Data),
            ("grok".into(), Skip::Reviewer),
            ("wonder".into(), Skip::Quota),
            ("astra".into(), Skip::Cost),
        ]))
    );

    job.choice = Choice::Explicit("astra".into());
    job.max_ms = 2001;
    house.total_room = 2;
    assert_eq!(
        plan(&job, &house),
        Err(PlanRefusal::Ineligible(Skip::Total))
    );
    house.total_room = 20;
    assert_eq!(
        plan(&job, &house),
        Err(PlanRefusal::Ineligible(Skip::Account))
    );
    job.max_ms = 1000;
    job.hard_cap_micro_usd = u64::MAX;
    house.offers.get_mut("astra").unwrap().cost_micro_usd = u64::MAX;
    assert_eq!(plan(&job, &house), Err(PlanRefusal::Ineligible(Skip::Cost)));
}
