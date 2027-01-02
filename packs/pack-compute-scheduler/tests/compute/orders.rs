//! An order becomes one attempt, and the loop chooses for it: one place at a time, the next only once the first
//! surely holds nothing (CS-1, CS-8, CS-9).

use crate::bench::*;
use crate::far::On;
use crate::pay::Paying;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::{
    AttemptPhase, CodeTrust, DomainRow, DrawRuleRow, FundingTier, Limits, MeterSource, OrderClass,
    PermitRow, V1, stored::ANY_SKU,
};
use pack_compute_scheduler::names::{key, verb, words};
use proofs_host::models::id;

fn taken(b: &mut Bench, order: &str) -> (AttemptPhase, Option<usize>) {
    let permit = attempt(b, order);
    let account = permit.plan.as_ref().map(|offer| offer.account);
    let n = account.map(|account| b.accounts.iter().position(|one| one.id == account).unwrap());
    (permit.phase, n)
}

#[test]
fn one_key_is_one_order_of_one_person_under_a_rule_of_his() {
    let mut b = Bench::attested();
    // A workload that nobody pinned here is foreign code, whoever names it.
    let unpinned = b.order_args("unpinned");
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &unpinned), words::PLACED);
    assert_eq!(attempt(&mut b, "unpinned").trust, CodeTrust::Foreign);

    let mut args = b.order_args("one");
    args.workload_pin = b.pinned("none");
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    let other = OrderSubmitArgs {
        workload_pin: id("another workload"),
        ..args.clone()
    };
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &other), words::BUSY);
    assert_eq!(b.rows::<PermitRow>().len(), 2);
    let permit = attempt(&mut b, "one");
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
    assert_eq!(rows.len(), 3);
    let foreign = rows
        .iter()
        .filter(|(_, one)| one.trust == CodeTrust::Foreign);
    assert_eq!(foreign.count(), 2);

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
    type Change<T> = fn(&mut T);
    let blocked = |change: Change<Bench>, args: Change<OrderSubmitArgs>| {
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
        // The work is fenced in, so no owned machine takes it.
        words.retain(|word| *word != words::ISOLATION);
        words.dedup();
        (words, b.far.asked(On::Quote))
    };
    let as_is: Change<OrderSubmitArgs> = |_| {};
    let nothing: Change<Bench> = |_| {};
    let mut cases: Vec<(Change<Bench>, Change<OrderSubmitArgs>, _)> = Vec::new();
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
    cases.push((revoke, as_is, words::NO_DRAW_RULE));
    let nobody = |b: &mut Bench| {
        b.v.put_setting(key::PROVIDERS_ALLOWED, Value::List(Vec::new()))
    };
    cases.push((nobody, as_is, words::PROVIDER_NOT_ALLOWED));
    let drain = |b: &mut Bench| {
        b.owner(
            verb::PROVIDER_DRAIN,
            &ProviderDrainArgs {
                v: V1,
                provider: STANDIN,
            },
        );
    };
    cases.push((drain, as_is, words::ACCOUNT_OFF));
    let bound = |a: &mut OrderSubmitArgs| {
        a.limits = Limits {
            machines: vec![id("node-gpu-1")],
            ..Limits::default()
        };
        a.class = OrderClass::Interactive;
    };
    cases.push((nothing, bound, words::UNSUPPORTED));
    let private = |a: &mut OrderSubmitArgs| {
        a.spec.ext.data_class = pack_compute_scheduler::names::data::PRIVATE
    };
    cases.push((nothing, private, words::DATA_CLASS));
    side_by_side(cases, |(change, args, word)| {
        assert_eq!(blocked(change, args), (vec![word], 0));
    });
}

/// The two accounts are two names of one quota: one attempt at a time is placed on it, whichever balance would pay, and
/// what one lets go the other takes.
#[test]
fn two_accounts_of_one_quota_take_one_order_at_a_time() {
    let attested = |bucket: &mut BucketEnrollArgs| {
        bucket.meter = pack_compute_scheduler::forms::MeterSource::Attested;
    };
    let mut b = Bench::enrolled_with(|account| account.quota_domain = id("quota"), attested);
    for name in ["one", "two"] {
        let args = b.order_args(name);
        assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    }
    b.pass();
    b.pass();
    let issuing =
        |b: &mut Bench| ["one", "two"].map(|name| attempt(b, name).phase == AttemptPhase::Issuing);
    let first = issuing(&mut b);
    assert!(first[0] != first[1], "{first:?}");
    let quota = |b: &mut Bench| {
        let all = b.rows::<DomainRow>().into_iter().map(|(_, one)| one);
        let mut of_it = all.filter(|one| one.domain == id("quota"));
        (of_it.next().unwrap().locked_by, of_it.count())
    };
    let (holder, others) = quota(&mut b);
    let (taken, waits) = match first[0] {
        true => ("one", "two"),
        false => ("two", "one"),
    };
    assert_eq!((holder, others), (Some(attempt(&mut b, taken).key), 0));
    let order = b.order_of(taken);
    assert_eq!(
        b.owner(verb::ORDER_CANCEL, &cancel(order)),
        words::CANCELLED
    );
    b.pass();
    assert_eq!(attempt(&mut b, waits).phase, AttemptPhase::Issuing);
    assert_eq!(quota(&mut b).0, Some(attempt(&mut b, waits).key));
}

