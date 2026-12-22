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

use super::import::{Listed, import_listed, parsed, resources_held};
use super::{Call, args, done, refuse};
use crate::forms::{AccountArgs, AccountRef, AccountRow, AccountSeen, PullOutput, WireEnd, WireFetch, WireFetched, WireList, WireListing};
use crate::{PACK, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::{Answer, PortAnswer, PortCall, armed_about};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub(super) fn account_key(account: Id) -> RowKey {
    RowKey::by_id(kinds::ACCOUNT, account)
}

/// How an account's id is made: the place, the connector and the system it imports under.
fn account_id(call: &Call, row: &AccountArgs) -> Id {
    let place = postcard::to_allocvec(&call.cx.place).expect("plain data");
    Id::of(purposes::ACCOUNT, &[&place, row.connector.as_str().as_bytes(), row.system.as_bytes()])
}

/// The account's row when it sits inside the call's place; one out of reach reads as none.
pub(super) fn account(call: &Call, account: Id) -> Result<(core_pack_api::rows::store::Row, AccountRow), Refusal> {
    let row = call.view.get(&account_key(account)).filter(|row| row.place.is_inside(&call.cx.place));
    row.and_then(|row| row.read_in_form::<AccountRow>().ok().map(|form| (row, form))).ok_or_else(|| refuse(words::NO_SUCH_ACCOUNT, "no calendar account with that id is shown here"))
}

fn draft(key: RowKey, place: core_pack_api::rows::scope::Place, row: &AccountRow) -> Result<Draft, Refusal> {
    Draft::in_form(key, kinds::ACCOUNT, place, row).map_err(|_| refuse(words::INPUT_UNREADABLE, "the account's row does not write as its form"))
}

/// The seconds until the account's next pull: between the two Settings as they stand for THIS account, the same for
/// the same account and act
/// (the old code drew them at random; a body has no random number).
pub(super) fn next_pull_secs(call: &Call, account: Id) -> u64 {
    // The value at the account's own row where one is set (and the row is there: not yet at its attach), else the
    // value in force for the act.
    let setting = |key: &Name, default: i64| {
        let at_its_row = call.core.setting_at_row(key, &kinds::ACCOUNT, &account_key(account), None).ok().and_then(|value| value.as_int());
        at_its_row.or_else(|| call.cx.settings.get(key).and_then(|value| value.as_int())).unwrap_or(default).max(1) as u64
    };
    let min = setting(&keys::PULL_EVERY_SECS_MIN, crate::declaration::defaults::PULL_EVERY_SECS_MIN);
    let max = setting(&keys::PULL_EVERY_SECS_MAX, crate::declaration::defaults::PULL_EVERY_SECS_MAX).max(min);
    let drawn = Id::of(purposes::ACCOUNT, &[&account.to_stored(), &call.cx.act.to_stored()]);
    let spread = u64::from_be_bytes(drawn.as_bytes()[..8].try_into().expect("eight bytes"));
    min + spread % (max - min + 1)
}

/// The moment `secs` after the act's own, by checked arithmetic: a cadence so large that the moment cannot be
/// written is refused and names its keys, never wrapped to an earlier time.
pub(super) fn after_secs(call: &Call, secs: u64) -> Result<core_pack_api::rows::scope::Moment, Refusal> {
    secs.checked_mul(1000).and_then(|ms| call.cx.at.0.checked_add(ms)).map(core_pack_api::rows::scope::Moment).ok_or_else(|| refuse(words::BAD_VALUE, "the seconds between two pulls are too many to name a moment: set calendar.pull.every_secs_min and calendar.pull.every_secs_max lower"))
}

/// A system and a calendar are named by the connector's opaque id. Refused: a link (a feed's link is a login,
/// and the row would keep it), also WITHOUT its scheme (a host, then a path: a private feed's location carries its
/// secret token in the path or the query, the old pull request 10347), a name with a login in it, a name spelled
/// as a handle of custody (old
/// `passport/masked_key.rs`: a masked name is read as the name of another source, so one calendar's pull would
/// sweep another's passports), and the namespace of a file's source.
pub(crate) fn check_opaque_id(id: &str) -> Result<(), Refusal> {
    super::event::check_uid(id)?;
    let lower = id.to_ascii_lowercase();
    let link = lower.contains("://") || ["http:", "https:", "webcal:", "webcals:"].iter().any(|scheme| lower.starts_with(scheme));
    // `user:password@host`: a colon before an at sign, with no slash between them.
    let login = lower.split('@').next().filter(|_| lower.contains('@')).is_some_and(|before| before.rsplit('/').next().is_some_and(|user| user.contains(':')));
    // A location with no scheme: `//host/...`, or a first part that reads as a host (labels with a dot between
    // them, a port at most) with a path after it. An id with a slash and no host before it is a connector's own.
    let host_like = |first: &str| {
        let name = first.split(':').next().unwrap_or(first);
        name.contains('.') && !name.starts_with('.') && !name.ends_with('.') && first.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':'))
    };
    // A host with no dot is told by its port (`name:8080/...`), and a user part before the host by its at sign
    // (`user@host/...`): each is a location too, whatever the host's name.
    let with_port = |first: &str| first.rsplit_once(':').is_some_and(|(name, port)| !name.is_empty() && !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()));
    let location = lower.starts_with("//") || lower.split_once('/').is_some_and(|(first, _)| host_like(first) || with_port(first) || first.contains('@'));
    if link || location || login || lower.contains("[secret") || lower.starts_with(super::import::FILE_SOURCE) {
        return Err(refuse(words::BAD_VALUE, "a system and a calendar are named by the connector's opaque id: not by a link or a location (a host and a path), not with a login in it, not as a handle of custody and not as a file's source"));
    }
    Ok(())
}

