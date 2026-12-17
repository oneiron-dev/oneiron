//! Real Gate settings, free holds and confirmations, and real owner and calendar cancels.
//! The money path stays closed. Only the deposits are fixtures: freeze one alongside the
//! hold using the checkout constructor, retry it at confirm, then seed the booking's state.

use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Draft, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin,
};
use pack_booking::calendar_forms::WallClock;
use pack_booking::deposit_moves::HostCancelRefund::{Full, Manual};
use pack_booking::deposit_moves::{DepositState, HostCancelRefund, host_cancel_move_for};
use pack_booking::deposit_terms::{DepositRefundRule, DepositTerms};
use pack_booking::event_type::{EventType, HostHours, RoutingMode, WeeklyWallWindow};
use pack_booking::forms::{
    BookingRef, BookingShown, BookingState, CancelAsk, Cancelled, ConfirmAsk, Confirmed,
    DepositRow, EventTypePut, EventTypeStored, Held, HoldAsk, HoldRow, PagePut, PageRef,
    PageStored, PageTerms, PaymentOpen, Published,
};
use pack_booking::keys::DEPOSIT_HOST_CANCEL_REFUND;
use pack_booking::{BookingBody, declaration, kinds, verbs};
use pack_calendar::forms::{EventPutOutput, EventRef};
use proofs_host::{Build, Vault, decode, refused};

const TEST: Purpose = Purpose::new("booking.host_cancel_test");
const AMOUNT: u64 = 4_000;
const CAPTURED: DepositState = DepositState::Captured {
    amount_minor: AMOUNT,
};
const DUE: DepositState = DepositState::CaptureDue {
    amount_minor: AMOUNT,
};
const REFUND: DepositState = DepositState::RefundDue {
    amount_minor: AMOUNT,
};

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn session_key(kind: Name, page: Id, part: &[u8], session: Id) -> RowKey {
    let key = [page.to_stored().as_slice(), part, &session.to_stored()].concat();
    RowKey::new(kind, key)
}

fn deposit_key(event: Id) -> RowKey {
    RowKey::new(
        kinds::DEPOSIT,
        [event.to_stored().as_slice(), b"/deposit"].concat(),
    )
}

fn checkout(
    cx: &ActContext,
    core: &dyn CoreCalls,
    event_type: Id,
    session: Id,
    expires_at: u64,
    standing: Option<DepositRow>,
) -> DepositRow {
    let terms = DepositTerms {
        amount_minor: AMOUNT,
        currency: "eur".into(),
        refund: DepositRefundRule {
            full_refund_notice_secs: 2 * 86_400,
            late_cancel_refund_percent: 25,
        },
    };
    let open = PaymentOpen {
        reference: session,
        amount_minor: terms.amount_minor,
        currency: terms.currency.clone(),
        expires_at,
    };
    DepositRow::at_checkout(
        cx,
        core,
        event_type,
        &open,
        DepositState::Authorized,
        terms,
        standing,
    )
}

struct WithDeposits {
    body: BookingBody,
    // None seeds an unreadable row rather than a deposit in the stated condition.
    state: Option<DepositState>,
}

impl CompiledBody for WithDeposits {
    fn pin(&self) -> Pin {
        self.body.pin()
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.body.reads_input(verb, input)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.body.hook(hook, cx, view, point)
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut answer = self.body.call(name, cx, view, input, core)?;
        if name == &verbs::HOLD {
            let ask: HoldAsk = decode(&decode::<ActInput>(input).args);
            let held: Held = decode(&answer.output);
            let key = session_key(kinds::DEPOSIT, ask.page, b"/checkout/", ask.session);
            let row = checkout(cx, core, ask.event_type, ask.session, held.expires_at, None);
            let draft = Draft::in_form(key, kinds::DEPOSIT, cx.place, &row).unwrap();
            answer.batch = answer.batch.put(draft);
        } else if name == &verbs::CONFIRM {
            let ask: ConfirmAsk = decode(&decode::<ActInput>(input).args);
            let confirmed: Confirmed = decode(&answer.output);
            let key = deposit_key(confirmed.booking.unwrap());
            let draft = match self.state {
                Some(state) => {
                    let held = session_key(kinds::HOLD, ask.page, b"/hold/", ask.session);
                    let hold = view.get(&held).unwrap().read_in_form::<HoldRow>().unwrap();
                    let at = session_key(kinds::DEPOSIT, ask.page, b"/checkout/", ask.session);
                    let kept = view.get(&at).unwrap().read_in_form::<DepositRow>().unwrap();
                    let retry = checkout(
                        cx,
                        core,
                        hold.event_type,
                        ask.session,
                        hold.expires_at,
                        Some(kept.clone()),
                    );
                    assert_eq!(retry, kept);
                    let row = DepositRow {
                        state,
                        confirmed: true,
                        start_utc: hold.start_utc,
                        ..retry
                    };
                    Draft::in_form(key, kinds::DEPOSIT, cx.place, &row).unwrap()
                }
                None => Draft::new(key, kinds::DEPOSIT, cx.place, b"corrupt".to_vec()),
            };
            answer.batch = answer.batch.put(draft);
        }
        Ok(answer)
    }
}

