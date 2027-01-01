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
use super::{OutsidePort, SendOutcome, wipe, words};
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

#[cfg(test)]
mod tests;
