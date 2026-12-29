//! The broker's renewal step: a login that renews itself (the mail design's gap mail-4; the accepted page of the
//! broker: "a refresh-type credential keeps one stable short id while the door refreshes its value").
//!
//! The kept value of such a login is a refresh value. It is sent in the body of ONE request to the issuer its
//! placement names, through the same outside port as the request it serves, and buys a short-lived value. That
//! value goes into the header of the request and is kept in this Gate's memory until the Gate is dropped: in no
//! row, no intent, no receipt and no answer; after a reopen it is bought again. The issuer's answer is read here
//! and written nowhere. A far side that says "not authorized" forces one renewal, and the request is sent once
//! more when it may be repeated (`broker::send`). A renewal that fails keeps the value this Gate holds and
//! refuses the request with [`words::RENEWAL_FAILED`], which its receipt then carries.

use super::broker::Leaving;
use super::rows::WireRequest;
use super::{OutsidePort, SendOutcome, words};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_pack_api::FarAnswer;
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use core_secret::CustodyRecord;
use core_secret::broker::{
    AdmittedUse, PlacedRequest, RenewalRequest, place, place_renewed_for_client, renewal_request,
};
use core_secret::custody::{PendingHandle, TABLE_CUSTODY};
use core_secret::renewal::{
    KEY_RENEW_AHEAD_SECONDS, RenewalAnswer, expiry, read_renewal_answer, renew_ahead_in_force,
    renewal_due, renews_after_refusal,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

/// The id a renewal's request to the issuer is sent under: the request it serves, and whether it was forced.
const PURPOSE_RENEWAL: Purpose = Purpose::new("gate.login_renewal");

/// One short-lived value this Gate holds, and the moment it ends when the issuer's answer named its life.
struct Held {
    value: Vec<u8>,
    ends: Option<Moment>,
}

/// One replaced refresh value waiting for [`settle`] to deposit and commit it to custody.
struct PendingReplacement {
    login: Id,
    from_version: u32,
    bought: core_secret::renewal::Bought,
    deposited: Option<PendingHandle>,
}

/// The short-lived values bought since this Gate was opened, by the id of the kept login and the version of its
/// kept value that bought them: a login rotated since then buys again. One value for each login, with its end
/// beside it. And what [`settle`] commits: the logins the issuer ENDED since the last one (with the custody
/// version that observed the end), and each pending replaced refresh value the issuer returned in a renewal
/// answer. In memory only.
#[derive(Default)]
pub(crate) struct ShortLived(
    Mutex<BTreeMap<(Id, u32), Held>>,
    Mutex<BTreeSet<(Id, u32)>>,
    Mutex<Vec<PendingReplacement>>,
);

/// The verb the receipt of the core's own commit names when it keeps a value the issuer replaced.
pub(crate) const VERB_LOGIN_REPLACED: core_base::register::Name =
    core_base::register::Name::new("gate.login_replaced");

/// The verb the receipt of the core's own commit names when it ends a login the issuer ended.
pub(crate) const VERB_LOGIN_ENDED: core_base::register::Name =
    core_base::register::Name::new("gate.login_ended");

impl ShortLived {
    /// The value held for `login`, unless Secret's rule says it is due for renewal at `now` (it has ended, or
    /// ends within `ahead_seconds`). With no clock handed in, a value is held until the far side refuses it.
    fn held(&self, login: &(Id, u32), now: Option<Moment>, ahead_seconds: u64) -> Option<Vec<u8>> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.get(login)
            .filter(|held| !now.is_some_and(|now| renewal_due(now, held.ends, ahead_seconds)))
            .map(|held| held.value.clone())
    }
    pub(crate) fn keep(&self, login: (Id, u32), value: &[u8], ends: Option<Moment>) {
        self.forget(&login.0);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                login,
                Held {
                    value: value.to_vec(),
                    ends,
                },
            );
    }
    /// The login's kept value moved on from `from_version` to `to_version` (the issuer replaced it):
    /// the short-lived value bought under `from_version` stays good, and is held under `to_version`.
    fn moved_on(&self, login: Id, from_version: u32, to_version: u32) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(value) = held.remove(&(login, from_version)) {
            held.insert((login, to_version), value);
        }
    }
    /// The issuer ended this login at `from_version`: the value it bought is forgotten, and [`settle`]
    /// commits the end if custody has not moved on from `from_version`.
    fn ended(&self, login: Id, from_version: u32) {
        self.forget(&login);
        self.1
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((login, from_version));
    }
    /// Pending deposit handles currently held by uncommitted renewal replacements waiting in [`settle`].
    pub(crate) fn pending_deposits(&self) -> BTreeSet<PendingHandle> {
        self.2
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter_map(|entry| entry.deposited)
            .collect()
    }
    fn forget(&self, login: &Id) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|held, old| {
                let stays = held.0 != *login;
                if !stays {
                    wipe(&mut old.value);
                }
                stays
            });
    }
    /// Bytes that came back from outside, as they may be shown or written: Secret's ONE release
    /// (`core_secret::broker::release_all`), handed the placed request and EVERY short-lived value held here,
    /// borrowed under the cache's lock, in one call. No keystore knows a short-lived value, so Secret reads them
    /// here; a strip of one value after another could write a mark that completes a value already looked for.
    /// `Err` is Secret's word `secret.answer_withheld`, and no byte of the answer.
    pub(crate) fn released(
        &self,
        keystore: &core_secret::Keystore,
        placed: Option<&PlacedRequest>,
        bytes: &[u8],
    ) -> Result<Vec<u8>, Refusal> {
        self.with_masks(|also| core_secret::broker::release_all(keystore, placed, also, bytes))
    }

    /// The prefix owns its masks. No cache guard follows it into a job or a reader.
    pub(crate) fn prefix<'k>(
        &self,
        keystore: &'k core_secret::Keystore,
        placed: Option<&PlacedRequest>,
    ) -> core_secret::broker::ReleasePrefix<'k> {
        self.with_masks(|also| core_secret::broker::ReleasePrefix::new(keystore, placed, also))
    }

    fn with_masks<T>(&self, release: impl FnOnce(&[&[u8]]) -> T) -> T {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let also: Vec<&[u8]> = held.values().map(|held| held.value.as_slice()).collect();
        release(&also)
    }
}

