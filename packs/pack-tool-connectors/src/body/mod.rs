//! The body of the tools pack: `life` (a server from its registration to its removal), `call` (the three call
//! verbs), and here the dispatch, the rows' readers and the two reads.

mod call;
pub(crate) mod discover;
pub(crate) mod events;
mod life;
pub(crate) mod listing;
pub(crate) mod modern;

pub(crate) use life::Stop;

use crate::bounds::ParseBounds;
use crate::forms::*;
use crate::{PACK, declaration, keys, kinds, purposes, typescript, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{MemoryCalls, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body: it holds the declaration it was built with, to read a verb's line and a key's default.
pub struct ToolsBody(Declaration);

impl ToolsBody {
    pub fn new() -> ToolsBody {
        ToolsBody(declaration())
    }

    /// A Setting in force for this act; the declared default when the act carries none.
    pub(crate) fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || {
            self.0
                .keys
                .iter()
                .find(|decl| &decl.name == key)
                .map(|decl| decl.default.clone())
        };
        cx.settings
            .get(key)
            .cloned()
            .or_else(declared)
            .expect("a key the body reads is a key the pack declares")
    }

    pub(crate) fn switch(&self, cx: &ActContext, key: &Name) -> bool {
        self.setting(cx, key).as_bool().expect("the key is a Bool")
    }

    /// The parsers' bounds: those `tools.parse.bounds` and `tools.mcp.bounds` name, and for the rest what holds
    /// while nobody has set one.
    pub(crate) fn bounds(&self, cx: &ActContext) -> ParseBounds {
        let mut b = ParseBounds::default();
        let set = self.setting(cx, &keys::PARSE_BOUNDS);
        for (name, field) in b.entries() {
            *field = bound_named(&set, name).unwrap_or(*field);
        }
        b.screen_text_bytes = modern::mcp_bounds(self, cx).screen_text_bytes;
        b
    }
}

/// One entry of a Setting that is a map of bounds: none while the map does not name it. A value that is no count
/// lets nothing through.
pub(crate) fn bound_named(set: &Value, name: &str) -> Option<usize> {
    let entry = match set.as_map() {
        Some(map) => map.get(name)?.as_int(),
        None => None,
    };
    Some(entry.and_then(|n| usize::try_from(n).ok()).unwrap_or(0))
}

impl Default for ToolsBody {
    fn default() -> Self {
        Self::new()
    }
}

/// A new server's id: made from the act that registers it, never from its name. A key that an erase closed stays
/// shut, so an id made from the name would keep an erased server's name from ever being registered again.
pub(crate) fn new_server_id(cx: &ActContext) -> Id {
    Id::of(purposes::SERVER, &[&cx.act.to_stored()])
}

/// The server of this name at exactly the act's place, when one stands there: its id and its row. A name is one
/// server at one place.
pub(crate) fn server_named(
    cx: &ActContext,
    view: &dyn View,
    name: &str,
) -> Option<(Id, ServerRow)> {
    view.scan(&kinds::SERVER, &[])
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::SERVER && row.place == cx.place)
        .find_map(|(key, row)| {
            let server = row
                .read_in_form::<ServerRow>()
                .ok()
                .filter(|server| server.name == name)?;
            Some((Id::from_stored(&key)?, server))
        })
}

/// The key of a server's row.
pub fn server_key(server: Id) -> RowKey {
    RowKey::by_id(kinds::SERVER, server)
}

pub(crate) fn under(server: Id, part: &[u8]) -> Vec<u8> {
    [server.to_stored().as_slice(), part].concat()
}

pub(crate) fn hex(id: &Id) -> String {
    core_pack_api::base::hex::encode(id.as_bytes())
}

/// The key of one tool's row: the server's stored id, `/tool/`, the hex of the name's fingerprint.
pub fn tool_key(server: Id, tool: &str) -> RowKey {
    let name = Id::of(purposes::TOOL_NAME, &[tool.as_bytes()]);
    RowKey::new(
        kinds::TOOL,
        under(server, format!("/tool/{}", hex(&name)).as_bytes()),
    )
}