fn vault(state: Option<DepositState>) -> Vault {
    let booking = WithDeposits {
        body: pack_booking::body(),
        state,
    };
    let build = Build::default()
        .with_pack(pack_calendar::declaration(), pack_calendar::body())
        .with_pack(declaration(), booking);
    let mut vault = Vault::open(build);
    vault.install(&pack_calendar::declaration());
    vault.install(&declaration());
    vault
}

fn event_type(vault: &mut Vault, key: &str) -> Id {
    let terms = EventType {
        key: key.into(),
        duration_min: 60,
        allowed_durations_min: vec![],
        slot_step_min: 60,
        pre_buffer_min: 0,
        post_buffer_min: 0,
        min_notice_secs: 0,
        booking_window_secs: 7 * 86_400,
        daily_cap: None,
        weekly_cap: None,
        routing: RoutingMode::Either,
        hosts: vec![HostHours {
            host_ref: "host".into(),
            calendar_refs: vec!["office".into()],
            host_tz: "UTC".into(),
            working_hours: vec![WeeklyWallWindow {
                weekday: 4, // Friday, 1970-01-02 on this test clock.
                start_minute: 9 * 60,
                end_minute: 17 * 60,
            }],
            preferred_hours: vec![],
        }],
        flex_with_ordinary: false,
        flex_windows: vec![],
        deposit: None,
    };
    let stored: EventTypeStored =
        vault.owner(verbs::EVENT_TYPE_PUT, &EventTypePut { terms }, home());
    stored.event_type
}

fn page(vault: &mut Vault, event_types: Vec<Id>) -> Published {
    let terms = PageTerms {
        key: "office-hours".into(),
        display_name: "Office hours".into(),
        event_types,
        invite_from: None,
    };
    let stored: PageStored = vault.owner(verbs::PAGE_PUT, &PagePut { terms }, home());
    vault.owner(verbs::PAGE_PUBLISH, &PageRef { page: stored.page }, home())
}

fn set_vault(vault: &mut Vault, value: &str) {
    let set = vault.set(None, DEPOSIT_HOST_CANCEL_REFUND, Value::Text(value.into()));
    vault.done_or_confirmed(set, &Name::new("setting.set"));
}

fn setting(kind: Name, id: Id, value: &str) -> RowSlotValue {
    RowSlotValue {
        at: RowSlot {
            key: DEPOSIT_HOST_CANCEL_REFUND,
            kind,
            row: RowKey::by_id(TABLE_ENTITY, id),
            person: None,
        },
        value: Value::Text(value.into()),
    }
}

fn set_type(vault: &mut Vault, id: Id, value: &str) {
    let set = vault.owner_answer(SET_AT_ROW, &setting(kinds::EVENT_TYPE, id, value), home());
    vault.done_or_confirmed(set, &SET_AT_ROW);
}

fn stored(vault: &mut Vault, key: RowKey) -> Row {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().find(|(k, _)| k == &key).unwrap().1
}

fn hold(vault: &mut Vault, page: &Published, event_type: Id, hour: u8) -> ConfirmAsk {
    let session = Id::of(TEST, &[b"session", &[hour]]);
    let start_utc = 86_400 + u64::from(hour) * 3_600;
    let ask = HoldAsk {
        page: page.page,
        page_token: page.page_token.clone(),
        event_type,
        start_utc,
        end_utc: start_utc + 3_600,
        visitor_zone: "UTC".into(),
        session,
    };
    let held: Held = vault.owner(verbs::HOLD, &ask, home());
    let wall = |h| WallClock {
        y: 1970,
        mo: 1,
        d: 2,
        h,
        mi: 0,
        s: 0,
    };
    ConfirmAsk {
        page: page.page,
        page_token: page.page_token.clone(),
        hold_token: held.hold_token,
        session,
        booker: "visitor@example.com".into(),
        start_wall: wall(hour),
        end_wall: wall(hour + 1),
    }
}

