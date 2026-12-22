//! Live offer pin against the real model-routing planner, real vault settings and the real
//! reporting Chat wire filler (`wire_chat`). Nothing is ever sent.

#[path = "../src/native/pick.rs"]
mod pick;

use core_gate::core_body::part_a::setting::{READ, SET};
use core_gate::types::{CallAnswer, Receipt};
use core_pack_api::ActInput;
use core_pack_api::base::{Id, Purpose, register::Name};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::{SettingPlace, SlotStanding, Source, Value, ValueInForce};
use core_pack_api::rows::scope::{Moment, Place};
use host_home as _;
use pack_model_routing::forms::{
    CacheWindows, CallKind, Here, Locality, Model, OfferAble, OfferRoute, OfferRow, OffersAsked,
    OffersShownOnRoutes, OffersWithContexts, PaidBy, PassedOver, Provider, RowsChanged, Unable,
};
use pack_model_routing::job_offer::{
    AccountTime, Care, Catalogue, Difficulty, LiveFacts, OfferFacts, PlanRefusal, Skip,
};
use pack_model_routing::{body, declaration, keys, kinds, verbs};
use pack_model_wire::Wire;
use pick::{NoPermission, Permissions, Ticket, Won, match_plan};
use proofs_host::{Build, LetIn, Vault, done, setting_key_power};
use proofs_outside_service::{Answer, Route, Service};
use serde::{Serialize, de::DeserializeOwned};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

const SERVER: &str = "model.home.arpa";
const PROVIDER: &str = "own-chat";
const ALT_PROVIDER: &str = "alt-chat";
const EMBED_PROVIDER: &str = "embed-only";

struct Seed {
    offer: &'static str,
    model: &'static str,
    family: &'static str,
    account: &'static str,
    room: u32,
    paid: PaidBy,
    outside_agent: bool,
}

const SEEDS: [Seed; 7] = [
    Seed {
        offer: "opus-v1",
        model: "opus/Opus 5.5@2026-01",
        family: "opus",
        account: "account-opus",
        room: 6,
        paid: PaidBy::Free,
        outside_agent: false,
    },
    Seed {
        offer: "opus-v2",
        model: "opus/Opus 5.5@2026-02",
        family: "opus",
        account: "account-opus",
        room: 6,
        paid: PaidBy::Free,
        outside_agent: false,
    },
    Seed {
        offer: "neon",
        model: "neon/Neon@2026-01",
        family: "neon",
        account: "account-neon",
        room: 4,
        paid: PaidBy::Free,
        outside_agent: false,
    },
    Seed {
        offer: "astra",
        model: "astra/Astra@2026-01",
        family: "astra",
        account: "account-astra",
        room: 8,
        paid: PaidBy::Plan,
        outside_agent: false,
    },
    Seed {
        offer: "ember",
        model: "ember/Ember 1.1",
        family: "ember",
        account: "account-ember",
        room: 8,
        paid: PaidBy::Free,
        outside_agent: false,
    },
    Seed {
        offer: "paid",
        model: "paid/Paid@2026-01",
        family: "paid",
        account: "account-paid",
        room: 4,
        paid: PaidBy::Use,
        outside_agent: false,
    },
    Seed {
        offer: "outside",
        model: "agent/Outside@2026-01",
        family: "agent",
        account: "account-outside",
        room: 4,
        paid: PaidBy::Free,
        outside_agent: true,
    },
];

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("host.home.native_pick"), &[b"house"]))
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
            "build.hard".into(),
            list(&["opus-v1", "neon", "astra", "paid", "outside"]),
        ),
        ("build.easy".into(), list(&["ember"])),
    ])
}

