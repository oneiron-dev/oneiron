//! The body: one entry per verb. `ladder.rs` reads one page (the plain read hop by hop, then the fillers of
//! `web.render`); `land.rs` keeps pages (`web.keep`, `web.crawl`); `search.rs` asks a provider.

mod ladder;
mod land;
pub(crate) mod search;

use crate::forms::Nothing;
use crate::{PACK, keys, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct WebBody(Declaration);

impl WebBody {
    pub fn new() -> WebBody {
        WebBody(crate::declaration())
    }

    /// The value in force of a key the pack declares: the act's, else the declared default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || self.0.keys.iter().find(|k| &k.name == key).map(|k| k.default.clone());
        cx.settings.get(key).cloned().or_else(declared).expect("a key the body reads is a key the pack declares")
    }

    fn int(&self, cx: &ActContext, key: &Name) -> u64 {
        self.setting(cx, key).as_int().map_or(0, |n| n.max(0) as u64)
    }

    /// A cap: none while nobody has set it; one that is set binds, and a value that is no count lets nothing through.
    fn cap(&self, cx: &ActContext, key: &Name) -> u64 {
        match self.setting(cx, key) {
            Value::Absent => u64::MAX,
            _ => self.int(cx, key),
        }
    }

    fn texts(&self, cx: &ActContext, key: &Name) -> Vec<String> {
        match self.setting(cx, key) {
            Value::List(items) => items.into_iter().filter_map(|v| if let Value::Text(t) = v { Some(t) } else { None }).collect(),
            _ => Vec::new(),
        }
    }

    /// The rules every page of this act is read under, from the Settings in force.
    fn ladder_rules(&self, cx: &ActContext) -> ladder::Rules {
        ladder::Rules {
            floor: self.texts(cx, &keys::DESTINATIONS_FLOOR),
            order: self.texts(cx, &keys::RENDER_ORDER),
            max_bytes: self.cap(cx, &keys::FETCH_MAX_BYTES),
            hops: usize::try_from(self.cap(cx, &keys::FETCH_REDIRECT_HOPS)).unwrap_or(usize::MAX),
            // No least while nobody has set it.
            min_text_bytes: self.int(cx, &keys::FETCH_MIN_TEXT_BYTES) as usize,
        }
    }
}

impl Default for WebBody {
    fn default() -> Self {
        WebBody::new()
    }
}

/// The arguments as the verb's input form.
pub(crate) fn args<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the arguments do not read as the verb's input form"))
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

pub(crate) fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(value), batch, ..Answer::default() })
}

impl CompiledBody for WebBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|v| &v.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("the {PACK} pack has no entry {name}")))?;
        let input = read_input(verb, &cx.place, input)?.args;
        if name == &verbs::FETCH {
            let asked: crate::forms::FetchArgs = args(&input)?;
            match ladder::read_page(core, &self.ladder_rules(cx), &asked.address, false, None) {
                Ok(page) => answer(&page.six_fields(cx.at), Batch::new()),
                Err(not_read) => not_read.answer(),
            }
        } else if name == &verbs::KEEP {
            let asked: crate::forms::KeepArgs = args(&input)?;
            let rules = self.ladder_rules(cx);
            match land::keep(self, cx, view, core, &rules, &asked.address) {
                Ok((kept, batch)) => answer(&kept, batch),
                Err(not_read) => not_read.answer(),
            }
        } else if name == &verbs::CRAWL {
            let asked: crate::forms::CrawlArgs = args(&input)?;
            let other_sites = asked.other_sites && matches!(self.setting(cx, &keys::CRAWL_OTHER_SITES), Value::Bool(true));
            match land::walk(self, cx, view, core, &self.ladder_rules(cx), &asked.seed, asked.tries, other_sites) {
                Ok((walked, batch)) => answer(&walked, batch),
                Err(not_read) => not_read.answer(),
            }
        } else if name == &verbs::PROVIDER_CONNECT {
            let account: crate::forms::ProviderAccount = args(&input)?;
            if crate::providers::Provider::by_name(account.provider.as_str()).is_none() {
                return Err(Refusal::new(words::NO_PROVIDER, format!("{} is not a shipped provider", account.provider)));
            }
            let key = search::account_key(account.provider.as_str(), &cx.place);
            let row = core_pack_api::rows::store::Draft::in_form(key, crate::kinds::PROVIDER_ACCOUNT, cx.place, &account).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the account row"))?;
            answer(&account, Batch::new().put(row))
        } else if name == &verbs::SEARCH {
            let asked: crate::forms::SearchArgs = args(&input)?;
            let (hits, cost) = search::search(self, cx, view, core, asked)?;
            Ok(Answer { cost, ..answer(&hits, Batch::new())? })
        } else {
            let _: Nothing = args(&input).unwrap_or(Nothing);
            answer(&search::describe(self, cx)?, Batch::new())
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
