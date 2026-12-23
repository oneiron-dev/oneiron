//! The compiled body: the owner's terms (`terms`), the moves of a booking (`moves`), and the parts they share:
//! the page and its token, the event type, the solve over `calendar.busy`, the pack's own rows.

mod deposit;
mod invite;
mod moves;
mod terms;

use crate::calendar_forms::{Busy, BusyQuery};
use crate::civil_time::{UTC, UtcWall};
use crate::constraint::InclusiveUtcWindow;
use crate::event_type::EventType;
use crate::forms::{
    BookingSeen, BookingState, CapShown, FullDayShown, HoldRow, PageStateRow, PageTerms, Pinned,
    SlotShown,
};
use crate::refusal::BookingRefusal;
use crate::solver::{
    BookingCapKind, MeetingCaps, RankedSlot, SolveRequest, SolveResult, count_bookings, plan_solve,
    solve_slots,
};
use crate::solver_stages::PREFERRED_RANK;
use crate::span::{Span, normalize, overlaps};
use crate::{PACK, calendar, declaration, jobs, keys, kinds, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, WriteContext};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    InnerCall, Pin, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The most pages of `calendar.busy` one solve reads for one host: a ceiling in code that keeps the act alive,
/// no policy; past it the solve is refused by this name.
const BUSY_PAGES_CEILING: usize = 256;
/// The most event types one page offers: a ceiling in code.
pub(crate) const PAGE_EVENT_TYPES_CEILING: usize = 1_024;

/// THE MONEY PATH IS CLOSED UNTIL G58 (money that comes in is not yet the core's to account for). While this is
/// `false`, an event type that asks a deposit is refused wherever it would be offered or pressed, the checkout,
/// the Owner's return and the naming of a filler answer `booking.deposit_not_offered`, and the two jobs of the
/// deposit find nothing: no operation of the port `booking.payment` is called. The deposit's code stays in the
/// tree behind it, unreached.
pub(crate) const MONEY_PATH_OPEN: bool = false;

pub(crate) fn deposit_not_offered() -> Refusal {
    Refusal::new(
        words::DEPOSIT_NOT_OFFERED,
        "an event type that asks a price or a deposit is not offered: the money path is closed until money that comes in is the core's to account for (G58)",
    )
}

/// A paid event type is not offered while the money path is closed.
pub(crate) fn offered_while_money_is_closed(terms: &EventType) -> Result<(), Refusal> {
    if terms.deposit.is_some() && !MONEY_PATH_OPEN {
        Err(deposit_not_offered())
    } else {
        Ok(())
    }
}

/// THE INVITATION IS CLOSED UNTIL MAIL'S DRAFT SOURCES ITS RECIPIENTS (the need MAIL-RECIPIENT-SOURCE; the word of
/// the close is `booking.invitation_not_offered`). The invitation hands the booker's address to mail's draft, and
/// mail's draft takes no source for a recipient: an erase of the event would leave the address in the draft. While
/// this is `false`, the confirm, the move, the cancel and the hearing arm no send, and the job
/// `booking.invite.send` finds nothing and calls nothing: no draft is made. A page that names a mail account is
/// refused at its put and at its publish with `booking.invitation_not_offered`; nothing is sent. The Grant asks
/// none of the invitation's powers and no verb declares its effects. The invitation's code stays in the tree
/// behind it, unreached.
pub(crate) const INVITATION_OPEN: bool = false;

/// Whether a booking that pins the mail account `from` is sent an invitation: never while the invitation is closed.
pub(crate) fn invitation_goes_from(from: Option<Id>) -> bool {
    INVITATION_OPEN && from.is_some()
}

/// The body of the booking pack.
pub struct BookingBody {
    declaration: Declaration,
}

/// One act's hands: the context, the view and the core's calls.
pub(crate) struct Call<'a> {
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