/// `calendar.account.attach`: the row that names the connector, and the first pull armed. An attach of a detached
/// account writes its row again, attached: a new revision of the same row.
pub(crate) fn attach(call: &Call, new: AccountArgs) -> Result<Answer, Refusal> {
    check_opaque_id(&new.system)?;
    check_opaque_id(&new.calendar)?;
    let id = account_id(call, &new);
    let key = account_key(id);
    let own_address = match &new.own_address {
        // The row keeps a mark of the address, never the address: no erase reaches an account's row.
        Some(said) => Some(super::event::address_mark(super::event::address_of(said).filter(|address| crate::claim_checks::check_bounded_text(address).is_ok()).ok_or_else(|| refuse(words::BAD_VALUE, "the account's own address is an address: `mailto:` or bare, with an at sign"))?)),
        None => None,
    };
    let row = AccountRow { connector: new.connector.clone(), system: new.system.clone(), calendar: new.calendar.clone(), read_only: new.read_only, attached: true, paused: false, paused_by: None, cursor: None, own_address };
    if let Ok((_, standing)) = account(call, id) {
        // An attached account's configuration does not change: a new one is a new account.
        if standing.attached && (standing.calendar != row.calendar || standing.read_only != row.read_only || standing.own_address != row.own_address) {
            return Err(refuse(words::ACCOUNT_EXISTS, "the account is attached with another configuration: detach it, or attach the new one under its own system"));
        }
        // The same attach of a live account writes nothing: its cursor, its state and its armed pull stay as they
        // are. A paused account is taken up again by its attach (its person connected it again): that is written.
        if standing.attached && !standing.paused {
            return done(&AccountSeen { account: id, attached: true, paused: false }, Batch::new());
        }
    }
    // An account does not take the system another attached account imports under: at this place, at a place
    // inside it, or at a wider one. One system is one account's along a line of places, so the whole view one
    // account pulls says nothing of the events another brought. The word says which holds it.
    for (other, stored) in call.view.scan(&kinds::ACCOUNT, &[]) {
        use core_pack_api::rows::scope::Relation;
        let word = match stored.place.relation(&call.cx.place) {
            _ if other == key.key => continue,
            Relation::Apart => continue,
            Relation::Same => words::SYSTEM_TAKEN,
            Relation::Inside => words::SYSTEM_TAKEN_NARROWER,
            Relation::Contains => words::SYSTEM_TAKEN_WIDER,
        };
        if stored.read_in_form::<AccountRow>().is_ok_and(|other| other.attached && other.system == row.system) {
            return Err(refuse(word, "another attached account imports under this system, at this place, inside it or at a wider one: use another system"));
        }
    }
    let batch = Batch::new().put(draft(key.clone(), call.cx.place, &row)?);
    let due = after_secs(call, next_pull_secs(call, id))?;
    done(&AccountSeen { account: id, attached: true, paused: false }, batch).map(|answer| answer.arming(verbs::PULL, key, due))
}

/// `calendar.account.detach`: a STATE of the account's row, not a delete: the row says "detached", its cursor is
/// dropped and its pull is disarmed. A plain delete does not travel between machines, so a deleted row would come
/// back from another machine attached; a detached row that comes back is still detached. Its events stay, with
/// their passports.
pub(crate) fn detach(call: &Call, named: AccountRef) -> Result<Answer, Refusal> {
    let (stored, row) = account(call, named.account)?;
    let key = account_key(named.account);
    let detached = AccountRow { attached: false, paused: false, paused_by: None, cursor: None, ..row };
    let batch = Batch::new().put(draft(key.clone(), stored.place, &detached)?);
    done(&AccountSeen { account: named.account, attached: false, paused: false }, batch).map(|answer| answer.disarming(verbs::PULL, key))
}

