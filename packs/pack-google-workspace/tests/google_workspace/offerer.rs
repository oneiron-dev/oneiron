//! A STAND-IN for the pack `tools` (tool-connectors), written from its published names and from nothing else: the
//! port `tools.module` with its three operations inside the vault, the exit `tools.exit.read`, the verb
//! `tools.call.read` with its forms, and verbs of the stand-in's own that hand a request to one operation of the
//! filler. It keeps what the page says the hub does BEFORE anything leaves: a tool that is not listed is refused; a
//! planned request that fits no shape the tool described, or carries a header the tool did not name, is refused
//! `tools.not_admitted`; so is a batch whose class is stricter than the tool's listing; and a batch whose class is
//! not the class of the verb the call came under is refused `tools.wrong_class`, the text naming the right verb and
//! the request that set the class.
//!
//! What it is NOT: the slate, the hash, the qualification, and the SENDING of a write with its outcome (the page:
//! `read_back` has no caller yet). `tools.standin.plan_under` judges a writing call as the hub does and sends
//! nothing. A sentence that needs a write to leave is not proved here.
//!
//! Its table of outside requests is the filler's own table, copied: the core reads the table of the pack whose
//! verb sends (its need G17), so the filler's table alone would let nothing leave.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::secret::RequestTable;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, RequestFrame, RolePreset, VerbDecl, Version, read_input};
use pack_google_workspace::forms::{ModuleDescribe, ModuleDescribed, ModulePlan, ModulePlanned, ModuleRequestShape, PlannedRequest, ToolClass};
use pack_google_workspace::{PACK as FILLER, ports};
use serde::{Deserialize, Serialize};

pub const TOOLS: Name = Name::new("tools");
pub const EXIT: Name = Name::new("tools.exit");
pub const EXIT_READ: Name = Name::new("tools.exit.read");

pub mod verbs {
    use core_pack_api::base::register::Name;
    /// The published read verb: one call of a tool, its answer in the call.
    pub const CALL_READ: Name = Name::new("tools.call.read");
    /// The stand-in's own: what the filler describes.
    pub const DESCRIBE: Name = Name::new("tools.standin.describe");
    /// The stand-in's own: the plan of one call under the verb of a class (`PlanUnder`), judged as the hub judges
    /// a call before anything leaves, with nothing sent.
    pub const PLAN_UNDER: Name = Name::new("tools.standin.plan_under");
    /// The stand-in's own: the filler's reading of a read back.
    pub const READ_BACK: Name = Name::new("tools.standin.read_back");
}

const NOT_ADMITTED: Name = Name::new("tools.not_admitted");
const NO_SUCH_TOOL: Name = Name::new("tools.no_such_tool");
const WRONG_CLASS: Name = Name::new("tools.wrong_class");
const INPUT_UNREADABLE: Name = Name::new("tools.input_unreadable");
const REPLY_UNREADABLE: Name = Name::new("tools.reply_unreadable");

/// The published `CallArgs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallArgs {
    pub server: Id,
    pub tool: String,
    pub hash: Id,
    pub arguments: String,
    pub explicit: bool,
}

/// The stand-in's own: a call and the class of the verb it comes under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanUnder {
    pub call: CallArgs,
    pub under: ToolClass,
}

/// The published `CallReply`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallReply {
    pub content: String,
    pub structured_content: Option<String>,
    pub is_error: bool,
}

/// The stand-in with the filler's table copied into its own.
pub fn declaration() -> Declaration {
    declaration_with(pack_google_workspace::wire::requests())
}

