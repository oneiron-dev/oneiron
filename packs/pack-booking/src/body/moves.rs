//! The moves of a booking: the offer of slots, the hold, the confirm, the move, the cancel, and the sweep of
//! lapsed holds. PORTED FROM `crates/oneiron/src/booking/lifecycle/transition.rs` @ fc850abbb26: each rule of the
//! old file stands where its comment names it; the old writer's lease, receipts and queue are the Gate's.

use super::deposit::deposit_key;
use super::terms::fresh_token;
use super::{
    BookingBody, Call, SolveAsk, booking_key, calendar_no_answer, done, encode, entity_key,
    full_days_shown, hold_key, host_digest, invitation_goes_from, offered_while_money_is_closed,
    own_firing, page_state_key, read_row, refused, row, shown, token_digest, token_key,
};
use crate::calendar_forms::{
    AttendeeSaid, EventPut, EventPutOutput, EventRef, EventSeen, OriginSaid, StatusSaid,
    TimeKindSaid, WallClock,
};
use crate::civil_time::utc_wall_instant;
use crate::deposit_moves::{
    DepositState, host_cancel_move_for, visitor_cancel_move, visitor_move_refund_cap,
};
use crate::event_type::EventType;
use crate::forms::{
    BookingRef, BookingSeen, BookingShown, BookingState, CancelAsk, Cancelled, ConfirmAsk,
    Confirmed, DepositRow, Held, HoldAsk, HoldRow, MoveAsk, Moved, PageTerms, Pinned, PressOutcome,
    SlotsQuery, SlotsShown, TokenRow,
};
use crate::hold_expiry::{is_expired, ordinary_hold_expires_at};
use crate::slot_occurrence::{
    confirm_solve_window, inclusive_occurrence, offers_slot, validate_slot,
};
use crate::solver::{SlotHostBinding, SolveResult, slot_duration_min};
use crate::span::Span;
use crate::{calendar, jobs, keys, kinds, purposes, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    BeliefState, ClaimBody, ClaimId, EntityId, Filter, NewClaim, Source, Stake, TABLE_CLAIM,
    WriteContext, WriterClass, claim_of_key,
};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::{ActInput, Answer, HeardChanges, HeardHow, HeldAct, InnerCall};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;

/// The longest address of a booker, in bytes: a ceiling in code (the address rule itself is `mail`'s).
const BOOKER_CEILING: usize = 1_024;

impl DepositRow {
    /// Only a confirmed booking gets here, whether the cancel was pressed or heard.
    fn on_cancel(self, by_host: bool, now: u64, start_utc: u64) -> Option<Self> {
        let state = if by_host {
            host_cancel_move_for(self.state, false, now, start_utc, self.host_cancel_refund)?
        } else {
            visitor_cancel_move(
                self.state,
                &self.terms,
                self.refund_cap_minor,
                start_utc,
                now,
            )?
            .next
        };
        Some(Self { state, ..self })
    }
}

impl BookingBody {
    /// `booking.slots`: derived offers only. The answer has no field of an event (BOOK-I7).
    pub(super) fn slots(&self, call: &Call, query: SlotsQuery) -> Result<Answer, Refusal> {
        let (page, pinned) = self.open_page(call, query.page, &query.page_token)?;
        let terms = self.offered(call, &page, &pinned, query.event_type)?;
        let ask = SolveAsk {
            page: query.page,
            event_type: query.event_type,
            terms: &terms,
            window: (query.from_utc, query.to_utc),
            visitor_zone: &query.visitor_zone,
            duration_min: query.duration_min,
            own_session: None,
            except_booking: None,
            own_event: None,
        };
        let solved = self.solve(call, &ask)?;
        let size = self.page_size(call);
        let from = usize::try_from(query.cursor.unwrap_or(0)).unwrap_or(usize::MAX);
        let all = shown(&solved.slots);
        let slots: Vec<_> = all.iter().skip(from).take(size).copied().collect();
        let next = from
            .checked_add(size)
            .filter(|end| *end < all.len())
            .and_then(|end| u32::try_from(end).ok());
        Ok(done(
            &SlotsShown {
                slots,
                full_days: full_days_shown(&solved),
                flex_used: solved.flex_used,
                next,
            },
            Batch::new(),
        ))
    }

    /// `booking.read`: one booking's state, for a caller with the power at the booking's place. The booker's address
    /// and the mail account the row pins are not answered.
    pub(super) fn booking_read(&self, call: &Call, args: BookingRef) -> Result<Answer, Refusal> {
        let (_, booking) = read_row::<BookingSeen>(call, &booking_key(args.booking))
            .ok_or_else(no_such_booking)?;
        Ok(done(&BookingShown::of(&booking), Batch::new()))
    }

    /// `booking.hold`: replaces this session's hold on the page with a fresh one over the slot (old
    /// `execute_hold`). The slot must be one the solver offers now, the session's own earlier hold apart.
    pub(super) fn hold(&self, call: &Call, ask: HoldAsk) -> Result<Answer, Refusal> {
        let (page, pinned) = self.open_page(call, ask.page, &ask.page_token)?;
        let terms = self.offered(call, &page, &pinned, ask.event_type)?;
        let slot = Span {
            start: ask.start_utc,
            end: ask.end_utc,
        };
        validate_slot(slot).map_err(refused)?;
        let solve = SolveAsk {
            page: ask.page,
            event_type: ask.event_type,
            terms: &terms,
            window: inclusive_occurrence(slot).map_err(refused)?,
            visitor_zone: &ask.visitor_zone,
            duration_min: slot_duration_min(slot),
            own_session: Some(ask.session),
            except_booking: None,
            own_event: None,
        };
        if !offers_slot(&self.solve(call, &solve)?.slots, slot) {
            return Err(Refusal::new(
                words::SLOT_TAKEN,
                "the slot is not offered any more",
            ));
        }
        let hold_token = fresh_token(call, "bkh_")?;
        let expires_at =
            ordinary_hold_expires_at(call.now(), self.int(call.cx, &keys::HOLD_TTL_SECS));
        let held = HoldRow {
            event_type: ask.event_type,
            token_digest: token_digest(&hold_token),
            start_utc: slot.start,
            end_utc: slot.end,
            expires_at,
            confirmed: false,
        };
        let batch = Batch::new().put(row(
            call,
            hold_key(ask.page, ask.session),
            kinds::HOLD,
            &held,
        )?);
        Ok(done(
            &Held {
                hold_token,
                expires_at,
            },
            batch,
        )
        .ending_in(receipts::HELD))
    }

