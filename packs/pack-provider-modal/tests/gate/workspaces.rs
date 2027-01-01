//! Two workspaces, one control app and one token each: whose account a request is for, and who may ask.

use crate::bench::{Bench, bound, home, kept_login, terms};
use crate::service::{Fault, On, WS_A, WS_B, token_of};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use forms_compute::V1;
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_modal::forms::{AccountSeen, BindArgs, UnbindArgs};
use pack_provider_modal::{verbs, wire, words};
use proofs_host::models::id;
use proofs_host::refused;
use serde_json::json;

/// One change to a request's own context.
type Change = fn(&mut RequestCtx);

#[test]
fn each_workspace_is_asked_with_its_own_token_alone() {
    let mut b = Bench::new();
    b.a_box("a box of a");
    b.swap();
    b.a_box("a box of b");
    for (app, workspace) in [(&b.far.a, WS_A), (&b.far.b, WS_B)] {
        let bearer = format!("Bearer {}", token_of(workspace));
        let seen = app.seen();
        assert!(!seen.is_empty());
        let own = |seen: &proofs_outside_service::Seen| {
            seen.header("Authorization") == Some(bearer.as_str())
        };
        assert!(seen.iter().all(own));
        assert_eq!(b.far.far().of(workspace).creates, 1);
    }
    // A box of one is no box of the other, and the two tags do not show that one vault holds both.
    let word = said::UNKNOWN_RESOURCE;
    assert_eq!(
        b.look_up("a box of a").state,
        RentState::CannotTell { word }
    );
    // Its key makes no second box under the other account.
    let mut again = b.up_ask("a box of a");
    again.ctx = b.ctx.clone();
    assert_eq!(
        b.ask::<RentState>(op::UP, &again),
        Err(words::WRONG_ACCOUNT)
    );
    let heard = b.heard();
    let tag = |up: &UpTold| up.resource.clone().unwrap().owner_tag;
    assert_ne!(tag(&heard.ups[0]), tag(&heard.ups[1]));
}

/// The app in the workspace is not the one this pack carries, or answers another version of its contract: every offer
/// is refused, and nothing is made.
#[test]
fn another_control_app_makes_nothing() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    let ask = b.quote_ask();
    let version = |digest: &str, api: u64| {
        Fault::Says(
            json!({ "digest": digest, "tariff": "modal-2026-12", "api_version": api,
            "workspace": WS_A }),
        )
    };
    let ours = wire::control_app();
    assert!(ours.starts_with("blake3:") && ours.len() == 71);
    for (digest, api) in [("blake3:00", 1), ("", 1), (&ours[7..], 1), (&ours, 2)] {
        b.far.far().lay(On::Version, version(digest, api));
        let reply = b.quote(&ask);
        assert!(reply.offers.is_empty());
        assert_eq!(reply.denials[0].word, words::WRONG_CONTROL_APP);
        b.far.far().lay(On::Version, version(digest, api));
        let word = words::WRONG_CONTROL_APP;
        assert_eq!(b.up(&good), RentState::Refused { word });
    }
    b.far.far().of(WS_A).digest = "blake3:00".into();
    let page = b.meter();
    assert!(!page.whole);
    assert_eq!(
        page.flags,
        [words::WRONG_CONTROL_APP, said::PARTIAL_READING]
    );
    b.far.far().of(WS_A).digest = ours;
    // Its price list is another than its meter names, or a call to it has no small bound.
    b.far.far().of(WS_A).tariff["control_app_bound_s_per_call"] = json!(3_600);
    assert_eq!(b.quote(&ask).denials[0].word, said::UNPRICED);
    assert_eq!(b.far.asked(On::Create), 0);
}

/// The Owner bound the token of the second workspace to the first, or the address answers for another workspace.
#[test]
fn a_token_or_an_app_of_another_workspace_does_nothing() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    let (ask, meter) = (b.quote_ask(), b.meter_ask());
    let said = json!({ "digest": wire::control_app(), "tariff": "modal-2026-12", "api_version": 1,
        "workspace": WS_B });
    for _ in 0..4 {
        b.far.far().lay(On::Version, Fault::Says(said.clone()));
    }
    let wrong = words::WRONG_WORKSPACE;
    assert_eq!(
        b.ask::<QuoteReply>(op::QUOTE, &ask).err(),
        Some(wrong.clone())
    );
    assert_eq!(b.ask::<RentState>(op::UP, &good).err(), Some(wrong.clone()));
    assert_eq!(
        b.ask::<MeterPage>(op::METER, &meter).err(),
        Some(wrong.clone())
    );
    let look_up = b.look_up_ask("a box");
    assert_eq!(
        b.ask::<LookupReply>(op::LOOK_UP, &look_up).err(),
        Some(wrong)
    );

    b.ctx = bound(&mut b.v, WS_A, token_of(WS_B));
    let ask = b.quote_ask();
    assert_eq!(
        b.ask::<QuoteReply>(op::QUOTE, &ask),
        Err(words::LOGIN_REFUSED)
    );
    b.ticks();
    assert_eq!(b.far.asked(On::Create), 0);

    // A token that is kept for the second workspace's address does not leave to the first's.
    let account = b.ctx.account;
    let login = kept_login(&mut b.v, account, &wire::host(WS_B), token_of(WS_B));
    let args = BindArgs {
        v: V1,
        workspace: WS_A.into(),
        login,
        terms: terms(),
    };
    let seen: AccountSeen = b.v.owner(verbs::ACCOUNT_BIND, &args, home());
    b.ctx.binding_commit = seen.binding_commit;
    let (sent, ask) = (b.far.seen().len(), b.quote_ask());
    assert!(b.ask::<QuoteReply>(op::QUOTE, &ask).is_err());
    assert_eq!(b.far.seen().len(), sent);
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
    // One workspace's account under the other's enrolment.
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
        workspace: "ws-c".into(),
        login: id("a login"),
        terms: terms(),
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
    for name in ["", "ws--c", "WS-C", "ws.c", "ws-c.example.com", "-ws"] {
        let wrong = BindArgs {
            workspace: name.into(),
            ..bind.clone()
        };
        let answer = b.v.owner_answer(verbs::ACCOUNT_BIND, &wrong, home());
        assert_eq!(refused(answer).word, words::UNREADABLE, "{name}");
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

    // A box that stands needs it too, and so does one whose time is over without a word that it ever stood.
    b.later(120_000);
    b.ticks();
    let word = |b: &mut Bench| {
        let heard =
            b.v.owner_answer(verbs::ACCOUNT_UNBIND, &unbind(account), home());
        refused(heard).word
    };
    assert_eq!(word(&mut b), said::IN_DOUBT);
    b.later(10 * 86_400_000);
    assert_eq!(word(&mut b), said::IN_DOUBT);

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

/// An account is let go once its box is proved gone, and not while it stands.
#[test]
fn an_account_is_let_go_once_its_box_is_gone() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    let args = UnbindArgs {
        v: V1,
        account: b.ctx.account,
    };
    let kept = b.v.owner_answer(verbs::ACCOUNT_UNBIND, &args, home());
    assert_eq!(refused(kept).word, said::IN_DOUBT);
    let delete = b.down_ask(&resource, DownAction::DeleteBox, "its end");
    assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
    let kept = b.v.owner_answer(verbs::ACCOUNT_UNBIND, &args, home());
    assert_eq!(refused(kept).word, said::IN_DOUBT);
    assert!(matches!(b.down(&delete), RentState::Gone { .. }));
    let () = b.v.owner(verbs::ACCOUNT_UNBIND, &args, home());
}
