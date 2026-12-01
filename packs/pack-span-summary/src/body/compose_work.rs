//! The composing: read the records, call the writer, land ONE batch that expects every cover at the version read.
//! Port of the old composing (`dreamer_consolidation/scope_summary_attempt.rs`; its retry and park dropped: Run's
//! and the Gate's) and of the landing check of `scope_summary/request.rs` (lines 532 to 583): a cover that moved
//! between the read and the landing refuses the whole batch, and nothing lands.
//!
//! `CHOICE[SUM-G1]`: [`At::composed`] runs nested in the request's own act: a try of owed work cannot wait on the
//! writer's held call (need SUM-TRY-HOLD; the try was built and run, and the core answered `gate.work_entry_guarded`).
//! When a try may wait, the same function is the entry of the declared work `summary.compose`.

use super::records::{Read, covers_of};
use super::{At, F_EDITED, F_KEEP, F_PURPOSE, F_SPAN, Standing, cover_list_draft, to_hex, with_state};
use crate::compose::{read_reply, schema, user_text};
use crate::declaration::{EFFORT_DEFAULT, WRITER_TEXT};
use crate::forms::{Span, State};
use crate::model_forms::{Bind, CallAnswered, CallAsked, Message, Part, Role};
use crate::{calls, keys, kinds};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, NewRecord, Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use core_pack_api::{HeldAct, InnerCall};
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
    /// The writer's call was held, then made once, and its answer (kept nowhere) is not handed to this run.
    AnswerNotAtHand,
    /// No writer answered, or its reply does not read: no text is made up.
    NoWriter,
}

impl At<'_> {
    /// Composes the summary of `span` from `read` (the records as this act's view gave them).
    pub(super) fn composed(&self, span: &Span, purpose: &str, standing: Option<&Standing>, read: &[Read]) -> Result<Composing, Refusal> {
        let covers = covers_of(read);
        if let Some(s) = standing {
            if s.state() == Some(State::Landed) && self.cover_list(s.id).as_deref() == Some(covers.as_slice()) {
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
        // The durable name of a record: its key's own bytes (its id), in hex. No label of the call lands.
        let names: Vec<String> = read.iter().map(|r| to_hex(&r.key.key)).collect();
        let Ok(text) = read_reply(&answered.text(), &names) else { return Ok(Composing::NoWriter) };
        // ONE batch: every cover expected at the version read, the summary, its cover list.
        let mut batch = covers.iter().fold(Batch::new(), |b, c| b.expect(c.key.clone(), Expected::Version(c.version)));
        let sources: Vec<RowKey> = covers.iter().map(|c| c.key.clone()).collect();
        let mut fields = with_state(standing.map(|s| s.entity.fields.clone()).unwrap_or_default(), &State::Landed);
        fields.insert(F_PURPOSE.into(), purpose.to_string());
        fields.insert(F_SPAN.into(), to_hex(&postcard::to_allocvec(span).expect("plain data")));
        let id = if standing.is_some_and(|s| s.entity.fields.contains_key(F_EDITED)) {
            // A person's edit stands; the composed text waits beside it as a proposal (ruling SUM-4).
            // The proposal names the covers alone: a row written from a changed cover AND from the summary made from
            // that cover before it changed is read by no one (Memory's limit, core news 01 item 2). It goes with any
            // cover; an erase of the summary alone leaves it (it is its own record, erased by its own key).
            let id = standing.map(|s| s.id).expect("a standing summary");
            let _ = fields;
            let new = NewRecord {
                place: self.cx.place,
                text,
                fields: [("summary".to_string(), id.0.to_hex())].into_iter().collect(),
                source: Source::Generated,
                level: level::PRIVATE,
                written_from: sources.clone(),
                origin: self.cx.act.to_stored().to_vec(),
            };
            batch = batch.and(self.memory().put_record(self.view, self.body.kind(&kinds::PROPOSAL), &self.generated(), new)?.1);
            id
        } else {
            let new = self.new_entity(span, purpose, fields, Some(text), Source::Generated, sources.clone());
            let (id, put) = self.memory().put_entity(self.view, self.span_kind(), &self.generated(), new)?;
            batch = batch.and(put);
            id
        };
        let list = cover_list_draft(id, self.cx.place, &covers)?;
        batch = batch.and(self.memory().put_table_row(self.view, self.body.kind(&kinds::COVER_LIST), &self.generated(), list, &sources)?);
        Ok(Composing::Landed(id, batch))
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

    /// The writer of a composed summary: the act's actor, as generated text. CHOICE[SUM-2] names this pack the writer
    /// of record; the Gate refuses a row whose writer is not the act's actor (`gate.writer_mismatch`), so nested in a
    /// person's request the text is stamped with that person's id as an Agent writer: G101.
    pub(super) fn generated(&self) -> WriteContext {
        WriteContext { writer: Writer { id: self.cx.actor.id, class: WriterClass::Agent }, at: self.cx.at }
    }
}