impl Call<'_> {
    /// The act's moment in UNIX seconds.
    pub fn now(&self) -> u64 {
        self.cx.at.0 / 1_000
    }

    /// The writer Memory proved for this act.
    pub fn writer(&self) -> Result<WriteContext, Refusal> {
        let writer = self.core.memory().writer().ok_or_else(|| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                "the act carries no writer Memory proved",
            )
        })?;
        Ok(WriteContext {
            writer,
            at: self.cx.at,
        })
    }
}

/// What one solve is asked.
pub(crate) struct SolveAsk<'a> {
    pub page: Id,
    pub event_type: Id,
    pub terms: &'a EventType,
    /// UNIX seconds, both ends inside.
    pub window: (u64, u64),
    pub visitor_zone: &'a str,
    pub duration_min: Option<u16>,
    /// The session whose own hold does not block it (a confirm never fails against itself).
    pub own_session: Option<Id>,
    /// The booking whose own row does not block it (a move of that booking).
    pub except_booking: Option<Id>,
    /// The span of the event this act's own put wrote before a hold: not busy for it (a confirm resumed after
    /// the yes to its held put asks only which hosts the slot binds).
    pub own_event: Option<Span>,
}

impl BookingBody {
    pub fn new() -> BookingBody {
        BookingBody {
            declaration: declaration(),
        }
    }

