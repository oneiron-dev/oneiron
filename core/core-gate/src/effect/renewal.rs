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
use core_secret::CustodyRecord;
use core_secret::broker::{AdmittedUse, PlacedRequest, RenewalRequest, place, place_renewed, renewal_request};
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

/// The id a renewal's request to the issuer is sent under: the request it serves, and whether it was forced.
const PURPOSE_RENEWAL: Purpose = Purpose::new("gate.login_renewal");

/// The status by which a far side says that the value it was handed is not, or no longer, a login.
const NOT_AUTHORIZED: u16 = 401;

/// The short-lived values bought since this Gate was opened, by the id of the kept login and the version of its
/// kept value that bought them: a login rotated since then buys again. One value for each login. In memory only.
#[derive(Default)]
pub(crate) struct ShortLived(Mutex<BTreeMap<(Id, u32), Vec<u8>>>);

impl ShortLived {
    fn held(&self, login: &(Id, u32)) -> Option<Vec<u8>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).get(login).cloned()
    }
    fn keep(&self, login: (Id, u32), value: &[u8]) {
        self.forget(&login.0);
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(login, value.to_vec());
    }
    fn forget(&self, login: &Id) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).retain(|held, old| {
            let stays = held.0 != *login;
            if !stays {
                wipe(old);
            }
            stays
        });
    }
    /// `bytes` with every form of every value held here stripped, by Secret's one strip of a value: no keystore
    /// knows a short-lived value, so Secret's release of an answer does not reach one that was not placed in it.
    pub(super) fn stripped_from(&self, bytes: Vec<u8>) -> Vec<u8> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).values().fold(bytes, |bytes, value| core_secret::broker::strip_value(&bytes, value))
    }
}

impl Drop for ShortLived {
    fn drop(&mut self) {
        self.0.get_mut().unwrap_or_else(PoisonError::into_inner).values_mut().for_each(|value| wipe(value));
    }
}

/// Places the value of an admitted use into its request: the kept value as Secret places it, or, for a login that
/// renews itself, its short-lived value: the one this Gate holds, or one bought now when it holds none or when
/// `forced` (the far side said "not authorized" to the one it holds).
pub(super) fn place_for(gate: &Gate, port: &dyn OutsidePort, leaving: &Leaving, record: &CustodyRecord, admitted: AdmittedUse, forced: bool) -> Result<PlacedRequest, Refusal> {
    // Only a login that renews itself has a value in this memory; a forced renewal does not read it.
    let login = (record.id.0, admitted.version());
    let held = if forced { None } else { gate.renewed.held(&login) };
    let (mut value, bought) = match held {
        Some(value) => (value, false),
        None => {
            // TRIAL[cw2-r1-renewal-1]: no client's record is handed in yet; the join reads it by the handle the login's placement names.
            let Some(renewal) = renewal_request(&gate.keystore, record, None, &admitted)? else {
                return place(&gate.keystore, record, admitted);
            };
            // A renewal that fails changes nothing: the value this Gate holds stays for the requests it still serves.
            let bought = buy(port, leaving, &renewal, forced).ok_or_else(|| Refusal::new(words::RENEWAL_FAILED, format!("renewal failed: the issuer {} gave no new value for the login", renewal.issuer.host)))?;
            (bought, true)
        }
    };
    let placed = place_renewed(&gate.keystore, record, admitted, &value);
    // A value just bought replaces the one this Gate holds only once Secret has taken it as a value it can place
    // and strip: a value of the issuer's that is not one leaves the held value where it is.
    if bought && placed.is_ok() {
        gate.renewed.keep(login, &value);
    }
    wipe(&mut value);
    placed
}

