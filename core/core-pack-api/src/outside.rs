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

pub mod named;
pub mod socket;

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
    /// The question that tells what became of this request when its send ended unknown (card T12, "Unknown after a
    /// stop: GA-5, by the request's key"). Read for an effect outside whose operation declares `look_up`; it is
    /// journalled with the request and dropped with it. `None`: the host asks its own question, by the act's id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_up: Option<LookUpFrame>,
}

// CHOICE[T12-look-up]: card T12 says of an effect "whether the far side can be asked by the request's key"; how it is asked and what its answer means differ per service, so the pack shapes the question beside the request and reads the answer in a pure entry of its body.
/// The look-up of one request, as the pack that sends shapes it: asked of the same host with the same kept login
/// as the send, with no body. The answer is read by the pack ([`crate::CompiledBody::read_look_up`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookUpFrame {
    pub method: String,
    pub path: String,
    /// The query, as pairs in the order they are sent.
    pub query: Vec<(String, String)>,
    /// The look-up's own headers; never the header that carries the kept login.
    pub headers: Vec<(String, String)>,
}

/// What the far side's answer to a look-up says of the send it was asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookUpVerdict {
    /// The far side took the send: the answer that stands as its answer to the send. It is recorded as the send's
    /// outcome and told to the pack; nothing is sent again.
    Taken(FarAnswer),
    /// The far side does not hold it.
    NotThere,
    /// The answer does not say.
    CannotTell,
}

impl LookUpVerdict {
    /// The reading by the status alone: one of the 2xx class is "taken" and the look-up's answer stands as the
    /// send's; 404 is "not there"; with any other nobody can tell.
    pub fn by_status(answer: &FarAnswer) -> LookUpVerdict {
        match answer.status {
            200..=299 => LookUpVerdict::Taken(answer.clone()),
            404 => LookUpVerdict::NotThere,
            _ => LookUpVerdict::CannotTell,
        }
    }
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

/// The answer of a far side, as a body reads it: the status number, the body bytes and the headers that are
/// handed on. The bytes a port gives back for a request that was sent are this form, encoded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FarAnswer {
    pub status: u16,
    #[serde(with = "core_rows::form::bytes")]
    pub body: Vec<u8>,
    /// The answer's headers a body may read (needs WEB-N1, MW-2), names in lower case, in the order the far side
    /// sent them: `content-type`, `location`, `retry-after` and the rate-limit family (every name that holds
    /// `ratelimit` or `rate-limit`), at most [`FarAnswer::HEADERS_AT_MOST`] of them, each value at most
    /// [`FarAnswer::HEADER_VALUE_AT_MOST`] bytes with every secret value stripped ([`FarAnswer::handed`] is the
    /// one rule). NOT handed: `set-cookie`, `www-authenticate`, `authorization` and every other header, so
    /// nothing a far side sends to carry a login reaches a body. Empty for an answer with none of them, and
    /// then left out of the bytes: an answer without headers is stored as it was before this field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<(String, String)>,
}

impl RequestFrame {
    /// The frame these bytes are, read strictly: only bytes [`Self::encode`] wrote.
    pub fn read(bytes: &[u8]) -> Option<RequestFrame> {
        form::decode(bytes).ok()
    }
    pub fn encode(&self) -> Vec<u8> {
        form::encode(self).expect("a request frame is plain data: text, pairs, bytes and ids")
    }
    /// The request of this request's look-up, when it carries one: the look-up's method, path, query and headers,
    /// at this request's host and with its kept login, and no body.
    pub fn look_up_request(&self) -> Option<RequestFrame> {
        let asked = self.look_up.clone()?;
        Some(RequestFrame {
            host: self.host.clone(),
            method: asked.method,
            path: asked.path,
            query: asked.query,
            headers: asked.headers,
            body: Vec::new(),
            login: self.login.clone(),
            look_up: None,
        })
    }
}