    pub(crate) fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }

    /// The verb's own form: the frame read as the verb's declaration says, then its `args`, in exactly its bytes.
    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        let (value, rest) = postcard::take_from_bytes::<T>(&frame.args)
            .map_err(|_| unreadable(&format!("the arguments of {verb}")))?;
        if rest.is_empty() {
            Ok(value)
        } else {
            Err(unreadable(&format!(
                "the arguments of {verb} (bytes after the form)"
            )))
        }
    }

    /// A whole-number Setting in force; a value that is absent, negative or no whole number reads as the key's
    /// default (a key's declaration cannot say a range).
    pub(crate) fn int(&self, cx: &ActContext, key: &Name) -> u64 {
        let decl = self
            .declaration
            .keys
            .iter()
            .find(|k| &k.name == key)
            .expect("a key this pack declares");
        let fits = |n: i64| u64::try_from(n).ok();
        cx.settings
            .get(key)
            .and_then(|v| v.as_int())
            .and_then(fits)
            .or_else(|| decl.default.as_int().and_then(fits))
            .unwrap_or(0)
    }

    /// The most lengths an event type may offer: no limit while the key is not set. A value that is no count admits
    /// none.
    pub(crate) fn max_lengths(&self, cx: &ActContext) -> usize {
        match cx.settings.get(&keys::EVENT_TYPE_MAX_LENGTHS) {
            None | Some(SettingValue::Absent) => usize::MAX,
            Some(set) => set
                .as_int()
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0),
        }
    }

    /// A switch in force.
    pub(crate) fn switch(&self, cx: &ActContext, key: &Name) -> bool {
        let decl = self
            .declaration
            .keys
            .iter()
            .find(|k| &k.name == key)
            .expect("a key this pack declares");
        cx.settings
            .get(key)
            .and_then(|v| v.as_bool())
            .or(decl.default.as_bool())
            .unwrap_or(false)
    }

    /// The page a visitor's press names, proved by its token: the page's row stands at the call's own place, it
    /// is published, and the token's digest is the one its row keeps. Every other case is ONE word,
    /// `booking.page_gone`: a press cannot tell a page that is not there from one it does not open.
    ///
    /// The page opens only as it was PUBLISHED: its own row must stand at the version the publish read (an edit of
    /// a published page needs a new publish, guarded as the first). The answer carries what the publish pinned,
    /// for the check of the offered event type ([`BookingBody::stands_as_pinned`]).
    pub(crate) fn open_page(
        &self,
        call: &Call,
        page: Id,
        token: &str,
    ) -> Result<(PageTerms, Vec<Pinned>), Refusal> {
        let gone = || Refusal::new(words::PAGE_GONE, "no published page opens for this press");
        let state = call
            .view
            .get(&page_state_key(page))
            .filter(|row| row.place == call.cx.place)
            .and_then(|row| row.read_in_form::<PageStateRow>().ok())
            .ok_or_else(gone)?;
        if !state.published
            || state.token_digest != Some(token_digest(token))
            || !self.stands_as_pinned(call, &state.pinned, page)
        {
            return Err(gone());
        }
        let terms = self.page_terms(call, page).ok_or_else(gone)?;
        Ok((terms, state.pinned))
    }

    /// Whether the Entity `id` (a page, an event type) stands at the version a publish pinned for it.
    pub(crate) fn stands_as_pinned(&self, call: &Call, pinned: &[Pinned], id: Id) -> bool {
        let now = call.view.get(&entity_key(id)).map(|row| row.version());
        pinned
            .iter()
            .find(|pin| pin.row == id)
            .is_some_and(|pin| now == Some(pin.version))
    }

    /// A page's terms, for a caller the view shows the page to at the call's place.
    pub(crate) fn page_terms(&self, call: &Call, page: Id) -> Option<PageTerms> {
        let row = call
            .view
            .get(&entity_key(page))
            .filter(|row| row.kind == kinds::PAGE && row.place == call.cx.place)?;
        let _ = row;
        let text = call
            .core
            .memory()
            .read_document(call.view, EntityId(page))?;
        serde_json::from_str(&text).ok()
    }

    /// An event type's terms, for a caller the view shows it to at the call's place.
    pub(crate) fn event_type(&self, call: &Call, event_type: Id) -> Result<EventType, Refusal> {
        let gone = || {
            Refusal::new(
                words::INVALID_EVENT_TYPE,
                "no event type with that id is shown at the call's place",
            )
        };
        call.view
            .get(&entity_key(event_type))
            .filter(|row| row.kind == kinds::EVENT_TYPE && row.place == call.cx.place)
            .ok_or_else(gone)?;
        let text = call
            .core
            .memory()
            .read_document(call.view, EntityId(event_type))
            .ok_or_else(gone)?;
        serde_json::from_str(&text).map_err(|_| gone())
    }

    /// The solver's eight steps over what stands now: each host's busy time as `calendar.busy` says it, the
    /// confirmed bookings of the pack's own rows, the live holds of the page.
    pub(crate) fn solve(&self, call: &Call, ask: &SolveAsk) -> Result<SolveResult, Refusal> {
        // Zone rules are `calendar`'s alone (BOOK-N1): the one wall this pack can convert is UTC's.
        if ask.visitor_zone != UTC || ask.terms.hosts.iter().any(|host| host.host_tz != UTC) {
            return Err(Refusal::new(
                words::ZONE_NOT_SERVED,
                "only hosts and visitors in the zone UTC are served until the contract shows civil time (BOOK-N1)",
            ));
        }
        let request = SolveRequest {
            event_type: ask.terms.key.clone(),
            window: InclusiveUtcWindow {
                start: ask.window.0,
                end: ask.window.1,
            },
            constraint: None,
            visitor_tz: ask.visitor_zone.to_owned(),
            duration_min: ask.duration_min,
        };
        let now = call.now();
        let max_lengths = self.max_lengths(call.cx);
        let Some(plan) = plan_solve(
            ask.terms,
            &request,
            now,
            None,
            MeetingCaps::Bind,
            max_lengths,
            &UtcWall,
        )
        .map_err(refused)?
        else {
            return Ok(SolveResult {
                slots: Vec::new(),
                flex_used: false,
                host_bindings: Vec::new(),
                full_days: Vec::new(),
            });
        };
        let bookings: Vec<BookingSeen> = self
            .confirmed_bookings(call)
            .into_iter()
            .filter(|booking| Some(booking.booking) != ask.except_booking)
            .collect();
        let place_busy = self.busy(call, plan.busy_read_span)?;
        let place_busy = match ask.own_event {
            Some(own) => crate::span::subtract(place_busy, vec![own]),
            None => place_busy,
        };
        let mut busy_by_host = Vec::with_capacity(plan.event_type.hosts.len());
        for host in &plan.event_type.hosts {
            let mut busy = place_busy.clone();
            let digest = host_digest(&host.host_ref);
            busy.extend(
                bookings
                    .iter()
                    .filter(|b| b.hosts.contains(&digest))
                    .map(|b| Span {
                        start: b.start_utc,
                        end: b.end_utc,
                    }),
            );
            normalize(&mut busy);
            busy_by_host.push((host.host_ref.clone(), busy));
        }
        let counts = match plan.count_read_span {
            Some(span) => {
                let starts: Vec<u64> = bookings
                    .iter()
                    .filter(|b| {
                        b.event_type == ask.event_type
                            && b.start_utc >= span.start
                            && b.start_utc < span.end
                    })
                    .map(|b| b.start_utc)
                    .collect();
                count_bookings(&starts, plan.extent, ask.visitor_zone, &UtcWall).map_err(refused)?
            }
            None => Default::default(),
        };
        // A confirm resumed after the yes to its held put holds the slot by its own event: no session's hold (one
        // taken while the Owner decided, after this confirm's hold lapsed) refuses it after the put ran.
        let holds = if ask.own_event.is_some() {
            Vec::new()
        } else {
            self.live_holds(call, ask.page, plan.extent, now, ask.own_session)
        };
        solve_slots(
            &plan,
            &request,
            now,
            &busy_by_host,
            &counts,
            &holds,
            &UtcWall,
        )
        .map_err(refused)
    }

    /// The busy time over `span`, as `calendar.busy` answers it at the call's place, page by page: EVERY event at
    /// the place. A host's calendar refs do not narrow the read in this version: a host is busy whenever any event
    /// at the page's place is (the safe side: no ref ever frees time).
    fn busy(&self, call: &Call, span: Span) -> Result<Vec<Span>, Refusal> {
        let mut query = BusyQuery {
            from_utc: span.start,
            to_utc: span.end.saturating_sub(1),
            zone: UTC.to_owned(),
            accounts: Vec::new(),
            cursor: None,
        };
        let mut spans = Vec::new();
        for _ in 0..BUSY_PAGES_CEILING {
            let answer = match call.core.call_verb(
                &calendar::BUSY,
                &ActInput {
                    args: encode(&query),
                    ..ActInput::default()
                }
                .encode(),
            ) {
                InnerCall::Done(bytes) => postcard::from_bytes::<Busy>(&bytes)
                    .map_err(|_| calendar_no_answer("the answer of calendar.busy does not read"))?,
                InnerCall::Refused(refusal) => {
                    return Err(calendar_no_answer(&format!(
                        "calendar.busy was refused: {}",
                        refusal.word
                    )));
                }
                InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
                    return Err(calendar_no_answer("calendar.busy gave no answer"));
                }
            };
            // The last busy second is inside the span: the half-open end is one past it.
            spans.extend(answer.spans.iter().map(|busy| Span {
                start: busy.start.utc,
                end: busy.end.utc.saturating_add(1),
            }));
            match answer.next {
                Some(next) => query.cursor = Some(next),
                None => return Ok(spans),
            }
        }
        Err(calendar_no_answer(
            "calendar.busy answered more pages than the ceiling of 256 for one host",
        ))
    }

    /// Every confirmed booking the pack's own rows hold at the call's place.
    pub(crate) fn confirmed_bookings(&self, call: &Call) -> Vec<BookingSeen> {
        call.view
            .scan(&kinds::BOOKING, b"")
            .into_iter()
            .filter(|(_, row)| row.place == call.cx.place)
            .filter_map(|(_, row)| row.read_in_form::<BookingSeen>().ok())
            .filter(|booking| booking.state == BookingState::Confirmed)
            .collect()
    }

    /// The unexpired holds on `page` that overlap `extent`, but the session's own (old `solver/hold_source.rs`:
    /// "the session that is confirming its own hold sees the slot it already reserved"). A hold that became a
    /// booking holds no slot: the event is in `calendar`.
    fn live_holds(
        &self,
        call: &Call,
        page: Id,
        extent: Span,
        now: u64,
        own_session: Option<Id>,
    ) -> Vec<Span> {
        let own = own_session.map(|session| hold_key(page, session));
        call.view
            .scan(&kinds::HOLD, &hold_prefix(page))
            .into_iter()
            .filter(|(key, row)| {
                row.place == call.cx.place && own.as_ref().is_none_or(|own| &own.key != key)
            })
            .filter_map(|(_, row)| row.read_in_form::<HoldRow>().ok())
            .filter(|hold| !hold.confirmed && !crate::hold_expiry::is_expired(now, hold.expires_at))
            .map(|hold| Span {
                start: hold.start_utc,
                end: hold.end_utc,
            })
            .filter(|span| overlaps(*span, extent))
            .collect()
    }
}

