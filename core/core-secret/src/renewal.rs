//! A login that renews itself, beyond the one request that renews it ([`crate::broker::renewal_request`]): the
//! client the login was given to, when its short-lived value is bought again, what the issuer's answer says, and
//! the two moves of custody that answer can ask for: a replaced kept value, and a login the issuer ended.
//!
//! Everything here is a judgement over values or a move in the two phases of custody (card T27). The Gate reads
//! the rows, sends the request through the host's port, holds the short-lived value in its memory and commits
//! what a move gives back. Nothing here is in a pack's hands: a pack names a login by its handle and no more.
// PORTED FROM crates/oneiron/src/connector_key/setup.rs @ fc850abbb26 (`exchange_google_refresh`: the form of a renewal names the client by `client_id`, and by `client_secret` when it has one) and crates/oneiron/src/connector_key/setup/microsoft_code.rs (a refresh that answers with a newer refresh value is written back to custody).

use crate::custody::{
    CustodyReceipt, CustodyRecord, Handle, PendingHandle, SecretValue, deposit_borrowed_from,
    must_be_kept, open_version, rotate_deposited,
};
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

    /// True when the issuer's answer carried a replaced refresh value that has not yet been
    /// deposited or cleared by [`deposit_replaced`].
    pub fn has_replaced(&self) -> bool {
        self.replaced.is_some()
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

/// A reader over the bytes of one JSON text (RFC 8259). It checks what it passes over and copies nothing: a
/// string is given as its raw bytes between the quotes, and [`unescaped`] makes the one copy of a value read.
struct Json<'a>(&'a [u8]);

/// How many containers, objects and lists alike, may stand around a value of an answer; a deeper one is no answer.
const JSON_DEPTH: u8 = 16;

impl<'a> Json<'a> {
    fn blank(&mut self) {
        while let [b' ' | b'\t' | b'\n' | b'\r', rest @ ..] = self.0 {
            self.0 = rest;
        }
    }

    fn eat(&mut self, byte: u8) -> Option<()> {
        self.0 = self.0.strip_prefix(&[byte])?;
        Some(())
    }

    /// A string: its raw bytes, every escape in them one that JSON allows, no control byte, whole UTF-8.
    fn string(&mut self) -> Option<&'a [u8]> {
        self.eat(b'"')?;
        let from = self.0;
        loop {
            let escaped = match *self.0.first()? {
                b'"' => break,
                b'\\' => match *self.0.get(1)? {
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => 2,
                    b'u' if self.0.get(2..6)?.iter().all(u8::is_ascii_hexdigit) => 6,
                    _ => return None,
                },
                0..=0x1f => return None,
                _ => 1,
            };
            self.0 = &self.0[escaped..];
        }
        let raw = &from[..from.len() - self.0.len()];
        self.eat(b'"')?;
        std::str::from_utf8(raw).is_ok().then_some(raw)
    }

    /// A number, `true`, `false` or `null`: its bytes.
    fn plain(&mut self) -> Option<&'a [u8]> {
        let len = self.0.iter().position(|byte| !matches!(byte, b'0'..=b'9' | b'a'..=b'z' | b'-' | b'+' | b'.' | b'E')).unwrap_or(self.0.len());
        let (run, rest) = self.0.split_at(len);
        self.0 = rest;
        // A number: `-`? then `0` or digits with no leading zero, then `.digits`?, then an exponent?.
        let digits = |text: &mut &[u8]| {
            let count = text.iter().take_while(|byte| byte.is_ascii_digit()).count();
            *text = &text[count..];
            count
        };
        let mut number = run.strip_prefix(b"-").unwrap_or(run);
        let whole = number;
        let mut is_number = digits(&mut number) > 0 && (whole[0] != b'0' || whole.len() - number.len() == 1);
        if let Some(fraction) = number.strip_prefix(b".") {
            number = fraction;
            is_number &= digits(&mut number) > 0;
        }
        if let [b'e' | b'E', exponent @ ..] = number {
            number = exponent.strip_prefix(b"+").or(exponent.strip_prefix(b"-")).unwrap_or(exponent);
            is_number &= digits(&mut number) > 0;
        }
        ((is_number && number.is_empty()) || matches!(run, b"true" | b"false" | b"null")).then_some(run)
    }

    /// Passes over one value of any kind, checked to its end. `depth` counts the containers around it: this is
    /// the ONE place that descends, and the bound is asked before either kind of container is entered.
    fn skip(&mut self, depth: u8) -> Option<()> {
        match *self.0.first()? {
            b'"' => self.string().map(|_| ()),
            b'{' | b'[' if depth >= JSON_DEPTH => None,
            b'{' => self.members(&mut |json, _| json.skip(depth + 1)),
            b'[' => {
                self.eat(b'[')?;
                self.blank();
                if self.eat(b']').is_some() {
                    return Some(());
                }
                loop {
                    self.blank();
                    self.skip(depth + 1)?;
                    self.blank();
                    if self.eat(b',').is_none() {
                        return self.eat(b']');
                    }
                }
            }
            _ => self.plain().map(|_| ()),
        }
    }

    /// One object: `member` is handed the raw name of each member and reads its value.
    fn members(&mut self, member: &mut dyn FnMut(&mut Json<'a>, &'a [u8]) -> Option<()>) -> Option<()> {
        self.eat(b'{')?;
        self.blank();
        if self.eat(b'}').is_some() {
            return Some(());
        }
        loop {
            self.blank();
            let name = self.string()?;
            self.blank();
            self.eat(b':')?;
            self.blank();
            member(self, name)?;
            self.blank();
            if self.eat(b',').is_none() {
                return self.eat(b'}');
            }
        }
    }
}

