//! An order becomes one attempt, and the loop chooses for it: one place at a time, the next only once the first
//! surely holds nothing (CS-1, CS-8, CS-9).

use crate::bench::*;
use crate::far::On;
use crate::pay::Paying;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::{
    AttemptPhase, CodeTrust, DomainRow, Limits, OrderClass, PermitRow, V1,
};
use pack_compute_scheduler::names::{key, verb, words};
use proofs_host::models::id;

/// The one attempt of an order.
fn attempt(b: &mut Bench, order: &str) -> PermitRow {
    let id = b.order_of(order);
    let mut rows = b.rows::<PermitRow>().into_iter().map(|(_, one)| one);
    rows.find(|one| one.key.order == id)
        .expect("the attempt stands")
}

fn taken(b: &mut Bench, order: &str) -> (AttemptPhase, Option<usize>) {
    let permit = attempt(b, order);
    let account = permit.plan.as_ref().map(|offer| offer.account);
    let n = account.map(|account| b.accounts.iter().position(|one| one.id == account).unwrap());
    (permit.phase, n)
}

#[test]
fn one_key_is_one_order_of_one_person_under_a_rule_of_his() {
    let mut b = Bench::attested();
    let args = b.order_args("one");
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    let other = OrderSubmitArgs {
        workload_pin: id("another workload"),
        ..args.clone()
    };
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &other), words::BUSY);
    let rows = b.rows::<PermitRow>();
    assert_eq!(rows.len(), 1);
    let permit = &rows[0].1;
    assert_eq!(
        (permit.phase, permit.round, permit.trust),
        (AttemptPhase::Waiting, 0, CodeTrust::Own)
    );

    let member = b.v.let_in("member", Some(home()));
    assert_eq!(
        b.by(&member.key, verb::ORDER_SUBMIT, &args),
        words::NO_DRAW_RULE
    );
    let rule = DrawRulePutArgs {
        rule: id("rule-m"),
        ..b.rule_args(member.person.0)
    };
    assert_eq!(b.owner(verb::DRAW_RULE_PUT, &rule), words::RECORDED);
    // Another's rule is not his, and his order is another one than the Owner's of the same key.
    assert_eq!(
        b.by(&member.key, verb::ORDER_SUBMIT, &args),
        words::NO_DRAW_RULE
    );
    let his = OrderSubmitArgs {
        draw_rule: id("rule-m"),
        ..args.clone()
    };
    assert_eq!(b.by(&member.key, verb::ORDER_SUBMIT, &his), words::PLACED);
    let rows = b.rows::<PermitRow>();
    assert_eq!(rows.len(), 2);
    let foreign = rows
        .iter()
        .filter(|(_, one)| one.trust == CodeTrust::Foreign);
    assert_eq!(foreign.count(), 1);

    // He follows and ends what is his, and is not told that the other stands.
    let owners = OrderStatusArgs {
        v: V1,
        order: b.order_of("one"),
    };
    assert_eq!(
        b.by(&member.key, verb::ORDER_CANCEL, &cancel(owners.order)),
        words::NOT_FOUND
    );
    let of_the_member = rows
        .iter()
        .find(|(_, one)| one.actor == member.person.0)
        .unwrap()
        .1
        .key
        .order;
    assert_eq!(
        b.by(&member.key, verb::ORDER_CANCEL, &cancel(of_the_member)),
        words::CANCELLED
    );
}

fn cancel(order: core_pack_api::base::fingerprint::Id) -> OrderCancelArgs {
    OrderCancelArgs {
        v: V1,
        order,
        why: words::CANCELLED,
    }
}

#[test]
fn an_order_that_could_not_run_is_refused_with_the_reason() {
    let mut b = Bench::attested();
    let args = b.order_args("one");
    let mut word = |change: &dyn Fn(&mut OrderSubmitArgs)| {
        let mut args = args.clone();
        change(&mut args);
        b.owner(verb::ORDER_SUBMIT, &args)
    };
    assert_eq!(word(&|a| a.order_key.clear()), words::BAD_FORM);
    assert_eq!(word(&|a| a.order_key = vec![0; 257]), words::BAD_FORM);
    assert_eq!(word(&|a| a.purpose = "two\nlines".into()), words::BAD_FORM);
    assert_eq!(word(&|a| a.v = 2), words::BAD_FORM);
    assert_eq!(word(&|a| a.spec.ext.run_ms = 0), words::DEADLINE);
    assert_eq!(
        word(&|a| a.spec.ext.deadline = Moment(a.spec.ext.run_ms)),
        words::DEADLINE
    );
    assert_eq!(
        word(&|a| a.draw_rule = id("no such rule")),
        words::NO_DRAW_RULE
    );
    assert!(b.rows::<PermitRow>().is_empty());
    b.v.put_setting(key::ENABLED, Value::Bool(false));
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::OFF);
}