/// The stand-in with `requests` as its own table of outside requests.
pub fn declaration_with(requests: RequestTable) -> Declaration {
    let form = |last: &str| Name::parse(&format!("tools.form.{last}")).expect("a name");
    let mut d = Declaration::new(TOOLS, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![
        PortDecl::new(ports::MODULE, ports::FORM_PLAN, ports::FORM_PLANNED)
            .with(PortOperation::new(ports::DESCRIBE, Reach::Inside, ports::FORM_DESCRIBE, ports::FORM_DESCRIBED))
            .with(PortOperation::new(ports::PLAN, Reach::Inside, ports::FORM_PLAN, ports::FORM_PLANNED))
            .with(PortOperation::new(ports::READ_BACK, Reach::Inside, ports::FORM_READ_BACK, ports::FORM_READ_BACK_ANSWER)),
        PortDecl::new(EXIT, form("request_frame"), form("far_answer")).with(PortOperation::new(EXIT_READ, Reach::ReadOutside, form("request_frame"), form("far_answer"))),
    ];
    d.verbs = vec![
        VerbDecl::read(verbs::CALL_READ, form("call_args"), form("call_reply")).calling(ports::MODULE, ports::DESCRIBE).calling(ports::MODULE, ports::PLAN).calling(EXIT, EXIT_READ),
        VerbDecl::read(verbs::DESCRIBE, ports::FORM_DESCRIBE, ports::FORM_DESCRIBED).calling(ports::MODULE, ports::DESCRIBE),
        VerbDecl::read(verbs::PLAN_UNDER, form("plan_under"), ports::FORM_PLANNED).calling(ports::MODULE, ports::DESCRIBE).calling(ports::MODULE, ports::PLAN),
        VerbDecl::read(verbs::READ_BACK, ports::FORM_READ_BACK, ports::FORM_READ_BACK_ANSWER).calling(ports::MODULE, ports::READ_BACK),
    ];
    d.words.error_words = vec![NOT_ADMITTED, NO_SUCH_TOOL, WRONG_CLASS, INPUT_UNREADABLE, REPLY_UNREADABLE];
    // The page: a member holds the call verbs.
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![verbs::CALL_READ, verbs::PLAN_UNDER, verbs::DESCRIBE] }];
    d.requests = requests;
    d
}

/// The id a test names a module's server by. The real offerer makes a server's id at `tools.register` and reads the
/// filler from the server's row; the stand-in keeps no row, so the id is made from the filler's name.
pub fn server_of(filler: &Name) -> Id {
    Id::of(Purpose::new("tools.standin_server"), &[filler.as_str().as_bytes()])
}

pub struct Offerer(Declaration);

pub fn body_of(declaration: Declaration) -> Offerer {
    Offerer(declaration)
}

fn read<T: serde::de::DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| Refusal::new(INPUT_UNREADABLE, format!("{what} does not read as its form")))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The page's fit rule: the same host and method (ASCII case ignored), and the path segment by segment: a segment
/// `*` is one segment, a LAST segment `**` one or more, a segment `*<end>` one segment that ends in `<end>`, every
/// other segment itself. No `*` crosses a `/`; the query is no part of the path.
pub fn fits(shapes: &[ModuleRequestShape], request: &PlannedRequest) -> bool {
    let segments = |path: &str| path.split('/').filter(|segment| !segment.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let one = |pattern: &str, segment: &str| pattern == "*" || pattern == segment || pattern.strip_prefix('*').is_some_and(|end| !end.is_empty() && segment.len() > end.len() && segment.ends_with(end));
    shapes.iter().any(|shape| {
        let (pattern, path) = (segments(&shape.path), segments(&request.path));
        let rest = pattern.last().is_some_and(|last| last == "**");
        let head = if rest { &pattern[..pattern.len() - 1] } else { &pattern[..] };
        let lengths = if rest { path.len() > head.len() } else { path.len() == head.len() };
        shape.host.eq_ignore_ascii_case(&request.host) && shape.method.eq_ignore_ascii_case(&request.method) && lengths && head.iter().zip(&path).all(|(p, s)| one(p, s))
    })
}

/// The page's `called_as`: the verb's class a tool is called under when its plan says no class.
pub fn called_as(class: ToolClass, sends_outward: Option<bool>) -> ToolClass {
    match (class, sends_outward) {
        (ToolClass::Write, Some(false)) => ToolClass::Write,
        (ToolClass::Write, _) => ToolClass::Send,
        (other, _) => other,
    }
}

/// The published verb of a class.
pub fn verb_of(class: ToolClass) -> &'static str {
    match class {
        ToolClass::Read => "tools.call.read",
        ToolClass::Write => "tools.call.write",
        ToolClass::Send => "tools.call.send",
        ToolClass::Destructive => "tools.call.destructive",
    }
}

