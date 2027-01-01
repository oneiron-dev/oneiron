//! What a lead binds beside his ticket holds for a rented box as it holds for a home. A job that needs a storage of
//! its machine waits for the home that shows it and is never rented for: a box that is not made yet shows none.

use crate::laboratory::{Machine, Rows, STAND_IN, exclusive_gpu, id, world};
use crate::seats::{Seats, place};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::View;
use pack_gpu_jobs::fleet::disk::SCRATCH;
use pack_gpu_jobs::fleet::window::{Authorisation, JobOptions, Storage};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{PACK, jobs, keys, verbs, words};

fn ordered(s: &mut Seats, tag: &str, line: Id, storage: Option<Storage>) -> Id {
    let lead = s.lead;
    let mut job = s.job_with(lead, s.grant, tag, false, |pin| {
        pin.request.devices.push(exclusive_gpu(512));
    });
    job.ticket.order.rent_from = Some(line);
    let options = JobOptions {
        storage,
        ..JobOptions::of_kind(Name::new("score"))
    };
    let told = Authorisation::Job {
        ticket: Box::new(job.ticket.clone()),
        options: Box::new(options),
    };
    let _: Id = s.call(lead, verbs::ORDER_AUTHORIZE, &told);
    s.redeemed(&job).0
}

/// Both orders may rent, and both wait for the one home, which shows a scratch where they stand and whose cards work
/// for another. Only the one that needs no storage starts the wait after which a box is proposed.
#[test]
fn a_job_that_needs_a_storage_is_never_rented_for() {
    let mut s = Seats::open();
    let line = id("the lead's line");
    let scratch = Some(Storage::Role(SCRATCH));
    let orders = [("on any machine", None), ("beside a scratch", scratch)];
    let orders = orders.map(|(tag, storage)| ordered(&mut s, tag, line, storage));

    let (machine, owner) = (s.v.this_machine().id, id("owner"));
    let now = Moment(s.v.now() + 2_000);
    let mut rows = Rows::new(s.v.rows_and_reopen());
    (rows.at, rows.known) = (now.0, Some((machine, owner)));
    let account = format!("{STAND_IN}/{}", id("the account").to_hex());
    let pays = Value::List(vec![Value::Text(line.to_hex())]);
    rows.settings.extend([
        (keys::MACHINE_EXECUTION, Value::Name(Name::new("on"))),
        (keys::RENT_ACCOUNTS, Value::Map([(account, pays)].into())),
    ]);
    let mut home = Machine::idle(machine, now);
    let cards = home.offer.facts.devices.iter_mut();
    cards.for_each(|card| card.held_by = Some(id("another's work")));
    home.report.places[0].mount.lane = place();
    rows.tell(&home);
    let _: PassReport = rows.run(pack_holder(&PACK), world(), jobs::LOOP_PLACE, &());

    for order in orders {
        let asked = OrderRef { order };
        let owner = Holder::person(owner);
        let seen: OrderSeen = rows.run(owner, place(), verbs::ORDER_READ, &asked);
        let OrderState::Open { blocked, .. } = seen.state.state else {
            panic!("it waits for the home: {seen:?}")
        };
        let why = blocked.iter().map(|one| (&one.word, one.machine));
        assert!(why.eq([(&words::DEVICE_BUSY, Some(machine))]));
    }
    let stands = rows.store.snapshot();
    let claims = orders.map(|order| {
        let claim = stands.get(&ClaimRow::key(order, 1))?;
        Some(claim.read_in_form::<ClaimRow>().unwrap().state)
    });
    assert_eq!(claims, [Some(ClaimState::Waiting), None]);
}
