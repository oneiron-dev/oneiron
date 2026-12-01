//! The records a span is written from, read through the act's view, each with the version read. Port of the old
//! `scope_summary/request.rs` (the covers bound by code, lines 141 to 159 and 405 to 439), `word_sources.rs`,
//! `session.rs`, `arc_sources.rs` and `doors/note_versions.rs`: the covers are exactly the records whose words were
//! read; a record with no text, or an earlier summary's reply, is neither read nor covered; an arc reads the
//! summaries of its sessions and never its own earlier text, and does not land in part; a period reads arcs.

use super::{At, F_PURPOSE, Standing};
use crate::calls;
use crate::declaration::level_default;
use crate::forms::{Span, SpanKind, State};
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, RecordBody, TABLE_ENTITY};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::InnerCall;
use serde::{Deserialize, Serialize};

/// The most records one span reads: a ceiling in code over a count another pack answered, no policy.
pub const RECORDS_CEILING: usize = 1_000_000;

/// A field of a turn's record that marks it as an earlier summary's reply. // NAMES[talk]
pub const TALK_SUMMARY_REPLY: &str = "talk.summary_of";

/// One record read: its key, the version read, and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub key: RowKey,
    pub version: Id,
    pub text: String,
}

/// `talk.read.thread`'s input. // NAMES[talk]
#[derive(Serialize)]
struct ThreadAsked {
    session: Id,
}

/// `talk.read.span`'s input for a branch: the conversation, and the head turn the branch ends at. // NAMES[talk]
#[derive(Serialize)]
struct BranchAsked {
    conversation: Id,
    head: Id,
}

/// `talk.read.thread`'s and `talk.read.span`'s answer: the keys of the session's turns, in order; their words are read through Memory. // NAMES[talk]
#[derive(Deserialize)]
struct Thread {
    turns: Vec<RowKey>,
}

fn span_unknown(why: impl Into<String>) -> Refusal {
    Refusal::new(words::SPAN_UNKNOWN, why.into())
}

/// A record's body, read in the stored form, or positionally as an older row was written.
fn record_body(row: &Row) -> Option<RecordBody> {
    row.read_in_form::<RecordBody>().ok().or_else(|| row.read::<RecordBody>())
}

fn entity_body(row: &Row) -> Option<EntityBody> {
    row.read_in_form::<EntityBody>().ok().or_else(|| row.read::<EntityBody>())
}