/// Hands `each` what the raw form of a JSON string stands for, in order: every run of bytes with no escape as a
/// slice of `rest` itself (no byte of it is copied anywhere), and what each escape stands for from a scratch of
/// four bytes that is wiped. The ONE decoder of an escape. `None` where a `\u` escape is half of a pair, or
/// where `each` ends it.
fn decoded(mut rest: &[u8], each: &mut dyn FnMut(&[u8]) -> Option<()>) -> Option<()> {
    fn unit(rest: &mut &[u8]) -> Option<u32> {
        let (hex, tail) = rest.split_first_chunk::<4>()?;
        *rest = tail;
        u32::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
    }
    while !rest.is_empty() {
        let (run, escaped) = rest.split_at(rest.iter().position(|byte| *byte == b'\\').unwrap_or(rest.len()));
        if !run.is_empty() {
            each(run)?;
        }
        // What is left is empty, or starts at the backslash of an escape.
        let Some((_, after)) = escaped.split_first() else { return Some(()) };
        let (&escape, tail) = after.split_first()?;
        rest = tail;
        let stands_for = match escape {
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let first = unit(&mut rest)?;
                let code = if (0xD800..0xDC00).contains(&first) {
                    rest = rest.strip_prefix(b"\\u")?;
                    let second = unit(&mut rest).filter(|second| (0xDC00..0xE000).contains(second))?;
                    0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
                } else {
                    first
                };
                char::from_u32(code)?
            }
            plain => char::from(plain),
        };
        let mut utf8 = [0u8; 4];
        let went_on = each(stands_for.encode_utf8(&mut utf8).as_bytes());
        crate::envelope::wipe(&mut utf8);
        went_on?;
    }
    Some(())
}

/// The bytes that the raw form of a JSON string stands for, in storage sized once (what an escape stands for is
/// never longer than the escape); the caller wipes it. `None`, with the storage wiped, where a `\u` escape is
/// half of a pair.
fn unescaped(raw: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(raw.len());
    if decoded(raw, &mut |bytes| Some(out.extend_from_slice(bytes))).is_none() {
        wipe_vec(&mut out);
        return None;
    }
    Some(out)
}

/// `Some(true)` when the raw form of a JSON string stands for exactly `text`, compared on the borrowed bytes: no
/// copy of the string is made, so none is left behind. `None` where the string stands for no text ([`decoded`]).
fn stands_for(raw: &[u8], text: &[u8]) -> Option<bool> {
    let mut left = Some(text);
    decoded(raw, &mut |bytes| Some(left = left.and_then(|rest| rest.strip_prefix(bytes))))?;
    Some(left.is_some_and(<[u8]>::is_empty))
}