impl Drop for ShortLived {
    fn drop(&mut self) {
        self.0
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .values_mut()
            .for_each(|held| wipe(&mut held.value));
    }
}

/// The custody record of the secret of the login's client, read from the same custody view as the login's own
/// record, by the handle the login's placement names. `None` for a login with a public client or none.
fn client_of(view: &dyn View, record: &CustodyRecord) -> Option<CustodyRecord> {
    let handle = record
        .placement
        .renewal()
        .and_then(|(_, _, client)| client?.secret())?;
    view.get(&RowKey::by_id(TABLE_CUSTODY, handle.0.0))
        .and_then(|row| row.read::<CustodyRecord>())
}

/// Places the value of an admitted use into its request: the kept value as Secret places it, or, for a login that
/// renews itself, its short-lived value: the one this Gate holds, or one bought now when it holds none, when the
/// one it holds is due (it ends within the seconds the Setting `secret.renew_ahead_seconds` has in force), or when
/// `forced` (the far side said "not authorized" to the one it holds). The client's record is handed to Secret's
/// request and to its checked door, which alone holds a client's secret out of the request.
pub(super) fn place_for(
    gate: &Gate,
    view: &dyn View,
    port: &dyn OutsidePort,
    leaving: &Leaving,
    record: &CustodyRecord,
    admitted: AdmittedUse,
    forced: bool,
) -> Result<PlacedRequest, Refusal> {
    // Only a login that renews itself has a value in this memory; a forced renewal does not read it.
    let login = (record.id.0, admitted.version());
    let now = gate.ports.clock.as_ref().map(|clock| clock.now().recording);
    let ahead = crate::tables::value_at_vault(view, &gate.tables.keys, &KEY_RENEW_AHEAD_SECONDS);
    let client = client_of(view, record);
    if let Some(mut value) = gate
        .renewed
        .held(&login, now, renew_ahead_in_force(ahead.as_ref()))
        .filter(|_| !forced)
    {
        let placed =
            place_renewed_for_client(&gate.keystore, record, client.as_ref(), admitted, &value);
        wipe(&mut value);
        return placed;
    }
    let Some(renewal) = renewal_request(&gate.keystore, record, client.as_ref(), &admitted)? else {
        return place(&gate.keystore, record, admitted);
    };
    match buy(port, leaving, &renewal, forced) {
        // A value just bought replaces the one this Gate holds only once Secret has taken it as a value it can place
        // and strip: a value of the issuer's that is not one leaves the held value where it is.
        // What was bought is handed on to [`settle`]: a kept value the issuer REPLACED in this answer is deposited
        // and committed there, by the step that holds the Gate to write, right after this send.
        RenewalAnswer::Bought(bought) => {
            let placed = place_renewed_for_client(
                &gate.keystore,
                record,
                client.as_ref(),
                admitted,
                bought.short_lived(),
            );
            if placed.is_ok() {
                gate.renewed.keep(
                    login,
                    bought.short_lived(),
                    now.and_then(|now| expiry(now, bought.lives_seconds)),
                );
            }
            if bought.has_replaced() {
                gate.renewed
                    .2
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(PendingReplacement {
                        login: login.0,
                        from_version: login.1,
                        bought,
                        deposited: None,
                    });
            }
            placed
        }
        // The issuer ended the login, or refused its client: Secret's word for each. The value this Gate held bought
        // nothing more, so it is forgotten; a renewal that got no answer changes nothing and keeps it.
        // An ended login is noted for [`settle`], which the step that holds the Gate to write calls right after
        // this send: from its commit on no request is made for the login.
        answer => {
            match answer {
                RenewalAnswer::LoginEnded => gate.renewed.ended(login.0, login.1),
                RenewalAnswer::ClientRefused => gate.renewed.forget(&login.0),
                RenewalAnswer::Bought(_) | RenewalAnswer::NoAnswer => {}
            }
            Err(answer.refusal(&renewal.issuer.host).unwrap_or_else(|| {
                Refusal::new(
                    words::RENEWAL_FAILED,
                    format!(
                        "renewal failed: the issuer {} gave no new value for the login",
                        renewal.issuer.host
                    ),
                )
            }))
        }
    }
}

