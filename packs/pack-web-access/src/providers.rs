//! The six shipped search providers: the shape of each one's search request and the mapping of its answer to hits,
//! pure. PORTED FROM old `crates/oneiron-server/src/web_connector/providers/` (one file per provider; the client,
//! its waits and the key are the host's and the broker's now). The key is never in a request this module shapes: the
//! broker places it.

use crate::forms::{Hit, Hits, SourceDescribed};
use core_pack_api::RequestFrame;
use core_pack_api::base::register::Name;
use serde_json::{Value, json};

/// A shipped provider, by the name `web.search.provider` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Tavily,
    Exa,
    Brave,
    ContextDev,
    Tinyfish,
    Octen,
}

impl Provider {
    pub const ALL: [Provider; 6] = [Provider::Tavily, Provider::Exa, Provider::Brave, Provider::ContextDev, Provider::Tinyfish, Provider::Octen];

    pub fn name(self) -> &'static str {
        match self {
            Provider::Tavily => "tavily",
            Provider::Exa => "exa",
            Provider::Brave => "brave",
            Provider::ContextDev => "context",
            Provider::Tinyfish => "tinyfish",
            Provider::Octen => "octen",
        }
    }

    pub fn by_name(name: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|p| p.name() == name)
    }

    /// Whether a search's answer states what the search cost: Tavily in credits, Exa in dollars. A search is sent only
    /// at such a provider (need WEB-N2), so that its receipt states the true cost and not a price.
    pub fn states_its_cost(self) -> bool {
        matches!(self, Provider::Tavily | Provider::Exa)
    }

    /// The vendor's facts, as `web.source.describe` answers them. A price `None`: the reply states it.
    pub fn describe(self, price_millionths: u64) -> SourceDescribed {
        let (price, most) = match self {
            Provider::Tavily => (Some(price_millionths), Some(20)),
            Provider::Exa => (None, Some(100)),
            _ => (Some(price_millionths), None),
        };
        SourceDescribed { provider: Name::parse(self.name()).expect("a provider's name is a name"), sort: Name::new("search"), price_millionths: price, most_results: most, keeps: "what its terms state; the pack sends the query and nothing else".into() }
    }

    /// The request of one search, with no key and no login: the body names the account's login beside it. Tavily is
    /// asked for its usage, so the cost is the credits it reports. Tavily's and Exa's are sent
    /// ([`Provider::states_its_cost`]); the others' are proved on the bench only.
    pub fn search_request(self, query: &str, count: u32) -> RequestFrame {
        let post = |host: &str, path: &str, body: Value| RequestFrame {
            host: host.into(),
            method: "POST".into(),
            path: path.into(),
            headers: vec![("content-type".into(), "application/json".into())],
            body: serde_json::to_vec(&body).expect("plain JSON"),
            ..RequestFrame::default()
        };
        let get = |host: &str, path: &str, query: Vec<(String, String)>| RequestFrame { host: host.into(), method: "GET".into(), path: path.into(), query, ..RequestFrame::default() };
        match self {
            Provider::Tavily => post("api.tavily.com", "/search", json!({"query": query, "search_depth": "basic", "max_results": count, "include_answer": false, "include_raw_content": false, "include_usage": true})),
            Provider::Exa => post("api.exa.ai", "/search", json!({"query": query, "numResults": count, "type": "auto", "contents": {"highlights": true}})),
            Provider::Brave => get("api.search.brave.com", "/res/v1/web/search", vec![("q".into(), query.into()), ("count".into(), count.to_string())]),
            Provider::ContextDev => post("api.context.dev", "/v1/web/search", json!({"query": query, "numResults": count})),
            Provider::Tinyfish => get("api.search.tinyfish.ai", "/", vec![("query".into(), query.into())]),
            Provider::Octen => post("api.octen.ai", "/search", json!({"query": query, "count": count, "format": "text"})),
        }
    }

    /// The hits of a search's answer, and its cost. Requires the provider's results array
    /// (`results`, `web.results`, or `data.results`) to be a JSON array of objects so `{}` or
    /// malformed payloads are refused as unreadable. When a live paid provider
    /// ([`Self::states_its_cost`]: Tavily, Exa) includes valid billing evidence (`usage.credits`
    /// priced at `fallback`, or `costDollars.total`), records that actual billed cost
    /// (`cost_estimated: false`). When a valid paid response omits usable billing evidence,
    /// records the list price (`fallback`, i.e. `web.price`) marked estimated
    /// (`cost_estimated: true`) — never `None`/zero and never pretending it is provider-billed.
    pub fn read_search(self, reply: &[u8], count: u32, fallback: u64) -> Option<Hits> {
        let reply: Value = serde_json::from_slice(reply).ok()?;
        let (pointer, snippet): (&str, fn(&Value) -> String) = match self {
            Provider::Tavily => ("/results", |r| text(r, "content").into()),
            Provider::Exa => ("/results", |r| {
                let joined = r
                    .get("highlights")
                    .and_then(Value::as_array)
                    .map(|h| h.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
                    .unwrap_or_default();
                if joined.trim().is_empty() { text(r, "text").into() } else { joined }
            }),
            Provider::Brave => ("/web/results", |r| strip_tags(text(r, "description"))),
            Provider::ContextDev => ("/results", |r| text(r, "description").into()),
            Provider::Tinyfish => ("/results", |r| text(r, "snippet").into()),
            Provider::Octen => ("/data/results", |r| match r.get("highlight") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Array(parts)) => parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
                _ => String::new(),
            }),
        };
        let rows = reply.pointer(pointer).and_then(Value::as_array)?;
        if !rows.iter().all(Value::is_object) {
            return None;
        }
        // Tinyfish takes no count in its request: its answer is cut to the count asked (old `tinyfish.rs`).
        let take = if self == Provider::Tinyfish { count as usize } else { usize::MAX };
        let hits = rows
            .iter()
            .take(take)
            .map(|r| Hit {
                title: text(r, "title").trim().into(),
                address: text(r, "url").trim().into(),
                snippet: snippet(r).trim().into(),
            })
            .collect();
        let actual = if self.states_its_cost() {
            match self {
                Provider::Tavily => reply
                    .pointer("/usage/credits")
                    .and_then(Value::as_f64)
                    .and_then(|credits| credits_millionths(credits, fallback)),
                Provider::Exa => {
                    usd_millionths(reply.pointer("/costDollars/total").and_then(Value::as_f64))
                }
                _ => None,
            }
        } else {
            None
        };
        let (cost_millionths, cost_estimated) = match actual {
            Some(billed) => (Some(billed), false),
            None => (Some(fallback), true),
        };
        Some(Hits {
            provider: Name::parse(self.name()).expect("a provider's name is a name"),
            hits,
            cost_millionths,
            cost_estimated,
        })
    }
}

/// The string at `field`, or "".
fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value.get(field).and_then(Value::as_str).unwrap_or("")
}

/// Credits priced at `unit_millionths` each, when finite, non-negative, and representable.
fn credits_millionths(credits: f64, unit_millionths: u64) -> Option<u64> {
    if !credits.is_finite() || credits < 0.0 {
        return None;
    }
    let scaled = (credits * unit_millionths as f64).round();
    (scaled.is_finite() && scaled >= 0.0 && scaled < (u64::MAX as f64)).then_some(scaled as u64)
}

/// Dollars as millionths, when finite, not below zero, and representable.
pub fn usd_millionths(usd: Option<f64>) -> Option<u64> {
    usd.filter(|usd| usd.is_finite() && *usd >= 0.0)
        .map(|usd| (usd * 1_000_000.0).round())
        .filter(|scaled| scaled.is_finite() && *scaled >= 0.0 && *scaled < (u64::MAX as f64))
        .map(|scaled| scaled as u64)
}

/// Brave's description with its tags taken out (old `brave.rs`): a `>` outside a tag is kept.
pub fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}