fn put(vault: &mut Vault, verb: Name, row: &impl Serialize) {
    let changed: RowsChanged = vault.owner(verb, row, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

fn chat_provider(name: &str) -> Provider {
    Provider {
        name: name.into(),
        filler: Name::new("wire_chat"),
        locality: Locality::OwnServer,
        host: Some(SERVER.into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".into())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    }
}

fn embed_provider() -> Provider {
    Provider {
        name: EMBED_PROVIDER.into(),
        filler: Name::new("wire_chat"),
        locality: Locality::OwnServer,
        host: Some(SERVER.into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Embed, "openai.embed".into())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    }
}

fn populate(vault: &mut Vault) {
    let set = vault.set(
        None,
        pack_model_wire::keys::CHAT_OWN_SERVER,
        Value::Text(SERVER.into()),
    );
    vault.done_or_confirmed(set, &SET);

    put(vault, verbs::PROVIDER_PUT, &chat_provider(PROVIDER));
    put(vault, verbs::PROVIDER_PUT, &chat_provider(ALT_PROVIDER));
    put(vault, verbs::PROVIDER_PUT, &embed_provider());

    let reported: RowsChanged = vault.owner(verbs::HERE_REPORT, &(), home());
    assert_eq!(reported, RowsChanged { put: 1, removed: 0 });

    for seed in &SEEDS {
        let model = Model {
            id: seed.model.into(),
            kinds: vec![CallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: 4096,
            max_output_tokens: 512,
            prices: Default::default(),
            descriptions: [
                seed.model.into(),
                String::new(),
                String::new(),
                String::new(),
            ],
            scores: vec![],
            retires_at: None,
            abilities: vec![],
        };
        put(vault, verbs::MODEL_PUT, &model);
        let offer = OfferRow {
            name: seed.offer.into(),
            model: model.id,
            provider: PROVIDER.into(),
            wire_model: seed.offer.into(),
            kinds: model.kinds,
            paid: seed.paid,
            outside_agent: seed.outside_agent,
        };
        put(vault, verbs::OFFER_PUT, &offer);
    }
}

fn observations(vault: &mut Vault) -> BTreeMap<String, OfferFacts> {
    let rows = vault.stored_rows();
    let here_rows: Vec<Here> = rows
        .iter()
        .filter(|(key, _)| key.table == kinds::HERE)
        .map(|(_, row)| row.read_in_form().unwrap())
        .collect();
    assert_eq!(here_rows.len(), 1);
    assert_eq!(here_rows[0].filler, Name::new("wire_chat"));
    let own = rows
        .iter()
        .filter(|(key, _)| key.table == kinds::PROVIDER)
        .map(|(_, row)| row.read_in_form::<Provider>().unwrap())
        .find(|p| p.name == PROVIDER)
        .expect("authorised provider row");
    assert_eq!(own.filler, Name::new("wire_chat"));
    assert_eq!(
        own.codecs.get(&CallKind::Generate).map(String::as_str),
        Some("openai.chat")
    );
    let mut offers = BTreeMap::new();
    for (key, row) in rows {
        if key.table != kinds::OFFER {
            continue;
        }
        let offer: OfferRow = row.read_in_form().unwrap();
        let seed = SEEDS.iter().find(|s| s.offer == offer.name).unwrap();
        offers.insert(
            offer.name,
            OfferFacts {
                account: seed.account.into(),
                revision: row.version(),
                gate_open: true,
                allowed_needs: vec!["source".into()],
                quota_left: 20,
                model_room: seed.room,
                family: seed.family.into(),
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
    assert_eq!(offers.len(), SEEDS.len());
    offers
}

fn set_rules(vault: &mut Vault, roles: BTreeMap<String, Value>) -> Id {
    let (_, receipt) = done(vault.set(None, keys::ROLES, Value::Map(roles)), &SET);
    let [revision] = receipt.acts.as_slice() else {
        panic!("one signed setting.set: {receipt:?}")
    };
    revision.id()
}

fn silent_server() -> Service {
    Service::start(vec![Route::new("POST", "/v1/chat/completions", |_| {
        Answer::new(500, "unexpected send")
    })])
}

struct House {
    vault: RefCell<Vault>,
    service: Service,
    member: LetIn,
    revision: Id,
    offers: BTreeMap<String, OfferFacts>,
    total_room: u32,
}

impl House {
    fn new() -> Self {
        let service = silent_server();
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(
                pack_model_wire::declaration(Wire::Chat),
                pack_model_wire::body(Wire::Chat),
            )
            .reaching(SERVER, &service);
        let mut vault = Vault::open(build);
        vault.install(&declaration());
        vault.install(&pack_model_wire::declaration(Wire::Chat));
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
            service,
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

    fn refresh_offer_revisions(&mut self) {
        let vault = self.vault.get_mut();
        for (key, row) in vault.stored_rows() {
            if key.table != kinds::OFFER {
                continue;
            }
            let offer: OfferRow = row.read_in_form().unwrap();
            if let Some(facts) = self.offers.get_mut(&offer.name) {
                facts.revision = row.version();
            }
        }
        vault.reopen();
    }

    fn future(&self) -> Moment {
        Moment(self.vault.borrow().now() + 60_000)
    }

    fn assert_never_sent(&mut self) {
        assert!(self.service.seen().is_empty(), "planning must never send");
        assert!(
            !self
                .vault
                .get_mut()
                .stored_rows()
                .iter()
                .any(|(key, _)| key.table == kinds::FILL),
            "planning must not open a fill turn"
        );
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
        let (told, _): (OffersWithContexts, _) = self.read(verbs::OFFERS, asked)?;
        Ok(told.offers)
    }
}

fn won(model: &str) -> Won {
    Won {
        entry: "entry-build-1".into(),
        model: model.into(),
    }
}

fn perms(admitted: &[&str], live: &[&str], until: Option<Moment>) -> Permissions {
    Permissions {
        admitted: admitted.iter().map(|s| (*s).into()).collect(),
        live: live.iter().map(|s| (*s).into()).collect(),
        until,
    }
}

fn ticket(offer: &str, account: &str, model: &str) -> Ticket {
    Ticket {
        role: "build".into(),
        difficulty: Some(Difficulty::Hard),
        need: "source".into(),
        care: Some(Care::XHigh),
        offer: offer.into(),
        children: 3,
        max_ms: 1001,
        hard_cap_micro_usd: 21,
        account: account.into(),
        provider: PROVIDER.into(),
        model: model.into(),
    }
}

struct MutatedCatalogue<'a, F> {
    inner: &'a dyn Catalogue,
    offers_called: Cell<u32>,
    mutate: F,
}

impl<'a, F: Fn(&mut OffersShownOnRoutes)> MutatedCatalogue<'a, F> {
    fn new(inner: &'a dyn Catalogue, mutate: F) -> Self {
        Self {
            inner,
            offers_called: Cell::new(0),
            mutate,
        }
    }
}

impl<F: Fn(&mut OffersShownOnRoutes)> Catalogue for MutatedCatalogue<'_, F> {
    fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
        self.inner.facts()
    }

    fn offers(&self, asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
        self.offers_called.set(self.offers_called.get() + 1);
        let mut shown = self.inner.offers(asked)?;
        (self.mutate)(&mut shown);
        Ok(shown)
    }
}

fn check_explicit_second_and_family_resolution(house: &mut House) {
    house.offers.get_mut("opus-v1").unwrap().model_room = 0;
    let until = Some(house.future());
    let astra_ticket = ticket("astra", "account-astra", "astra/Astra@2026-01");
    let astra_perms = perms(&["astra/Astra@2026-01"], &["astra/Astra@2026-01"], until);

    let pinned = match_plan(
        &won("astra/Astra@2026-01"),
        &astra_perms,
        &astra_ticket,
        house,
    )
    .expect("explicit second offer pins cleanly");
    assert_eq!(pinned.entry, "entry-build-1");
    assert_eq!(pinned.model, "astra/Astra@2026-01");
    assert_eq!(pinned.plan.person, house.member.person.id());
    assert_eq!(pinned.plan.rule_revision, house.revision);
    assert_eq!(
        pinned.plan.skips,
        [
            ("opus-v1".into(), Skip::Model),
            (
                "paid".into(),
                Skip::Catalogue(PassedOver {
                    offer: "paid".into(),
                    why: Unable::PaidNotCarried,
                }),
            ),
            (
                "outside".into(),
                Skip::Catalogue(PassedOver {
                    offer: "outside".into(),
                    why: Unable::OutsideAgent,
                }),
            ),
        ]
    );
    assert_eq!(pinned.plan.auto.offer.offer, "neon");
    assert_eq!(pinned.plan.auto.offer.model, "neon/Neon@2026-01");
    assert_eq!(pinned.plan.selected.offer.offer, "astra");
    assert_eq!(pinned.plan.selected.offer.model, "astra/Astra@2026-01");
    assert_eq!(pinned.plan.selected.offer.provider, PROVIDER);
    assert_eq!(pinned.plan.selected.account, "account-astra");
    assert_eq!(
        pinned.plan.selected.revision,
        house.offers["astra"].revision
    );
    assert_eq!(pinned.plan.selected.effort, Some(Care::XHigh));
    assert_eq!(pinned.plan.selected.expected_micro_usd, 21);
    assert_eq!(pinned.plan.selected.occupied_seconds, Some(6));
    assert_eq!(pinned.plan.selected.concurrent_cap, Some(4));
    assert_eq!(
        pinned.plan.selected.route,
        OfferRoute {
            offer: "astra".into(),
            route_name: "model.route.astra".into(),
            host: Some(SERVER.into()),
        }
    );

    // Compare `selected`, never `auto`: clock matching auto's model must not authorize `astra`.
    let neon_perms = perms(&["neon/Neon@2026-01"], &["neon/Neon@2026-01"], until);
    assert_eq!(
        match_plan(&won("neon/Neon@2026-01"), &neon_perms, &astra_ticket, house),
        Err(NoPermission::Mismatch)
    );

    // Allowed family resolves to exact catalogue revision; pinned result never carries the family.
    let family_perms = perms(&["astra/Astra"], &["astra/Astra"], until);
    let resolved = match_plan(&won("astra/Astra"), &family_perms, &astra_ticket, house)
        .expect("allowed family resolves to unique exact catalogue revision");
    assert_eq!(resolved.model, "astra/Astra@2026-01");
    assert_eq!(
        match_plan(
            &won("astra/Astra@2026-01"),
            &family_perms,
            &astra_ticket,
            house
        )
        .expect("family permission admits exact clock revision")
        .model,
        "astra/Astra@2026-01"
    );
    assert_eq!(
        match_plan(&won("astra/Astra"), &astra_perms, &astra_ticket, house),
        Err(NoPermission::Permission)
    );
    let family_ticket = ticket("astra", "account-astra", "astra/Astra");
    assert_eq!(
        match_plan(&won("astra/Astra"), &family_perms, &family_ticket, house),
        Err(NoPermission::Mismatch)
    );

    // Unrevisioned catalogue model id works on exact match and rejects a revisioned clock.
    let mut ember_ticket = ticket("ember", "account-ember", "ember/Ember 1.1");
    ember_ticket.difficulty = Some(Difficulty::Easy);
    let ember_perms = perms(&["ember/Ember 1.1"], &["ember/Ember 1.1"], until);
    let ember_pinned = match_plan(&won("ember/Ember 1.1"), &ember_perms, &ember_ticket, house)
        .expect("unrevisioned exact catalogue model matches");
    assert_eq!(ember_pinned.model, "ember/Ember 1.1");
    assert_eq!(
        match_plan(
            &won("ember/Ember 1.1@2026-01"),
            &ember_perms,
            &ember_ticket,
            house
        ),
        Err(NoPermission::Mismatch)
    );

    house.offers.get_mut("opus-v1").unwrap().model_room = 6;
}

fn check_harmless_reorder_and_revisions(house: &mut House) {
    let until = Some(house.future());
    let astra_ticket = ticket("astra", "account-astra", "astra/Astra@2026-01");
    let astra_perms = perms(&["astra/Astra@2026-01"], &["astra/Astra@2026-01"], until);
    let before = match_plan(
        &won("astra/Astra@2026-01"),
        &astra_perms,
        &astra_ticket,
        house,
    )
    .expect("pinned before reorder");
    assert_eq!(before.plan.auto.offer.offer, "opus-v1");
    assert_eq!(before.plan.selected.offer.offer, "astra");

    // Harmless reorder changes rule_revision and auto without reassigning the frozen job.
    let mut reordered_rules = rules();
    reordered_rules.insert(
        "build.hard".into(),
        list(&["neon", "astra", "opus-v1", "paid", "outside"]),
    );
    house.revision = set_rules(house.vault.get_mut(), reordered_rules);
    let after_rule = match_plan(
        &won("astra/Astra@2026-01"),
        &astra_perms,
        &astra_ticket,
        house,
    )
    .expect("harmless reorder keeps explicit offer");
    assert_ne!(after_rule.plan.rule_revision, before.plan.rule_revision);
    assert_eq!(after_rule.plan.rule_revision, house.revision);
    assert_eq!(
        after_rule.plan.selected.revision,
        before.plan.selected.revision
    );
    assert_eq!(after_rule.plan.selected.offer.offer, "astra");
    assert_eq!(after_rule.plan.auto.offer.offer, "neon");

    // Re-putting the offer row updates the offer revision while keeping the same rule revision.
    let updated_offer = OfferRow {
        name: "astra".into(),
        model: "astra/Astra@2026-01".into(),
        provider: PROVIDER.into(),
        wire_model: "astra-wire-2".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Plan,
        outside_agent: false,
    };
    put(house.vault.get_mut(), verbs::OFFER_PUT, &updated_offer);
    house.refresh_offer_revisions();
    let after_offer = match_plan(
        &won("astra/Astra@2026-01"),
        &astra_perms,
        &astra_ticket,
        house,
    )
    .expect("rechecked offer records new offer revision");
    assert_eq!(
        after_offer.plan.rule_revision,
        after_rule.plan.rule_revision
    );
    assert_ne!(
        after_offer.plan.selected.revision,
        after_rule.plan.selected.revision
    );
    assert_eq!(
        after_offer.plan.selected.revision,
        house.offers["astra"].revision
    );
}

fn check_same_family_different_revision(house: &mut House) {
    let until = Some(house.future());
    let mut both_opus = rules();
    both_opus.insert(
        "build.hard".into(),
        list(&["opus-v2", "opus-v1", "neon", "astra", "paid", "outside"]),
    );
    house.revision = set_rules(house.vault.get_mut(), both_opus);

    let v1_ticket = ticket("opus-v1", "account-opus", "opus/Opus 5.5@2026-01");
    let v2_ticket = ticket("opus-v2", "account-opus", "opus/Opus 5.5@2026-02");
    let family_perms = perms(&["opus/Opus 5.5"], &["opus/Opus 5.5"], until);

    // Explicit v1 second vs auto v2 first in the same family.
    let pinned_v1 = match_plan(
        &won("opus/Opus 5.5@2026-01"),
        &family_perms,
        &v1_ticket,
        house,
    )
    .expect("explicit v1 pins while auto is v2");
    assert_eq!(pinned_v1.model, "opus/Opus 5.5@2026-01");
    assert_eq!(pinned_v1.plan.auto.offer.model, "opus/Opus 5.5@2026-02");

    // Permission pinned to v1 refuses v2 in either admitted or live list.
    let admitted_v1 = perms(&["opus/Opus 5.5@2026-01"], &["opus/Opus 5.5"], until);
    let live_v1 = perms(&["opus/Opus 5.5"], &["opus/Opus 5.5@2026-01"], until);
    assert_eq!(
        match_plan(
            &won("opus/Opus 5.5@2026-02"),
            &admitted_v1,
            &v2_ticket,
            house
        ),
        Err(NoPermission::Permission)
    );
    assert_eq!(
        match_plan(&won("opus/Opus 5.5@2026-02"), &live_v1, &v2_ticket, house),
        Err(NoPermission::Permission)
    );

    // Clock pinned to v1 does not match offer serving v2.
    assert_eq!(
        match_plan(
            &won("opus/Opus 5.5@2026-01"),
            &family_perms,
            &v2_ticket,
            house
        ),
        Err(NoPermission::Mismatch)
    );

    // Updating catalogue offer `opus-v1` in-place to v2 breaks the pin.
    let drifted = OfferRow {
        name: "opus-v1".into(),
        model: "opus/Opus 5.5@2026-02".into(),
        provider: PROVIDER.into(),
        wire_model: "opus-v1".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
        outside_agent: false,
    };
    put(house.vault.get_mut(), verbs::OFFER_PUT, &drifted);
    house.refresh_offer_revisions();
    assert_eq!(
        match_plan(
            &won("opus/Opus 5.5@2026-01"),
            &family_perms,
            &v1_ticket,
            house
        ),
        Err(NoPermission::Mismatch)
    );
}

fn check_permissions_approvals_and_funding(house: &mut House) {
    let until = Some(house.future());
    let astra_ticket = ticket("astra", "account-astra", "astra/Astra@2026-01");
    let astra_won = won("astra/Astra@2026-01");

    // Missing, empty or malformed native permissions admit nothing.
    for bad in [
        perms(&[], &["astra/Astra@2026-01"], until),
        perms(&["astra/Astra@2026-01"], &[], until),
        perms(&[], &[], until),
        perms(&["neon/Neon@2026-01"], &["astra/Astra@2026-01"], until),
        perms(&["astra/Astra@2026-01"], &["neon/Neon@2026-01"], until),
        perms(&[""], &[""], until),
        perms(&["astra/Astra@"], &["astra/Astra@"], until),
    ] {
        assert_eq!(
            match_plan(&astra_won, &bad, &astra_ticket, house),
            Err(NoPermission::Permission)
        );
    }

    // Unbounded (`None`) and expired (`now` / `now - 1`) approvals refuse before listing offers.
    let unbounded = perms(&["astra/Astra@2026-01"], &["astra/Astra@2026-01"], None);
    assert_eq!(
        match_plan(&astra_won, &unbounded, &astra_ticket, house),
        Err(NoPermission::Approval)
    );
    let now = house.vault.borrow().now();
    for ended in [Moment(now), Moment(now.saturating_sub(1))] {
        let expired = perms(
            &["astra/Astra@2026-01"],
            &["astra/Astra@2026-01"],
            Some(ended),
        );
        let spy = MutatedCatalogue::new(house, |_| {});
        assert_eq!(
            match_plan(&astra_won, &expired, &astra_ticket, &spy),
            Err(NoPermission::Approval)
        );
        assert_eq!(
            spy.offers_called.get(),
            0,
            "expired approval stops before reading offers"
        );
    }

    // Paid-by-use is refused both through the real vault and if marked able by a catalogue.
    let paid_won = won("paid/Paid@2026-01");
    let paid_perms = perms(&["paid/Paid@2026-01"], &["paid/Paid@2026-01"], until);
    let paid_ticket = ticket("paid", "account-paid", "paid/Paid@2026-01");
    assert_eq!(
        match_plan(&paid_won, &paid_perms, &paid_ticket, house),
        Err(NoPermission::Funding)
    );
    let forced_paid = MutatedCatalogue::new(house, |shown| {
        shown.offers.unable.retain(|p| p.offer != "paid");
        shown.offers.able.push(OfferAble {
            offer: "paid".into(),
            model: "paid/Paid@2026-01".into(),
            provider: PROVIDER.into(),
            locality: Locality::ThirdParty,
            paid: PaidBy::Use,
        });
        shown.routes.push(OfferRoute {
            offer: "paid".into(),
            route_name: "model.route.paid".into(),
            host: Some(SERVER.into()),
        });
    });
    assert_eq!(
        match_plan(&paid_won, &paid_perms, &paid_ticket, &forced_paid),
        Err(NoPermission::Funding)
    );
}

fn check_exclusions(house: &mut House) {
    let until = Some(house.future());

    // Outside-agent offer is excluded by the planner.
    let outside_won = won("agent/Outside@2026-01");
    let outside_perms = perms(
        &["agent/Outside@2026-01"],
        &["agent/Outside@2026-01"],
        until,
    );
    let outside_ticket = ticket("outside", "account-outside", "agent/Outside@2026-01");
    assert_eq!(
        match_plan(&outside_won, &outside_perms, &outside_ticket, house),
        Err(NoPermission::Plan(PlanRefusal::Ineligible(
            Skip::Catalogue(PassedOver {
                offer: "outside".into(),
                why: Unable::OutsideAgent,
            })
        )))
    );

    // Unlisted offer, missing difficulty, data exclusion, account-time exclusion, duplicate offer.
    let astra_won = won("astra/Astra@2026-01");
    let astra_perms = perms(&["astra/Astra@2026-01"], &["astra/Astra@2026-01"], until);
    let astra_ticket = ticket("astra", "account-astra", "astra/Astra@2026-01");
    let mut unlisted = astra_ticket.clone();
    unlisted.offer = "missing".into();
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &unlisted, house),
        Err(NoPermission::Plan(PlanRefusal::NotListed))
    );
    let mut no_tier = astra_ticket.clone();
    no_tier.difficulty = None;
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &no_tier, house),
        Err(NoPermission::Plan(PlanRefusal::MissingDifficulty))
    );
    let mut wrong_need = astra_ticket.clone();
    wrong_need.need = "private".into();
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &wrong_need, house),
        Err(NoPermission::Plan(PlanRefusal::Ineligible(Skip::Data)))
    );
    let mut too_long = astra_ticket.clone();
    too_long.max_ms = 3001;
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &too_long, house),
        Err(NoPermission::Plan(PlanRefusal::Ineligible(Skip::Account)))
    );
    let duplicated = MutatedCatalogue::new(house, |shown| {
        let extra = shown
            .offers
            .able
            .iter()
            .find(|o| o.offer == "astra")
            .unwrap()
            .clone();
        shown.offers.able.push(extra);
    });
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &astra_ticket, &duplicated),
        Err(NoPermission::Plan(PlanRefusal::Ineligible(Skip::Missing)))
    );
}

