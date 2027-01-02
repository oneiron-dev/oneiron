//! Current-revision tool calls share paging and board delivery with legacy clients.
//! An elicited call enters the same dispatch path once its arguments are complete.

use super::{Group, Refusal, Replies, Request, Server, arguments, form, tasks};
use crate::projection::HELP_TOOL;
use crate::{CallParams, MORE_TOOL, pages::Pages};
use host_node::hook::MAP_TOOL;
use serde_json::Value;

const CALL: &str = "tools/call";

pub(super) const GROUP: Group = Group {
    methods: &[CALL],
    fresh: &[],
    extension: None,
    answer,
};

fn answer(server: &Server, replies: &Replies, request: &Request) -> Result<Value, Refusal> {
    let call = arguments::prepared(request)?;
    let pages = Pages::current(server, replies);
    let asked = request.id;
    match call.name.as_str() {
        MORE_TOOL | MAP_TOOL | HELP_TOOL if form::has_round_trip(request) => {
            Err(Refusal::Params(format!(
                "tool {} does not accept form requestState or inputResponses",
                call.name
            )))
        }
        MORE_TOOL => pages.reply_more(server, asked, &call).map_err(Refusal::of),
        MAP_TOOL => pages.map(server, asked).map_err(Refusal::of),
        HELP_TOOL => pages.help(server, asked, call).map_err(Refusal::of),
        _ => invoke_tool(server, &pages, request, call),
    }
}

/// Decide on the arguments before dispatch. A failed task projection still delivers
/// the result of the original write.
fn invoke_tool(
    server: &Server,
    pages: &Pages,
    request: &Request,
    call: CallParams,
) -> Result<Value, Refusal> {
    let call = match form::handle(server, pages, request, &call)? {
        form::Decision::Reply(reply) => return Ok(reply),
        form::Decision::Dispatch(completed) => completed,
        form::Decision::Ordinary => call,
    };
    let prepared = tasks::prepare(server, request, &call);
    let (result, meta, receipt) = server
        .call_tool_with_receipt(pages.replies, &call)
        .map_err(Refusal::of)?;
    match prepared.and_then(|ready| tasks::wrap(server, ready, &result, receipt.as_ref())) {
        Some(task) => Ok(task),
        None => pages
            .ordinary(server, request.id, result, meta)
            .map_err(Refusal::of),
    }
}
