//! The declaration of the web pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ACCOUNT_ROWS, EFFECT_PAGE_REQUEST, EFFECT_PAGE_ROWS, EFFECT_SEARCH_REQUEST, PACK, RENDERER_PLAIN, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::decls::setting::{
    AbsentEnd, CompareRule, KeyDecl, Loss, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, MoneyOut, PayerLine, PortDecl, PortOperation,
    Quote, Reach, RolePreset, Undo, VerbDecl, Version, Words,
};

pub const VERSION: Version = Version::new(0, 7, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // A kept page: an Entity with its text as the document, found by words; an erase takes its lineage and mark.
    d.kinds = vec![KindDecl {
        indexed: Indexed { words: true, vector: false, graph: false },
        erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK],
        ..KindDecl::new(kinds::PAGE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) })
    }, KindDecl::new(kinds::PROVIDER_ACCOUNT, kinds::PROVIDER_ACCOUNT, Shape::Table)
        .both_stand()];
    d.effects = [EFFECT_PAGE_ROWS, EFFECT_ACCOUNT_ROWS, EFFECT_PAGE_REQUEST, EFFECT_SEARCH_REQUEST].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_offered = vec![exit_port(), render_port(), source_port()];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.requests = RequestTable { shapes: requests() };
    d.plain_reads = vec![(ports::EXIT, ports::EXIT_PAGE)];
    d
}

/// The port every request leaves through. The base host fills it. One hop of a page is a read outside: it changes
/// nothing at the far side and is safe to send again. A search is a PAID read outside: its rows are of the class
/// `Pay` ([`requests`]), so the Gate sends it once for its act, answers it in the call and hands the act run again
/// the first answer (need WEB-N2): the provider charges each request.
fn exit_port() -> PortDecl {
    let mut page = PortOperation::new(
        ports::EXIT_PAGE,
        Reach::ReadOutside,
        form::REQUEST_FRAME,
        form::FAR_ANSWER,
    );
    page.safe_to_repeat = true;
    let search = PortOperation::new(
        ports::EXIT_SEARCH,
        Reach::ReadOutside,
        form::REQUEST_FRAME,
        form::FAR_ANSWER,
    );
    PortDecl::new(ports::EXIT, form::REQUEST_FRAME, form::FAR_ANSWER)
        .with(page)
        .with(search)
}

/// The port a renderer of another pack fills; it answers inside the vault.
fn render_port() -> PortDecl {
    PortDecl::new(ports::RENDER, form::RENDER_REQUEST, form::RENDER_ANSWER).with(PortOperation::new(ports::RENDER_RENDER, Reach::Inside, form::RENDER_REQUEST, form::RENDER_ANSWER))
}

