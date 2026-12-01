//! A request that leaves the vault through a port, the far side's answer, and what a port call answers (card T12).
//!
//! A body builds a [`RequestFrame`], hands its bytes to [`crate::CoreCalls::call_port`] and reads a [`FarAnswer`]:
//! from the call itself for a read outside, from its outcome entry ([`crate::OutcomeTold`]) for an effect outside.
//! The Gate reads the same two forms: it checks the route, admits and places the kept login, and strips every
//! secret value from the answer's body before the answer is framed again.

use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_decls::secret::Destination;
use core_rows::form;
use serde::{Deserialize, Serialize};

// CHOICE[mail-3]: the request and its answer are forms of the pack contract, one definition the Gate also reads; a body names no crate of the Gate to build a request or to read what came back.
/// One request to a far side, as a body builds it. Bytes handed to a port that do not read as this form leave as
/// an opaque body, with no kept login.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestFrame {
    /// The host the request goes to.
    pub host: String,
    pub method: String,
    pub path: String,
    /// The query, as pairs in the order they are sent.
    pub query: Vec<(String, String)>,
    /// The request's own headers. The header that carries the kept login is never among them: the broker places
    /// it at the send.
    pub headers: Vec<(String, String)>,
    #[serde(with = "core_rows::form::bytes")]
    pub body: Vec<u8>,
    /// The kept login the request uses, when it uses one.
    pub login: Option<LoginUse>,
}

/// The kept login a request uses: its handle, and what it is bound to. No key is named. The purpose of the use is
/// the name of the verb that asks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginUse {
    /// The login's handle: the id of the kept value.
    pub login: Id,
    /// The account at the far side.
    pub account: Id,
    /// Where the login may be sent.
    pub destination: Destination,
}

/// The answer of a far side, as a body reads it: the status number and the body bytes. The bytes a port gives back
/// for a request that was sent are this form, encoded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FarAnswer {
    pub status: u16,
    #[serde(with = "core_rows::form::bytes")]
    pub body: Vec<u8>,
}

impl RequestFrame {
    /// The frame these bytes are, read strictly: only bytes [`Self::encode`] wrote.
    pub fn read(bytes: &[u8]) -> Option<RequestFrame> {
        form::decode(bytes).ok()
    }
    pub fn encode(&self) -> Vec<u8> {
        form::encode(self).expect("a request frame is plain data: text, pairs, bytes and ids")
    }
}

impl FarAnswer {
    /// The answer these bytes are, read strictly: only bytes [`Self::encode`] wrote.
    pub fn read(bytes: &[u8]) -> Option<FarAnswer> {
        form::decode(bytes).ok()
    }
    pub fn encode(&self) -> Vec<u8> {
        form::encode(self).expect("an answer is plain data: a number and bytes")
    }
}

/// The key of one request of an act that left the vault: the act's id and the request's number within that act.
/// The outcome of an effect outside is told under it ([`crate::OutcomeTold`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RequestKey {
    pub act: Id,
    pub number: u32,
}

// CHOICE[T12]: a port call answers in one of three ways, by the reach its operation declares; an effect outside is never an empty answer.
/// What a call of a port operation answers (card T12, "What a port call answers").
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "a journalled request has no answer yet, and a refusal is no answer"]
pub enum PortAnswer {
    /// An operation inside the vault's machines, or a read outside: the answer, while the body runs. For a read
    /// outside the bytes are a [`FarAnswer`], stripped of every secret value.
    Answered(Vec<u8>),
    /// An effect outside: journalled with the act and sent after its commit. The outcome reaches the pack later,
    /// under this key, at the entry its verb names in `on_outcome`.
    Journalled(RequestKey),
    Refused(Refusal),
}

impl PortAnswer {
    /// The answer of an operation that answers while the body runs.
    pub fn answered(self) -> Result<Vec<u8>, Refusal> {
        match self {
            PortAnswer::Answered(answer) => Ok(answer),
            PortAnswer::Journalled(_) => Err(Refusal::new(crate::words::PORT_ANSWERED_OTHERWISE, "the operation is an effect outside: it was journalled and has no answer yet")),
            PortAnswer::Refused(refusal) => Err(refusal),
        }
    }
    /// The key of a request that was journalled.
    pub fn journalled(self) -> Result<RequestKey, Refusal> {
        match self {
            PortAnswer::Journalled(key) => Ok(key),
            PortAnswer::Answered(_) => Err(Refusal::new(crate::words::PORT_ANSWERED_OTHERWISE, "the operation answered while the body ran: nothing was journalled")),
            PortAnswer::Refused(refusal) => Err(refusal),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;

    /// The pack contract's promise (the mail design, gap mail-3): a body builds a request with a kept login and
    /// reads the far side's answer naming this crate alone, and bytes that are not these forms do not read as them.
    #[test]
    fn mail_3_a_request_with_a_kept_login_and_its_answer_are_forms_of_the_contract() {
        let id = |what: &str| Id::of(Purpose::new("test.pack_api"), &[what.as_bytes()]);
        let frame = RequestFrame {
            host: "mail.example".into(),
            method: "POST".into(),
            path: "/v1/messages/send".into(),
            query: vec![("alt".into(), "json".into())],
            headers: vec![("content-type".into(), "message/rfc822".into())],
            body: b"the message".to_vec(),
            login: Some(LoginUse { login: id("a login"), account: id("an account"), destination: Destination { host: "mail.example".into(), subdomains: false } }),
        };
        assert_eq!(RequestFrame::read(&frame.encode()), Some(frame));
        let answer = FarAnswer { status: 200, body: br#"{"id":"m1"}"#.to_vec() };
        assert_eq!(FarAnswer::read(&answer.encode()), Some(answer.clone()));
        for opaque in [&b""[..], b"hello", b"250 ok", &[1, 0, 0]] {
            assert_eq!((RequestFrame::read(opaque), FarAnswer::read(opaque)), (None, None), "{opaque:?} is no form of the contract");
        }
        assert_eq!(RequestFrame::read(&answer.encode()), None, "an answer is no request");
    }

    /// Card T12: one answer type of three cases; the case a body did not expect is a refusal with a word, never
    /// empty bytes.
    #[test]
    fn t12_a_port_answer_is_read_as_the_case_it_is() {
        let key = RequestKey { act: Id::of(Purpose::new("test.pack_api"), &[b"an act"]), number: 0 };
        assert_eq!(PortAnswer::Answered(b"read".to_vec()).answered(), Ok(b"read".to_vec()));
        assert_eq!(PortAnswer::Journalled(key).journalled(), Ok(key));
        assert_eq!(PortAnswer::Journalled(key).answered().map_err(|r| r.word), Err(crate::words::PORT_ANSWERED_OTHERWISE));
        assert_eq!(PortAnswer::Answered(Vec::new()).journalled().map_err(|r| r.word), Err(crate::words::PORT_ANSWERED_OTHERWISE));
        let refusal = Refusal::new(crate::words::INPUT_FRAME, "refused");
        assert_eq!(PortAnswer::Refused(refusal.clone()).answered(), Err(refusal));
    }
}