fn check_changed_route_provider_account_and_caller_models(house: &mut House) {
    let until = Some(house.future());
    let astra_won = won("astra/Astra@2026-01");
    let astra_perms = perms(&["astra/Astra@2026-01"], &["astra/Astra@2026-01"], until);
    let astra_ticket = ticket("astra", "account-astra", "astra/Astra@2026-01");

    // Changed live account on the exact same provider and host is refused (not host-inferred).
    house.offers.get_mut("astra").unwrap().account = "account-other".into();
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &astra_ticket, house),
        Err(NoPermission::Mismatch)
    );
    house.offers.get_mut("astra").unwrap().account = "account-astra".into();

    // Empty account on a Free offer is also refused.
    let neon_won = won("neon/Neon@2026-01");
    let neon_perms = perms(&["neon/Neon@2026-01"], &["neon/Neon@2026-01"], until);
    let mut neon_ticket = ticket("neon", "account-neon", "neon/Neon@2026-01");
    house.offers.get_mut("neon").unwrap().account = String::new();
    neon_ticket.account = String::new();
    assert_eq!(
        match_plan(&neon_won, &neon_perms, &neon_ticket, house),
        Err(NoPermission::Mismatch)
    );
    house.offers.get_mut("neon").unwrap().account = "account-neon".into();

    // Tampered or incoherent OfferRoute is refused.
    let wrong_route_name = MutatedCatalogue::new(house, |shown| {
        shown
            .routes
            .iter_mut()
            .find(|r| r.offer == "astra")
            .unwrap()
            .route_name = "model.route.neon".into();
    });
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &astra_ticket, &wrong_route_name),
        Err(NoPermission::Mismatch)
    );
    let missing_host = MutatedCatalogue::new(house, |shown| {
        shown
            .routes
            .iter_mut()
            .find(|r| r.offer == "astra")
            .unwrap()
            .host = None;
    });
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &astra_ticket, &missing_host),
        Err(NoPermission::Mismatch)
    );
    let on_device_with_host = MutatedCatalogue::new(house, |shown| {
        shown
            .offers
            .able
            .iter_mut()
            .find(|o| o.offer == "astra")
            .unwrap()
            .locality = Locality::OnDevice;
    });
    assert_eq!(
        match_plan(
            &astra_won,
            &astra_perms,
            &astra_ticket,
            &on_device_with_host
        ),
        Err(NoPermission::Mismatch)
    );

    // Changed provider on the exact same host `SERVER` is refused as mismatch.
    let moved_provider = OfferRow {
        name: "astra".into(),
        model: "astra/Astra@2026-01".into(),
        provider: ALT_PROVIDER.into(),
        wire_model: "astra".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Plan,
        outside_agent: false,
    };
    put(house.vault.get_mut(), verbs::OFFER_PUT, &moved_provider);
    house.refresh_offer_revisions();
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &astra_ticket, house),
        Err(NoPermission::Mismatch)
    );

    // Provider without a Generate codec is excluded by the live catalogue.
    let no_chat_codec = OfferRow {
        name: "astra".into(),
        model: "astra/Astra@2026-01".into(),
        provider: EMBED_PROVIDER.into(),
        wire_model: "astra".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Plan,
        outside_agent: false,
    };
    put(house.vault.get_mut(), verbs::OFFER_PUT, &no_chat_codec);
    house.refresh_offer_revisions();
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &astra_ticket, house),
        Err(NoPermission::Plan(PlanRefusal::Ineligible(
            Skip::Catalogue(PassedOver {
                offer: "astra".into(),
                why: Unable::KindNotServed,
            })
        )))
    );

    // Restore `astra` to `PROVIDER` and prove caller-bound `AGENT_MODELS` exclusion.
    let restored = OfferRow {
        name: "astra".into(),
        model: "astra/Astra@2026-01".into(),
        provider: PROVIDER.into(),
        wire_model: "astra".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Plan,
        outside_agent: false,
    };
    put(house.vault.get_mut(), verbs::OFFER_PUT, &restored);
    house.refresh_offer_revisions();
    let vault = house.vault.get_mut();
    vault.never_ask_for_reversible_work();
    let narrowed = vault.set_signed_at(
        Some(house.member.key.clone()),
        keys::AGENT_MODELS,
        SettingPlace::Person(house.member.person.id()),
        list(&["neon/Neon@2026-01"]),
    );
    done(narrowed, &SET);
    assert_eq!(
        match_plan(&astra_won, &astra_perms, &astra_ticket, house),
        Err(NoPermission::Plan(PlanRefusal::Ineligible(
            Skip::Catalogue(PassedOver {
                offer: "astra".into(),
                why: Unable::OutsideCallersModels,
            })
        )))
    );
}

#[test]
fn native_pick() {
    let mut house = House::new();
    check_explicit_second_and_family_resolution(&mut house);
    check_harmless_reorder_and_revisions(&mut house);
    check_same_family_different_revision(&mut house);
    check_permissions_approvals_and_funding(&mut house);
    check_exclusions(&mut house);
    check_changed_route_provider_account_and_caller_models(&mut house);
    house.assert_never_sent();
}
