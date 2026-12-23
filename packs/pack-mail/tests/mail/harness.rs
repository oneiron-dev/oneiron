//! What the pack's tests in a real vault share that is mail's own: a Gmail-shaped mail service on this machine's
//! loopback, and the mail verbs as a test calls them. The machine, its rooted vault opened by the base host, the
//! Owner's calls, the ticks, the member, the second machine and the scan of the stored rows are `proofs-host`'s
//! ([`proofs_host::Vault`], reached through this file's [`Vault`]). Every login is made up; no request goes to
//! any other machine.
//!
//! The service's routes answer in Gmail's shapes as the old wire read them; `NOTES.md` of the pack says which old
//! file each shape was read from.

#![allow(dead_code)]

use core_gate::core_body::part_a::memory as memory_verbs;
use core_gate::core_body::part_b::secret::{PutArgs, PutDone, SecretArgs};
use core_gate::tick::TickReport;
use core_gate::types::{CallAnswer, Receipt};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Recipient, RecipientRole};
use core_secret::KeyHandle;
use core_secret::broker::{Binding, Destination, Placement};
use pack_mail::forms::{AccountSeen, ConnectArgs, DraftArgs, DraftOutput, DraftView, FindQuery, MessageFound, OutgoingRef, SendArgs};
use pack_mail::parse::{ParseBounds, ParsedMessage, base64_bytes, base64_url, parse_message_within};
use pack_mail::wire::gmail::HOST;
use pack_mail::{JOB_FETCH, SERVICE_GMAIL, account_id, body, declaration, verbs};
#[allow(unused_imports)]
pub use proofs_host::{Build, decode, done, holds, refused};
use proofs_host::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("mail.gate_test");
pub const ADDRESS: &str = "ann@example.com";
pub const ISSUER: &str = "issuer.example";
/// Made-up logins: never a real token.
pub const KEPT: &[u8] = b"stand-in-token-0001";
pub const REFRESH: &[u8] = b"stand-in-refresh-0001";
pub const SHORT_LIVED: &[u8] = b"stand-in-access-";
/// The cadence of the fetch job by default.
pub const FETCH_EVERY: u64 = 300_000;
const SEND_PATH: &str = "/gmail/v1/users/me/messages/send";

/// The bytes of a sent message read as mail, within the parser's own bounds.
fn as_mail(raw: &[u8]) -> Option<ParsedMessage> {
    parse_message_within(raw, &ParseBounds::DEFAULT)
}

/// A world of the vault for the mailbox's rows, and another one beside it.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// One facet of the home world: a narrower place inside it.
pub fn a_facet_of_home() -> Place {
    Place { facet: core_pack_api::rows::scope::Axis::One(Id::of(TEST, &[b"a facet"])), ..home() }
}

// ---------------------------------------------------------------------------------------------
// The far side: a mailbox in Gmail's shapes
// ---------------------------------------------------------------------------------------------

pub struct Kept {
    pub id: String,
    pub thread: String,
    pub labels: Vec<String>,
    pub raw: Vec<u8>,
}

/// What the far side holds. A test changes it between ticks.
#[derive(Default)]
pub struct Mailbox {
    pub messages: Vec<Kept>,
    /// The change feed: each entry is one record of Gmail's `history` with its id.
    pub history: Vec<(u64, Value)>,
    /// The oldest history id the service still answers from.
    pub history_from: u64,
    pub history_id: u64,
    /// The raw bytes of every message it took for sending, in order: its sent mail.
    pub sent: Vec<Vec<u8>>,
    /// How many of its next answers to a read say "too many requests".
    pub rate_limited: u32,
    /// The message whose read it answers with a server error, and whether it refuses every send.
    pub broken: Option<String>,
    pub refuses_sends: bool,
    /// Whether it answers a send it took with a success that names no message. No provider does: the door of a
    /// broken answer, for the outcome entry.
    pub names_no_sent_message: bool,
    /// Whether its search of the sent mail is out of service: it answers 503, as Gmail does when a backend is.
    pub sent_search_unavailable: bool,
    /// Whether its search of the sent mail finds nothing although the mailbox holds the message: a search reads an
    /// index, and an index can be behind the mailbox.
    pub sent_search_finds_nothing: bool,
    /// The mailbox the login in use opens when it is not `ADDRESS`: its profile names this address.
    pub opens: Option<String>,
    /// The value of `authorization` it answers "not authorized" to.
    pub refused_login: Option<String>,
    pub issued: usize,
}

