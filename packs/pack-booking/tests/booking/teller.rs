//! The test filler of the port `booking.payment`: a pack that answers as a payment provider does, with its ledger
//! in rows of its own so that every move is COUNTED AT THE FAR SIDE.
//!
//! Shaped on the old payment wire (`crates/oneiron-server/src/booking_deposit/stripe.rs` and `stripe/refund.rs` of
//! the old repository): one payment per deposit, opened for a manual capture under the caller's idempotency key
//! (the same key opens nothing twice); `authorised` is the old `amount_capturable`, `captured` the old
//! `amount_received`; a capture of an authorised payment succeeds once; a captured payment cannot be let go; a
//! refund is found again by its own key before a new one is made, counts once the provider says it succeeded, and
//! is refused above what was captured less what went back. A provider can also TAKE a refund and lose its answer:
//! `teller.mood.set` makes the next refunds answer `Unknown` while the money moves.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_booking::forms::names as form;
use pack_booking::forms::{PaymentCapture, PaymentOpen, PaymentRef, PaymentRefund, PaymentSeen, PaymentState, RefundSeen, RefundsFound};
use pack_booking::payment;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

pub const PACK: Name = Name::new("teller");
pub const PAYMENT: Name = Name::new("teller.payment");
pub const MOOD: Name = Name::new("teller.mood");
const ROWS: Name = Name::new("teller.rows");
const OPEN: Name = Name::new("teller.open");
const READ: Name = Name::new("teller.read");
const CAPTURE: Name = Name::new("teller.capture");
const VOID: Name = Name::new("teller.void");
const REFUND: Name = Name::new("teller.refund");
const FIND_REFUNDS: Name = Name::new("teller.find_refunds");
/// The far side's own act: the visitor authorises the open payment.
pub const AUTHORISE: Name = Name::new("teller.authorise");
/// The next `n` refunds are taken and answered `Unknown`.
pub const MOOD_SET: Name = Name::new("teller.mood.set");
/// The ledger of one payment, as the far side counts it.
pub const LEDGER: Name = Name::new("teller.ledger");
const UNREADABLE: Name = Name::new("teller.unreadable");

/// One payment at the far side, with the count of every call and of every move that happened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    pub amount_minor: u64,
    pub currency: String,
    pub state: PaymentState,
    pub captured_minor: u64,
    pub refunds: Vec<(Id, u64)>,
    pub open_calls: u32,
    pub capture_calls: u32,
    pub captures: u32,
    pub void_calls: u32,
    pub refund_calls: u32,
}

impl Ledger {
    fn refunded(&self) -> u64 {
        self.refunds.iter().map(|(_, amount)| amount).sum()
    }

    fn seen(&self, reference: Id) -> PaymentSeen {
        let authorised_minor = if self.state == PaymentState::Authorised { self.amount_minor } else { 0 };
        PaymentSeen { reference, state: self.state, authorised_minor, captured_minor: self.captured_minor, refunded_minor: self.refunded(), currency: self.currency.clone() }
    }
}