impl Default for BookingBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for BookingBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        use core_pack_api::rows::memory::WriterClass;
        if name == &verbs::PAYMENT_FILLER_SET {
            let _: crate::forms::Filler = self.args(name, cx, input)?;
            if !MONEY_PATH_OPEN {
                return Err(Refusal::new(
                    words::DEPOSIT_NOT_OFFERED,
                    "booking deposits are not offered in this version",
                ));
            }
            let person = pick
                .writer()
                .is_some_and(|w| matches!(w.class, WriterClass::Human | WriterClass::Agent));
            if !person || pick.called_by_a_body() {
                return Err(Refusal::new(
                    words::DEPOSIT_NOT_PAID,
                    "naming the pack that moves a deposit's money requires a direct call with filler authority",
                ));
            }
            return Ok(PowerRequirement::act_power());
        }
        if name == &verbs::RESCHEDULE {
            let args: crate::forms::MoveAsk = self.args(name, cx, input)?;
            let key = booking_key(args.booking);
            let Some(row) = view.get(&key).filter(|r| r.place.is_inside(&cx.place)) else {
                return Err(moves::no_such_booking());
            };
            let bound = vec![(key, row.version())];
            if args.token.is_some() {
                return Ok(PowerRequirement::ordinary_bound(bound));
            }
            let person = pick
                .writer()
                .is_some_and(|w| matches!(w.class, WriterClass::Human | WriterClass::Agent));
            if pick.called_by_a_body() || !person {
                return Err(moves::no_such_booking());
            }
            return Ok(PowerRequirement::act_power_bound(bound));
        }
        if name == &verbs::CANCEL {
            let args: crate::forms::CancelAsk = self.args(name, cx, input)?;
            let key = booking_key(args.booking);
            let Some(row) = view.get(&key).filter(|r| r.place.is_inside(&cx.place)) else {
                return Err(moves::no_such_booking());
            };
            let bound = vec![(key, row.version())];
            if args.token.is_some() {
                return Ok(PowerRequirement::ordinary_bound(bound));
            }
            let person = pick
                .writer()
                .is_some_and(|w| matches!(w.class, WriterClass::Human | WriterClass::Agent));
            if pick.called_by_a_body() || !person {
                return Err(moves::no_such_booking());
            }
            return Ok(PowerRequirement::act_power_bound(bound));
        }
        Ok(PowerRequirement::ordinary())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let call = Call { cx, view, core };
        match name {
            n if n == &verbs::SLOTS => self.slots(&call, self.args(n, cx, input)?),
            n if n == &verbs::BOOKING_READ => self.booking_read(&call, self.args(n, cx, input)?),
            n if n == &verbs::HOLD => self.hold(&call, self.args(n, cx, input)?),
            n if n == &verbs::CONFIRM => self.confirm(&call, self.args(n, cx, input)?),
            n if n == &verbs::RESCHEDULE => self.reschedule(&call, self.args(n, cx, input)?),
            n if n == &verbs::CANCEL => self.cancel(&call, self.args(n, cx, input)?),
            n if n == &verbs::EVENT_TYPE_PUT => {
                self.event_type_put(&call, self.args(n, cx, input)?)
            }
            n if n == &verbs::PAGE_PUT => self.page_put(&call, self.args(n, cx, input)?),
            n if n == &verbs::PAGE_PUBLISH => self.page_publish(&call, self.args(n, cx, input)?),
            n if n == &verbs::PAGE_UNPUBLISH => {
                self.page_unpublish(&call, self.args(n, cx, input)?)
            }
            n if n == &verbs::PAYMENT_FILLER_SET => {
                self.payment_filler_set(&call, self.args(n, cx, input)?)
            }
            n if n == &verbs::CHECKOUT_OPEN => self.checkout_open(&call, self.args(n, cx, input)?),
            n if n == &verbs::DEPOSIT_RETURN => {
                self.deposit_return(&call, self.args(n, cx, input)?)
            }
            n if n == &jobs::CHECKOUT_EXPIRE => self.checkout_expire(&call, input),
            n if n == &jobs::DEPOSIT_SETTLE => self.deposit_settle(&call),
            n if n == &jobs::INVITE_SEND => self.invite_send(&call, input),
            n if n == &jobs::HOLD_SWEEP => self.hold_sweep(&call),
            n if n == &jobs::HEARD => self.heard(&call, input),
            other => Err(no_such_entry(other)),
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }

    /// Whether the frame's arguments read as the verb's own form, in exactly their bytes: a frame the pack cannot
    /// read is refused before an act is held (a publish by anyone but an Owner asks first).
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        fn reads<T: DeserializeOwned>(args: &[u8]) -> bool {
            postcard::take_from_bytes::<T>(args).is_ok_and(|(_, rest)| rest.is_empty())
        }
        let Ok(frame) = postcard::from_bytes::<ActInput>(input) else {
            return false;
        };
        match verb {
            n if n == &verbs::SLOTS => reads::<crate::forms::SlotsQuery>(&frame.args),
            n if n == &verbs::BOOKING_READ => reads::<crate::forms::BookingRef>(&frame.args),
            n if n == &verbs::HOLD => reads::<crate::forms::HoldAsk>(&frame.args),
            n if n == &verbs::CONFIRM => reads::<crate::forms::ConfirmAsk>(&frame.args),
            n if n == &verbs::RESCHEDULE => reads::<crate::forms::MoveAsk>(&frame.args),
            n if n == &verbs::CANCEL => reads::<crate::forms::CancelAsk>(&frame.args),
            n if n == &verbs::EVENT_TYPE_PUT => reads::<crate::forms::EventTypePut>(&frame.args),
            n if n == &verbs::PAGE_PUT => reads::<crate::forms::PagePut>(&frame.args),
            n if n == &verbs::PAGE_PUBLISH || n == &verbs::PAGE_UNPUBLISH => {
                reads::<crate::forms::PageRef>(&frame.args)
            }
            n if n == &verbs::PAYMENT_FILLER_SET => reads::<crate::forms::Filler>(&frame.args),
            n if n == &verbs::CHECKOUT_OPEN => reads::<crate::forms::CheckoutAsk>(&frame.args),
            n if n == &verbs::DEPOSIT_RETURN => {
                reads::<crate::forms::DepositReturnAsk>(&frame.args)
            }
            // The core's own frames (a firing, a try, a stretch of heard changes) are read by their entries.
            _ => true,
        }
    }
}

