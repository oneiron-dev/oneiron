//! The host's move and cancel of a booking, and the choice of the pack that takes the deposits, are the Owner's and
//! a person's he opens them to; a visitor's link needs no opening, and an opening lifts none of the pack's limits.

#[allow(dead_code)]
#[rustfmt::skip]
#[path = "booking/arrange.rs"]
mod arrange;

use arrange::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach, owner_open_key, powers};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::{ActInput, Answer, CompiledBody};
use pack_booking::deposit_moves::{DepositState, HostCancelRefund};
use pack_booking::deposit_terms::{DepositRefundRule, DepositTerms};
use pack_booking::forms::*;
use pack_booking::{calendar, declaration, kinds, verbs, words};
use pack_calendar::forms::{EventPut, EventPutOutput, EventRef, EventSeen, TimeKindSaid};
use proofs_host::openings::{Openings, overlaid, plain};
use proofs_host::{Vault, decode, done, refused, setting_key_power};

const AMOUNT: u64 = 4000;

/// The start of the `n`-th hour the host works, from tomorrow on.
fn slot(n: u32) -> u64 {
    DAY + u64::from(n / 8) * DAY + u64::from(9 + n % 8) * HOUR
}

fn under(event: Id, table: Name, part: &[u8]) -> RowKey {
    RowKey::new(table, [event.to_stored().as_slice(), part].concat())
}

/// Test wrapper enabling `booking.payment.filler.set` selection alongside the overlaid deposit body.
struct DepositBody<B>(B);

impl<B: CompiledBody> CompiledBody for DepositBody<B> {
    fn pin(&self) -> core_pack_api::Pin {
        self.0.pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &core_pack_api::ActContext,
        view: &dyn core_pack_api::rows::store::View,
        input: &[u8],
        core: &dyn core_pack_api::CoreCalls,
    ) -> Result<Answer, Refusal> {
        self.0.call(name, cx, view, input, core)
    }
    fn select_power(
        &self,
        name: &Name,
        cx: &core_pack_api::ActContext,
        view: &dyn core_pack_api::rows::store::View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        if name == &verbs::PAYMENT_FILLER_SET {
            return Ok(core_pack_api::PowerRequirement::act_power());
        }
        self.0.select_power(name, cx, view, input, pick)
    }
    fn hook(
        &self,
        name: &Name,
        cx: &core_pack_api::ActContext,
        view: &dyn core_pack_api::rows::store::View,
        point: &core_pack_api::HookPoint,
    ) -> Result<Vec<core_pack_api::HookOutcome>, Refusal> {
        self.0.hook(name, cx, view, point)
    }
    fn reads_input(&self, name: &Name, input: &[u8]) -> bool {
        self.0.reads_input(name, input)
    }
}

/// The pack with its money path open as far as this test needs it: a filler can be selected, and each confirmed
/// booking has a captured deposit that a visitor who cancels gets a quarter of.
fn with_deposits() -> impl CompiledBody + Send + Sync + 'static {
    let body = pack_booking::body();
    DepositBody(overlaid(
        &declaration(),
        body,
        |body, name, cx, view, input, core| {
            let frame = || decode::<ActInput>(input).args;
            if name == &verbs::PAYMENT_FILLER_SET {
                let selected = match FillerRow::select(view, core, &decode(&frame())) {
                    Ok(row) => row,
                    Err(refusal) => return Some(Err::<Answer, Refusal>(refusal)),
                };
                let key = RowKey::new(kinds::PAYMENT_FILLER, b"filler");
                let row = Draft::in_form(key, kinds::PAYMENT_FILLER, cx.place, &selected).unwrap();
                return Some(Ok(Answer {
                    output: frame(),
                    batch: Batch::new().put(row),
                    ..Answer::default()
                }));
            }
            if name != &verbs::CONFIRM {
                return None;
            }
            let mut answer = match body.call(name, cx, view, input, core) {
                Ok(answer) => answer,
                refused => return Some(refused),
            };
            let ask: ConfirmAsk = decode(&frame());
            let event = decode::<Confirmed>(&answer.output).booking.unwrap();
            let deposit = DepositRow {
                reference: ask.session,
                terms: DepositTerms {
                    amount_minor: AMOUNT,
                    currency: "eur".into(),
                    refund: DepositRefundRule {
                        full_refund_notice_secs: 365 * DAY,
                        late_cancel_refund_percent: 25,
                    },
                },
                state: DepositState::Captured {
                    amount_minor: AMOUNT,
                },
                lease_expires_at: 0,
                start_utc: DAY,
                confirmed: true,
                refund_cap_minor: None,
                balance_after_refund: false,
                host_cancel_refund: HostCancelRefund::Full,
            };
            let key = under(event, kinds::DEPOSIT, b"/deposit");
            let row = Draft::in_form(key, kinds::DEPOSIT, cx.place, &deposit).unwrap();
            answer.batch = answer.batch.put(row);
            Some(Ok(answer))
        },
    ))
}

/// The booking of the `2n`-th slot, on the one page.
fn book(v: &mut Vault, n: u32) -> Confirmed {
    let page = published_page(v);
    booked(v, &page, &format!("visitor-{n}"), slot(2 * n))
}

