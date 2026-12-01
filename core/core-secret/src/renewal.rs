//! A login that renews itself, beyond the one request that renews it ([`crate::broker::renewal_request`]): the
//! client the login was given to, when its short-lived value is bought again, what the issuer's answer says, and
//! the two moves of custody that answer can ask for: a replaced kept value, and a login the issuer ended.
//!
//! Everything here is a judgement over values or a move in the two phases of custody (card T27). The Gate reads
//! the rows, sends the request through the host's port, holds the short-lived value in its memory and commits
//! what a move gives back. Nothing here is in a pack's hands: a pack names a login by its handle and no more.
// PORTED FROM crates/oneiron/src/connector_key/setup.rs @ fc850abbb26 (`exchange_google_refresh`: the form of a renewal names the client by `client_id`, and by `client_secret` when it has one) and crates/oneiron/src/connector_key/setup/microsoft_code.rs (a refresh that answers with a newer refresh value is written back to custody).

use crate::custody::{CustodyReceipt, CustodyRecord, Handle, PendingHandle, SecretValue, deposit, must_be_kept, open_version, rotate_deposited};
use crate::envelope::wipe_vec;
use crate::{Keystore, words};
use core_base::register::{Name, Refusal};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The client a login that renews itself was given to at its issuer (RFC 6749, 2.1 "Client Types"). The Owner
/// names it in the placement of the login's put ([`crate::broker::Placement::BearerRenewedByClient`]); a pack never does. The id
/// is no secret and stands in the custody row. The secret never does: the row holds its handle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenewalClient {
    /// A public client: it has no secret, and its id alone goes in the renewal.
    Public { id: String },
    /// A confidential client: its id, and its secret by the handle of the kept value that holds it (a put of the
    /// vault's or the host's, with [`crate::broker::Placement::ClientSecret`] of the same issuer).
    Confidential { id: String, secret: Handle },
}

