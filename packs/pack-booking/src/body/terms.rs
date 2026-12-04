//! The owner's terms: the event type, the page, publishing a page and taking it back.

use super::{BookingBody, Call, INVITATION_OPEN, PAGE_EVENT_TYPES_CEILING, done, entity_key, offered_while_money_is_closed, page_state_key, read_row, refused, row, token_digest, unreadable};
use crate::forms::{EventTypePut, EventTypeStored, PagePut, PageRef, PageStateRow, PageStored, PageTerms, Pinned, Published};
use crate::{keys, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, WriteContext, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::Batch;
use core_pack_api::Answer;

/// The label of what a person or an agent wrote as the terms: a person states them; an agent's or a machine's
/// writing claims no person (Memory refuses `UserStated` from an act no human made).
fn terms_source(written: &WriteContext) -> Source {
    match written.writer.class {
        WriterClass::Human => Source::UserStated,
        WriterClass::Agent => Source::Observed,
        _ => Source::ToolOutput,
    }
}

/// The origin of an event type's or a page's Entity: a fingerprint of what it is and the key its owner named it
/// by (as `calendar` makes an event's from its UID). Memory refuses an origin that holds the row's own words, so
/// the key never stands in the origin as text, and the label is a fixed word.
fn origin_of(what: &[u8], key: &str) -> Vec<u8> {
    Id::of(purposes::ORIGIN, &[what, key.as_bytes()]).to_stored().to_vec()
}

/// A fresh token: `prefix`, then 32 lowercase hex characters of the act's random bytes (the same on a run again).
pub(super) fn fresh_token(call: &Call, prefix: &str) -> Result<String, Refusal> {
    let random = call.core.act_random()?;
    Ok(format!("{prefix}{}", core_pack_api::base::hex::encode(&random[..16])))
}

impl BookingBody {
    /// `booking.event_type.put`: the terms, whole. One row holds every term (old `booking/config.rs` 57 to 168);
    /// the row's rules are checked in the old order before anything is written.
    pub(super) fn event_type_put(&self, call: &Call, args: EventTypePut) -> Result<Answer, Refusal> {
        let terms = args.terms;
        // The old rule (`booking/config.rs` 179 to 181): only a blank key is refused.
        if terms.key.trim().is_empty() {
            return Err(Refusal::new(words::INVALID_EVENT_TYPE, "booking.event_type key must not be blank"));
        }
        let max_lengths = usize::try_from(self.int(call.cx, &keys::EVENT_TYPE_MAX_LENGTHS)).unwrap_or(usize::MAX);
        terms.validate(max_lengths).map_err(refused)?;
        let document = serde_json::to_string(&terms).map_err(|_| unreadable("the terms of an event type"))?;
        let written = call.writer()?;
        let new = NewEntity {
            origin: origin_of(b"event_type", &terms.key),
            place: call.cx.place,
            label: "booking event type".to_owned(),
            fields: Default::default(),
            level: level::PRIVATE,
            document: Some(document),
            source: terms_source(&written),
            written_from: Vec::new(),
        };
        let (EntityId(event_type), batch) = call.core.memory().put_entity(call.view, self.kind(&kinds::EVENT_TYPE), &written, new)?;
        let created = call.view.get(&entity_key(event_type)).is_none();
        Ok(done(&EventTypeStored { event_type, created }, batch))
    }

    /// `booking.page.put`: a page and the event types it offers; each must be shown at the call's place. A put of a
    /// published page takes it back.
    pub(super) fn page_put(&self, call: &Call, args: PagePut) -> Result<Answer, Refusal> {
        let terms = args.terms;
        check_page_terms(&terms)?;
        // THE MONEY PATH IS CLOSED UNTIL G58: a page is not put with a paid event type on it.
        for event_type in &terms.event_types {
            offered_while_money_is_closed(&self.event_type(call, *event_type)?)?;
        }
        let document = serde_json::to_string(&terms).map_err(|_| unreadable("the terms of a page"))?;
        let written = call.writer()?;
        let new = NewEntity {
            origin: origin_of(b"page", &terms.key),
            place: call.cx.place,
            label: "booking page".to_owned(),
            fields: Default::default(),
            level: level::PRIVATE,
            document: Some(document),
            source: terms_source(&written),
            written_from: Vec::new(),
        };
        let (EntityId(page), batch) = call.core.memory().put_entity(call.view, self.kind(&kinds::PAGE), &written, new)?;
        // A put of a PUBLISHED page takes it back in the same commit: its token opens nothing any more, and the
        // terms as they stand now are served only by a new publish (the guarded verb, as the first). The answer
        // says so: after a put a page is never published.
        let was_published = read_row::<PageStateRow>(call, &page_state_key(page)).is_some_and(|(_, state)| state.published);
        let batch = if was_published {
            let taken_back = PageStateRow { published: false, token_digest: None, changed_at: call.now(), pinned: Vec::new() };
            batch.put(row(call, page_state_key(page), kinds::PAGE_STATE, &taken_back)?)
        } else {
            batch
        };
        Ok(done(&PageStored { page, published: false }, batch))
    }

    /// `booking.page.publish`: from now a press that proves the page's token is served. The token is answered
    /// once; the row keeps its digest, and the version of the page's row and of each offered event type's row as
    /// this publish read them: a press is served only while they stand so. THE MONEY PATH IS CLOSED UNTIL G58: a
    /// page that offers a paid event type is not published.
    pub(super) fn page_publish(&self, call: &Call, args: PageRef) -> Result<Answer, Refusal> {
        let terms = self.page_terms(call, args.page).ok_or_else(page_gone)?;
        // A page kept by an earlier version with a mail account named is not published while the invitation is closed.
        offered_while_the_invitation_is_closed(&terms)?;
        let max_lengths = usize::try_from(self.int(call.cx, &keys::EVENT_TYPE_MAX_LENGTHS)).unwrap_or(usize::MAX);
        let mut pinned = Vec::with_capacity(terms.event_types.len() + 1);
        for id in std::iter::once(&args.page).chain(&terms.event_types) {
            let version = call.view.get(&entity_key(*id)).ok_or_else(page_gone)?.version();
            pinned.push(Pinned { row: *id, version });
        }
        for event_type in &terms.event_types {
            let event_type = self.event_type(call, *event_type)?;
            event_type.validate(max_lengths).map_err(refused)?;
            offered_while_money_is_closed(&event_type)?;
            if event_type.deposit.is_some() && self.filler(call).is_none() {
                return Err(deposit_not_served());
            }
        }
        let page_token = fresh_token(call, "bkp_")?;
        let state = PageStateRow { published: true, token_digest: Some(token_digest(&page_token)), changed_at: call.now(), pinned };
        let batch = Batch::new().put(row(call, page_state_key(args.page), kinds::PAGE_STATE, &state)?);
        Ok(done(&Published { page: args.page, page_token }, batch))
    }

    /// `booking.page.unpublish`: the token opens nothing any more. The row is put again, never deleted (a row a
    /// body deletes comes back from a second machine).
    pub(super) fn page_unpublish(&self, call: &Call, args: PageRef) -> Result<Answer, Refusal> {
        self.page_terms(call, args.page).ok_or_else(page_gone)?;
        let state = PageStateRow { published: false, token_digest: None, changed_at: call.now(), pinned: Vec::new() };
        let batch = Batch::new().put(row(call, page_state_key(args.page), kinds::PAGE_STATE, &state)?);
        Ok(done(&PageStored { page: args.page, published: false }, batch))
    }
}

fn check_page_terms(terms: &PageTerms) -> Result<(), Refusal> {
    let bad = |what: &str| Err(Refusal::new(words::INVALID_REQUEST, what.to_owned()));
    if terms.key.trim().is_empty() {
        return bad("booking.page key must not be blank");
    }
    if terms.event_types.len() > PAGE_EVENT_TYPES_CEILING {
        return bad("booking.page offers more event types than the ceiling of 1024");
    }
    offered_while_the_invitation_is_closed(terms)
}

/// THE INVITATION IS CLOSED UNTIL MAIL'S DRAFT SOURCES ITS RECIPIENTS: a page that names a mail account to invite
/// from is refused at its put and at its publish, before anything is written, as a paid event type is: the host is
/// told that no invitation goes, and the name is not kept.
fn offered_while_the_invitation_is_closed(terms: &PageTerms) -> Result<(), Refusal> {
    if terms.invite_from.is_some() && !INVITATION_OPEN {
        return Err(Refusal::new(words::INVITATION_NOT_OFFERED, "no invitation is offered for a booking in this version: the page names no mail account to invite from"));
    }
    Ok(())
}

pub(super) fn page_gone() -> Refusal {
    Refusal::new(words::PAGE_GONE, "no page with that id is shown at the call's place")
}

/// An event type with a deposit is published only with a filler of `booking.payment`.
pub(super) fn deposit_not_served() -> Refusal {
    Refusal::new(words::DEPOSIT_NOT_PAID, "the event type asks a deposit and no pack fills booking.payment in this vault")
}
