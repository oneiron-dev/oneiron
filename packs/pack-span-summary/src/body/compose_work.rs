//! `summary.compose`: one try of the owed work. Port of the old composing (`scope_summary_attempt.rs`, its retry and
//! park dropped: Run's) and of the landing check of `scope_summary/request.rs` (lines 532 to 583): the records are
//! read again through the try's view inside the requester's lane, the writer is called, and ONE batch lands the
//! summary that expects every cover at the version read; a cover that moved refuses the whole batch.

use super::{At, F_EDITED, F_KEEP, F_PURPOSE, cover_list_draft, done, with_state};
use crate::compose::{read_reply, schema, user_text};
use crate::declaration::{EFFORT_DEFAULT, WRITER_TEXT};
use crate::forms::{ComposeWork, Composed, Cover, State};
use crate::model_forms::{Bind, CallAnswered, CallAsked, Message, Part, Role};
use crate::{PACK, calls, keys, kinds, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{NewRecord, Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use core_pack_api::{Answer, InnerCall, NextMove, WorkTry};
use std::collections::BTreeMap;

/// The purpose `model-routing` binds the writer's call to.
pub const WRITER_PURPOSE: &str = "consolidation";

impl At<'_> {
    pub(super) fn compose(&self, input: &[u8]) -> Result<Answer, Refusal> {
        // A try of the pack's own work only (the verb is declared for the core alone).
        if !self.cx.is_own_act_of(&PACK) {
            return Err(Refusal::new(words::NO_SUCH_ENTRY, "summary.compose is the pack's own work"));
        }
        let tried = WorkTry::read(input)?;
        let work: ComposeWork = postcard::from_bytes(&tried.bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the work's bytes do not read"))?;
        let Some(standing) = self.standing(core_pack_api::rows::memory::EntityId(work.summary)) else {
            return Ok(self.ended(&work, None, words::NO_SUCH_SUMMARY, Batch::new()));
        };
        // The records again, inside the lane of the requester: no record the request did not read.
        let lane: Vec<&RowKey> = work.covers.iter().map(|c| &c.key).collect();
        let read: Vec<_> = match self.records(&work.span, &work.purpose) {
            Ok(read) => read.into_iter().filter(|r| lane.contains(&&r.key)).collect(),
            Err(refusal) => return Ok(self.ended(&work, Some(&standing), refusal.word, Batch::new())),
        };
        if read.is_empty() {
            return Ok(self.ended(&work, Some(&standing), words::SPAN_UNKNOWN, Batch::new()));
        }
        let mut covers: Vec<Cover> = read.iter().map(|r| Cover { key: r.key.clone(), version: r.version }).collect();
        covers.sort();
        // Nothing moved since the standing summary landed: no call of the writer.
        let landed = matches!(standing.state(), Some(State::Landed | State::Unchanged));
        if landed && self.cover_list(standing.id).as_deref() == Some(covers.as_slice()) {
            let fields = with_state(standing.entity.fields.clone(), &State::Unchanged);
            let batch = self.rewrite_fields(&work, &standing, fields)?;
            return Ok(done(&Composed { summary: work.summary, word: words::UNCHANGED }, batch));
        }
        let texts: Vec<&str> = read.iter().map(|r| r.text.as_str()).collect();
        let asked = self.writer_call(&work.purpose, &standing.field(F_KEEP), &texts);
        let answered: CallAnswered = match self.call(&calls::MODEL_GENERATE, &asked) {
            InnerCall::Done(bytes) => match postcard::from_bytes(&bytes) {
                Ok(answered) => answered,
                Err(_) => return Ok(self.ended(&work, Some(&standing), words::NO_WRITER, Batch::new())),
            },
            // The writer's call is held (money leaving asks first). A try cannot wait on a held act: the core
            // ends the try (`gate.work_entry_guarded`). NEED-NOW SUM-TRY-HOLD.
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            // The writer's call ran before and its answer is not at hand: the next try calls again, as a new act.
            InnerCall::DoneNotAtHand(_) => return Ok(Answer::default().then(NextMove::TryAgainAfter { after_ms: 0, left: Vec::new() })),
            // No writer: no text is made up.
            InnerCall::Refused(_) => return Ok(self.ended(&work, Some(&standing), words::NO_WRITER, Batch::new())),
        };
        let Ok(composition) = read_reply(&answered.text(), read.len()) else {
            return Ok(self.ended(&work, Some(&standing), words::NO_WRITER, Batch::new()));
        };
        // ONE batch: every cover expected at the version read, the summary, its cover list.
        let mut batch = covers.iter().fold(Batch::new(), |b, c| b.expect(c.key.clone(), Expected::Version(c.version)));
        let sources: Vec<RowKey> = covers.iter().map(|c| c.key.clone()).collect();
        let fields = with_state(standing.entity.fields.clone(), &State::Landed);
        if standing.entity.fields.contains_key(F_EDITED) {
            // A person's edit stands; the composed text waits beside it as a proposal (ruling SUM-4).
            batch = batch.and(self.rewrite_fields(&work, &standing, fields)?);
            let mut proposal_fields = BTreeMap::new();
            proposal_fields.insert("summary".to_string(), work.summary.to_hex());
            let new = NewRecord {
                place: self.cx.place,
                text: composition.text,
                fields: proposal_fields,
                source: Source::Generated,
                level: level::PRIVATE,
                written_from: sources.iter().cloned().chain([RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, work.summary)]).collect(),
                origin: self.cx.act.to_stored().to_vec(),
            };
            let (_, put) = self.memory().put_record(self.view, self.body.kind(&kinds::PROPOSAL), &self.generated(), new)?;
            batch = batch.and(put);
        } else {
            let new = self.new_entity(&work.span, &work.purpose, fields, Some(composition.text), Source::Generated, sources.clone());
            let (_, put) = self.memory().put_entity(self.view, self.span_kind(), &self.generated(), new)?;
            batch = batch.and(put);
        }
        let list = cover_list_draft(standing.id, self.cx.place, &covers)?;
        batch = batch.and(self.memory().put_table_row(self.view, self.body.kind(&kinds::COVER_LIST), &self.generated(), list, &sources)?);
        Ok(done(&Composed { summary: work.summary, word: words::LANDED }, batch))
    }

    /// The writer's call: the pack's instruction, the purpose, the keep line first, the records under labels.
    fn writer_call(&self, purpose: &str, keep: &str, texts: &[&str]) -> CallAsked {
        let effort = match self.cx.settings.get(&keys::MODEL_EFFORT) {
            Some(Value::Name(n)) => n.as_str().to_string(),
            Some(Value::Text(t)) => t.clone(),
            _ => EFFORT_DEFAULT.as_str().to_string(),
        };
        let text = |text: String| Part::Text { text, signature: None };
        let mut params = BTreeMap::new();
        params.insert("reasoning_effort".to_string(), serde_json::Value::String(effort).to_string());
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

    /// The writer of a composed summary: this pack, as generated text (the stamp "for the requester" is G101).
    fn generated(&self) -> WriteContext {
        WriteContext { writer: Writer { id: self.cx.actor.id, class: WriterClass::Agent }, at: self.cx.at }
    }

    /// The summary's entity with new fields and no change of its document.
    fn rewrite_fields(&self, work: &ComposeWork, standing: &super::Standing, fields: BTreeMap<String, String>) -> Result<Batch, Refusal> {
        let mut fields = fields;
        fields.insert(F_PURPOSE.into(), work.purpose.clone());
        let new = self.new_entity(&work.span, &work.purpose, fields, None, Source::Generated, Vec::new());
        let _ = standing;
        self.memory().put_entity(self.view, self.span_kind(), &self.generated(), new).map(|(_, b)| b)
    }

    /// The work ends with `word`: the state says so (when the summary stands) and no try follows.
    fn ended(&self, work: &ComposeWork, standing: Option<&super::Standing>, word: Name, batch: Batch) -> Answer {
        let batch = match standing {
            Some(s) => {
                let fields = with_state(s.entity.fields.clone(), &State::Failed { word: word.clone() });
                self.rewrite_fields(work, s, fields).map(|b| batch.clone().and(b)).unwrap_or(batch)
            }
            None => batch,
        };
        done(&Composed { summary: work.summary, word: word.clone() }, batch).then(NextMove::GiveUp { word })
    }
}
