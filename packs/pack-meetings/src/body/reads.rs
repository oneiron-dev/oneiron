//! The reads: the test, the brief as one reader would get it, and the outcome as it reads now.

use super::{MeetingsBody, done, event_key, facts_of, outcomes, own_claims, read_event};
use crate::brief::{self, Item, Section};
use crate::calendar_forms::{EventSeen, claim_value};
use crate::forms::{BriefSeen, EventRef, MeetingSeen, OutcomeClaimSeen, OutcomeSeen};
use crate::{calendar, keys, ladder, meeting_test};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{ClaimBody, EntityId, Filter, TABLE_CLAIM};
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The id of one line of a brief that `calendar.read`'s answer gives (an attendee as said).
const BRIEF_LINE: Purpose = Purpose::new("meetings.brief_line");

/// The event's first and last second on the UTC clock; `(0, 0)` for civil time (BOOK-N1: no zone rules here).
pub(crate) fn span_secs(seen: &EventSeen) -> (u64, u64) {
    seen.span_utc.unwrap_or((0, 0))
}

impl MeetingsBody {
    pub(super) fn is_meeting(&self, cx: &ActContext, view: &dyn View, args: EventRef, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let seen = read_event(core, args.event, None)?;
        let (start, end) = span_secs(&seen);
        let reasons = meeting_test::reasons(&facts_of(&seen, &own_claims(cx, view, core, &seen)), start, end);
        Ok(done(&MeetingSeen { event: args.event, meeting: !reasons.is_empty(), reasons }, Batch::new()))
    }

    pub(super) fn render(&self, cx: &ActContext, view: &dyn View, args: EventRef, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let seen = read_event(core, args.event, None)?;
        let rendered = self.rendered(cx, view, core, &seen);
        let (text, words, cites) = rendered.map_or((String::new(), 0, 0), |(a, cited)| (a.text, a.words, cited.len()));
        let out = BriefSeen { event: args.event, text, words: u32::try_from(words).unwrap_or(u32::MAX), cites: u32::try_from(cites).unwrap_or(u32::MAX) };
        Ok(done(&out, Batch::new()))
    }

    /// The brief for the act's reader from what `calendar.read` answered it, and the keys of the rows it cites: the
    /// event, and the attendee claim of EACH line, read through Memory ([`attendee_claims`]; a line whose words no
    /// claim the act's view shows says is left out, so the brief goes with that claim's erase and is withheld from
    /// whoever is not shown it). `None`: nothing to say. A promise tied to the event is no name of `commitments`; the
    /// threads wait for `// NAMES[recall-ranking]`.
    pub(super) fn rendered(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, seen: &EventSeen) -> Option<(brief::Assembled, Vec<RowKey>)> {
        if seen.proposed {
            // An import not yet approved: its attendees are the review's projection, not a word to brief from.
            return None;
        }
        let mut shown = attendee_claims(cx, view, core, seen.event);
        let cited: Vec<(&str, RowKey)> = seen
            .attendees
            .iter()
            .filter_map(|a| {
                let said = claim_value(a);
                let at = shown.iter().position(|(_, value)| value == &said)?;
                Some((a.who.as_str(), shown.swap_remove(at).0))
            })
            .collect();
        let line = |who: &str| Item {
            section: Section::AttendeeThread,
            observed_at: 0,
            id: Id::of(BRIEF_LINE, &[seen.event.to_stored().as_slice(), who.as_bytes()]),
            text: who.to_string(),
        };
        let items = cited.iter().map(|(who, _)| line(who)).collect();
        let max_words = usize::try_from(self.int(cx, &keys::BRIEF_MAX_WORDS)).unwrap_or(usize::MAX);
        let assembled = brief::assemble(items, max_words)?;
        Some((assembled, [event_key(seen.event)].into_iter().chain(cited.into_iter().map(|(_, key)| key)).collect()))
    }

    pub(super) fn outcome_read(&self, cx: &ActContext, view: &dyn View, args: EventRef, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let seen = read_event(core, args.event, None)?;
        let claims = outcomes(&own_claims(cx, view, core, &seen));
        let seen = |(claim, value)| OutcomeClaimSeen { claim, value };
        let out = OutcomeSeen {
            event: args.event,
            head: ladder::head_outcome(&claims),
            head_claim: ladder::head(&claims).map(seen),
            disputing: ladder::disputing(&claims).into_iter().map(seen).collect(),
        };
        Ok(done(&out, Batch::new()))
    }
}

/// The believed `calendar.attendee` claims about `event` that the act's view shows, each with its value
/// (calendar's COUNTED form `<n>:<role><m>:<partstat><address as said>`, its published names), read under the event's
/// own key prefix (page 14). Read only after `calendar.read` answered the event not proposed (`rendered`).
fn attendee_claims(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, event: Id) -> Vec<(RowKey, String)> {
    let filter = Filter { kinds: vec![calendar::ATTENDEE], ..Filter::default() };
    core.memory()
        .read_rows_after(view, &TABLE_CLAIM, &filter, &event.to_stored(), None, 0)
        .into_iter()
        .filter_map(|seen| {
            let claim = seen.row.read::<ClaimBody>()?;
            (claim.subject == EntityId(event) && claim.believed_at(cx.at)).then_some((seen.key, claim.value))
        })
        .collect()
}