impl FarAnswer {
    /// The answer these bytes are, read strictly: only bytes [`Self::encode`] wrote.
    pub fn read(bytes: &[u8]) -> Option<FarAnswer> {
        form::decode(bytes).ok()
    }
    pub fn encode(&self) -> Vec<u8> {
        form::encode(self).expect("an answer is plain data: a number, bytes and pairs of text")
    }
    /// The most headers one answer hands on.
    pub const HEADERS_AT_MOST: usize = 16;
    /// The most bytes of one handed header's value; a longer value is not handed (a cut address is a wrong one).
    pub const HEADER_VALUE_AT_MOST: usize = 2048;
    /// The value of the header `name` (in lower case); the first, when the far side sent the name twice.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, value)| value.as_str())
    }
    /// True when a header of this name is one that is handed on, whatever its case: the names of the one rule.
    pub fn names_a_handed_header(name: &str) -> bool {
        let name = name.trim().to_ascii_lowercase();
        matches!(name.as_str(), "content-type" | "location" | "retry-after")
            || name.contains("ratelimit")
            || name.contains("rate-limit")
    }
    /// The headers that are handed on, of the pairs a far side sent: the one rule of [`FarAnswer::headers`]. The
    /// broker holds every port's answer to it, after it stripped each name and value in the bytes they came in, so
    /// a port that hands more reaches no body with it. It can NOT hand a header that is not named there.
    pub fn handed<'a>(sent: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<(String, String)> {
        let named = sent
            .into_iter()
            .map(|(name, value)| (name.trim(), value.trim()))
            .filter(|(name, value)| {
                Self::names_a_handed_header(name) && value.len() <= Self::HEADER_VALUE_AT_MOST
            });
        named
            .take(Self::HEADERS_AT_MOST)
            .map(|(name, value)| (name.to_ascii_lowercase(), value.to_string()))
            .collect()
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
#[must_use = "a journalled request has no answer yet, a held filler has none either, and a refusal is no answer"]
pub enum PortAnswer {
    /// An operation inside the vault's machines, or a read outside: the answer, while the body runs. For an
    /// operation inside the bytes are the output of the named filler's entry; for a read outside they are a
    /// [`FarAnswer`], stripped of every secret value.
    Answered(Vec<u8>),
    /// An operation inside whose filler's act waits (for an ask, for a decision): no answer yet. The body answers
    /// [`crate::Answer::waiting_on`] with this id, as for [`crate::InnerCall::Held`]; when the act is decided, the
    /// same call from the same outer act answers for that same act of the filler, and no second one is started.
    ///
    /// MW-1, an awaited send ([`crate::PortOperation::awaited`]): the request is journalled with the act's commit and
    /// leaves at the tick after it; the body answers [`crate::Answer::waiting_on`] with this id, the act is kept
    /// waiting, and the far side's answer is what the same call answers when the act runs again.
    // CHOICE[G1-held]: a held filler is a fourth answer of a port call, beside the card's three by reach: an entry that fills is judged like every verb, so it can be held like one.
    // CHOICE[MW-1]: an awaited send answers with the same case as a held filler: to the body both are "no answer yet, wait on this act".
    Held(crate::HeldAct),
    /// An effect outside: journalled with the act and sent after its commit. The outcome reaches the pack later,
    /// under this key, at the entry its verb names in `on_outcome`.
    Journalled(RequestKey),
    /// An operation inside whose filler's act is done and whose answer is not at hand, with why: as
    /// [`crate::InnerCall::DoneNotAtHand`]. No second act of the filler is started.
    DoneNotAtHand(crate::AnswerNotAtHand),
    Refused(Refusal),
}