pub struct Teller {
    declaration: Declaration,
    /// Every call of this body, whatever the operation: the count a door of the close reads.
    calls: Arc<AtomicU32>,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(PAYMENT, PAYMENT, Shape::Table), KindDecl::new(MOOD, MOOD, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let write = |name: Name, input: Name, output: Name| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.verbs = vec![
        write(OPEN, form::PAYMENT_OPEN, form::PAYMENT_SEEN).filling(payment::PORT, payment::OPEN),
        VerbDecl::read(READ, form::PAYMENT_REF, form::PAYMENT_SEEN).filling(payment::PORT, payment::READ),
        write(CAPTURE, form::PAYMENT_CAPTURE, form::PAYMENT_SEEN).filling(payment::PORT, payment::CAPTURE),
        write(VOID, form::PAYMENT_REF, form::PAYMENT_SEEN).filling(payment::PORT, payment::VOID),
        write(REFUND, form::PAYMENT_REFUND, form::PAYMENT_SEEN).filling(payment::PORT, payment::REFUND),
        VerbDecl::read(FIND_REFUNDS, form::PAYMENT_REF, form::REFUNDS_FOUND).filling(payment::PORT, payment::FIND_REFUNDS),
        write(AUTHORISE, form::PAYMENT_REF, form::PAYMENT_SEEN),
        write(MOOD_SET, Name::new("teller.form.count"), Name::new("teller.form.count")),
        VerbDecl::read(LEDGER, form::PAYMENT_REF, Name::new("teller.form.ledger")),
    ];
    d.ports_filled = vec![payment::PORT];
    d.grant_asked.powers = [OPEN, READ, CAPTURE, VOID, REFUND, FIND_REFUNDS].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d
}

pub fn body(calls: Arc<AtomicU32>) -> Teller {
    Teller { declaration: declaration(), calls }
}

fn key_of(reference: Id) -> RowKey {
    RowKey::new(PAYMENT, reference.to_stored().to_vec())
}

fn read<T: for<'a> Deserialize<'a>>(input: &[u8]) -> Result<T, Refusal> {
    let unreadable = || Refusal::new(UNREADABLE, "the request does not read as the port's form");
    let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
    postcard::from_bytes(&args).map_err(|_| unreadable())
}

fn answer<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

impl CompiledBody for Teller {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let ledger = |reference: Id| view.get(&key_of(reference)).and_then(|row| row.read::<Ledger>());
        let put = |reference: Id, ledger: &Ledger| Batch::new().put(Draft::of(key_of(reference), PAYMENT, cx.place, ledger));
        let not_there = |reference: Id| PaymentSeen { reference, state: PaymentState::NotThere, authorised_minor: 0, captured_minor: 0, refunded_minor: 0, currency: String::new() };
        if name == &MOOD_SET {
            let unknown_refunds: u32 = read(input)?;
            return answer(&unknown_refunds, Batch::new().put(Draft::of(RowKey::new(MOOD, b"mood".to_vec()), MOOD, cx.place, &unknown_refunds)));
        }
        if name == &OPEN {
            let open: PaymentOpen = read(input)?;
            // The idempotency key: the same reference opens nothing twice.
            let mut kept = ledger(open.reference).unwrap_or(Ledger { amount_minor: open.amount_minor, currency: open.currency, state: PaymentState::Open, captured_minor: 0, refunds: Vec::new(), open_calls: 0, capture_calls: 0, captures: 0, void_calls: 0, refund_calls: 0 });
            kept.open_calls += 1;
            return answer(&kept.seen(open.reference), put(open.reference, &kept));
        }
        if name == &CAPTURE {
            let capture: PaymentCapture = read(input)?;
            let Some(mut kept) = ledger(capture.reference) else { return answer(&not_there(capture.reference), Batch::new()) };
            kept.capture_calls += 1;
            if kept.state == PaymentState::Authorised && capture.amount_minor <= kept.amount_minor && capture.currency == kept.currency {
                kept.state = PaymentState::Captured;
                kept.captured_minor = capture.amount_minor;
                kept.captures += 1;
            }
            return answer(&kept.seen(capture.reference), put(capture.reference, &kept));
        }
        if name == &REFUND {
            let refund: PaymentRefund = read(input)?;
            let Some(mut kept) = ledger(refund.reference) else { return answer(&not_there(refund.reference), Batch::new()) };
            kept.refund_calls += 1;
            let known = kept.refunds.iter().any(|(id, _)| id == &refund.refund);
            let room = kept.captured_minor.saturating_sub(kept.refunded());
            let mut batch = Batch::new();
            let mut lost = false;
            if kept.state == PaymentState::Captured && !known && refund.amount_minor > 0 && refund.amount_minor <= room && refund.currency == kept.currency {
                kept.refunds.push((refund.refund, refund.amount_minor));
                let mood = RowKey::new(MOOD, b"mood".to_vec());
                let unknown_refunds = view.get(&mood).and_then(|row| row.read::<u32>()).unwrap_or(0);
                if unknown_refunds > 0 {
                    lost = true;
                    batch = batch.put(Draft::of(mood, MOOD, cx.place, &(unknown_refunds - 1)));
                }
            }
            let mut seen = kept.seen(refund.reference);
            if lost {
                // The money moved; the answer says the provider cannot tell.
                seen = PaymentSeen { state: PaymentState::Unknown, refunded_minor: 0, ..seen };
            }
            return answer(&seen, batch.and(put(refund.reference, &kept)));
        }
        let by: PaymentRef = read(input)?;
        let Some(mut kept) = ledger(by.reference) else {
            return if name == &FIND_REFUNDS { answer(&RefundsFound { reference: by.reference, refunds: Vec::new() }, Batch::new()) } else { answer(&not_there(by.reference), Batch::new()) };
        };
        match name {
            n if n == &READ => answer(&kept.seen(by.reference), Batch::new()),
            n if n == &LEDGER => answer(&kept, Batch::new()),
            n if n == &FIND_REFUNDS => answer(&RefundsFound { reference: by.reference, refunds: kept.refunds.iter().map(|(refund, amount_minor)| RefundSeen { refund: *refund, amount_minor: *amount_minor, taken: true }).collect() }, Batch::new()),
            n if n == &AUTHORISE => {
                if kept.state == PaymentState::Open {
                    kept.state = PaymentState::Authorised;
                }
                answer(&kept.seen(by.reference), put(by.reference, &kept))
            }
            n if n == &VOID => {
                kept.void_calls += 1;
                // A captured payment cannot be let go.
                if matches!(kept.state, PaymentState::Open | PaymentState::Authorised) {
                    kept.state = PaymentState::Voided;
                }
                answer(&kept.seen(by.reference), put(by.reference, &kept))
            }
            other => Err(Refusal::new(UNREADABLE, format!("the teller has no entry {other}"))),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(UNREADABLE, format!("the teller has no hook {hook}")))
    }
}