/// Commits what a renewal learned and could not write (`place_for` reads the Gate, outside any commit): every login
/// the issuer ENDED is ended in custody by Secret's `end_login`, in one commit of the core's own that owes the
/// retirement of the login's keys (`WORK_RETIRE_KEYS`: the tick drains it). From that commit on Secret refuses a
/// renewal and a placing for the login with `secret.login_ended` before any request is made, so nothing is sent
/// for it again until the Owner connects it again by a rotation. A commit that is refused (the record moved on:
/// a rotation connected the login meanwhile) leaves the login as it stands, and the refusal is answered.
///
/// And every kept value the issuer REPLACED in a renewal's answer is kept: Secret deposits it in the keystore first
/// (`deposit_replaced`; nothing is deposited when the answer names none, or the value custody holds), then the
/// record's next version is committed (`replace_deposited`), owing the retirement of the older versions' keys.
/// The next renewal sends the new value. A commit that is refused or lost leaves the old value kept, as Secret's
/// rule says: the next use sends it once more.
pub(super) fn settle(gate: &mut Gate, times: crate::types::Times) -> Result<(), Refusal> {
    // Each entry is settled on its own: a transient failure stays in its list for the next settle, a
    // permanent custody refusal is surfaced once and dropped so later settles are never poisoned, and
    // an entry whose custody record moved on (e.g. Owner reconnected) is dropped cleanly.
    let mut first_refusal = None;
    let replacements = std::mem::take(
        &mut *gate
            .renewed
            .2
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
    );
    for entry in replacements {
        if let Err(refusal) = settle_one_replacement(gate, entry, times) {
            first_refusal.get_or_insert(refusal);
        }
    }
    let ended = std::mem::take(
        &mut *gate
            .renewed
            .1
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
    );
    for (login, from_version) in ended {
        if let Err(refusal) = settle_one_ended(gate, login, from_version, times) {
            first_refusal.get_or_insert(refusal);
        }
    }
    first_refusal.map_or(Ok(()), Err)
}

fn read_custody(gate: &Gate, login: Id) -> Option<(RowKey, Id, CustodyRecord)> {
    let key = RowKey::by_id(TABLE_CUSTODY, login);
    let row = gate.store.snapshot().get(&key)?;
    Some((key, row.version(), row.read::<CustodyRecord>()?))
}

fn retire_batch(key: RowKey, version: Id, next: &CustodyRecord) -> core_rows::store::Batch {
    core_rows::store::Batch::new()
        .expect(key, core_rows::store::Expected::Version(version))
        .put(crate::core_body::part_b::secret::record_draft(next))
        .owe(
            core_secret::custody::WORK_RETIRE_KEYS,
            next.id.0.to_stored().to_vec(),
        )
}

fn requeue_replacement(gate: &Gate, entry: PendingReplacement) {
    gate.renewed
        .2
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(entry);
}

fn ensure_deposited(
    gate: &mut Gate,
    record: &CustodyRecord,
    entry: &mut PendingReplacement,
) -> Result<Option<PendingHandle>, Refusal> {
    if let Some(pending) = entry.deposited {
        return Ok(Some(pending));
    }
    // TRIAL[cw2-g6-joins-2]: the Gate holds no draw of the host's yet (the join's line on the forms without a draw); the deposit draws from Secret's one source of this machine.
    let drawn = core_secret::renewal::deposit_replaced(
        &mut gate.keystore,
        record,
        &mut entry.bought,
        &mut |bytes: &mut [u8]| {
            bytes.copy_from_slice(&core_secret::Keystore::random(bytes.len()));
            Ok(())
        },
    )?;
    entry.deposited = drawn;
    Ok(drawn)
}

fn settle_one_replacement(
    gate: &mut Gate,
    mut entry: PendingReplacement,
    times: crate::types::Times,
) -> Result<(), Refusal> {
    let Some((key, version, record)) = read_custody(gate, entry.login) else {
        return Ok(());
    };
    if record.version() != entry.from_version {
        return Ok(());
    }
    let pending = match ensure_deposited(gate, &record, &mut entry) {
        Ok(Some(pending)) => pending,
        Ok(None) => return Ok(()),
        Err(refusal) => {
            if is_retryable_custody_refusal(&refusal) {
                requeue_replacement(gate, entry);
            }
            return Err(refusal);
        }
    };
    let (next, _) = match core_secret::renewal::replace_deposited(
        &gate.keystore,
        &record,
        pending,
        times.recording,
    ) {
        Ok(replaced) => replaced,
        Err(refusal) => {
            if refusal.word == core_secret::words::NO_DEPOSIT && entry.bought.has_replaced() {
                entry.deposited = None;
                requeue_replacement(gate, entry);
            } else if is_retryable_custody_refusal(&refusal) {
                requeue_replacement(gate, entry);
            }
            return Err(refusal);
        }
    };
    let subject = [
        entry.login.to_stored().as_slice(),
        &next.version().to_be_bytes(),
    ]
    .concat();
    let landed = crate::tick::land(
        gate,
        crate::tick::CoreCommit::new(gate, VERB_LOGIN_REPLACED, &subject)
            .batch(retire_batch(key, version, &next)),
        times,
    );
    match landed {
        Ok(_) => {
            gate.renewed
                .moved_on(entry.login, entry.from_version, next.version());
            Ok(())
        }
        Err(refusal) => {
            let still_at_source = read_custody(gate, entry.login)
                .is_some_and(|(_, _, current)| current.version() == entry.from_version);
            if !still_at_source {
                return Ok(());
            }
            if is_retryable_land_refusal(&refusal) {
                requeue_replacement(gate, entry);
            }
            Err(refusal)
        }
    }
}

