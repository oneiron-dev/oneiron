//! Direct Owner access, named openings and risky settings, through the real Gate.
//! The selector fixture never calls the payment port. Its public interlock is
//! exercised separately with the unwrapped booking body and a counting filler.

#[rustfmt::skip]
#[path = "booking/teller.rs"]
mod teller;

use core_gate::core_body::{
    part_a::setting,
    part_b::{grant, machine},
};
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{
    Give, GrantId, GrantKind, Holder, Reach, owner_open_key, owner_open_setting_basis, powers,
    roles,
};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin,
};
use core_vault::log::log_place;
use pack_booking::calendar_forms::WallClock;
use pack_booking::deposit_moves::{DepositState, HostCancelRefund};
use pack_booking::deposit_terms::{DepositRefundRule, DepositTerms};
use pack_booking::event_type::{EventType, HostHours, RoutingMode, WeeklyWallWindow};
use pack_booking::forms::*;
use pack_booking::{BookingBody, calendar, declaration, kinds, receipts, verbs, words};
use proofs_host::{
    Build, LetIn, Vault, calling_pack, decode, done, refused_with_receipt, setting_key_power,
};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

const TEST: Purpose = Purpose::new("booking.opening_test");
const AMOUNT: u64 = 4000;
const DAY: u64 = 86_400;
const HOUR: u64 = 3600;
const VERBS: [Name; 3] = [verbs::RESCHEDULE, verbs::CANCEL, verbs::PAYMENT_FILLER_SET];

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn under(event: Id, table: Name, part: &[u8]) -> RowKey {
    RowKey::new(table, [event.to_stored().as_slice(), part].concat())
}

fn filler_key() -> RowKey {
    RowKey::new(kinds::PAYMENT_FILLER, b"filler")
}

// A captured deposit alongside a real free confirmation makes the two refund
// rules observable. The test clock starts on January 1, 1970; slots are tomorrow.
fn captured(event: Id, ask: ConfirmAsk) -> Draft {
    let deposit = DepositRow {
        reference: ask.session,
        terms: DepositTerms {
            amount_minor: AMOUNT,
            currency: "eur".into(),
            refund: DepositRefundRule {
                full_refund_notice_secs: 2 * DAY,
                late_cancel_refund_percent: 25,
            },
        },
        state: DepositState::Captured {
            amount_minor: AMOUNT,
        },
        lease_expires_at: 0,
        start_utc: start(ask.start_wall.h),
        confirmed: true,
        refund_cap_minor: None,
        balance_after_refund: false,
        host_cancel_refund: HostCancelRefund::Full,
    };
    Draft::in_form(
        under(event, kinds::DEPOSIT, b"/deposit"),
        kinds::DEPOSIT,
        home(),
        &deposit,
    )
    .unwrap()
}

struct Fixture(BookingBody);

impl CompiledBody for Fixture {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn reads_input(&self, name: &Name, input: &[u8]) -> bool {
        self.0.reads_input(name, input)
    }
    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(name, cx, view, point)
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &verbs::PAYMENT_FILLER_SET {
            let frame: ActInput = decode(input);
            let proposal = FillerRow::select(view, core, &decode(&frame.args))?;
            let draft =
                Draft::in_form(filler_key(), kinds::PAYMENT_FILLER, cx.place, &proposal).unwrap();
            return Ok(Answer {
                output: frame.args,
                batch: Batch::new().put(draft),
                ..Answer::default()
            });
        }
        let mut answer = self.0.call(name, cx, view, input, core)?;
        if name == &verbs::CONFIRM {
            let event = decode::<Confirmed>(&answer.output).booking.unwrap();
            answer.batch = answer
                .batch
                .put(captured(event, decode(&decode::<ActInput>(input).args)));
        }
        Ok(answer)
    }
}

fn vault(verb: &Name) -> Vault {
    let (caller, body) = calling_pack::calling(verb.clone());
    let build = Build::default()
        .with_pack(pack_calendar::declaration(), pack_calendar::body())
        .with_pack(declaration(), Fixture(pack_booking::body()))
        .with_pack(caller.clone(), body);
    let mut v = Vault::open(build);
    v.install(&pack_calendar::declaration());
    v.install(&declaration());
    v.install(&caller);
    v.never_ask_for_reversible_work();
    v
}

