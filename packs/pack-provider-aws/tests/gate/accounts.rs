//! Who is answered, and for which account.

use crate::aws::{Fault, KEYS, OWNERS, On};
use crate::bench::{Bench, home};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use forms_compute::names::op;
use forms_compute::rent::*;
use pack_provider_aws::forms::{AccountRow, AccountSeen, ConnectArgs};
use pack_provider_aws::{verbs, words};
use proofs_host::models::id;
use proofs_host::refused;

/// Every operation is the scheduler's alone, the reads too.
#[test]
fn another_pack_is_answered_nothing() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let asked = b.far.seen().len();
    let another = Name::new("another");
    let (quote, up) = (b.quote_ask(), b.up_ask("another box"));
    let (look_up, down) = (
        b.look_up_ask("a box"),
        b.down_ask(&resource, DownAction::DeleteBox, "an end"),
    );
    let meter = b.meter_ask("");
    let asked = b.far.seen().len().max(asked);
    let refusals = [
        b.ask_as::<QuoteReply>(&another, op::QUOTE, &quote).err(),
        b.ask_as::<RentState>(&another, op::UP, &up).err(),
        b.ask_as::<RentState>(&another, op::DOWN, &down).err(),
        b.ask_as::<LookupReply>(&another, op::LOOK_UP, &look_up)
            .err(),
        b.ask_as::<MeterPage>(&another, op::METER, &meter).err(),
    ];
    for refusal in refusals {
        assert_eq!(refusal, Some(words::NOT_THE_SCHEDULER));
    }
    for verb in [
        verbs::QUOTE,
        verbs::UP,
        verbs::DOWN,
        verbs::LOOK_UP,
        verbs::METER,
        verbs::OUTCOME,
    ] {
        refused(b.v.owner_frame(verb, ActInput::default(), home()));
    }
    assert_eq!(b.far.seen().len(), asked);
}

#[test]
fn a_request_names_the_account_exactly_as_it_is_enrolled() {
    let mut b = Bench::new();
    let good = b.quote_ask();
    let other = {
        b.turn_to(1);
        b.ctx.clone()
    };
    let with = |change: &dyn Fn(&mut RequestCtx)| {
        let mut ask = good.clone();
        change(&mut ask.ctx);
        ask
    };
    for (wrong, word) in [
        (
            with(&|ctx| ctx.account = id("nobody's")),
            words::NO_SUCH_ACCOUNT,
        ),
        (
            with(&|ctx| ctx.binding_commit = id("an older enrolment")),
            words::WRONG_ACCOUNT,
        ),
        (
            with(&|ctx| ctx.project = other.project),
            words::WRONG_ACCOUNT,
        ),
        (
            with(&|ctx| ctx.binding_commit = other.binding_commit),
            words::WRONG_ACCOUNT,
        ),
        (with(&|ctx| ctx.v = 2), words::WRONG_ACCOUNT),
    ] {
        assert_eq!(b.ask::<QuoteReply>(op::QUOTE, &wrong), Err(word));
    }
    assert_eq!(b.far.seen().len(), 0);
}

/// Each account asks in its own region under its own login, and what one made is not the other's to end.
#[test]
fn two_accounts_do_not_meet() {
    let mut b = Bench::new();
    let first = b.a_box("a box");
    b.turn_to(1);
    let second = b.a_box("another box");
    assert_ne!(first.owner_tag, second.owner_tag);
    assert_eq!(b.whole_meter().boxes.len(), 1);
    assert_eq!(b.far.far().first().instances.len(), 1);
    let theirs = b.down_ask(&first, DownAction::DeleteBox, "an end");
    let word = words::NOT_ITS_OWN;
    assert_eq!(b.down(&theirs), RentState::Refused { word });
    for (at, key) in KEYS.into_iter().enumerate() {
        let key = format!("Bearer {key}");
        let seen = [b.far.asks[at].seen(), b.far.ends[at].seen()].concat();
        assert!(
            seen.iter()
                .all(|one| one.header("authorization") == Some(&key))
        );
    }
    let listed: Vec<AccountSeen> = b.v.owner(verbs::ACCOUNT_LIST, &(), home());
    assert_eq!(listed.len(), 2);
}

/// A login of another account than the enrolled one is found out by the owner AWS itself answers with.
#[test]
fn an_answer_of_another_account_is_refused() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let ask = b.up_ask("another box");
    b.far.far().first().answers_as = OWNERS[1].into();
    let meter = b.meter_ask("");
    let word = words::WRONG_ACCOUNT;
    assert_eq!(b.ask::<MeterPage>(op::METER, &meter), Err(word.clone()));
    let look_up = b.look_up_ask("a box");
    assert_eq!(
        b.ask::<LookupReply>(op::LOOK_UP, &look_up),
        Err(word.clone())
    );
    let end = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    assert_eq!(b.down(&end), RentState::Refused { word: word.clone() });
    assert_eq!(b.far.ended().len(), 0);

    // It shows first in the answer of a create: what was made there is not taken for ours.
    b.up(&ask);
    let told = b.told();
    assert_eq!(
        (told.outcome, told.word, told.resource),
        (UpOutcome::NotConfirmed, Some(word), None)
    );
}

/// The core signs nothing (need G5), so no real account is connected: its number is twelve digits.
#[test]
fn a_real_account_is_not_connected() {
    let mut b = Bench::new();
    for (owner_id, region, word) in [
        ("123456789012", "us-east-1", words::NOT_SIGNED),
        ("000000000001", "us-east-1", words::NOT_SIGNED),
        ("acct-123456789012", "us-east-1", words::NOT_SIGNED),
        ("", "us-east-1", words::NOT_SIGNED),
        ("acct-0003", "mars-north-1", words::UNREADABLE),
    ] {
        let row = AccountRow {
            owner_id: owner_id.into(),
            region: region.into(),
            login: id("a login"),
        };
        let args = ConnectArgs { v: 1, row };
        let answer = b.v.owner_answer(verbs::ACCOUNT_CONNECT, &args, home());
        assert_eq!(refused(answer).word, word, "{owner_id}");
    }
    assert_eq!(b.far.seen().len(), 0);
}

#[test]
fn a_read_that_fails_is_no_reading() {
    let mut b = Bench::new();
    for (on, status, word) in [
        (On::Budgets, 401, words::LOGIN_REFUSED),
        (On::Find, 403, words::LOGIN_REFUSED),
        (On::Budgets, 500, words::UNREADABLE),
        (On::Find, 503, words::UNREADABLE),
    ] {
        b.far
            .far()
            .lay(on, Fault::Error(status, "RequestLimitExceeded"));
        let ask = b.meter_ask("");
        assert_eq!(b.ask::<MeterPage>(op::METER, &ask), Err(word), "{status}");
    }
}