impl PortAnswer {
    /// The answer of an operation that answers while the body runs.
    pub fn answered(self) -> Result<Vec<u8>, Refusal> {
        match self {
            PortAnswer::Answered(answer) => Ok(answer),
            PortAnswer::Journalled(_) => Err(Refusal::new(
                crate::words::PORT_ANSWERED_OTHERWISE,
                "the operation is an effect outside: it was journalled and has no answer yet",
            )),
            PortAnswer::Held(_) => Err(Refusal::new(
                crate::words::PORT_ANSWERED_OTHERWISE,
                "the filler's act waits: the body answers that it waits on it",
            )),
            PortAnswer::DoneNotAtHand(why) => Err(Refusal::new(
                crate::words::PORT_ANSWERED_OTHERWISE,
                format!("the filler's act is done and its answer is not at hand ({why:?})"),
            )),
            PortAnswer::Refused(refusal) => Err(refusal),
        }
    }
    /// The key of a request that was journalled.
    pub fn journalled(self) -> Result<RequestKey, Refusal> {
        match self {
            PortAnswer::Journalled(key) => Ok(key),
            PortAnswer::Answered(_) | PortAnswer::Held(_) | PortAnswer::DoneNotAtHand(_) => {
                Err(Refusal::new(
                    crate::words::PORT_ANSWERED_OTHERWISE,
                    "the operation answers inside the act: nothing was journalled",
                ))
            }
            PortAnswer::Refused(refusal) => Err(refusal),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;

    /// The lead's mend of need G1: a filler's act that is done with its answer not at hand is neither bytes nor a
    /// journalled request, as a held filler is neither.
    #[test]
    fn a_done_filler_whose_answer_is_not_at_hand_is_neither_bytes_nor_journalled() {
        for why in [
            crate::AnswerNotAtHand::NotKept,
            crate::AnswerNotAtHand::Withheld,
        ] {
            assert_eq!(
                PortAnswer::DoneNotAtHand(why)
                    .answered()
                    .map_err(|r| r.word),
                Err(crate::words::PORT_ANSWERED_OTHERWISE)
            );
            assert_eq!(
                PortAnswer::DoneNotAtHand(why)
                    .journalled()
                    .map_err(|r| r.word),
                Err(crate::words::PORT_ANSWERED_OTHERWISE)
            );
        }
    }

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
            login: Some(LoginUse {
                login: id("a login"),
                account: id("an account"),
                destination: Destination {
                    host: "mail.example".into(),
                    subdomains: false,
                },
            }),
            look_up: None,
        };
        assert_eq!(RequestFrame::read(&frame.encode()), Some(frame));
        let answer = FarAnswer {
            status: 200,
            body: br#"{"id":"m1"}"#.to_vec(),
            ..Default::default()
        };
        assert_eq!(FarAnswer::read(&answer.encode()), Some(answer.clone()));
        for opaque in [&b""[..], b"hello", b"250 ok", &[1, 0, 0]] {
            assert_eq!(
                (RequestFrame::read(opaque), FarAnswer::read(opaque)),
                (None, None),
                "{opaque:?} is no form of the contract"
            );
        }
        assert_eq!(
            RequestFrame::read(&answer.encode()),
            None,
            "an answer is no request"
        );
    }

    /// The contract's promise for an answer's headers (needs WEB-N1, MW-2): an answer with none is written exactly
    /// as before the field was added, so an answer an earlier build kept still reads and pins the same; the
    /// headers that are handed are the named ones, in lower case, inside the two bounds; a header that carries a
    /// login is not among them.
    #[test]
    fn an_answer_carries_the_named_headers_and_one_without_is_written_as_before() {
        #[derive(Serialize)]
        struct Before {
            status: u16,
            #[serde(with = "core_rows::form::bytes")]
            body: Vec<u8>,
        }
        let plain = FarAnswer {
            status: 429,
            body: b"slow down".to_vec(),
            ..Default::default()
        };
        assert_eq!(
            plain.encode(),
            form::encode(&Before {
                status: 429,
                body: b"slow down".to_vec()
            })
            .expect("plain data"),
            "no header: the bytes of the form before it"
        );
        let long = "x".repeat(FarAnswer::HEADER_VALUE_AT_MOST + 1);
        let sent = [
            ("Retry-After", " 30 "),
            ("Set-Cookie", "session=stand-in-token-0001"),
            ("WWW-Authenticate", "Bearer"),
            ("Authorization", "Bearer stand-in-token-0001"),
            ("Location", long.as_str()),
            ("X-RateLimit-Reset", "1700000000"),
            ("anthropic-ratelimit-requests-reset", "soon"),
            ("Content-Type", "text/html; charset=utf-8"),
            ("Server", "made-up"),
        ];
        let handed = FarAnswer::handed(sent);
        let pair = |name: &str, value: &str| (name.to_string(), value.to_string());
        assert_eq!(
            handed,
            [
                pair("retry-after", "30"),
                pair("x-ratelimit-reset", "1700000000"),
                pair("anthropic-ratelimit-requests-reset", "soon"),
                pair("content-type", "text/html; charset=utf-8")
            ]
        );
        let with = FarAnswer {
            headers: handed,
            ..plain
        };
        assert_eq!(FarAnswer::read(&with.encode()), Some(with.clone()));
        assert_eq!(
            (
                with.header("retry-after"),
                with.header("set-cookie"),
                with.header("location")
            ),
            (Some("30"), None, None)
        );
        let many: Vec<(String, String)> = (0..FarAnswer::HEADERS_AT_MOST + 5)
            .map(|n| (format!("x-ratelimit-{n}"), "1".to_string()))
            .collect();
        assert_eq!(
            FarAnswer::handed(many.iter().map(|(n, v)| (n.as_str(), v.as_str()))).len(),
            FarAnswer::HEADERS_AT_MOST
        );
        assert!(
            FarAnswer::names_a_handed_header(" Retry-After")
                && FarAnswer::names_a_handed_header("X-Rate-Limit-Reset")
                && !FarAnswer::names_a_handed_header("Set-Cookie")
        );
    }

