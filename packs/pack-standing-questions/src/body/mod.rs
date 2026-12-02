//! The compiled body of the standq pack. Every entry is called by the Gate after it judged the call; a body answers
//! output bytes and a batch, and judges no permission.
//!
//! - [`question`]: create, edit, pause, resume, end, read and list (REWRITE of the old `Q/store.rs`, `Q/answers.rs`
//!   and `Q/mod.rs`; PORT of the record's rules in `Q/records.rs` and `Q/recipe.rs`).
//! - [`asking`]: ask, withdraw and the job `standq.refresh` (PORT of `Q/refresh.rs`, `Q/refresh/execution.rs`; the
//!   pump `Q/refresh/pump.rs` is the job).
//! - [`labels`]: the read `standq.labels` and the job `standq.close` (PORT of `Q/windows.rs`).

pub(crate) mod asking;
pub(crate) mod labels;
pub(crate) mod question;

use crate::declaration::declaration;
use crate::forms::{HeadRow, QuestionRow, QuestionState};
use crate::refresh_plan::ScheduleHead;
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The purpose of a question's id: made from the act that created it (a repeat of that act makes the same id).
pub const PURPOSE_QUESTION: Purpose = Purpose::new("standq.question");

/// The compiled body; it holds its own declaration.
#[derive(Clone, Debug)]
pub struct StandqBody {
    declaration: Declaration,
    pin: Pin,
}

impl StandqBody {
    pub fn new() -> StandqBody {
        let declaration = declaration();
        let pin = declaration.pin();
        StandqBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the declaration holds each kind the body writes")
    }

    /// The arguments of a verb, read strictly: a byte past the form refuses the call.
    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name).ok_or_else(|| no_such_entry(name))?;
        let frame = read_input(verb, &cx.place, input)?;
        strict_decode(&frame.args)
    }

    /// A whole-number Setting from the values in force; a key not handed in reads as its default.
    fn whole_setting(&self, cx: &ActContext, key: &Name) -> u64 {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key).expect("the declaration holds each key the body reads");
        match cx.settings.get(key).cloned().unwrap_or_else(|| decl.default.clone()) {
            Value::Int(n) => u64::try_from(n).unwrap_or(0),
            _ => 0,
        }
    }
}

impl Default for StandqBody {
    fn default() -> StandqBody {
        StandqBody::new()
    }
}