fn settle_one_ended(
    gate: &mut Gate,
    login: Id,
    from_version: u32,
    times: crate::types::Times,
) -> Result<(), Refusal> {
    let Some((key, version, record)) = read_custody(gate, login) else {
        return Ok(());
    };
    if record.version() != from_version
        || record.versions.last().is_some_and(|v| v.sealed.is_none())
    {
        return Ok(());
    }
    let (next, _) = core_secret::renewal::end_login(&record)?;
    let landed = crate::tick::land(
        gate,
        crate::tick::CoreCommit::new(gate, VERB_LOGIN_ENDED, &login.to_stored())
            .batch(retire_batch(key, version, &next)),
        times,
    );
    let Err(refusal) = landed else {
        return Ok(());
    };
    let still_at_source = read_custody(gate, login).is_some_and(|(_, _, current)| {
        current.version() == from_version
            && !current.versions.last().is_some_and(|v| v.sealed.is_none())
    });
    if !still_at_source {
        return Ok(());
    }
    if is_retryable_land_refusal(&refusal) {
        gate.renewed
            .1
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((login, from_version));
    }
    Err(refusal)
}

/// True when a custody refusal is transient and safe to retry on the next [`settle`].
fn is_retryable_custody_refusal(refusal: &Refusal) -> bool {
    let w = &refusal.word;
    *w == core_secret::words::KEYSTORE_IO
        || *w == core_secret::words::KEYSTORE_LOCKED
        || *w == core_secret::words::DRAW_GAVE_NO_BYTES
        || *w == core_secret::words::WRAPPING_HANDLE_OCCUPIED
}

/// True when a [`crate::tick::land`] refusal observed while custody is still at `from_version` is
/// transient and safe to retry on the next [`settle`].
fn is_retryable_land_refusal(refusal: &Refusal) -> bool {
    let w = &refusal.word;
    *w == crate::words::STALE
        || *w == core_rows::store::words::STALE
        || *w == core_rows::store::words::IO
        || *w == core_rows::store::words::WRITER_LOCKED
        || *w == core_rows::store::words::STAGING_NOT_WRITTEN
}

/// True when the request is to be sent once more: Secret's one rule says that the far side's answer to a
/// short-lived value forces a renewal (asked once for each request, after its first send: no renewal was forced
/// before it, and the second answer goes to the caller as it is), and the request may be repeated (a read, or an effect declared safe to repeat). An effect that may not be repeated
/// is told as it is, and the value the far side refused is forgotten, so that the next use buys one. The answer
/// of a request that is sent once more is wiped here: it is written nowhere.
pub(super) fn sends_once_more(
    gate: &Gate,
    leaving: &Leaving,
    placed: Option<&PlacedRequest>,
    outcome: &mut SendOutcome,
) -> bool {
    if super::SendPermit::current().is_some_and(|p| !p.valid()) {
        return false;
    }
    let refused = placed.is_some_and(PlacedRequest::renewed)
        && matches!(outcome, SendOutcome::Sent { answer } if FarAnswer::read(answer).is_some_and(|far| renews_after_refusal(far.status, false)));
    let may_repeat = leaving
        .may_repeat
        .unwrap_or_else(|| gate.tables.safe_to_repeat(leaving.verb));
    if refused && !may_repeat {
        if let Some(login) =
            core_pack_api::RequestFrame::read(leaving.request).and_then(|frame| frame.login)
        {
            gate.renewed.forget(&login.login);
        }
    }
    if let (true, SendOutcome::Sent { answer }) = (refused && may_repeat, outcome) {
        wipe(answer);
        return true;
    }
    false
}

