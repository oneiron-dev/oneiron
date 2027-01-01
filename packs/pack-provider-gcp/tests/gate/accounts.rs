//! Who is answered, and for which account.

use crate::bench::{Bench, home};
use crate::google::{ACCOUNTS, PROJECTS, path_of};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use forms_compute::names::op;
use forms_compute::rent::*;
use pack_provider_gcp::forms::AccountSeen;
use pack_provider_gcp::{verbs, words};
use proofs_host::models::id;
use proofs_host::refused;

/// Every operation is the scheduler's alone, the reads too.
#[test]
fn another_pack_is_answered_nothing() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let asked = b.far.service.seen().len();
    let another = Name::new("another");
    let (quote, up) = (b.quote_ask(), b.up_ask("another box"));
    let (look_up, down) = (
        b.look_up_ask("a box"),
        b.down_ask(&resource, DownAction::DeleteBox, "an end"),
    );
    let meter = b.meter_ask("");
    let asked = asked.max(b.far.service.seen().len());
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
    assert_eq!(b.far.service.seen().len(), asked);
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
    assert_eq!(b.far.since().len(), 0);
}

/// Each account asks about its own project under its own login, and what one made is not the other's to end.
#[test]
fn two_accounts_do_not_meet() {
    let mut b = Bench::new();
    let first = b.a_box("a box");
    b.turn_to(1);
    let second = b.a_box("another box");
    assert_ne!(first.owner_tag, second.owner_tag);
    assert_eq!(
        (b.meter("").boxes.len(), b.far.far().first().machines.len()),
        (1, 1)
    );
    let theirs = b.down_ask(&first, DownAction::DeleteBox, "an end");
    let word = words::NOT_ITS_OWN;
    assert_eq!(b.down(&theirs), RentState::Refused { word });
    for seen in b.far.service.seen() {
        let login = seen.header("authorization").unwrap();
        let project = PROJECTS
            .iter()
            .find(|one| path_of(&seen).contains(*one))
            .unwrap();
        assert!(login.contains(project), "{login} for {}", seen.path);
    }
    let listed: Vec<AccountSeen> = b.v.owner(verbs::ACCOUNT_LIST, &(), home());
    assert_eq!(listed.len(), 2);
}

/// A project is enrolled with the billing account Google says it is on, and with no other.
#[test]
fn a_project_is_connected_with_its_own_billing_account_alone() {
    let mut b = Bench::new();
    assert_eq!(b.connect(0, 1), Err(words::WRONG_ACCOUNT));
    b.far.far().first().billing_account = ACCOUNTS[1].into();
    let moved = b.connect(0, 1).expect("the project as it is now");
    assert_ne!(moved.account, b.ctx.account);
    assert_eq!(b.connect(0, 0), Err(words::WRONG_ACCOUNT));
}
