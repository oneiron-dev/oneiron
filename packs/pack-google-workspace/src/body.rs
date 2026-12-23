//! The three entries, one for each operation of `tools.module`. Each is a read: it is handed the caller's request,
//! answers values and writes nothing. No entry sends: the planned requests leave through the offerer's own port.

use crate::forms::{ModuleDescribe, ModulePlan, ModuleReadBack};
use crate::plan::{Bounds, NoPlan};
use crate::tools::Tool;
use crate::{PACK, entries, keys, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct GoogleBody(Declaration);

impl GoogleBody {
    pub fn new() -> GoogleBody {
        GoogleBody(crate::declaration())
    }

    /// The value in force of a key the pack declares: the act's, else the declared default. A key that is not set is
    /// no bound; a value below zero reads as zero.
    fn bound(&self, cx: &ActContext, key: &Name) -> u64 {
        let declared = || self.0.keys.iter().find(|k| &k.name == key).map(|k| k.default.clone());
        let value = cx.settings.get(key).cloned().or_else(declared).expect("a key the body reads is a key the pack declares");
        if value == Value::Absent {
            u64::MAX
        } else {
            value.as_int().map_or(0, |n| n.max(0) as u64)
        }
    }

    fn bounds(&self, cx: &ActContext) -> Bounds {
        Bounds { batch_requests: self.bound(cx, &keys::BATCH_REQUESTS), sheets_ranges: self.bound(cx, &keys::SHEETS_RANGES), drive_page_size: self.bound(cx, &keys::DRIVE_PAGE_SIZE) }
    }
}

impl Default for GoogleBody {
    fn default() -> Self {
        GoogleBody::new()
    }
}

fn args<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the request does not read as the port's form"))
}

fn answer<T: Serialize>(value: &T) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(value).expect("plain data"), ..Answer::default() })
}

/// The ceiling on the JSON text of a call's arguments and on a read back's reply, in code: it keeps the process
/// alive and is no policy. A body past the old wire's 8 MiB has no plan anyway; the broker's frame is 16 MiB.
const MAX_TAKEN_IN_BYTES: usize = 16 << 20;

/// The tool a request names and its arguments as one JSON object. The JSON reader bounds its own depth.
fn tool_and_arguments(tool: &str, arguments: &str) -> Result<(Tool, serde_json::Value), Refusal> {
    let tool = Tool::parse(tool).ok_or_else(|| Refusal::new(words::NO_SUCH_TOOL, format!("the {PACK} module has no tool of that name")))?;
    past_the_ceiling(tool, "arguments", arguments.len())?;
    let arguments: serde_json::Value = serde_json::from_str(arguments).map_err(|_| invalid(tool))?;
    Ok((tool, arguments))
}

fn past_the_ceiling(tool: Tool, what: &str, bytes: usize) -> Result<(), Refusal> {
    if bytes <= MAX_TAKEN_IN_BYTES {
        return Ok(());
    }
    Err(Refusal::new(words::ARGUMENTS_INVALID, format!("the {what} of {} are {bytes} bytes, past the ceiling of {MAX_TAKEN_IN_BYTES}; nothing was sent", tool.name())))
}

fn invalid(tool: Tool) -> Refusal {
    Refusal::new(words::ARGUMENTS_INVALID, format!("the arguments do not fit the input of {}; nothing was sent", tool.name()))
}

fn refusal(tool: Tool, no_plan: NoPlan) -> Refusal {
    match no_plan {
        NoPlan::Invalid => invalid(tool),
        NoPlan::Above { key, asked, bound } => Refusal::new(words::ABOVE_SETTING, format!("{} asks {asked} and the Setting {key} holds {bound}; nothing was sent; a higher value of {key} lets the call through", tool.name())),
    }
}

impl CompiledBody for GoogleBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|v| &v.name == name).ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, format!("the {PACK} pack has no entry {name}")))?;
        let input = read_input(verb, &cx.place, input)?.args;
        if name == &entries::DESCRIBE {
            // The listing is the same at every revision asked: a tool's shape changes only with the pack's version.
            let _: ModuleDescribe = args(&input)?;
            answer(&crate::tools::describe())
        } else if name == &entries::PLAN {
            // `repeat_safe_key` is not sent: none of the three batch APIs takes a request id of the caller's.
            let asked: ModulePlan = args(&input)?;
            let (tool, arguments) = tool_and_arguments(&asked.tool, &asked.arguments)?;
            answer(&crate::plan::plan(tool, &arguments, &self.bounds(cx)).map_err(|no_plan| refusal(tool, no_plan))?)
        } else {
            let asked: ModuleReadBack = args(&input)?;
            let (tool, arguments) = tool_and_arguments(&asked.tool, &asked.arguments)?;
            past_the_ceiling(tool, "bytes of the read back", asked.reply.len())?;
            // The batch already left under the bounds of its own act: a Setting changed since does not unsettle it.
            let call = crate::plan::Call::parse(tool, &arguments, &Bounds::OF_A_BATCH_THAT_LEFT).map_err(|no_plan| refusal(tool, no_plan))?;
            let proved = crate::read_back::read_back(&call, asked.status, &asked.reply);
            Ok(answer(&proved.answer())?.ending_in(proved.word()))
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