/// The Gate knows no money of a chosen attempt: its issuer may be reserving it, so nobody else is asked, also once the
/// offer is long over. What is taken back then stays to be found until no issuer can reserve for it.
#[test]
fn silence_about_money_asks_nobody_else_and_hides_nothing() {
    let mut b = Bench::attested();
    let args = b.order_args("one");
    b.owner(verb::ORDER_SUBMIT, &args);
    b.pass();
    let permit = attempt(&mut b, "one");
    assert_eq!(permit.phase, AttemptPhase::Issuing);
    let offer = permit.plan.clone().unwrap();
    let past = offer.latest_accept.0 + 60_000 - b.v.now();
    b.later(past);
    b.pass();
    assert_eq!(attempt(&mut b, "one"), permit);

    let args = b.order_args("two");
    b.owner(verb::ORDER_SUBMIT, &args);
    b.pass();
    let permit = attempt(&mut b, "two");
    assert_eq!(permit.phase, AttemptPhase::Issuing);
    let (paying, order) = (Paying::of(&mut b, &permit), b.order_of("two"));
    let held = paying.hold(&mut b).expect("the issuer was reserving");
    assert_eq!(
        b.owner(verb::ORDER_CANCEL, &cancel(order)),
        words::CANCELLED
    );
    assert!(paying.call(&mut b, &held).is_err());
    b.later(HOUR);
    b.pass();
    let left = attempt(&mut b, "two");
    assert_eq!(left.phase, AttemptPhase::Cancelled);
    assert_eq!(
        (left.effect, &left.domains),
        (permit.effect, &permit.domains)
    );
    b.give_back(permit.effect.unwrap());
    b.pass();
    assert!(attempt(&mut b, "two").domains.is_empty());
    assert_eq!(b.far.asked(On::Create), 0);
}

/// The most requests for a quote one pass makes.
const QUOTES: usize = 32;

/// So many orders of this class that are too large for every account, each asked for apart, and after them one that
/// fits; then a pass, whose quotes end before that one.
fn crowd(b: &mut Bench, class: OrderClass, too_large: u64) {
    for n in 0..too_large {
        let mut args = b.order_args(&format!("large-{n}"));
        args.class = class;
        args.spec.resources.memory_mib = (1 << 20) + n;
        assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    }
    b.v.machine.later(1);
    let args = b.order_args("fits");
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    b.pass();
    assert_eq!(b.far.asked(On::Quote), QUOTES);
    assert_eq!(attempt(b, "fits").phase, AttemptPhase::Waiting);
}

/// The next pass has a quote for the one that fits, and the others still wait.
fn only_the_one_that_fits_is_placed(b: &mut Bench) -> Option<usize> {
    b.pass();
    let (phase, account) = taken(b, "fits");
    assert_eq!(phase, AttemptPhase::Issuing);
    let fits = b.order_of("fits");
    let mut others = b.rows::<PermitRow>().into_iter().map(|(_, one)| one);
    assert!(others.all(|one| one.key.order == fits || one.phase == AttemptPhase::Waiting));
    account
}

/// With one account to ask, whichever of the two it is.
fn one_account(open: usize) -> Bench {
    Bench::enrolled_with(
        |account| account.enabled_for_create = account.label == WORKSPACES[open].0,
        |bucket| bucket.meter = MeterSource::Attested,
    )
}

/// Orders nobody can serve use up the quotes of a pass, and not of the next one as well.
#[test]
fn orders_that_fit_nowhere_starve_none_behind_them() {
    side_by_side([0, 1], |open| {
        let mut b = one_account(open);
        crowd(&mut b, OrderClass::Normal, 33);
        assert_eq!(only_the_one_that_fits_is_placed(&mut b), Some(open));
    });
}

#[test]
fn orders_of_a_higher_class_that_fit_nowhere_starve_no_lower_one() {
    let mut b = Bench::attested();
    crowd(&mut b, OrderClass::Interactive, 16);
    only_the_one_that_fits_is_placed(&mut b);
}

/// One order has more to ask than a pass has quotes: it goes on to the last chain, and leaves the rest of that pass to
/// the order behind it.
#[test]
fn a_search_longer_than_a_pass_ends_and_lets_the_next_order_ask() {
    let mut b = one_account(0);
    let mut buckets = vec![id("bucket-0")];
    for n in 1..40 {
        let mut more = b.bucket_args(0);
        more.bucket = id(&format!("more-{n}"));
        more.chain = id(&format!("chain-of-more-{n}"));
        more.meter = MeterSource::Attested;
        // Credit that ends at another moment is asked for apart.
        more.funding = FundingTier::PromoGrant {
            expires_at: Moment(more.closes_at.0 + n),
            sku_policy: ANY_SKU,
        };
        assert_eq!(b.owner(verb::BUCKET_ENROLL, &more), words::RECORDED);
        buckets.push(more.bucket);
    }
    let owner = b.v.owner_person().0;
    let (row, _) = b.rows::<DrawRuleRow>().remove(0);
    let rule = DrawRulePutArgs {
        buckets,
        expected: Some(row.version()),
        ..b.rule_args(owner)
    };
    assert_eq!(b.owner(verb::DRAW_RULE_PUT, &rule), words::RECORDED);
    crowd(&mut b, OrderClass::Normal, 1);
    assert!(attempt(&mut b, "large-0").quotes_from > 0);
    only_the_one_that_fits_is_placed(&mut b);
    assert_eq!(attempt(&mut b, "large-0").quotes_from, 0);
}
