//! The pack's forms: the arguments and outputs of its verbs (inside the core's frame, `core_pack_api::ActInput::args`)
//! and the requests and answers of its ports, encoded with postcard. The core never reads them; [`names`] are their
//! names in the declaration. Another pack that fills `web.render` or `web.source`, or calls a verb, spells these.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{FarAnswer, FormWalker, RequestFrame};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("web.form.nothing");
    pub const FETCH_ARGS: Name = Name::new("web.form.fetch_args");
    pub const PAGE: Name = Name::new("web.form.page");
    pub const SEARCH_ARGS: Name = Name::new("web.form.search_args");
    pub const HITS: Name = Name::new("web.form.hits");
    pub const KEEP_ARGS: Name = Name::new("web.form.keep_args");
    pub const KEPT: Name = Name::new("web.form.kept");
    pub const CRAWL_ARGS: Name = Name::new("web.form.crawl_args");
    pub const WALKED: Name = Name::new("web.form.walked");
    pub const RENDER_REQUEST: Name = Name::new("web.form.render_request");
    pub const RENDER_ANSWER: Name = Name::new("web.form.render_answer");
    pub const SOURCE_QUERY: Name = Name::new("web.form.source_query");
    pub const SOURCE_DESCRIBED: Name = Name::new("web.form.source_described");
    pub const PROVIDER_ACCOUNT: Name = Name::new("web.form.provider_account");
    /// The contract's own forms of a request and its answer: `core_pack_api::RequestFrame`, `FarAnswer`.
    pub const REQUEST_FRAME: Name = Name::new("web.form.request_frame");
    pub const FAR_ANSWER: Name = Name::new("web.form.far_answer");
}

/// The input of `web.provider.connect`, its output, and the body of a `web.provider_account` row: a shipped
/// provider by name and the handle of its kept key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderAccount {
    pub provider: Name,
    pub login: Id,
}

/// The input of a verb or an operation that takes none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nothing;

/// The input of `web.fetch`: one absolute `http` or `https` address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchArgs {
    pub address: String,
}

/// One page as six fields: the output of `web.fetch`, whichever renderer made it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// The page's readable text.
    pub text: String,
    pub title: String,
    /// The address the page names as its own (its canonical link), else the address it was read from.
    pub address: String,
    /// When it was read: the act's moment.
    pub at: Moment,
    /// The fingerprint of the text (purpose `web.text`), in its hexadecimal form.
    pub hash: String,
    /// The renderer that made it: `plain`, or the pack that filled `web.render`.
    pub renderer: Name,
}

/// The input of `web.search`. `results`: how many hits to ask for; `web.search.results` when absent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchArgs {
    pub query: String,
    pub results: Option<u32>,
}

/// One hit of a search.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub title: String,
    pub address: String,
    pub snippet: String,
}

/// The output of `web.search` and the answer of `web.source.query`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Hits {
    /// The provider, by its shipped name or by the pack that filled `web.source`.
    pub provider: Name,
    pub hits: Vec<Hit>,
    /// What the call cost, in millionths of a dollar: read from the provider's reply where it states it, else its
    /// list price in `web.price` (with `cost_estimated == true`); `None` when the source is unpriced.
    pub cost_millionths: Option<u64>,
    /// `true` when `cost_millionths` is an estimated list price (`web.price`) recorded because a valid paid
    /// response omitted provider billing evidence; `false` when provider-billed actual cost or unpriced.
    #[serde(default)]
    pub cost_estimated: bool,
}

impl Serialize for Hits {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        // Postcard needs the bool byte even when JSON omits `cost_estimated` for actual/unpriced hits.
        let estimated = !s.is_human_readable() || self.cost_estimated;
        let mut fields = s.serialize_struct("Hits", 3 + usize::from(estimated))?;
        fields.serialize_field("provider", &self.provider)?;
        fields.serialize_field("hits", &self.hits)?;
        fields.serialize_field("cost_millionths", &self.cost_millionths)?;
        if estimated {
            fields.serialize_field("cost_estimated", &self.cost_estimated)?;
        }
        fields.end()
    }
}

/// The input of `web.keep`: the page to fetch and land at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepArgs {
    pub address: String,
}

/// The output of `web.keep`: ids and a word, no content (the Gate keeps a write's answer).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// The page's Entity.
    pub page: Id,
    /// The hash of the text now kept.
    pub hash: String,
    /// `web.kept` (a new version) or `web.same_version` (nothing written).
    pub word: Name,
}