/// The key of a server's qualification receipt.
pub(crate) fn qualification_key(server: Id) -> RowKey {
    RowKey::new(kinds::QUALIFICATION, under(server, b"/qualification"))
}

/// The deterministic `report_hash` of a delegated attestation: binds the tag, actual actor,
/// supporting act id and server declaration hash.
pub(crate) fn delegated_report_hash(actor: Id, supporting_act: Id, declaration_hash: Id) -> String {
    hex(&Id::of(
        purposes::DECLARATION,
        &[
            b"delegated_attested",
            &actor.to_stored(),
            &supporting_act.to_stored(),
            declaration_hash.as_bytes(),
        ],
    ))
}

/// Validates a stored [`QualificationRow`] on re-read against `QualificationReceipt::validate_for_server`
/// and delegated attestation provenance invariants.
pub(crate) fn qualification_is_valid(q: &QualificationRow, server_name: &str) -> bool {
    let receipt = crate::qualification_receipt::QualificationReceipt {
        suite: q.suite.clone(),
        report_hash: q.report_hash.clone(),
        protocol_revision: q.revision.clone(),
        manifest_hash: *q.declaration_hash.as_bytes(),
        qualified_at: q.qualified_at_ms / 1000,
    };
    if receipt.validate_for_server(server_name, None).is_err() {
        return false;
    }
    if q.suite == crate::qualification_receipt::DELEGATED_ATTESTED_QUALIFICATION_SUITE {
        let (Some(actor), Some(supporting_act)) = (q.attested_by, q.supporting_act) else {
            return false;
        };
        q.report_hash == delegated_report_hash(actor, supporting_act, q.declaration_hash)
    } else {
        q.attested_by.is_none() && q.supporting_act.is_none()
    }
}

/// The qualification receipt of a server, when one stands and validates.
pub(crate) fn qualification(view: &dyn View, server: Id) -> Option<QualificationRow> {
    view.get(&qualification_key(server))
        .filter(|row| row.kind == kinds::QUALIFICATION)
        .and_then(|row| row.read_in_form::<QualificationRow>().ok())
        .filter(|q| qualification_is_valid(q, ""))
}

pub(crate) fn refuse(word: Name, text: impl Into<String>) -> Refusal {
    Refusal::new(word, text.into())
}

pub(crate) fn read<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| {
        refuse(
            words::INPUT_UNREADABLE,
            format!("{what} does not read as its form"),
        )
    })
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// A row of this pack in its stored form, at `place`.
pub(crate) fn put<T: Serialize>(
    key: RowKey,
    kind: Name,
    place: Place,
    row: &T,
) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind, place, row).map_err(|_| {
        refuse(
            words::INPUT_UNREADABLE,
            "a row does not encode in its stored form",
        )
    })
}

fn write_context(cx: &ActContext, memory: &dyn MemoryCalls) -> WriteContext {
    WriteContext {
        writer: memory.writer().unwrap_or(Writer {
            id: cx.actor.id,
            class: WriterClass::Human,
        }),
        at: cx.at,
    }
}

/// Write the server and its tools together. Both the tool key and its direct source come
/// from the same server id, never from display text or the contents of a tool reply.
fn server_rows(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    server: Id,
    at: Place,
    row: &ServerRow,
    tools: &[ToolRow],
) -> Result<Batch, Refusal> {
    let source = server_key(server);
    let parent = Batch::new().put(put(source.clone(), kinds::SERVER, at, row)?);
    let memory = core.memory();
    let writer = write_context(cx, memory);
    let kind = crate::declaration::table(kinds::TOOL);
    let mut children = Batch::new();
    for tool in tools {
        let draft = put(tool_key(server, &tool.name), kinds::TOOL, at, tool)?;
        children = children.and(memory.put_table_row_in_batch(
            view,
            &kind,
            &writer,
            draft,
            std::slice::from_ref(&source),
            &parent,
        )?);
    }
    Ok(parent.and(children))
}