impl CompiledBody for StandqBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::CREATE {
            question::create(self, cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::EDIT {
            question::edit(self, cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::PAUSE || name == &verbs::RESUME || name == &verbs::END {
            question::set_state(self, name, cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::READ {
            question::read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::LIST {
            let () = self.args(name, cx, input)?;
            question::list(cx, view)
        } else if name == &verbs::ASK {
            asking::ask(self, cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::WITHDRAW {
            asking::withdraw(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::REFRESH {
            let () = self.args(name, cx, input)?;
            asking::refresh(self, cx, view, core)
        } else if name == &verbs::LABELS {
            labels::read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::CLOSE {
            labels::close(self, cx, view, core, &core_pack_api::armed_about(input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    /// A frame whose arguments do not read whole as the verb's form is refused before any hold (`reads_input`).
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        use crate::forms::{AskAsked, LabelsAsked, QuestionAsked, QuestionAuthored, QuestionEdited, QuestionNamed, WithdrawAsked};
        let Ok(frame) = postcard::from_bytes::<core_pack_api::ActInput>(input) else { return false };
        match verb {
            v if *v == verbs::CREATE => strict_decode::<QuestionAuthored>(&frame.args).is_ok(),
            v if *v == verbs::EDIT => strict_decode::<QuestionEdited>(&frame.args).is_ok(),
            v if *v == verbs::PAUSE || *v == verbs::RESUME || *v == verbs::END => strict_decode::<QuestionNamed>(&frame.args).is_ok(),
            v if *v == verbs::READ => strict_decode::<QuestionAsked>(&frame.args).is_ok(),
            v if *v == verbs::LIST || *v == verbs::REFRESH => strict_decode::<()>(&frame.args).is_ok(),
            v if *v == verbs::LABELS => strict_decode::<LabelsAsked>(&frame.args).is_ok(),
            v if *v == verbs::ASK => strict_decode::<AskAsked>(&frame.args).is_ok(),
            v if *v == verbs::WITHDRAW => strict_decode::<WithdrawAsked>(&frame.args).is_ok(),
            _ => true,
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// The key of a question's first version: the question's stored id. Every later version, and the head, sit under it,
/// so an erase of the first version takes the whole question.
pub fn first_version_key(question: &EntityId) -> Vec<u8> {
    question.id().to_stored().to_vec()
}

/// The key of one version of a question.
pub fn version_key(question: &EntityId, version: u32) -> RowKey {
    let mut key = first_version_key(question);
    if version > 1 {
        key.extend_from_slice(b"/v");
        key.extend_from_slice(&version.to_be_bytes());
    }
    RowKey::new(kinds::TABLE_QUESTION, key)
}

/// The key of a question's head.
pub fn head_key(question: &EntityId) -> RowKey {
    RowKey::new(kinds::TABLE_HEAD, [first_version_key(question).as_slice(), b"/head"].concat())
}

/// The id of the question an act creates.
pub fn question_id(act: &Id) -> EntityId {
    EntityId(Id::of(PURPOSE_QUESTION, &[&act.to_stored()]))
}

/// A row of the pack's own table the act may reach: its own job reaches every row; any other call only a row inside
/// its place (a row out of reach answers as one that is not there).
fn reached(cx: &ActContext, row: &Row) -> bool {
    cx.is_own_act_of(&crate::PACK) || row.place.is_inside(&cx.place)
}

/// Whether an act runs for the questions of `asker`: the pack's own job for an Owner's question alone while a job's
/// act does not run with the view of the person who armed it (need G12, CHOICE[STANDQ-G3]: the old arrival judged
/// the principal's read first, FIX 7461); a call by hand for its caller's own questions (the old refresh ran for one
/// principal). The job's ask, its label sweep and its armed close ask this one rule.
fn runs_for(cx: &ActContext, owners: &[core_pack_api::base::fingerprint::Id], asker: core_pack_api::base::fingerprint::Id) -> bool {
    if cx.is_own_act_of(&crate::PACK) { owners.contains(&asker) } else { asker == cx.for_whom.id }
}

/// A question's head and the row it sits in, when the act reaches it.
fn head_of(cx: &ActContext, view: &dyn View, question: &EntityId) -> Result<(Row, HeadRow), Refusal> {
    let row = view.get(&head_key(question)).filter(|row| reached(cx, row)).ok_or_else(|| no_such_question(question))?;
    let head = row.read_in_form::<HeadRow>().map_err(|_| unreadable("a head"))?;
    Ok((row, head))
}

/// A question's head, its row and its current version, for a write on it: only the asker its current version keeps
/// may edit, pause, resume, end, ask or withdraw it; for anyone else it is not there (the old `owned_head`, which
/// admitted the principal alone and answered "not found" to every other caller).
fn owned(cx: &ActContext, view: &dyn View, question: &EntityId) -> Result<(Row, HeadRow, QuestionRow), Refusal> {
    let (row, head) = head_of(cx, view, question)?;
    let current = version_of(cx, view, question, head.version)?;
    if current.asker != cx.for_whom.id {
        return Err(no_such_question(question));
    }
    Ok((row, head, current))
}

/// One version of a question, when the act reaches it.
fn version_of(cx: &ActContext, view: &dyn View, question: &EntityId, version: u32) -> Result<QuestionRow, Refusal> {
    let row = view.get(&version_key(question, version)).filter(|row| reached(cx, row)).ok_or_else(|| no_such_question(question))?;
    row.read_in_form::<QuestionRow>().map_err(|_| unreadable("a question's version"))
}

/// The head as the refresh rules read it: an ended question is held like a paused one.
fn schedule_head(head: &HeadRow) -> ScheduleHead {
    ScheduleHead { version: head.version, paused: head.state != QuestionState::Running, last_refresh: head.last_refresh, retry_at: head.retry_at }
}

/// The writer of the act's rows: the proved writer when the Gate names one, else the actor as a person.
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Human }), at: cx.at }
}

/// Decodes a form and refuses any byte past it.
pub(crate) fn strict_decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, [])) => Ok(value),
        Ok((_, rest)) => Err(Refusal::new(words::INPUT_UNREADABLE, format!("{} bytes past the form; a caller hands in no size", rest.len()))),
        Err(_) => Err(Refusal::new(words::INPUT_UNREADABLE, "the arguments do not decode as the verb's form")),
    }
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms are plain data")
}

fn in_form<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Result<core_pack_api::rows::store::Draft, Refusal> {
    core_pack_api::rows::store::Draft::in_form(key, kind, place, value).map_err(|e| Refusal::new(words::ROW_UNREADABLE, format!("a row does not encode: {e}")))
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the body has no entry {name}"))
}

fn no_such_question(question: &EntityId) -> Refusal {
    Refusal::new(words::NO_SUCH_QUESTION, format!("no question {question} is shown at this place"))
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::ROW_UNREADABLE, format!("{what} does not read as its form"))
}
