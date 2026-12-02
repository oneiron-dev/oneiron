//! `extract.candidates`: candidates from rows of source content. Built in this run: rows the caller may read are
//! read through the view, checked against the version named, and the speaker is admitted by `extract.speakers`.
//! The mapping from saved tags waits in a later run (NOTES.md); no model is called.

use super::{ExtractBody, done};
use crate::forms::{CandidatesAsked, CandidatesFound, Unread, UnreadWhy};
use crate::talk::texts_of;
use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The most rows one call names (a ceiling in code: the caller chose the list).
pub const SOURCES_AT_MOST: usize = 4096;

impl ExtractBody {
    pub(super) fn candidates(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: CandidatesAsked) -> Result<Answer, Refusal> {
        if asked.sources.len() > SOURCES_AT_MOST {
            return Err(Refusal::new(words::OVER_CEILING, format!("at most {SOURCES_AT_MOST} rows in one call")));
        }
        let mut found = CandidatesFound { candidates: Vec::new(), unread: Vec::new() };
        for source in asked.sources {
            let why = match view.get(&source.key).filter(|row| row.place.is_inside(&cx.place)) {
                None => UnreadWhy::NotShown,
                Some(row) if row.version() != source.version => UnreadWhy::SourceMoved,
                Some(row) => match texts_of(view, core.memory(), &source.key, &row) {
                    None => UnreadWhy::NotEligible,
                    Some(_) => UnreadWhy::NoTags,
                },
            };
            found.unread.push(Unread { source, why });
        }
        Ok(done(&found))
    }
}