/// What a visitor is shown of the solver's slots: two instants and whether the slot lies in preferred hours.
pub(crate) fn shown(slots: &[RankedSlot]) -> Vec<SlotShown> {
    slots
        .iter()
        .map(|slot| SlotShown {
            start_utc: slot.start_utc,
            end_utc: slot.end_utc,
            preferred: slot.rank >= PREFERRED_RANK,
        })
        .collect()
}

pub(crate) fn full_days_shown(result: &SolveResult) -> Vec<FullDayShown> {
    let cap = |kind| match kind {
        BookingCapKind::Daily => CapShown::Daily,
        BookingCapKind::Weekly => CapShown::Weekly,
    };
    result
        .full_days
        .iter()
        .map(|day| FullDayShown {
            day: day.day,
            cap: cap(day.cap),
        })
        .collect()
}

/// The digest a row keeps of a token: the row never keeps the token.
pub(crate) fn token_digest(token: &str) -> Id {
    Id::of(purposes::TOKEN, &[token.as_bytes()])
}

/// The digest of a host's key: a booking's row names its hosts by it, so no name stands in the row.
pub(crate) fn host_digest(host_ref: &str) -> Id {
    Id::of(purposes::REF, &[b"host", host_ref.as_bytes()])
}

pub(crate) fn entity_key(id: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, id)
}