/// The move of a booking to the slot after its own.
fn move_of(booking: &Confirmed, n: u32, token: Option<String>) -> MoveAsk {
    let start_utc = slot(2 * n + 1);
    MoveAsk {
        booking: booking.booking.unwrap(),
        token,
        start_utc,
        end_utc: start_utc + HOUR,
        visitor_zone: "UTC".into(),
        start_wall: wall(start_utc),
        end_wall: wall(start_utc + HOUR),
    }
}

fn cancel_of(booking: &Confirmed, token: Option<String>) -> CancelAsk {
    CancelAsk {
        booking: booking.booking.unwrap(),
        token,
    }
}

fn filler(pack: &'static str) -> Filler {
    Filler {
        pack: Name::new(pack),
    }
}

#[test]
fn owner_key_booking() {
    let proved = Openings::of(declaration(), with_deposits())
        .beside(pack_calendar::declaration(), pack_calendar::body())
        .ordinary(
            &[
                powers::READ,
                powers::WORK,
                calendar::BUSY,
                calendar::READ,
                calendar::EVENT_PUT,
                calendar::EVENT_CANCEL,
            ],
            home(),
        )
        .verb(
            verbs::PAYMENT_FILLER_SET,
            words::DEPOSIT_NOT_PAID,
            |_, _| plain(&filler("teller")),
        )
        .verb(verbs::RESCHEDULE, words::NO_SUCH_BOOKING, |v, n| {
            plain(&move_of(&book(v, n), n, None))
        })
        .open(|_, _, output| assert_eq!(decode::<Moved>(output).outcome, PressOutcome::Done))
        .verb(verbs::CANCEL, words::NO_SUCH_BOOKING, |v, n| {
            plain(&cancel_of(&book(v, n), None))
        })
        .open(|_, _, output| assert_eq!(decode::<Cancelled>(output).refund_owed_minor, AMOUNT))
        .hold();
    let (mut v, host, base) = (proved.vault, proved.person, proved.base);
    let keys = [verbs::PAYMENT_FILLER_SET, verbs::RESCHEDULE, verbs::CANCEL]
        .map(|verb| core_pack_api::act_power_name(verb.as_str()).unwrap());
    v.grant(Holder::person(host.person), None, &keys, Reach::Vault);

    // A visitor's link does it without the opening, and gets the visitor's refund; a wrong link does nothing.
    let visited = book(&mut v, 100);
    let wrong = cancel_of(&visited, Some(String::new()));
    let answer = v.owner_answer(verbs::CANCEL, &wrong, home());
    assert_eq!(refused(answer).word, words::NO_SUCH_BOOKING);
    let args = move_of(&visited, 100, visited.move_token.clone());
    let answer = v.call_as(&host.key, verbs::RESCHEDULE, &args, home());
    assert_eq!(done(answer, &verbs::RESCHEDULE).1.under, [base.0]);
    let args = cancel_of(&visited, visited.cancel_token.clone());
    let answer = v.call_as(&host.key, verbs::CANCEL, &args, home());
    let (output, receipt) = done(answer, &verbs::CANCEL);
    assert_eq!(receipt.under, [base.0]);
    assert_eq!(decode::<Cancelled>(&output).refund_owed_minor, AMOUNT / 4);

    // What the opening does not lift: the filler stays while deposits stand, and the pack's own limits of a move.
    let (early, later) = (book(&mut v, 101), book(&mut v, 102));
    let answer = v.call_as(
        &host.key,
        verbs::PAYMENT_FILLER_SET,
        &filler("another"),
        home(),
    );
    assert_eq!(refused(answer).word, words::INVALID_REQUEST);
    let not_movable = |v: &mut Vault, booking: &Confirmed, n| {
        let args = move_of(booking, n, None);
        let answer = v.call_as(&host.key, verbs::RESCHEDULE, &args, home());
        assert_eq!(refused(answer).word, words::NOT_MOVABLE);
    };
    let mut other_host = terms("intro");
    other_host.hosts[0].host_ref = "host-b".into();
    event_type(&mut v, &other_host);
    not_movable(&mut v, &early, 101);
    event_type(&mut v, &terms("intro"));
    let event = later.booking.unwrap();
    let seen: EventSeen = v.owner(calendar::READ, &EventRef { event }, home());
    let series = EventPut {
        uid: Some(seen.uid),
        origin: Some(seen.origin),
        summary: seen.summary,
        description: seen.description,
        time_kind: TimeKindSaid::Zoned,
        free: seen.free,
        start: seen.start,
        end: seen.end,
        zone: Some("UTC".into()),
        rrule: Some("FREQ=DAILY".into()),
        exception_of: None,
        attendees: seen.attendees,
        meeting_link: None,
        evidence: vec![],
    };
    let _: EventPutOutput = v.owner(calendar::EVENT_PUT, &series, home());
    not_movable(&mut v, &later, 102);
    v.machine.at(slot(202) * 1000);
    not_movable(&mut v, &early, 101);
}

/// The money path is closed in the pack as it ships: nobody names a filler, the Owner neither.
#[test]
fn no_filler_is_named_while_the_money_path_is_closed() {
    let mut v = vault();
    let answer = v.owner_answer(verbs::PAYMENT_FILLER_SET, &filler("teller"), home());
    assert_eq!(refused(answer).word, words::DEPOSIT_NOT_OFFERED);
}