    /// `booking.confirm`: turns a live hold into a booking (old `confirm_in_writer`, its five steps in its order).
    pub(super) fn confirm(&self, call: &Call, ask: ConfirmAsk) -> Result<Answer, Refusal> {
        let (page, pinned) = self.open_page(call, ask.page, &ask.page_token)?;
        let gone = || {
            Refusal::new(
                words::HOLD_GONE,
                "no live hold of this session answers this token",
            )
        };
        let digest = token_digest(&ask.hold_token);
        // The two tokens are DERIVED from the hold token the press presents, so a press again is handed the very
        // pair the first confirm issued: nothing is minted twice, and no row keeps a token.
        let cancel_token = revision_token(&ask.hold_token, "cancel");
        let move_token = revision_token(&ask.hold_token, "move");
        // (2) Holds are keyed by the session, so a token taken from another session finds no live hold; a token that
        // is not this hold's finds none either.
        let key = hold_key(ask.page, ask.session);
        let live = read_row::<HoldRow>(call, &key)
            .map(|(_, hold)| hold)
            .filter(|hold| hold.token_digest == digest && !hold.confirmed);
        // (1) No live hold answers the token: a press again of a hold that became a booking lands on the RECORDED
        // first answer, found by the hold token's digest among the booking's own rows (old `transition.rs` 314 to
        // 334): the revision the confirm recorded, whatever moved the event since, and also after the hold's own row
        // was swept or replaced by the session's next hold. A first confirm never takes this look-up; a token that
        // opens nothing ends here in the one word.
        let Some(hold) = live else {
            let (event, first_revision) = self
                .booking_of_hold(call, ask.page, digest)
                .ok_or_else(gone)?;
            let again = Confirmed {
                outcome: PressOutcome::Done,
                booking: Some(event),
                revision: first_revision,
                cancel_token: Some(cancel_token),
                move_token: Some(move_token),
                alternatives: Vec::new(),
            };
            return Ok(done(&again, Batch::new()).ending_in(receipts::CONFIRMED));
        };
        if ask.booker.trim().is_empty() || ask.booker.len() > BOOKER_CEILING {
            return Err(Refusal::new(
                words::INVALID_REQUEST,
                "the booker's address must be 1 to 1024 bytes",
            ));
        }
        // The held event type must still be on the page, as the publish showed it (and no paid type is offered
        // while the money path is closed).
        let terms = self.offered(call, &page, &pinned, hold.event_type)?;
        let slot = Span {
            start: hold.start_utc,
            end: hold.end_utc,
        };
        // The wall times the press says are the held slot's instants, checked BEFORE anything is written: no event
        // is put and then taken back.
        slot_on_the_utc_wall(ask.start_wall, ask.end_wall, slot)?;
        // (5, its request) The event: one event and one UID for the booking's life (BOOK-I2); the UID is made from
        // the act, so a run again of this act asks the very same put. The request carries the event type's key and
        // the held slot: the call names the event type's row and the hold's.
        let uid = format!(
            "{}@booking.invalid",
            Id::of(purposes::REF, &[b"uid", call.cx.act.to_stored().as_slice()]).to_hex()
        );
        let put = EventPut {
            uid: Some(uid),
            origin: Some(OriginSaid::Native),
            summary: terms.key.clone(),
            description: String::new(),
            time_kind: TimeKindSaid::Absolute,
            free: false,
            start: ask.start_wall,
            end: Some(ask.end_wall),
            zone: None,
            rrule: None,
            exception_of: None,
            attendees: vec![AttendeeSaid {
                who: ask.booker.clone(),
                role: "req-participant".to_owned(),
                partstat: "needs-action".to_owned(),
            }],
            meeting_link: None,
            evidence: Vec::new(),
        };
        // The page's rows are named too: the press opened the page by them, so a page unpublished, re-tokened or edited
        // between the ask and the yes asks again, and the resumed confirm never meets `booking.page_gone` after its put ran.
        let request = ActInput {
            args: encode(&put),
            binds: vec![
                entity_key(hold.event_type),
                key.clone(),
                entity_key(ask.page),
                page_state_key(ask.page),
            ],
            ..ActInput::default()
        }
        .encode();
        // UNREACHED WHILE THE MONEY PATH IS CLOSED (G58). A deposit event type confirms only on its authorised
        // deposit, checked here so a refusal writes nothing.
        let checkout = if terms.deposit.is_some() {
            Some(self.authorised_checkout(call, ask.page, ask.session)?)
        } else {
            None
        };
        // (3) Fresh availability, the session's own hold apart. The wide solve carries the alternatives; it offers
        // the flex pool only where no ordinary slot exists in its window, so a held slot it does not offer is
        // asked again over exactly its own interval, under the same ordinary-before-flex rule.
        let pad = self.int(call.cx, &keys::CONFIRM_ALTERNATIVES_PAD_SECS);
        let over = |window, own_event| SolveAsk {
            page: ask.page,
            event_type: hold.event_type,
            terms: &terms,
            window,
            visitor_zone: crate::civil_time::UTC,
            duration_min: slot_duration_min(slot),
            own_session: Some(ask.session),
            except_booking: None,
            own_event,
        };
        // A confirm that waited on its held put is resumed after the yes. The core finds an inner act by its place
        // among the act's calls, so the resumed confirm asks what became of its put where the first run made it:
        // after the same solve's calls, BEFORE it judges that solve (which now finds the slot busy by its own event).
        let started = |call: &Call| {
            call.core
                .inner_outcome(&calendar::EVENT_PUT, &request)
                .map(|outcome| put_answer(&calendar::EVENT_PUT, outcome))
                .transpose()
        };
        let wide = self.solve(
            call,
            &over(confirm_solve_window(slot, pad).map_err(refused)?, None),
        )?;
        let mut resumed = started(call)?;
        let mut chosen = binding_of(&wide, slot);
        if resumed.is_none() && chosen.is_none() {
            let narrow = self.solve(
                call,
                &over(inclusive_occurrence(slot).map_err(refused)?, None),
            )?;
            resumed = started(call)?;
            chosen = binding_of(&narrow, slot);
        }
        let resumed = match resumed {
            Some(Err(held)) => return Ok(Answer::waiting_on(held)),
            Some(Ok(written)) => Some(written),
            None => None,
        };
        if resumed.is_some() {
            // Handed the put that ran: the solver is asked only which hosts the slot binds, the busy time of the
            // event this confirm's own put wrote set apart. It never puts again.
            chosen = binding_of(
                &self.solve(
                    call,
                    &over(inclusive_occurrence(slot).map_err(refused)?, Some(slot)),
                )?,
                slot,
            );
        } else if is_expired(call.now(), hold.expires_at) {
            // Nothing confirms on a lapsed hold (BOOK-I1): judged when the press is made, not after a yes to its put.
            return Err(gone());
        }
        // (4) Someone else took it: no event, no claim, no token. A resumed confirm whose slot binds no host any
        // more (an event put at the place while it waited) is refused, and says so.
        let Some(binding) = chosen else {
            if resumed.is_some() {
                return Err(Refusal::new(
                    words::SLOT_TAKEN,
                    "the slot of the event this confirm's put wrote binds no host any more",
                ));
            }
            let taken = Confirmed {
                outcome: PressOutcome::Taken,
                booking: None,
                revision: 0,
                cancel_token: None,
                move_token: None,
                alternatives: self.alternatives(call, &wide),
            };
            return Ok(done(&taken, Batch::new()).ending_in(receipts::TAKEN));
        };
        let hosts = bound_hosts(&binding?)?;
        // (5) The put, unless the resumed confirm was handed its outcome. A put that asks makes this press wait.
        let written = match resumed {
            Some(written) => written,
            None => match put_answer(
                &calendar::EVENT_PUT,
                call.core.call_verb(&calendar::EVENT_PUT, &request),
            )? {
                Ok(written) => written,
                Err(held) => return Ok(Answer::waiting_on(held)),
            },
        };
        let event = written.event;
        // The booker and the sending account are PINNED on the booking's row: the invitation of this booking goes to
        // this address from this account, whatever the event's attendees and the page's terms say later.
        let booking = BookingSeen {
            booking: event,
            page: ask.page,
            event_type: hold.event_type,
            start_utc: slot.start,
            end_utc: slot.end,
            state: BookingState::Confirmed,
            revision: written.revision,
            hosts,
            confirmed_at: call.now(),
            place: call.cx.place,
            booker: ask.booker.clone(),
            invite_from: page.invite_from,
        };
        let mut answer_arms = None;
        let mut batch = Batch::new();
        // The capture is due in the booking's own commit: a confirmed booking always names its deposit, at the
        // event's key, and the settle job captures it. The checkout's row says it was taken, and its lease's job
        // is disarmed.
        if let Some((checkout_key, deposit)) = checkout {
            let due = DepositRow {
                state: DepositState::CaptureDue {
                    amount_minor: deposit.terms.amount_minor,
                },
                start_utc: slot.start,
                confirmed: true,
                ..deposit.clone()
            };
            batch = batch
                .put(row(call, deposit_key(event), kinds::DEPOSIT, &due)?)
                .put(row(
                    call,
                    checkout_key.clone(),
                    kinds::DEPOSIT,
                    &DepositRow {
                        confirmed: true,
                        ..deposit
                    },
                )?);
            answer_arms = Some(checkout_key);
        }
        let batch = batch
            .put(row(call, booking_key(event), kinds::BOOKING, &booking)?)
            .put(row(
                call,
                token_key(event, "cancel"),
                kinds::TOKEN,
                &TokenRow {
                    digest: token_digest(&cancel_token),
                    first_revision: 0,
                },
            )?)
            .put(row(
                call,
                token_key(event, "move"),
                kinds::TOKEN,
                &TokenRow {
                    digest: token_digest(&move_token),
                    first_revision: 0,
                },
            )?)
            // The hold holds no slot any more. A press again finds the booking and the revision this confirm
            // recorded by the hold token's digest, kept in a row that goes with the event.
            .put(row(
                call,
                token_key(event, "hold"),
                kinds::TOKEN,
                &TokenRow {
                    digest: hold.token_digest,
                    first_revision: written.revision,
                },
            )?)
            .put(row(
                call,
                key,
                kinds::HOLD,
                &HoldRow {
                    confirmed: true,
                    ..hold
                },
            )?);
        // The booking's facts, stated IN THIS ACT by the caller's hand as claims about the event its put just wrote,
        // written from that event (they go with its erase), at the booking's place. The booker is the one the
        // booking's row pins, never whoever stands first among the event's attendees later.
        let writer = call.writer()?;
        let facts = [
            (kinds::EVENT_TYPE_REF, booking.event_type.to_hex()),
            (kinds::SOURCE_PAGE, booking.page.to_hex()),
            (kinds::STATUS, "confirmed".to_owned()),
            (kinds::BOOKER, booking.booker.clone()),
        ];
        let mut batch = batch;
        for (kind, value) in facts {
            // One claim for each fact of a booking: its origin is the event and the fact.
            let origin = [event.to_stored().as_slice(), b"/", kind.as_str().as_bytes()].concat();
            batch = batch.and(self.state_fact(
                call,
                &writer,
                booking.place,
                event,
                kind,
                value,
                origin,
            )?);
        }
        let out = Confirmed {
            outcome: PressOutcome::Done,
            booking: Some(event),
            revision: written.revision,
            cancel_token: Some(cancel_token),
            move_token: Some(move_token),
            alternatives: Vec::new(),
        };
        let answer = done(&out, batch).ending_in(receipts::CONFIRMED);
        // UNREACHED WHILE THE INVITATION IS CLOSED. One invitation for each booking: its job is armed once, here,
        // where the page names a mail account. A press again is answered from the recorded rows and arms nothing.
        let answer = if invitation_goes_from(page.invite_from) {
            answer.arming(jobs::INVITE_SEND, booking_key(event), call.cx.at)
        } else {
            answer
        };
        Ok(match answer_arms {
            Some(checkout_key) => answer.disarming(jobs::CHECKOUT_EXPIRE, checkout_key),
            None => answer,
        })
    }

