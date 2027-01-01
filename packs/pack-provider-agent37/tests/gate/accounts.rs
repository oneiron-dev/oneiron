//! Who is answered, and for which account.

use crate::agent37::{Fault, KEYS, On, WORKSPACES};
use crate::bench::{Bench, home, kept_as, placement};
use crate::calling_pack::SENDS;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use forms_compute::names::op;
use forms_compute::rent::*;
use pack_provider_agent37::body::Kept;
use pack_provider_agent37::forms::{AccountRow, AccountSeen, ConnectArgs};
use pack_provider_agent37::{verbs, wire, words};
use proofs_host::models::id;
use proofs_host::refused;

/// Every operation is the scheduler's alone, the reads too.
#[test]
fn another_pack_is_answered_nothing() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let asked = b.far.api.seen().len();
    let another = Name::new("another");
    let (quote, up) = (b.quote_ask(), b.up_ask("another box"));
    let (look_up, down) = (
        b.look_up_ask("a box"),
        b.down_ask(&resource, DownAction::DeleteBox, "an end"),
    );
    let meter = b.meter_ask("");
    let asked = b.far.api.seen().len().max(asked);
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
    assert_eq!(b.far.api.seen().len(), asked);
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
    assert_eq!(b.far.api.seen().len(), 0);
}

/// Each account asks under its own key, and what one made is not the other's to end.
#[test]
fn two_accounts_do_not_meet() {
    let mut b = Bench::new();
    let first = b.a_box("a box");
    let seen = b.far.api.seen().len();
    b.turn_to(1);
    let second = b.a_box("another box");
    assert_ne!(first.owner_tag, second.owner_tag);
    assert_eq!(b.meter("").boxes.len(), 1);
    assert_eq!(b.far.far().first().instances.len(), 1);
    let theirs = b.down_ask(&first, DownAction::DeleteBox, "an end");
    let word = words::NOT_ITS_OWN;
    assert_eq!(b.down(&theirs), RentState::Refused { word });
    for (at, one) in b.far.api.seen().iter().enumerate() {
        let key = KEYS[usize::from(at >= seen)];
        assert_eq!(
            one.header("authorization"),
            Some(format!("Bearer {key}").as_str())
        );
    }
    let listed: Vec<AccountSeen> = b.v.owner(verbs::ACCOUNT_LIST, &(), home());
    let listed: Vec<_> = listed.iter().map(|one| one.workspace.as_str()).collect();
    assert_eq!(listed.len(), 2);
    assert!(WORKSPACES.iter().all(|one| listed.contains(one)));
}

/// One key goes to two hosts, each time in the header of that host. In the other's header it opens neither.
#[test]
fn a_key_in_the_header_of_the_other_host_is_refused_at_both() {
    let mut b = Bench::new();
    let account = b.ctx.account;
    let mut row = AccountRow {
        workspace: WORKSPACES[0].into(),
        billing_login: id("nothing kept"),
        sandbox_login: id("nothing kept either"),
    };
    let run = |b: &mut Bench, row: &AccountRow| {
        let kept = Kept {
            account,
            place: home(),
            row: row.clone(),
        };
        let command = kept.with_login(wire::exec("inst-0001", "true"));
        let input = ActInput {
            args: command.encode(),
            ..ActInput::default()
        };
        proofs_host::done(b.v.owner_frame(SENDS, input, home()), &SENDS);
        b.ticks();
    };
    for (right, commands, refused) in [(true, 1, 0), (false, 1, 1)] {
        let other = if right { wire::SANDBOX } else { wire::API };
        row.sandbox_login = kept_as(&mut b.v, account, wire::SANDBOX, placement(other), KEYS[0]);
        run(&mut b, &row);
        let far = b.far.far();
        assert_eq!((far.commands, far.refused), (commands, refused));
    }

    // The bearer host, asked with the header of the other one.
    let good = b.up_ask("a box");
    let swapped = placement(wire::SANDBOX);
    row.billing_login = kept_as(&mut b.v, account, wire::API, swapped, KEYS[0]);
    let args = ConnectArgs { v: 1, row };
    let seen: AccountSeen = b.v.owner(verbs::ACCOUNT_CONNECT, &args, home());
    b.ctx.binding_commit = seen.binding_commit;
    let quote = b.quote_ask();
    let refused = Err(words::LOGIN_REFUSED);
    assert_eq!(b.ask::<QuoteReply>(op::QUOTE, &quote), refused);
    let up = Up {
        ctx: b.ctx.clone(),
        ..good
    };
    assert_eq!(b.ask::<RentState>(op::UP, &up), Err(words::LOGIN_REFUSED));
    assert_eq!(b.far.far().refused, 3);
    assert_eq!(b.far.creates().len(), 0);
}

/// Two keys, one for each host: one handle cannot be both.
#[test]
fn an_account_is_connected_with_two_logins() {
    let mut b = Bench::new();
    for (workspace, sandbox_login) in [("ws-c", id("one")), ("", id("two")), ("a b", id("two"))] {
        let row = AccountRow {
            workspace: workspace.into(),
            billing_login: id("one"),
            sandbox_login,
        };
        let args = ConnectArgs { v: 1, row };
        let answer = b.v.owner_answer(verbs::ACCOUNT_CONNECT, &args, home());
        assert_eq!(refused(answer).word, words::UNREADABLE, "{workspace}");
    }
}

/// A login that is refused, and an answer that does not read, say nothing about a box.
#[test]
fn a_read_that_fails_is_no_reading() {
    let mut b = Bench::new();
    for (on, status, word) in [
        (On::Wallet, 401, words::LOGIN_REFUSED),
        (On::List, 403, words::LOGIN_REFUSED),
        (On::Wallet, 500, words::UNREADABLE),
        (On::List, 429, words::UNREADABLE),
    ] {
        b.far.far().lay(on, Fault::Error(status, "a fault"));
        let ask = b.meter_ask("");
        assert_eq!(b.ask::<MeterPage>(op::METER, &ask), Err(word), "{status}");
    }
}
