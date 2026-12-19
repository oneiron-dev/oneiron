//! A server's listing, from each transport, as one list of tools; the screen of one tool; the hashes.

use super::Stop;
use super::{ToolsBody, encode, refuse};
use crate::bounds::ParseBounds;
use crate::declaration::{HIDDEN_INSTRUCTIONS, PARAMETER_INJECTION};
use crate::forms::*;
use crate::screening::{
    ListedTool, RULES, SECRET_SHAPE_RULE, ScreenPhrases, UNRESOLVED, all_may_be_lifted,
    kept_findings, screen_tool_all,
};
use crate::tool_schema::ResolvedToolSchema;
use crate::{keys, ports, purposes, reply_wire, translate, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::secret::Destination;
use core_pack_api::{
    ActContext, CoreCalls, FarAnswer, LoginUse, PortAnswer, PortCall, RequestFrame,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// One tool as a server lists it, before the screen.
#[derive(Clone)]
pub(crate) struct Listed {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub output_schema: Option<Value>,
    pub header_parameters: Vec<String>,
    pub class: ToolClass,
    pub data_ceiling: DataClass,
    pub price_micros: Option<u64>,
    pub http: Option<String>,
    /// The lister stated that a call reaches no person and no public outside the vault.
    pub stays_inside: bool,
}

/// The bytes of one listed tool that the listing's bound counts: every field of its shape that is kept, the
/// header names and the request shapes among them.
pub(crate) fn listed_bytes(tool: &Listed) -> usize {
    let schemas = tool.input_schema.to_string().len()
        + tool
            .output_schema
            .as_ref()
            .map_or(0, |schema| schema.to_string().len());
    tool.name.len()
        + tool.description.len()
        + schemas
        + tool
            .header_parameters
            .iter()
            .map(String::len)
            .sum::<usize>()
        + tool.http.as_ref().map_or(0, String::len)
}

/// The most pages of one tool server's `tools/list`. A ceiling in code: it keeps one act finite; the listing's
/// size is bounded by `manifest_bytes`.
pub(crate) const MOST_LISTING_PAGES: u64 = 4096;

/// Every `tools/list` page, in the server's order (old `connector_admission_host.rs`, FIX 8196): `page` sends the
/// request numbered by its first argument with its params and answers that page's tools and next cursor. A cursor
/// the server already gave, which would page forever, refuses the listing; so does a page past the ceiling, and the
/// first page whose tools bring the listing past `most_bytes` (`manifest_bytes`): no page more is asked.
pub(crate) fn list_pages(
    most_bytes: usize,
    mut page: impl FnMut(u64, Value) -> Result<(Vec<Listed>, Option<String>), Stop>,
) -> Result<Vec<Listed>, Stop> {
    let (mut tools, mut cursor, mut seen, mut bytes) =
        (Vec::new(), None::<String>, BTreeSet::new(), 0usize);
    for number in 1..=MOST_LISTING_PAGES {
        let params = cursor
            .take()
            .map_or_else(|| json!({}), |cursor| json!({ "cursor": cursor }));
        let (listed, next) = page(number, params)?;
        bytes = listed
            .iter()
            .map(listed_bytes)
            .fold(bytes, usize::saturating_add);
        if bytes > most_bytes {
            return Err(refuse(words::LISTING_REFUSED, format!("the listing is past manifest_bytes ({most_bytes}) of the Setting {} at page {number}", keys::PARSE_BOUNDS)).into());
        }
        tools.extend(listed);
        match next {
            Some(next) if !seen.insert(next.clone()) => {
                return Err(refuse(
                    words::LISTING_REFUSED,
                    "the server's tools/list cursor repeats",
                )
                .into());
            }
            Some(next) => cursor = Some(next),
            None => return Ok(tools),
        }
    }
    Err(refuse(
        words::LISTING_REFUSED,
        format!("the server's tools/list goes on past {MOST_LISTING_PAGES} pages"),
    )
    .into())
}

pub(crate) struct Listing {
    pub revision: String,
    pub tools: Vec<Listed>,
    /// How many operations of a description file the translator left out (a method no tool is made for, media
    /// alone): a count, never their text, which the screen did not read.
    pub skipped: u32,
}

/// The host and the path of an endpoint: an `https` address with a host, the default port and no login in it. A
/// request names its host alone (`RequestFrame` carries no scheme and no port: the base host's route for the host
/// decides both), so an address that names another scheme or port is refused, never sent somewhere else.
pub(crate) fn endpoint_parts(endpoint: &str) -> Result<(String, String), Refusal> {
    let bad = || {
        refuse(
            words::INPUT_UNREADABLE,
            "the server's address is not an https address with a host, the default port and no login in it (a request names no scheme and no port)",
        )
    };
    let url = url::Url::parse(endpoint).map_err(|_| bad())?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(bad());
    }
    Ok((
        url.host_str().ok_or_else(bad)?.to_owned(),
        url.path().to_owned(),
    ))
}

/// The query pairs of an endpoint as the Owner typed it: they travel with every request to it.
pub(crate) fn endpoint_query(endpoint: &str) -> Vec<(String, String)> {
    url::Url::parse(endpoint)
        .map(|url| {
            url.query_pairs()
                .map(|(name, value)| (name.into_owned(), value.into_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// One POST of a JSON-RPC message to a tool server (old `connector_call_host/json_wire.rs`): the content type, what
/// is accepted, and the pinned revision of the protocol.
pub(crate) fn json_rpc_frame(
    endpoint: &str,
    revision: &str,
    message: &Value,
) -> Result<RequestFrame, Refusal> {
    let (host, path) = endpoint_parts(endpoint)?;
    crate::qualification_receipt::validate_protocol_revision(revision)
        .map_err(|why| refuse(words::INPUT_UNREADABLE, why))?;
    let mut headers: Vec<(String, String)> = reply_wire::json_post_headers(None)
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    headers.push(("mcp-protocol-version".to_owned(), revision.to_owned()));
    Ok(RequestFrame {
        host,
        method: "POST".into(),
        path,
        query: endpoint_query(endpoint),
        headers,
        body: serde_json::to_vec(message).expect("a JSON value encodes"),
        ..RequestFrame::default()
    })
}

/// The tools of a tool server's answer to `tools/list`: for each its name, description, `inputSchema`,
/// `outputSchema` and the hints of its `annotations`. A tool that says it only reads is a read; one that says it
/// does not destroy is a write; any other may destroy. What the server says of itself is believed only as far as
/// the slate's yes admits it. One page: its tools and the `nextCursor` it names, for the request numbered `id`.
pub(crate) fn read_tool_server_listing(
    content_type: Option<&str>,
    body: &[u8],
    id: u64,
    bounds: &ParseBounds,
) -> Result<(Vec<Listed>, Option<String>), Refusal> {
    let refused = |why: &str| refuse(words::LISTING_REFUSED, why);
    let (message, _) = reply_wire::read_reply(content_type, body, id, bounds)
        .map_err(|fault| fault.refusal(refused("the listing does not read")))?
        .ok_or_else(|| refused("no message answers the listing request"))?;
    let tools = message
        .pointer("/result/tools")
        .and_then(Value::as_array)
        .ok_or_else(|| refused("the listing holds no list of tools"))?;
    let next = message
        .pointer("/result/nextCursor")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let tools: Result<Vec<Listed>, Refusal> = tools
        .iter()
        .map(|tool| {
            let text = |name: &str| {
                tool.get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let hint = |name: &str| {
                tool.pointer(&format!("/annotations/{name}"))
                    .and_then(Value::as_bool)
            };
            let class = if hint("readOnlyHint") == Some(true) {
                ToolClass::Read
            } else if hint("destructiveHint") == Some(false) {
                ToolClass::Write
            } else {
                ToolClass::Destructive
            };
            Ok(Listed {
                name: text("name"),
                description: text("description"),
                input_schema: tool.get("inputSchema").cloned().unwrap_or(Value::Null),
                output_schema: tool.get("outputSchema").cloned(),
                header_parameters: header_names(tool.get("inputSchema").unwrap_or(&Value::Null)),
                class,
                data_ceiling: DataClass::Public,
                price_micros: None,
                http: None,
                // Old `connector_admission_host.rs`: a tool is open-world unless it says `openWorldHint: false`.
                stays_inside: hint("openWorldHint") == Some(false),
            })
        })
        .collect();
    Ok((tools?, next))
}

/// The header names a tool's input schema declares, lower-cased and sorted; a declaration this pack does not read
/// names `x-mcp-header` itself, which keeps the tool out at the screen.
fn header_names(schema: &Value) -> Vec<String> {
    let mut names: Vec<String> = crate::http_call::declared_header_arguments(schema).map_or_else(
        |_| vec!["x-mcp-header".to_owned()],
        |declared| declared.into_iter().map(|(_, header)| header).collect(),
    );
    names.sort();
    names.dedup();
    names
}

/// The finding of a tool that would carry a header no tool carries, or that declares one this pack cannot send.
pub(crate) fn header_finding(names: &[String]) -> Option<&'static str> {
    names
        .iter()
        .any(|name| {
            name == "x-mcp-header"
                || crate::http_call::HEADERS_NO_TOOL_CARRIES.contains(&name.as_str())
                || http::HeaderName::from_bytes(name.as_bytes()).is_err()
        })
        .then_some(crate::screening::HEADER_NO_TOOL_CARRIES)
}

/// The same request, naming the server's kept login when it has one: the broker places the value at the request's
/// own host and nowhere else. The account is the server's id.
pub(crate) fn with_login(frame: RequestFrame, server: Id, login: Option<Id>) -> RequestFrame {
    let login = login.map(|login| LoginUse {
        login,
        account: server,
        destination: Destination {
            host: frame.host.clone(),
            subdomains: false,
        },
    });
    RequestFrame { login, ..frame }
}

/// True when a module's planned request is one its tool described at admission: the same host and method, and
/// the path itself or, for a shape that ends in `*`, a path under it.
pub(crate) fn planned_within(
    shapes: &[ModuleRequestShape],
    host: &str,
    method: &str,
    path: &str,
) -> bool {
    shapes.iter().any(|shape| {
        shape.host.eq_ignore_ascii_case(host)
            && shape.method.eq_ignore_ascii_case(method)
            && path_fits(&shape.path, path)
    })
}

/// A request's path fits a shape segment by segment: the rule of the core's table of outside requests
/// (`core-secret` broker `path_matches`: `*` is one segment, the last one too; a last `**` is one or more here,
/// where the Gate's takes zero or more, so this fit is the stricter), and a segment `*<end>`
/// (`*:batchUpdate`) for one non-empty segment ending in `<end>`. No `*` crosses a `/`; the query is not the path.
// NEED[TOOLS-N7]: the rule is spelled again here until `core_pack_api` names the Gate's, with the `*<end>` segment.
pub(crate) fn path_fits(shape: &str, path: &str) -> bool {
    let segments = |p: &str| {
        p.split(['?', '#'])
            .next()
            .unwrap_or("")
            .split('/')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let (shape, path) = (segments(shape), segments(path));
    for (i, part) in shape.iter().enumerate() {
        if part == "**" && i + 1 == shape.len() {
            return path.len() > i;
        }
        let Some(seg) = path.get(i) else { return false };
        let fits = match part.strip_prefix('*') {
            Some(end) => !end.contains('*') && seg.len() > end.len() && seg.ends_with(end),
            None => part == seg,
        };
        if !fits {
            return false;
        }
    }
    path.len() == shape.len()
}

/// A tool's hash: everything the screen saw of it, framed.
pub(crate) fn shape_hash(name: &str, shape: &ToolShape) -> Id {
    let seen = (
        name,
        &shape.description,
        &shape.input_schema,
        &shape.output_schema,
        &shape.header_parameters,
        shape.class,
        shape.data_ceiling,
        shape.price_micros,
        &shape.http,
        shape.stays_inside,
    );
    Id::of(purposes::TOOL_HASH, &[&encode(&seen)])
}

/// The hash of a server's declaration: its revision and, by name, the hash of the newest shape of every tool it
/// lists.
pub(crate) fn declaration_hash(revision: &str, tools: &[ToolRow]) -> Id {
    let listed: BTreeMap<&str, Id> = tools
        .iter()
        .filter(|tool| tool.state != ToolState::Dropped)
        .map(|tool| {
            (
                tool.name.as_str(),
                tool.staged.as_ref().map_or(tool.hash, |staged| staged.hash),
            )
        })
        .collect();
    Id::of(purposes::DECLARATION, &[&encode(&(revision, listed))])
}

fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

impl ToolsBody {
    /// Lists a server's tools. A module answers inside the vault; a description file is handed in and translated;
    /// a tool server is asked by a request (`tools/list`: no argument of a caller is in it; with the server's login
    /// bound it leaves to that login's destination).
    pub(super) fn list(
        &self,
        cx: &ActContext,
        core: &dyn CoreCalls,
        server: Id,
        login: Option<Id>,
        transport: &Transport,
        pinned: Option<&str>,
        asked_revision: &str,
        document: &[u8],
    ) -> Result<Listing, Stop> {
        let bounds = self.bounds(cx);
        let refused = |why: String| refuse(words::LISTING_REFUSED, why);
        match transport {
            Transport::Module { pack } => {
                let request = encode(&ModuleDescribe {
                    pinned_revision: pinned.map(str::to_owned),
                });
                // A describe the module's filler holds for an ask makes the registration or refresh wait on it.
                let answer = match core.call_port(
                    &PortCall::new(ports::MODULE, ports::MODULE_DESCRIBE).filled_by(pack.clone()),
                    &request,
                    None,
                ) {
                    PortAnswer::Held(held) => return Err(Stop::Held(held)),
                    other => other.answered()?,
                };
                let described: ModuleDescribed = postcard::from_bytes(&answer)
                    .map_err(|_| refused("the module's answer does not read as its form".into()))?;
                let tools = described
                    .tools
                    .into_iter()
                    .map(|t| Listed {
                        name: t.name,
                        description: t.description,
                        // A schema whose text is no JSON reads as no schema: the tool is kept out as unresolved.
                        input_schema: serde_json::from_str(&t.input_schema).unwrap_or(Value::Null),
                        output_schema: t
                            .output_schema
                            .and_then(|text| serde_json::from_str(&text).ok()),
                        header_parameters: t
                            .header_parameters
                            .iter()
                            .map(|name| name.to_ascii_lowercase())
                            .collect(),
                        class: t.class,
                        data_ceiling: t.data_ceiling,
                        price_micros: t.price_micros,
                        // Where a call of the tool may go is a part of what is admitted (and of the tool's hash):
                        // a planned request is held to these shapes.
                        http: Some(serde_json::to_string(&t.requests).expect("plain data")),
                        stays_inside: t.sends_outward == Some(false),
                    })
                    .collect();
                Ok(Listing {
                    revision: described.revision,
                    tools,
                    skipped: 0,
                })
            }
            Transport::Described { endpoint } => {
                endpoint_parts(endpoint)?;
                let translation =
                    translate::translate(document, endpoint, &bounds).map_err(refused)?;
                let tools = translation
                    .tools
                    .into_iter()
                    .map(|t| Listed {
                        name: t.name,
                        description: t.description,
                        header_parameters: header_names(&t.input_schema),
                        input_schema: t.input_schema,
                        output_schema: t.output_schema,
                        class: if t.read_only {
                            ToolClass::Read
                        } else if t.destructive {
                            ToolClass::Destructive
                        } else {
                            ToolClass::Write
                        },
                        data_ceiling: DataClass::Public,
                        price_micros: None,
                        http: Some(serde_json::to_string(&t.http).expect("an operation encodes")),
                        // A description file says nothing of who a call reaches: each writing operation is a send.
                        stays_inside: false,
                    })
                    .collect();
                Ok(Listing {
                    revision: translation.revision,
                    tools,
                    skipped: u32::try_from(translation.skipped.len()).unwrap_or(u32::MAX),
                })
            }
            Transport::Requests { endpoint } => {
                let revision = pinned.unwrap_or(asked_revision);
                let tools = list_pages(bounds.manifest_bytes, |number, params| {
                    let frame = with_login(
                        json_rpc_frame(
                            endpoint,
                            revision,
                            &json!({"jsonrpc": "2.0", "id": number, "method": "tools/list", "params": params}),
                        )?,
                        server,
                        login,
                    );
                    let answer = core
                        .call_port(
                            &PortCall::new(ports::EXIT, ports::EXIT_READ),
                            &frame.encode(),
                            None,
                        )
                        .answered()?;
                    let far = FarAnswer::read(&answer)
                        .ok_or_else(|| refused("the server's answer does not read".into()))?;
                    if far.status != 200 {
                        return Err(refused(format!(
                            "the server answered the listing request with status {}",
                            far.status
                        ))
                        .into());
                    }
                    Ok(read_tool_server_listing(
                        far.header("content-type"),
                        &far.body,
                        number,
                        &bounds,
                    )?)
                })?;
                Ok(Listing {
                    revision: revision.to_owned(),
                    tools,
                    skipped: 0,
                })
            }
            Transport::ChildProcess => Err(refuse(
                words::TRANSPORT_NOT_BUILT,
                "a server that is a child process waits for the runner of fenced programs",
            )
            .into()),
        }
    }

    /// Screens a listing tool by tool (old pull request 8859): a clean tool waits for a slate (`Staged`), a tool
    /// that trips is `Flagged` with the rule's name. Only a fault of the whole listing refuses it all: a name
    /// listed twice, a name that is empty or over 128 bytes, a revision that is no revision. `lifted` holds, by
    /// name, the hash the Owner lifted the screen for and the findings he lifted it over: exactly that shape with
    /// exactly those findings stays lifted. Every finding is kept, each rule checked on its own; a finding that
    /// is never lifted keeps its tool out whatever stands beside it.
    pub(crate) fn screen(
        &self,
        cx: &ActContext,
        listing: Listing,
        lifted: &BTreeMap<String, (Id, Option<String>)>,
        july: bool,
    ) -> Result<Vec<ToolRow>, Refusal> {
        let refused = |why: String| refuse(words::LISTING_REFUSED, why);
        crate::qualification_receipt::validate_protocol_revision(&listing.revision).map_err(
            |_| {
                refused(
                    "the revision is not 1 to 128 bytes of letters, digits, '.', '-' and '_'"
                        .into(),
                )
            },
        )?;
        let mut names = BTreeSet::new();
        for tool in &listing.tools {
            if tool.name.is_empty() || tool.name.len() > 128 {
                return Err(refused(
                    "a listed tool's name is empty or over 128 bytes".into(),
                ));
            }
            if !names.insert(tool.name.as_str()) {
                return Err(refused(
                    "a tool's name is listed twice: which of the two is meant cannot be told"
                        .into(),
                ));
            }
        }
        let bounds = screen_bounds(self, cx, july);
        // The whole listing is bounded like the old declaration of one server (`manifest_bytes`).
        let size: usize = listing.tools.iter().map(listed_bytes).sum();
        if size > bounds.manifest_bytes {
            return Err(refused(format!(
                "the listing is past manifest_bytes ({}) of the Setting {}",
                bounds.manifest_bytes,
                keys::PARSE_BOUNDS
            )));
        }
        // The Owner's known-bad patterns are a Setting of his (old: the pack install policy's); a value that is not
        // a list of patterns refuses the listing, as the old screen did when the policy was unavailable.
        let patterns = self.setting(cx, &keys::SCREEN_KNOWN_BAD_PATTERNS);
        let known_bad_patterns = patterns.as_list().and_then(|list| {
            list.iter()
                .map(|p| p.as_text().map(str::to_owned))
                .collect::<Option<Vec<String>>>()
        });
        let not_patterns = || {
            refused(format!(
                "the Setting {} is not a list of patterns of 1 to 256 bytes",
                keys::SCREEN_KNOWN_BAD_PATTERNS
            ))
        };
        let phrases = ScreenPhrases {
            hidden_instructions: lines(HIDDEN_INSTRUCTIONS),
            parameter_injection: lines(PARAMETER_INJECTION),
            known_bad_patterns: known_bad_patterns.ok_or_else(not_patterns)?,
        };
        phrases.check().map_err(|_| not_patterns())?;
        let screen_on = self.switch(cx, &keys::SCREEN_ON);
        // The secret-shape scan is the core's and a body cannot call it yet (the pack's need TOOLS-N2): the rule
        // does not run, and every tool screened now says so in its row (`rules_not_run`), never that it is clean.
        let secret_scan: Option<&dyn Fn(&str) -> bool> = None;
        let rules_not_run: Vec<String> = if !screen_on {
            RULES.iter().map(|rule| (*rule).to_owned()).collect()
        } else {
            secret_scan
                .is_none()
                .then(|| SECRET_SHAPE_RULE.to_owned())
                .into_iter()
                .collect()
        };
        let no_secret_scan = |text: &str| secret_scan.is_some_and(|scan| scan(text));
        let canonical = |schema: &ResolvedToolSchema| {
            serde_json::to_string(schema.canonical()).expect("a JSON value encodes")
        };
        // With the screen off a schema must still resolve: one that does not is kept out, typed, never stored empty.
        let screened = |tool: &ListedTool| -> (Option<ResolvedToolSchema>, Vec<&'static str>) {
            if screen_on {
                let (resolved, findings) =
                    screen_tool_all(tool, &phrases, &bounds, &no_secret_scan);
                return (
                    resolved,
                    findings.into_iter().map(|finding| finding.rule).collect(),
                );
            }
            ResolvedToolSchema::parse(&tool.input_schema, &bounds).map_or_else(
                |_| (None, vec![UNRESOLVED]),
                |resolved| (Some(resolved), Vec::new()),
            )
        };
        let text_alone = |name: &str, text: &str| ListedTool {
            name: name.to_owned(),
            description: text.to_owned(),
            input_schema: json!({"type": "object"}),
        };
        // A tool described as `Send` that its lister also says reaches nobody outside contradicts itself: the
        // listing is refused, naming the tool (by its place when its name trips the screen).
        if let Some((place, tool)) = listing
            .tools
            .iter()
            .enumerate()
            .find(|(_, tool)| tool.class == ToolClass::Send && tool.stays_inside)
        {
            let named = if screened(&text_alone(&tool.name, "")).1.is_empty() {
                format!("the tool {}", tool.name)
            } else {
                format!("tool number {} of the listing", place + 1)
            };
            return Err(refuse(
                words::CLASS_CONTRADICTION,
                format!(
                    "{named} is described as Send and as reaching nobody outside the vault: a Send tool sends"
                ),
            ));
        }
        Ok(listing
            .tools
            .into_iter()
            .map(|listed| {
                let tool = ListedTool {
                    name: listed.name.clone(),
                    description: listed.description.clone(),
                    input_schema: listed.input_schema,
                };
                let name_trips = screen_on && !screened(&text_alone(&listed.name, "")).1.is_empty();
                // A tool that trips keeps its resolved schema, when it has one, for the Owner's look. A tool whose
                // schema did not resolve is kept with the schema's text as listed, never as an empty schema: it
                // waits flagged with the reason and is never lifted.
                let (resolved, mut rules) = screened(&tool);
                let input_schema = resolved
                    .as_ref()
                    .map_or_else(|| tool.input_schema.to_string(), canonical);
                // The output schema only types the reply: one that does not pass the same screen is dropped.
                let output_schema = listed
                    .output_schema
                    .and_then(|schema| {
                        Some(screened(&ListedTool {
                            name: tool.name.clone(),
                            description: String::new(),
                            input_schema: schema,
                        }))
                        .filter(|(_, rules)| rules.is_empty())
                        .and_then(|(resolved, _)| resolved)
                    })
                    .map(|resolved| canonical(&resolved));
                let (header_parameters, header_rule) =
                    resolved_header_check(july, resolved.as_ref(), listed.header_parameters);
                // Where a call goes (a translated operation, a module's request shapes) and the header names are
                // text of the server's that `tools.describe` hands on: screened like the rest.
                let extra_text = format!(
                    "{} {}",
                    listed.http.as_deref().unwrap_or_default(),
                    header_parameters.join(" ")
                );
                rules.extend(screened(&text_alone("", &extra_text)).1);
                rules.extend(header_rule);
                let finding = kept_findings(rules);
                // A header argument reaches the wire as a header, a class of its own: a tool that takes one is
                // admitted with that ceiling, and the slate shows it.
                let data_ceiling = if header_parameters.is_empty() {
                    listed.data_ceiling
                } else {
                    listed.data_ceiling.max(DataClass::Header)
                };
                let shape = ToolShape {
                    description: listed.description,
                    input_schema,
                    output_schema,
                    header_parameters,
                    class: listed.class,
                    data_ceiling,
                    price_micros: listed.price_micros,
                    http: listed.http,
                    hash: Id::of(purposes::TOOL_HASH, &[]),
                    stays_inside: listed.stays_inside,
                };
                let hash = shape_hash(&listed.name, &shape);
                let lifted_for = lifted
                    .get(&listed.name)
                    .filter(|(lifted, over)| {
                        *lifted == hash
                            && *over == finding
                            && finding.as_deref().is_some_and(all_may_be_lifted)
                    })
                    .map(|(lifted, _)| *lifted);
                let state = if finding.is_some() && lifted_for.is_none() {
                    ToolState::Flagged
                } else {
                    ToolState::Staged
                };
                ToolRow {
                    name: listed.name,
                    description: shape.description,
                    input_schema: shape.input_schema,
                    output_schema: shape.output_schema,
                    header_parameters: shape.header_parameters,
                    class: shape.class,
                    data_ceiling: shape.data_ceiling,
                    price_micros: shape.price_micros,
                    http: shape.http,
                    hash,
                    state,
                    finding,
                    lifted_for,
                    staged: None,
                    name_trips,
                    stays_inside: shape.stays_inside,
                    rules_not_run: rules_not_run.clone(),
                    accepted_mode: None,
                }
            })
            .collect())
    }
}

fn screen_bounds(body: &ToolsBody, cx: &ActContext, july: bool) -> ParseBounds {
    if july {
        super::modern::july_parse_bounds(body, cx).0
    } else {
        body.bounds(cx)
    }
}

fn resolved_header_check(
    july: bool,
    resolved: Option<&ResolvedToolSchema>,
    raw_headers: Vec<String>,
) -> (Vec<String>, Option<&'static str>) {
    if !july {
        let finding = header_finding(&raw_headers);
        return (raw_headers, finding);
    }
    let Some(resolved) = resolved else {
        return (Vec::new(), None);
    };
    match super::modern::july_headers(resolved.canonical()) {
        Ok(names) => {
            let finding = header_finding(&names);
            (names, finding)
        }
        Err(()) => (Vec::new(), Some(crate::screening::HEADER_NO_TOOL_CARRIES)),
    }
}

/// The shape of a tool's row.
pub(crate) fn shape_of(tool: &ToolRow) -> ToolShape {
    ToolShape {
        description: tool.description.clone(),
        input_schema: tool.input_schema.clone(),
        output_schema: tool.output_schema.clone(),
        header_parameters: tool.header_parameters.clone(),
        class: tool.class,
        data_ceiling: tool.data_ceiling,
        price_micros: tool.price_micros,
        http: tool.http.clone(),
        hash: tool.hash,
        stays_inside: tool.stays_inside,
    }
}

/// A tool's row with this shape in force. Only a shape the screen passed clean is ever staged: the finding and the
/// lift of the shape it replaces end with that shape.
pub(crate) fn with_shape(tool: ToolRow, shape: ToolShape) -> ToolRow {
    ToolRow {
        finding: None,
        lifted_for: None,
        description: shape.description,
        input_schema: shape.input_schema,
        output_schema: shape.output_schema,
        header_parameters: shape.header_parameters,
        class: shape.class,
        data_ceiling: shape.data_ceiling,
        price_micros: shape.price_micros,
        http: shape.http,
        hash: shape.hash,
        stays_inside: shape.stays_inside,
        staged: None,
        ..tool
    }
}

#[cfg(test)]
mod tests {

    /// A tool server's frame keeps the endpoint's query; an address the frame cannot carry (another scheme, an
    /// explicit port) is refused, not sent to the host's default route (reading MED, listing.rs:36).
    #[test]
    fn a_tool_servers_frame_keeps_the_endpoints_query_and_an_address_it_cannot_carry_is_refused() {
        let frame = json_rpc_frame(
            "https://tools.example/mcp?tenant=t1",
            "2025-06-18",
            &json!({}),
        )
        .expect("a frame");
        assert_eq!(
            (
                frame.host.as_str(),
                frame.path.as_str(),
                frame.query.clone()
            ),
            (
                "tools.example",
                "/mcp",
                vec![("tenant".to_owned(), "t1".to_owned())]
            )
        );
        for endpoint in [
            "http://tools.example/mcp",
            "https://tools.example:8443/mcp",
            "https://user@tools.example/mcp",
        ] {
            assert!(endpoint_parts(endpoint).is_err(), "{endpoint}");
        }
    }

    use super::*;

    /// A tool server's answer to `tools/list` (the protocol's own shape: `result.tools[]` with `name`,
    /// `description`, `inputSchema`, `outputSchema`, `annotations`) reads as the pack's listing, as a JSON body and
    /// as an event stream; the class is the server's own hint, and with no hint a tool may destroy.
    #[test]
    fn a_tool_servers_listing_reads_from_a_json_body_and_from_an_event_stream_and_a_tool_with_no_hint_may_destroy()
     {
        let schema = json!({"type": "object", "properties": {"q": {"type": "string"}}});
        let message = json!({"jsonrpc": "2.0", "id": 1, "result": {"tools": [
            {"name": "search", "description": "Finds notes.", "inputSchema": schema, "annotations": {"readOnlyHint": true}},
            {"name": "append", "inputSchema": schema, "annotations": {"destructiveHint": false}},
            {"name": "wipe", "inputSchema": schema}
        ]}});
        let body = serde_json::to_vec(&message).unwrap();
        let stream = format!("event: message\ndata: {message}\n\n");
        for (content_type, bytes) in [
            ("application/json", body.as_slice()),
            ("text/event-stream", stream.as_bytes()),
        ] {
            let listed =
                read_tool_server_listing(Some(content_type), bytes, 1, &ParseBounds::default())
                    .expect(content_type)
                    .0;
            let seen: Vec<(&str, ToolClass)> = listed
                .iter()
                .map(|tool| (tool.name.as_str(), tool.class))
                .collect();
            assert_eq!(
                seen,
                [
                    ("search", ToolClass::Read),
                    ("append", ToolClass::Write),
                    ("wipe", ToolClass::Destructive)
                ],
                "{content_type}"
            );
            assert_eq!(
                (listed[0].description.as_str(), &listed[0].input_schema),
                ("Finds notes.", &schema)
            );
        }
        assert!(
            read_tool_server_listing(
                Some("application/json"),
                br#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
                1,
                &ParseBounds::default()
            )
            .is_err(),
            "an answer with no list of tools is no listing"
        );
        assert!(
            read_tool_server_listing(
                Some("application/json"),
                br#"{"jsonrpc":"2.0","id":2,"result":{"tools":[]}}"#,
                1,
                &ParseBounds::default()
            )
            .is_err(),
            "an answer to another request is no listing"
        );
    }

    /// A request to a tool server is one POST of JSON to its address, naming the pinned revision; an address with a
    /// login in it, or one that is no http address, makes no request; a kept login is named by its handle for the
    /// request's own host alone.
    #[test]
    fn a_request_to_a_tool_server_is_one_json_post_that_names_the_pinned_revision_and_its_login_by_handle()
     {
        let frame = json_rpc_frame(
            "https://tools.example/mcp",
            "2025-06-18",
            &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        )
        .expect("a frame");
        assert_eq!(
            (
                frame.host.as_str(),
                frame.method.as_str(),
                frame.path.as_str()
            ),
            ("tools.example", "POST", "/mcp")
        );
        let header = |name: &str| {
            frame
                .headers
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(
            (header("content-type"), header("mcp-protocol-version")),
            (Some("application/json"), Some("2025-06-18"))
        );
        assert!(
            !frame
                .headers
                .iter()
                .any(|(name, _)| name == "authorization"),
            "the pack names no authorization header"
        );
        for bad in [
            "https://user:stand-in-token-0001@tools.example/mcp",
            "ftp://tools.example/mcp",
            "not an address",
        ] {
            assert!(
                json_rpc_frame(bad, "2025-06-18", &json!({})).is_err(),
                "{bad}"
            );
        }
        let (server, login) = (
            Id::of(purposes::SERVER, &[b"s"]),
            Id::of(purposes::SERVER, &[b"a handle"]),
        );
        let named = with_login(frame.clone(), server, Some(login))
            .login
            .expect("named");
        assert_eq!(
            (
                named.login,
                named.account,
                named.destination.host.as_str(),
                named.destination.subdomains
            ),
            (login, server, "tools.example", false)
        );
        assert!(with_login(frame, server, None).login.is_none());
    }
}

#[cfg(test)]
mod hash_tests {
    use super::*;

    /// A tool's hash binds everything the screen saw of it: the Owner's lift and a call's plan name exactly one
    /// shape. Each field changed alone gives another hash, and so does the tool's name.
    #[test]
    fn a_tools_hash_changes_with_each_field_the_screen_saw_and_with_its_name() {
        let base = ToolShape {
            description: "d".into(),
            input_schema: "{}".into(),
            output_schema: None,
            header_parameters: vec![],
            class: ToolClass::Read,
            data_ceiling: DataClass::Public,
            price_micros: None,
            http: None,
            hash: Id::of(purposes::TOOL_HASH, &[]),
            stays_inside: false,
        };
        let changed = [
            ToolShape {
                description: "e".into(),
                ..base.clone()
            },
            ToolShape {
                input_schema: "{ }".into(),
                ..base.clone()
            },
            ToolShape {
                output_schema: Some("{}".into()),
                ..base.clone()
            },
            ToolShape {
                header_parameters: vec!["x-team".into()],
                ..base.clone()
            },
            ToolShape {
                class: ToolClass::Write,
                ..base.clone()
            },
            ToolShape {
                data_ceiling: DataClass::Personal,
                ..base.clone()
            },
            ToolShape {
                price_micros: Some(0),
                ..base.clone()
            },
            ToolShape {
                http: Some("{}".into()),
                ..base.clone()
            },
        ];
        let mut hashes: BTreeSet<Id> = changed.iter().map(|shape| shape_hash("t", shape)).collect();
        hashes.extend([shape_hash("t", &base), shape_hash("u", &base)]);
        assert_eq!(hashes.len(), changed.len() + 2);
        // The hash a shape carries is not part of what is hashed.
        assert_eq!(
            shape_hash(
                "t",
                &ToolShape {
                    hash: shape_hash("t", &base),
                    ..base.clone()
                }
            ),
            shape_hash("t", &base)
        );
    }
}

#[cfg(test)]
mod shape_tests {
    use super::*;

    /// A planned request is within a tool's admitted shapes by its host, its method and its path: the path itself,
    /// or a path under a shape that ends in `*`. Another host, another method or a path beside it is outside.
    #[test]
    fn a_planned_request_is_held_to_the_host_the_method_and_the_path_the_tool_described() {
        let shape = |path: &str| ModuleRequestShape {
            host: "api.example".into(),
            method: "GET".into(),
            path: path.into(),
        };
        let shapes = [shape("/v1/notes/*"), shape("/v1/me")];
        for (host, method, path, within) in [
            ("api.example", "GET", "/v1/notes/7", true),
            ("API.example", "get", "/v1/me", true),
            ("api.example", "GET", "/v1/me/keys", false),
            ("api.example", "DELETE", "/v1/notes/7", false),
            ("other.example", "GET", "/v1/notes/7", false),
            ("api.example", "GET", "/v1/note", false),
        ] {
            assert_eq!(
                planned_within(&shapes, host, method, path),
                within,
                "{method} {host}{path}"
            );
        }
        assert!(
            !planned_within(&[], "api.example", "GET", "/v1/me"),
            "a tool that described no shape plans no request"
        );
    }
}