impl Mailbox {
    pub fn with(messages: &[(&str, &str, &str)]) -> Arc<Mutex<Mailbox>> {
        let mut far = Mailbox { history_id: 100, history_from: 1, ..Mailbox::default() };
        for (id, labels, raw) in messages {
            far.messages.push(Kept { id: id.to_string(), thread: format!("t{id}"), labels: labels.split(' ').filter(|l| !l.is_empty()).map(str::to_string).collect(), raw: raw.replace('\n', "\r\n").into_bytes() });
        }
        Arc::new(Mutex::new(far))
    }

    /// A message arrives: the mailbox holds it and the change feed says so.
    pub fn arrives(&mut self, id: &str, labels: &str, raw: &str) {
        self.messages.push(Kept { id: id.to_string(), thread: format!("t{id}"), labels: labels.split(' ').filter(|l| !l.is_empty()).map(str::to_string).collect(), raw: raw.replace('\n', "\r\n").into_bytes() });
        self.record(json!({ "messagesAdded": [{ "message": { "id": id, "threadId": format!("t{id}") } }] }));
    }

    /// The service deletes a message for good.
    pub fn deletes(&mut self, id: &str) {
        self.messages.retain(|m| m.id != id);
        self.record(json!({ "messagesDeleted": [{ "message": { "id": id } }] }));
    }

    fn record(&mut self, mut change: Value) {
        self.history_id += 1;
        change["id"] = Value::from(self.history_id.to_string());
        self.history.push((self.history_id, change));
    }
}

