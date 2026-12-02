//! `web.search` and what the provider in force is. PORTED FROM old `crates/oneiron-server/src/web_connector/mod.rs`
//! (the provider switch, the result count) and `providers/mod.rs` (one request for each call; the cost read from
//! the reply where the provider states it, else its price).

use super::WebBody;
use crate::forms::{Hits, SearchArgs, SourceDescribed, SourceQuery};
use crate::providers::Provider;
use crate::{keys, ports, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::decls::secret::Destination;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, CoreCalls, FarAnswer, LoginUse, PortCall};

/// The key of a provider's account row: the provider and the place it is connected at (as `page_origin` names
/// the place), so that a connect at a second place leaves the first place's row.
pub(crate) fn account_key(provider: &str, place: &Place) -> RowKey {
    let place = postcard::to_allocvec(place).expect("a place is plain data");
    RowKey::by_id(crate::kinds::PROVIDER_ACCOUNT, Id::of(crate::purposes::ACCOUNT, &[provider.as_bytes(), &place]))
}

/// The provider `web.search.provider` names: `None` when it names none.
fn provider_in_force(body: &WebBody, cx: &ActContext) -> Option<String> {
    match body.setting(cx, &keys::SEARCH_PROVIDER) {
        Value::Text(name) if !name.trim().is_empty() => Some(name.trim().to_string()),
        _ => None,
    }
}

fn no_provider() -> Refusal {
    Refusal::new(words::NO_PROVIDER, format!("{} names no search provider; a fetch of a named page still works", keys::SEARCH_PROVIDER))
}

/// One search: a shipped provider's request through `web.exit.search`, or the filler of `web.source` the Setting
/// names. The count is the caller's, else `web.search.results`, at least one; a vendor's ceiling is its own fact.
pub fn search(body: &WebBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: SearchArgs) -> Result<Hits, Refusal> {
    if asked.query.trim().is_empty() {
        return Err(Refusal::new(words::INPUT_UNREADABLE, "a search names a query"));
    }
    let provider = provider_in_force(body, cx).ok_or_else(no_provider)?;
    let count = asked.results.map_or_else(|| body.int(cx, &keys::SEARCH_RESULTS), u64::from).clamp(1, u64::from(u32::MAX)) as u32;
    let Some(shipped) = Provider::by_name(&provider) else {
        let pack = Name::parse(&provider).map_err(|_| no_provider())?;
        let request = super::encode(&SourceQuery { query: asked.query, results: count });
        let bytes = core.call_port(&PortCall::new(ports::SOURCE, ports::SOURCE_QUERY).filled_by(pack), &request, None).answered()?;
        return postcard::from_bytes(&bytes).map_err(|_| Refusal::new(words::ANSWER_UNREADABLE, format!("{provider}'s answer does not read as hits")));
    };
    // The account connected at the call's place: a row out of reach is one that is not there.
    let account = view.get(&account_key(&provider, &cx.place)).filter(|row| row.place.is_inside(&cx.place)).and_then(|row| row.read_in_form::<crate::forms::ProviderAccount>().ok());
    let Some(account) = account else { return Err(Refusal::new(words::NOT_CONNECTED, format!("no {provider} account is connected here: {} first", crate::verbs::PROVIDER_CONNECT))) };
    let mut frame = shipped.search_request(&asked.query, count);
    // The broker places the key where its custody says (the provider's own header); the frame names its handle.
    frame.login = Some(LoginUse { login: account.login, account: crate::provider_account_id(&provider), destination: Destination { host: frame.host.clone(), subdomains: false } });
    let bytes = core.call_port(&PortCall::new(ports::EXIT, ports::EXIT_SEARCH), &frame.encode(), None).answered()?;
    let far = FarAnswer::read(&bytes).ok_or_else(|| Refusal::new(words::ANSWER_UNREADABLE, "the host's answer does not read as a far answer"))?;
    match far.status {
        200..=299 => {}
        429 => return Err(Refusal::new(words::RATE_LIMITED, format!("{provider} answered 429"))),
        status => return Err(Refusal::new(words::STATUS_REFUSED, format!("{provider} answered {status}"))),
    }
    shipped.read_search(&far.body, count, body.int(cx, &keys::PRICE)).ok_or_else(|| Refusal::new(words::ANSWER_UNREADABLE, format!("{provider}'s answer does not read as JSON")))
}

/// What the provider in force is: a shipped one's facts, or what the filler of `web.source` says of itself.
pub fn describe(body: &WebBody, cx: &ActContext) -> Result<SourceDescribed, Refusal> {
    let provider = provider_in_force(body, cx).ok_or_else(no_provider)?;
    Provider::by_name(&provider).map(|p| p.describe(body.int(cx, &keys::PRICE))).ok_or_else(|| Refusal::new(words::NO_PROVIDER, format!("{provider} is not a shipped provider; ask it through {}", ports::SOURCE_DESCRIBE)))
}