/// A server's row as this act may see it. The view gives a pack's own table whole, so the body cuts to the call's
/// place itself: a row out of reach answers as a row that is not there.
pub(crate) fn server_row(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
) -> Result<(Row, ServerRow), Refusal> {
    let gone = || {
        refuse(
            words::NO_SUCH_SERVER,
            "no server of that id is registered at this place",
        )
    };
    let row = view
        .get(&server_key(server))
        .filter(|row| row.kind == kinds::SERVER && row.place.is_inside(&cx.place))
        .ok_or_else(gone)?;
    let read = row.read_in_form::<ServerRow>().map_err(|_| gone())?;
    Ok((row, read))
}

/// Every tool row of a server that this act may see, in the order of their keys.
pub(crate) fn tool_rows(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
) -> Vec<(RowKey, Row, ToolRow)> {
    view.scan(&kinds::TOOL, &under(server, b"/tool/"))
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::TOOL && row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| {
            row.read_in_form::<ToolRow>()
                .ok()
                .map(|tool| (RowKey::new(kinds::TOOL, key), row, tool))
        })
        .collect()
}

pub(crate) fn tool_row(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
    tool: &str,
) -> Result<(RowKey, Row, ToolRow), Refusal> {
    let gone = || {
        refuse(
            words::NO_SUCH_TOOL,
            "the server has no tool of that name at this place",
        )
    };
    let key = tool_key(server, tool);
    let row = view
        .get(&key)
        .filter(|row| row.kind == kinds::TOOL && row.place.is_inside(&cx.place))
        .ok_or_else(gone)?;
    let read = row.read_in_form::<ToolRow>().map_err(|_| gone())?;
    Ok((key, row, read))
}

/// "Owner only" is both checks: the proved actor is an owner, and no body made the call.
pub(crate) fn owner_only(cx: &ActContext, core: &dyn CoreCalls, what: &str) -> Result<(), Refusal> {
    if cx.actor_is_owner(&core.owners()?) && !core.called_by_a_body() {
        return Ok(());
    }
    Err(refuse(
        words::OWNER_ONLY,
        format!("only the Owner, by his own call, {what}"),
    ))
}

/// True while the screen's finding stands and that exact shape is not in force by the Owner's lift AND a slate's
/// yes: the tool's text is shown to the Owner's own call alone. A lift alone only stages the tool, so its text
/// still reaches no other reader; a flagged tool that the server lists no more is `Dropped` and kept as well.
pub(crate) fn kept_from_readers(tool: &ToolRow) -> bool {
    tool.finding.is_some()
        && !(tool.lifted_for == Some(tool.hash) && tool.state == ToolState::Admitted)
}

/// The counts a write about a server answers.
pub(crate) fn server_answer(server: Id, row: &ServerRow, tools: &[ToolRow]) -> ServerAnswer {
    let count = |state: ToolState| tools.iter().filter(|tool| tool.state == state).count() as u32;
    ServerAnswer {
        server,
        state: row.state,
        declaration_hash: row.declaration_hash,
        admitted: count(ToolState::Admitted),
        staged: count(ToolState::Staged)
            + tools
                .iter()
                .filter(|tool| tool.state == ToolState::Admitted && tool.staged.is_some())
                .count() as u32,
        flagged: count(ToolState::Flagged),
        dropped: count(ToolState::Dropped),
        slate_waiting: row.slate_waiting,
        rules_not_run: tools
            .iter()
            .flat_map(|tool| tool.rules_not_run.iter().cloned())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
        skipped: 0,
    }
}