fn frozen(vault: &mut Vault, ask: &ConfirmAsk) -> HostCancelRefund {
    let key = session_key(kinds::DEPOSIT, ask.page, b"/checkout/", ask.session);
    stored(vault, key)
        .read_in_form::<DepositRow>()
        .unwrap()
        .host_cancel_refund
}

fn confirm(vault: &mut Vault, ask: &ConfirmAsk) -> Confirmed {
    vault.owner(verbs::CONFIRM, ask, home())
}

fn cancel(vault: &mut Vault, booking: Id, token: Option<String>) -> u64 {
    let cancelled: Cancelled = vault.owner(verbs::CANCEL, &CancelAsk { booking, token }, home());
    cancelled.refund_owed_minor
}

fn state(vault: &mut Vault, booking: Id) -> BookingState {
    let seen: BookingShown = vault.owner(verbs::BOOKING_READ, &BookingRef { booking }, home());
    seen.state
}

fn calendar_cancel(vault: &mut Vault, event: Id) {
    let _: EventPutOutput = vault.owner(
        pack_calendar::verbs::EVENT_CANCEL,
        &EventRef { event },
        home(),
    );
    assert_eq!(state(vault, event), BookingState::Confirmed);
    vault.ticks(3);
    assert_eq!(state(vault, event), BookingState::CancelledByHost);
}

#[test]
fn only_a_recognised_full_or_missing_setting_allows_an_automatic_return() {
    assert_eq!(HostCancelRefund::default(), Full);
    assert_eq!(HostCancelRefund::from_setting(None), Full);
    assert_eq!(
        HostCancelRefund::from_setting(Some(&Value::Text("full".into()))),
        Full
    );
    for value in [
        Value::Text("manual".into()),
        Value::Text("typo".into()),
        Value::Int(1),
    ] {
        assert_eq!(HostCancelRefund::from_setting(Some(&value)), Manual);
    }
}

#[test]
fn a_deposit_stored_before_the_setting_still_reads_as_full() {
    // The old stored form omitted balance_after_refund when false.
    #[derive(serde::Serialize)]
    struct OldDeposit {
        reference: Id,
        terms: DepositTerms,
        state: DepositState,
        lease_expires_at: u64,
        start_utc: u64,
        confirmed: bool,
        refund_cap_minor: Option<u64>,
    }
    let old = OldDeposit {
        reference: Id::of(TEST, &[b"legacy"]),
        terms: DepositTerms {
            amount_minor: AMOUNT,
            currency: "eur".into(),
            refund: DepositRefundRule::default(),
        },
        state: CAPTURED,
        lease_expires_at: 300,
        start_utc: 600,
        confirmed: true,
        refund_cap_minor: None,
    };
    let bytes = core_pack_api::rows::form::encode(&old).unwrap();
    let kept: DepositRow = core_pack_api::rows::form::decode(&bytes).unwrap();
    assert_eq!(kept.host_cancel_refund, Full);
    assert_eq!(kept.state, CAPTURED);
}

#[test]
fn the_event_type_overrides_the_vault_and_a_page_is_not_a_setting_layer() {
    let mut v = vault(Some(CAPTURED));
    let first = event_type(&mut v, "first");
    let other = event_type(&mut v, "other");
    let page = page(&mut v, vec![first, other]);
    let at_page = setting(kinds::PAGE, page.page, "manual");
    let refusal = refused(v.owner_answer(SET_AT_ROW, &at_page, home()));
    assert_eq!(refusal.word.as_str(), "setting.place_not_admitted");

    set_vault(&mut v, "manual");
    set_type(&mut v, first, "full");
    let own = hold(&mut v, &page, first, 9);
    let inherited = hold(&mut v, &page, other, 10);
    assert_eq!(frozen(&mut v, &own), Full);
    assert_eq!(frozen(&mut v, &inherited), Manual);
    set_vault(&mut v, "full");
    set_type(&mut v, first, "unknown");
    let unknown = hold(&mut v, &page, first, 11);
    assert_eq!(frozen(&mut v, &unknown), Manual);
}

