//! A direct read power. Only the local host knows what an alias names.

use crate::{HOST, METHOD, body::out, forms::names, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::scope::Place;
use core_pack_api::{
    ActContext, Answer, CoreCalls, Declaration, FarAnswer, FormWalker, PortCall, PortDecl,
    PortOperation, Reach, RequestFrame, VerbDecl,
};
use serde::{Deserialize, Serialize};

pub const READ: Name = Name::new("program.file_read");
pub const PORT: Name = Name::new("program.files");
pub const OPERATION: Name = Name::new("program.files.read");
pub const BYTES: Name = Name::new("program.file_bytes");
pub const PATH: &str = "/program/files";
const INPUT: Name = Name::new("program.form.file_read");
const OUTPUT: Name = Name::new("program.form.file_result");

pub(crate) fn declare(d: &mut Declaration) {
    d.verbs
        .push(VerbDecl::read(READ, INPUT, OUTPUT).calling(PORT, OPERATION));
    d.ports_offered
        .push(
            PortDecl::new(PORT, names::REQUEST, names::ANSWER).with(PortOperation::new(
                OPERATION,
                Reach::ReadOutside,
                names::REQUEST,
                names::ANSWER,
            )),
        );
    d.requests.shapes.push(RequestShape {
        host: HOST.into(),
        method: METHOD.into(),
        path: PATH.into(),
        class: RequestClass::Read,
    });
    // A cap nobody has set is no cap; one that is set binds.
    d.keys.push(
        KeyDecl::new(
            BYTES,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&[PlaceKind::Vault]),
    );
}

pub(crate) fn walk<W: FormWalker>(w: &mut W) {
    w.form::<FileRead>(INPUT);
    w.form::<FileResult>(OUTPUT);
}

#[derive(Serialize, Deserialize)]
pub struct FileRead {
    pub alias: String,
    pub path: String,
    pub commit: Option<String>,
}

impl FileRead {
    pub fn valid(&self) -> bool {
        let component = |s: &str| {
            !matches!(s, "" | "." | "..")
                && !s.contains(['/', '\\'])
                && !s.contains(char::is_control)
        };
        !self.alias.trim().is_empty()
            && component(&self.alias)
            && self.path.split('/').all(component)
            && self
                .commit
                .as_ref()
                .is_none_or(|id| id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()))
    }
}

#[derive(Serialize, Deserialize)]
struct FileResult {
    content: String,
    bytes: u64,
}

/// Only the selector is caller input. Authority and the current limit come from the Gate.
#[derive(Serialize, Deserialize)]
pub struct ReadRequest {
    pub actor: Id,
    pub place: Place,
    pub limit: u64,
    pub file: FileRead,
}

pub(crate) fn read(
    cx: &ActContext,
    file: FileRead,
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let refused = || {
        Refusal::new(
            words::INPUT_UNREADABLE,
            "no admitted UTF-8 file within program.file_bytes",
        )
    };
    let limit = match cx.settings.get(&BYTES) {
        Some(Value::Absent) => u64::MAX,
        Some(Value::Int(limit)) => u64::try_from(*limit).map_err(|_| refused())?,
        _ => return Err(refused()),
    };
    if !file.valid() {
        return Err(refused());
    }
    let request = ReadRequest {
        actor: cx.actor.person_id().ok_or_else(refused)?,
        place: cx.place,
        limit,
        file,
    };
    let frame = RequestFrame {
        host: HOST.into(),
        method: METHOD.into(),
        path: PATH.into(),
        body: out(&request),
        ..RequestFrame::default()
    };
    let answer = core
        .call_port(&PortCall::new(PORT, OPERATION), &frame.encode(), None)
        .answered()?;
    let far = FarAnswer::read(&answer).ok_or_else(refused)?;
    let bytes = far.body.len() as u64;
    if far.status != 200 || bytes > limit {
        return Err(refused());
    }
    let content = String::from_utf8(far.body).map_err(|_| refused())?;
    Ok(Answer {
        output: out(&FileResult { content, bytes }),
        ..Answer::default()
    })
}
