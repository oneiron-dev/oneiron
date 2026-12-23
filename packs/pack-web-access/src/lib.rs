//! The **web** pack: an agent reads the open web for the vault. It fetches a named page, walks one site, or asks a
//! search provider, and gets one form of result whichever renderer or provider made it.
//!
//! The one decision it hides: what a page read from the web is in the vault. A look ([`verbs::FETCH`],
//! [`verbs::SEARCH`]) is an answer and leaves no page row (a PAID search's answer is kept with its call, so that a
//! repeat is handed it and pays nothing). A page that is kept ([`verbs::KEEP`], [`verbs::CRAWL`]) lands
//! as an Entity of Memory's with the page's text as its document, by version: the same text writes nothing, a new
//! text is a new version. It is imported evidence (source `Imported`), not belief.
//!
//! The pack holds no client, no socket and no credential. Every request is a declared request handed to the core
//! through the port [`ports::EXIT`]; the base host sends it and its broker applies the floor on destinations at every
//! hop. The pack follows each redirect itself, one request a hop, and checks each hop against its own rules first.
//!
//! Where to look: [`kinds`], [`verbs`], [`ports`], [`keys`] and [`words`] are every name the pack declares;
//! `declaration.rs` is the declaration item by item; `forms.rs` the forms of rows, verbs and ports; `address.rs` the
//! pure rules of a web address and a redirect; `render.rs` the decoding of a page; `providers.rs` the six search
//! providers' request and answer shapes; `body/` the verbs.

pub mod address;
mod body;
mod declaration;
pub mod forms;
pub mod providers;
pub mod render;

#[cfg(test)]
mod tests;

pub use body::WebBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("web");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A kept page: an Entity of Memory's whose document is the page's text. Its fields: the address asked, the
    /// address the page names as its own, the title, the time, the hash of the text, the renderer.
    pub const PAGE: Name = Name::new("web.page");
    /// A search provider's account at a place: the provider's name and the HANDLE of its kept key (an id), never
    /// the key. No content.
    pub const PROVIDER_ACCOUNT: Name = Name::new("web.provider_account");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// One page read through the ladder of renderers, answered in the call as six fields. Leaves no row. Declared
    /// a write of reversible work that leaves (the brief's `CHOICE[read-leaves]`, until G78).
    pub const FETCH: Name = Name::new("web.fetch");
    /// One question to the search provider `web.search.provider` names, its hits answered in the call. Declared a
    /// write of reversible work that leaves (`CHOICE[read-leaves]`, until G78). At Tavily and Exa it is PAID: one
    /// request leaves for the act, the act run again is handed the first answer, and the receipt states the cost
    /// (needs WEB-N2 and G21). At the four other shipped providers it is refused `web.paid_search_not_sent` and
    /// nothing leaves. A filler of `web.source` named in `web.search.provider` answers inside the vault.
    pub const SEARCH: Name = Name::new("web.search");
    /// One page fetched and landed as a version of a `web.page`; the same text writes nothing.
    pub const KEEP: Name = Name::new("web.keep");
    /// A walk of one site with the number of tries the caller gives; the pages that succeeded land in one commit.
    pub const CRAWL: Name = Name::new("web.crawl");
    /// The pack's own filler of `web.source` for the six shipped providers: `describe`.
    pub const SOURCE_DESCRIBE: Name = Name::new("web.source.shipped.describe");
    /// A shipped provider's account connected at the call's place: the handle of the key the Owner put in custody.
    pub const PROVIDER_CONNECT: Name = Name::new("web.provider.connect");
}

/// The ports: the one the requests leave through, and the two other packs may fill.
pub mod ports {
    use core_pack_api::base::register::Name;
    /// The host's transport. The base host fills it; every request is a row of the declaration's request table.
    pub const EXIT: Name = Name::new("web.exit");
    /// One hop of the plain read of a page: a GET, no login, no redirect followed by the host. A read outside.
    pub const EXIT_PAGE: Name = Name::new("web.exit.page");
    /// One question to a search provider, with the provider's key placed by the broker. A PAID read outside (its row
    /// is of the class `Pay`): it is answered in the call and leaves once for its act, since a repeat is a second
    /// charge (need WEB-N2).
    pub const EXIT_SEARCH: Name = Name::new("web.exit.search");