/// The four members a renewal's answer is read for, in this order.
const ANSWER_MEMBERS: [&[u8]; 4] = [b"access_token", b"refresh_token", b"expires_in", b"error"];

/// The members of [`ANSWER_MEMBERS`] at the TOP LEVEL of `body`, each as whether it is a string and its raw bytes
/// (a value that is an object or a list: no string, no bytes). `None` unless `body` is one complete JSON object
/// and nothing else, with none of the four named twice; a name is compared as what its escapes stand for, on the
/// borrowed bytes ([`stands_for`]): a name is never copied, so a name that reflects a credential leaves no copy.
fn answer_members(body: &[u8]) -> Option<[Option<(bool, &[u8])>; ANSWER_MEMBERS.len()]> {
    let mut found = [None; ANSWER_MEMBERS.len()];
    let mut json = Json(body);
    json.blank();
    json.members(&mut |json, raw_name| {
        // Every one of the four is asked, so a name that stands for no text is no answer whichever member it is near.
        let is = ANSWER_MEMBERS.map(|name| stands_for(raw_name, name));
        let Some(at) = is.iter().position(|is| *is == Some(true)) else { return is[0].and_then(|_| json.skip(0)) };
        let value = match json.0.first()? {
            b'"' => (true, json.string()?),
            b'{' | b'[' => (false, json.skip(0).map(|()| &b""[..])?),
            _ => (false, json.plain()?),
        };
        found[at].replace(value).is_none().then_some(())
    })?;
    json.blank();
    json.0.is_empty().then_some(found)
}

