//! The tools a run with a recorded context is offered: those of the connectors the context chose, out of the
//! candidates THIS step is given. Two sources give candidates, and neither is made to say what it does not:
//!
//! - the tools a host installed beside this body ([`LocalToolSource`]), each with its connector's name and its actual
//!   spec: the request carries those specs as they are;
//! - the tools pack's read of its servers (`tools.catalog`), where that pack is installed and every holder on the way
//!   holds the read's power: names and states, and no spec. They are told to the program by name, never made into one.
//!
//! A tool described here is no Grant: this pack asks for no power over a tool, and a call of one is judged when it is
//! made. With no candidate the request carries no tool, as a loop with neither source always sent it.

use super::encode;
use crate::forms::ToolSpec;
use crate::forms::connectors::{
    Catalog, CatalogArgs, ServerSeen, ServerState, ToolSeen, ToolState,
};
use crate::outside;
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActContext, ActInput, CoreCalls, InnerCall};

/// What stands before the names of tools that come with no spec.
const DECLARED: &str = "Tool connectors of this run and the tools in force there. A name is no \
                        Grant: each call is judged when it is made.";

/// One tool a host installed on this machine, as the host itself describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalTool {
    /// The connector it belongs to, by the name a definition chooses it with.
    pub connector: String,
    pub spec: ToolSpec,
}

/// The tools a host installed beside this body ([`crate::AgentLoop::with_local_tools`]): pure data the host holds
/// already. It is handed the act's place alone: no run, no view, no key and no core, so it can reach nothing.
pub trait LocalToolSource: Send + Sync {
    fn tools(&self, place: &Place) -> Vec<LocalTool>;
}

impl<F> LocalToolSource for F
where
    F: Fn(&Place) -> Vec<LocalTool> + Send + Sync,
{
    fn tools(&self, place: &Place) -> Vec<LocalTool> {
        self(place)
    }
}

/// What one window is given of the connectors its context chose.
#[derive(Default)]
pub(super) struct Offered {
    /// The specs the request carries, as their host gave them.
    pub(super) specs: Vec<ToolSpec>,
    /// What the program is told of tools that come with no spec; empty: nothing.
    pub(super) declared: String,
    /// Every tool offered, as `<connector>/<tool>`.
    pub(super) named: Vec<String>,
}

/// The tools of the connectors `chosen`. A context that chose none is offered none, and nothing is asked for it.
pub(super) fn offered(
    cx: &ActContext,
    core: &dyn CoreCalls,
    local: Option<&dyn LocalToolSource>,
    chosen: &[String],
) -> Offered {
    let mut offered = Offered::default();
    if chosen.is_empty() {
        return offered;
    }
    let installed = local.map(|source| source.tools(&cx.place));
    for tool in installed.unwrap_or_default() {
        if chosen.contains(&tool.connector) {
            let name = format!("{}/{}", tool.connector, tool.spec.name);
            offered.named.push(name);
            offered.specs.push(tool.spec);
        }
    }
    let mut lines = Vec::new();
    for (connector, tools) in in_force(core, chosen) {
        lines.push(format!("- {connector}: {}", tools.join(", ")));
        offered
            .named
            .extend(tools.iter().map(|tool| format!("{connector}/{tool}")));
    }
    if !lines.is_empty() {
        offered.declared = format!("{DECLARED}\n{}", lines.join("\n"));
    }
    offered
}

/// The chosen connectors the tools pack shows this act in force, each with its admitted tools. A refused read (the
/// pack not installed, a power not held on the way) gives no candidate, as a refused board gives no board.
fn in_force(core: &dyn CoreCalls, chosen: &[String]) -> Vec<(String, Vec<String>)> {
    let asked = ActInput {
        args: encode(&CatalogArgs { server: None }),
        ..ActInput::default()
    };
    let InnerCall::Done(bytes) = core.call_verb(&outside::TOOLS_CATALOG, &asked.encode()) else {
        return Vec::new();
    };
    let Ok(catalog) = postcard::from_bytes::<Catalog>(&bytes) else {
        return Vec::new();
    };
    let offers = |server: &ServerSeen| {
        let of_it = |tool: &&ToolSeen| tool.server == server.server && !tool.name.is_empty();
        let admitted = |tool: &&ToolSeen| tool.state == ToolState::Admitted;
        let tools = catalog.tools.iter().filter(of_it).filter(admitted);
        let names: Vec<String> = tools.map(|tool| tool.name.clone()).collect();
        (server.name.clone(), names)
    };
    let of_run =
        |server: &&ServerSeen| server.state == ServerState::Active && chosen.contains(&server.name);
    let servers = catalog.servers.iter().filter(of_run).map(offers);
    servers.filter(|(_, tools)| !tools.is_empty()).collect()
}
