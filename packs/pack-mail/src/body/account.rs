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
/// Owner keeps the value with the core's own verb, bound to this account's id and to the verbs that use it. An
/// account that was disconnected connects again at the place its row is at.
pub(super) fn connect(body: &MailBody, cx: &ActContext, view: &dyn View, args: ConnectArgs) -> Result<Answer, Refusal> {
    let address = parse::normal_address(&args.address).ok_or_else(|| Refusal::new(words::BAD_ADDRESS, "the account's address does not read as a mail address"))?;
    if args.service != SERVICE_GMAIL {
        return Err(Refusal::new(words::WIRE_NOT_CARRIED, format!("the mail pack carries no wire for {}: IMAP and SMTP wait for an account-bound session", args.service)));
    }
    let account = account_id(&args.service, &address);
    let key = account_key(account);
    let (mut batch, mut place) = (Batch::new(), cx.place);
    let expected = match view.get(&key) {
        None => Expected::Absent,
        Some(stored) => {
            let old = stored.read::<AccountRow>();
            // An account connects again where it is: a call from a place that does not hold its row moves nothing.
            if old.as_ref().is_some_and(|old| old.connected) || !stored.place.is_inside(&cx.place) {
                return Err(Refusal::new(words::ACCOUNT_EXISTS, "this account is connected already"));
            }
            // Another login does not continue the old one's copy. The mailbox check runs at every use whatever the
            // cursor holds (`fetch::check_mailbox`); the cursor goes back to its start so that the anchor, the
            // page and the rest of whatever mailbox the old login opened are not carried on, and the copy starts
            // from a listing. The rows that keep an erased message erased stay, and so does the count of what
            // landed.
            let at = cursor_key(account);
            if let (true, Some(cursor)) = (old.is_none_or(|old| old.login != args.login), view.get(&at)) {
                let fresh = CursorRow { landed: cursor.read::<CursorRow>().map_or(0, |cursor| cursor.landed), ..CursorRow::default() };
                batch = batch.expect(at.clone(), Expected::Version(cursor.version())).put(Draft::of(at, kinds::CURSOR, cursor.place, &fresh));
            }
            place = stored.place;
            Expected::Version(stored.version())
        }
    };
    let row = AccountRow { address, service: args.service, login: args.login, connected: true };
    done(&seen(body, cx, view, account, &row), batch.expect(key.clone(), expected).put(Draft::of(key, kinds::ACCOUNT, place, &row)))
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
