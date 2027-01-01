//! The routing catalogue shared by the loopback and remote embedding fixtures.

use pack_model_routing::forms::{
    CacheWindows, CallKind, Locality, LoginHandle, Model, OfferRow, PaidBy, Prices, Provider,
};
use pack_model_wire::Wire;
use std::collections::BTreeMap;

pub fn provider(name: &str, host: &str, codec: &str, login: Option<LoginHandle>) -> Provider {
    Provider {
        name: name.into(),
        filler: Wire::Embed.pack(),
        locality: Locality::OwnServer,
        host: Some(host.into()),
        base_path: "/v1".into(),
        login,
        codecs: BTreeMap::from([(CallKind::Embed, codec.into())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: true,
        max_output_tokens: 0,
    }
}

pub fn entry(provider: &Provider, name: &str) -> (Model, OfferRow) {
    let model = Model {
        id: format!("stand-in/{name}"),
        kinds: vec![CallKind::Embed],
        takes_images: false,
        takes_audio: false,
        context_tokens: 2_048,
        max_output_tokens: 0,
        prices: Prices::default(),
        descriptions: ["three meanings", "", "", ""].map(String::from),
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offer = OfferRow {
        name: name.into(),
        model: model.id.clone(),
        provider: provider.name.clone(),
        wire_model: name.into(),
        kinds: vec![CallKind::Embed],
        paid: PaidBy::Free,
        outside_agent: false,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    };
    (model, offer)
}
