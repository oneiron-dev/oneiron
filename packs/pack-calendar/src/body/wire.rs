//! The accounts and the pull: one calendar at one service is a row, and its events come in through the port
//! `calendar.wire`, filled by the connector pack the row names.
//!
//! Old code: `crates/oneiron/src/calendar/ingest/poll.rs`, `calendar_source.rs` and `feed_door.rs` (REWRITE: the
//! old code is the list of cases). The cases kept: an attached account's configuration does not change (a new one
//! is a new account); an account does not take the system another account imports under; a refused login pauses
//! the account, tells its reader and is NOT read as an empty calendar, so nothing is cancelled; a pull that could
//! not be answered changes nothing; a late pull runs once and goes on from now (the armed job's time is replaced).
//! Not carried here: the HTTP fetch (a connector's), the server's loops (the armed job), the cursor table (a field
//! of the account's row).

use super::import::{import_events, parsed};
use super::{Call, args, done, refuse};
use crate::forms::{AccountArgs, AccountRef, AccountRow, AccountSeen, PullOutput, WireEnd, WireFetch, WireFetched, WireList, WireListing};
use crate::{PACK, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::{Answer, PortAnswer, PortCall, armed_about};
use serde::Serialize;
use serde::de::DeserializeOwned;

fn account_key(account: Id) -> RowKey {
    RowKey::by_id(kinds::ACCOUNT, account)
}

/// How an account's id is made: the place, the connector and the system it imports under.
fn account_id(call: &Call, row: &AccountArgs) -> Id {
    let place = postcard::to_allocvec(&call.cx.place).expect("plain data");
    Id::of(purposes::ACCOUNT, &[&place, row.connector.as_str().as_bytes(), row.system.as_bytes()])
}

/// The account's row when it sits inside the call's place; one out of reach reads as none.
fn account(call: &Call, account: Id) -> Result<(core_pack_api::rows::store::Row, AccountRow), Refusal> {
    let row = call.view.get(&account_key(account)).filter(|row| row.place.is_inside(&call.cx.place));
    row.and_then(|row| row.read_in_form::<AccountRow>().ok().map(|form| (row, form))).ok_or_else(|| refuse(words::NO_SUCH_ACCOUNT, "no calendar account with that id is shown here"))
}

fn draft(key: RowKey, place: core_pack_api::rows::scope::Place, row: &AccountRow) -> Result<Draft, Refusal> {
    Draft::in_form(key, kinds::ACCOUNT, place, row).map_err(|_| refuse(words::INPUT_UNREADABLE, "the account's row does not write as its form"))
}

/// The seconds until the account's next pull: between the two Settings, the same for the same account and act
/// (the old code drew them at random; a body has no random number).
fn next_pull_secs(call: &Call, account: Id) -> u64 {
    let setting = |key: &Name, default: i64| call.cx.settings.get(key).and_then(|value| value.as_int()).unwrap_or(default).max(1) as u64;
    let min = setting(&keys::PULL_EVERY_SECS_MIN, crate::declaration::defaults::PULL_EVERY_SECS_MIN);
    let max = setting(&keys::PULL_EVERY_SECS_MAX, crate::declaration::defaults::PULL_EVERY_SECS_MAX).max(min);
    let drawn = Id::of(purposes::ACCOUNT, &[&account.to_stored(), &call.cx.act.to_stored()]);
    let spread = u64::from_be_bytes(drawn.as_bytes()[..8].try_into().expect("eight bytes"));
    min + spread % (max - min + 1)
}

/// `calendar.account.attach`: the row that names the connector, and the first pull armed.
pub(crate) fn attach(call: &Call, new: AccountArgs) -> Result<Answer, Refusal> {
    super::event::check_uid(&new.system)?;
    super::event::check_uid(&new.calendar)?;
    let id = account_id(call, &new);
    let key = account_key(id);
    let row = AccountRow { connector: new.connector.clone(), system: new.system.clone(), calendar: new.calendar.clone(), read_only: new.read_only, attached: true, paused: false, paused_by: None, cursor: None };
    if let Ok((_, standing)) = account(call, id) {
        // An attached account's configuration does not change: a new one is a new account.
        if standing.attached && (standing.calendar != row.calendar || standing.read_only != row.read_only) {
            return Err(refuse(words::ACCOUNT_EXISTS, "the account is attached with another configuration: detach it, or attach the new one under its own system"));
        }
    }
    // An account does not take the system another account imports under.
    let taken = call.view.scan(&kinds::ACCOUNT, &[]).into_iter().any(|(other, stored)| other != key.key && stored.place.is_inside(&call.cx.place) && stored.read_in_form::<AccountRow>().is_ok_and(|other| other.attached && other.system == row.system));
    if taken {
        return Err(refuse(words::SYSTEM_TAKEN, "another attached account imports under this system: use another system"));
    }
    let batch = Batch::new().put(draft(key.clone(), call.cx.place, &row)?);
    let due = core_pack_api::rows::scope::Moment(call.cx.at.0 + next_pull_secs(call, id) * 1000);
    done(&AccountSeen { account: id, attached: true, paused: false }, batch).map(|answer| answer.arming(verbs::PULL, key, due))
}

/// `calendar.account.detach`: the account's row is deleted (it names a system and a calendar at a service, and no
/// erase reaches a row of this table) and its pull is disarmed. Its events stay, with their passports.
pub(crate) fn detach(call: &Call, named: AccountRef) -> Result<Answer, Refusal> {
    let (_, row) = account(call, named.account)?;
    let key = account_key(named.account);
    done(&AccountSeen { account: named.account, attached: false, paused: row.paused }, Batch::new().delete(key.clone())).map(|answer| answer.disarming(verbs::PULL, key))
}

fn asked<Q: Serialize, A: DeserializeOwned>(call: &Call, connector: &Name, member: Name, request: &Q) -> Result<Result<A, Answer>, Refusal> {
    let to = PortCall::new(ports::WIRE, member).filled_by(connector.clone());
    match call.core.call_port(&to, &postcard::to_allocvec(request).expect("plain data"), None) {
        PortAnswer::Answered(bytes) => postcard::from_bytes(&bytes).map(Ok).map_err(|_| refuse(words::WIRE_UNREADABLE, "the connector's answer does not read as the port's form")),
        // The connector's entry waits for an ask: this act waits on it and runs again when it is decided.
        PortAnswer::Held(held) => Ok(Err(Answer::waiting_on(held))),
        other => Err(other.answered().err().unwrap_or_else(|| refuse(words::WIRE_UNREADABLE, "the port answered otherwise"))),
    }
}

/// `calendar.pull`: one listing and one fetch of one attached account, then the import of what came. The job's
/// firing names its account by the row it was armed for; a call by hand names it in its arguments.
pub(crate) fn pull(call: &Call, input: &[u8], frame_args: &[u8]) -> Result<Answer, Refusal> {
    let id = if call.cx.is_own_act_of(&PACK) {
        let about = armed_about(input)?;
        Id::from_stored(&about.key).filter(|_| about.table == kinds::ACCOUNT).ok_or_else(|| refuse(words::NO_SUCH_ACCOUNT, "the firing is about no account"))?
    } else {
        args::<AccountRef>(frame_args)?.account
    };
    let (stored, mut row) = account(call, id)?;
    let key = account_key(id);
    if !row.attached {
        return Err(refuse(words::NO_SUCH_ACCOUNT, "the account is detached"));
    }
    let again = core_pack_api::rows::scope::Moment(call.cx.at.0 + next_pull_secs(call, id) * 1000);
    let listing: WireListing = match asked(call, &row.connector, ports::LIST, &WireList { account: id, calendar: row.calendar.clone(), cursor: None })? {
        Ok(listing) => listing,
        Err(waits) => return Ok(waits),
    };
    let ended = |row: &mut AccountRow, end: WireEnd| -> Option<Name> {
        match end {
            WireEnd::Done => None,
            // A refused login pauses the account and is told; it is not an empty calendar, and nothing is cancelled.
            WireEnd::LoginRefused => {
                row.paused = true;
                row.paused_by = Some(words::LOGIN_REFUSED);
                Some(words::LOGIN_REFUSED)
            }
            WireEnd::NotThere | WireEnd::Changed | WireEnd::Later => Some(words::WIRE_LATER),
        }
    };
    let stopped = |row: &AccountRow, listed: u32| -> Result<Answer, Refusal> {
        let batch = Batch::new().put(draft(key.clone(), stored.place, row)?);
        let output = PullOutput { listed, paused: row.paused, ..PullOutput::default() };
        // A paused account is not pulled again by itself: its person connects it again and pulls by hand.
        let answer = done(&output, batch)?;
        Ok(if row.paused { answer.disarming(verbs::PULL, key.clone()) } else { answer.arming(verbs::PULL, key.clone(), again) })
    };
    if ended(&mut row, listing.end).is_some() {
        return stopped(&row, 0);
    }
    let listed = u32::try_from(listing.resources.len()).unwrap_or(u32::MAX);
    let resources: Vec<String> = listing.resources.iter().map(|resource| resource.resource.clone()).collect();
    let fetched: WireFetched = if resources.is_empty() {
        WireFetched { end: WireEnd::Done, resources: Vec::new() }
    } else {
        match asked(call, &row.connector, ports::FETCH, &WireFetch { account: id, calendar: row.calendar.clone(), resources: resources.clone() })? {
            Ok(fetched) => fetched,
            Err(waits) => return Ok(waits),
        }
    };
    if ended(&mut row, fetched.end).is_some() {
        return stopped(&row, listed);
    }
    // A text that does not read, or a value out of bounds, fails the pull whole: nothing lands, nothing is read as
    // removed, the word is kept on the account's row for its reader, and the next pull is armed.
    let mut events = Vec::new();
    for resource in &fetched.resources {
        match parsed(&resource.text) {
            Ok(of_resource) => events.extend(of_resource),
            Err(refusal) => {
                row.paused_by = Some(refusal.word);
                return stopped(&row, listed);
            }
        }
    }
    // Absence means something only when the listing was whole AND every listed resource came.
    let whole = listing.whole_view && resources.iter().all(|listed| fetched.resources.iter().any(|resource| &resource.resource == listed));
    let (import, batch) = match import_events(call, &row.system, &events, whole) {
        Ok(landed) => landed,
        Err(refusal) => {
            row.paused_by = Some(refusal.word);
            return stopped(&row, listed);
        }
    };
    row.paused = false;
    row.paused_by = None;
    row.cursor = listing.cursor.clone();
    let batch = batch.put(draft(key.clone(), stored.place, &row)?);
    let output = PullOutput { listed, fetched: u32::try_from(fetched.resources.len()).unwrap_or(u32::MAX), import, paused: false };
    done(&output, batch).map(|answer| answer.arming(verbs::PULL, key, again))
}