    /// `booking.reschedule`: the same event at another slot, the revision up (old `execute_reschedule`).
    pub(super) fn reschedule(&self, call: &Call, ask: MoveAsk) -> Result<Answer, Refusal> {
        let (by_host, booking) =
            self.booking_for(call, ask.booking, ask.token.as_deref(), "move")?;
        let seen = self.event_seen(call, ask.booking)?;
        // A cancelled booking is not a booking at an inconvenient time: its slot is back in the host's
        // availability. A cancel said in `calendar` counts although the pack's own row still says confirmed (the
        // old FIX 22385).
        if booking.state != BookingState::Confirmed || seen.status == StatusSaid::Cancelled {
            return Err(Refusal::new(
                words::NOT_MOVABLE,
                "a cancelled booking cannot be rescheduled",
            ));
        }
        let target = Span {
            start: ask.start_utc,
            end: ask.end_utc,
        };
        validate_slot(target).map_err(refused)?;
        // A press again re-presents a move that already happened, which is true only while the booking still
        // SITS at the target.
        if (booking.start_utc, booking.end_utc) == (target.start, target.end) {
            return Ok(done(
                &Moved {
                    outcome: PressOutcome::Done,
                    booking: ask.booking,
                    revision: booking.revision,
                    alternatives: Vec::new(),
                },
                Batch::new(),
            )
            .ending_in(receipts::MOVED));
        }
        // A booking whose start has come is a meeting that is happening or that happened, not one at an
        // inconvenient time. The line is the start second itself, judged ONCE, at the press: a move resumed after a
        // yes to its held put is not judged again at the yes's moment (its put already ran), see below.
        let started =
            call.now() >= booking.start_utc && !self.switch(call.cx, &keys::RESCHEDULE_AFTER_START);
        // A booking is ONE slot. An event the host made a series in calendar would carry every later occurrence to
        // an hour no solve cleared: the press moves nothing, and the host moves his series in calendar.
        if seen.rrule.is_some() {
            return Err(Refusal::new(
                words::NOT_MOVABLE,
                "the booking's event was made a series in calendar: a press moves one checked slot, not a series; its host moves it in calendar",
            ));
        }
        // The wall times the press says are the target's instants, checked BEFORE anything is written.
        slot_on_the_utc_wall(ask.start_wall, ask.end_wall, target)?;
        // The move keeps the booking's hosts: the solve is bound to the host binding the booking's row stores, WHOLE
        // (old `transition.rs` 556 to 569, `solve_bound`). A bound host that is no longer on the event type refuses
        // the move: a booking is never moved onto a narrower set of hosts than it was confirmed with.
        let terms = self.event_type(call, booking.event_type)?;
        let host_refs: Vec<String> = terms
            .hosts
            .iter()
            .filter(|host| booking.hosts.contains(&host_digest(&host.host_ref)))
            .map(|host| host.host_ref.clone())
            .collect();
        if host_refs.len() != booking.hosts.len() {
            return Err(Refusal::new(
                words::NOT_MOVABLE,
                "a host this booking is bound to is no longer on its event type: the booking is not moved onto fewer hosts",
            ));
        }
        let bound = terms.bound_to_hosts(&host_refs).map_err(refused)?;
        // The event is put AT THE INSTANTS JUST CHECKED: a UTC instant, in no zone, as the confirm puts it. An event
        // the host edited in calendar into a wall time in a zone would otherwise read the target's wall time in that
        // zone and land at other instants than the ones the solve cleared. The request is made from the event as
        // `calendar.read` gave it: the call names the event's row.
        let moved = EventPut {
            start: ask.start_wall,
            end: Some(ask.end_wall),
            time_kind: TimeKindSaid::Absolute,
            zone: None,
            ..put_of(&seen)
        };
        // The rows the checks above were made from are named too (the booking's row, its event type's): one of them
        // changed between the ask and the yes asks again, so the resumed move judges the rows the yes covered and
        // nothing it judges again can refuse after the put ran.
        let request = ActInput {
            args: encode(&moved),
            binds: vec![
                entity_key(ask.booking),
                booking_key(ask.booking),
                entity_key(booking.event_type),
            ],
            ..ActInput::default()
        }
        .encode();
        let pad = self.int(call.cx, &keys::CONFIRM_ALTERNATIVES_PAD_SECS);
        let over = |window| SolveAsk {
            page: booking.page,
            event_type: booking.event_type,
            terms: &bound,
            window,
            visitor_zone: &ask.visitor_zone,
            duration_min: slot_duration_min(target),
            own_session: None,
            except_booking: Some(ask.booking),
            own_event: None,
        };
        // A move that waited on its held put is resumed after the yes and asks what became of it where the first run
        // made it: after the same solve's calls, before it judges that solve (the event sits at the target now).
        // Handed the put that ran, it neither answers `taken` nor puts again. The put's answer was made from the
        // event's row, so the core may hold it back (done, not at hand): the put is done, and the event's revision is
        // read again.
        let put_started = |call: &Call| match call
            .core
            .inner_outcome(&calendar::EVENT_PUT, &request)
        {
            Some(InnerCall::DoneNotAtHand(_)) => self.event_seen(call, ask.booking).map(|now| {
                Some(Ok(EventPutOutput {
                    event: ask.booking,
                    revision: now.revision,
                    created: false,
                }))
            }),
            outcome => outcome
                .map(|outcome| put_answer(&calendar::EVENT_PUT, outcome))
                .transpose(),
        };
        let wide = self.solve(
            call,
            &over(confirm_solve_window(target, pad).map_err(refused)?),
        )?;
        let mut resumed = put_started(call)?;
        let mut offered = offers_slot(&wide.slots, target);
        if resumed.is_none() && !offered {
            offered = offers_slot(
                &self
                    .solve(call, &over(inclusive_occurrence(target).map_err(refused)?))?
                    .slots,
                target,
            );
            resumed = put_started(call)?;
        }
        let resumed = match resumed {
            Some(Err(held)) => return Ok(Answer::waiting_on(held)),
            Some(Ok(written)) => Some(written),
            None => None,
        };
        // "The booking has started" refuses the press only, before any put: never a move whose put ran.
        if resumed.is_none() && started {
            return Err(Refusal::new(
                words::NOT_MOVABLE,
                "a booking that has started cannot be rescheduled; the Setting booking.reschedule.after_start lets it through",
            ));
        }
        if resumed.is_none() && !offered {
            return Ok(done(
                &Moved {
                    outcome: PressOutcome::Taken,
                    booking: ask.booking,
                    revision: booking.revision,
                    alternatives: self.alternatives(call, &wide),
                },
                Batch::new(),
            )
            .ending_in(receipts::TAKEN));
        }
        let written = match resumed {
            Some(written) => written,
            None => match put_answer(
                &calendar::EVENT_PUT,
                call.core.call_verb(&calendar::EVENT_PUT, &request),
            )? {
                Ok(written) => written,
                Err(held) => return Ok(Answer::waiting_on(held)),
            },
        };
        if written.event != ask.booking {
            return Err(calendar_no_answer(
                "calendar.event.put answered another event than the booking's",
            ));
        }
        let mut batch = Batch::new();
        // A visitor's own move sets a ceiling on what a later cancel of his gives back: what a cancel now, of the
        // slot he leaves, would give (old `visitor_move_refund_cap`). A host's move sets none.
        if let Some((_, deposit)) = read_row::<DepositRow>(call, &deposit_key(ask.booking)) {
            let cap = if by_host {
                None
            } else {
                visitor_move_refund_cap(
                    &deposit.terms,
                    deposit.refund_cap_minor,
                    booking.start_utc,
                    call.now(),
                )
            };
            let moved = DepositRow {
                start_utc: target.start,
                refund_cap_minor: cap.or(deposit.refund_cap_minor),
                ..deposit
            };
            batch = batch.put(row(call, deposit_key(ask.booking), kinds::DEPOSIT, &moved)?);
        }
        let invites = invitation_goes_from(booking.invite_from);
        let after = BookingSeen {
            start_utc: target.start,
            end_utc: target.end,
            revision: written.revision,
            ..booking
        };
        let batch = batch.put(row(call, booking_key(ask.booking), kinds::BOOKING, &after)?);
        let moved = done(
            &Moved {
                outcome: PressOutcome::Done,
                booking: ask.booking,
                revision: written.revision,
                alternatives: Vec::new(),
            },
            batch,
        )
        .ending_in(receipts::MOVED);
        // UNREACHED WHILE THE INVITATION IS CLOSED. The booker's invitation follows the new time: the job is armed again (calendar sends the same
        // UID at the next SEQUENCE and retires the older draft that has not left). Whether one is sent is the
        // booking's own pinned account: the page's terms of today decide nothing.
        Ok(if invites {
            moved.arming(jobs::INVITE_SEND, booking_key(ask.booking), call.cx.at)
        } else {
            moved
        })
    }