/// The loop chooses in one write with the locks on what is shared. Nothing leaves for a create, and no money is held.
#[test]
fn each_waiting_order_gets_one_account_and_an_account_one_order_at_a_time() {
    let mut b = Bench::attested();
    for name in ["one", "two", "three"] {
        let args = b.order_args(name);
        b.owner(verb::ORDER_SUBMIT, &args);
    }
    b.v.put_setting(key::ENABLED, Value::Bool(false));
    b.pass();
    assert!(
        b.rows::<PermitRow>()
            .iter()
            .all(|(_, one)| one.phase == AttemptPhase::Waiting)
    );
    assert_eq!(b.far.asked(On::Quote), 0);

    b.v.put_setting(key::ENABLED, Value::Bool(true));
    b.pass();
    let mut got: Vec<_> = ["one", "two", "three"]
        .map(|name| taken(&mut b, name))
        .into();
    got.sort_by_key(|(_, account)| *account);
    assert_eq!(
        got,
        [
            (AttemptPhase::Waiting, None),
            (AttemptPhase::Issuing, Some(0)),
            (AttemptPhase::Issuing, Some(1)),
        ]
    );
    let locked = b.rows::<DomainRow>();
    assert!(locked.iter().all(|(_, one)| one.locked_by.is_some()));
    for (_, permit) in b.rows::<PermitRow>() {
        let Some(offer) = &permit.plan else { continue };
        assert!(offer.bucket.is_some() && offer.pay.is_some() && offer.maximum > 0);
        let mine = locked
            .iter()
            .filter(|(_, one)| one.locked_by == Some(permit.key));
        let mine: Vec<_> = mine.map(|(_, one)| one.domain).collect();
        let mut sorted = permit.domains.clone();
        sorted.sort();
        assert_eq!((mine.len(), &permit.domains), (3, &sorted));
    }
    assert_eq!(b.far.asked(On::Create), 0);

    // A pass with nothing new writes nothing.
    let before = b.rows::<PermitRow>();
    b.pass();
    let after = b.rows::<PermitRow>();
    let versions = |rows: &[(core_pack_api::rows::store::Row, PermitRow)]| {
        rows.iter()
            .map(|(row, _)| row.version())
            .collect::<Vec<_>>()
    };
    assert_eq!(versions(&before), versions(&after));

    // The one that waits is told why, and takes over what another one gives up.
    let order = b.order_of("three");
    let seen: OrderStatusSeen = b.v.owner(
        verb::ORDER_STATUS,
        &OrderStatusArgs { v: V1, order },
        home(),
    );
    assert_eq!(seen.phase, AttemptPhase::Waiting);
    assert!(
        seen.blocked.iter().any(|why| why.word == words::BUSY),
        "{:?}",
        seen.blocked
    );
    let first = b.order_of("one");
    assert_eq!(
        b.owner(verb::ORDER_CANCEL, &cancel(first)),
        words::CANCELLED
    );
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Cancelled);
    b.pass();
    assert_eq!(taken(&mut b, "three").0, AttemptPhase::Issuing);
}

/// The line of the first account has no room: that is a denial, and the second account is asked. Once money is held
/// for an attempt nobody else is asked, however late it is, until the issuer gave the hold back.
#[test]
fn another_account_is_asked_after_a_denial_and_never_beside_a_hold() {
    let mut b = Bench::attested();
    let args = b.order_args("one");
    b.owner(verb::ORDER_SUBMIT, &args);
    b.pass();
    let permit = attempt(&mut b, "one");
    let (_, first) = taken(&mut b, "one");
    let first = first.unwrap();
    let line = b.accounts[first].line;
    let cap = |b: &mut Bench, cap| {
        b.v.put_setting_at(
            core_line::KEY_CAP,
            core_line::cap_place(&line),
            Value::Int(cap),
        );
    };
    cap(&mut b, 1);
    let paying = Paying::of(&mut b, &permit);
    assert_eq!(
        paying.hold(&mut b).map(drop),
        Err(core_pack_api::base::register::Name::new(
            "gate.meter_no_room"
        ))
    );
    b.pass();
    let permit = attempt(&mut b, "one");
    assert_eq!((permit.phase, permit.round), (AttemptPhase::Issuing, 1));
    assert_eq!(taken(&mut b, "one").1, Some(1 - first));
    assert_eq!(permit.rejected.len(), 1);
    assert_eq!(
        (permit.rejected[0].round, permit.rejected[0].word.clone()),
        (0, words::CAP_REACHED)
    );
    assert_eq!(permit.rejected[0].domain, id(&format!("billing-{first}")));
    let free = b
        .rows::<DomainRow>()
        .into_iter()
        .filter(|(_, one)| one.locked_by.is_none());
    assert_eq!(free.count(), 3);

    // Held, and never called: the attempt stays where it is, also past every cooldown.
    let paying = Paying::of(&mut b, &permit);
    paying.hold(&mut b).expect("the second line has room");
    cap(&mut b, 100_000_000);
    b.v.machine.later(HOUR);
    b.pass();
    assert_eq!(attempt(&mut b, "one"), permit);
    b.give_back(permit.effect.unwrap());
    b.pass();
    let again = attempt(&mut b, "one");
    assert_eq!((again.phase, again.round), (AttemptPhase::Issuing, 2));
    assert_eq!(taken(&mut b, "one").1, Some(first));
    assert_ne!(again.effect, permit.effect);
}

