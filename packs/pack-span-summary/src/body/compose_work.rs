//! The composing: read the records, call the writer, land ONE batch that expects every cover at the version read.
//! Port of the old composing (`dreamer_consolidation/scope_summary_attempt.rs`; its retry and park dropped: Run's
//! and the Gate's) and of the landing check of `scope_summary/request.rs` (lines 532 to 583): a cover that moved
//! between the read and the landing refuses the whole batch, and nothing lands.
//!
//! Two callers share [`At::composed`]: the request itself, nested (`CHOICE[SUM-G1]`: a try of owed work cannot
//! wait on the writer's held call, need SUM-TRY-HOLD), and the entry of the owed work `summary.compose`, built
//! for when a try may wait.

use super::records::Read;
use super::{At, F_EDITED, F_KEEP, F_PURPOSE, F_SPAN, Standing, cover_list_draft, done, to_hex, with_state};
use crate::compose::{read_reply, schema, user_text};
use crate::declaration::{EFFORT_DEFAULT, WRITER_TEXT};
use crate::forms::{ComposeWork, Composed, Cover, Span, State};
use crate::model_forms::{Bind, CallAnswered, CallAsked, Message, Part, Role};
use crate::{PACK, calls, keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, NewRecord, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use core_pack_api::{Answer, HeldAct, InnerCall, NextMove, WorkTry};
use std::collections::BTreeMap;

/// The purpose `model-routing` binds the writer's call to.
pub const WRITER_PURPOSE: &str = "consolidation";

/// How one composing ended.
pub(super) enum Composing {
    /// The span and every cover are as the standing summary read them: nothing is written, no writer is called.
    Unchanged(EntityId),
    /// The batch that lands the summary (or its proposal beside a person's edit) and its cover list.
    Landed(EntityId, Batch),
    /// The writer's call waits for an ask (money leaving).
    Held(HeldAct),
    /// The writer's call ran before and its answer is not at hand: call again as a new act.
    AnswerNotAtHand,
    /// No writer answered, or its reply does not read: no text is made up.
    NoWriter,
}

impl At<'_> {
    /// Composes the summary of `span` from `read` (the records as this act's view gave them).
    pub(super) fn composed(&self, span: &Span, purpose: &str, standing: Option<&Standing>, read: &[Read]) -> Result<Composing, Refusal> {
        let mut covers: Vec<Cover> = read.iter().map(|r| Cover { key: r.key.clone(), version: r.version }).collect();
        covers.sort();
        if let Some(s) = standing {
            let landed = matches!(s.state(), Some(State::Landed | State::Unchanged));
            if landed && self.cover_list(s.id).as_deref() == Some(covers.as_slice()) {
                return Ok(Composing::Unchanged(s.id));
            }
        }
        let keep = standing.map(|s| s.field(F_KEEP)).unwrap_or_default();
        let texts: Vec<&str> = read.iter().map(|r| r.text.as_str()).collect();
        let answered: CallAnswered = match self.call(&calls::MODEL_GENERATE, &self.writer_call(purpose, &keep, &texts)) {
            InnerCall::Done(bytes) => match postcard::from_bytes(&bytes) {
                Ok(answered) => answered,
                Err(_) => return Ok(Composing::NoWriter),
            },
            InnerCall::Held(held) => return Ok(Composing::Held(held)),
            InnerCall::DoneNotAtHand(_) => return Ok(Composing::AnswerNotAtHand),
            InnerCall::Refused(_) => return Ok(Composing::NoWriter),
        };
        let Ok(composition) = read_reply(&answered.text(), read.len()) else { return Ok(Composing::NoWriter) };
        // ONE batch: every cover expected at the version read, the summary, its cover list.
        let mut batch = covers.iter().fold(Batch::new(), |b, c| b.expect(c.key.clone(), Expected::Version(c.version)));
        let sources: Vec<RowKey> = covers.iter().map(|c| c.key.clone()).collect();
        let mut fields = with_state(standing.map(|s| s.entity.fields.clone()).unwrap_or_default(), &State::Landed);
        fields.insert(F_PURPOSE.into(), purpose.to_string());
        fields.insert(F_SPAN.into(), to_hex(&postcard::to_allocvec(span).expect("plain data")));
        let id = if standing.is_some_and(|s| s.entity.fields.contains_key(F_EDITED)) {
            // A person's edit stands; the composed text waits beside it as a proposal (ruling SUM-4).
            let id = standing.map(|s| s.id).expect("a standing summary");
            let new = self.new_entity(span, purpose, fields, None, Source::Generated, sources.clone());
            batch = batch.and(self.memory().put_entity(self.view, self.span_kind(), &self.generated(), new)?.1);
            let new = NewRecord {
                place: self.cx.place,
                text: composition.text,
                fields: [("summary".to_string(), id.0.to_hex())].into_iter().collect(),
                source: Source::Generated,
                level: level::PRIVATE,
                written_from: sources.iter().cloned().chain([RowKey::by_id(TABLE_ENTITY, id.0)]).collect(),
                origin: self.cx.act.to_stored().to_vec(),
            };
            batch = batch.and(self.memory().put_record(self.view, self.body.kind(&kinds::PROPOSAL), &self.generated(), new)?.1);
            id
        } else {
            let new = self.new_entity(span, purpose, fields, Some(composition.text), Source::Generated, sources.clone());
            let (id, put) = self.memory().put_entity(self.view, self.span_kind(), &self.generated(), new)?;
            batch = batch.and(put);
            id
        };
        let list = cover_list_draft(id, self.cx.place, &covers)?;
        batch = batch.and(self.memory().put_table_row(self.view, self.body.kind(&kinds::COVER_LIST), &self.generated(), list, &sources)?);
        Ok(Composing::Landed(id, batch))
    }

    /// The entry of the owed work `summary.compose`: one try. Built for when a try may wait on the writer's held
    /// call (need SUM-TRY-HOLD); as the core stands, the held call ends the try (`gate.work_entry_guarded`).
    pub(super) fn compose(&self, input: &[u8]) -> Result<Answer, Refusal> {
        if !self.cx.is_own_act_of(&PACK) {
            return Err(Refusal::new(words::NO_SUCH_ENTRY, "summary.compose is the pack's own work"));
        }
        let tried = WorkTry::read(input)?;
        let work: ComposeWork = postcard::from_bytes(&tried.bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the work's bytes do not read"))?;
        let Some(standing) = self.standing(EntityId(work.summary)) else {
            return Ok(ended(work.summary, words::NO_SUCH_SUMMARY, Batch::new()));
        };
        // The records again, inside the lane of the requester: no record the request did not read.
        let lane: Vec<&RowKey> = work.covers.iter().map(|c| &c.key).collect();
        let read: Vec<Read> = match self.records(&work.span, &work.purpose) {
            Ok(read) => read.into_iter().filter(|r| lane.contains(&&r.key)).collect(),
            Err(refusal) => return Ok(self.failed(&work, &standing, refusal.word)),
        };
        if read.is_empty() {
            return Ok(self.failed(&work, &standing, words::SPAN_UNKNOWN));
        }
        Ok(match self.composed(&work.span, &work.purpose, Some(&standing), &read)? {
            Composing::Unchanged(id) => {
                let new = self.new_entity(&work.span, &work.purpose, with_state(standing.entity.fields.clone(), &State::Unchanged), None, Source::Generated, Vec::new());
                done(&Composed { summary: id.0, word: words::UNCHANGED }, self.memory().put_entity(self.view, self.span_kind(), &self.generated(), new)?.1)
            }
            Composing::Landed(id, batch) => done(&Composed { summary: id.0, word: words::LANDED }, batch),
            Composing::Held(held) => Answer::waiting_on(held),
            Composing::AnswerNotAtHand => Answer::default().then(NextMove::TryAgainAfter { after_ms: 0, left: Vec::new() }),
            Composing::NoWriter => self.failed(&work, &standing, words::NO_WRITER),
        })
    }

    /// The writer's call: the pack's instruction, the purpose, the keep line first, the records under labels.
    fn writer_call(&self, purpose: &str, keep: &str, texts: &[&str]) -> CallAsked {
        let effort = match self.cx.settings.get(&keys::MODEL_EFFORT) {
            Some(Value::Name(n)) => n.as_str().to_string(),
            Some(Value::Text(t)) => t.clone(),
            _ => EFFORT_DEFAULT.as_str().to_string(),
        };
        let text = |text: String| Part::Text { text, signature: None };
        let params: BTreeMap<String, String> = [("reasoning_effort".to_string(), serde_json::Value::String(effort).to_string())].into_iter().collect();
        CallAsked {
            bind: Bind::Purpose(WRITER_PURPOSE.to_string()),
            messages: vec![
                Message { role: Role::System, parts: vec![text(WRITER_TEXT.to_string())] },
                Message { role: Role::User, parts: vec![text(user_text(purpose, keep, texts))] },
            ],
            tools: Vec::new(),
            params,
            schema: Some(schema()),
            deadline: None,
            nobody_waits: true,
        }
    }

    /// The writer of a composed summary: this pack's act, as generated text (the stamp "for the requester" is G101).
    pub(super) fn generated(&self) -> WriteContext {
        WriteContext { writer: Writer { id: self.cx.actor.id, class: WriterClass::Agent }, at: self.cx.at }
    }

    /// The work ends with `word`: the summary's state says so, and no try follows.
    fn failed(&self, work: &ComposeWork, standing: &Standing, word: Name) -> Answer {
        let new = self.new_entity(&work.span, &work.purpose, with_state(standing.entity.fields.clone(), &State::Failed { word: word.clone() }), None, Source::Generated, Vec::new());
        let batch = self.memory().put_entity(self.view, self.span_kind(), &self.generated(), new).map(|(_, b)| b).unwrap_or_default();
        ended(work.summary, word, batch)
    }
}

fn ended(summary: Id, word: Name, batch: Batch) -> Answer {
    done(&Composed { summary, word: word.clone() }, batch).then(NextMove::GiveUp { word })
}
