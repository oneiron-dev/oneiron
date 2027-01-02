//! Cash: nothing is paid before the Owner said yes to one exact offer and then paid it himself, and once (CS-7).

use crate::bench::*;
use crate::far::On;
use crate::pay::Paying;
use core_gate::types::{CallAnswer, HeldId};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{EndChoice, GrantKind, Holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_compute_scheduler::forms::rent::ComputeOffer;
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::stored;
use pack_compute_scheduler::forms::{
    AttemptPhase, BillUnit, BillUnitClass, CashYesRow, FundingTier, LeaseRow, MeterSource,
    PermitRow, V1,
};
use pack_compute_scheduler::names::{key, unit, verb, words};
use proofs_host::models::id;
use proofs_host::{KeyHandle, Reach, Reply, Unit, UnitClass};

const CAP: i64 = 4_000;

/// One account of credit that takes nothing new, one that costs cash, and an agent that may only propose.
struct Till {
    b: Bench,
    agent: KeyHandle,
}

impl Till {
    fn open() -> Till {
        let mut b = Bench::bare();
        let credit = b.policy_args();
        b.owner(verb::POLICY_PUT, &credit);
        let cash = PolicyPutArgs {
            policy: id("policy-cash"),
            cash_allowed: true,
            cash_cap: 5_000,
            per_act_max: 1_000,
            stop_new_floor: 0,
            end_all_floor: 0,
            ..credit
        };
        assert_eq!(b.owner(verb::POLICY_PUT, &cash), words::RECORDED);
        for n in 0..2 {
            let args = AccountBindArgs {
                enabled_for_create: n == 1,
                ..b.account_args(n)
            };
            b.owner(verb::ACCOUNT_BIND, &args);
        }
        let owner = b.v.owner_person();
        let cents = Unit::new(UnitClass::Cash, unit::USD_CENT);
        b.accounts[1].line = b.v.open_line_with_cap(owner, cents, home(), 100_000);
        for n in 0..2 {
            let mut args = BucketEnrollArgs {
                meter: MeterSource::Attested,
                ..b.bucket_args(n)
            };
            if n == 1 {
                args.funding = FundingTier::OnDemandCash {
                    billing_stop_proved: true,
                };
                args.granted = 100_000;
                args.policy = b.revision(stored::policy(&id("policy-cash"), 1));
                args.pay.as_mut().unwrap().unit = BillUnit {
                    class: BillUnitClass::Cash,
                    name: unit::USD_CENT,
                };
            }
            assert_eq!(b.owner(verb::BUCKET_ENROLL, &args), words::RECORDED);
        }
        let rule = DrawRulePutArgs {
            buckets: vec![id("bucket-0")],
            ..b.rule_args(owner.0)
        };
        b.owner(verb::DRAW_RULE_PUT, &rule);
        b.let_the_provider_in();
        b.v.put_setting(key::CASH_ENABLED, Value::Bool(true));
        b.v.put_setting(key::CASH_CAP, Value::Int(CAP));
        b.far.far().books.get_mut(WORKSPACES[1].1).unwrap().per_hour = 90;
        let agent = b.v.agent("proposer");
        b.v.give_of_kind(
            Holder::person(agent.person),
            None,
            &[verb::CASH_REQUEST],
            Reach::At(home()),
            GrantKind::Proposal {
                end: EndChoice::Default,
            },
        );
        Till {
            b,
            agent: agent.key,
        }
    }

    /// An order that nothing without cash fits: one offer waits.
    fn waiting() -> (Till, PermitRow) {
        let mut till = Till::open();
        let args = till.b.order_args("one");
        assert_eq!(till.b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
        till.b.pass();
        let permit = attempt(&mut till.b, "one");
        assert_eq!(permit.phase, AttemptPhase::AwaitYes);
        (till, permit)
    }

    fn ask_for(&mut self, permit: &PermitRow) -> CashRequest {
        let permit_rev = self.b.revision(stored::permit(&permit.key));
        CashRequest {
            v: V1,
            key: permit.key,
            round: permit.round,
            offer: permit.plan.clone().unwrap(),
            effect: permit.effect.unwrap(),
            owner: self.b.v.owner_person().0,
            auth_rev: permit_rev.clone(),
            permit_rev,
        }
    }

    /// The agent asks. Nothing is written and nothing held until somebody answers.
    fn ask(&mut self, ask: &CashRequest) -> HeldId {
        let said = self
            .b
            .v
            .call_as(&self.agent, verb::CASH_REQUEST, ask, home());
        let CallAnswer::Held { held, .. } = said else {
            panic!("the ask waits: {said:?}")
        };
        held
    }

    /// The Owner says yes to what was asked, and the ask runs.
    fn approve(&mut self, held: HeldId) -> Vec<Name> {
        self.b.v.answer_the_ask_of(held);
        let refused = self.b.v.ticks_and_refusals(4).1;
        refused.into_iter().map(|one| one.word).collect()
    }

    fn yes(&mut self) -> Option<CashYesRow> {
        self.b.rows::<CashYesRow>().pop().map(|(_, one)| one)
    }

    /// The Owner's own act that pays for the offer he said yes to.
    fn paying(&mut self, permit: &PermitRow) -> Paying {
        let yes = self.b.revision(stored::cash_yes(&permit.key, permit.round));
        Paying {
            verb: verb::LEASE_RENT_CASH_USD,
            yes: Some(yes),
            ..Paying::of(&mut self.b, permit)
        }
    }

    fn creates(&self) -> usize {
        self.b.far.asked(On::Create)
    }
}

#[test]
fn the_owner_says_yes_to_one_offer_and_pays_it_once() {
    let (mut till, permit) = Till::waiting();
    let ask = till.ask_for(&permit);
    let held = till.ask(&ask);
    till.b.pass();
    assert_eq!((till.yes(), till.creates()), (None, 0));
    assert_eq!(till.approve(held), Vec::<Name>::new());
    let yes = till.yes().expect("his yes");
    let owner = till.b.v.owner_person().0;
    assert_eq!(
        (yes.owner, yes.answerers, yes.consumed_by),
        (owner, vec![owner], None)
    );
    assert_eq!(Some(yes.effect), permit.effect);
    // A yes pays nothing: no money is held, no provider is asked.
    till.b.pass();
    assert_eq!(attempt(&mut till.b, "one"), permit);
    let effect = permit.effect.unwrap();
    let held = till
        .b
        .v
        .with_gate(|gate, times| gate.read_metered(effect, times));
    assert!(held.unwrap().is_none());
    assert_eq!(till.creates(), 0);

    let paying = till.paying(&permit);
    paying.pay(&mut till.b).expect("he pays");
    till.b.pass();
    assert_eq!(attempt(&mut till.b, "one").phase, AttemptPhase::Active);
    assert_eq!(till.creates(), 1);
    assert!(till.yes().unwrap().consumed_by.is_some());
    // The same yes again, in an act that names the rows as they stand now.
    let now = attempt(&mut till.b, "one");
    let again = till.paying(&now);
    assert!(again.pay(&mut till.b).is_err());
    let held = till.ask(&ask);
    assert_eq!(till.approve(held), [words::STALE_ROW]);
    till.b.pass();
    assert_eq!((till.creates(), till.b.rows::<LeaseRow>().len()), (1, 1));
}

/// Only an answer of the named Owner to somebody else's ask is a yes.
#[test]
fn nothing_but_the_owners_own_answer_is_a_yes() {
    let (mut till, permit) = Till::waiting();
    let ask = till.ask_for(&permit);
    // The Owner asks himself: nobody answered.
    let own = till.b.v.owner_answer(verb::CASH_REQUEST, &ask, home());
    assert!(!matches!(own, CallAnswer::Done { .. }), "{own:?}");
    // He says no.
    till.ask(&ask);
    let asks = till.b.v.open_asks();
    let of_it = asks.iter().find(|one| one.verb == Some(verb::CASH_REQUEST));
    till.b
        .v
        .answer_ask_with(of_it.expect("the ask"), Reply::Deny);
    till.b.v.ticks_and_refusals(4);
    assert_eq!(till.yes(), None);
    // He says yes to what names another as the one who pays.
    let other = CashRequest {
        owner: id("another"),
        ..ask.clone()
    };
    let held = till.ask(&other);
    assert_eq!(till.approve(held), [words::NO_YES]);
    // He pays with no yes at all.
    let permit_rev = ask.permit_rev.clone();
    let bare = Paying {
        verb: verb::LEASE_RENT_CASH_USD,
        yes: Some(permit_rev),
        ..Paying::of(&mut till.b, &permit)
    };
    assert_eq!(bare.pay(&mut till.b), Err(words::NO_YES));
    till.b.pass();
    assert_eq!((till.yes(), till.creates()), (None, 0));
}

/// Another offer is another offer, a cheaper one too. His yes to it is a yes to nothing.
#[test]
fn a_yes_to_another_offer_is_written_nowhere() {
    let (mut till, permit) = Till::waiting();
    let changes: [fn(&mut ComputeOffer); 9] = [
        |o| o.maximum -= 1,
        |o| o.maximum += 1,
        |o| o.workspace = id("x"),
        |o| o.class = "large".into(),
        |o| o.region = "there".into(),
        |o| o.facts.tariff = id("x"),
        |o| o.expires = Moment(o.expires.0 + 1),
        |o| o.ends_at = Moment(o.ends_at.0 + 1),
        |o| o.pay.as_mut().unwrap().line = id("x"),
    ];
    for change in changes {
        let mut ask = till.ask_for(&permit);
        change(&mut ask.offer);
        let held = till.ask(&ask);
        assert_eq!(till.approve(held), [words::OFFER_CHANGED]);
    }
    type Change = fn(&mut CashRequest);
    let changes: [(Change, Name); 4] = [
        (|a| a.effect = id("x"), words::OFFER_CHANGED),
        (|a| a.round += 1, words::BUSY),
        (|a| a.key.order = id("x"), words::NOT_FOUND),
        (|a| a.permit_rev.version = id("x"), words::STALE_ROW),
    ];
    for (change, word) in changes {
        let mut ask = till.ask_for(&permit);
        change(&mut ask);
        let held = till.ask(&ask);
        assert_eq!(till.approve(held), [word]);
    }
    assert_eq!((till.yes(), till.creates()), (None, 0));
}

/// With a yes in hand, an act that is not exactly it pays nothing.
#[test]
fn a_payment_that_is_not_exactly_the_yes_is_none() {
    type Change = fn(&mut Till, &mut Paying);
    let changes: [(Change, Name); 7] = [
        (|_, p| p.amount -= 1, words::LINE_MISMATCH),
        (|_, p| p.args.offer_digest = id("x"), words::OFFER_CHANGED),
        (|_, p| p.args.effect = id("x"), words::OFFER_CHANGED),
        (|_, p| p.args.round += 1, words::BUSY),
        (
            |_, p| p.yes.as_mut().unwrap().version = id("x"),
            words::STALE_ROW,
        ),
        // What the Owner took back since holds.
        (
            |t, _| t.b.v.put_setting(key::CASH_ENABLED, Value::Bool(false)),
            words::CASH_OFF,
        ),
        (
            |t, _| t.b.v.put_setting(key::CASH_CAP, Value::Int(1)),
            words::CAP_REACHED,
        ),
    ];
    side_by_side(changes, |(change, word)| {
        let (mut till, permit) = Till::waiting();
        let ask = till.ask_for(&permit);
        let held = till.ask(&ask);
        assert_eq!(till.approve(held), Vec::<Name>::new());
        let mut paying = till.paying(&permit);
        change(&mut till, &mut paying);
        assert_eq!(paying.pay(&mut till.b), Err(word.clone()), "{word}");
        till.b.v.ticks_and_refusals(2);
        assert_eq!(till.creates(), 0);
        assert_eq!(till.yes().unwrap().consumed_by, None);
    });
}

#[test]
fn what_the_owner_reads_is_the_waiting_offer_and_whether_it_still_stands() {
    let (mut till, permit) = Till::waiting();
    let args = CashExplainArgs {
        v: V1,
        key: permit.key,
        round: permit.round,
    };
    let quoted_at = permit.plan.as_ref().unwrap().quoted_at.0;
    // The provider's list, as it is at this moment of its own clock.
    let read = |till: &mut Till, listed_at: u64| -> AskExplained {
        till.b.far.far().now = listed_at;
        till.b.v.owner(verb::CASH_EXPLAIN, &args, home())
    };
    let seen = read(&mut till, quoted_at);
    assert!(seen.still_exact);
    assert_eq!(Some(&seen.offer), permit.plan.as_ref());
    assert_eq!(seen.cap_left, Some(CAP as u64));
    let why: Vec<_> = seen
        .why_not_free
        .iter()
        .flat_map(|one| &one.blocked)
        .collect();
    assert!(
        why.iter().any(|one| one.word == words::ACCOUNT_OFF),
        "{why:?}"
    );
    // Another moment in the offer is another offer, as much as another price is; what is shown is the one that waits.
    let later = read(&mut till, quoted_at + 1);
    assert_eq!((later.still_exact, &later.offer), (false, &seen.offer));
    assert!(read(&mut till, quoted_at).still_exact);
    let price = |till: &mut Till, per_hour| {
        let mut far = till.b.far.far();
        far.books.get_mut(WORKSPACES[1].1).unwrap().per_hour = per_hour;
    };
    price(&mut till, 80);
    let cheaper = read(&mut till, quoted_at);
    assert_eq!((cheaper.still_exact, &cheaper.offer), (false, &seen.offer));
    price(&mut till, 90);
    assert!(read(&mut till, quoted_at).still_exact);
    // The same offer under another revision of what the Owner set is another ask.
    let expected = Some(
        till.b
            .revision(stored::account(&STANDIN, &seen.offer.account))
            .version,
    );
    let bound = AccountBindArgs {
        max_open: 5,
        expected,
        ..till.b.account_args(1)
    };
    assert_eq!(till.b.owner(verb::ACCOUNT_BIND, &bound), words::RECORDED);
    assert!(!read(&mut till, quoted_at).still_exact);
}

/// Cash that the Owner did not open, or that is above what he opened, is not even asked for.
#[test]
fn no_offer_waits_where_cash_is_shut_or_above_its_cap() {
    let shut: [fn(&mut Bench); 2] = [
        |b| b.v.put_setting(key::CASH_ENABLED, Value::Bool(false)),
        |b| b.v.put_setting(key::CASH_CAP, Value::Int(10)),
    ];
    side_by_side(shut, |change| {
        let mut till = Till::open();
        change(&mut till.b);
        let args = till.b.order_args("one");
        till.b.owner(verb::ORDER_SUBMIT, &args);
        till.b.pass();
        assert_eq!(attempt(&mut till.b, "one").phase, AttemptPhase::Waiting);
        assert_eq!(till.creates(), 0);
    });
}

/// The Owner's bound on cash is one for the vault and the month: what one balance came to counts on another that was
/// opened after it.
#[test]
fn a_balance_opened_later_has_no_cash_of_its_own() {
    let (mut till, permit) = Till::waiting();
    let ask = till.ask_for(&permit);
    let held = till.ask(&ask);
    assert_eq!(till.approve(held), Vec::<Name>::new());
    till.paying(&permit).pay(&mut till.b).expect("he pays");
    till.b.pass();
    let spent = permit.plan.as_ref().unwrap().maximum;
    // Room for the one that is paid and for less than another.
    let cap = |till: &mut Till, cap: u64| {
        till.b
            .v
            .put_setting(key::CASH_CAP, Value::Int(i64::try_from(cap).unwrap()));
    };
    cap(&mut till, 2 * spent - 1);

    // The account that took the first takes no more; another, whose balance opens only now, would.
    let owner = till.b.v.owner_person();
    let cents = Unit::new(UnitClass::Cash, unit::USD_CENT);
    till.b.accounts[0].line = till.b.v.open_line_with_cap(owner, cents, home(), 100_000);
    for n in 0..2 {
        let account = stored::account(&STANDIN, &till.b.accounts[n].id);
        let bound = AccountBindArgs {
            enabled_for_create: n == 0,
            expected: Some(till.b.revision(account).version),
            ..till.b.account_args(n)
        };
        assert_eq!(till.b.owner(verb::ACCOUNT_BIND, &bound), words::RECORDED);
    }
    let credit = till.b.bucket_args(0);
    let mut later = BucketEnrollArgs {
        meter: MeterSource::Attested,
        funding: FundingTier::OnDemandCash {
            billing_stop_proved: true,
        },
        granted: 100_000,
        opens_at: Moment(till.b.v.now()),
        policy: till.b.revision(stored::policy(&id("policy-cash"), 1)),
        expected: Some(
            till.b
                .revision(stored::bucket(&credit.bucket, &credit.period))
                .version,
        ),
        ..credit
    };
    later.pay.as_mut().unwrap().unit = BillUnit {
        class: BillUnitClass::Cash,
        name: unit::USD_CENT,
    };
    assert_eq!(till.b.owner(verb::BUCKET_ENROLL, &later), words::RECORDED);
    let login = WORKSPACES[0].1;
    till.b.far.far().books.get_mut(login).unwrap().per_hour = 90;

    let args = till.b.order_args("two");
    assert_eq!(till.b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    till.b.pass();
    assert_eq!(attempt(&mut till.b, "two").phase, AttemptPhase::Waiting);
    cap(&mut till, 3 * spent);
    till.b.pass();
    let second = attempt(&mut till.b, "two");
    assert_eq!(second.phase, AttemptPhase::AwaitYes);
    assert_eq!(second.plan.unwrap().account, till.b.accounts[0].id);
}

/// Each offer that waits for a yes is looked at again in every pass, and its row stays as it is, since the yes names it:
/// the order behind them has its quote all the same.
#[test]
fn offers_that_await_a_yes_starve_no_order_behind_them() {
    let mut till = Till::open();
    for n in 0..33 {
        let mut args = till.b.order_args(&format!("order-{n}"));
        args.spec.resources.memory_mib += n;
        assert_eq!(till.b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
        till.b.v.machine.later(1);
    }
    till.b.pass();
    let asked_for = |till: &mut Till| {
        let all = till.b.rows::<PermitRow>().into_iter();
        let of_it = all.filter(|(_, one)| one.phase == AttemptPhase::AwaitYes);
        of_it
            .map(|(row, one)| (one.key.order, row.version()))
            .collect::<Vec<_>>()
    };
    let before = asked_for(&mut till);
    assert_eq!(before.len(), 32);
    assert_eq!(
        attempt(&mut till.b, "order-32").phase,
        AttemptPhase::Waiting
    );
    till.b.pass();
    let after = asked_for(&mut till);
    assert_eq!(after.len(), 33);
    assert!(before.iter().all(|one| after.contains(one)));
}