#[test]
fn an_order_whose_time_is_over_is_ended_and_frees_what_it_locked() {
    let mut b = Bench::attested();
    let args = b.order_args("one");
    b.owner(verb::ORDER_SUBMIT, &args);
    b.pass();
    b.v.machine.later(10 * HOUR);
    b.pass();
    let permit = attempt(&mut b, "one");
    assert_eq!(
        (permit.phase, permit.cancel),
        (AttemptPhase::Cancelled, Some(words::DEADLINE))
    );
    assert!(
        b.rows::<DomainRow>()
            .iter()
            .all(|(_, one)| one.locked_by.is_none())
    );
}

/// What the Owner takes back between the order and the pass lets nothing through.
#[test]
fn the_loop_holds_each_order_to_what_stands_now() {
    let blocked = |change: &dyn Fn(&mut Bench), args: &dyn Fn(&mut OrderSubmitArgs)| {
        let mut b = Bench::attested();
        let mut order = b.order_args("one");
        args(&mut order);
        assert_eq!(b.owner(verb::ORDER_SUBMIT, &order), words::PLACED);
        change(&mut b);
        b.pass();
        assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Waiting);
        let asked = OrderStatusArgs {
            v: V1,
            order: b.order_of("one"),
        };
        let seen: OrderStatusSeen = b.v.owner(verb::ORDER_STATUS, &asked, home());
        let mut words: Vec<_> = seen.blocked.into_iter().map(|why| why.word).collect();
        words.dedup();
        (words, b.far.asked(On::Quote))
    };
    let as_is: &dyn Fn(&mut OrderSubmitArgs) = &|_| {};
    let nothing: &dyn Fn(&mut Bench) = &|_| {};
    let revoke = |b: &mut Bench| {
        let owner = b.v.owner_person().0;
        let (row, _) = b
            .rows::<pack_compute_scheduler::forms::DrawRuleRow>()
            .remove(0);
        let off = DrawRulePutArgs {
            revoked: true,
            expected: Some(row.version()),
            ..b.rule_args(owner)
        };
        b.owner(verb::DRAW_RULE_PUT, &off);
    };
    assert_eq!(blocked(&revoke, as_is), (vec![words::NO_DRAW_RULE], 0));
    let nobody = |b: &mut Bench| {
        b.v.put_setting(key::PROVIDERS_ALLOWED, Value::List(Vec::new()))
    };
    assert_eq!(
        blocked(&nobody, as_is),
        (vec![words::PROVIDER_NOT_ALLOWED], 0)
    );
    let drain = |b: &mut Bench| {
        b.owner(
            verb::PROVIDER_DRAIN,
            &ProviderDrainArgs {
                v: V1,
                provider: STANDIN,
            },
        );
    };
    assert_eq!(blocked(&drain, as_is), (vec![words::ACCOUNT_OFF], 0));
    let bound = |a: &mut OrderSubmitArgs| {
        a.limits = Limits {
            machines: vec![id("node-gpu-1")],
            ..Limits::default()
        };
        a.class = OrderClass::Interactive;
    };
    assert_eq!(blocked(nothing, &bound), (vec![words::UNSUPPORTED], 0));
    let private = |a: &mut OrderSubmitArgs| {
        a.spec.ext.data_class = pack_compute_scheduler::names::data::PRIVATE
    };
    assert_eq!(blocked(nothing, &private), (vec![words::DATA_CLASS], 0));
}
