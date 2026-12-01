//! `summary.read`, `summary.status`, `summary.covers`: reads through the reader's view. Port of the old
//! `scope_summary/status.rs` and `status/arc_status.rs` (a caller sees queued, done or failed and no payload of the
//! runner) and of the read door of `doors.rs`.

use super::{At, F_KEEP, F_PURPOSE, done};
use crate::forms::{CoverShown, CoversShown, Status, SummaryNamed, SummaryRead};
use crate::kinds;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Filter, RecordBody, TABLE_RECORD};
use core_pack_api::rows::store::Batch;

/// The most proposals one read looks through: a ceiling in code, no policy.
pub const PROPOSALS_CEILING: usize = 100_000;

impl At<'_> {
    pub(super) fn read(&self, asked: SummaryNamed) -> Result<Answer, Refusal> {
        let s = self.standing_or_refuse(asked.summary)?;
        let covers = self.cover_list(s.id).unwrap_or_default();
        // Stale: a cover edited or gone since the landing.
        let stale = covers.iter().any(|c| self.memory().read_row(self.view, &c.key).is_none_or(|row| row.version() != c.version));
        let read = SummaryRead {
            summary: s.id.0,
            purpose: s.field(F_PURPOSE),
            keep: s.field(F_KEEP),
            text: self.document(s.id),
            stale,
            state: s.state(),
            proposal: self.proposal(s.id.0),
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

    /// The newest proposal written beside a person's edit of this summary, as the reader's view gives it.
    fn proposal(&self, summary: core_pack_api::base::fingerprint::Id) -> Option<String> {
        let filter = Filter { kinds: vec![kinds::PROPOSAL], inside: Some(self.cx.place), ..Filter::default() };
        let hex = summary.to_hex();
        self.memory()
            .read_rows(self.view, &TABLE_RECORD, &filter, PROPOSALS_CEILING)
            .into_iter()
            .filter_map(|seen| {
                let body = seen.row.read_in_form::<RecordBody>().ok().or_else(|| seen.row.read::<RecordBody>())?;
                (body.fields.get("summary") == Some(&hex)).then_some((seen.row.stamp.when, body.text))
            })
            .max_by_key(|(when, _)| *when)
            .map(|(_, text)| text)
    }
}
