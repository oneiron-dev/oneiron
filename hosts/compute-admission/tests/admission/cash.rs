//! Cash (CS-7): the Owner says yes in person to one exact offer, and then pays it in person, once. Whatever is not that
//! holds nothing and sends nothing.

use crate::bench::*;
use crate::pay::Paying;
use core_checkin::{AskRow, AskState, Reply, SettledBy, TABLE_ASK};
use core_gate::types::{CallAnswer, CallId, HeldId};
use core_gate_read::judge::held_of;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{EndChoice, GrantKind, Holder};
use core_pack_api::decls::setting::Value;
use core_people::PersonId;
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use forms_compute::encode;
use forms_compute::names::{key, unit, verb, words};
use host_compute_admission::{Admitted, admit_cash};
use pack_budget_presets::policy::{Class, Kind};
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::stored;
use pack_compute_scheduler::forms::*;
use proofs_host::models::id;
use proofs_host::{KeyHandle, Reach, UnitClass};

const CAP: i64 = 4_000;

/// One account of credit that takes nothing new, one that costs cash, and an agent that may only propose.
pub struct Till {
    pub b: Bench,
    agent: (KeyHandle, PersonId),
}

impl Till {
    fn open() -> Till {
        let mut b = Bench::bare();
        b.accounts[1].line = b.line(UnitClass::Cash, unit::USD_CENT, Some(100_000));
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
            assert_eq!(b.owner(verb::ACCOUNT_BIND, &args), words::RECORDED);
            let mut args = b.bucket_args(n);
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
        let rule = b.rule_args(&["bucket-0"]);
        assert_eq!(b.owner(verb::DRAW_RULE_PUT, &rule), words::RECORDED);
        b.let_the_provider_in();
        b.v.put_setting(key::CASH_ENABLED, Value::Bool(true));
        b.v.put_setting(key::CASH_CAP, Value::Int(CAP));
        b.sign(Class::Cash, Kind::Authority, CAP as u64);
        b.far.far().books.get_mut(WORKSPACES[1].1).unwrap().per_hour = 90;
        let agent = b.v.agent("proposer");
        let kind = GrantKind::Proposal {
            end: EndChoice::Default,
        };
        let (who, at) = (Holder::person(agent.person), Reach::At(home()));
        b.v.give_of_kind(who, None, &[verb::CASH_REQUEST], at, kind);
        let agent = (agent.key, agent.person);
        Till { b, agent }
    }

