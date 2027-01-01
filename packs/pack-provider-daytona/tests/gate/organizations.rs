//! Two organizations, one key each: whose account a request is for, and who may ask.

use crate::bench::{Bench, bound, home};
use crate::service::{Fault, ORG_A, ORG_B, On, key_of};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use forms_compute::V1;
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_daytona::forms::{AccountSeen, BindArgs, UnbindArgs};
use pack_provider_daytona::{verbs, words};
use proofs_host::models::id;
use proofs_host::refused;

/// One change to a request's own context.
type Change = fn(&mut RequestCtx);

#[test]
fn each_organization_is_asked_with_its_own_key_alone() {
    let mut b = Bench::new();
    b.a_box("a box of a");
    b.swap();
    b.a_box("a box of b");
    let sent = b.far.seen();
    for (organization, other) in [(ORG_A, ORG_B), (ORG_B, ORG_A)] {
        assert_eq!(b.far.far().of(organization).creates, 1);
        let bearer = format!("Bearer {}", key_of(organization));
        let under = sent
            .iter()
            .filter(|s| s.header("Authorization") == Some(&bearer));
        let paths: Vec<&str> = under.map(|seen| seen.path.as_str()).collect();
        assert!(!paths.is_empty() && paths.iter().all(|path| !path.contains(other)));
    }
    // A box of one is no box of the other, and the two tags do not show that one vault holds both.
    assert_eq!(
        b.look_up("a box of a").state,
        RentState::CannotTell {
            word: said::UNKNOWN_RESOURCE
        }
    );
    // Its key makes no second box under the other account.
    let mut again = b.up_ask("a box of a");
    again.ctx = b.ctx.clone();
    assert_eq!(
        b.ask::<RentState>(op::UP, &again),
        Err(words::WRONG_ACCOUNT)
    );
    let tags: Vec<_> = b
        .heard()
        .ups
        .iter()
        .map(|up| up.resource.clone().unwrap().owner_tag)
        .collect();
    assert_ne!(tags[0], tags[1]);
}

#[test]
fn a_key_of_another_organization_reads_and_makes_nothing() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    // The Owner bound the second organization's key to the first.
    b.ctx = bound(&mut b.v, ORG_A, &key_of(ORG_B));
    let ask = b.quote_ask();
    let wrong = Err(words::WRONG_ORGANIZATION);
    assert_eq!(b.ask::<QuoteReply>(op::QUOTE, &ask), wrong);
    let up = Up {
        ctx: b.ctx.clone(),
        ..good
    };
    assert_eq!(
        b.ask::<RentState>(op::UP, &up),
        Err(words::WRONG_ORGANIZATION)
    );
    let meter = MeterAsk {
        v: V1,
        ctx: b.ctx.clone(),
        period: id("the period"),
        period_start: core_pack_api::rows::scope::Moment(0),
        after_sequence: 0,
        cursor: String::new(),
    };
    assert_eq!(
        b.ask::<MeterPage>(op::METER, &meter),
        Err(words::WRONG_ORGANIZATION)
    );
    b.ticks();
    assert_eq!(b.far.asked(On::Create), 0);

    b.far.far().lay(On::Key, Fault::Status(401));
    assert_eq!(
        b.ask::<QuoteReply>(op::QUOTE, &ask),
        Err(words::LOGIN_REFUSED)
    );
}

