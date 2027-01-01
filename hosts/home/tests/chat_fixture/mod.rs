//! A model reached through Chat. Roles may fail over to another offer on the same account.
use core_gate::effect::OutsidePort;
use core_gate::meter::{Mode, Quote};
use core_gate::{CallId, Ports, Times};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineRow};
use core_pack_api::{
    ActInput, FarAnswer, base::fingerprint::Id, base::register::Name, decls::setting::Value,
    rows::scope::Moment, rows::scope::Place,
};
use pack_model_routing::{
    forms::{
        Bind, CacheWindows, CallAsked, CallKind, Locality, LoginHandle, Message, Model,
        ModelAbility, OfferRow, PaidBy, Part, Prices, Provider, Role, RowsChanged,
    },
    keys as model_keys, verbs as model_verbs,
};
use pack_model_wire::Wire;
use proofs_host::{Build, Vault, openings::plain};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;

pub const CHAT: Wire = Wire::Chat;

pub fn linked(port: Arc<dyn OutsidePort + Send + Sync>) -> Build {
    let home = host_home::linked::linked();
    let mut ports = Ports::default();
    crate::inference::configure_ports(&mut ports);
    Build {
        compiled: home.compiled,
        bodies: home.bodies,
        named_issuer: ports.named_issuer,
        ..Build::default()
    }
    .with_outside(CHAT.provider_port(), port)
}

pub fn completion(model: &str, text: &str) -> FarAnswer {
    let body = json!({
        "id": "cmpl-1", "object": "chat.completion", "model": model,
        "choices": [{
            "index": 0, "message": {"role": "assistant", "content": text},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 4}
    });
    FarAnswer {
        status: 200,
        headers: vec![("content-type".into(), "application/json".into())],
        body: body.to_string().into_bytes(),
    }
}

pub fn now(v: &Vault) -> Times {
    let now = Moment(v.now());
    Times {
        authority: now,
        recording: now,
    }
}

pub fn measured(
    line: LineRow,
    call: CallId,
    effect: Id,
    person: Id,
    amount: u64,
    provider: String,
    account: String,
) -> Quote {
    Quote {
        request: IssuerRequest {
            issuer: line.issuer,
            generation: line.generation,
            hold: HoldRequest {
                line: line.line,
                amount,
                unit: line.unit,
                held_for: HeldFor::Act(call.0),
            },
        },
        effect,
        client: line.issuer,
        person,
        provider,
        account,
        parents: vec![],
        mode: Mode::Measured,
        quantum_ms: 1,
        units: 1,
        restrictions: vec![],
    }
}

pub fn text_part(s: &str) -> Part {
    Part::Text {
        text: s.into(),
        signature: None,
    }
}

pub fn chat_call(bind: Bind, prompt: &str) -> CallAsked {
    CallAsked {
        bind,
        messages: vec![Message {
            role: Role::User,
            parts: vec![text_part(prompt)],
        }],
        tools: vec![],
        params: [("max_output_tokens".into(), "64".into())].into(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    }
}

pub fn role_call(role: &str, prompt: &str) -> ActInput {
    plain(&chat_call(Bind::Role(role.into()), prompt))
}

pub fn install(v: &mut Vault, packs: &[Name]) {
    for name in packs {
        let pack = v
            .build
            .compiled
            .iter()
            .find(|d| d.name == *name)
            .unwrap()
            .clone();
        v.install(&pack);
    }
}

pub fn provider(name: &str, host: &str, login: Option<LoginHandle>) -> Provider {
    Provider {
        name: name.into(),
        filler: CHAT.pack(),
        locality: Locality::OwnServer,
        host: Some(host.into()),
        base_path: "/v1".into(),
        login,
        codecs: [(CallKind::Generate, pack_model_wire::codecs(CHAT)[0].into())].into(),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: true,
        max_output_tokens: 0,
    }
}

pub fn model(id: &str, title: &str) -> Model {
    Model {
        id: id.into(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 32_768,
        max_output_tokens: 4_096,
        prices: Prices::default(),
        descriptions: [title, "", "", ""].map(String::from),
        scores: vec![],
        retires_at: None,
        abilities: vec![],
    }
}

pub fn offer(name: &str, model: &str, provider: &str, wire: &str, paid: PaidBy) -> OfferRow {
    OfferRow {
        name: name.into(),
        model: model.into(),
        provider: provider.into(),
        wire_model: wire.into(),
        kinds: vec![CallKind::Generate],
        paid,
        outside_agent: false,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    }
}

pub fn register(
    v: &mut Vault,
    place: Place,
    wire_model: &str,
    prices: Prices,
    offers: &[(&Provider, PaidBy, &[&str])],
) {
    let model = Model {
        prices,
        abilities: vec![ModelAbility::Streaming],
        ..model(&format!("test/{wire_model}"), "Test model")
    };
    let _: RowsChanged = v.owner(model_verbs::MODEL_PUT, &model, place);

    let mut roles = BTreeMap::<String, Vec<Value>>::new();
    for (prov, paid, bindings) in offers {
        let _: RowsChanged = v.owner(model_verbs::PROVIDER_PUT, *prov, place);
        let offer = offer(
            &format!("offer-{}", prov.name),
            &model.id,
            &prov.name,
            wire_model,
            *paid,
        );
        let _: RowsChanged = v.owner(model_verbs::OFFER_PUT, &offer, place);

        for role in *bindings {
            roles
                .entry((*role).into())
                .or_default()
                .push(Value::Text(offer.name.clone()));
        }
    }
    let map = roles
        .into_iter()
        .map(|(name, offers)| (name, Value::List(offers)))
        .collect();
    v.put_setting(model_keys::ROLES, Value::Map(map));
    let _: RowsChanged = v.owner(model_verbs::HERE_REPORT, &(), place);
}
