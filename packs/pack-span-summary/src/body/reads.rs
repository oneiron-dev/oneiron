//! `summary.read`, `summary.status`, `summary.covers`: reads through the reader's view. Port of the old
//! `scope_summary/status.rs` and `status/arc_status.rs` (a caller sees queued, done or failed and no payload of the
//! runner) and of the read door of `doors.rs`.

use super::{At, F_KEEP, F_PURPOSE, done};
use crate::forms::{CoverShown, CoversShown, Status, SummaryNamed, SummaryRead};
use crate::kinds;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::Batch;

impl At<'_> {
    pub(super) fn read(&self, asked: SummaryNamed) -> Result<Answer, Refusal> {
        let s = self.standing_or_refuse(asked.summary)?;
        let read = SummaryRead {
            summary: s.id.0,
            purpose: s.field(F_PURPOSE),
            keep: s.field(F_KEEP),
            text: self.document(s.id),
            stale: self.stale(s.id),
            state: s.state(),
            proposal: self.proposal(s.id),
        };
        Ok(done(&read, Batch::new()))
    }

    pub(super) fn status(&self, asked: SummaryNamed) -> Result<Answer, Refusal> {
        let s = self.standing_or_refuse(asked.summary)?;
        Ok(done(&Status { state: s.state() }, Batch::new()))
    }

    /// The covers the reader may read, each with whether it still stands at the version read.
    pub(super) fn covers(&self, asked: SummaryNamed) -> Result<Answer, Refusal> {
        let s = self.standing_or_refuse(asked.summary)?;
        let covers = self
            .cover_list(s.id)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|c| self.memory().read_row(self.view, &c.key).map(|row| CoverShown { stands: row.version() == c.version, key: c.key, version: c.version }))
            .collect();
        Ok(done(&CoversShown { covers }, Batch::new()))
    }

    /// The proposal that waits beside a person's edit of this summary, as the reader's view gives it. Memory makes
    /// its id from its kind and origin: its move is asked for the id and its batch is not used.
    fn proposal(&self, summary: EntityId) -> Option<String> {
        let probe = self.new_proposal(summary, None, Vec::new());
        let (id, _) = self.memory().put_entity(self.view, self.body.kind(&kinds::PROPOSAL), &self.generated(), probe).ok()?;
        self.document(id).filter(|text| !text.is_empty())
    }
}