impl ToolsBody {
    /// The servers and tools shown at the call's place. A flagged tool shows its name, its hash and the rule
    /// that tripped: its description stays in its row.
    fn catalog(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        asked: CatalogArgs,
    ) -> Catalog {
        let mut owner_open: Option<bool> = None;
        let mut catalog = Catalog {
            servers: Vec::new(),
            tools: Vec::new(),
        };
        for (key, row) in view.scan(&kinds::SERVER, &[]) {
            let Some(server) = Id::from_stored(&key) else {
                continue;
            };
            if !row.place.is_inside(&cx.place) || asked.server.is_some_and(|asked| asked != server)
            {
                continue;
            }
            let Ok(s) = row.read_in_form::<ServerRow>() else {
                continue;
            };
            catalog.servers.push(ServerSeen {
                server,
                name: s.name,
                transport: s.transport,
                revision: s.revision,
                state: s.state,
                declaration_hash: s.declaration_hash,
                qualified: s.qualified_for == Some(s.declaration_hash),
                slate: s.slate,
                slate_waiting: s.slate_waiting,
            });
            for (_, _, t) in tool_rows(cx, view, server) {
                let kept = kept_from_readers(&t);
                let description = if kept { String::new() } else { t.description };
                let name = if kept && t.name_trips {
                    let open = *owner_open.get_or_insert_with(|| core.grant_basis().is_granted());
                    if open { t.name } else { String::new() }
                } else {
                    t.name
                };
                catalog.tools.push(ToolSeen {
                    server,
                    name,
                    description,
                    class: t.class,
                    data_ceiling: t.data_ceiling,
                    price_micros: t.price_micros,
                    hash: t.hash,
                    state: t.state,
                    finding: t.finding,
                    sends_outward: sends_outward(t.class, t.stays_inside),
                    rules_not_run: t.rules_not_run,
                    not_enforced_yet: not_enforced_yet(t.data_ceiling, t.price_micros),
                });
            }
        }
        catalog
    }

    /// The typed shape of one tool. A flagged tool is described to the Owner's own call only: he must see what he
    /// admits, and no other reader is shown text the screen kept out.
    fn describe(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        asked: ToolRef,
    ) -> Result<ToolDescribed, Refusal> {
        server_row(cx, view, asked.server)?;
        let (_, _, tool) = tool_row(cx, view, asked.server, &asked.tool)?;
        if kept_from_readers(&tool) && !core.grant_basis().is_granted() {
            return Err(refuse(
                words::NOT_ADMITTED,
                format!(
                    "the screen kept this tool out; the Owner may admit it with {}",
                    verbs::ADMIT_FLAGGED
                ),
            ));
        }
        let bounds = self.bounds(cx);
        let schema = |text: &str| serde_json::from_str::<serde_json::Value>(text).ok();
        Ok(ToolDescribed {
            hash: tool.hash,
            class: tool.class,
            state: tool.state,
            description: tool.description,
            input_typescript: schema(&tool.input_schema)
                .map(|s| typescript::input_typescript(&s, &bounds))
                .unwrap_or_default(),
            output_typescript: tool
                .output_schema
                .as_deref()
                .and_then(schema)
                .map(|s| typescript::output_typescript(&s, &bounds)),
            sends_outward: sends_outward(tool.class, tool.stays_inside),
            rules_not_run: tool.rules_not_run,
            not_enforced_yet: not_enforced_yet(tool.data_ceiling, tool.price_micros),
            header_parameters: tool.header_parameters,
            requests: tool.http,
        })
    }
}