    /// `booking.cancel`: one logical cancel, one increment, however many presses (old `execute_cancel`).
    pub(super) fn cancel(&self, call: &Call, ask: CancelAsk) -> Result<Answer, Refusal> {
        let (by_host, booking) =
            self.booking_for(call, ask.booking, ask.token.as_deref(), "cancel")?;
        if booking.state != BookingState::Confirmed {
            // The press again: what is owed now, as the deposit's row says it; nothing is written.
            let owed = read_row::<DepositRow>(call, &deposit_key(ask.booking)).map_or(
                0,
                |(_, deposit)| match deposit.state {
                    DepositState::RefundDue { amount_minor } => amount_minor,
                    _ => 0,
                },
            );
            return Ok(done(
                &Cancelled {
                    booking: ask.booking,
                    revision: booking.revision,
                    refund_owed_minor: owed,
                },
                Batch::new(),
            )
            .ending_in(receipts::CANCELLED));
        }
        // A cancel already SAID IN CALENDAR and not heard yet (the pack's row still says confirmed) is the host's, the
        // first one: this press records it as the hearing would and cancels nothing a second time, whoever presses.
        let seen = self.event_seen(call, ask.booking)?;
        // A cancel that waited on its held `calendar.event.cancel` is resumed after the yes and asks what became of
        // it where the first run made it (after the same read): the event it cancelled reads cancelled now, and is
        // not taken for the host's own cancel.
        let request = ActInput {
            args: encode(&EventRef { event: ask.booking }),
            binds: vec![entity_key(ask.booking)],
            ..ActInput::default()
        }
        .encode();
        let resumed = match call.core.inner_outcome(&calendar::EVENT_CANCEL, &request) {
            None => None,
            // Done, its answer held back (it was made from the event's row): the event read above is the cancelled one.
            Some(InnerCall::DoneNotAtHand(_)) => Some(EventPutOutput {
                event: ask.booking,
                revision: seen.revision,
                created: false,
            }),
            Some(outcome) => match put_answer(&calendar::EVENT_CANCEL, outcome)? {
                Ok(written) => Some(written),
                Err(held) => return Ok(Answer::waiting_on(held)),
            },
        };
        let (state, said, revision) = if let Some(written) = resumed {
            if by_host {
                (
                    BookingState::CancelledByHost,
                    "cancelled;host",
                    written.revision,
                )
            } else {
                (
                    BookingState::CancelledByVisitor,
                    "cancelled;visitor",
                    written.revision,
                )
            }
        } else if seen.status == StatusSaid::Cancelled {
            (
                BookingState::CancelledByHost,
                "cancelled;host",
                seen.revision,
            )
        } else if seen.rrule.is_some() {
            // A booking is ONE slot, and `calendar.event.cancel` ends the whole event, rule and all (calendar names no
            // cancel of one occurrence): a press, the visitor's token above all, would end every later occurrence of
            // the host's series. It cancels nothing, as the move moves nothing; the host ends his series in calendar.
            return Err(Refusal::new(
                words::NOT_MOVABLE,
                "the booking's event was made a series in calendar: a press cancels one booked slot, not a series; its host cancels it in calendar",
            ));
        } else {
            let written = match put_answer(
                &calendar::EVENT_CANCEL,
                call.core.call_verb(&calendar::EVENT_CANCEL, &request),
            )? {
                Ok(written) => written,
                Err(held) => return Ok(Answer::waiting_on(held)),
            };
            if by_host {
                (
                    BookingState::CancelledByHost,
                    "cancelled;host",
                    written.revision,
                )
            } else {
                (
                    BookingState::CancelledByVisitor,
                    "cancelled;visitor",
                    written.revision,
                )
            }
        };
        let after = BookingSeen {
            state,
            revision,
            ..booking.clone()
        };
        let mut batch = self
            .cancel_status(call, call.cx.place, ask.booking, said)?
            .put(row(call, booking_key(ask.booking), kinds::BOOKING, &after)?);
        // An unreadable deposit, like a manual host return, owes nothing automatically.
        let mut refund_owed_minor = 0;
        let key = deposit_key(ask.booking);
        if let Some((_, deposit)) = read_row::<DepositRow>(call, &key)
            && let Some(next) = deposit.on_cancel(by_host, call.now(), booking.start_utc)
        {
            if let DepositState::RefundDue { amount_minor } = next.state {
                refund_owed_minor = amount_minor;
            }
            batch = batch.put(row(call, key, kinds::DEPOSIT, &next)?);
        }
        let cancelled = done(
            &Cancelled {
                booking: ask.booking,
                revision,
                refund_owed_minor,
            },
            batch,
        )
        .ending_in(receipts::CANCELLED);
        // UNREACHED WHILE THE INVITATION IS CLOSED. The booker's invitation is taken back: the job is armed again (calendar sends the CANCEL only
        // to a recipient mail says it sent the invitation to). The booking's own pinned account decides, so an edit
        // or an erase of the page since the confirm does not suppress the CANCEL.
        Ok(if invitation_goes_from(booking.invite_from) {
            cancelled.arming(jobs::INVITE_SEND, booking_key(ask.booking), call.cx.at)
        } else {
            cancelled
        })
    }