impl RenewalClient {
    /// The client's id at the issuer.
    pub fn id(&self) -> &str {
        match self {
            RenewalClient::Public { id } | RenewalClient::Confidential { id, .. } => id,
        }
    }
    /// The handle of the kept value the Gate reads for a renewal; `None` for a public client.
    pub fn secret(&self) -> Option<Handle> {
        match self {
            RenewalClient::Public { .. } => None,
            RenewalClient::Confidential { secret, .. } => Some(*secret),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Renewal ahead of expiry
// ---------------------------------------------------------------------------------------------

/// How many seconds before its end a short-lived value stops being placed and is bought again. Normal.
pub const KEY_RENEW_AHEAD_SECONDS: Name = Name::new("secret.renew_ahead_seconds");
/// The default of [`KEY_RENEW_AHEAD_SECONDS`]: longer than a request takes, far shorter than a value lives.
pub const RENEW_AHEAD_SECONDS_DEFAULT: u64 = 60;

/// The declaration of [`KEY_RENEW_AHEAD_SECONDS`], declared beside its rule as the crypto policy's key is. Neither
/// end of it guards a loss, so its values are not compared and an unreadable row reads as the default.
pub fn renew_ahead_key() -> KeyDecl {
    let default = Value::Int(RENEW_AHEAD_SECONDS_DEFAULT as i64);
    KeyDecl::new(KEY_RENEW_AHEAD_SECONDS, default.clone(), default, CompareRule::NotComparable)
}

/// The seconds in force of [`KEY_RENEW_AHEAD_SECONDS`], from the value the Gate read: a value that is missing,
/// not an `Int` or below zero reads as the default.
pub fn renew_ahead_in_force(value: Option<&Value>) -> u64 {
    value.and_then(Value::as_int).and_then(|seconds| u64::try_from(seconds).ok()).unwrap_or(RENEW_AHEAD_SECONDS_DEFAULT)
}

/// The moment a short-lived value ends: the moment it was bought and the life the issuer's answer names
/// ([`Bought::lives_seconds`]). `None` when the answer names none: such a value is placed until the far side
/// refuses it ([`renews_after_refusal`]).
pub fn expiry(bought: Moment, lives_seconds: Option<u64>) -> Option<Moment> {
    lives_seconds.map(|seconds| Moment(bought.0.saturating_add(seconds.saturating_mul(1000))))
}

/// True when a short-lived value that ends at `expiry` is bought again before the request is placed: at `now`
/// it has ended, or ends within `ahead_seconds`. The Gate asks this at each use, with the moment handed in.
pub fn renewal_due(now: Moment, expiry: Option<Moment>, ahead_seconds: u64) -> bool {
    expiry.is_some_and(|end| now.0.saturating_add(ahead_seconds.saturating_mul(1000)) >= end.0)
}

/// The status by which a far side says that the value it was handed is not, or no longer, a login.
pub const NOT_AUTHORIZED: u16 = 401;

/// True when the answer to a placed request forces one renewal, after which the request is sent once more: the
/// far side answered [`NOT_AUTHORIZED`] to a short-lived value and no renewal was forced for this request before.
/// One request forces one renewal: a second refusal goes to the caller as it is, so nothing loops. (Whether the
/// request may be sent a second time at all is the Gate's to know: a read, or an effect declared safe to repeat.)
pub fn renews_after_refusal(status: u16, forced_before: bool) -> bool {
    status == NOT_AUTHORIZED && !forced_before
}

// ---------------------------------------------------------------------------------------------
// The issuer's answer
// ---------------------------------------------------------------------------------------------

/// What an issuer answered to a renewal, as [`read_renewal_answer`] reads it. It prints no value.
#[derive(Debug)]
pub enum RenewalAnswer {
    /// A short-lived value, and what came with it.
    Bought(Bought),
    /// The issuer refused the kept value itself (`invalid_grant`): it was ended, or replaced in a renewal whose
    /// answer never arrived and then tried once more. The Gate commits [`end_login`]; the Owner connects again.
    LoginEnded,
    /// The issuer refused the client (`invalid_client`, `unauthorized_client`): its id or its secret is not, or no
    /// longer, what the issuer knows. Nothing of the login changes.
    ClientRefused,
    /// No answer that says any of these (the issuer was not reached, it failed, its answer does not read).
    /// Nothing changes: the kept value stays, and the next use sends it once more.
    NoAnswer,
}

impl RenewalAnswer {
    /// The refusal of the use when the renewal bought nothing and custody has the word for it. `None` for a
    /// bought value, and for no answer (the Gate's own word says that the renewal failed).
    pub fn refusal(&self, issuer: &str) -> Option<Refusal> {
        match self {
            RenewalAnswer::LoginEnded => Some(login_ended(issuer)),
            RenewalAnswer::ClientRefused => Some(Refusal::new(words::CLIENT_NOT_CONNECTED, format!("the issuer {issuer} refused the login's client: connect the client again (its id in the login's placement, its secret by a rotation of the kept value that holds it)"))),
            RenewalAnswer::Bought(_) | RenewalAnswer::NoAnswer => None,
        }
    }
}

fn login_ended(issuer: &str) -> Refusal {
    Refusal::new(words::LOGIN_ENDED, format!("the issuer {issuer} ended this login, and no request is sent for it: connect it again (a rotation of the kept value with a new one from the issuer; its handle stays)"))
}

/// What a renewal bought: the short-lived value, how long the issuer says it lives, and the new kept value when
/// the issuer replaced the one it was sent. It prints no value and is wiped when dropped.
pub struct Bought {
    short_lived: Vec<u8>,
    /// `expires_in` of the answer, in seconds; `None` when the answer names none ([`expiry`]).
    pub lives_seconds: Option<u64>,
    replaced: Option<SecretValue>,
}

impl Bought {
    /// The short-lived value: for [`crate::broker::place_renewed`] and the Gate's memory only.
    pub fn short_lived(&self) -> &[u8] {
        &self.short_lived
    }
}

impl Drop for Bought {
    fn drop(&mut self) {
        wipe_vec(&mut self.short_lived);
    }
}

impl fmt::Debug for Bought {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bought(lives {:?} s, a new kept value: {})", self.lives_seconds, self.replaced.is_some())
    }
}

/// The value of the member `name` in the JSON object `body`, and whether it is a string: a string with no escape
/// in it, closed by its quote and not empty, or a run of digits. `None` otherwise. Only a name that a colon
/// follows counts, so a string that merely says the name is passed over.
fn json_member<'a>(body: &'a [u8], name: &str) -> Option<(bool, &'a [u8])> {
    let quoted = format!("\"{name}\"");
    let mut from = 0;
    while let Some(found) = body[from..].windows(quoted.len()).position(|w| w == quoted.as_bytes()) {
        from += found + quoted.len();
        let Some(rest) = body[from..].trim_ascii_start().strip_prefix(b":") else { continue };
        let rest = rest.trim_ascii_start();
        let (is_text, value, end) = match rest.strip_prefix(b"\"") {
            Some(text) => (true, text, text.iter().position(|b| *b == b'"')?),
            None => (false, rest, rest.iter().position(|b| !b.is_ascii_digit()).unwrap_or(rest.len())),
        };
        return (end > 0 && !value[..end].contains(&b'\\')).then_some((is_text, &value[..end]));
    }
    None
}

/// [`json_member`], when the member is a string.
fn json_text<'a>(body: &'a [u8], name: &str) -> Option<&'a [u8]> {
    json_member(body, name).filter(|(is_text, _)| *is_text).map(|(_, text)| text)
}