/// Every operation, the reads too, is the scheduler's alone, and names the account exactly as it is bound.
#[test]
fn another_pack_another_account_and_another_enrolment_are_refused() {
    let mut b = Bench::new();
    let up = b.up_ask("a box");
    let resource = b.a_box("another box");
    let down = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    let exec = b.exec_ask(&resource, "a command");
    let sent = b.far.seen().len();
    let (quote, ctx, v) = (b.quote_ask(), b.ctx.clone(), V1);
    let look_up = LookUp {
        v,
        ctx: ctx.clone(),
        create_key: up.create_key,
        op_id: None,
        resource: None,
        up_told: None,
    };
    let meter = MeterAsk {
        v,
        ctx: ctx.clone(),
        period: id("the period"),
        period_start: quote.spec.ext.deadline,
        after_sequence: 0,
        cursor: String::new(),
    };
    let read = ExecRead {
        v,
        ctx,
        resource,
        exec_id: exec.op_id,
        from: 0,
        len: 1,
    };
    let (another, not_it) = (Name::new("another"), words::NOT_THE_SCHEDULER);
    let heard = [
        b.ask_as::<QuoteReply>(&another, op::QUOTE, &quote).err(),
        b.ask_as::<RentState>(&another, op::UP, &up).err(),
        b.ask_as::<RentState>(&another, op::DOWN, &down).err(),
        b.ask_as::<LookupReply>(&another, op::LOOK_UP, &look_up)
            .err(),
        b.ask_as::<MeterPage>(&another, op::METER, &meter).err(),
        b.ask_as::<ExecSeen>(&another, op::EXEC, &exec).err(),
        b.ask_as::<ExecSeen>(&another, op::EXEC_READ, &read).err(),
    ];
    assert!(
        heard.iter().all(|word| word.as_ref() == Some(&not_it)),
        "{heard:?}"
    );
    let by_hand = b.v.owner_frame(verbs::QUOTE, ActInput::default(), home());
    assert_ne!(refused(by_hand).word, words::UNREADABLE);

    let asks: [(Change, Name); 4] = [
        (|ctx| ctx.account = id("nobody's"), words::NO_SUCH_ACCOUNT),
        (
            |ctx| ctx.binding_commit = id("an older one"),
            words::WRONG_ACCOUNT,
        ),
        (|ctx| ctx.project = id("a project"), words::WRONG_ACCOUNT),
        (|ctx| ctx.v = 2, words::WRONG_ACCOUNT),
    ];
    for (change, word) in asks {
        let mut wrong = quote.clone();
        change(&mut wrong.ctx);
        assert_eq!(b.ask::<QuoteReply>(op::QUOTE, &wrong), Err(word));
    }
    // One organization's account under the other's enrolment.
    let mut wrong = quote;
    wrong.ctx.account = b.other.account;
    (wrong.ctx.workspace, wrong.ctx.project) = (b.other.account, b.other.account);
    assert_eq!(
        b.ask::<QuoteReply>(op::QUOTE, &wrong),
        Err(words::WRONG_ACCOUNT)
    );
    assert_eq!(b.far.seen().len(), sent);
}

#[test]
fn the_owner_alone_binds_an_account_and_lets_it_go() {
    let mut b = Bench::new();
    let bind = BindArgs {
        v: V1,
        organization: "org-c".into(),
        login: id("a login"),
    };
    let unbind = |account| UnbindArgs { v: V1, account };
    // A member who was given both powers, and is no Owner.
    let member = b.v.let_in("a member", Some(home()));
    let powers = [verbs::ACCOUNT_BIND, verbs::ACCOUNT_UNBIND];
    let holder = Holder::person(member.person);
    b.v.give(holder, None, &powers, Reach::At(home()));
    let account = b.ctx.account;
    for answer in [
        b.v.call_as(&member.key, verbs::ACCOUNT_BIND, &bind, home()),
        b.v.call_as(&member.key, verbs::ACCOUNT_UNBIND, &unbind(account), home()),
    ] {
        assert_eq!(refused(answer).word, said::NOT_OWNER);
    }
    let list = |b: &mut Bench| -> Vec<AccountSeen> { b.v.owner(verbs::ACCOUNT_LIST, &(), home()) };
    assert_eq!(list(&mut b).len(), 2);

    // A create that nobody heard the end of: its box may stand, and only this account can delete it.
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    b.far.far().lay(On::OneBox, Fault::Status(404));
    for _ in 0..40 {
        b.far.far().lay(On::OneBox, Fault::Status(500));
    }
    b.up(&ask);
    let account = b.ctx.account;
    let kept =
        b.v.owner_answer(verbs::ACCOUNT_UNBIND, &unbind(account), home());
    assert_eq!(refused(kept).word, said::IN_DOUBT);

    let other = b.other.account;
    let () = b.v.owner(verbs::ACCOUNT_UNBIND, &unbind(other), home());
    assert_eq!(list(&mut b).len(), 1);
    b.swap();
    let ask = b.quote_ask();
    assert_eq!(
        b.ask::<QuoteReply>(op::QUOTE, &ask),
        Err(words::NO_SUCH_ACCOUNT)
    );
    let again =
        b.v.owner_answer(verbs::ACCOUNT_UNBIND, &unbind(other), home());
    assert_eq!(refused(again).word, words::NO_SUCH_ACCOUNT);
}
