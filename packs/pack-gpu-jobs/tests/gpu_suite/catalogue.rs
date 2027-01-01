//! Real model routing with two offline offers. The ticket fixture spells out the independent wire order.
use crate::laboratory::{bytes, id};
use crate::seats::{Seats, place};
use core_gate::core_body::part_a::setting;
use core_pack_api::ContentHash;
use core_pack_api::base::{fingerprint::Id, hex, register::Name};
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::forms::{JobTicket, Request, WorkloadPin, route_of};
use pack_model_routing::{self as routing, forms as model};
use proofs_host::{Vault, decode, done};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const OFFERS: [&str; 2] = ["primary", "backup"];
pub const UNIT_FORM: Name = Name::new("linux-scope.form.unit");

pub fn texts(list: &[impl ToString]) -> Value {
    Value::List(list.iter().map(|s| Value::Text(s.to_string())).collect())
}

pub fn unit(entry: &str, pin: [u8; 32], input: (&str, [u8; 32]), grace_ms: u64) -> WorkloadPin {
    let (file, hash) = input;
    let inputs = [(file, ContentHash(hash))];
    let spec = bytes(&(entry, ContentHash(pin), &inputs[..], 1u32, grace_ms));
    WorkloadPin {
        spec,
        scope_form: UNIT_FORM,
        args: vec![entry.into(), file.into(), hex::encode(&hash)],
        request: Request {
            threads: 1,
            memory_mib: 512,
            disk_mib: 128,
            ..Default::default()
        },
        outputs: ["RESULT", "VERDICT", "COMPLETE"].map(String::from).into(),
        retry_safe: false,
        ..crate::laboratory::pin(entry)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum FrozenExclusion {
    Catalogue(model::PassedOver),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frozen {
    pub role: String,
    person: Id,
    rule_revision: Id,
    revision: Id,
    skips: Vec<(String, FrozenExclusion)>,
    pub selected: model::OfferAble,
    route: model::OfferRoute,
    auto: String,
    requested: Option<String>,
    effort: Option<String>,
    pub account: String,
    pub maximum_ms: u64,
    at: Moment,
}

impl Frozen {
    pub fn of(ticket: &JobTicket) -> Frozen {
        let plan = route_of(&ticket.rule)
            .strip_prefix("plan-v1:")
            .expect("a frozen plan");
        let selected: Self = decode(&hex::decode_vec(plan).unwrap());
        assert!(selected.skips.is_empty());
        selected
    }

    /// Puts this plan in the ticket, in place of the route that stands there.
    pub fn put_in(&self, ticket: &mut JobTicket) {
        let lane = ticket.rule[route_of(&ticket.rule).len()..].to_string();
        ticket.rule = format!("plan-v1:{}{lane}", hex::encode(&bytes(self)));
        ticket.model = self.selected.model.clone();
        ticket.revision = self.revision.to_hex();
    }
}

/// Changes the lane part of a ticket: its kind and its role together.
fn put_model_offer(v: &mut Vault, name: &str, wire_model: &str) {
    let offer = model::Offer {
        name: name.into(),
        model: format!("house/{name}"),
        provider: "house".into(),
        wire_model: wire_model.into(),
        kinds: vec![model::CallKind::Generate],
        paid: model::PaidBy::Plan,
    };
    let _: model::RowsChanged = v.owner(routing::verbs::OFFER_PUT, &offer, place());
}

fn offer_versions(v: &mut Vault) -> BTreeMap<String, Id> {
    v.rows_and_reopen()
        .into_iter()
        .filter_map(|(key, row)| {
            let offer: model::OfferRow =
                (key.table == routing::kinds::OFFER).then(|| row.read_in_form().unwrap())?;
            Some((offer.name, row.version()))
        })
        .collect()
}

pub struct Catalogue {
    pub rules: Id,
    pub offers: BTreeMap<String, Id>,
}

impl Catalogue {
    pub fn open(roles: impl IntoIterator<Item = String>) -> (Seats, Self) {
        let mut s = Seats::open();
        let build = s.v.build.clone();
        s.v.build = build.with_pack(routing::declaration(), routing::body());
        s.v.reopen();
        s.v.install(&routing::declaration());
        let catalogue = Self::for_lead(&mut s, roles);
        (s, catalogue)
    }

    pub fn for_lead(s: &mut Seats, roles: impl IntoIterator<Item = String>) -> Self {
        for who in [
            pack_holder(&pack_gpu_jobs::PACK),
            Holder::person(s.lead.person),
        ] {
            s.may(who, &[routing::verbs::OFFERS]);
        }
        s.scope
            .tell(s.v.this_machine().id, |facts| facts.scopes.push(UNIT_FORM));
        Self::stock(&mut s.v, roles)
    }

    pub fn stock(v: &mut Vault, roles: impl IntoIterator<Item = String>) -> Self {
        let offers = &OFFERS;
        let provider = model::Provider {
            name: "house".into(),
            filler: Name::new("offline"),
            locality: model::Locality::ThirdParty,
            host: Some("house.invalid".into()),
            base_path: "/v1".into(),
            login: Some(model::LoginHandle {
                login: id("login"),
                account: id("account"),
            }),
            codecs: BTreeMap::from([(model::CallKind::Generate, "openai.chat".into())]),
            requests_a_minute: 0,
            cache: Default::default(),
            prepaid: false,
            sends_output_cap: false,
            max_output_tokens: 0,
        };
        let _: model::RowsChanged = v.owner(routing::verbs::PROVIDER_PUT, &provider, place());
        for name in offers {
            let m = model::Model {
                id: format!("house/{name}"),
                kinds: vec![model::CallKind::Generate],
                takes_images: false,
                takes_audio: false,
                context_tokens: 4096,
                max_output_tokens: 512,
                prices: Default::default(),
                descriptions: [(*name).into(), String::new(), String::new(), String::new()],
                scores: vec![],
                retires_at: None,
                abilities: vec![],
            };
            let _: model::RowsChanged = v.owner(routing::verbs::MODEL_PUT, &m, place());
            put_model_offer(v, name, name);
        }

        Self {
            rules: prefer(v, roles, OFFERS),
            offers: offer_versions(v),
        }
    }

    pub fn revise(&mut self, v: &mut Vault, name: &str, wire: &str) {
        put_model_offer(v, name, wire);
        self.offers = offer_versions(v);
    }

    pub fn select(
        &self,
        s: &mut Seats,
        role: &str,
        role_key: String,
        rank: usize,
        maximum_ms: u64,
    ) -> Frozen {
        let asked = model::OffersAsked {
            bind: model::Bind::Role(role_key),
            kind: model::CallKind::Generate,
        };
        let shown: model::OffersShownOnRoutes = s.call(s.lead, routing::verbs::OFFERS, &asked);
        let selected = shown.offers.able[rank].clone();
        Frozen {
            role: role.into(),
            person: s.lead.person.0,
            rule_revision: self.rules,
            revision: self.offers[&selected.offer],
            skips: shown
                .offers
                .unable
                .into_iter()
                .map(|p| (p.offer.clone(), FrozenExclusion::Catalogue(p)))
                .collect(),
            route: shown.routes[rank].clone(),
            auto: shown.offers.able[0].offer.clone(),
            requested: (rank > 0).then(|| selected.offer.clone()),
            selected,
            effort: Some("high".into()),
            account: id("account").to_hex(),
            maximum_ms,
            at: Moment(s.v.now()),
        }
    }
}

pub fn prefer(v: &mut Vault, roles: impl IntoIterator<Item = String>, order: [&str; 2]) -> Id {
    let list = Value::List(order.map(|name| Value::Text(name.into())).into());
    let roles = Value::Map(roles.into_iter().map(|key| (key, list.clone())).collect());
    let (_, receipt) = done(v.set(None, routing::keys::ROLES, roles), &setting::SET);
    receipt.acts[0].id()
}
