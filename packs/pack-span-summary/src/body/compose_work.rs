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
use crate::declaration::{EFFORT_DEFAULT, WRITER_FILE, WRITER_TEXT};
use crate::forms::{Cover, Span, State};
use crate::model_forms::{Bind, CallAnswered, CallAsked, Message, Part, Role};
use crate::{calls, keys, kinds, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use core_pack_api::{HeldAct, InnerCall};
use std::collections::BTreeMap;

/// The purpose `model-routing` binds the writer's call to.
pub const WRITER_PURPOSE: &str = "consolidation";

/// `model-routing`'s word for a call that may have been sent and whose answer is not confirmed (its names file).
const MODEL_NOT_CONFIRMED: core_pack_api::base::register::Name = core_pack_api::base::register::Name::new("model.not_confirmed");

/// The sentence of a call that WAS made (and may be paid) whose reply is not the contract's.
const REPLY_DOES_NOT_READ: &str = "the writer was called and answered, and its reply does not read as the writer's contract: no text is made up";

/// How one composing ended.
pub(super) enum Composing {
    /// The span and every cover are as the standing summary read them: nothing is written, no writer is called.
    Unchanged(EntityId),
    /// The batch that lands the summary (or its proposal beside a person's edit) and its cover list.
    Landed(EntityId, Batch),
    /// The writer's call waits for an ask (money leaving).
    Held(HeldAct),
    /// The writer's call was held, then made once, and its answer (kept nowhere, handed once) is not at this run.
    AnswerNotAtHand,
    /// No writer answered, or its reply does not read: no text is made up. The sentence says which, with the
    /// word the writer's call was refused with.
    NoWriter(String),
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
        // BEFORE the writer is called: the landing is made once with no words, and thrown away. Memory answers here
        // whether this reader can make the summary's rows at their keys; where it cannot (a summary of the span was
        // erased with a cover: its keys are not used again), the writer would be paid for a text that cannot land.
        if let Err(refusal) = self.landing(span, purpose, standing, &covers, String::new()) {
            return Err(Refusal::new(words::WITHHELD, format!("{}: no summary of this span can be made by this reader (one was erased with a record it was written from, or is withheld); the writer is not called", refusal.word)));
        }
        let keep = standing.map(|s| s.field(F_KEEP)).unwrap_or_default();
        let texts: Vec<&str> = read.iter().map(|r| r.text.as_str()).collect();
        // The place's fill turn is named (the hub's names, section 0a): a request held first for a person's yes
        // is asked ONCE, and that yes carries the hub's walk and the writer's fill below it.
        let fill_turn = RowKey::new(calls::MODEL_FILL, postcard::to_allocvec(&self.cx.place).expect("plain data"));
        // The instruction as it is in force now; where it is not to be had the writer is not called. The rows it was
        // read from are named too: an erase of them ends a call that waits for a yes.
        let instruction = self.core.text_in_force(WRITER_FILE, WRITER_TEXT)?;
        let binds = std::iter::once(fill_turn).chain(instruction.read_from).collect();
        let answered: CallAnswered = match self.call_naming(&calls::MODEL_GENERATE, &self.writer_call(instruction.text, purpose, &keep, &texts), binds) {
            InnerCall::Done(bytes) => match postcard::from_bytes(&bytes) {
                Ok(answered) => answered,
                Err(_) => return Ok(Composing::NoWriter(REPLY_DOES_NOT_READ.into())),
            },
            InnerCall::Held(held) => return Ok(Composing::Held(held)),
            InnerCall::DoneNotAtHand(_) => return Ok(Composing::AnswerNotAtHand),
            // The hub's word for a call that may have been sent: this pack never calls the writer again by itself.
            InnerCall::Refused(refusal) if refusal.word == MODEL_NOT_CONFIRMED => return Ok(Composing::NoWriter(format!("{}: the writer's call may have been made and its answer is not confirmed; no text is made up and this pack does not call the writer again by itself", refusal.word))),
            InnerCall::Refused(refusal) => return Ok(Composing::NoWriter(format!("{}: the writer's call was refused, no writer answered and no text is made up", refusal.word))),
        };
        // The durable name of a record: its key's own bytes (its id), in hex. No label of the call lands.
        let names: Vec<String> = read.iter().map(|r| to_hex(&r.key.key)).collect();
        let Ok(text) = read_reply(&answered.text(), &names) else { return Ok(Composing::NoWriter(REPLY_DOES_NOT_READ.into())) };
        let (id, batch) = self.landing(span, purpose, standing, &covers, text)?;
        Ok(Composing::Landed(id, batch))
    }

    /// ONE batch: every cover expected at the version read, the summary with `text` (or, beside a person's edit,
    /// its proposal), its cover list.
    fn landing(&self, span: &Span, purpose: &str, standing: Option<&Standing>, covers: &[Cover], text: String) -> Result<(EntityId, Batch), Refusal> {
        let mut batch = covers.iter().fold(Batch::new(), |b, c| b.expect(c.key.clone(), Expected::Version(c.version)));
        let sources: Vec<RowKey> = covers.iter().map(|c| c.key.clone()).collect();
        let id = match standing.filter(|s| s.entity.fields.contains_key(F_EDITED)) {
            // A person's edit stands; the composed text waits beside it as a proposal (ruling SUM-4).
            // The proposal names the covers alone: a row written from a changed cover AND from the summary made from
            // that cover before it changed is read by no one (Memory's limit, core news 01 item 2). It goes with any
            // cover; an erase of the summary alone leaves it (it is its own entity, erased by its own key).
            Some(edited) => {
                let new = self.new_proposal(edited.id, Some(text), sources.clone());
                batch = batch.and(self.memory().put_entity(self.view, self.body.kind(&kinds::PROPOSAL), &self.generated(), new)?.1);
                edited.id
            }
            None => {
                let mut fields = with_state(standing.map(|s| s.entity.fields.clone()).unwrap_or_default(), &State::Landed);
                fields.insert(F_PURPOSE.into(), purpose.to_string());
                fields.insert(F_SPAN.into(), to_hex(&postcard::to_allocvec(span).expect("plain data")));
                let new = self.new_entity(span, purpose, fields, Some(text), Source::Generated, sources.clone());
                let (id, put) = self.memory().put_entity(self.view, self.span_kind(), &self.generated(), new)?;
                batch = batch.and(put);
                id
            }
        };
        let list = cover_list_draft(id, self.cx.place, covers)?;
        batch = batch.and(self.memory().put_table_row(self.view, self.body.kind(&kinds::COVER_LIST), &self.generated(), list, &sources)?);
        Ok((id, batch))
    }

    /// The writer's call: the pack's instruction, the purpose, the keep line first, the records under labels.
    fn writer_call(&self, instruction: String, purpose: &str, keep: &str, texts: &[&str]) -> CallAsked {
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
                Message { role: Role::System, parts: vec![text(instruction)] },
                Message { role: Role::User, parts: vec![text(user_text(purpose, keep, texts))] },
            ],
            tools: Vec::new(),
            params,
            schema: Some(schema()),
            deadline: None,
            nobody_waits: true,
            voice: None,
        }
    }

    /// The writer of a composed summary: the act's actor, as generated text. CHOICE[SUM-2] names this pack the writer
    /// of record; the Gate refuses a row whose writer is not the act's actor (`gate.writer_mismatch`), so nested in a
    /// person's request the text is stamped with that person's id as an Agent writer: G101.
    pub(super) fn generated(&self) -> WriteContext {
        WriteContext { writer: Writer { id: self.cx.actor.id, class: WriterClass::Agent }, at: self.cx.at }
    }
}