fn event_type(vault: &mut Vault, host: &str) -> Id {
    let terms = EventType {
        key: "morning".into(),
        duration_min: 60,
        allowed_durations_min: vec![],
        slot_step_min: 60,
        pre_buffer_min: 0,
        post_buffer_min: 0,
        min_notice_secs: 0,
        booking_window_secs: 7 * DAY,
        daily_cap: None,
        weekly_cap: None,
        routing: RoutingMode::Either,
        hosts: vec![HostHours {
            host_ref: host.into(),
            calendar_refs: vec!["office".into()],
            host_tz: "UTC".into(),
            working_hours: vec![WeeklyWallWindow {
                weekday: 4, // Friday, January 2 on this test clock.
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

fn start(hour: u8) -> u64 {
    DAY + u64::from(hour) * HOUR
}
fn wall(h: u8) -> WallClock {
    WallClock {
        y: 1970,
        mo: 1,
        d: 2,
        h,
        mi: 0,
        s: 0,
    }
}

fn booked(v: &mut Vault, hour: u8) -> Confirmed {
    let event_type = event_type(v, "tutor");
    let page = page(v, vec![event_type]);
    let ask = HoldAsk {
        page: page.page,
        page_token: page.page_token.clone(),
        event_type,
        start_utc: start(hour),
        end_utc: start(hour + 1),
        visitor_zone: "UTC".into(),
        session: Id::of(TEST, &[b"session", &[hour]]),
    };
    let held: Held = v.owner(verbs::HOLD, &ask, home());
    let confirm = ConfirmAsk {
        page: page.page,
        page_token: page.page_token,
        hold_token: held.hold_token,
        session: ask.session,
        booker: "visitor@example.com".into(),
        start_wall: wall(hour),
        end_wall: wall(hour + 1),
    };
    v.owner(verbs::CONFIRM, &confirm, home())
}

enum Press {
    Move(MoveAsk),
    Cancel(CancelAsk),
    Select(Filler),
}

impl Press {
    fn fresh(v: &mut Vault, verb: &Name, hour: u8, destination: u8) -> Self {
        if verb == &verbs::PAYMENT_FILLER_SET {
            return Self::Select(Filler {
                pack: Name::parse(&format!("provider{hour}")).unwrap(),
            });
        }
        Self::booking(verb, &booked(v, hour), destination, None)
    }

    fn booking(verb: &Name, confirmation: &Confirmed, hour: u8, token: Option<String>) -> Self {
        let booking = confirmation.booking.unwrap();
        if verb == &verbs::CANCEL {
            return Self::Cancel(CancelAsk { booking, token });
        }
        assert_eq!(verb, &verbs::RESCHEDULE);
        Self::Move(MoveAsk {
            booking,
            token,
            start_utc: start(hour),
            end_utc: start(hour + 1),
            visitor_zone: "UTC".into(),
            start_wall: wall(hour),
            end_wall: wall(hour + 1),
        })
    }

    fn verb(&self) -> Name {
        match self {
            Self::Move(_) => verbs::RESCHEDULE,
            Self::Cancel(_) => verbs::CANCEL,
            Self::Select(_) => verbs::PAYMENT_FILLER_SET,
        }
    }

    fn frame(&self) -> ActInput {
        let args = match self {
            Self::Move(a) => postcard::to_allocvec(a),
            Self::Cancel(a) => postcard::to_allocvec(a),
            Self::Select(a) => postcard::to_allocvec(a),
        }
        .unwrap();
        ActInput {
            args,
            ..ActInput::default()
        }
    }

    fn closed_word(&self) -> Name {
        match self {
            Self::Select(_) => words::DEPOSIT_NOT_PAID,
            _ => words::NO_SUCH_BOOKING,
        }
    }

    fn check_change(&self, rows: &Rows, output: &[u8], receipt: &Receipt) {
        let id = match self {
            Self::Select(a) => {
                assert_eq!(decode::<Filler>(output), *a);
                assert_eq!(
                    written(rows, filler_key(), receipt)
                        .read_in_form::<FillerRow>()
                        .unwrap()
                        .pack,
                    a.pack
                );
                return;
            }
            Self::Move(a) => a.booking,
            Self::Cancel(a) => a.booking,
        };
        let kept: BookingSeen = written(rows, under(id, kinds::BOOKING, b"/booking"), receipt)
            .read_in_form()
            .unwrap();
        let deposit: DepositRow = written(rows, under(id, kinds::DEPOSIT, b"/deposit"), receipt)
            .read_in_form()
            .unwrap();
        assert_eq!(kept.booking, id);
        match self {
            Self::Move(a) => {
                let moved: Moved = decode(output);
                assert_eq!(receipt.word, Some(receipts::MOVED));
                assert_eq!(moved.outcome, PressOutcome::Done);
                assert_eq!((moved.booking, moved.revision), (id, kept.revision));
                assert_eq!(kept.state, BookingState::Confirmed);
                assert_eq!((kept.start_utc, kept.end_utc), (a.start_utc, a.end_utc));
                assert_eq!(deposit.start_utc, a.start_utc);
                assert_eq!(
                    deposit.refund_cap_minor,
                    a.token.as_ref().map(|_| AMOUNT / 4)
                );
            }
            Self::Cancel(a) => {
                let (state, amount_minor) = if a.token.is_some() {
                    (BookingState::CancelledByVisitor, AMOUNT / 4)
                } else {
                    (BookingState::CancelledByHost, AMOUNT)
                };
                let cancelled: Cancelled = decode(output);
                assert_eq!(receipt.word, Some(receipts::CANCELLED));
                assert_eq!((cancelled.booking, cancelled.revision), (id, kept.revision));
                assert_eq!(kept.state, state);
                assert_eq!(cancelled.refund_owed_minor, amount_minor);
                assert_eq!(deposit.state, DepositState::RefundDue { amount_minor });
            }
            Self::Select(_) => unreachable!(),
        }
    }
}

type Rows = BTreeMap<RowKey, Row>;
fn rows(v: &mut Vault) -> Rows {
    let rows = v.stored_rows();
    v.reopen();
    rows.into_iter().collect()
}

fn business_rows(v: &mut Vault) -> Rows {
    rows(v)
        .into_iter()
        .filter(|(_, r)| {
            ["booking.", "calendar.", "teller."]
                .iter()
                .any(|p| r.kind.as_str().starts_with(p))
        })
        .collect()
}

fn written<'a>(rows: &'a Rows, key: RowKey, receipt: &Receipt) -> &'a Row {
    assert!(receipt.changed.contains(&key));
    let row = &rows[&key];
    assert_eq!(row.stamp.who, receipt.actor.id);
    assert_eq!(row.stamp.basis, receipt.id.0);
    row
}

fn opening(verb: &Name) -> Name {
    owner_open_key(verb.as_str()).unwrap()
}

fn give(v: &mut Vault, who: LetIn, powers: &[Name]) -> GrantId {
    let give = Give::new(
        Holder::person(who.person),
        None,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &give, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn indirect(v: &mut Vault, who: LetIn, power: &Name) {
    // This giver really can grant the power, but is not an Owner.
    let other = v.let_in("Linn", None);
    v.give(
        Holder::person(other.person),
        Some(roles::ADMIN),
        &[powers::GIVE, power.clone()],
        Reach::Vault,
    );
    let grant = Give::new(
        Holder::person(who.person),
        None,
        [power.clone()].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let answer = v.call_signed(&other.key, grant::GIVE, &grant, log_place());
    v.done_or_confirmed(answer, &grant::GIVE);
}

fn switch(v: &mut Vault, key: &Name, open: bool) {
    let answer = v.set(None, key.clone(), Value::Bool(open));
    // Leave the Owner's own proof and any required confirmation to the normal setting path.
    let receipt = match &answer {
        CallAnswer::Done { receipt, .. } | CallAnswer::Held { receipt, .. } => receipt,
        other => panic!("Owner setting refused: {other:?}"),
    };
    assert_eq!(receipt.actor, Holder::person(v.owner_person()));
    v.done_or_confirmed(answer, &setting::SET);
}

struct Caller {
    person: Option<LetIn>,
    holder: Holder,
    ordinary: Id,
}

impl Caller {
    fn owner(v: &mut Vault) -> Self {
        let holder = Holder::person(v.owner_person());
        let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
        let (g, _) = shown
            .grants
            .iter()
            .find(|(g, _)| g.holder == holder && g.role == Some(roles::OWNER))
            .unwrap();
        Self {
            person: None,
            holder,
            ordinary: g.id.0,
        }
    }

    fn ordinary(v: &mut Vault, person: LetIn) -> Self {
        let id = give(
            v,
            person,
            &[
                verbs::CANCEL,
                verbs::RESCHEDULE,
                verbs::PAYMENT_FILLER_SET,
                powers::READ,
                powers::WORK,
                calendar::BUSY,
                calendar::READ,
                calendar::EVENT_PUT,
                calendar::EVENT_CANCEL,
                calling_pack::CALL,
            ],
        );
        Self {
            person: Some(person),
            holder: Holder::person(person.person),
            ordinary: id.0,
        }
    }

    fn call(&self, v: &mut Vault, press: &Press) -> CallAnswer {
        v.call(
            self.person.map(|p| p.key),
            press.verb(),
            press.frame(),
            home(),
        )
    }

    fn refuses(&self, v: &mut Vault, press: &Press, word: Name) -> Receipt {
        let before = business_rows(v);
        let (refusal, receipt) = refused_with_receipt(self.call(v, press));
        assert_eq!(refusal.word, word, "{refusal:?}");
        assert_eq!(business_rows(v), before);
        receipt.unwrap()
    }

    fn closed(&self, v: &mut Vault, press: &Press) {
        let receipt = self.refuses(v, press, press.closed_word());
        assert_eq!(receipt.under, [self.ordinary]);
    }

    fn applies(&self, v: &mut Vault, press: &Press, opening: Option<Id>) {
        let (output, receipt) = done(self.call(v, press), &press.verb());
        let rows = rows(v);
        let stored: Receipt = rows[&RowKey::by_id(TABLE_RECEIPT, receipt.id.0)]
            .read_in_form()
            .unwrap();
        // The stored head omits the changed keys: they have separate receipt lines.
        assert_eq!(
            stored,
            Receipt {
                changed: Vec::new(),
                ..receipt.clone()
            }
        );
        assert_eq!(stored.end, ReceiptEnd::Applied);
        assert_eq!(stored.verb, press.verb());
        assert_eq!(stored.actor, self.holder);
        assert_eq!(stored.for_whom, self.holder);
        assert!(stored.proved.is_some());
        let mut expected = vec![self.ordinary];
        expected.extend(opening);
        assert_eq!(stored.under, expected);
        press.check_change(&rows, &output, &receipt);
    }

    fn nested(&self, v: &mut Vault, press: &Press) {
        let before = business_rows(v);
        let answer = v.call(
            self.person.map(|p| p.key),
            calling_pack::CALL,
            press.frame(),
            home(),
        );
        let called: calling_pack::Called = decode(&done(answer, &calling_pack::CALL).0);
        assert_eq!(called.verb, press.verb());
        assert_eq!(
            called.refused.as_deref(),
            Some(press.closed_word().as_str())
        );
        assert_eq!(business_rows(v), before);
    }
}

fn check_decl() {
    let d = declaration();
    let added: Vec<_> = d
        .keys
        .iter()
        .filter(|k| k.name.as_str().starts_with("booking.owner_open."))
        .collect();
    assert_eq!(added.len(), VERBS.len());
    for verb in VERBS {
        let key = opening(&verb);
        let k = added.iter().find(|k| k.name == key).unwrap();
        assert_eq!(k.value_type, ValueType::Bool);
        assert_eq!(k.default, Value::Bool(false));
        assert_eq!(k.strictest, Value::Bool(false));
        assert_eq!(k.set_by, SetBy::Risky);
        assert_eq!(k.rule, CompareRule::FalseIsStricter);
        assert_eq!(k.places, [PlaceKind::Vault]);
        let power = setting_key_power(&key).unwrap();
        assert!(!d.grant_asked.powers.contains(&power));
        assert!(
            d.words
                .role_presets
                .iter()
                .all(|role| !role.powers.contains(&power))
        );
    }
}

fn matrix(verb: Name, sibling: Name) {
    let mut v = vault(&verb);
    let key = opening(&verb);
    let power = setting_key_power(&key).unwrap();
    let owner = Caller::owner(&mut v);
    let who = v.let_in("Rae", None);
    let caller = Caller::ordinary(&mut v, who);
    let first = Press::fresh(&mut v, &verb, 9, 10);
    owner.applies(&mut v, &first, None);

    let target = Press::fresh(&mut v, &verb, 11, 12);
    caller.closed(&mut v, &target);
    indirect(&mut v, who, &power);
    caller.closed(&mut v, &target);
    let sibling_key = opening(&sibling);
    switch(&mut v, &sibling_key, true);
    caller.closed(&mut v, &target);
    switch(&mut v, &sibling_key, false);
    give(&mut v, who, &[setting_key_power(&sibling_key).unwrap()]);
    caller.closed(&mut v, &target);

    let named = give(&mut v, who, &[power.clone()]);
    caller.nested(&mut v, &target);
    let agent = v.let_in_agent("Scheduler", None);
    let here = v.host().gate().machine();
    let name = v.owner_answer(
        machine::NAME_AGENT,
        &(agent.person.0, here, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(name, &machine::NAME_AGENT);
    let automated = Caller::ordinary(&mut v, agent);
    give(&mut v, agent, &[power]);
    automated.closed(&mut v, &target);
    if verb != verbs::PAYMENT_FILLER_SET {
        let confirmation = booked(&mut v, 15);
        let invalid = Press::booking(&verb, &confirmation, 16, Some(String::new()));
        owner.closed(&mut v, &invalid);
        caller.closed(&mut v, &invalid);
        let token = if verb == verbs::CANCEL {
            confirmation.cancel_token.clone()
        } else {
            confirmation.move_token.clone()
        };
        let visitor = Press::booking(&verb, &confirmation, 16, Some(token.unwrap()));
        caller.applies(&mut v, &visitor, None);
    }
    caller.applies(&mut v, &target, Some(named.0));
    let revoke = v.owner_answer(grant::TAKE_BACK, &named, log_place());
    v.done_or_confirmed(revoke, &grant::TAKE_BACK);
    let next = Press::fresh(&mut v, &verb, 13, 14);
    caller.closed(&mut v, &next);
    switch(&mut v, &key, true);
    caller.nested(&mut v, &next);
    caller.applies(&mut v, &next, Some(owner_open_setting_basis(&key)));
    switch(&mut v, &key, false);
    // Both slots were freed. Prove the refused change itself is still possible.
    let last = Press::fresh(&mut v, &verb, 9, 11);
    caller.closed(&mut v, &last);
    owner.applies(&mut v, &last, None);
}

// These checks come after the host decision and must bind an opened call too.
fn booking_limits() {
    use pack_calendar::forms::{EventPut, EventPutOutput, EventRef, EventSeen, TimeKindSaid};
    let mut v = vault(&verbs::RESCHEDULE);
    let who = v.let_in("Jules", None);
    let caller = Caller::ordinary(&mut v, who);
    for verb in VERBS {
        give(&mut v, who, &[setting_key_power(&opening(&verb)).unwrap()]);
    }
    let initial = Press::Select(Filler { pack: teller::PACK });
    let owner = Caller::owner(&mut v);
    owner.applies(&mut v, &initial, None);
    let early = booked(&mut v, 9);
    let replacement = Press::Select(Filler {
        pack: Name::new("replacement"),
    });
    caller.refuses(&mut v, &replacement, words::INVALID_REQUEST);
    let later = booked(&mut v, 13);
    let change = Press::booking(&verbs::RESCHEDULE, &early, 10, None);
    event_type(&mut v, "substitute");
    caller.refuses(&mut v, &change, words::NOT_MOVABLE);
    event_type(&mut v, "tutor");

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
    let made: EventPutOutput = v.owner(calendar::EVENT_PUT, &series, home());
    assert_eq!(made.event, event);
    for verb in [verbs::RESCHEDULE, verbs::CANCEL] {
        caller.refuses(
            &mut v,
            &Press::booking(&verb, &later, 14, None),
            words::NOT_MOVABLE,
        );
    }
    v.machine.at(start(9) * 1000);
    caller.refuses(&mut v, &change, words::NOT_MOVABLE);
}

fn public_interlock() {
    let calls = Arc::new(AtomicU32::new(0));
    let mut v = Vault::open(
        Build::default()
            .with_pack(pack_calendar::declaration(), pack_calendar::body())
            .with_pack(declaration(), pack_booking::body())
            .with_pack(teller::declaration(), teller::body(calls.clone())),
    );
    v.install(&pack_calendar::declaration());
    v.install(&declaration());
    v.install(&teller::declaration());
    v.never_ask_for_reversible_work();
    let owner = Caller::owner(&mut v);
    let who = v.let_in("Pax", None);
    let caller = Caller::ordinary(&mut v, who);
    let select = Press::Select(Filler { pack: teller::PACK });
    let key = opening(&select.verb());
    let blocked = |v: &mut Vault, c: &Caller| {
        let receipt = c.refuses(v, &select, words::DEPOSIT_NOT_OFFERED);
        assert_eq!(receipt.under, [c.ordinary]);
    };
    blocked(&mut v, &owner);
    blocked(&mut v, &caller);
    let named = give(&mut v, who, &[setting_key_power(&key).unwrap()]);
    blocked(&mut v, &caller);
    let revoke = v.owner_answer(grant::TAKE_BACK, &named, log_place());
    v.done_or_confirmed(revoke, &grant::TAKE_BACK);
    switch(&mut v, &key, true);
    blocked(&mut v, &caller);
    assert!(!rows(&mut v).contains_key(&filler_key()));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn owner_key_booking() {
    check_decl();
    for (i, verb) in VERBS.into_iter().enumerate() {
        matrix(verb, VERBS[(i + 1) % VERBS.len()].clone());
    }
    public_interlock();
    booking_limits();
}