    /// A renderer of a page, filled by another pack (a browser for a page that needs scripts, an outside renderer).
    /// The entries of `web.render.order` other than `plain` name the packs that fill it.
    pub const RENDER: Name = Name::new("web.render");
    /// An address into a rendered page: request `forms::RenderRequest`, answer `forms::RenderAnswer`.
    pub const RENDER_RENDER: Name = Name::new("web.render.render");

    /// A source of search results, filled by another pack (a corpus). `web.search.provider` names the filler when it
    /// names no shipped provider.
    pub const SOURCE: Name = Name::new("web.source");
    /// What the source is: request `forms::Nothing`, answer `forms::SourceDescribed`.
    pub const SOURCE_DESCRIBE: Name = Name::new("web.source.describe");
    /// One question: request `forms::SourceQuery`, answer `forms::Hits`.
    pub const SOURCE_QUERY: Name = Name::new("web.source.query");
}

/// Its Setting keys. Every number the old code held as a constant is one of these, with that number as its default.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The addresses no request of this pack may reach. RISKY: those addresses hand out the machine's credentials.
    pub const DESTINATIONS_FLOOR: Name = Name::new("web.destinations.floor");
    /// The search provider: a shipped one by its name, or a pack that fills `web.source`.
    pub const SEARCH_PROVIDER: Name = Name::new("web.search.provider");
    /// Each provider's price, in millionths of a dollar ([`crate::UNIT_MICRO_USD`]): what a credit of a provider counts, and
    /// what a search costs whose answer states no cost.
    pub const PRICE: Name = Name::new("web.price");
    /// How many results a search asks for when its caller names no number.
    pub const SEARCH_RESULTS: Name = Name::new("web.search.results");
    /// The renderers in the order they are tried: `plain` is the pack's own read; any other entry is a pack that
    /// fills `web.render`.
    pub const RENDER_ORDER: Name = Name::new("web.render.order");
    /// Whether a walk that asks to leave the origin of its seed (scheme, host and port) may: the caller decides while
    /// this is on, as it is by default; off, no walk leaves.
    pub const CRAWL_OTHER_SITES: Name = Name::new("web.crawl.other_sites");
    /// The largest body of one page, in bytes. Not set by default: a page has no largest size.
    pub const FETCH_MAX_BYTES: Name = Name::new("web.fetch.max_bytes");
    /// The redirects followed for one page. Not set by default: they are followed to the page, and a redirect back to
    /// an address already reached is refused whatever this holds.
    pub const FETCH_REDIRECT_HOPS: Name = Name::new("web.fetch.redirect_hops");
    /// The least text, in bytes, a renderer must give before the ladder stops at it. Not set by default: a page is no
    /// failure for being short.
    pub const FETCH_MIN_TEXT_BYTES: Name = Name::new("web.fetch.min_text_bytes");
}

/// The one effect its writes reach: the rows of kept pages change. Unguarded.
pub const EFFECT_PAGE_ROWS: Name = Name::new("web.page_rows");

/// The rows of provider accounts change. Unguarded.
pub const EFFECT_ACCOUNT_ROWS: Name = Name::new("web.account_rows");
/// The effect of a look that leaves: a page's request shown to its origin (brief section 2, "the page request").
pub const EFFECT_PAGE_REQUEST: Name = Name::new("web.page_request");
/// The effect of a search that leaves: the query shown to the provider (brief section 2, "the provider's request").
pub const EFFECT_SEARCH_REQUEST: Name = Name::new("web.search_request");

/// The purposes of the ids the pack makes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// The origin of a kept page's Entity: the place and the address asked.
    pub const PAGE: Purpose = Purpose::new("web.page");
    /// The hash of a page's text.
    pub const TEXT: Purpose = Purpose::new("web.text");
    /// A provider account's id: the provider's name ([`crate::provider_account_id`]).
    pub const ACCOUNT: Purpose = Purpose::new("web.account");
    pub const ALL: &[Purpose] = &[PAGE, TEXT, ACCOUNT];
}