/// The input of `web.crawl`: the seed, the number of pages it may try, and whether it may leave the seed's origin
/// (only when `web.crawl.other_sites` is on as well).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlArgs {
    pub seed: String,
    pub tries: u32,
    pub other_sites: bool,
}

/// One page a walk tried and could not read: its address and the word it ended in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageFailed {
    pub address: String,
    pub word: Name,
}

/// The output of `web.crawl`: what landed, what failed, and whether tries were left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Walked {
    /// The kept pages, each as `web.keep` answers it, in the order the walk read them.
    pub landed: Vec<Kept>,
    pub failed: Vec<PageFailed>,
    /// Addresses found and not tried because the tries were spent; 0 when the walk is complete.
    pub not_tried: u32,
}

/// The request of `web.render.render`: one address, and what the renderer must hold to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderRequest {
    pub address: String,
    /// The origin (`scheme://host:port`) every navigation must stay inside; `None`: a single page, its redirects
    /// free of an origin.
    pub pinned_origin: Option<String>,
    /// The most bytes of one page the renderer reads (`web.fetch.max_bytes`); `u64::MAX` while that is not set.
    pub max_bytes: u64,
}

/// A page as a renderer gives it: more than the six fields, for the walk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rendered {
    pub text: String,
    pub title: String,
    /// The address the page names as its own.
    pub address: String,
    /// The address the renderer really reached after its redirects; `None` when it cannot witness it (a walk then
    /// does not take the page).
    pub final_address: Option<String>,
    /// The links the page holds, absolute, in the order they stand.
    pub links: Vec<String>,
}

/// How a renderer failed. The ladder goes on to the next renderer on any of these but `DestinationRefused`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderFailure {
    Transport,
    Extraction,
    InvalidResponse,
    /// A hop reached an address of `web.destinations.floor`: the ladder ends on it.
    DestinationRefused,
    /// A hop left the pinned origin.
    OtherSite,
}

/// The answer of `web.render.render`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderAnswer {
    Rendered(Rendered),
    Failed { failure: RenderFailure, word: Name },
}

/// The request of `web.source.query`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceQuery {
    pub query: String,
    pub results: u32,
}

/// What a source is, as `web.source.describe` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDescribed {
    pub provider: Name,
    /// `search` (the open web) or `corpus` (a body of documents of its own).
    pub sort: Name,
    /// The price of one question, in millionths of a dollar; `None` when the reply states it, or it is free.
    pub price_millionths: Option<u64>,
    /// The most results it gives for one question, as the vendor states it; `None` when it names none.
    pub most_results: Option<u32>,
    /// What the provider keeps of a question, in one plain line, as its terms state it.
    pub keeps: String,
}

/// Every form the declaration names, once each, with its Rust type: the arguments and outputs of the verbs, and the
/// requests and answers of the three ports. A host reads a verb's arguments as JSON at its door through this walk.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<Nothing>(names::NOTHING);
    w.form::<FetchArgs>(names::FETCH_ARGS);
    w.form::<Page>(names::PAGE);
    w.form::<SearchArgs>(names::SEARCH_ARGS);
    w.form::<Hits>(names::HITS);
    w.form::<KeepArgs>(names::KEEP_ARGS);
    w.form::<Kept>(names::KEPT);
    w.form::<CrawlArgs>(names::CRAWL_ARGS);
    w.form::<Walked>(names::WALKED);
    w.form::<ProviderAccount>(names::PROVIDER_ACCOUNT);
    w.form::<RenderRequest>(names::RENDER_REQUEST);
    w.form::<RenderAnswer>(names::RENDER_ANSWER);
    w.form::<SourceQuery>(names::SOURCE_QUERY);
    w.form::<SourceDescribed>(names::SOURCE_DESCRIBED);
    w.form::<RequestFrame>(names::REQUEST_FRAME);
    w.form::<FarAnswer>(names::FAR_ANSWER);
}

#[cfg(test)]
mod walked {
    use core_pack_api::FormNames;

    /// Every form the declaration names is walked once, and nothing it does not name is walked.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = FormNames::default();
        crate::forms(&mut walked);
        assert_eq!(walked.against(&crate::declaration()), Ok(16));
    }
}