/// A row of the pack's own table that goes with an entity: the entity's stored id, then a part that begins `/`.
fn under(kind: Name, entity: Id, part: &[u8]) -> RowKey {
    RowKey::new(kind, [entity.to_stored().as_slice(), part].concat())
}

pub(crate) fn page_state_key(page: Id) -> RowKey {
    under(kinds::PAGE_STATE, page, b"/published")
}

fn hold_prefix(page: Id) -> Vec<u8> {
    [page.to_stored().as_slice(), b"/hold/"].concat()
}

pub(crate) fn hold_key(page: Id, session: Id) -> RowKey {
    RowKey::new(
        kinds::HOLD,
        [hold_prefix(page).as_slice(), session.to_stored().as_slice()].concat(),
    )
}

pub(crate) fn booking_key(event: Id) -> RowKey {
    under(kinds::BOOKING, event, b"/booking")
}

pub(crate) fn token_key(event: Id, what: &str) -> RowKey {
    under(kinds::TOKEN, event, format!("/token/{what}").as_bytes())
}

/// A row of the pack's own table in the stored form by name, at the call's place.
pub(crate) fn row<T: Serialize>(
    call: &Call,
    key: RowKey,
    kind: Name,
    value: &T,
) -> Result<Draft, Refusal> {
    Draft::in_form(key, kind, call.cx.place, value).map_err(|_| unreadable("a row of the pack"))
}