/// The port a source of search results of another pack fills; it answers inside the vault.
fn source_port() -> PortDecl {
    PortDecl::new(ports::SOURCE, form::SOURCE_QUERY, form::HITS)
        .with(PortOperation::new(ports::SOURCE_DESCRIBE, Reach::Inside, form::NOTHING, form::SOURCE_DESCRIBED))
        .with(PortOperation::new(ports::SOURCE_QUERY, Reach::Inside, form::SOURCE_QUERY, form::HITS))
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let leaves = vec![Loss::SecretLeaving];
    // A look and a search leave (the address is shown to the page's origin, the query to the provider) and write no
    // row. They are declared writes of reversible work, the brief's `CHOICE[read-leaves]` until G78: the sentence-4
    // test shows that the Gate does not stop or ask a read whose request carries a private row's text. Their answers
    // are a page's words, its title and address, or a search's hits: the rare writes that must answer content, so
    // the Gate keeps neither answer for a repeat (the guide, part 3; a kept answer is a row no erase reaches). The
    // one exception is the Gate's own: an act that made a paid read keeps its answer, since a repeat must not pay.
    let look = |name: Name, input: Name, output: Name, effect: Name| VerbDecl { losses: leaves.clone(), answer_not_kept: true, ..VerbDecl::write(name, input, output, REVERSIBLE_WORK, Undo::Unstated, &[effect]) };
    let fetch = look(verbs::FETCH, form::FETCH_ARGS, form::PAGE, EFFECT_PAGE_REQUEST).calling(ports::EXIT, ports::EXIT_PAGE).calling(ports::RENDER, ports::RENDER_RENDER);
    // A paid search holds `web.price` on the place's line when a matching signed spend limit stands (`OfPlaceIfPresent`,
    // WEB-N7), drawing/settling and refusing when exhausted, while places with no matching line still proceed uncovered.
    let mut search = look(
        verbs::SEARCH,
        form::SEARCH_ARGS,
        form::HITS,
        EFFECT_SEARCH_REQUEST,
    )
    .calling(ports::EXIT, ports::EXIT_SEARCH)
    .calling(ports::SOURCE, ports::SOURCE_QUERY);
    search.losses.push(Loss::MoneyLeaving);
    search.money = Some(MoneyOut {
        quote: Quote::Setting {
            key: keys::PRICE,
            unit: crate::UNIT_MICRO_USD,
        },
        payer: PayerLine::OfPlaceIfPresent,
    });
    // A keep and a walk land pages. A landed page is taken back by Memory's archive or erase, which a pack cannot
    // name as an undo (as mail's landed message): the undo is not stated.
    let land = |name: Name, input: Name, output: Name| {
        VerbDecl { losses: leaves.clone(), ..VerbDecl::write(name, input, output, REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_PAGE_ROWS, EFFECT_PAGE_REQUEST]) }
            .calling(ports::EXIT, ports::EXIT_PAGE)
            .calling(ports::RENDER, ports::RENDER_RENDER)
    };
    // What the shipped providers are, by name: a read inside, no request.
    let describe = VerbDecl::read(verbs::SOURCE_DESCRIBE, form::NOTHING, form::SOURCE_DESCRIBED);
    // A walk answers the addresses it could not read: content, so its answer is not kept for a repeat.
    let crawl = VerbDecl { answer_not_kept: true, ..land(verbs::CRAWL, form::CRAWL_ARGS, form::WALKED) };
    // A connect replaces the account's handle; no verb of the pack takes the first one back.
    let connect = VerbDecl::write(verbs::PROVIDER_CONNECT, form::PROVIDER_ACCOUNT, form::PROVIDER_ACCOUNT, REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ACCOUNT_ROWS]);
    vec![fetch, search, land(verbs::KEEP, form::KEEP_ARGS, form::KEPT), crawl, describe, connect]
}

/// Today's values of the numbers the old code held as constants (old `crates/oneiron-web-fetch/src/web_fetch.rs`,
/// `web_acquisition/mod.rs`, `web_fetch/rungs.rs`, `crates/oneiron-verb-wire/src/web_connector/mod.rs`,
/// `crates/oneiron-server/src/web_connector/providers/`).
pub mod defaults {
    /// Old `DEFAULT_MIN_EXTRACTED_CONTENT_BYTES`: the least text a renderer must give while the row of
    /// `web.fetch.min_text_bytes` cannot be read. Nobody has set it by default, and then there is no least.
    pub const MIN_TEXT_BYTES: i64 = 256;
    /// Old `DEFAULT_MAX_RESULTS`.
    pub const SEARCH_RESULTS: i64 = 5;
    /// One price for every provider until WEB-N4: the LARGEST search price among the six shipped providers, so
    /// that no default hold is under a search's cost. Old `crates/oneiron-store/src/settings/web_connector/
    /// provider.rs`, `search_price_micro_usd`: Tavily 8,000, Exa 7,000, Brave 5,000, context.dev 3,000, Octen
    /// 1,000, Tinyfish 0 (millionths of a dollar for one search).
    pub const PRICE_MILLIONTHS: i64 = 8_000;
    /// The provider of the hosted service today.
    pub const SEARCH_PROVIDER: &str = "tavily";
    /// The addresses no request reaches by default (the lead's ruling until WEB-N5: one default, the stricter list
    /// of the pack's brief): the machine's own addresses, the loopback, link-local addresses, a cloud's metadata
    /// services (they hand out its credentials) and the private networks. The Owner of an own machine shortens it.
    pub const FLOOR: &[&str] = &[
        "0.0.0.0/8", "::/128", "localhost", "127.0.0.0/8", "::1/128", "169.254.0.0/16", "fe80::/10",
        "169.254.169.254", "fd00:ec2::254", "100.100.100.200", "metadata.google.internal",
        "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7",
    ];
}