/// `calendar.account.pause`: a STATE of the account's row, as a detach is: the row says "paused", with no word of
/// the wire (a person held it out of service), and its pull is disarmed. Its cursor and its events stay. ONLY the
/// attach of the same account takes it up again: a pull by hand of a paused account is its person's one pull and
/// leaves it paused, and a firing of the armed job that finds it paused does nothing.
pub(crate) fn pause(call: &Call, named: AccountRef) -> Result<Answer, Refusal> {
    let (stored, row) = account(call, named.account)?;
    if !row.attached {
        return Err(refuse(words::NO_SUCH_ACCOUNT, "the account is detached"));
    }
    let key = account_key(named.account);
    let paused = AccountRow { paused: true, paused_by: None, ..row };
    let batch = Batch::new().put(draft(key.clone(), stored.place, &paused)?);
    done(&AccountSeen { account: named.account, attached: true, paused: true }, batch).map(|answer| answer.disarming(verbs::PULL, key))
}

pub(super) fn asked<Q: Serialize, A: DeserializeOwned>(call: &Call, connector: &Name, member: Name, request: &Q) -> Result<Result<A, Answer>, Refusal> {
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
        // A firing that outlived the detach (armed on another machine) does nothing and is not armed again.
        if call.cx.is_own_act_of(&PACK) {
            return done(&PullOutput::default(), Batch::new()).map(|answer| answer.disarming(verbs::PULL, key));
        }
        return Err(refuse(words::NO_SUCH_ACCOUNT, "the account is detached"));
    }
    // A pull does not undo a pause, a person's or a refused login's. A firing that outlived the pause's disarm
    // (armed on another machine) asks the connector nothing, leaves the row as it is and is not armed again.
    if row.paused && call.cx.is_own_act_of(&PACK) {
        return done(&PullOutput { paused: true, ..PullOutput::default() }, Batch::new()).map(|answer| answer.disarming(verbs::PULL, key));
    }
    // A pull runs at the account's own place and nowhere else: its import and its sweep read and write at the
    // call's place, and from a wider place they would make the account's events there a second time and reach
    // the events of other places that share the system's name.
    if stored.place != call.cx.place {
        return Err(refuse(words::ACCOUNT_ELSEWHERE, "the account sits at another place inside this one: pull it at its own place"));
    }
    let again = after_secs(call, next_pull_secs(call, id))?;
    // The listing goes on from the cursor the last whole batch left (a sync token): the service then lists what
    // changed since and what is gone. With no cursor it lists the calendar whole.
    let from_cursor = row.cursor.is_some();
    let listing: WireListing = match asked(call, &row.connector, ports::LIST, &WireList { account: id, calendar: row.calendar.clone(), cursor: row.cursor.clone() })? {
        Ok(listing) => listing,
        Err(waits) => return Ok(waits),
    };
    // The service no longer knows the cursor (old wire: a sync token it refuses): the cursor is dropped, nothing
    // is read as changed or gone, and the next pull lists the calendar whole.
    if from_cursor && matches!(listing.end, WireEnd::NotThere | WireEnd::Changed) {
        row.cursor = None;
    }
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
        // A paused account is not pulled again by itself: its person attaches it again. The receipt says why in
        // a word of the pack's: the armed job's pull is watched by nobody.
        let answer = done(&output, batch)?;
        let answer = if row.paused && row.paused_by == Some(words::LOGIN_REFUSED) { answer.ending_in(words::PAUSED_LOGIN_REFUSED) } else { answer };
        Ok(if row.paused { answer.disarming(verbs::PULL, key.clone()) } else { answer.arming(verbs::PULL, key.clone(), again) })
    };
    if ended(&mut row, listing.end).is_some() {
        return stopped(&row, 0);
    }
    let listed = u32::try_from(listing.resources.len()).unwrap_or(u32::MAX);
    // A resource the listing names at the revision the vault holds its text at (an ETag) is not fetched again: its
    // events are carried, unchanged. One on which a revision or an absence of this system waits is fetched anyway.
    let held = resources_held(call, &row.system);
    let unchanged = |listed: &&crate::forms::WireListed| held.get(&listed.resource).is_some_and(|(revision, _, settled)| *settled && revision == &listed.revision);
    let events_under = |resource: &String| held.get(resource).into_iter().flat_map(|(_, events, _)| events.iter().copied());
    let resources: Vec<String> = listing.resources.iter().filter(|listed| !unchanged(listed)).map(|resource| resource.resource.clone()).collect();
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
    // What a connector hands over is data: only a resource the listing named is this calendar's word, and one it
    // hands over beside them is not imported. One pass over each side.
    let named: std::collections::BTreeSet<&str> = resources.iter().map(String::as_str).collect();
    let came: Vec<&crate::forms::WireResource> = fetched.resources.iter().filter(|resource| named.contains(resource.resource.as_str())).collect();
    let mut events = Vec::new();
    for resource in &came {
        match parsed(&resource.text) {
            Ok(of_resource) => events.extend(of_resource.into_iter().map(|came| super::import::Came { seen_as: Some((resource.resource.clone(), resource.revision.clone())), ..came })),
            Err(refusal) => {
                row.paused_by = Some(refusal.word);
                return stopped(&row, listed);
            }
        }
    }
    // Gone: what the vault holds under a resource the listing says is gone (a tombstone: the source's own report
    // of a cancel), and under a resource whose text CAME again (an event its new text no longer carries, an
    // omission; the import passes over the ones it does carry). A resource that was listed and not handed over
    // proves nothing of its events: they stand.
    let said = Listed {
        unchanged: listing.resources.iter().filter(unchanged).flat_map(|listed| events_under(&listed.resource)).collect(),
        gone: listing.gone.iter().chain(came.iter().map(|resource| &resource.resource)).flat_map(events_under).collect(),
        tombstoned: listing.gone.iter().flat_map(events_under).collect(),
    };
    // Absence means something only when the listing was whole AND every listed resource came.
    let every_listed_came = came.iter().map(|resource| resource.resource.as_str()).collect::<std::collections::BTreeSet<_>>().len() == named.len();
    // One resource is one UID (an event with its detached instances), and one UID is in one resource. A fetch that
    // breaks either is no settled view of the calendar: what reads is imported, nothing is read as absent, and
    // the cursor does not move, so the next pull lists from where this one did.
    let (mut uid_of, mut resource_of) = (std::collections::BTreeMap::new(), std::collections::BTreeMap::new());
    let one_uid_each = events.iter().all(|came| {
        let (resource, uid) = (came.seen_as.as_ref().map_or("", |(resource, _)| resource.as_str()), came.event.uid.as_str());
        *uid_of.entry(resource).or_insert(uid) == uid && *resource_of.entry(uid).or_insert(resource) == resource
    });
    let whole = listing.whole_view && every_listed_came && one_uid_each;
    // The import Setting at the account's row (off by default), as it READS: set by the Owner himself it is his
    // standing admission, and it reads the same where a member set it under a Grant that names the key. This act
    // cannot tell which (need CAL-N6), so it settles nothing: every revision lands waiting, and only where the
    // Setting reads as set does the pack's own work look, at the next tick, for what MEMORY approved; the review
    // names the rest. The account's row is named as the evidence either way. The value stays on the machine it was
    // set on: an account pulled on another machine waits there until the Owner sets it there.
    let admitted = call.core.setting_at_row(&keys::IMPORT_SETTLES, &kinds::ACCOUNT, &key, None).ok().and_then(|value| value.as_bool()).unwrap_or(false);
    let (import, batch) = match import_listed(call, &row.system, &events, whole, Some(&key), &said) {
        Ok(landed) => landed,
        Err(refusal) => {
            row.paused_by = Some(refusal.word);
            return stopped(&row, listed);
        }
    };
    // The pull came through: the row keeps no word of a refusal. Whether it is paused does not change here: only
    // the attach takes a paused account up again, so a pull by hand of one arms nothing.
    row.paused_by = None;
    // The cursor moves only with a batch that covered what was listed, each resource with its one UID: after a
    // fetch that came short, or one that broke that rule, the next pull lists from where this one did.
    if every_listed_came && one_uid_each {
        row.cursor = listing.cursor.clone();
    }
    let batch = batch.put(draft(key.clone(), stored.place, &row)?);
    let output = PullOutput { listed, fetched: u32::try_from(came.len()).unwrap_or(u32::MAX), import: import.counts, paused: row.paused, erased_here: import.erased_here };
    let answer = done(&output, batch)?;
    let answer = if row.paused { answer.disarming(verbs::PULL, key) } else { answer.arming(verbs::PULL, key, again) };
    Ok(if admitted && output.import.proposed > 0 { super::import::settling(call, id, answer) } else { answer })
}