/// True when the request is to be sent once more: the far side said "not authorized" to a short-lived value, and
/// the request may be repeated (a read, or an effect declared safe to repeat). An effect that may not be repeated
/// is told as it is, and the value the far side refused is forgotten, so that the next use buys one. The answer
/// of a request that is sent once more is wiped here: it is written nowhere.
pub(super) fn sends_once_more(gate: &Gate, leaving: &Leaving, placed: Option<&PlacedRequest>, outcome: &mut SendOutcome) -> bool {
    let refused = placed.is_some_and(PlacedRequest::renewed) && matches!(outcome, SendOutcome::Sent { answer } if FarAnswer::read(answer).is_some_and(|far| far.status == NOT_AUTHORIZED));
    let may_repeat = leaving.may_repeat.unwrap_or_else(|| gate.tables.safe_to_repeat(leaving.verb));
    if refused && !may_repeat {
        if let Some(login) = core_pack_api::RequestFrame::read(leaving.request).and_then(|frame| frame.login) {
            gate.renewed.forget(&login.login);
        }
    }
    if let (true, SendOutcome::Sent { answer }) = (refused && may_repeat, outcome) {
        wipe(answer);
        return true;
    }
    false
}

/// One request to the issuer, through the port the request itself leaves through. `None`: the issuer gave no new
/// value (it was not reached, it refused, or its answer names none). Every copy of the answer is wiped here.
fn buy(port: &dyn OutsidePort, leaving: &Leaving, renewal: &RenewalRequest, forced: bool) -> Option<Vec<u8>> {
    let act = Id::of(PURPOSE_RENEWAL, &[leaving.sent_under.to_stored().as_slice(), &leaving.number.to_be_bytes(), &[u8::from(forced)]]);
    let headers = vec![("content-type".to_string(), "application/x-www-form-urlencoded".to_string())];
    let mut wire = WireRequest { act, number: leaving.number, destination: renewal.issuer.host.clone(), method: "POST".to_string(), path: renewal.path.clone(), query: Vec::new(), headers, header: None, payload: renewal.body().to_vec(), is_look_up: false };
    let mut bytes = postcard::to_allocvec(&wire).expect("a wire request encodes: plain data");
    wipe(&mut wire.payload);
    let outcome = port.send(act, &bytes);
    wipe(&mut bytes);
    let SendOutcome::Sent { mut answer } = outcome else { return None };
    let far = FarAnswer::read(&answer);
    wipe(&mut answer);
    let mut far = far?;
    let value = if far.status == 200 { access_token(&far.body) } else { None };
    wipe(&mut far.body);
    value
}

/// The value the issuer's answer names as `"access_token"`: a JSON string with no escape in it, closed by its
/// quote (an answer that ends inside the value names none). `None`: none.
fn access_token(body: &[u8]) -> Option<Vec<u8>> {
    const NAME: &[u8] = b"\"access_token\"";
    let after = &body[body.windows(NAME.len()).position(|w| w == NAME)? + NAME.len()..];
    let mut rest = after.iter().copied().skip_while(u8::is_ascii_whitespace);
    if rest.next()? != b':' {
        return None;
    }
    let mut rest = rest.skip_while(u8::is_ascii_whitespace);
    if rest.next()? != b'"' {
        return None;
    }
    let mut closed = false;
    let mut value: Vec<u8> = rest.take_while(|b| {
        closed = *b == b'"';
        !closed
    }).collect();
    if !closed || value.is_empty() || value.contains(&b'\\') {
        wipe(&mut value);
        return None;
    }
    Some(value)
}

/// Overwrites bytes that held a secret value: a best effort with no `unsafe`, as the broker's own.
fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The door of the issuer's answer: the value named `access_token` is read from a JSON answer, and an answer
    /// that names none, names an empty one or one with an escape, or is cut short (before the value or inside it)
    /// gives none.
    #[test]
    fn the_short_lived_value_is_read_from_the_issuers_answer_and_a_broken_answer_gives_none() {
        assert_eq!(access_token(br#"{"expires_in":3599, "access_token" : "stand-in-access-0001","token_type":"Bearer"}"#), Some(b"stand-in-access-0001".to_vec()));
        for broken in [&br#"{"error":"invalid_grant"}"#[..], br#"{"access_token":""}"#, br#"{"access_token":"a\"b"}"#, br#"{"access_token":17}"#, br#"{"access_token""#, br#"{"access_token":"stand-in-access-0001"#] {
            assert_eq!(access_token(broken), None, "{}", String::from_utf8_lossy(broken));
        }
    }
}