/// The words a receipt or a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const FETCHED: Name = Name::new("web.fetched");
    pub const KEPT: Name = Name::new("web.kept");
    pub const SAME_VERSION: Name = Name::new("web.same_version");
    pub const WALKED: Name = Name::new("web.walked");
    pub const SEARCHED: Name = Name::new("web.searched");
    pub const REFUSED_DESTINATION: Name = Name::new("web.refused_destination");
    pub const RECEIPT_WORDS: &[Name] = &[FETCHED, KEPT, SAME_VERSION, WALKED, SEARCHED, REFUSED_DESTINATION];

    /// The arguments do not read as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("web.input_unreadable");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("web.no_such_entry");
    /// `web.search.provider` names no provider: a fetch of a named page still works.
    pub const NO_PROVIDER: Name = Name::new("web.no_provider");
    /// A hop's address is in `web.destinations.floor`.
    pub const DESTINATION_REFUSED: Name = Name::new("web.destination_refused");
    /// The address is not an absolute `http` or `https` address.
    pub const NOT_A_WEB_ADDRESS: Name = Name::new("web.not_a_web_address");
    /// The address carries a login (`user:password@`).
    pub const LOGIN_IN_ADDRESS: Name = Name::new("web.login_in_address");
    /// A redirect leads outside the walk's origin, and the walk may not leave it (it did not ask to, or
    /// `web.crawl.other_sites` is off).
    pub const OTHER_SITE: Name = Name::new("web.other_site");
    /// More redirects than `web.fetch.redirect_hops`, or a redirect back to an address already reached.
    pub const TOO_MANY_REDIRECTS: Name = Name::new("web.too_many_redirects");
    /// The far side answered with a status that is no success and no redirect followed.
    pub const STATUS_REFUSED: Name = Name::new("web.status_refused");
    /// The far side answered "too many requests".
    pub const RATE_LIMITED: Name = Name::new("web.rate_limited");
    /// The far side answered "not found".
    pub const NOT_FOUND: Name = Name::new("web.not_found");
    /// The body is larger than `web.fetch.max_bytes`.
    pub const TOO_LARGE: Name = Name::new("web.too_large");
    /// The answer is not text this pack can read (an image, a binary file).
    pub const NOT_TEXT: Name = Name::new("web.not_text");
    /// No renderer of `web.render.order` gave a page.
    pub const NO_RENDERER_SUCCEEDED: Name = Name::new("web.no_renderer_succeeded");
    /// A provider's or a filler's answer does not read as its form.
    pub const ANSWER_UNREADABLE: Name = Name::new("web.answer_unreadable");
    /// No account of the provider in force is connected at the call's place: `web.provider.connect` first.
    pub const NOT_CONNECTED: Name = Name::new("web.not_connected");
    /// A search at a shipped provider whose answer does not state what the search cost (Brave, context.dev, Tinyfish,
    /// Octen): nothing was sent and nothing was charged.
    pub const PAID_SEARCH_NOT_SENT: Name = Name::new("web.paid_search_not_sent");
    pub const ERROR_WORDS: &[Name] = &[
        INPUT_UNREADABLE, NO_SUCH_ENTRY, NO_PROVIDER, DESTINATION_REFUSED, NOT_A_WEB_ADDRESS, LOGIN_IN_ADDRESS, OTHER_SITE,
        TOO_MANY_REDIRECTS, STATUS_REFUSED, RATE_LIMITED, NOT_FOUND, TOO_LARGE, NOT_TEXT, NO_RENDERER_SUCCEEDED, ANSWER_UNREADABLE,
        NOT_CONNECTED, PAID_SEARCH_NOT_SENT,
    ];
}

/// The name of the pack's own read in `web.render.order`, and of its renderer in a page's six fields.
pub const RENDERER_PLAIN: Name = Name::new("plain");

/// The unit of a search's cost and of `web.price`: millionths of a dollar. The receipt of a search names it.
pub const UNIT_MICRO_USD: Name = Name::new("web.unit.micro_usd");

/// The id of a shipped provider's account, as a kept key's binding names it, and a search's request: the fingerprint
/// of the provider's name.
pub fn provider_account_id(provider: &str) -> core_pack_api::base::fingerprint::Id {
    core_pack_api::base::fingerprint::Id::of(purposes::ACCOUNT, &[provider.as_bytes()])
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> WebBody {
    WebBody::new()
}

/// Every form the declaration names, once each, with its Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}