/// The Setting keys, each with its default and its mark. Only the floor on destinations is RISKY.
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    // A bound nobody has set is no bound; one that is set binds.
    let not_set = |name: Name, strictest: i64, rule: CompareRule| {
        KeyDecl::new(name, Value::Absent, Value::Int(strictest), rule)
            .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let list = |entries: &[&str]| Value::List(entries.iter().map(|e| Value::Text((*e).into())).collect());
    let order = list(&[RENDERER_PLAIN.as_str(), "rendered", "outside"]);
    let provider = Value::Text(SEARCH_PROVIDER.into());
    vec![
        // A secret leaving: those addresses reach the machine itself and its network. Larger is stricter.
        KeyDecl::new(keys::DESTINATIONS_FLOOR, list(FLOOR), list(FLOOR), CompareRule::SupersetIsStricter).risky(),
        KeyDecl::new(keys::SEARCH_PROVIDER, provider.clone(), provider, CompareRule::NotComparable),
        int(keys::PRICE, PRICE_MILLIONTHS),
        int(keys::SEARCH_RESULTS, SEARCH_RESULTS).at(&[PlaceKind::Vault, PlaceKind::Person]),
        KeyDecl::new(keys::RENDER_ORDER, order.clone(), order, CompareRule::NotComparable),
        KeyDecl::new(
            keys::CRAWL_OTHER_SITES,
            Value::Bool(true),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky(),
        not_set(keys::FETCH_MAX_BYTES, 0, CompareRule::SmallerIsStricter),
        not_set(keys::FETCH_REDIRECT_HOPS, 0, CompareRule::SmallerIsStricter),
        not_set(
            keys::FETCH_MIN_TEXT_BYTES,
            MIN_TEXT_BYTES,
            CompareRule::LargerIsStricter,
        ),
    ]
}

/// Who may do what by default: a member and their agents read and keep; an admin also connects a provider.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    let member = vec![verbs::FETCH, verbs::SEARCH, verbs::KEEP, verbs::CRAWL, verbs::SOURCE_DESCRIBE];
    let admin = member.iter().cloned().chain([verbs::PROVIDER_CONNECT]).collect();
    vec![RolePreset { role: ADMIN, powers: admin }, RolePreset { role: MEMBER, powers: member }]
}

/// The table of outside requests (D10): each provider's search, of the class pay with the provider's key. The
/// providers' page calls (Tavily `/extract`, Exa `/contents`, context.dev `/v1/web/scrape`, Tinyfish's fetch, Octen
/// `/extract`) are not declared: no code of this build sends them (a page is read by the ladder). The plain read of
/// a page goes to any host outside [`keys::DESTINATIONS_FLOOR`], with no secret in it (need G26).
pub fn requests() -> Vec<RequestShape> {
    let pay = |host: &str, method: &str, path: &str| RequestShape { host: host.into(), method: method.into(), path: path.into(), class: RequestClass::Pay };
    vec![
        pay("api.tavily.com", "POST", "/search"),
        pay("api.exa.ai", "POST", "/search"),
        pay("api.search.brave.com", "GET", "/res/v1/web/search"),
        pay("api.context.dev", "POST", "/v1/web/search"),
        pay("api.search.tinyfish.ai", "GET", "/"),
        pay("api.octen.ai", "POST", "/search"),
        RequestShape::a_plain_read_of_any_host_under(&keys::DESTINATIONS_FLOOR),
    ]
}