    /// The cancel's status as a claim on the event, the newest in force: every earlier status that still stands,
    /// approved or waiting for approval (the pack's own work states a machine's claim, which lands proposed), is
    /// withdrawn in the same batch, so none is left to be accepted after the cancel.
    fn cancel_status(
        &self,
        call: &Call,
        place: Place,
        event: Id,
        said: &str,
    ) -> Result<Batch, Refusal> {
        let writer = call.writer()?;
        let origin = [
            call.cx.act.to_stored().as_slice(),
            b"/",
            kinds::STATUS.as_str().as_bytes(),
        ]
        .concat();
        let mut batch = self.state_fact(
            call,
            &writer,
            place,
            event,
            kinds::STATUS,
            said.to_owned(),
            origin,
        )?;
        let filter = Filter {
            kinds: vec![kinds::STATUS],
            ..Filter::default()
        };
        for earlier in call.core.memory().read_rows_after(
            call.view,
            &TABLE_CLAIM,
            &filter,
            &event.to_stored(),
            None,
            0,
        ) {
            let stands = earlier.row.read::<ClaimBody>().is_some_and(|claim| {
                claim.subject == EntityId(event) && claim.belief == BeliefState::Believed
            });
            if stands {
                batch = batch.and(call.core.memory().withdraw_claim(
                    call.view,
                    &writer,
                    &earlier.key,
                )?);
            }
        }
        Ok(batch)
    }