impl CompiledBody for Offerer {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(INPUT_UNREADABLE, "no such verb"))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let done = |output: Vec<u8>| Ok(Answer { output, ..Answer::default() });
        let fill_by = |filler: Name, operation: Name, request: &[u8]| core.call_port(&PortCall::new(ports::MODULE, operation).filled_by(filler), request, None).answered();
        if name == &verbs::DESCRIBE {
            return done(fill_by(FILLER, ports::DESCRIBE, &args)?);
        }
        if name == &verbs::READ_BACK {
            return done(fill_by(FILLER, ports::READ_BACK, &args)?);
        }
        let (asked, under) = if name == &verbs::PLAN_UNDER {
            let PlanUnder { call, under } = read(&args, "the call and its verb")?;
            (call, under)
        } else {
            (read::<CallArgs>(&args, "the call")?, ToolClass::Read)
        };
        // The server names the module that fills: the pack under test, or the other module of a test.
        let filler = if asked.server == server_of(&crate::rogue::ROGUE) { crate::rogue::ROGUE } else { FILLER };
        let fill = |operation: Name, request: &[u8]| fill_by(filler.clone(), operation, request);
        let described: ModuleDescribed = read(&fill(ports::DESCRIBE, &encode(&ModuleDescribe { pinned_revision: None }))?, "the listing")?;
        let Some(tool) = described.tools.iter().find(|tool| tool.name == asked.tool) else { return Err(Refusal::new(NO_SUCH_TOOL, "the module lists no tool of that name")) };
        let planned: ModulePlanned = read(&fill(ports::PLAN, &encode(&ModulePlan { tool: asked.tool.clone(), arguments: asked.arguments.clone(), repeat_safe_key: cx.act }))?, "the plan")?;
        if planned.requests.is_empty() {
            return Err(Refusal::new(INPUT_UNREADABLE, "a plan of no request"));
        }
        for request in &planned.requests {
            let headers_named = request.headers.iter().all(|(header, _)| tool.header_parameters.iter().any(|named| named.eq_ignore_ascii_case(header)));
            if !fits(&tool.requests, request) || !headers_named {
                return Err(Refusal::new(NOT_ADMITTED, format!("the plan holds {} {}, which the tool did not describe", request.method, request.path)));
            }
        }
        // The batch's class: what the plan says, else the strictest the tool's listing holds.
        let listed = called_as(tool.class, tool.sends_outward);
        let class = planned.class.unwrap_or(listed);
        // The page's `within`, and the ruling on the hub's next mend: a Send batch is within a Destructive tool that
        // sends outward.
        let sends_outward = listed == ToolClass::Destructive && tool.sends_outward != Some(false);
        if !(class.within(listed) || (class == ToolClass::Send && sends_outward)) {
            return Err(Refusal::new(NOT_ADMITTED, format!("the plan holds a batch of the class of {}, stricter than the tool's listing", verb_of(class))));
        }
        if class != under {
            let set_by = planned.class_set_by.map_or(String::new(), |at| format!("; request {at} of the plan made it so"));
            return Err(Refusal::new(WRONG_CLASS, format!("this batch is called under {}{set_by}", verb_of(class))));
        }
        if name == &verbs::PLAN_UNDER {
            return done(encode(&planned));
        }
        let first = planned.requests.into_iter().next().expect("one request at least");
        let frame = RequestFrame { host: first.host, method: first.method, path: first.path, query: first.query, headers: first.headers, body: first.body, ..RequestFrame::default() };
        let far = FarAnswer::read(&core.call_port(&PortCall::new(EXIT, EXIT_READ), &frame.encode(), None).answered()?).ok_or_else(|| Refusal::new(REPLY_UNREADABLE, "the host's answer"))?;
        done(encode(&CallReply { content: String::from_utf8_lossy(&far.body).into_owned(), structured_content: None, is_error: !(200..300).contains(&far.status) }))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