fn query(path: &str) -> Vec<(String, String)> {
    let decode = |text: &str| {
        let (mut out, mut bytes) = (Vec::new(), text.bytes());
        while let Some(b) = bytes.next() {
            match b {
                b'%' => out.push(u8::from_str_radix(&[bytes.next().unwrap_or(b'0') as char, bytes.next().unwrap_or(b'0') as char].iter().collect::<String>(), 16).unwrap_or(b'?')),
                b'+' => out.push(b' '),
                other => out.push(other),
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    path.split_once('?').map_or("", |(_, q)| q).split('&').filter_map(|pair| pair.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect()
}

fn asked(path: &str, name: &str) -> Option<String> {
    query(path).into_iter().find(|(k, _)| k == name).map(|(_, v)| v)
}

/// The routes of the far side: Gmail's profile, listing, message, history and send, and an issuer of short-lived
/// logins. A request whose login the mailbox refuses is answered "not authorized" in Gmail's shape.
pub fn routes(far: &Arc<Mutex<Mailbox>>) -> Vec<Route> {
    let guarded = |far: &Arc<Mutex<Mailbox>>, answer: fn(&mut Mailbox, &Seen) -> Answer| {
        let far = far.clone();
        move |seen: &Seen| {
            let mut far = far.lock().expect("the mailbox");
            if far.refused_login.as_deref() == seen.header("authorization") {
                return Answer::new(401, json!({ "error": { "code": 401, "message": "Invalid Credentials", "status": "UNAUTHENTICATED" } }).to_string());
            }
            if far.rate_limited > 0 && seen.method == "GET" {
                far.rate_limited -= 1;
                return Answer::new(429, json!({ "error": { "code": 429, "message": "User-rate limit exceeded.", "status": "RESOURCE_EXHAUSTED" } }).to_string());
            }
            answer(&mut far, seen)
        }
    };
    let not_found = || Answer::new(404, json!({ "error": { "code": 404, "message": "Requested entity was not found.", "status": "NOT_FOUND" } }).to_string());
    let issuer = far.clone();
    vec![
        // The issuer takes what a refresh grant sends (a form that names the grant and carries the kept refresh
        // value) and refuses any other body as a token endpoint does.
        Route::new("POST", "/token", move |seen| {
            let form = query(&format!("?{}", String::from_utf8_lossy(&seen.body)));
            let named = |name: &str| form.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_bytes().to_vec());
            if named("grant_type").as_deref() != Some(b"refresh_token") || named("refresh_token").as_deref() != Some(REFRESH) {
                return Answer::new(400, json!({ "error": "invalid_grant", "error_description": "Bad Request" }).to_string());
            }
            let mut far = issuer.lock().expect("the mailbox");
            far.issued += 1;
            Answer::new(200, json!({ "access_token": format!("stand-in-access-{:04}", far.issued), "expires_in": 3599, "token_type": "Bearer" }).to_string())
        }),
        Route::new("GET", "/gmail/v1/users/me/profile", guarded(far, |far, _| Answer::new(200, json!({ "emailAddress": far.opens.as_deref().unwrap_or(ADDRESS), "messagesTotal": far.messages.len(), "threadsTotal": far.messages.len(), "historyId": far.history_id.to_string() }).to_string()))),
        Route::new("GET", "/gmail/v1/users/me/messages", guarded(far, move |far, seen| {
            // The search of the sent mail by Message-ID, as Gmail answers it: it knows a sent message by the
            // Message-ID its bytes carry, and answers 200 with the message it holds or 200 with no list.
            if let Some(wanted) = asked(&seen.path, "q").and_then(|q| q.strip_prefix("rfc822msgid:").map(str::to_string)) {
                if far.sent_search_unavailable {
                    return Answer::new(503, json!({ "error": { "code": 503, "message": "The service is currently unavailable.", "status": "UNAVAILABLE" } }).to_string());
                }
                let found = far.sent.iter().position(|raw| {
                    !far.sent_search_finds_nothing
                        && as_mail(raw).and_then(|sent| sent.message_id) == Some(wanted.clone())
                });
                return match found {
                    Some(n) => Answer::new(200, json!({ "messages": [{ "id": format!("sent{}", n + 1), "threadId": format!("tsent{}", n + 1) }], "resultSizeEstimate": 1 }).to_string()),
                    None => Answer::new(200, json!({ "resultSizeEstimate": 0 }).to_string()),
                };
            }
            // The listing: Trash and spam are left out by Gmail's default, and shown to a search that names them. A
            // search (`-in:drafts (words)`) keeps the messages in every place and with every word its group names.
            let q = asked(&seen.path, "q").unwrap_or_default().to_lowercase();
            let group: Vec<&str> = q
                .split_once('(')
                .and_then(|(_, rest)| rest.rsplit_once(')'))
                .map(|(group, _)| group.split_whitespace().collect())
                .unwrap_or_default();
            let (places, words): (Vec<&str>, Vec<&str>) =
                group.into_iter().partition(|word| word.starts_with("in:"));
            let holds_words = |m: &Kept| words.iter().all(|word| String::from_utf8_lossy(&m.raw).to_lowercase().contains(word));
            let shown = |m: &Kept| match &places[..] {
                [] => !m.labels.iter().any(|l| l == "TRASH" || l == "SPAM"),
                places => places.iter().all(|place| {
                    *place == "in:anywhere"
                        || m.labels
                            .iter()
                            .any(|label| label.eq_ignore_ascii_case(&place[3..]))
                }),
            };
            let listed: Vec<&Kept> = far
                .messages
                .iter()
                .filter(|m| shown(m) && holds_words(m))
                .collect();
            let size: usize = asked(&seen.path, "maxResults").and_then(|n| n.parse().ok()).unwrap_or(100);
            let from: usize = asked(&seen.path, "pageToken").and_then(|n| n.parse().ok()).unwrap_or(0);
            let page: Vec<Value> = listed.iter().skip(from).take(size).map(|m| json!({ "id": m.id, "threadId": m.thread })).collect();
            // Gmail writes no `messages` for a page that holds none.
            let mut answer = json!({ "resultSizeEstimate": listed.len() });
            if !page.is_empty() {
                answer["messages"] = Value::from(page);
            }
            if from + size < listed.len() {
                answer["nextPageToken"] = Value::from((from + size).to_string());
            }
            Answer::new(200, answer.to_string())
        })),
        Route::new("GET", "/gmail/v1/users/me/messages/*", guarded(far, move |far, seen| {
            let id = seen.path.split('?').next().unwrap_or_default().rsplit('/').next().unwrap_or_default();
            if far.broken.as_deref() == Some(id) {
                return Answer::new(500, json!({ "error": { "code": 500, "message": "Internal error encountered.", "status": "INTERNAL" } }).to_string());
            }
            // Gmail gives the raw bytes only when the request asks for `format=raw`.
            let raw = asked(&seen.path, "format").as_deref() == Some("raw");
            match far.messages.iter().find(|m| m.id == id) {
                Some(m) if !raw => Answer::new(200, json!({ "id": m.id, "threadId": m.thread, "labelIds": m.labels, "historyId": far.history_id.to_string(), "internalDate": "1796119200000", "sizeEstimate": m.raw.len() }).to_string()),
                Some(m) => Answer::new(200, json!({ "id": m.id, "threadId": m.thread, "labelIds": m.labels, "historyId": far.history_id.to_string(), "internalDate": "1796119200000", "sizeEstimate": m.raw.len(), "raw": base64_url(&m.raw) }).to_string()),
                None => Answer::new(404, json!({ "error": { "code": 404, "message": "Requested entity was not found.", "status": "NOT_FOUND" } }).to_string()),
            }
        })),
        Route::new("GET", "/gmail/v1/users/me/history", guarded(far, move |far, seen| {
            let start: u64 = asked(&seen.path, "startHistoryId").and_then(|n| n.parse().ok()).unwrap_or(0);
            if start < far.history_from {
                return Answer::new(404, json!({ "error": { "code": 404, "message": "Requested entity was not found.", "status": "NOT_FOUND" } }).to_string());
            }
            let records: Vec<&Value> = far.history.iter().filter(|(id, _)| *id > start).map(|(_, record)| record).collect();
            // Gmail writes no `history` when nothing changed since the anchor.
            let mut answer = json!({ "historyId": far.history_id.to_string() });
            if !records.is_empty() {
                answer["history"] = json!(records);
            }
            Answer::new(200, answer.to_string())
        })),
        Route::new("POST", SEND_PATH, guarded(far, move |far, seen| {
            if far.refuses_sends {
                return Answer::new(403, json!({ "error": { "code": 403, "message": "Insufficient Permission", "status": "PERMISSION_DENIED" } }).to_string());
            }
            // The body is JSON and says so; the message is kept in the thread the request names, or in a new one.
            let body = serde_json::from_slice::<Value>(&seen.body).ok().filter(|_| seen.header("content-type").is_some_and(|kind| kind.starts_with("application/json")));
            let Some(raw) = body.as_ref().and_then(|body| base64_bytes(body.get("raw")?.as_str()?)) else {
                return Answer::new(400, json!({ "error": { "code": 400, "message": "Invalid value for raw", "status": "INVALID_ARGUMENT" } }).to_string());
            };
            let thread = body.as_ref().and_then(|body| body.get("threadId")?.as_str().map(str::to_string));
            far.sent.push(raw);
            let n = far.sent.len();
            if far.names_no_sent_message {
                return Answer::new(200, "{}".to_string());
            }
            Answer::new(200, json!({ "id": format!("sent{n}"), "threadId": thread.unwrap_or(format!("tsent{n}")), "labelIds": ["SENT"] }).to_string())
        })),
        Route::new("GET", "/*", move |_| not_found()),
    ]
}

// ---------------------------------------------------------------------------------------------
// The vault with the mail pack, and the mail verbs as a test calls them
// ---------------------------------------------------------------------------------------------

/// One machine with one vault whose build carries the mail pack, and the far side it reaches. The calls a test
/// makes that are no pack's own are `proofs_host::Vault`'s, reached through this value.
pub struct Vault {
    vault: proofs_host::Vault,
    pub service: Service,
    pub far: Arc<Mutex<Mailbox>>,
    /// What the Owner's last `secret.put` answered: the login of the account connected last.
    kept: Option<PutDone>,
}

impl Deref for Vault {
    type Target = proofs_host::Vault;
    fn deref(&self) -> &proofs_host::Vault {
        &self.vault
    }
}

impl DerefMut for Vault {
    fn deref_mut(&mut self) -> &mut proofs_host::Vault {
        &mut self.vault
    }
}

impl Vault {
    /// A vault of a new machine whose network leads the mail service's and the issuer's name to the far side.
    /// Nothing is installed yet.
    pub fn open(far: Arc<Mutex<Mailbox>>) -> Vault {
        Vault::open_beside(far, Build::default())
    }

    /// The same, with the packs of `others` compiled in beside mail.
    pub fn open_beside(far: Arc<Mutex<Mailbox>>, others: Build) -> Vault {
        let service = Service::start(routes(&far));
        let build = others.with_pack(declaration(), body()).reaching(HOST, &service).reaching(ISSUER, &service);
        Vault { vault: proofs_host::Vault::open(build), service, far, kept: None }
    }

    /// The vault as `proofs-host` has it, for a helper of its own that this file gives the same name (the install of
    /// a pack that is not mail).
    pub fn vault_mut(&mut self) -> &mut proofs_host::Vault {
        &mut self.vault
    }

    /// Closes the vault and opens its folders again: the two names lead to the service as it is now (a test may
    /// have put another service in its place).
    pub fn reopen(&mut self) {
        self.vault.build = self.vault.build.clone().reaching(HOST, &self.service).reaching(ISSUER, &self.service);
        self.vault.reopen();
    }

    /// The Owner installs the pack with the core's own verb; one tick runs its test and brings it into force.
    /// Nothing by hand: no Grant given, no hold lifted.
    pub fn install(&mut self) -> TickReport {
        self.vault.install(&declaration())
    }

    /// The account's id, as the Owner binds its login and as the pack keys its row.
    pub fn account() -> Id {
        account_id(&SERVICE_GMAIL, ADDRESS)
    }

    /// The Owner keeps the account's login with the core's own verb, bound to this account at the mail service's
    /// host for the four verbs of the pack that use it, and connects the account at the home world.
    pub fn connect(&mut self, placement: Placement, value: &[u8]) -> AccountSeen {
        self.connect_as(ADDRESS, placement, value)
    }

    /// The same for an account that names `address`.
    pub fn connect_as(&mut self, address: &str, placement: Placement, value: &[u8]) -> AccountSeen {
        let account = account_id(&SERVICE_GMAIL, address);
        let bindings = [JOB_FETCH, verbs::MESSAGE_SEND, verbs::MESSAGE_SEARCH, verbs::ATTACHMENT_READ].map(|purpose| Binding { account, destination: Destination { host: HOST.into(), subdomains: false }, purpose }).to_vec();
        let kept: PutDone = self.owner(Name::new("secret.put"), &PutArgs { bindings, placement, paid: false, value: value.to_vec() }, core_vault::log::log_place());
        let login = kept.secret.0;
        self.kept = Some(kept);
        self.owner(verbs::ACCOUNT_CONNECT, &ConnectArgs { address: address.into(), service: SERVICE_GMAIL, login }, home())
    }

    /// The Owner takes the kept login of the account connected last back, with the core's own verb. No tick.
    pub fn take_the_login_back(&mut self) {
        let secret = self.kept.as_ref().expect("a login was kept").secret;
        let answer = self.owner_answer(Name::new("secret.take_back"), &SecretArgs { secret }, core_vault::log::log_place());
        assert!(matches!(answer, CallAnswer::Done { .. }), "the Owner takes his kept login back at once: {answer:?}");
    }

    /// One firing of the fetch job: the tick at its next cadence, and what the job answered... the receipts.
    pub fn fetch(&mut self) -> Vec<Receipt> {
        let mut receipts = self.tick_after(FETCH_EVERY).receipts;
        receipts.extend(self.ticks(4));
        receipts
    }

    pub fn find(&mut self, words: &str) -> Vec<MessageFound> {
        self.owner(verbs::MESSAGE_FIND, &FindQuery { words: words.into(), count: None }, home())
    }

    /// A draft to one recipient, written by `who`, and the outgoing message as it then stands.
    pub fn draft(&mut self, who: Option<KeyHandle>, outgoing: Option<Id>, to: &str, subject: &str, text: &str) -> DraftView {
        let recipients = vec![Recipient { role: RecipientRole::To, address: to.into() }];
        let put: DraftOutput = self.done_by(who, verbs::DRAFT_PUT, &DraftArgs { outgoing, account: Vault::account(), recipients, subject: subject.into(), text: text.into(), answers: None }, home());
        self.done_by(who, verbs::DRAFT_READ, &OutgoingRef { outgoing: put.outgoing }, home())
    }

    pub fn read_draft(&mut self, outgoing: Id) -> DraftView {
        self.owner(verbs::DRAFT_READ, &OutgoingRef { outgoing }, home())
    }

    /// `who` asks for the send of the draft as read: the recipients in the frame, the row's version in the
    /// arguments.
    pub fn send(&mut self, who: Option<KeyHandle>, draft: &DraftView) -> CallAnswer {
        let args = postcard::to_allocvec(&SendArgs { outgoing: draft.outgoing, version: draft.version, draft_version: draft.draft_version }).expect("plain data");
        self.call(who, verbs::MESSAGE_SEND, ActInput { args, recipients: draft.recipients.clone(), ..ActInput::default() }, home())
    }

    /// The Owner erases one row of the home world with the core's own verb: held for his confirm, then taken on by
    /// the ticks.
    pub fn erase(&mut self, key: &RowKey) -> Vec<Receipt> {
        self.vault.erase(key, home())
    }

    /// The Owner asks for the erase of one row of the home world and confirms it. No tick.
    pub fn erase_confirmed(&mut self, key: &RowKey) {
        self.vault.erase_confirmed(key, home())
    }

    /// The Owner switches the pack off with the core's own verb: its verbs are gone, its rows stay.
    pub fn switch_the_pack_off(&mut self) {
        done(self.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_mail::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    }

    /// The core's own plain search, as the Owner, at the home world.
    pub fn core_search(&mut self, words: &str) -> Vec<memory_verbs::SearchHit> {
        let query = memory_verbs::SearchQuery {
            words: Some(words.into()),
            vector: None,
            tables: vec![core_pack_api::rows::memory::TABLE_RECORD],
            limit: 0,
            inside: Vec::new(),
        };
        self.owner(memory_verbs::SEARCH, &query, home())
    }

    /// A second person let in by the Owner, with a key on a device of their own; with `member_at`, a member
    /// reaching that place with NO power by name: what a member may do with mail is what mail's own preset for
    /// the role says.
    pub fn let_in(&mut self, label: &str, member_at: Option<Place>) -> KeyHandle {
        self.vault.let_in(label, member_at).key
    }

    /// The `n`th message the far side took for sending, read as mail.
    pub fn sent(&self, n: usize) -> ParsedMessage {
        as_mail(&self.far.lock().expect("the mailbox").sent[n]).expect("what was sent reads as mail")
    }

    /// The requests the far side took for sending.
    pub fn sends_seen(&self) -> usize {
        self.service.seen().iter().filter(|seen| seen.method == "POST" && seen.path.starts_with(SEND_PATH)).count()
    }
}