impl At<'_> {
    /// The records of the level below for `span`, through this act's view, in order.
    pub(super) fn records(&self, span: &Span, purpose: &str) -> Result<Vec<Read>, Refusal> {
        self.level_is_read(span.kind())?;
        let read = match span {
            Span::Session { session } => self.turns(self.call(&calls::TALK_READ_THREAD, &ThreadAsked { session: *session }))?,
            Span::Branch { conversation, head } => self.turns(self.call(&calls::TALK_READ_SPAN, &BranchAsked { conversation: *conversation, head: *head }))?,
            Span::Arc { sessions } => self.session_summaries(sessions, purpose)?,
            Span::Notes { notes } => self.notes(notes)?,
            Span::Period { from, until } => self.arcs_between(*from, *until, purpose)?,
        };
        if read.is_empty() {
            return Err(span_unknown("the span names no record with text that this reader may read"));
        }
        Ok(read)
    }

    /// `summary.level` names what is read for each kind of span; this build reads the level below that the
    /// default names, and says which key would name another.
    fn level_is_read(&self, kind: SpanKind) -> Result<(), Refusal> {
        let default = level_default();
        let set = match self.cx.settings.get(&keys::LEVEL) {
            Some(Value::Map(map)) => map.get(kind.word()).cloned(),
            _ => None,
        };
        match set {
            None => Ok(()),
            Some(value) if Some(&value) == default.get(kind.word()) => Ok(()),
            Some(_) => Err(span_unknown(format!("{} names a level for a {} that this build does not read", keys::LEVEL, kind.word()))),
        }
    }

    /// The turns of a session or a branch: the keys `talk` answered, each read through Memory for its words and version.
    fn turns(&self, answered: InnerCall) -> Result<Vec<Read>, Refusal> {
        let thread: Thread = match answered {
            InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| span_unknown("the session's turns do not read"))?,
            InnerCall::Refused(r) => return Err(span_unknown(format!("the session's turns are not given: {}", r.word))),
            _ => return Err(span_unknown("the session's turns are not at hand")),
        };
        if thread.turns.len() > RECORDS_CEILING {
            return Err(Refusal::new(words::OVER_CEILING, format!("a span reads at most {RECORDS_CEILING} records")));
        }
        let mut read = Vec::new();
        for key in thread.turns {
            // A turn this reader is not shown, or one outside the act's place, is not read and not a cover.
            let Some(row) = self.memory().read_row(self.view, &key).filter(|row| row.place.is_inside(&self.cx.place)) else { continue };
            let Some(body) = record_body(&row) else { continue };
            if body.text.trim().is_empty() || body.fields.contains_key(TALK_SUMMARY_REPLY) || read.iter().any(|r: &Read| r.key == key) {
                continue;
            }
            read.push(Read { version: row.version(), key, text: body.text });
        }
        Ok(read)
    }

    /// An arc's sessions: the standing summary of each, for the same purpose. Every one must stand: an arc does
    /// not land in part. Never the arc's own text: only summaries of sessions are read.
    fn session_summaries(&self, sessions: &[Id], purpose: &str) -> Result<Vec<Read>, Refusal> {
        if sessions.len() > RECORDS_CEILING {
            return Err(Refusal::new(words::OVER_CEILING, format!("a span reads at most {RECORDS_CEILING} records")));
        }
        let mut read = Vec::new();
        for session in sessions {
            let standing = self.summary_id(&Span::Session { session: *session }, purpose).and_then(|id| self.standing(id));
            let Some(Standing { id, row, .. }) = standing else {
                return Err(span_unknown("a session of the arc has no summary this reader may read: an arc does not land in part"));
            };
            let Some(text) = self.document(id).filter(|t| !t.trim().is_empty()) else {
                return Err(span_unknown("a session of the arc has no landed text: an arc does not land in part"));
            };
            let key = RowKey::by_id(TABLE_ENTITY, id.0);
            if read.iter().any(|r: &Read| r.key == key) {
                continue;
            }
            read.push(Read { key, version: row.version(), text });
        }
        Ok(read)
    }

    /// A period: the standing arcs of this purpose at the call's place whose summary was last written at or after
    /// `from` and before `until`, in the order of their keys; never a period's own text.
    fn arcs_between(&self, from: Moment, until: Moment, purpose: &str) -> Result<Vec<Read>, Refusal> {
        let filter = Filter { kinds: vec![kinds::SPAN], inside: Some(self.cx.place), ..Filter::default() };
        let mut read = Vec::new();
        for seen in self.memory().read_rows(self.view, &TABLE_ENTITY, &filter, RECORDS_CEILING) {
            let Some(id) = Id::from_stored(&seen.key.key).map(EntityId) else { continue };
            let Some(standing) = self.standing(id) else { continue };
            let landed = matches!(standing.state(), Some(State::Landed | State::Unchanged));
            let when = seen.row.stamp.when;
            if !landed || !matches!(standing.span(), Some(Span::Arc { .. })) || standing.field(F_PURPOSE) != purpose || when < from || when >= until {
                continue;
            }
            let Some(text) = self.document(id).filter(|t| !t.trim().is_empty()) else { continue };
            read.push(Read { key: seen.key, version: seen.row.version(), text });
        }
        Ok(read)
    }

    /// A set of notes: each an Entity of `notes.note` with a text document. // NAMES[notes]
    fn notes(&self, notes: &[Id]) -> Result<Vec<Read>, Refusal> {
        if notes.len() > RECORDS_CEILING {
            return Err(Refusal::new(words::OVER_CEILING, format!("a span reads at most {RECORDS_CEILING} records")));
        }
        let mut read = Vec::new();
        for note in notes {
            let key = RowKey::by_id(TABLE_ENTITY, *note);
            let Some(row) = self.memory().read_row(self.view, &key).filter(|row| row.place.is_inside(&self.cx.place)) else { continue };
            if entity_body(&row).is_none_or(|e| e.kind != calls::NOTES_NOTE) || read.iter().any(|r: &Read| r.key == key) {
                continue;
            }
            let Some(text) = self.document(EntityId(*note)).filter(|t| !t.trim().is_empty()) else { continue };
            read.push(Read { key, version: row.version(), text });
        }
        Ok(read)
    }
}