pub(crate) fn read_row<T: Serialize + DeserializeOwned>(
    call: &Call,
    key: &RowKey,
) -> Option<(Row, T)> {
    let row = call
        .view
        .get(key)
        .filter(|row| row.place == call.cx.place)?;
    let value = row.read_in_form::<T>().ok()?;
    Some((row, value))
}

/// A job's verb is the pack's own firing alone.
pub(crate) fn own_firing(cx: &ActContext) -> Result<(), Refusal> {
    if cx.is_own_act_of(&PACK) {
        return Ok(());
    }
    Err(Refusal::new(
        words::JOB_ONLY,
        "only the pack's own firing runs this job",
    ))
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of this pack encodes")
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: encode(output),
        batch,
        ..Answer::default()
    }
}

/// A pure rule's refusal as the pack's word: whose input was wrong picks the word (old `BookingError`).
pub(crate) fn refused(refusal: BookingRefusal) -> Refusal {
    let word = match &refusal {
        BookingRefusal::InvalidConfig(_) => words::INVALID_EVENT_TYPE,
        _ => words::INVALID_REQUEST,
    };
    Refusal::new(word, refusal.to_string())
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::INPUT_UNREADABLE,
        format!("{what} do not read as the form"),
    )
}

pub(crate) fn calendar_no_answer(what: &str) -> Refusal {
    Refusal::new(words::CALENDAR_NO_ANSWER, what.to_owned())
}

pub(crate) fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("the booking pack has no verb, job or hook {name}"),
    )
}
