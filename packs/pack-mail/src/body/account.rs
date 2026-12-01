//! The account: connect (the account, its address, the handle of its kept login), list, disconnect.

use super::fetch::{cursor_key, minutes_left};
use super::{MailBody, account_id, account_key, account_row, done};
use crate::forms::{AccountRef, AccountRow, AccountSeen, ConnectArgs, CursorRow};
use crate::{SERVICE_GMAIL, kinds, parse, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{ActContext, Answer};

/// The account as a read gives it, with how its copy stands (its cursor).
fn seen(body: &MailBody, cx: &ActContext, view: &dyn View, account: Id, row: &AccountRow) -> AccountSeen {
    let cursor = view.get(&cursor_key(account)).and_then(|cursor| cursor.read::<CursorRow>()).unwrap_or_default();
    let copy_minutes_left = minutes_left(body, cx, &cursor);
    AccountSeen { account, address: row.address.clone(), service: row.service.clone(), connected: row.connected, refused_with: cursor.refused_with, landed: cursor.landed, copy_minutes_left }
}

/// `mail.account.connect`: one row for the account at the call's place. `login` is the id of its kept login; the
/// Owner keeps the value with the core's own verb, bound to this account's id and to the verbs that use it.
pub(super) fn connect(body: &MailBody, cx: &ActContext, view: &dyn View, args: ConnectArgs) -> Result<Answer, Refusal> {
    let address = parse::normal_address(&args.address).ok_or_else(|| Refusal::new(words::BAD_ADDRESS, "the account's address does not read as a mail address"))?;
    if args.service != SERVICE_GMAIL {
        return Err(Refusal::new(words::WIRE_NOT_CARRIED, format!("the mail pack carries no wire for {}: IMAP and SMTP wait for an account-bound session", args.service)));
    }
    let account = account_id(&args.service, &address);
    let key = account_key(account);
    let expected = match view.get(&key) {
        Some(row) if row.read::<AccountRow>().is_some_and(|old| old.connected) => return Err(Refusal::new(words::ACCOUNT_EXISTS, "this account is connected already")),
        Some(row) => Expected::Version(row.version()),
        None => Expected::Absent,
    };
    let row = AccountRow { address, service: args.service, login: args.login, connected: true };
    done(&seen(body, cx, view, account, &row), Batch::new().expect(key.clone(), expected).put(Draft::of(key, kinds::ACCOUNT, cx.place, &row)))
}

/// `mail.account.disconnect`: the account's copy stops; what was copied stays.
pub(super) fn disconnect(body: &MailBody, cx: &ActContext, view: &dyn View, args: AccountRef) -> Result<Answer, Refusal> {
    let (stored, mut row) = account_row(cx, view, args.account)?;
    if !row.connected {
        return Err(Refusal::new(words::NOT_CONNECTED, "this account is not connected"));
    }
    row.connected = false;
    let key = account_key(args.account);
    done(&seen(body, cx, view, args.account, &row), Batch::new().expect(key.clone(), Expected::Version(stored.version())).put(Draft::of(key, kinds::ACCOUNT, stored.place, &row)))
}

/// `mail.account.list`: the accounts inside the call's place.
pub(super) fn list(body: &MailBody, cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
    let accounts: Vec<AccountSeen> = view
        .scan(&kinds::TABLE_ACCOUNT, b"")
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::ACCOUNT && row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| Some(seen(body, cx, view, Id::from_stored(&key)?, &row.read::<AccountRow>()?)))
        .collect();
    done(&accounts, Batch::new())
}