/// Reads an issuer's answer to a renewal (RFC 6749, 5.1 and 5.2): status 200 with `access_token`, and with it
/// `expires_in` and a new `refresh_token` when the issuer names them; or a refusal by its `error`. The answer is
/// ONE complete JSON object and these are members of its top level: a member of a nested value says nothing. A
/// value is what its escapes stand for, held in storage that is wiped. An answer that does not read whole, that
/// names one of these members twice, or whose `access_token` or `refresh_token` is not a string that holds a
/// value is [`RenewalAnswer::NoAnswer`]: custody does not change on it. The caller wipes `body`; nothing of it
/// is kept but inside the [`Bought`] this gives.
pub fn read_renewal_answer(status: u16, body: &[u8]) -> RenewalAnswer {
    let Some([access, refresh, expires_in, error]) = answer_members(body) else { return RenewalAnswer::NoAnswer };
    // A credential: a string that holds a value. `Err`: the member is there and is none.
    let credential = |member: Option<(bool, &[u8])>| match member {
        None => Ok(None),
        Some((true, raw)) if !raw.is_empty() => unescaped(raw).map(Some).ok_or(()),
        Some(_) => Err(()),
    };
    if status == 200 {
        let lives_seconds = expires_in.and_then(|(_, seconds)| std::str::from_utf8(seconds).ok()?.parse().ok());
        return match (credential(access), credential(refresh)) {
            (Ok(Some(short_lived)), Ok(replaced)) => RenewalAnswer::Bought(Bought { short_lived, lives_seconds, replaced: replaced.map(SecretValue::new) }),
            // One of the two is no credential: the other, where it was read, is wiped and nothing is bought.
            (access, refresh) => {
                [access, refresh].into_iter().flatten().flatten().for_each(|mut read| wipe_vec(&mut read));
                RenewalAnswer::NoAnswer
            }
        };
    }
    // The verdict is what the value stands for: an escaped spelling of a code is that code.
    let error_is = |code: &[u8]| matches!(error, Some((true, raw)) if stands_for(raw, code) == Some(true));
    match status {
        400 | 401 if error_is(b"invalid_grant") => RenewalAnswer::LoginEnded,
        400 | 401 if error_is(b"invalid_client") || error_is(b"unauthorized_client") => RenewalAnswer::ClientRefused,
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
/// value that the issuer's answer names is deposited for this login, and cleared from `bought` only once the
/// deposit succeeds (or matches the value custody already holds). On any error, `bought` keeps the replaced value
/// for the next try. `None`: the answer names none, or names the value custody already holds, and nothing is
/// replaced. Every random byte of the deposit comes from `draw`, the host's ([`crate::custody::deposit_from`]).
/// The Gate then commits [`replace_deposited`]; a deposit that no committed record names is swept, as a rotation's is.
pub fn deposit_replaced(
    keystore: &mut Keystore,
    record: &CustodyRecord,
    bought: &mut Bought,
    draw: &mut crate::Draw<'_>,
) -> Result<Option<PendingHandle>, Refusal> {
    let Some(new) = bought.replaced.as_ref() else { return Ok(None) };
    must_renew_itself(record)?;
    let mut held = open_version(keystore, record, record.version())?;
    let same = held == new.bytes();
    wipe_vec(&mut held);
    if same {
        bought.replaced = None;
        return Ok(None);
    }
    let pending = deposit_borrowed_from(keystore, new, Some(record.id), draw)?;
    bought.replaced = None;
    Ok(Some(pending))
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
/// under the same handle. PURE. The commit that puts this row OWES the retirement of the login's keys, as a
/// rotation's does (`Batch::owe` of [`crate::custody::WORK_RETIRE_KEYS`] with the value's id): after it
/// [`crate::custody::retire_after`], or the resume after a stop, retires every version's key, the newest too,
/// so the row as it was before the end opens nothing in any copy of the store.
pub fn end_login(record: &CustodyRecord) -> Result<(CustodyRecord, CustodyReceipt), Refusal> {
    must_renew_itself(record)?;
    let mut next = record.clone();
    next.versions.iter_mut().for_each(|v| v.sealed = None);
    Ok((next, CustodyReceipt::LoginEnded { secret: record.id, version: record.version() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCESS: &str = "stand-in-access-0001";

    fn bought(body: &str) -> Option<Bought> {
        match read_renewal_answer(200, body.as_bytes()) {
            RenewalAnswer::Bought(bought) => Some(bought),
            _ => None,
        }
    }

    /// The reading of the renewal piece, MED on this file: the issuer's answer is ONE complete JSON object, and
    /// its verdict and its values are members of its TOP level. A member of a nested object says nothing; an
    /// answer that is cut short, that has bytes after its object, or that names a credential twice or as no
    /// string buys nothing and ends nothing, so custody does not change on it.
    #[test]
    fn an_issuers_answer_is_read_as_one_complete_object_from_its_top_level_alone() {
        assert!(matches!(read_renewal_answer(400, br#"{"error": "invalid_grant"}"#), RenewalAnswer::LoginEnded));
        assert!(matches!(read_renewal_answer(400, br#"{"detail": {"error": "invalid_grant"}}"#), RenewalAnswer::NoAnswer), "a nested member is no verdict");
        assert!(matches!(read_renewal_answer(400, br#"{"error": "invalid_grant", "error": "invalid_client"}"#), RenewalAnswer::NoAnswer), "two verdicts are none");
        assert!(bought(&format!(r#"{{"access_token": "{ACCESS}", "expires_in": 3600}}"#)).is_some());
        let not_an_answer = [
            format!(r#"{{"access_token": "{ACCESS}", "expires_in": 36"#),
            format!(r#"{{"access_token": "{ACCESS}"}} and more"#),
            format!(r#"{{"data": {{"access_token": "{ACCESS}"}}}}"#),
            format!(r#"{{"access_token": "{ACCESS}", "access_token": "stand-in-access-0002"}}"#),
            format!(r#"{{"access_token": "{ACCESS}", "refresh_token": "stand-in-refresh-0002", "refresh_token": "stand-in-refresh-0003"}}"#),
            format!(r#"{{"access_token": "{ACCESS}", "refresh_token": 7}}"#),
            format!(r#"{{"access_token": "{ACCESS}", "refresh_token": ""}}"#),
            format!(r#"{{"access_token": "{ACCESS}", "access_token": "stand-in-access-0002"}}"#),
            format!(r#"{{"access_token": "{ACCESS}", "scope": [1, 2,]}}"#),
            format!(r#"{{"access_token": "{ACCESS}", "note": "a bad \x escape"}}"#),
            format!(r#"[{{"access_token": "{ACCESS}"}}]"#),
            r#"{"access_token": ""}"#.to_string(),
        ];
        for body in &not_an_answer {
            assert!(bought(body).is_none(), "{body}");
        }
    }

    /// The second reading of the mend, HIGH 3: ONE bound stands before every descent, into an object and into a
    /// list alike. A value nested past it, in a member the reader only passes over, is no answer: never a panic
    /// and never a stack run out, however deep an issuer (or whoever answers in its place) nests it.
    #[test]
    fn a_value_nested_past_the_bound_in_either_kind_of_container_is_no_answer() {
        let nested = |open: &str, close: &str, deep: usize| format!(r#"{{"access_token": "{ACCESS}", "passed_over": {}1{}}}"#, open.repeat(deep), close.repeat(deep));
        for (open, close, containers) in [("[", "]", 1), (r#"{"a":"#, "}", 1), (r#"[{"a":"#, "}]", 2)] {
            let bound = JSON_DEPTH as usize / containers;
            assert!(bought(&nested(open, close, bound)).is_some(), "{open} at the bound");
            for deep in [bound + 1, 300, 100_000] {
                assert!(bought(&nested(open, close, deep)).is_none(), "{open} nested {deep} deep");
            }
        }
    }

    /// The second reading of the mend, MED (`renewal.rs:373`, `:334`): an issuer's verdict is what its `error`
    /// value stands for, so a spelling with an escape that JSON allows ends the login as the plain spelling does;
    /// and a member's name is compared as what it stands for, on the borrowed bytes.
    #[test]
    fn a_verdict_and_a_name_written_with_legal_escapes_are_read_as_what_they_stand_for() {
        assert!(matches!(read_renewal_answer(400, br#"{"error": "invalid\u005fgrant"}"#), RenewalAnswer::LoginEnded));
        assert!(matches!(read_renewal_answer(401, br#"{"err\u006fr": "invalid_cli\u0065nt"}"#), RenewalAnswer::ClientRefused));
        assert!(matches!(read_renewal_answer(400, br#"{"error": "unauthorized\u005Fclient"}"#), RenewalAnswer::ClientRefused));
        assert!(matches!(read_renewal_answer(400, br#"{"error": "invalid_grant_"}"#), RenewalAnswer::NoAnswer), "a longer value is another value");
        assert!(matches!(read_renewal_answer(400, br#"{"error": "invalid_gran"}"#), RenewalAnswer::NoAnswer));
        assert!(bought(&format!(r#"{{"access\u005ftoken": "{ACCESS}"}}"#)).is_some());
        assert!(bought(&format!(r#"{{"access_token": "{ACCESS}", "\ud83d": 1}}"#)).is_none(), "a name that stands for no text");
    }

    /// The same reading: a value written with the escapes JSON allows is the value they stand for. A replaced
    /// kept value that an issuer writes with an escaped solidus is kept as it is, not silently lost.
    #[test]
    fn a_value_written_with_legal_escapes_is_read_as_the_value_it_stands_for() {
        let answer = bought(r#"{"scope": {"nested": ["access_token", {"a": null}], "n": -1.5e3}, "access_token": "stand-in\/access-0001", "expires_in": "3600", "refresh_token": "stand-in\/refresh+😀\"0002"}"#).expect("a whole answer");
        assert_eq!(answer.short_lived(), b"stand-in/access-0001");
        assert_eq!(answer.lives_seconds, Some(3600));
        assert_eq!(answer.replaced.as_ref().map(|value| value.bytes()), Some("stand-in/refresh+\u{1f600}\"0002".as_bytes()));
        assert!(bought(r#"{"access_token": "stand-in-access-\ud83d0001"}"#).is_none(), "half of a pair stands for no value");
    }
}