/// One request to the issuer, through the port the request itself leaves through, and its answer as Secret's one
/// reader reads it (`core_secret::renewal::read_renewal_answer`): a value bought, the login ended, the client
/// refused, or no answer (the issuer was not reached, or its answer does not read). Every copy of the answer is
/// wiped here.
// TRIAL[cw2-g6-joins-2]: the answer's FRAME is still read by `FarAnswer::read`, which copies the body once before Secret's reader borrows it; that copy is wiped below. A frame reader that borrows is the contract's to give.
fn buy(
    port: &dyn OutsidePort,
    leaving: &Leaving,
    renewal: &RenewalRequest,
    forced: bool,
) -> RenewalAnswer {
    let act = Id::of(
        PURPOSE_RENEWAL,
        &[
            leaving.sent_under.to_stored().as_slice(),
            &leaving.number.to_be_bytes(),
            &[u8::from(forced)],
        ],
    );
    let headers = vec![(
        "content-type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];
    let mut wire = WireRequest {
        act,
        number: leaving.number,
        destination: renewal.issuer.host.clone(),
        method: "POST".to_string(),
        path: renewal.path.clone(),
        query: Vec::new(),
        headers,
        header: None,
        payload: renewal.body().to_vec(),
        is_look_up: false,
        within_ms: None,
    };
    let mut bytes = postcard::to_allocvec(&wire).expect("a wire request encodes: plain data");
    wipe(&mut wire.payload);
    if super::broker::check_port(port).is_err() {
        wipe(&mut bytes);
        return RenewalAnswer::NoAnswer;
    }
    let outcome = port.send(act, &bytes);
    wipe(&mut bytes);
    if super::broker::check_port(port).is_err() {
        return RenewalAnswer::NoAnswer;
    }
    let SendOutcome::Sent { mut answer } = outcome else {
        return RenewalAnswer::NoAnswer;
    };
    let far = FarAnswer::read(&answer);
    wipe(&mut answer);
    let Some(mut far) = far else {
        return RenewalAnswer::NoAnswer;
    };
    let read = read_renewal_answer(far.status, &far.body);
    wipe(&mut far.body);
    read
}

/// Overwrites bytes that held a secret value: a best effort with no `unsafe`, as the broker's own.
fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The door of the issuer's answer, now Secret's one reader: the value named `access_token` is read from a
    /// JSON answer, and an answer that names none, names an empty one, or is cut short (before the value or inside
    /// it) buys nothing. The cache keeps a value's end beside it: a value due within the seconds in force is not
    /// handed out again, and one whose answer named no life is held until the far side refuses it.
    #[test]
    fn the_short_lived_value_is_read_from_the_issuers_answer_and_a_broken_answer_gives_none() {
        let bought = |body: &[u8]| match read_renewal_answer(200, body) {
            RenewalAnswer::Bought(bought) => {
                Some((bought.short_lived().to_vec(), bought.lives_seconds))
            }
            _ => None,
        };
        assert_eq!(bought(br#"{"expires_in":3599, "access_token" : "stand-in-access-0001","token_type":"Bearer"}"#), Some((b"stand-in-access-0001".to_vec(), Some(3599))));
        for broken in [
            &br#"{"error":"invalid_grant"}"#[..],
            br#"{"access_token":""}"#,
            br#"{"access_token":17}"#,
            br#"{"access_token""#,
            br#"{"access_token":"stand-in-access-0001"#,
        ] {
            assert_eq!(bought(broken), None, "{}", String::from_utf8_lossy(broken));
        }
        let (cache, login) = (
            ShortLived::default(),
            (Id::of(PURPOSE_RENEWAL, &[b"a login"]), 1),
        );
        cache.keep(
            login,
            b"stand-in-access-0001",
            expiry(Moment(1_000), Some(3_600)),
        );
        assert!(
            cache.held(&login, Some(Moment(2_000)), 60).is_some(),
            "far from its end, the value is placed again"
        );
        assert!(
            cache
                .held(&login, Some(Moment(1_000 + 3_570_000)), 60)
                .is_none(),
            "30 seconds from its end it is bought again"
        );
        cache.keep(login, b"stand-in-access-0002", expiry(Moment(1_000), None));
        assert!(
            cache.held(&login, Some(Moment(u64::MAX / 2)), 60).is_some(),
            "no life named: held until the far side refuses it"
        );
    }

    /// The door of the one release: every value this Gate holds in plain is handed to Secret in ONE call, so the
    /// mark written for one cached value cannot complete another. Here the answer holds the start of one login's
    /// value and then another login's value whole: a strip of one value after the other writes the mark that
    /// completes the first. What is given holds neither value (Secret strips both, or withholds the answer).
    #[test]
    fn an_answer_in_which_the_mark_of_one_cached_value_would_complete_another_gives_neither_value()
    {
        let (keystore, cache) = (core_secret::Keystore::in_memory(), ShortLived::default());
        let (one, other) = (
            Id::of(PURPOSE_RENEWAL, &[b"one login"]),
            Id::of(PURPOSE_RENEWAL, &[b"another login"]),
        );
        // The cache's order: the value a strip of one after another would look for FIRST is the one completed later.
        let (first, second) = (one.min(other), one.max(other));
        let (completed, whole): (&[u8], &[u8]) =
            (b"stand-in-access-0001[redac", b"stand-in-access-0002");
        cache.keep((first, 1), completed, None);
        cache.keep((second, 1), whole, None);
        let given = cache.released(
            &keystore,
            None,
            &[b"stand-in-access-0001".as_slice(), whole].concat(),
        );
        let holds = |bytes: &[u8], value: &[u8]| bytes.windows(value.len()).any(|w| w == value);
        match given {
            Ok(bytes) => assert!(
                !holds(&bytes, completed) && !holds(&bytes, whole),
                "the answer given holds a cached value: {}",
                String::from_utf8_lossy(&bytes)
            ),
            Err(withheld) => assert_eq!(withheld.word, core_secret::words::ANSWER_WITHHELD),
        }
    }

    fn test_id(tag: &str) -> Id {
        Id::of(PURPOSE_RENEWAL, &[tag.as_bytes()])
    }

    fn test_times(at: u64) -> crate::types::Times {
        crate::types::Times {
            recording: Moment(at),
            authority: Moment(at),
        }
    }

    fn test_place() -> core_rows::scope::Place {
        core_rows::scope::Place::whole_world(test_id("world"))
    }

    fn test_binding() -> core_secret::broker::Binding {
        core_secret::broker::Binding {
            account: test_id("account"),
            destination: core_secret::broker::Destination {
                host: "mail.example".into(),
                subdomains: false,
            },
            purpose: core_base::register::Name::new("mail.send"),
        }
    }

    fn renewing_placement() -> core_secret::broker::Placement {
        core_secret::broker::Placement::BearerRenewedByClient {
            issuer: core_secret::broker::Destination {
                host: "issuer.example".into(),
                subdomains: false,
            },
            path: "/token".into(),
            client: core_secret::renewal::RenewalClient::Public {
                id: "stand-in-client".into(),
            },
        }
    }

    fn test_gate(keystore: core_secret::Keystore) -> Gate {
        let (store, handle) = core_store::Store::open_in_memory();
        let tables = crate::tables::put_together(&crate::tables::core_declaration(&[]), &[])
            .expect("core tables build");
        let mut gate = Gate::from_parts(
            store,
            handle,
            keystore,
            crate::folded::Folded::empty(),
            std::sync::Arc::new(tables),
            std::sync::Arc::new(crate::verbs::VerbTable::default()),
            test_id("machine"),
            core_rows::replica::CopyState {
                storage: test_id("copy"),
                joined: true,
            },
            crate::types::Ports::default(),
        );
        gate.boot = test_id("boot");
        gate
    }

    fn commit_custody_row(
        gate: &mut Gate,
        record: &CustodyRecord,
        expected: core_rows::store::Expected,
        call: &str,
        at: u64,
    ) {
        let key = RowKey::by_id(TABLE_CUSTODY, record.id.0);
        let batch = core_rows::store::Batch::new()
            .expect(key, expected)
            .put(crate::core_body::part_b::secret::record_draft(record));
        let actor = core_decls::grant::Holder {
            kind: core_decls::grant::HolderKind::Person,
            id: test_id("owner"),
        };
        let plan = crate::types::CommitPlan {
            header: crate::types::ActHeader {
                call: crate::types::CallId(test_id(call)),
                verb: core_base::register::Name::new("test.custody"),
                actor,
                for_whom: actor,
                place: test_place(),
                under: Vec::new(),
                origin: crate::types::Origin::Host,
                proved: None,
            },
            end: crate::types::ReceiptEnd::Applied,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        crate::commit::commit_at(gate, plan, test_times(at)).expect("custody commit lands");
    }

    fn put_custody(
        gate: &mut Gate,
        value: &str,
        placement: core_secret::broker::Placement,
        call: &str,
        at: u64,
    ) -> CustodyRecord {
        let ask = core_secret::custody::PutAsk {
            place: test_place(),
            bindings: vec![test_binding()],
            placement,
            paid: false,
            by: core_secret::custody::PutBy::Owner(test_id("owner")),
            now: Moment(at),
        };
        let kept = core_secret::custody::put(
            &mut gate.keystore,
            core_secret::SecretValue::from_text(value),
            ask,
        )
        .expect("value is kept");
        commit_custody_row(
            gate,
            &kept.record,
            core_rows::store::Expected::Absent,
            call,
            at,
        );
        crate::tick::deposits::sweep(gate).expect("initial deposit settles");
        kept.record
    }

    fn read_custody(gate: &Gate, login: Id) -> CustodyRecord {
        gate.store
            .snapshot()
            .get(&RowKey::by_id(TABLE_CUSTODY, login))
            .expect("custody row exists")
            .read::<CustodyRecord>()
            .expect("custody row decodes")
    }

    fn renewal_body(gate: &Gate, record: &CustodyRecord) -> String {
        let binding = test_binding();
        let request = core_secret::broker::OutsideRequest {
            host: binding.destination.host.clone(),
            method: "POST".into(),
            path: "/send".into(),
        };
        let admitted = core_secret::broker::admit_use(
            record,
            core_secret::broker::UseAsk {
                granted: Some(binding),
                request,
                hold: None,
            },
            &core_secret::broker::RequestTable::default(),
        )
        .expect("use admitted");
        let req = renewal_request(&gate.keystore, record, None, &admitted)
            .expect("renewal request builds")
            .expect("record renews itself");
        String::from_utf8(req.body().to_vec()).expect("utf8 body")
    }

    fn bought_answer(access: &str, refresh: Option<&str>) -> core_secret::renewal::Bought {
        let refresh = refresh
            .map(|r| format!(r#","refresh_token":"{r}""#))
            .unwrap_or_default();
        let body = format!(r#"{{"access_token":"{access}","expires_in":3600{refresh}}}"#);
        let RenewalAnswer::Bought(bought) = read_renewal_answer(200, body.as_bytes()) else {
            panic!("expected RenewalAnswer::Bought");
        };
        bought
    }

    #[test]
    fn settle_keeps_replaced_value_across_transient_deposit_failure_and_commits_on_retry() {
        let dir = tempfile::tempdir().unwrap();
        let ks = core_secret::Keystore::open(dir.path()).unwrap();
        let mut gate = test_gate(ks);
        let login = put_custody(
            &mut gate,
            "stand-in-refresh-0001",
            renewing_placement(),
            "put-1",
            10,
        );
        gate.renewed
            .2
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(PendingReplacement {
                login: login.id.0,
                from_version: 1,
                bought: bought_answer("stand-in-access-0001", Some("stand-in-refresh-0002")),
                deposited: None,
            });

        // Blocking `keystore.sealed.next` with a directory makes `Keystore::save` fail with
        // `KEYSTORE_IO` for every user.
        let blocker = dir.path().join("keystore.sealed.next");
        std::fs::create_dir(&blocker).unwrap();

        let err = settle(&mut gate, test_times(100)).unwrap_err();
        assert_eq!(err.word, core_secret::words::KEYSTORE_IO);
        assert_eq!(read_custody(&gate, login.id.0).version(), 1);
        assert!(
            renewal_body(&gate, &read_custody(&gate, login.id.0)).contains("stand-in-refresh-0001")
        );
        {
            let queued = gate.renewed.2.lock().unwrap();
            assert_eq!(queued.len(), 1);
            assert!(queued[0].bought.has_replaced());
            assert!(queued[0].deposited.is_none());
        }

        std::fs::remove_dir(&blocker).unwrap();
        settle(&mut gate, test_times(101)).unwrap();

        let updated = read_custody(&gate, login.id.0);
        assert_eq!(updated.version(), 2);
        assert!(renewal_body(&gate, &updated).contains("stand-in-refresh-0002"));
        assert!(gate.renewed.2.lock().unwrap().is_empty());
    }

    #[test]
    fn settle_preserves_deposited_replacement_across_commit_failure_and_sweep_until_retry() {
        let mut gate = test_gate(core_secret::Keystore::in_memory());
        let login = put_custody(
            &mut gate,
            "stand-in-refresh-0001",
            renewing_placement(),
            "put-commit-retry",
            10,
        );
        gate.renewed
            .keep((login.id.0, 1), b"stand-in-access-0001", None);
        gate.renewed
            .2
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(PendingReplacement {
                login: login.id.0,
                from_version: 1,
                bought: bought_answer("stand-in-access-0001", Some("stand-in-refresh-0002")),
                deposited: None,
            });

        // Force `tick::land` to return `gate.stale` while custody remains at version 1.
        let saved_seq = gate.folded.store_seq;
        std::sync::Arc::make_mut(&mut gate.folded).store_seq = saved_seq + 1;

        let err = settle(&mut gate, test_times(100)).unwrap_err();
        assert_eq!(err.word, crate::words::STALE);
        assert_eq!(read_custody(&gate, login.id.0).version(), 1);
        let pending = {
            let queued = gate.renewed.2.lock().unwrap();
            assert_eq!(queued.len(), 1);
            assert!(!queued[0].bought.has_replaced());
            queued[0].deposited.expect("deposit handle saved for retry")
        };
        assert!(gate.renewed.pending_deposits().contains(&pending));
        assert!(gate.keystore.holds_wrapping_key(&pending.0));

        // A deposit sweep between the failed commit and the retry must leave the pending deposit intact.
        let swept = crate::tick::deposits::sweep(&mut gate).unwrap();
        assert_eq!((swept.waiting, swept.dropped), (1, 0));
        assert!(gate.keystore.holds_wrapping_key(&pending.0));

        // Restore the folded sequence and retry settle: reuses `pending` and commits version 2.
        std::sync::Arc::make_mut(&mut gate.folded).store_seq = saved_seq;
        settle(&mut gate, test_times(101)).unwrap();

        let updated = read_custody(&gate, login.id.0);
        assert_eq!(updated.version(), 2);
        assert!(renewal_body(&gate, &updated).contains("stand-in-refresh-0002"));
        assert!(gate.renewed.2.lock().unwrap().is_empty());
        assert!(gate.renewed.pending_deposits().is_empty());
        assert_eq!(
            gate.renewed.held(&(login.id.0, 2), None, 60),
            Some(b"stand-in-access-0001".to_vec())
        );

        let swept_after = crate::tick::deposits::sweep(&mut gate).unwrap();
        assert_eq!((swept_after.kept, swept_after.dropped), (1, 0));
    }

    #[test]
    fn permanent_custody_refusal_does_not_poison_later_settles_or_other_entries() {
        let mut gate = test_gate(core_secret::Keystore::in_memory());
        let plain = put_custody(
            &mut gate,
            "stand-in-plain-0001",
            core_secret::broker::Placement::BearerHeader,
            "put-plain",
            10,
        );
        let missing_dep = put_custody(
            &mut gate,
            "stand-in-refresh-missing-1",
            renewing_placement(),
            "put-missing-dep",
            11,
        );
        let valid = put_custody(
            &mut gate,
            "stand-in-refresh-valid-1",
            renewing_placement(),
            "put-valid",
            12,
        );
        let plain_ended = put_custody(
            &mut gate,
            "stand-in-plain-0002",
            core_secret::broker::Placement::BearerHeader,
            "put-plain-ended",
            13,
        );
        let valid_ended = put_custody(
            &mut gate,
            "stand-in-refresh-ended-1",
            renewing_placement(),
            "put-valid-ended",
            14,
        );

        {
            let mut queued = gate.renewed.2.lock().unwrap();
            queued.push(PendingReplacement {
                login: plain.id.0,
                from_version: 1,
                bought: bought_answer("stand-in-access-plain", Some("stand-in-refresh-plain")),
                deposited: None,
            });
            queued.push(PendingReplacement {
                login: missing_dep.id.0,
                from_version: 1,
                bought: bought_answer("stand-in-access-missing", None),
                deposited: Some(PendingHandle(core_secret::WrapKeyHandle(test_id(
                    "nonexistent-deposit",
                )))),
            });
            queued.push(PendingReplacement {
                login: valid.id.0,
                from_version: 1,
                bought: bought_answer("stand-in-access-valid", Some("stand-in-refresh-valid-2")),
                deposited: None,
            });
        }
        gate.renewed.ended(plain_ended.id.0, 1);
        gate.renewed.ended(valid_ended.id.0, 1);

        let err = settle(&mut gate, test_times(100)).unwrap_err();
        assert_eq!(err.word, core_secret::words::WRONG_SECRET);

        // Both valid entries settled cleanly in the same call despite the permanent failures ahead of them.
        let updated_valid = read_custody(&gate, valid.id.0);
        assert_eq!(updated_valid.version(), 2);
        assert!(renewal_body(&gate, &updated_valid).contains("stand-in-refresh-valid-2"));
        assert!(
            read_custody(&gate, valid_ended.id.0)
                .versions
                .last()
                .unwrap()
                .sealed
                .is_none()
        );

        // All permanent entries were dropped so the next settle succeeds cleanly.
        assert!(gate.renewed.2.lock().unwrap().is_empty());
        assert!(gate.renewed.1.lock().unwrap().is_empty());
        settle(&mut gate, test_times(101)).unwrap();
    }

    #[test]
    fn settle_drops_stale_v1_replacement_and_ended_notice_after_owner_reconnect_to_v2() {
        let mut gate = test_gate(core_secret::Keystore::in_memory());
        let login_replace = put_custody(
            &mut gate,
            "stand-in-refresh-a-v1",
            renewing_placement(),
            "put-owner-a",
            10,
        );
        let login_end = put_custody(
            &mut gate,
            "stand-in-refresh-b-v1",
            renewing_placement(),
            "put-owner-b",
            11,
        );

        // Queue v1 replacement and v1 ended notice before the Owner reconnects both logins to v2.
        gate.renewed
            .2
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(PendingReplacement {
                login: login_replace.id.0,
                from_version: 1,
                bought: bought_answer("stand-in-access-a", Some("stand-in-refresh-a-stale")),
                deposited: None,
            });
        gate.renewed.ended(login_end.id.0, 1);

        // Owner rotates both logins to version 2 with fresh credentials.
        for (login, new_val, call) in [
            (&login_replace, "stand-in-refresh-a-owner-v2", "rot-owner-a"),
            (&login_end, "stand-in-refresh-b-owner-v2", "rot-owner-b"),
        ] {
            let row = gate
                .store
                .snapshot()
                .get(&RowKey::by_id(TABLE_CUSTODY, login.id.0))
                .unwrap();
            let (rotated, _) = core_secret::custody::rotate(
                &mut gate.keystore,
                login,
                core_secret::SecretValue::from_text(new_val),
                test_id("owner"),
                Moment(50),
            )
            .unwrap();
            commit_custody_row(
                &mut gate,
                &rotated,
                core_rows::store::Expected::Version(row.version()),
                call,
                50,
            );
            crate::tick::deposits::sweep(&mut gate).unwrap();
        }

        // Settle must drop both stale v1 entries cleanly and preserve both v2 Owner logins.
        settle(&mut gate, test_times(100)).unwrap();

        let after_a = read_custody(&gate, login_replace.id.0);
        assert_eq!(after_a.version(), 2);
        assert!(renewal_body(&gate, &after_a).contains("stand-in-refresh-a-owner-v2"));

        let after_b = read_custody(&gate, login_end.id.0);
        assert_eq!(after_b.version(), 2);
        assert!(after_b.versions.last().unwrap().sealed.is_some());
        assert!(renewal_body(&gate, &after_b).contains("stand-in-refresh-b-owner-v2"));

        assert!(gate.renewed.2.lock().unwrap().is_empty());
        assert!(gate.renewed.1.lock().unwrap().is_empty());
    }
}
