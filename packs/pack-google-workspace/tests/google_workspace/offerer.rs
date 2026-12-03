//! A STAND-IN for the pack `tools` (tool-connectors), written from its published names and from nothing else: the
//! port `tools.module` with its three operations inside the vault, the exit `tools.exit.read`, the verb
//! `tools.call.read` with its forms, and three verbs of the stand-in's own that hand a request to one operation of
//! the filler. It keeps what the page says of a call: a tool that is not listed is refused, a tool of another class
//! is refused under the read verb, and a planned request that fits no shape the tool described, or carries a
//! header the tool did not name, is refused before anything leaves.
//!
//! What it is NOT: the slate, the hash, the qualification, the writing verbs and their outcome. A sentence that
//! needs one of those is not proved here.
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
    /// The stand-in's own: the plan of one call, checked as a call's plan is, with nothing sent.
    pub const PLAN: Name = Name::new("tools.standin.plan");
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
        VerbDecl::read(verbs::PLAN, form("call_args"), ports::FORM_PLANNED).calling(ports::MODULE, ports::DESCRIBE).calling(ports::MODULE, ports::PLAN),
        VerbDecl::read(verbs::READ_BACK, ports::FORM_READ_BACK, ports::FORM_READ_BACK_ANSWER).calling(ports::MODULE, ports::READ_BACK),
    ];
    d.words.error_words = vec![NOT_ADMITTED, NO_SUCH_TOOL, WRONG_CLASS, INPUT_UNREADABLE, REPLY_UNREADABLE];
    // The page: a member holds the call verbs.
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![verbs::CALL_READ, verbs::PLAN, verbs::DESCRIBE] }];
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

/// The page's fit rule: the same host and method (ASCII case ignored); the path itself, or a path under a shape
/// whose path ends in `*`.
pub fn fits(shapes: &[ModuleRequestShape], request: &PlannedRequest) -> bool {
    shapes.iter().any(|shape| {
        let path = match shape.path.strip_suffix('*') {
            Some(above) => request.path.starts_with(above),
            None => request.path == shape.path,
        };
        shape.host.eq_ignore_ascii_case(&request.host) && shape.method.eq_ignore_ascii_case(&request.method) && path
    })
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
        let asked: CallArgs = read(&args, "the call")?;
        // The server names the module that fills: the pack under test, or the other module of a test.
        let filler = if asked.server == server_of(&crate::rogue::ROGUE) { crate::rogue::ROGUE } else { FILLER };
        let fill = |operation: Name, request: &[u8]| fill_by(filler.clone(), operation, request);
        let described: ModuleDescribed = read(&fill(ports::DESCRIBE, &encode(&ModuleDescribe { pinned_revision: None }))?, "the listing")?;
        let Some(tool) = described.tools.iter().find(|tool| tool.name == asked.tool) else { return Err(Refusal::new(NO_SUCH_TOOL, "the module lists no tool of that name")) };
        if name == &verbs::CALL_READ && tool.class != ToolClass::Read {
            return Err(Refusal::new(WRONG_CLASS, "the tool is no read: call it under tools.call.write or tools.call.destructive"));
        }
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
        if name == &verbs::PLAN {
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
