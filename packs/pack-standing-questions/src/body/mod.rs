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
use crate::criteria::QuestionCriteria;
use crate::forms::{AnswerForm, AnswerType, HeadRow, QuestionAuthored, QuestionRow, QuestionState, VersionRow};
use crate::refresh_plan::ScheduleHead;
use crate::{kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ClaimBody, ClaimId, EntityBody, EntityId, NewClaim, NewEntity, Source, Stake, TABLE_ENTITY, WriteContext, Writer, WriterClass, claim_key};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::Batch;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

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
            question::create(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::EDIT {
            question::edit(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::PAUSE || name == &verbs::RESUME || name == &verbs::END {
            question::set_state(self, name, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::READ {
            question::read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::LIST {
            let () = self.args(name, cx, input)?;
            question::list(cx, view, core)
        } else if name == &verbs::ASK {
            asking::ask(self, cx, view, core, self.args(name, cx, input)?)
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

/// The question's stored id: every version row and the head sit under it, so an erase of the question's entity
/// (its first version's) takes them with it.
pub fn first_version_key(question: &EntityId) -> Vec<u8> {
    question.id().to_stored().to_vec()
}

/// The key of a version's entity; of the first version's, the question's own.
pub fn entity_key(entity: &EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, entity.0)
}

/// The key of the row of ids of one version of a question.
pub fn version_key(question: &EntityId, version: u32) -> RowKey {
    RowKey::new(kinds::TABLE_VERSION, [first_version_key(question).as_slice(), b"/v", &version.to_be_bytes()].concat())
}

/// The key of a question's head.
pub fn head_key(question: &EntityId) -> RowKey {
    RowKey::new(kinds::TABLE_HEAD, [first_version_key(question).as_slice(), b"/head"].concat())
}

/// Writes one version: its entity (the words as its label), the claims about it (answer type, options, criteria)
/// and the row of its ids written from it, in one batch. `first`: the question's first entity, `None` when this act
/// creates the question (the entity put is then the question). Answers the question, the row and the batch.
fn put_version(body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, authored: QuestionAuthored, version: u32, first: Option<EntityId>, place: Place) -> Result<(EntityId, VersionRow, Batch), Refusal> {
    let writer = writer(cx, core);
    let source = if writer.writer.class == WriterClass::Human { Source::UserStated } else { Source::Generated };
    let QuestionAuthored { words, answer_type, criteria, units, joins, keeping, binding } = authored;
    let mut claims: Vec<(&KindDecl, NewClaim)> = Vec::new();
    let mut fact = |kind: Name, value: String| {
        let origin = u32::try_from(claims.len()).unwrap_or(u32::MAX).to_be_bytes().to_vec();
        let claim = NewClaim { subject: EntityId::of(&[]), predicate: kind.clone(), value, holds: Window::ALWAYS, place, source, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin };
        claims.push((body.kind(&kind), claim));
    };
    let (type_word, options) = match &answer_type {
        AnswerType::YesNo => ("yes_no", Vec::new()),
        AnswerType::Choice { options } => ("choice", options.clone()),
        AnswerType::Score { .. } => ("score", Vec::new()),
        AnswerType::Location => ("location", Vec::new()),
    };
    fact(kinds::ANSWER_TYPE, type_word.into());
    let counts = [options.len(), criteria.yes_if_all.len(), criteria.no_if_any.len(), criteria.not_a_reason_to_say_no.len()];
    options.into_iter().for_each(|o| fact(kinds::OPTION, o));
    criteria.yes_if_all.into_iter().for_each(|line| fact(kinds::YES_IF_ALL, line));
    criteria.no_if_any.into_iter().for_each(|line| fact(kinds::NO_IF_ANY, line));
    criteria.not_a_reason_to_say_no.into_iter().for_each(|line| fact(kinds::NOT_A_REASON_TO_SAY_NO, line));
    let written_from = first.iter().map(entity_key).collect();
    let origin = [cx.act.to_stored().as_slice(), &version.to_be_bytes()].concat();
    let new = NewEntity { origin, place, label: words, fields: Default::default(), level: level::PRIVATE, document: None, source, written_from };
    let (entity, ids, batch) = core.memory().put_entity_with_claims(view, body.kind(&kinds::QUESTION), &writer, new, claims)?;
    let mut ids = ids.into_iter().skip(1);
    let mut next = |n: usize| ids.by_ref().take(n).collect::<Vec<ClaimId>>();
    let options = next(counts[0]);
    let criteria = QuestionCriteria { yes_if_all: next(counts[1]), no_if_any: next(counts[2]), not_a_reason_to_say_no: next(counts[3]) };
    let answer = match answer_type {
        AnswerType::YesNo => AnswerForm::YesNo,
        AnswerType::Choice { .. } => AnswerForm::Choice { options },
        AnswerType::Score { lowest, highest } => AnswerForm::Score { lowest, highest },
        AnswerType::Location => AnswerForm::Location,
    };
    let question = first.unwrap_or(entity);
    let row = VersionRow { question, version, entity, answer, criteria, units, joins, keeping, binding, written_at: cx.at, asker: cx.for_whom.id };
    let draft = in_form(version_key(&question, version), kinds::VERSION, place, &row)?;
    let beside = core.memory().put_table_row_in_batch(view, body.kind(&kinds::VERSION), &writer, draft, &[entity_key(&entity)], &batch)?;
    Ok((question, row, batch.and(beside)))
}

/// Writes a question's head, written from the question's entity, joined to `batch` (which may put that entity).
fn put_head(body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, head: &HeadRow, place: Place, batch: Batch) -> Result<Batch, Refusal> {
    let draft = in_form(head_key(&head.question), kinds::HEAD, place, head)?;
    let put = core.memory().put_table_row_in_batch(view, body.kind(&kinds::HEAD), &writer(cx, core), draft, &[entity_key(&head.question)], &batch)?;
    Ok(batch.and(put))
}

/// A version as a caller reads it: the row's ids, the entity's label and the claims' values. `None` when the act's
/// view does not give the entity or one of its claims.
fn shown(view: &dyn View, core: &dyn CoreCalls, kept: VersionRow) -> Option<QuestionRow> {
    let memory = core.memory();
    let words = memory.read_row(view, &entity_key(&kept.entity))?.read::<EntityBody>()?.label;
    let fact = |id: &ClaimId| memory.read_row(view, &claim_key(kept.entity, *id)).and_then(|row| row.read::<ClaimBody>()).map(|claim| claim.value);
    let facts = |ids: &[ClaimId]| ids.iter().map(fact).collect::<Option<Vec<String>>>();
    let answer_type = match &kept.answer {
        AnswerForm::YesNo => AnswerType::YesNo,
        AnswerForm::Choice { options } => AnswerType::Choice { options: facts(options)? },
        AnswerForm::Score { lowest, highest } => AnswerType::Score { lowest: *lowest, highest: *highest },
        AnswerForm::Location => AnswerType::Location,
    };
    let criteria = QuestionCriteria { yes_if_all: facts(&kept.criteria.yes_if_all)?, no_if_any: facts(&kept.criteria.no_if_any)?, not_a_reason_to_say_no: facts(&kept.criteria.not_a_reason_to_say_no)? };
    let authored = QuestionAuthored { words, answer_type, criteria, units: kept.units, joins: kept.joins, keeping: kept.keeping, binding: kept.binding };
    Some(QuestionRow { question: kept.question, version: kept.version, authored, written_at: kept.written_at, asker: kept.asker })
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
fn owned(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, question: &EntityId) -> Result<(Row, HeadRow, QuestionRow), Refusal> {
    let (row, head) = head_of(cx, view, question)?;
    let current = version_of(cx, view, core, question, head.version)?;
    if current.asker != cx.for_whom.id {
        return Err(no_such_question(question));
    }
    Ok((row, head, current))
}

/// One version of a question, when the act reaches it and its view gives the version's entity and claims.
pub(crate) fn version_of(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, question: &EntityId, version: u32) -> Result<QuestionRow, Refusal> {
    let row = view.get(&version_key(question, version)).filter(|row| reached(cx, row)).ok_or_else(|| no_such_question(question))?;
    let kept = row.read_in_form::<VersionRow>().map_err(|_| unreadable("a question's version"))?;
    shown(view, core, kept).ok_or_else(|| no_such_question(question))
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