fn early_cancels(before: DepositState, after: DepositState, owed: u64) {
    let mut v = vault(Some(before));
    let first = event_type(&mut v, "first");
    let other = event_type(&mut v, "other");
    let page = page(&mut v, vec![first, other]);
    set_vault(&mut v, "full");
    set_type(&mut v, first, "manual");
    let manual = [
        hold(&mut v, &page, first, 9),
        hold(&mut v, &page, first, 10),
    ];
    let full = [
        hold(&mut v, &page, other, 11),
        hold(&mut v, &page, other, 12),
    ];
    for ask in &manual {
        assert_eq!(frozen(&mut v, ask), Manual);
    }
    for ask in &full {
        assert_eq!(frozen(&mut v, ask), Full);
    }

    // Both settings change before retry, confirmation and cancellation.
    set_type(&mut v, first, "full");
    set_vault(&mut v, "manual");
    let manual = manual.map(|ask| confirm(&mut v, &ask).booking.unwrap());
    let full = full.map(|ask| confirm(&mut v, &ask).booking.unwrap());
    v.ticks(2);
    let unchanged = manual.map(|event| stored(&mut v, deposit_key(event)));
    assert_eq!(cancel(&mut v, manual[0], None), 0);
    assert_eq!(cancel(&mut v, full[0], None), owed);
    calendar_cancel(&mut v, manual[1]);
    calendar_cancel(&mut v, full[1]);
    assert_eq!(cancel(&mut v, manual[1], None), 0);
    assert_eq!(cancel(&mut v, full[1], None), owed);
    for (event, row) in manual.into_iter().zip(unchanged) {
        assert_eq!(state(&mut v, event), BookingState::CancelledByHost);
        assert_eq!(row.read_in_form::<DepositRow>().unwrap().state, before);
        assert_eq!(stored(&mut v, deposit_key(event)), row);
    }
    for event in full {
        assert_eq!(state(&mut v, event), BookingState::CancelledByHost);
        let row = stored(&mut v, deposit_key(event));
        assert_eq!(row.read_in_form::<DepositRow>().unwrap().state, after);
    }
}

#[test]
fn both_host_paths_use_the_frozen_policy_before_and_after_capture() {
    for (before, after, owed) in [(CAPTURED, REFUND, AMOUNT), (DUE, DepositState::VoidDue, 0)] {
        assert_eq!(host_cancel_move_for(before, false, 1, 2, Manual), None);
        assert_eq!(host_cancel_move_for(before, false, 1, 2, Full), Some(after));
        assert_eq!(host_cancel_move_for(before, true, 1, 2, Full), None);
        assert_eq!(host_cancel_move_for(before, false, 2, 2, Full), None);
        early_cancels(before, after, owed);
    }
}

#[test]
fn neither_path_overwrites_an_unreadable_deposit_or_reports_a_refund() {
    let mut v = vault(None);
    let kind = event_type(&mut v, "intro");
    let page = page(&mut v, vec![kind]);
    let events = [9, 10].map(|hour| {
        let ask = hold(&mut v, &page, kind, hour);
        confirm(&mut v, &ask).booking.unwrap()
    });
    let bad = events.map(|event| stored(&mut v, deposit_key(event)));
    assert_eq!(cancel(&mut v, events[0], None), 0);
    calendar_cancel(&mut v, events[1]);
    assert_eq!(cancel(&mut v, events[1], None), 0);
    for (event, row) in events.into_iter().zip(bad) {
        assert_eq!(state(&mut v, event), BookingState::CancelledByHost);
        assert!(row.read_in_form::<DepositRow>().is_err());
        assert_eq!(stored(&mut v, deposit_key(event)), row);
    }
}

#[test]
fn visitor_terms_still_apply_and_a_host_cancel_at_or_after_start_keeps_the_deposit() {
    let mut v = vault(Some(CAPTURED));
    let kind = event_type(&mut v, "intro");
    let page = page(&mut v, vec![kind]);
    set_vault(&mut v, "manual");
    let ask = hold(&mut v, &page, kind, 9);
    let visitor = confirm(&mut v, &ask);
    let event = visitor.booking.unwrap();
    assert_eq!(cancel(&mut v, event, visitor.cancel_token), AMOUNT / 4);
    assert_eq!(state(&mut v, event), BookingState::CancelledByVisitor);
    let row = stored(&mut v, deposit_key(event));
    let quarter = DepositState::RefundDue {
        amount_minor: AMOUNT / 4,
    };
    assert_eq!(row.read_in_form::<DepositRow>().unwrap().state, quarter);

    set_vault(&mut v, "full");
    let [heard, owner] = [10, 11].map(|hour| {
        let ask = hold(&mut v, &page, kind, hour);
        confirm(&mut v, &ask).booking.unwrap()
    });
    let original = [heard, owner].map(|id| stored(&mut v, deposit_key(id)));
    v.machine.at((86_400 + 11 * 3_600) * 1_000);
    assert_eq!(cancel(&mut v, owner, None), 0);
    calendar_cancel(&mut v, heard);
    assert_eq!(
        [heard, owner].map(|id| stored(&mut v, deposit_key(id))),
        original
    );
}
