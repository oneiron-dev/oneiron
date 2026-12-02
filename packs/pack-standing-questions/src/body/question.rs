//! The record of a question: create, edit (a new version), pause, resume, end, and the reads of a question and of the
//! questions of a place. The rules of a definition are `question_definition`'s (PORT of `Q/records.rs` lines 97-128
//! and `Q/recipe.rs` lines 102-119); a version is fixed once written (STANDQ-I2), an edit writes the next one.

use super::{StandqBody, encode, head_key, head_of, in_form, owned, question_id, reached, version_key, version_of};
use crate::forms::{HeadRow, QuestionAsked, QuestionAuthored, QuestionEdited, QuestionListed, QuestionNamed, QuestionRow, QuestionShown, QuestionState, QuestionWritten, QuestionsShown};
use crate::question_definition::{validate_definition, validate_joins};
use crate::refresh_plan::BackfillJoin;
use crate::{kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The most bytes a question's words may hold. A ceiling that keeps the process alive, set far above any question;
/// the old code put no bound of its own on the words.
pub const WORDS_BYTES_AT_MOST: usize = 65_536;

/// The checks a definition passes before a version is written, in the old order: the words, the cadence, the
/// criteria, the binding, then the joins. The old edge registry answered whether a relation is known; the core keeps
/// no list of relations a pack can read, so every well-formed relation name passes (NOTES.md, need STANDQ-RELATIONS).
pub fn check(authored: &QuestionAuthored) -> Result<(), Refusal> {
    let refused = |why: String| Refusal::new(words::DEFINITION_REFUSED, why);
    if authored.words.trim().is_empty() {
        return Err(refused("a question has words".into()));
    }
    if authored.words.len() > WORDS_BYTES_AT_MOST {
        return Err(refused(format!("{} bytes of words; the ceiling WORDS_BYTES_AT_MOST is {WORDS_BYTES_AT_MOST}", authored.words.len())));
    }
    validate_definition(authored.keeping.cadence(), &authored.criteria, authored.binding.as_ref(), |_| true).map_err(|why| refused(format!("{why:?}")))?;
    let joins: Vec<BackfillJoin> = authored.joins.iter().map(|join| BackfillJoin { unit: join.unit, sources: join.sources.clone() }).collect();
    validate_joins(&authored.units, &joins).map_err(|why| refused(format!("{why:?}")))?;
    named_once(&authored.units).map(|_| ())
}

/// The units as a set, each named once: a unit named twice would be put to the decision twice.
pub fn named_once(units: &[core_pack_api::rows::memory::EntityId]) -> Result<std::collections::BTreeSet<core_pack_api::rows::memory::EntityId>, Refusal> {
    let mut once = std::collections::BTreeSet::new();
    match units.iter().find(|unit| !once.insert(**unit)) {
        Some(twice) => Err(Refusal::new(words::UNIT_NAMED_TWICE, format!("{twice} is named twice; each unit is asked once"))),
        None => Ok(once),
    }
}

pub(super) fn create(_body: &StandqBody, cx: &ActContext, _view: &dyn View, authored: QuestionAuthored) -> Result<Answer, Refusal> {
    check(&authored)?;
    let question = question_id(&cx.act);
    let row = QuestionRow { question, version: 1, authored, written_at: cx.at, asker: cx.for_whom.id };
    let head = HeadRow { question, version: 1, state: QuestionState::Running, last_refresh: None, retry_at: None };
    let batch = Batch::new()
        .put(in_form(version_key(&question, 1), kinds::QUESTION, cx.place, &row)?)
        .put(in_form(head_key(&question), kinds::HEAD, cx.place, &head)?);
    Ok(Answer { output: encode(&QuestionWritten { question, version: 1, state: head.state }), batch, ..Answer::default() })
}

/// A new version over the current one; the answers of the earlier versions keep naming theirs.
pub(super) fn edit(_body: &StandqBody, cx: &ActContext, view: &dyn View, edited: QuestionEdited) -> Result<Answer, Refusal> {
    let (row, head, _) = owned(cx, view, &edited.question)?;
    if head.state == QuestionState::Ended || edited.from_version != head.version {
        return Err(Refusal::new(words::NOT_CURRENT, format!("the question is {:?} at version {}; the edit is over version {}", head.state, head.version, edited.from_version)));
    }
    check(&edited.authored)?;
    let version = head.version.checked_add(1).ok_or_else(|| Refusal::new(words::NOT_CURRENT, "no version after the last one"))?;
    let question = edited.question;
    let stored = QuestionRow { question, version, authored: edited.authored, written_at: cx.at, asker: cx.for_whom.id };
    let head = HeadRow { version, last_refresh: None, retry_at: None, ..head };
    let batch = Batch::new()
        .put(in_form(version_key(&question, version), kinds::QUESTION, row.place, &stored)?)
        .put(in_form(head_key(&question), kinds::HEAD, row.place, &head)?);
    Ok(Answer { output: encode(&QuestionWritten { question, version, state: head.state }), batch, ..Answer::default() })
}

/// Pause, resume or end: the head's state, by the question's own asker. A state already in force writes nothing.
pub(super) fn set_state(_body: &StandqBody, verb: &Name, cx: &ActContext, view: &dyn View, named: QuestionNamed) -> Result<Answer, Refusal> {
    let (row, head, _) = owned(cx, view, &named.question)?;
    let state = if verb == &verbs::PAUSE {
        if head.state == QuestionState::Ended {
            return Err(Refusal::new(words::NOT_CURRENT, "an ended question is resumed, not paused"));
        }
        QuestionState::Paused
    } else if verb == &verbs::RESUME {
        QuestionState::Running
    } else {
        QuestionState::Ended
    };
    let mut batch = Batch::new();
    if state != head.state {
        // A resumed question is asked at once, not after an old failure's hold (`Q/store.rs` `pause_question`).
        let retry_at = if state == QuestionState::Running { None } else { head.retry_at };
        batch = batch.put(in_form(head_key(&named.question), kinds::HEAD, row.place, &HeadRow { state, retry_at, ..head })?);
    }
    Ok(Answer { output: encode(&QuestionWritten { question: named.question, version: head.version, state }), batch, ..Answer::default() })
}

/// One question at a version, with what of its answers, labels and windows the caller may read.
pub(super) fn read(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: QuestionAsked) -> Result<Answer, Refusal> {
    let (_, head) = head_of(cx, view, &asked.question)?;
    let version = asked.version.unwrap_or(head.version);
    if version == 0 || version > head.version {
        return Err(super::no_such_question(&asked.question));
    }
    let mut row = version_of(cx, view, &asked.question, version)?;
    // A reader is shown no id of a unit (or of a join's source) that their view does not give them.
    let readable = |unit: &EntityId| core.memory().read_row(view, &RowKey::by_id(TABLE_ENTITY, unit.0)).is_some();
    row.authored.units.retain(readable);
    row.authored.joins.retain(|join| readable(&join.unit));
    row.authored.joins.iter_mut().for_each(|join| join.sources.retain(readable));
    let answers = super::asking::answers_of(cx, view, core, &asked.question, version);
    let (labels, windows) = super::labels::of_version(cx, view, core, &asked.question, version);
    let shown = QuestionShown { row, state: head.state, answers, labels, windows };
    Ok(Answer { output: encode(&shown), ..Answer::default() })
}

/// The questions of the place, each at its current version.
pub(super) fn list(cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
    let mut questions = Vec::new();
    for (_, row) in view.scan(&kinds::TABLE_HEAD, b"") {
        let Some(head) = reached(cx, &row).then(|| row.read_in_form::<HeadRow>().ok()).flatten() else { continue };
        let Ok(version) = version_of(cx, view, &head.question, head.version) else { continue };
        questions.push(QuestionListed { question: head.question, version: head.version, state: head.state, words: version.authored.words });
    }
    Ok(Answer { output: encode(&QuestionsShown { questions }), ..Answer::default() })
}