/// Reads an issuer's answer to a renewal (RFC 6749, 5.1 and 5.2): status 200 with `access_token`, and with it
/// `expires_in` and a new `refresh_token` when the issuer names them; or a refusal by its `error`. The caller
/// wipes `body`; nothing of it is kept but inside the [`Bought`] this gives.
pub fn read_renewal_answer(status: u16, body: &[u8]) -> RenewalAnswer {
    if status == 200 {
        let Some(short_lived) = json_text(body, "access_token") else { return RenewalAnswer::NoAnswer };
        let lives_seconds = json_member(body, "expires_in").and_then(|(_, n)| std::str::from_utf8(n).ok()?.parse().ok());
        let replaced = json_text(body, "refresh_token").map(|value| SecretValue::new(value.to_vec()));
        return RenewalAnswer::Bought(Bought { short_lived: short_lived.to_vec(), lives_seconds, replaced });
    }
    match (status, json_text(body, "error")) {
        (400 | 401, Some(b"invalid_grant")) => RenewalAnswer::LoginEnded,
        (400 | 401, Some(b"invalid_client" | b"unauthorized_client")) => RenewalAnswer::ClientRefused,
        _ => RenewalAnswer::NoAnswer,
    }
}

// ---------------------------------------------------------------------------------------------
// A replaced kept value, and a login the issuer ended
// ---------------------------------------------------------------------------------------------

fn must_renew_itself(record: &CustodyRecord) -> Result<(), Refusal> {
    must_be_kept(record)?;
    match record.placement.renewal() {
        Some(_) => Ok(()),
        None => Err(Refusal::new(words::WRONG_SECRET, "the record is of a value that does not renew itself")),
    }
}

/// Refuses a login the issuer ended ([`end_login`]) with `secret.login_ended`, before any request for it is made.
pub(crate) fn must_not_be_ended(record: &CustodyRecord) -> Result<(), Refusal> {
    match (record.placement.renewal(), record.versions.last()) {
        (Some((issuer, _, _)), Some(newest)) if newest.sealed.is_none() => Err(login_ended(&issuer.host)),
        _ => Ok(()),
    }
}

/// The first phase of keeping a replaced value (card T27: what adds is saved in the keystore first): the new kept
/// value that the issuer's answer names is deposited for this login, and taken out of `bought`. `None`: the answer
/// names none, or names the value custody already holds, and nothing is replaced. The Gate then commits
/// [`replace_deposited`]; a deposit that no committed record names is swept, as a rotation's is.
pub fn deposit_replaced(keystore: &mut Keystore, record: &CustodyRecord, bought: &mut Bought) -> Result<Option<PendingHandle>, Refusal> {
    let Some(new) = bought.replaced.take() else { return Ok(None) };
    must_renew_itself(record)?;
    let mut held = open_version(keystore, record, record.version())?;
    let same = held == new.bytes();
    wipe_vec(&mut held);
    if same { Ok(None) } else { deposit(keystore, new, Some(record.id)).map(Some) }
}

/// The second phase, the row the Gate commits: the deposit becomes the next version of the SAME kept value (the
/// handle a pack's row holds stays), and the sealed bytes of every older version leave the record with it. PURE.
/// After the commit [`crate::custody::retire_after`] retires the older versions' wrapping keys against its
/// witness, so the replaced value opens in no copy of the store; its fingerprint stays, and it stays masked
/// (SE-4). A commit that is refused or lost leaves the old value kept: the next use sends it once more, and an
/// issuer that then refuses it ends the login ([`end_login`]).
pub fn replace_deposited(keystore: &Keystore, record: &CustodyRecord, pending: PendingHandle, now: Moment) -> Result<(CustodyRecord, CustodyReceipt), Refusal> {
    must_renew_itself(record)?;
    let (mut next, _) = rotate_deposited(keystore, record, pending, record.id.0, now)?;
    let to = next.version();
    next.versions.iter_mut().filter(|v| v.number != to).for_each(|v| v.sealed = None);
    Ok((next, CustodyReceipt::ReplacedByIssuer { secret: record.id, from: record.version(), to }))
}

/// The issuer refused the kept value itself ([`RenewalAnswer::LoginEnded`]): the sealed bytes of every version
/// leave the record, and that is the mark (a custody row is also written positionally and cannot grow a field).
/// From then on a renewal of this login, and a placing of a short-lived value it bought, is refused with
/// `secret.login_ended` and no request is made for it, so nothing loops; the Owner connects again by a rotation,
/// under the same handle. PURE.
pub fn end_login(record: &CustodyRecord) -> Result<(CustodyRecord, CustodyReceipt), Refusal> {
    must_renew_itself(record)?;
    let mut next = record.clone();
    next.versions.iter_mut().for_each(|v| v.sealed = None);
    Ok((next, CustodyReceipt::LoginEnded { secret: record.id, version: record.version() }))
}