    /// The entry that hears `calendar`: for each heard event that carries a confirmed booking, the event is read
    /// again at the booking's place. A cancel said in calendar (the host's, by hand or from his calendar's own
    /// service) cancels the booking; a new time moves the booking's row. Each of the two ARMS the invitation's job
    /// for the booking (old `feed_move.rs` 7 to 16 queued the revised REQUEST): the booker is told the new time, or
    /// that it is off (UNREACHED WHILE THE INVITATION IS CLOSED: nothing is armed). The booking's own moves are heard too and change nothing: the row already says what
    /// calendar says. An erase needs no word here: the rows go with the event.
    pub(super) fn heard(&self, call: &Call, input: &[u8]) -> Result<Answer, Refusal> {
        own_firing(call.cx)?;
        let heard = HeardChanges::read(input)?;
        // Each heard event once, by an ordered set: a stretch of many changes is not scanned again for each.
        let mut events: BTreeSet<Id> = BTreeSet::new();
        for change in heard
            .changes
            .iter()
            .filter(|change| !matches!(change.how, HeardHow::Erased | HeardHow::Archived))
        {
            let event = if change.kind == calendar::EVENT {
                Id::from_stored(&change.key.key)
            } else {
                claim_of_key(&change.key).map(|(EntityId(event), _)| event)
            };
            events.extend(event);
        }
        let mut batch = Batch::new();
        let mut changed: u64 = 0;
        let mut told: Vec<RowKey> = Vec::new();
        for event in events {
            let Some(kept) = call.view.get(&booking_key(event)) else {
                continue;
            };
            let Some(booking) = kept
                .read_in_form::<BookingSeen>()
                .ok()
                .filter(|booking| booking.state == BookingState::Confirmed)
            else {
                continue;
            };
            let seen: EventSeen = match call.core.call_verb(
                &calendar::READ,
                &ActInput {
                    place: Some(kept.place),
                    args: encode(&EventRef { event }),
                    ..ActInput::default()
                }
                .encode(),
            ) {
                InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
                    .map_err(|_| calendar_no_answer("the answer of calendar.read does not read"))?,
                // Calendar's own word: the event is not there at that place. Its erase takes the rows.
                InnerCall::Refused(refusal) if refusal.word.as_str().starts_with("calendar.") => {
                    continue;
                }
                // No answer confirms nothing: the stretch is refused and told again.
                _ => {
                    return Err(calendar_no_answer(
                        "calendar.read gave no answer about a heard event that carries a booking",
                    ));
                }
            };
            let after = if seen.status == StatusSaid::Cancelled {
                batch = batch.and(self.cancel_status(call, kept.place, event, "cancelled;host")?);
                let key = deposit_key(event);
                if let Some(held) = call.view.get(&key)
                    && let Ok(deposit) = held.read_in_form::<DepositRow>()
                    && let Some(next) = deposit.on_cancel(true, call.now(), booking.start_utc)
                {
                    let draft = Draft::in_form(key, kinds::DEPOSIT, held.place, &next)
                        .map_err(|_| super::unreadable("a row of the pack"))?;
                    batch = batch.put(draft);
                }
                BookingSeen {
                    state: BookingState::CancelledByHost,
                    revision: seen.revision,
                    ..booking
                }
            } else {
                match seen.span_utc {
                    Some((first, last))
                        if (first, last.saturating_add(1))
                            != (booking.start_utc, booking.end_utc) =>
                    {
                        BookingSeen {
                            start_utc: first,
                            end_utc: last.saturating_add(1),
                            revision: seen.revision,
                            ..booking
                        }
                    }
                    _ => continue,
                }
            };
            if invitation_goes_from(after.invite_from) {
                told.push(booking_key(event));
            }
            let draft = Draft::in_form(booking_key(event), kinds::BOOKING, kept.place, &after)
                .map_err(|_| super::unreadable("a row of the pack"))?;
            batch = batch.put(draft);
            changed += 1;
        }
        let answer = done(&changed, batch);
        Ok(told.into_iter().fold(answer, |answer, about| {
            answer.arming(jobs::INVITE_SEND, about, call.cx.at)
        }))
    }

