//! THE MONEY PATH IS CLOSED UNTIL G58: every entry of this file answers `booking.deposit_not_offered` or finds
//! nothing BEFORE any operation of the port is called (`MONEY_PATH_OPEN`); what follows each closed door is kept
//! for the run that opens the path, and is unreached today.
//!
//! The deposit: the checkout, the settle job and the lease's expiry, through the port `booking.payment`.
//! PORTED FROM `crates/oneiron/src/booking/lifecycle/deposit.rs` and `deposit/settle.rs` @ fc850abbb26 (the rules;
//! the old private list of due work, its fence and its eight tries are the job's cadence and the row's state).
//!
//! The rules kept: nothing is "paid" before the port's answer proves it; an outcome that is not proved is LOOKED
//! UP at the next firing (`read`, `find_refunds`) and never asked again blindly; what goes back is never above
//! what the far side says came in less what it says went back; the terms frozen at checkout are the terms kept.

use super::{
    BookingBody, Call, MONEY_PATH_OPEN, deposit_not_offered, done, encode, hold_key, own_firing,
    read_row, refused, row, token_digest, unreadable,
};
use crate::deposit_moves::{
    DepositLedger, DepositState, HostCancelRefund, OwnerReturn, owner_return,
};
use crate::deposit_terms::DepositTerms;
use crate::forms::{
    CheckoutAsk, CheckoutOpened, DepositReturnAsk, DepositReturned, DepositRow, Filler, FillerRow,
    HoldRow, PaymentCapture, PaymentOpen, PaymentRef, PaymentRefund, PaymentSeen, PaymentState,
    RefundsFound,
};
use crate::hold_expiry::{CheckoutLeaseFacts, checkout_hold_expires_at, is_expired};
use crate::{jobs, keys, kinds, payment, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, BoundEnvelope, CoreCalls, PortAnswer, PortCall, armed_about,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// What a call of the filler gave: the far side's answer, or a hold of the filler's act.
pub(super) enum Filled<O> {
    Answered(O),
    Held(core_pack_api::HeldAct),
}

pub(super) fn filler_key() -> RowKey {
    RowKey::new(kinds::PAYMENT_FILLER, b"filler".to_vec())
}

/// The deposit of a checkout: under the page, by the session.
pub(super) fn checkout_key(page: Id, session: Id) -> RowKey {
    RowKey::new(
        kinds::DEPOSIT,
        [
            page.to_stored().as_slice(),
            b"/checkout/",
            session.to_stored().as_slice(),
        ]
        .concat(),
    )
}

/// The deposit of a booking: under the event.
pub(super) fn deposit_key(event: Id) -> RowKey {
    RowKey::new(
        kinds::DEPOSIT,
        [event.to_stored().as_slice(), b"/deposit"].concat(),
    )
}

/// The refund's own key at the far side: the payment and what had gone back before it. The same owed refund is
/// the same key at every try, so the far side takes it once.
fn refund_key(reference: Id, refunded_before: u64) -> Id {
    Id::of(
        purposes::REF,
        &[
            b"refund",
            reference.to_stored().as_slice(),
            &refunded_before.to_le_bytes(),
        ],
    )
}

fn not_paid(why: &str) -> Refusal {
    Refusal::new(words::DEPOSIT_NOT_PAID, why.to_owned())
}

/// The Gate normally returns the effective value, including the vault or default when
/// the event type has no override. A failed read is not permission to return money.
fn host_cancel_refund_for(
    cx: &ActContext,
    core: &dyn CoreCalls,
    event_type: Id,
) -> HostCancelRefund {
    let type_key = super::entity_key(event_type);
    let key = &keys::DEPOSIT_HOST_CANCEL_REFUND;
    match core.setting_at_row(key, &kinds::EVENT_TYPE, &type_key, None) {
        Ok(Value::Absent) => HostCancelRefund::from_setting(cx.settings.get(key)),
        Ok(value) => HostCancelRefund::from_setting(Some(&value)),
        Err(_) => HostCancelRefund::Manual,
    }
}

impl DepositRow {
    /// Freeze the terms and host policy together. A retry of the same payment keeps both.
    pub fn at_checkout(
        cx: &ActContext,
        core: &dyn CoreCalls,
        event_type: Id,
        open: &PaymentOpen,
        state: DepositState,
        terms: DepositTerms,
        standing: Option<Self>,
    ) -> Self {
        let (terms, host_cancel_refund) = match standing {
            Some(kept) => (kept.terms, kept.host_cancel_refund),
            None => (terms, host_cancel_refund_for(cx, core, event_type)),
        };
        Self {
            reference: open.reference,
            terms,
            state,
            lease_expires_at: open.expires_at,
            start_utc: 0,
            confirmed: false,
            refund_cap_minor: None,
            balance_after_refund: false,
            host_cancel_refund,
        }
    }
}

impl FillerRow {
    fn current(view: &dyn View) -> Option<Name> {
        view.get(&filler_key())
            .and_then(|row| row.read_in_form::<Self>().ok())
            .map(|row| row.pack)
    }

    /// Select the proposed filler without writing it or calling the payment port.
    /// The verb must pass the money interlock before requesting a selection.
    pub fn select(view: &dyn View, core: &dyn CoreCalls, args: &Filler) -> Result<Self, Refusal> {
        let person = core
            .memory()
            .writer()
            .is_some_and(|w| matches!(w.class, WriterClass::Human | WriterClass::Agent));
        if !person || core.called_by_a_body() || !core.grant_basis().is_granted() {
            return Err(not_paid(
                "naming the pack that moves a deposit's money requires a direct call with filler authority",
            ));
        }
        // Another pack knows none of the payments the first one holds: the filler does not change while a deposit
        // stands that the far side may still owe or be owed (anything but let go or given back).
        let stands = |state: DepositState| {
            !matches!(state, DepositState::Voided | DepositState::Refunded { .. })
        };
        let open = view
            .scan(&kinds::DEPOSIT, b"")
            .into_iter()
            .filter_map(|(_, row)| row.read_in_form::<DepositRow>().ok())
            .any(|deposit| stands(deposit.state));
        if open && Self::current(view).is_some_and(|named| named != args.pack) {
            return Err(Refusal::new(
                words::INVALID_REQUEST,
                "the pack that fills booking.payment does not change while a deposit stands open, captured or owed",
            ));
        }
        Ok(Self {
            pack: args.pack.clone(),
        })
    }
}

impl BookingBody {
    /// The pack selected to fill `booking.payment`.
    pub(super) fn filler(&self, call: &Call) -> Option<Name> {
        FillerRow::current(call.view)
    }

    /// One operation of the port, filled by the pack an Owner named, at `place` when the pack's own act names
    /// one. `bound`: the row the request's amount and currency are made from, at the version read.
    pub(super) fn fill<T: Serialize, O: DeserializeOwned>(
        &self,
        call: &Call,
        operation: Name,
        request: &T,
        place: Option<Place>,
        bound: Option<(RowKey, &Row)>,
    ) -> Result<Filled<O>, Refusal> {
        let filler = self.filler(call).ok_or_else(|| not_paid("no pack fills booking.payment in this vault: an Owner names one with booking.payment.filler.set"))?;
        let mut to = PortCall::new(payment::PORT, operation.clone()).filled_by(filler);
        if let Some(place) = place {
            to = to.at(place);
        }
        let envelope =
            bound.map(|(key, row)| BoundEnvelope::of_row(key, row.version(), call.cx.actor.id));
        match call
            .core
            .call_port(&to, &encode(request), envelope.as_ref())
        {
            PortAnswer::Answered(bytes) => postcard::from_bytes(&bytes)
                .map(Filled::Answered)
                .map_err(|_| unreadable(&format!("the answer of {operation}"))),
            PortAnswer::Held(held) => Ok(Filled::Held(held)),
            other => Err(other
                .answered()
                .err()
                .unwrap_or_else(|| not_paid(&format!("{operation} gave no answer")))),
        }
    }

    /// What the far side says of one payment, by one operation that answers [`PaymentSeen`]. `None`: no answer
    /// that is about THIS payment (the filler's act waits, or the answer names another reference: an act that runs
    /// again is handed the answer of the n-th call of its first run, whatever it asks now). No answer proves
    /// nothing and moves nothing.
    fn far_side<T: Serialize>(
        &self,
        call: &Call,
        operation: Name,
        request: &T,
        reference: Id,
        place: Option<Place>,
        bound: Option<(RowKey, &Row)>,
    ) -> Result<Option<PaymentSeen>, Refusal> {
        Ok(
            match self.fill::<_, PaymentSeen>(call, operation, request, place, bound)? {
                Filled::Answered(seen) if seen.reference == reference => Some(seen),
                _ => None,
            },
        )
    }

    /// `booking.payment.filler.set`: name the one pack that fills the port.
    pub(super) fn payment_filler_set(&self, call: &Call, args: Filler) -> Result<Answer, Refusal> {
        if !MONEY_PATH_OPEN {
            return Err(deposit_not_offered());
        }
        let selected = FillerRow::select(call.view, call.core, &args)?;
        let batch = Batch::new().put(row(call, filler_key(), kinds::PAYMENT_FILLER, &selected)?);
        Ok(done(&args, batch))
    }

    /// `booking.checkout.open`: opens the payment of the session's held slot at the far side and extends the hold
    /// to the lease's end. The same hold opens the same payment: its reference is made from the hold's token.
    pub(super) fn checkout_open(&self, call: &Call, ask: CheckoutAsk) -> Result<Answer, Refusal> {
        if !MONEY_PATH_OPEN {
            return Err(deposit_not_offered());
        }
        self.open_page(call, ask.page, &ask.page_token)?;
        let gone = || {
            Refusal::new(
                words::HOLD_GONE,
                "no live hold of this session answers this token",
            )
        };
        let hold_at = hold_key(ask.page, ask.session);
        let (_, hold) = read_row::<HoldRow>(call, &hold_at).ok_or_else(gone)?;
        if hold.token_digest != token_digest(&ask.hold_token)
            || hold.confirmed
            || is_expired(call.now(), hold.expires_at)
        {
            return Err(gone());
        }
        let type_key = super::entity_key(hold.event_type);
        let type_row = call.view.get(&type_key).ok_or_else(gone)?;
        let terms = self
            .event_type(call, hold.event_type)?
            .deposit
            .ok_or_else(|| {
                Refusal::new(
                    words::INVALID_REQUEST,
                    "the held event type asks no deposit",
                )
            })?;
        let now = call.now();
        let reference = Id::of(
            purposes::REF,
            &[b"payment", hold.token_digest.to_stored().as_slice()],
        );
        let key = checkout_key(ask.page, ask.session);
        // The lease of this hold's payment, once given, is not given again: opening the checkout again keeps its
        // end (a hold is not kept alive by opening its checkout over and over).
        let standing = read_row::<DepositRow>(call, &key)
            .map(|(_, kept)| kept)
            .filter(|kept| kept.reference == reference && !kept.confirmed);
        let lease_end = standing.as_ref().map_or_else(
            || now.saturating_add(self.int(call.cx, &keys::CHECKOUT_TTL_SECS)),
            |kept| kept.lease_expires_at,
        );
        let lease = CheckoutLeaseFacts {
            bound_to_this_session: true,
            expires_at: lease_end,
        };
        let expires_at =
            checkout_hold_expires_at(now, lease, self.int(call.cx, &keys::CHECKOUT_MAX_SECS))
                .map_err(refused)?;
        let open = PaymentOpen {
            reference,
            amount_minor: terms.amount_minor,
            currency: terms.currency.clone(),
            expires_at,
        };
        // The amount and the currency are the event type's: the fill is bound to its row at the version read.
        let seen: PaymentSeen = match self.fill::<_, PaymentSeen>(
            call,
            payment::OPEN,
            &open,
            None,
            Some((type_key, &type_row)),
        )? {
            Filled::Answered(seen) if seen.reference == reference => seen,
            Filled::Answered(_) => {
                return Err(not_paid("the far side answered about another payment"));
            }
            // The filler's act waits for an ask: nothing this body read changes by it, so this act waits on it.
            Filled::Held(held) => return Ok(Answer::waiting_on(held)),
        };
        let state = match seen.state {
            PaymentState::Open => DepositState::AwaitingAuthorization,
            PaymentState::Authorised => DepositState::Authorized,
            PaymentState::Failed => DepositState::AuthorizationFailed,
            _ => return Err(not_paid("the far side did not open the payment")),
        };
        let deposit = DepositRow::at_checkout(
            call.cx,
            call.core,
            hold.event_type,
            &open,
            state,
            terms,
            standing,
        );
        let batch = Batch::new()
            .put(row(call, key.clone(), kinds::DEPOSIT, &deposit)?)
            .put(row(
                call,
                hold_at,
                kinds::HOLD,
                &HoldRow { expires_at, ..hold },
            )?);
        let out = CheckoutOpened {
            reference,
            amount_minor: deposit.terms.amount_minor,
            currency: deposit.terms.currency,
            expires_at,
            state: seen.state,
        };
        Ok(done(&out, batch).arming(
            jobs::CHECKOUT_EXPIRE,
            key,
            Moment(expires_at.saturating_mul(1_000)),
        ))
    }

    /// The session's checkout, for a confirm: the far side must say NOW that exactly the frozen amount is
    /// authorised in the frozen currency. A deposit event type confirms on nothing less.
    pub(super) fn authorised_checkout(
        &self,
        call: &Call,
        page: Id,
        session: Id,
    ) -> Result<(RowKey, DepositRow), Refusal> {
        let key = checkout_key(page, session);
        let (_, deposit) = read_row::<DepositRow>(call, &key).ok_or_else(|| {
            not_paid("the event type asks a deposit: booking.checkout.open first")
        })?;
        if deposit.confirmed
            || !deposit.state.is_open()
            || is_expired(call.now(), deposit.lease_expires_at)
        {
            return Err(not_paid("the checkout's lease has ended"));
        }
        let seen = self
            .far_side(
                call,
                payment::READ,
                &PaymentRef {
                    reference: deposit.reference,
                },
                deposit.reference,
                None,
                None,
            )?
            .ok_or_else(|| not_paid("the payment's state is not at hand"))?;
        let authorised = seen.state == PaymentState::Authorised
            && seen.authorised_minor == deposit.terms.amount_minor
            && seen.currency == deposit.terms.currency;
        if authorised {
            Ok((key, deposit))
        } else {
            Err(not_paid("the deposit is not authorised at the far side"))
        }
    }

    /// The job `booking.checkout.expire`, armed for one checkout at its lease's end, also when it fires late: an
    /// authorisation that was not confirmed is let go. What the far side does not prove is tried again after
    /// `booking.deposit.retry_secs`.
    pub(super) fn checkout_expire(&self, call: &Call, input: &[u8]) -> Result<Answer, Refusal> {
        own_firing(call.cx)?;
        if !MONEY_PATH_OPEN {
            return Ok(done(&0u64, Batch::new()));
        }
        let key = armed_about(input)?;
        let Some(kept) = call.view.get(&key) else {
            return Ok(done(&0u64, Batch::new()));
        };
        let Ok(deposit) = kept.read_in_form::<DepositRow>() else {
            return Ok(done(&0u64, Batch::new()));
        };
        if deposit.confirmed || !deposit.state.is_open() {
            return Ok(done(&0u64, Batch::new()));
        }
        let state = self.let_go(call, &deposit, kept.place, (&key, &kept))?;
        let draft = Draft::in_form(
            key.clone(),
            kinds::DEPOSIT,
            kept.place,
            &DepositRow { state, ..deposit },
        )
        .map_err(|_| unreadable("a row of the pack"))?;
        let answer = done(&1u64, Batch::new().put(draft));
        if state == DepositState::Voided {
            return Ok(answer);
        }
        let again = call
            .now()
            .saturating_add(self.int(call.cx, &keys::DEPOSIT_RETRY_SECS))
            .saturating_mul(1_000);
        Ok(answer.arming(jobs::CHECKOUT_EXPIRE, key, Moment(again)))
    }

    /// Lets an authorisation go, looked up first: `Voided` only when the far side says so (or knows no payment, or
    /// refused it: nothing is held then); a payment the far side already captured is owed back whole.
    fn let_go(
        &self,
        call: &Call,
        deposit: &DepositRow,
        place: Place,
        bound: (&RowKey, &Row),
    ) -> Result<DepositState, Refusal> {
        let by = PaymentRef {
            reference: deposit.reference,
        };
        let Some(seen) = self.far_side(
            call,
            payment::READ,
            &by,
            deposit.reference,
            Some(place),
            None,
        )?
        else {
            return Ok(deposit.state);
        };
        Ok(match seen.state {
            PaymentState::Voided | PaymentState::NotThere | PaymentState::Failed => {
                DepositState::Voided
            }
            PaymentState::Captured => DepositState::RefundDue {
                amount_minor: seen.captured_minor,
            },
            PaymentState::Open | PaymentState::Authorised => match self.far_side(
                call,
                payment::VOID,
                &by,
                deposit.reference,
                Some(place),
                Some((bound.0.clone(), bound.1)),
            )? {
                Some(after) if after.state == PaymentState::Voided => DepositState::Voided,
                _ => {
                    if deposit.state.is_open() {
                        deposit.state
                    } else {
                        DepositState::VoidDue
                    }
                }
            },
            PaymentState::Unknown => {
                if deposit.state.is_open() {
                    deposit.state
                } else {
                    DepositState::VoidDue
                }
            }
        })
    }

    /// `booking.deposit.return`: the Owner gives a booking's deposit back whole, by the old rule `owner_return`
    /// (old `booking/lifecycle/owner_card/held_deposit.rs` and `lifecycle/deposit.rs`): a capture still due is let
    /// go; a captured amount is owed back whole; while a smaller refund is owed, the rest is owed once that refund
    /// is taken (it keeps its own key, so nothing in flight is asked again for another amount); after a smaller
    /// refund, the rest is owed at once; asked again, it moves nothing. What came in and what went back are what
    /// the far side says NOW, never the row alone. The money moves in the settle job, looked up first.
    pub(super) fn deposit_return(
        &self,
        call: &Call,
        ask: DepositReturnAsk,
    ) -> Result<Answer, Refusal> {
        if !MONEY_PATH_OPEN {
            return Err(deposit_not_offered());
        }
        let key = deposit_key(ask.booking);
        let (_, deposit) = read_row::<DepositRow>(call, &key).ok_or_else(|| {
            Refusal::new(
                words::NO_SUCH_BOOKING,
                "no deposit of that booking is shown at the call's place",
            )
        })?;
        // This pack's amounts are in all: `RefundDue` and `Refunded` count from the first refund on.
        let seen = match deposit.state {
            DepositState::RefundDue { .. } | DepositState::Refunded { .. } => {
                let by = PaymentRef {
                    reference: deposit.reference,
                };
                let seen = self
                    .far_side(call, payment::READ, &by, deposit.reference, None, None)?
                    .ok_or_else(|| {
                        Refusal::new(
                            words::PAYMENT_UNKNOWN,
                            "what came in is not at hand: ask again when the far side answers",
                        )
                    })?;
                if seen.state != PaymentState::Captured {
                    return Err(Refusal::new(
                        words::PAYMENT_UNKNOWN,
                        "the far side does not say the deposit came in",
                    ));
                }
                Some(seen)
            }
            _ => None,
        };
        let mut ledger = DepositLedger {
            state: deposit.state,
            captured_minor: seen.as_ref().map(|seen| seen.captured_minor),
            refunded_minor: 0,
            balance_owed_after_refund: deposit.balance_after_refund,
            refund_retry: 0,
            refund_ended_unpaid: None,
        };
        let moved = owner_return(&mut ledger);
        // Back to amounts in all: what the rule owes now, above what went back before it.
        let state = match ledger.state {
            DepositState::RefundDue { amount_minor } if ledger.state != deposit.state => {
                DepositState::RefundDue {
                    amount_minor: ledger.refunded_minor.saturating_add(amount_minor),
                }
            }
            state => state,
        };
        let out = DepositReturned {
            booking: ask.booking,
            moved,
            state,
        };
        if moved == OwnerReturn::Nothing {
            return Ok(done(&out, Batch::new()));
        }
        let returned = DepositRow {
            state,
            balance_after_refund: ledger.balance_owed_after_refund,
            ..deposit
        };
        Ok(done(
            &out,
            Batch::new().put(row(call, key, kinds::DEPOSIT, &returned)?),
        ))
    }

    /// The job `booking.deposit.settle`: does what is owed on each booking's deposit (a capture, a void, a
    /// refund), each looked up at the far side first.
    pub(super) fn deposit_settle(&self, call: &Call) -> Result<Answer, Refusal> {
        own_firing(call.cx)?;
        if !MONEY_PATH_OPEN {
            return Ok(done(&0u64, Batch::new()));
        }
        let mut batch = Batch::new();
        let mut settled: u64 = 0;
        for (key, kept) in call.view.scan(&kinds::DEPOSIT, b"") {
            if !key.ends_with(b"/deposit") {
                continue;
            }
            let Ok(deposit) = kept.read_in_form::<DepositRow>() else {
                continue;
            };
            let key = RowKey::new(kinds::DEPOSIT, key);
            let next = match deposit.state {
                DepositState::CaptureDue { amount_minor } => {
                    self.capture(call, &deposit, amount_minor, kept.place, (&key, &kept))?
                }
                DepositState::VoidDue => self.let_go(call, &deposit, kept.place, (&key, &kept))?,
                DepositState::RefundDue { amount_minor } => {
                    self.refund(call, &deposit, amount_minor, kept.place, (&key, &kept))?
                }
                _ => continue,
            };
            // A balance the Owner's return asked waits in its mark until the state moves: the refund's move owes it
            // (`refund`), and from then on the state says it.
            let balance_after_refund = deposit.balance_after_refund && next == deposit.state;
            if next != deposit.state || balance_after_refund != deposit.balance_after_refund {
                let draft = Draft::in_form(
                    key,
                    kinds::DEPOSIT,
                    kept.place,
                    &DepositRow {
                        state: next,
                        balance_after_refund,
                        ..deposit
                    },
                )
                .map_err(|_| unreadable("a row of the pack"))?;
                batch = batch.put(draft);
                settled += 1;
            }
        }
        Ok(done(&settled, batch))
    }

    /// A capture that is due: `Captured` only when the far side says so. Looked up first, so a capture whose
    /// answer was lost is found and not asked again.
    fn capture(
        &self,
        call: &Call,
        deposit: &DepositRow,
        amount_minor: u64,
        place: Place,
        bound: (&RowKey, &Row),
    ) -> Result<DepositState, Refusal> {
        let due = DepositState::CaptureDue { amount_minor };
        let by = PaymentRef {
            reference: deposit.reference,
        };
        let Some(seen) = self.far_side(
            call,
            payment::READ,
            &by,
            deposit.reference,
            Some(place),
            None,
        )?
        else {
            return Ok(due);
        };
        Ok(match seen.state {
            PaymentState::Captured => DepositState::Captured {
                amount_minor: seen.captured_minor,
            },
            // The authorisation is gone: nothing was paid and nothing can be.
            PaymentState::Voided | PaymentState::NotThere | PaymentState::Failed => {
                DepositState::Voided
            }
            PaymentState::Authorised => {
                let capture = PaymentCapture {
                    reference: deposit.reference,
                    amount_minor,
                    currency: deposit.terms.currency.clone(),
                };
                match self.far_side(
                    call,
                    payment::CAPTURE,
                    &capture,
                    deposit.reference,
                    Some(place),
                    Some((bound.0.clone(), bound.1)),
                )? {
                    Some(after) if after.state == PaymentState::Captured => {
                        DepositState::Captured {
                            amount_minor: after.captured_minor,
                        }
                    }
                    _ => due,
                }
            }
            PaymentState::Open | PaymentState::Unknown => due,
        })
    }

    /// A refund that is owed, `owed_minor` in all: what the far side already took back is looked up first
    /// (`find_refunds`), and only the rest is asked, under a key of its own, never above what came in less what
    /// went back. `Refunded` only when the far side says the money went.
    fn refund(
        &self,
        call: &Call,
        deposit: &DepositRow,
        owed_minor: u64,
        place: Place,
        bound: (&RowKey, &Row),
    ) -> Result<DepositState, Refusal> {
        let due = DepositState::RefundDue {
            amount_minor: owed_minor,
        };
        let by = PaymentRef {
            reference: deposit.reference,
        };
        let Some(seen) = self.far_side(
            call,
            payment::READ,
            &by,
            deposit.reference,
            Some(place),
            None,
        )?
        else {
            return Ok(due);
        };
        let Filled::Answered(found) =
            self.fill::<_, RefundsFound>(call, payment::FIND_REFUNDS, &by, Some(place), None)?
        else {
            return Ok(due);
        };
        if seen.state != PaymentState::Captured || found.reference != deposit.reference {
            return Ok(due);
        }
        let taken: u64 = found
            .refunds
            .iter()
            .filter(|refund| refund.taken)
            .map(|refund| refund.amount_minor)
            .fold(0, u64::saturating_add);
        let owed = owed_minor.min(seen.captured_minor);
        // Taken: refunded, unless the Owner's return asked the rest while this refund was owed; then all that came
        // in is owed from now on, asked at the next firing under the next key.
        let settled = |refunded: u64| {
            if deposit.balance_after_refund && refunded < seen.captured_minor {
                DepositState::RefundDue {
                    amount_minor: seen.captured_minor,
                }
            } else {
                DepositState::Refunded {
                    amount_minor: refunded,
                }
            }
        };
        if taken >= owed {
            return Ok(settled(taken));
        }
        let refund = PaymentRefund {
            reference: deposit.reference,
            refund: refund_key(deposit.reference, taken),
            amount_minor: owed - taken,
            currency: deposit.terms.currency.clone(),
        };
        Ok(
            match self.far_side(
                call,
                payment::REFUND,
                &refund,
                deposit.reference,
                Some(place),
                Some((bound.0.clone(), bound.1)),
            )? {
                Some(after)
                    if after.state == PaymentState::Captured && after.refunded_minor >= owed =>
                {
                    settled(after.refunded_minor)
                }
                _ => due,
            },
        )
    }
}
