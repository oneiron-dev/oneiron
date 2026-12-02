//! `summary.request`, `summary.keep`, `summary.edit`, `summary.withdraw`: the writes a person (or `dreamer`) makes.
//! Rewrite of the old `scope_summary/doors.rs` and `public.rs`: the spawn and mint doors become one request that
//! answers the standing summary or composes it (owed work once a try may wait); an edit is a version of the entity's
//! document, stamped as what its actor is.

use super::compose_work::Composing;
use super::{At, F_EDITED, F_KEEP, F_PURPOSE, F_SPAN, checked_text, done, to_hex};
use crate::compose::{SPAN_TEXT_CEILING, passes_text_ceiling};
use crate::words;
use core_pack_api::rows::store::Batch;
use crate::forms::{Changed, EditAsked, KeepAsked, RequestAsked, Requested, SummaryNamed};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::WriterClass;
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
        let standing = self.standing_of(&asked.span, &asked.purpose)?;
        match self.composed(&asked.span, &asked.purpose, standing.as_ref(), &read)? {
            Composing::Unchanged(id) => Ok(done(&Requested::Unchanged { summary: id.0 }, Batch::new()).ending_in(words::UNCHANGED)),
            Composing::Landed(id, batch) => Ok(done(&Requested::Landed { summary: id.0 }, batch).ending_in(words::LANDED)),
            Composing::Held(held) => Ok(Answer::waiting_on(held)),
            // The held call was made ONCE, after its ask; its answer is kept nowhere (the erase rule), so it is not
            // handed to this second run (need SUM-HELD-UNKEPT). The request ends here and says so.
            Composing::AnswerNotAtHand => Err(Refusal::new(words::WRITER_ANSWER_NOT_KEPT, "the writer's call waited for an ask and was then made once; its answer is kept nowhere and did not reach this request, so no summary landed. A new request calls the writer a second time and, where that call asks first, ends the same way")),
            Composing::NoWriter(why) => Err(Refusal::new(words::NO_WRITER, why)),
        }
    }

    /// Sets the keep line of the summary of a span and purpose; the summary is made (with no text) if none stands.
    pub(super) fn keep(&self, asked: KeepAsked) -> Result<Answer, Refusal> {
        checked_text(&asked.purpose, false, "the purpose")?;
        checked_text(&asked.keep, true, "the keep line")?;
        let standing = self.standing_of(&asked.span, &asked.purpose)?;
        let mut fields: BTreeMap<String, String> = standing.map(|s| s.entity.fields).unwrap_or_default();
        fields.insert(F_PURPOSE.into(), asked.purpose.clone());
        fields.insert(F_SPAN.into(), to_hex(&postcard::to_allocvec(&asked.span).expect("plain data")));
        fields.insert(F_KEEP.into(), asked.keep);
        let new = self.new_entity(&asked.span, &asked.purpose, fields, None, self.stated(), Vec::new());
        let (id, batch) = self.memory().put_entity(self.view, self.span_kind(), &self.actor(), new)?;
        Ok(done(&Changed { summary: id.0 }, batch))
    }

    /// The actor's text of the summary, whole: one edit of its document stamped as what the actor is. A HUMAN's
    /// edit also sets the mark that a later composing does not replace it (ruling SUM-4, CHOICE[SUM-4]); the text
    /// of an agent, a pack or a machine is replaced by the next composing like any composed text, and is refused
    /// while a human's edit stands: it would stand as that person's edit, and no composing would replace it.
    pub(super) fn edit(&self, asked: EditAsked) -> Result<Answer, Refusal> {
        let s = self.standing_or_refuse(asked.summary)?;
        let span = s.span().ok_or_else(|| Refusal::new(crate::words::NO_SUCH_SUMMARY, "the summary's span does not read"))?;
        let purpose = s.field(F_PURPOSE);
        if passes_text_ceiling([asked.text.as_str()]) {
            return Err(Refusal::new(words::OVER_CEILING, format!("the text is longer than the ceiling of {SPAN_TEXT_CEILING} bytes (SPAN_TEXT_CEILING)")));
        }
        let human = self.actor().writer.class == WriterClass::Human;
        if !human && s.entity.fields.contains_key(F_EDITED) {
            return Err(Refusal::new(words::PERSONS_EDIT_STANDS, "a person's edit of this summary stands: only a person's edit replaces it; a new composing waits beside it as a proposal (summary.request, then summary.read)"));
        }
        let mut fields = s.entity.fields.clone();
        if human {
            fields.insert(F_EDITED.into(), "person".into());
        }
        let new = self.new_entity(&span, &purpose, fields, Some(asked.text), self.stated(), Vec::new());
        let (id, batch) = self.memory().put_entity(self.view, self.span_kind(), &self.actor(), new)?;
        Ok(done(&Changed { summary: id.0 }, batch))
    }

    /// The core's archive of the summary; no source row changes.
    pub(super) fn withdraw(&self, asked: SummaryNamed) -> Result<Answer, Refusal> {
        let s = self.standing_or_refuse(asked.summary)?;
        let key = RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, s.id.0);
        let batch = self.memory().archive(self.view, &self.actor(), &key)?;
        Ok(done(&Changed { summary: s.id.0 }, batch))
    }
}