    /// The contract's promise for a look-up (card T12, "by the request's key"): a request that carries none is
    /// written exactly as before the field was added, so a request journalled by an earlier build still reads; one
    /// that carries a look-up reads back with it, and the look-up's own request goes to the same host with the same
    /// login and no body. The reading by status is the one every body starts with.
    #[test]
    fn t12_a_request_carries_its_look_up_and_one_without_is_written_as_before() {
        #[derive(Serialize)]
        struct Before<'a> {
            host: &'a str,
            method: &'a str,
            path: &'a str,
            query: Vec<(String, String)>,
            headers: Vec<(String, String)>,
            #[serde(with = "core_rows::form::bytes")]
            body: Vec<u8>,
            login: Option<LoginUse>,
        }
        let login = Some(LoginUse {
            login: Id::of(Purpose::new("test.pack_api"), &[b"a login"]),
            account: Id::of(Purpose::new("test.pack_api"), &[b"an account"]),
            destination: Destination {
                host: "mail.example".into(),
                subdomains: false,
            },
        });
        let plain = RequestFrame {
            host: "mail.example".into(),
            method: "POST".into(),
            path: "/send".into(),
            body: b"the message".to_vec(),
            login: login.clone(),
            ..RequestFrame::default()
        };
        let before = Before {
            host: "mail.example",
            method: "POST",
            path: "/send",
            query: Vec::new(),
            headers: Vec::new(),
            body: b"the message".to_vec(),
            login: login.clone(),
        };
        assert_eq!(
            plain.encode(),
            form::encode(&before).expect("plain data"),
            "no look-up: the bytes of the form before it"
        );
        assert_eq!(plain.look_up_request(), None);
        let look_up = LookUpFrame {
            method: "GET".into(),
            path: "/messages".into(),
            query: vec![("q".into(), "rfc822msgid:made-up@mail.example".into())],
            headers: Vec::new(),
        };
        let asked = RequestFrame {
            look_up: Some(look_up),
            ..plain.clone()
        };
        assert_eq!(RequestFrame::read(&asked.encode()), Some(asked.clone()));
        let own = asked.look_up_request().expect("the look-up's own request");
        assert_eq!(
            (
                own.host.as_str(),
                own.method.as_str(),
                own.path.as_str(),
                own.body.len(),
                &own.login,
                &own.look_up
            ),
            ("mail.example", "GET", "/messages", 0, &login, &None)
        );
        let answered = |status: u16| {
            LookUpVerdict::by_status(&FarAnswer {
                status,
                body: b"said".to_vec(),
                ..Default::default()
            })
        };
        assert_eq!(
            (answered(204), answered(404), answered(500), answered(401)),
            (
                LookUpVerdict::Taken(FarAnswer {
                    status: 204,
                    body: b"said".to_vec(),
                    ..Default::default()
                }),
                LookUpVerdict::NotThere,
                LookUpVerdict::CannotTell,
                LookUpVerdict::CannotTell
            )
        );
    }

    /// Card T12: one answer type of three cases; the case a body did not expect is a refusal with a word, never
    /// empty bytes.
    #[test]
    fn t12_a_port_answer_is_read_as_the_case_it_is() {
        let key = RequestKey {
            act: Id::of(Purpose::new("test.pack_api"), &[b"an act"]),
            number: 0,
        };
        assert_eq!(
            PortAnswer::Answered(b"read".to_vec()).answered(),
            Ok(b"read".to_vec())
        );
        assert_eq!(PortAnswer::Journalled(key).journalled(), Ok(key));
        assert_eq!(
            PortAnswer::Journalled(key).answered().map_err(|r| r.word),
            Err(crate::words::PORT_ANSWERED_OTHERWISE)
        );
        assert_eq!(
            PortAnswer::Answered(Vec::new())
                .journalled()
                .map_err(|r| r.word),
            Err(crate::words::PORT_ANSWERED_OTHERWISE)
        );
        let refusal = Refusal::new(crate::words::INPUT_FRAME, "refused");
        assert_eq!(
            PortAnswer::Refused(refusal.clone()).answered(),
            Err(refusal)
        );
    }
}