    /// The job `booking.hold.sweep`: deletes lapsed holds. A hold that became a booking goes at its own end too.
    pub(super) fn hold_sweep(&self, call: &Call) -> Result<Answer, Refusal> {
        own_firing(call.cx)?;
        let now = call.now();
        let mut batch = Batch::new();
        let mut swept: u64 = 0;
        // The job runs at the vault's level: it reads each row before it deletes it.
        for (key, held) in call.view.scan(&kinds::HOLD, b"") {
            if held
                .read_in_form::<HoldRow>()
                .is_ok_and(|hold| is_expired(now, hold.expires_at))
            {
                batch = batch.delete(RowKey::new(kinds::HOLD, key));
                swept += 1;
            }
        }
        Ok(done(&swept, batch))
    }

    /// The booking a confirmed hold became, on `page`: the event whose `hold` token row keeps the hold token's
    /// digest, and the revision the confirm recorded there.
    fn booking_of_hold(&self, call: &Call, page: Id, digest: Id) -> Option<(Id, u32)> {
        call.view
            .scan(&kinds::TOKEN, b"")
            .into_iter()
            .filter(|(key, row)| row.place == call.cx.place && key.ends_with(b"/token/hold"))
            .filter_map(|(key, row)| {
                Some((
                    Id::from_stored(key.get(..33)?)?,
                    row.read_in_form::<TokenRow>().ok()?,
                ))
            })
            .filter(|(_, kept)| kept.digest == digest)
            .find(|(event, _)| {
                read_row::<BookingSeen>(call, &booking_key(*event))
                    .is_some_and(|(_, booking)| booking.page == page)
            })
            .map(|(event, kept)| (event, kept.first_revision))
    }

    /// The terms of an event type the page offers AS IT WAS PUBLISHED: the type is on the page, its row stands at
    /// the version the publish pinned (an edit of an offered type needs a new publish), and it asks no deposit
    /// while the money path is closed.
    fn offered(
        &self,
        call: &Call,
        page: &PageTerms,
        pinned: &[Pinned],
        event_type: Id,
    ) -> Result<EventType, Refusal> {
        if !page.event_types.contains(&event_type) {
            return Err(Refusal::new(
                words::INVALID_EVENT_TYPE,
                "the page does not offer this event type",
            ));
        }
        if !self.stands_as_pinned(call, pinned, event_type) {
            return Err(Refusal::new(
                words::INVALID_EVENT_TYPE,
                "the event type changed since the page was published: booking.page.publish shows it again",
            ));
        }
        let terms = self.event_type(call, event_type)?;
        offered_while_money_is_closed(&terms)?;
        Ok(terms)
    }

    /// The slots one answer carries: `booking.public.slots_page_size`, at least one.
    fn page_size(&self, call: &Call) -> usize {
        usize::try_from(self.int(call.cx, &keys::PUBLIC_SLOTS_PAGE_SIZE))
            .unwrap_or(usize::MAX)
            .max(1)
    }

    fn alternatives(&self, call: &Call, solved: &SolveResult) -> Vec<crate::forms::SlotShown> {
        shown(&solved.slots)
            .into_iter()
            .take(self.page_size(call))
            .collect()
    }

    /// Whether this is a host press. A supplied token always needs to match and takes visitor
    /// terms, even for a host. Only a tokenless press asks the Gate for Owner access.
    fn booking_for(
        &self,
        call: &Call,
        booking: Id,
        token: Option<&str>,
        what: &str,
    ) -> Result<(bool, BookingSeen), Refusal> {
        let (_, seen) =
            read_row::<BookingSeen>(call, &booking_key(booking)).ok_or_else(no_such_booking)?;
        match token {
            Some(token) => {
                let (_, kept) = read_row::<TokenRow>(call, &token_key(booking, what))
                    .ok_or_else(no_such_booking)?;
                if kept.digest != token_digest(token) {
                    return Err(no_such_booking());
                }
                Ok((false, seen))
            }
            None if !call.core.called_by_a_body()
                && call
                    .core
                    .memory()
                    .writer()
                    .is_some_and(|w| w.class == WriterClass::Human)
                && call.core.owner_access().is_open() =>
            {
                Ok((true, seen))
            }
            None => Err(no_such_booking()),
        }
    }