    /// An order that nothing without cash fits: one offer waits.
    pub fn waiting() -> (Till, PermitRow) {
        let mut till = Till::open();
        let args = till.b.order_args("one");
        assert_eq!(till.b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
        till.b.pass();
        let permit = till.b.attempt("one");
        assert_eq!(permit.phase, AttemptPhase::AwaitYes);
        (till, permit)
    }

    /// The same, and the Owner's yes to it.
    fn said_yes() -> (Till, PermitRow) {
        let (mut till, permit) = Till::waiting();
        let ask = till.request(&permit);
        let held = till.ask(&ask);
        till.answer(held);
        assert!(till.yes().is_some());
        (till, permit)
    }

    fn request(&mut self, permit: &PermitRow) -> CashRequest {
        CashRequest {
            v: V1,
            key: permit.key,
            round: permit.round,
            offer: permit.plan.clone().unwrap(),
            effect: permit.effect.unwrap(),
            owner: self.b.v.owner_person().0,
            auth_rev: self.b.limit_rev(),
            permit_rev: self.b.revision(stored::permit(&permit.key)),
        }
    }

    /// The agent asks. Nothing is written and nothing held until somebody answers.
    fn ask(&mut self, ask: &CashRequest) -> HeldId {
        let said = self
            .b
            .v
            .call_as(&self.agent.0, verb::CASH_REQUEST, ask, home());
        let CallAnswer::Held { held, .. } = said else {
            panic!("the ask waits: {said:?}")
        };
        held
    }

    /// The Owner says yes, this once, to what was asked, and the ask runs.
    fn answer(&mut self, held: HeldId) {
        self.b.v.answer_the_ask_of(held);
        assert_eq!(self.b.v.ticks_and_refusals(4).1, vec![]);
    }

    fn yes(&mut self) -> Option<CashYesRow> {
        self.b.rows::<CashYesRow>().pop()
    }

    fn yes_at(permit: &PermitRow) -> RowKey {
        stored::cash_yes(&permit.key, permit.round)
    }

    /// The Owner pays on the yes as it stands, or on a version of it that never stood.
    fn pays(&mut self, permit: &PermitRow) -> Result<Admitted, Name> {
        let row = Till::yes_at(permit);
        let found = self
            .b
            .v
            .with_gate(|gate, _| gate.store_snapshot().get(&row));
        let version = found.map_or(id("no version"), |row| row.version());
        self.pays_on(permit, Revision { row, version })
    }

    fn pays_on(&mut self, permit: &PermitRow, yes: Revision) -> Result<Admitted, Name> {
        let done = self
            .b
            .issuer(|gate, times, proof| admit_cash(gate, &permit.key, &yes, times, proof));
        done.map_err(|refusal| refusal.word)
    }

    /// The ask behind the yes, rewritten.
    fn forge_ask(&mut self, change: impl FnOnce(&mut AskRow)) {
        let call = CallId(self.yes().expect("the yes").request_act);
        let at = self.b.v.with_gate(|gate, _| {
            let mut rows = gate.store_snapshot().scan(&TABLE_ASK, b"").into_iter();
            let is = |ask: AskRow| ask.act.held_act == held_of(call).0;
            let of_it = rows.find(|(_, row)| row.read().is_some_and(is));
            RowKey::new(TABLE_ASK, of_it.expect("the ask stands").0)
        });
        self.b.rewrite(&at, |row| {
            let mut ask = row.read().expect("it reads");
            change(&mut ask);
            encode(&ask)
        });
    }
}

#[test]
fn an_agent_asks_the_owner_says_yes_once_and_pays_once() {
    let (mut till, permit) = Till::waiting();
    let ask = till.request(&permit);
    let held = till.ask(&ask);
    till.b.pass();
    assert_eq!(till.yes(), None);
    till.answer(held);
    let owner = till.b.v.owner_person().0;
    let yes = till.yes().expect("the yes");
    assert_eq!((yes.owner, yes.answerers), (owner, vec![owner]));
    // A yes pays nothing by itself, whoever ticks.
    let report = till.b.pump();
    assert_eq!((report.admitted, report.missed), (vec![], vec![]));
    till.b.nothing_moved();

    let (effect, most) = (
        permit.effect.unwrap(),
        permit.plan.as_ref().unwrap().maximum,
    );
    let seen = till.b.revision(Till::yes_at(&permit));
    assert_eq!(till.pays(&permit), Ok(Admitted::Claimed { effect }));
    assert_eq!(till.b.on_line(1), (Some(100_000), most, 0));
    // Paid already: neither the yes as it was nor as it is now pays again, before the create and after it.
    assert_eq!(till.pays_on(&permit, seen.clone()), Err(words::BUSY));
    till.b.pass();
    assert_eq!(till.b.attempt("one").phase, AttemptPhase::Active);
    assert!(till.yes().unwrap().consumed_by.is_some());
    assert_eq!(till.pays_on(&permit, seen), Err(words::BUSY));
    assert_eq!(till.pays(&permit), Err(words::BUSY));
    till.b.pass();
    assert_eq!((till.b.creates(), till.b.holds().len()), (1, 1));

    let made = till.b.made(effect);
    till.b.finish(&made);
    // The service posts in credit alone. What is no amount in cents charges none, and the whole hold stays.
    assert!(till.b.made(effect).bad_posting.is_some());
    assert_eq!(till.b.pump().recovered.in_doubt, [effect]);
    assert_eq!(till.b.on_line(1), (Some(100_000), most, 0));
}

/// Nobody answered, or the answer was another one: there is no yes to pay on.
#[test]
fn without_one_answer_to_this_one_ask_nothing_is_paid() {
    side_by_side(
        [None, Some(Reply::Deny), Some(Reply::StopAsking)],
        |reply| {
            let (mut till, permit) = Till::waiting();
            let ask = till.request(&permit);
            till.ask(&ask);
            if let Some(reply) = reply {
                let asks = till.b.v.open_asks();
                let of_it = asks.iter().find(|one| one.verb == Some(verb::CASH_REQUEST));
                till.b.v.answer_ask_with(of_it.expect("the ask"), reply);
            }
            till.b.v.ticks_and_refusals(4);
            let said = till.pays(&permit);
            let no = [Err(words::NO_YES), Err(words::NOT_FOUND)];
            assert!(no.contains(&said), "{reply:?}: {said:?}");
            till.b.nothing_moved();
        },
    );
}

/// The yes stands and its ask is not what the pack took it for.
#[test]
fn an_ask_that_was_not_answered_once_in_person_is_no_yes() {
    type Change = fn(&mut AskRow, PersonId);
    let cases: [Change; 13] = [
        |ask, _| ask.settlement.as_mut().unwrap().reply = Reply::StopAsking,
        |ask, _| ask.settlement.as_mut().unwrap().reply = Reply::ApproveAlways,
        |ask, _| ask.settlement.as_mut().unwrap().how = SettledBy::Silence,
        |ask, _| ask.settlement.as_mut().unwrap().how = SettledBy::Window,
        |ask, _| ask.settlement.as_mut().unwrap().proof = None,
        |ask, _| ask.settlement.as_mut().unwrap().effect = id("x"),
        |ask, _| ask.settlement.as_mut().unwrap().by.clear(),
        |ask, agent| ask.settlement.as_mut().unwrap().by.push(agent),
        |ask, _| ask.settlement = None,
        |ask, _| ask.window_passed = true,
        |ask, agent| {
            ask.objections.insert(agent);
        },
        |ask, _| ask.state = AskState::Bound,
        // The one who answered is the one who asked.
        |ask, _| ask.asker = ask.settlement.as_ref().unwrap().by[0],
    ];
    side_by_side(cases.into_iter().enumerate(), |(n, change)| {
        let (mut till, permit) = Till::said_yes();
        let agent = till.agent.1;
        till.forge_ask(|ask| change(ask, agent));
        assert_eq!(till.pays(&permit), Err(words::NO_YES), "case {n}");
        till.b.nothing_moved();
    });
}

/// An agent that answers in the Owner's name, in the ask and in the yes alike.
#[test]
fn an_agents_answer_is_no_yes() {
    let (mut till, permit) = Till::said_yes();
    let agent = till.agent.1;
    till.forge_ask(|ask| ask.settlement.as_mut().unwrap().by = vec![agent]);
    let at = Till::yes_at(&permit);
    till.b
        .forge::<CashYesRow>(&at, |yes| yes.answerers = vec![agent.0]);
    assert_eq!(till.pays(&permit), Err(words::NO_YES));
    till.forge_ask(|ask| {
        let by = &mut ask.settlement.as_mut().unwrap().by;
        by.push(PersonId(id("nobody")));
    });
    assert_eq!(till.pays(&permit), Err(words::NO_YES));
    till.b.nothing_moved();
}

#[test]
fn a_yes_that_is_not_exactly_this_one_pays_nothing() {
    type Change = fn(&mut CashYesRow);
    let cases: [(Change, Name); 8] = [
        (|yes| yes.consumed_by = Some(id("an act")), words::YES_USED),
        (|yes| yes.offer_digest = id("x"), words::NO_YES),
        (|yes| yes.effect = id("x"), words::NO_YES),
        (|yes| yes.round += 1, words::STALE_ROW),
        (|yes| yes.key.attempt += 1, words::STALE_ROW),
        (|yes| yes.owner = id("x"), words::NO_YES),
        (|yes| yes.expires = Moment(1), words::NO_YES),
        (|yes| yes.request_act = id("x"), words::NO_YES),
    ];
    side_by_side(cases.into_iter().enumerate(), |(n, (change, word))| {
        let (mut till, permit) = Till::said_yes();
        // Its key is made of what it is to: kept where the yes of this round stands.
        let at = Till::yes_at(&permit);
        till.b.rewrite(&at, |row| {
            use stored::Kept;
            let mut yes = CashYesRow::of(row).unwrap();
            change(&mut yes);
            yes.draft(row.place).stamped(&row.stamp).1.body
        });
        assert_eq!(till.pays(&permit), Err(word), "case {n}");
        till.b.nothing_moved();
    });
}

/// What changed after the yes, or was never so.
#[test]
fn a_yes_pays_only_while_everything_it_was_given_under_stands() {
    type Change = fn(&mut Till, &PermitRow);
    let cases: [(Change, Name); 8] = [
        (
            |t, _| t.b.v.put_setting(key::CASH_ENABLED, Value::Bool(false)),
            words::CASH_OFF,
        ),
        (
            |t, _| t.b.v.put_setting(key::CASH_CAP, Value::Int(1)),
            words::CAP_REACHED,
        ),
        (|t, _| t.b.cap(t.b.accounts[1].line, 1), words::CAP_REACHED),
        (
            |t, _| t.b.sign(Class::Cash, Kind::Pause, 0),
            words::STOP_NEW,
        ),
        // Another limit, though it is as high: the yes was to what stood then.
        (
            |t, _| t.b.sign(Class::Cash, Kind::Authority, CAP as u64),
            words::NO_YES,
        ),
        (
            |t, _| t.b.sign(Class::Cash, Kind::Authority, 1),
            words::CAP_REACHED,
        ),
        // A cheaper offer, of which the permit now says that it was chosen.
        (
            |t, permit| {
                let at = stored::permit(&permit.key);
                t.b.forge::<PermitRow>(&at, |one| {
                    let offer = one.plan.as_mut().unwrap();
                    offer.maximum -= 1;
                    let digest = kit::idem::offer_digest(offer);
                    one.effect = Some(kit::idem::effect_id(&one.key, one.round, &digest));
                });
            },
            words::NO_YES,
        ),
        // The same offer in a permit that was written since.
        (
            |t, permit| {
                let at = stored::permit(&permit.key);
                t.b.forge::<PermitRow>(&at, |one| one.order_version += 1);
            },
            words::NO_YES,
        ),
    ];
    side_by_side(cases.into_iter().enumerate(), |(n, (change, word))| {
        let (mut till, permit) = Till::said_yes();
        change(&mut till, &permit);
        assert_eq!(till.pays(&permit), Err(word), "case {n}");
        till.b.nothing_moved();
    });
}

/// The act names the version the Owner saw. And a yes that was asked for under no signed limit is under none.
#[test]
fn another_version_and_an_ask_under_no_limit_pay_nothing() {
    let (mut till, permit) = Till::said_yes();
    let row = Till::yes_at(&permit);
    let version = id("another version");
    let said = till.pays_on(&permit, Revision { row, version });
    assert_eq!(said, Err(words::STALE_ROW));
    till.b.nothing_moved();

    let (mut till, permit) = Till::waiting();
    let mut ask = till.request(&permit);
    ask.auth_rev = ask.permit_rev.clone();
    let held = till.ask(&ask);
    till.answer(held);
    assert!(till.yes().is_some(), "the pack alone takes it");
    assert_eq!(till.pays(&permit), Err(words::NO_YES));
    till.b.nothing_moved();
}

/// Two Owners must answer. The one who pays gives a standing yes, the other one this yes: together no yes to this act.
#[test]
fn a_quorum_with_a_standing_answer_in_it_is_no_yes() {
    side_by_side([Reply::StopAsking, Reply::ApproveOnce], |payers| {
        let (mut till, permit) = Till::waiting();
        let other = till.b.v.let_in_owner("another Owner");
        let two = Value::Int(2);
        till.b
            .v
            .put_setting(core_checkin::keys::QUORUM_HOLDERS, two);
        till.b.pass();
        assert_eq!(till.b.attempt("one"), permit, "the offer still waits");
        let ask = till.request(&permit);
        let held = till.ask(&ask);
        let asks = till.b.v.open_asks();
        let of_it = asks.iter().find(|one| one.verb == Some(verb::CASH_REQUEST));
        till.b.v.answer_ask_with(of_it.expect("the ask"), payers);
        till.b.v.ticks_and_refusals(1);
        assert_eq!(till.yes(), None, "one of two is no quorum");
        till.b.v.answer_the_ask_as(Some(other.key), held);
        till.b.v.ticks_and_refusals(4);
        assert_eq!(till.yes().expect("the pack takes both").answerers.len(), 2);
        let said = till.pays(&permit);
        if payers == Reply::ApproveOnce {
            assert!(matches!(said, Ok(Admitted::Claimed { .. })), "{said:?}");
        } else {
            assert_eq!(said, Err(words::NO_YES));
            till.b.nothing_moved();
        }
    });
}

/// A stop after the cash was held and before it was paid, and the attempt goes on to another offer: what was held for the
/// old one comes back, unless an answer may still run its act.
#[test]
fn cash_held_for_an_offer_that_was_left_comes_back() {
    let cases = [
        (None, true),
        (Some(AskState::Spent), true),
        (Some(AskState::LetGo), true),
        (Some(AskState::Open), false),
    ];
    side_by_side(cases, |(asked, back)| {
        let (mut till, permit) = Till::said_yes();
        let effect = permit.effect.unwrap();
        let mut paying = Paying::of(&mut till.b, &permit);
        paying.verb = verb::LEASE_RENT_CASH_USD;
        paying.yes = Some(till.b.revision(Till::yes_at(&permit)));
        paying.hold(&mut till.b).expect("it is held for");
        till.b.v.reopen();
        let plan = permit.plan.as_ref().unwrap();
        let over = plan.expires.min(plan.latest_accept).0;
        till.b.later(over - till.b.v.now());
        assert_ne!(till.b.attempt("one").effect, Some(effect));
        if let Some(state) = asked {
            let act = till.b.read(effect).unwrap().hold.held_for.id();
            till.forge_ask(|ask| {
                ask.act.held_act = held_of(CallId(act)).0;
                ask.state = state;
            });
        }
        let most = permit.plan.as_ref().unwrap().maximum;
        assert_eq!(till.b.on_line(1).1, most);
        assert_eq!(till.b.inspect().open.len(), 1);
        let found = till.b.pump().recovered;
        if back {
            assert_eq!((found.closed, found.in_doubt), (vec![effect], vec![]));
            till.b.nothing_held();
        } else {
            assert_eq!((found.closed, found.in_doubt), (vec![], vec![effect]));
            assert_eq!(till.b.on_line(1).1, most);
        }
        assert_eq!(till.b.creates(), 0);
    });
}

/// The yes is good; the one who pays on it is not the Owner.
#[test]
fn an_agent_cannot_pay_on_the_owners_yes() {
    let (mut till, permit) = Till::said_yes();
    let yes = till.b.revision(Till::yes_at(&permit));
    let proof = till.b.v.signer(till.agent.0);
    let done = till
        .b
        .v
        .with_gate(|gate, times| admit_cash(gate, &permit.key, &yes, times, &proof));
    assert!(!matches!(done, Ok(Admitted::Claimed { .. })), "{done:?}");
    till.b.v.ticks_and_refusals(3);
    assert_eq!(till.b.creates(), 0);
    till.b.pump();
    till.b.nothing_held();
    assert_eq!(till.yes().unwrap().consumed_by, None);
}