impl CompiledBody for ToolsBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        let Some(verb) = self.0.verbs.iter().find(|v| &v.name == name) else {
            return Ok(PowerRequirement::ordinary());
        };
        let frame = read_input(verb, &cx.place, input)?;
        if let Some(ev) = events::select_power(name, cx, view, &frame.args, pick) {
            return ev;
        }
        if name == &verbs::CATALOG {
            let asked: CatalogArgs = read(&frame.args, "the catalog filter")?;
            let has_masked_name = view
                .scan(&kinds::SERVER, &[])
                .into_iter()
                .any(|(key, row)| {
                    let Some(server) = Id::from_stored(&key) else {
                        return false;
                    };
                    if !row.place.is_inside(&cx.place)
                        || asked.server.is_some_and(|asked| asked != server)
                    {
                        return false;
                    }
                    tool_rows(cx, view, server)
                        .into_iter()
                        .any(|(_, _, t)| kept_from_readers(&t) && t.name_trips)
                });
            return Ok(if has_masked_name {
                PowerRequirement::optional_act_power()
            } else {
                PowerRequirement::ordinary()
            });
        }
        if name == &verbs::DESCRIBE {
            let asked: ToolRef = read(&frame.args, "the tool reference")?;
            let _ = server_row(cx, view, asked.server)?;
            let (tkey, trow, tool) = tool_row(cx, view, asked.server, &asked.tool)?;
            let bound = vec![(tkey, trow.version())];
            return Ok(if kept_from_readers(&tool) {
                PowerRequirement::act_power_bound(bound)
            } else {
                PowerRequirement::ordinary_bound(bound)
            });
        }
        if name == &verbs::ADMIT_FLAGGED {
            if pick.called_by_a_body() {
                return Err(refuse(
                    words::OWNER_ONLY,
                    "only a direct call with flagged-tool authority admits a tool the screen kept out",
                ));
            }
            let _: AdmitFlaggedArgs = read(&frame.args, "the flagged tool admission")?;
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::ATTEST {
            if pick.called_by_a_body() {
                return Err(refuse(
                    words::OWNER_ONLY,
                    "only a direct call with attestation authority attests a server",
                ));
            }
            let _: AttestArgs = read(&frame.args, "the server attestation")?;
            return Ok(PowerRequirement::act_power());
        }
        Ok(PowerRequirement::ordinary())
    }

    fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
        use crate::declaration::{HIDDEN_INSTRUCTIONS, PARAMETER_INJECTION};
        use crate::screening::{HIDDEN_INSTRUCTIONS_FILE, PARAMETER_INJECTION_FILE};
        vec![
            (HIDDEN_INSTRUCTIONS_FILE, HIDDEN_INSTRUCTIONS.as_bytes()),
            (PARAMETER_INJECTION_FILE, PARAMETER_INJECTION.as_bytes()),
        ]
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .0
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| {
                refuse(
                    words::NO_SUCH_ENTRY,
                    format!("the pack {PACK} has no verb {name}"),
                )
            })?;
        let args = read_input(verb, &cx.place, input)?.args;
        if let Some(handled) = events::dispatch(self, name, cx, view, &args, core)
            .or_else(|| modern::dispatch(self, name, cx, view, &args, core))
        {
            return handled;
        }
        let output = |bytes: Vec<u8>| {
            Ok(Answer {
                output: bytes,
                ..Answer::default()
            })
        };
        if name == &verbs::CATALOG {
            return output(encode(&self.catalog(
                cx,
                view,
                core,
                read(&args, "the catalog's question")?,
            )));
        }
        if name == &verbs::DESCRIBE {
            return output(encode(&self.describe(
                cx,
                view,
                core,
                read(&args, "the tool asked for")?,
            )?));
        }
        if name == &verbs::REGISTER {
            return life::settled(self.register(cx, view, core, read(&args, "the registration")?));
        }
        if name == &verbs::REFRESH_DUE {
            return self.refresh_due(cx, view, core, input);
        }
        if name == &verbs::REFRESH {
            return life::settled(self.refresh(cx, view, core, read(&args, "the refresh")?, true));
        }
        if name == &verbs::ADMIT {
            return life::settled(self.admit(cx, view, core, read(&args, "the admission")?));
        }
        if name == &verbs::ADMIT_FLAGGED {
            return life::settled(self.admit_flagged(
                cx,
                view,
                core,
                read(&args, "the admission of a flagged tool")?,
            ));
        }
        if name == &verbs::ATTEST {
            return self.attest(cx, view, core, read(&args, "the attestation")?);
        }
        if name == &verbs::DISABLE || name == &verbs::REMOVE {
            return self.switch_off(
                cx,
                view,
                core,
                read(&args, "the server")?,
                name == &verbs::REMOVE,
            );
        }
        let class = [
            ToolClass::Read,
            ToolClass::Write,
            ToolClass::Send,
            ToolClass::Destructive,
        ]
        .into_iter()
        .find(|c| &call::verb_of(*c) == name)
        .unwrap_or(ToolClass::Destructive);
        self.call_tool(cx, view, core, read(&args, "the call")?, class)
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
