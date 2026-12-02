//! The reads: the test, the brief as one reader would get it, and the outcome as it reads now.

use super::{Believed, MeetingsBody, believed_about, done, event_key, opt_in_value, outcomes, read_event};
use crate::brief::{self, Item, Section};
use crate::calendar_forms::EventSeen;
use crate::forms::{BriefSeen, EventRef, MeetingSeen, OutcomeClaimSeen, OutcomeSeen};
use crate::meeting_test::{self, ClaimSaid, EventFacts};
use crate::{keys, ladder};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::claim_of_key;
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The event's first and last second on the UTC clock; `(0, 0)` for civil time (BOOK-N1: no zone rules here).
pub(crate) fn span_secs(seen: &EventSeen) -> (u64, u64) {
    seen.span_utc.unwrap_or((0, 0))
}

/// The facts the believed claims about the event give.
pub(crate) fn facts_of(claims: &[Believed]) -> EventFacts {
    let said = claims.iter().map(|b| ClaimSaid { predicate: b.claim.predicate.as_str(), value: b.claim.value.as_str() });
    meeting_test::facts(said, opt_in_value(claims))
}

impl MeetingsBody {
    pub(super) fn is_meeting(&self, cx: &ActContext, view: &dyn View, args: EventRef, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let seen = read_event(core, args.event)?;
        let (start, end) = span_secs(&seen);
        let reasons = meeting_test::reasons(&facts_of(&believed_about(cx, view, core, args.event)), start, end);
        Ok(done(&MeetingSeen { event: args.event, meeting: !reasons.is_empty(), reasons }, Batch::new()))
    }

    pub(super) fn render(&self, cx: &ActContext, view: &dyn View, args: EventRef, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let seen = read_event(core, args.event)?;
        let rendered = self.rendered(cx, view, core, &seen);
        let (text, words, cites) = rendered.map_or((String::new(), 0, 0), |(a, cited)| (a.text, a.words, cited.len()));
        let out = BriefSeen { event: args.event, text, words: u32::try_from(words).unwrap_or(u32::MAX), cites: u32::try_from(cites).unwrap_or(u32::MAX) };
        Ok(done(&out, Batch::new()))
    }

    /// The brief for the act's reader, from the rows its view gives, and the keys of the rows it cites (the event
    /// first). `None`: nothing to say.
    pub(super) fn rendered(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, seen: &EventSeen) -> Option<(brief::Assembled, Vec<RowKey>)> {
        let claims = believed_about(cx, view, core, seen.event);
        let moment = |b: &Believed| b.claim.believed.from.map_or(0, |m| m.0);
        let items: Vec<(Item, RowKey)> = claims
            .iter()
            .filter_map(|b| {
                let section = match b.claim.predicate.as_str() {
                    p if p.starts_with(crate::commitments::PREFIX) => Section::PriorCommitment,
                    // `<role>;<partstat>;<address as said>`: the address.
                    "calendar.attendee" => Section::AttendeeThread,
                    _ => return None,
                };
                let text = match section {
                    Section::AttendeeThread => b.claim.value.splitn(3, ';').nth(2).unwrap_or_default().to_string(),
                    _ => b.claim.value.clone(),
                };
                let id = claim_of_key(&b.key)?.1.0;
                Some((Item { section, observed_at: moment(b), id, text }, b.key.clone()))
            })
            .collect();
        let max_words = usize::try_from(self.int(cx, &keys::BRIEF_MAX_WORDS)).unwrap_or(usize::MAX);
        let assembled = brief::assemble(items.iter().map(|(item, _)| item.clone()).collect(), max_words)?;
        let mut cited = vec![event_key(seen.event)];
        cited.extend(assembled.kept.iter().filter_map(|id| items.iter().find(|(item, _)| &item.id == id).map(|(_, key)| key.clone())));
        Some((assembled, cited))
    }

    pub(super) fn outcome_read(&self, cx: &ActContext, view: &dyn View, args: EventRef, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        read_event(core, args.event)?;
        let claims = outcomes(&believed_about(cx, view, core, args.event));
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
