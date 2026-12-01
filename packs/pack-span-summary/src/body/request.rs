//! `summary.request`, `summary.keep`, `summary.edit`, `summary.withdraw`: the writes a person (or `dreamer`) makes.
//! Rewrite of the old `scope_summary/doors.rs` and `public.rs`: the spawn and mint doors become one request that
//! answers the standing summary or owes the work; a person's edit is a version of the entity's document.

use super::compose_work::Composing;
use super::{At, F_EDITED, F_KEEP, F_PURPOSE, F_SPAN, checked_text, done, to_hex};
use crate::words;
use core_pack_api::rows::store::Batch;
use crate::forms::{Changed, EditAsked, KeepAsked, RequestAsked, Requested, SummaryNamed};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::RowKey;
use core_pack_api::Answer;
use std::collections::BTreeMap;

impl At<'_> {
    /// The span is read through the requester's view. Unchanged covers of a landed summary: the standing summary,
    /// and nothing is written and no writer is called. Else the summary is composed and lands in this act.
    // CHOICE[SUM-G1]: composed nested inside the request's own act, so the caller waits for the writer: a try of the
    // owed work `summary.compose` cannot wait on the writer's held call (need SUM-TRY-HOLD). It becomes owed work
    // (`Answer::enqueuing(COMPOSE, ..)`, the entry in `compose_work.rs`) when a try may wait.
    pub(super) fn request(&self, asked: RequestAsked) -> Result<Answer, Refusal> {
        checked_text(&asked.purpose, false, "the purpose")?;
        let read = self.records(&asked.span, &asked.purpose)?;
        let standing = self.summary_id(&asked.span, &asked.purpose).and_then(|id| self.standing(id));
        match self.composed(&asked.span, &asked.purpose, standing.as_ref(), &read)? {
            Composing::Unchanged(id) => Ok(done(&Requested::Unchanged { summary: id.0 }, Batch::new())),
            Composing::Landed(id, batch) => Ok(done(&Requested::Landed { summary: id.0 }, batch)),
            Composing::Held(held) => Ok(Answer::waiting_on(held)),
            Composing::AnswerNotAtHand => Err(Refusal::new(words::NO_WRITER, "the writer's answer is not at hand: ask again")),
            Composing::NoWriter => Err(Refusal::new(words::NO_WRITER, "no writer answered: no text is made up")),
        }
    }

    /// Sets the keep line of the summary of a span and purpose; the summary is made (with no text) if none stands.
    pub(super) fn keep(&self, asked: KeepAsked) -> Result<Answer, Refusal> {
        checked_text(&asked.purpose, false, "the purpose")?;
        checked_text(&asked.keep, true, "the keep line")?;
        let standing = self.summary_id(&asked.span, &asked.purpose).and_then(|id| self.standing(id));
        let mut fields: BTreeMap<String, String> = standing.map(|s| s.entity.fields).unwrap_or_default();
        fields.insert(F_PURPOSE.into(), asked.purpose.clone());
        fields.insert(F_SPAN.into(), to_hex(&postcard::to_allocvec(&asked.span).expect("plain data")));
        fields.insert(F_KEEP.into(), asked.keep);
        let new = self.new_entity(&asked.span, &asked.purpose, fields, None, Source::UserStated, Vec::new());
        let (id, batch) = self.memory().put_entity(self.view, self.span_kind(), &self.person(), new)?;
        Ok(done(&Changed { summary: id.0 }, batch))
    }

    /// A person's text of the summary, whole: one edit of its document stamped as that person, and the mark that
    /// a later composing does not replace it (ruling SUM-4).
    pub(super) fn edit(&self, asked: EditAsked) -> Result<Answer, Refusal> {
        let s = self.standing_or_refuse(asked.summary)?;
        let span = s.span().ok_or_else(|| Refusal::new(crate::words::NO_SUCH_SUMMARY, "the summary's span does not read"))?;
        let purpose = s.field(F_PURPOSE);
        let mut fields = s.entity.fields.clone();
        fields.insert(F_EDITED.into(), "person".into());
        let new = self.new_entity(&span, &purpose, fields, Some(asked.text), Source::UserStated, Vec::new());
        let (id, batch) = self.memory().put_entity(self.view, self.span_kind(), &self.person(), new)?;
        Ok(done(&Changed { summary: id.0 }, batch))
    }

    /// The core's archive of the summary; no source row changes.
    pub(super) fn withdraw(&self, asked: SummaryNamed) -> Result<Answer, Refusal> {
        let s = self.standing_or_refuse(asked.summary)?;
        let key = RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, s.id.0);
        let batch = self.memory().archive(self.view, &self.person(), &key)?;
        Ok(done(&Changed { summary: s.id.0 }, batch))
    }
}