    /// One fact of the booking as a claim of Memory's about `calendar`'s event, written from the event.
    #[allow(clippy::too_many_arguments)]
    fn state_fact(
        &self,
        call: &Call,
        writer: &WriteContext,
        place: Place,
        event: Id,
        kind: Name,
        value: String,
        origin: Vec<u8>,
    ) -> Result<Batch, Refusal> {
        let source = match writer.writer.class {
            WriterClass::Human | WriterClass::Agent => Source::Observed,
            _ => Source::ToolOutput,
        };
        let new = NewClaim {
            subject: EntityId(event),
            predicate: kind.clone(),
            value,
            holds: Window::ALWAYS,
            place,
            source,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: vec![entity_key(event)],
            origin,
        };
        let (ClaimId(_), batch) =
            call.core
                .memory()
                .state_claim(call.view, self.kind(&kind), writer, new)?;
        Ok(batch)
    }

    fn event_seen(&self, call: &Call, event: Id) -> Result<EventSeen, Refusal> {
        calendar_call(call, &calendar::READ, &EventRef { event })
    }
}

/// A call of one of `calendar`'s verbs at the call's place. A hold of the inner act and an answer not at hand are
/// no answer: the press ends refused and writes nothing of the pack's.
fn calendar_call<T: Serialize, O: DeserializeOwned>(
    call: &Call,
    verb: &Name,
    args: &T,
) -> Result<O, Refusal> {
    match call.core.call_verb(
        verb,
        &ActInput {
            args: encode(args),
            ..ActInput::default()
        }
        .encode(),
    ) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
            .map_err(|_| calendar_no_answer(&format!("the answer of {verb} does not read"))),
        InnerCall::Refused(refusal) => Err(calendar_no_answer(&format!(
            "{verb} was refused: {}",
            refusal.word
        ))),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
            Err(calendar_no_answer(&format!("{verb} gave no answer")))
        }
    }
}

/// The answer of a write of `calendar`'s (`calendar.event.put`): its output, or the hold of the inner act this
/// press then waits on (an act that ends refused ends its held inner act, so no event is left with no booking). A
/// press resumed after the yes asks `inner_outcome` with the same request before it does its reads again, and is
/// handed the write that ran: it never writes twice. The call names in `binds` every row its request is made
/// from: held, the ask freezes them.
fn put_answer(verb: &Name, answer: InnerCall) -> Result<Result<EventPutOutput, HeldAct>, Refusal> {
    match answer {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
            .map(Ok)
            .map_err(|_| calendar_no_answer(&format!("the answer of {verb} does not read"))),
        InnerCall::Held(held) => Ok(Err(held)),
        InnerCall::Refused(refusal) => Err(calendar_no_answer(&format!(
            "{verb} was refused: {}",
            refusal.word
        ))),
        InnerCall::DoneNotAtHand(_) => Err(calendar_no_answer(&format!(
            "{verb} is done and its answer is not at hand"
        ))),
    }
}

/// The event as it stands, as a put of it: a move changes its times and nothing else.
fn put_of(seen: &EventSeen) -> EventPut {
    EventPut {
        uid: Some(seen.uid.clone()),
        origin: Some(seen.origin),
        summary: seen.summary.clone(),
        description: seen.description.clone(),
        time_kind: seen.time_kind,
        free: seen.free,
        start: seen.start,
        end: seen.end,
        zone: seen.zone.clone(),
        rrule: seen.rrule.clone(),
        exception_of: seen.exception_of,
        attendees: seen.attendees.clone(),
        meeting_link: seen.meeting_link.clone(),
        evidence: Vec::new(),
    }
}

/// The solver's binding of `slot` to its hosts, when the solve offers the slot: `None` when it does not; an error
/// when the solver bound it to no host, or more than once (old `confirm_in_writer` step 5).
fn binding_of(solved: &SolveResult, slot: Span) -> Option<Result<SlotHostBinding, Refusal>> {
    if !offers_slot(&solved.slots, slot) {
        return None;
    }
    let mut bindings = solved
        .host_bindings
        .iter()
        .filter(|binding| binding.start_utc == slot.start && binding.end_utc == slot.end);
    let chosen = bindings.next().cloned();
    Some(match chosen {
        Some(binding) if bindings.next().is_none() => Ok(binding),
        _ => Err(Refusal::new(
            words::INVALID_EVENT_TYPE,
            "the solver did not bind the selected slot to one set of hosts",
        )),
    })
}

/// The digests of the hosts a slot is bound to; the binding must name at least one host, each once, in order.
fn bound_hosts(binding: &SlotHostBinding) -> Result<Vec<Id>, Refusal> {
    let refs = &binding.host_refs;
    if refs.is_empty()
        || binding.host_zones.len() != refs.len()
        || refs.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(Refusal::new(
            words::INVALID_EVENT_TYPE,
            "the solver returned an invalid or competing selected-host binding",
        ));
    }
    Ok(refs.iter().map(|host| host_digest(host)).collect())
}

/// A cancel token or a move token, derived from the hold token the confirm presented.
fn revision_token(hold_token: &str, what: &str) -> String {
    let prefix = if what == "cancel" { "bkc_" } else { "bkm_" };
    format!(
        "{prefix}{}",
        Id::of(
            purposes::TOKEN,
            &[what.as_bytes(), b"/", hold_token.as_bytes()]
        )
        .to_hex()
    )
}

/// The wall times a press says for a slot must be the slot's own instants on the UTC wall: its first second, and
/// the first second after it.
fn slot_on_the_utc_wall(start: WallClock, end: WallClock, slot: Span) -> Result<(), Refusal> {
    let instant =
        |wall: WallClock| utc_wall_instant(wall.y, wall.mo, wall.d, wall.h, wall.mi, wall.s);
    if (instant(start), instant(end)) == (Some(slot.start), Some(slot.end)) {
        return Ok(());
    }
    Err(Refusal::new(
        words::INVALID_REQUEST,
        "the wall time said for the slot is not the slot's instants on the UTC wall",
    ))
}

fn no_such_booking() -> Refusal {
    Refusal::new(
        words::NO_SUCH_BOOKING,
        "no booking with that id opens for this press at the call's place",
    )
}
