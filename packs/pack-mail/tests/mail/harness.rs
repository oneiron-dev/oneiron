//! What the pack's tests in a real vault share: one machine with a vault in a temporary folder, opened by the base
//! host with the core and the mail pack and nothing else, and a Gmail-shaped mail service on this machine's
//! loopback. Everything goes through `Host::open`, `call` and `tick`. Every login is made up; no request goes to
//! any other machine.
//!
//! The service's routes answer in Gmail's shapes as the old wire read them; `NOTES.md` of the pack says which old
//! file each shape was read from.

#![allow(dead_code)]

use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_a::memory as memory_verbs;
use core_gate::core_body::part_a::setting::SlotValue;
use core_gate::core_body::part_b::checkin::{self as checkin_verbs, AnswerArgs, OpenAskSeen};
use core_gate::tables::keys::KEEP_WHAT_WAS_SENT;
use core_pack_api::decls::setting::Value as SettingValue;
use core_setting::SettingPlace;
use core_gate::core_body::part_b::grant::GIVE;
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::decls::grant::{Holder, roles};
use core_gate::core_body::part_b::people::{self as people_verbs, EnrolKeyArgs, InvitationArgs, InviteArgs, Invited};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone, SecretArgs};
use core_gate::open::FORMAT_STAMP;
use core_gate::tick::{TickBudget, TickReport};
use core_gate::types::{CallAnswer, CallId, CallReq, Clock, Receipt, Times};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActInput, CompiledBody, Recipient, RecipientRole};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonKind, Presented};
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::{KeyHandle, Keystore};
use host_node::outside::{Network, Reached};
use host_node::{Host, Opening};
use pack_mail::forms::{AccountSeen, ConnectArgs, DraftArgs, DraftOutput, DraftView, FindQuery, MessageFound, OutgoingRef, SendArgs};
use pack_mail::parse::{base64_bytes, base64_url};
use pack_mail::wire::gmail::HOST;
use pack_mail::{JOB_FETCH, SERVICE_GMAIL, account_id, body, declaration, verbs};
use proofs_outside_service::{Answer, Route, Seen, Service};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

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

pub fn holds(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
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
                let found = far.sent.iter().position(|raw| !far.sent_search_finds_nothing && pack_mail::parse::parse_message(raw).and_then(|sent| sent.message_id) == Some(wanted.clone()));
                return match found {
                    Some(n) => Answer::new(200, json!({ "messages": [{ "id": format!("sent{}", n + 1), "threadId": format!("tsent{}", n + 1) }], "resultSizeEstimate": 1 }).to_string()),
                    None => Answer::new(200, json!({ "resultSizeEstimate": 0 }).to_string()),
                };
            }
            // The listing: Trash and spam are left out by Gmail's default. A search (`-in:drafts (words)`) keeps the
            // messages that hold every word of its group.
            let q = asked(&seen.path, "q").unwrap_or_default().to_lowercase();
            let words: Vec<&str> = q.split_once('(').and_then(|(_, rest)| rest.rsplit_once(')')).map(|(group, _)| group.split_whitespace().collect()).unwrap_or_default();
            let holds_words = |m: &Kept| words.iter().all(|word| String::from_utf8_lossy(&m.raw).to_lowercase().contains(word));
            let listed: Vec<&Kept> = far.messages.iter().filter(|m| !m.labels.iter().any(|l| l == "TRASH" || l == "SPAM") && holds_words(m)).collect();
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
// One machine, its vault and the calls of its people
// ---------------------------------------------------------------------------------------------

struct SetClock(AtomicU64);

impl Clock for SetClock {
    fn now(&self) -> Times {
        let now = Moment(self.0.load(Ordering::SeqCst));
        Times { recording: now, authority: now }
    }
}

/// One machine with one vault, the far side it reaches, and the calls a test makes.
pub struct Vault {
    dir: tempfile::TempDir,
    clock: Arc<SetClock>,
    pub service: Service,
    pub far: Arc<Mutex<Mailbox>>,
    host: Option<Host>,
    device: Keystore,
    calls: u64,
    /// The longest one request may take.
    pub deadline: Duration,
    /// What the Owner's last `secret.put` answered: the login of the account connected last.
    kept: Option<PutDone>,
}

impl Vault {
    /// A vault of a new machine whose network leads the mail service's and the issuer's name to the far side.
    /// Nothing is installed yet.
    pub fn open(far: Arc<Mutex<Mailbox>>) -> Vault {
        let mut vault = Vault { dir: tempfile::tempdir().expect("a temporary folder"), clock: Arc::new(SetClock(AtomicU64::new(1_000))), service: Service::start(routes(&far)), far, host: None, device: Keystore::in_memory(), calls: 0, deadline: Duration::from_secs(10), kept: None };
        vault.reopen();
        vault
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("vault")
    }

    fn keys(&self) -> PathBuf {
        self.dir.path().join("keys")
    }

    /// Opens the vault's folder (again): the build carries the mail pack. The host's table names no look-up path
    /// of its own: the look-up of a send is the request the pack's wire shaped beside it.
    pub fn reopen(&mut self) {
        self.close();
        let reached = || Reached { address: self.service.address(), look_up: None, leaves_in_the_clear_beyond_this_machine: false };
        let network = Network { leads_to: [(HOST.to_string(), reached()), (ISSUER.to_string(), reached())].into(), deadline: self.deadline, largest_answer: 1 << 20 };
        let compiled: Arc<dyn CompiledBody + Send + Sync> = Arc::new(body());
        let opening = Opening { clock: self.clock.clone(), first_person: "Ann".to_string(), network, compiled: vec![declaration()], bodies: vec![compiled], ..Opening::on_this_machine(self.data(), self.keys()) };
        self.host = Some(Host::open(opening).unwrap_or_else(|refusal| panic!("the vault opens: {refusal}")));
    }

    pub fn close(&mut self) {
        if let Some(host) = self.host.take() {
            host.close();
        }
    }

    pub fn host(&mut self) -> &mut Host {
        self.host.as_mut().expect("the vault is open")
    }

    pub fn now(&self) -> u64 {
        self.clock.0.load(Ordering::SeqCst)
    }

    /// The next moment: every act of a test is later than the one before.
    fn step(&mut self) -> CallId {
        self.clock.0.fetch_add(10, Ordering::SeqCst);
        self.calls += 1;
        CallId::of(&[b"mail gate test call", &self.calls.to_le_bytes()])
    }

    /// One call: of the Owner (`None`), proved by the key this machine signs with, or of the person whose key is
    /// on the device. The Gate's answer as it is.
    pub fn call(&mut self, who: Option<KeyHandle>, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        let call = self.step();
        let Some(key) = who else { return self.host().call_with_this_machines_key(call, verb, frame.encode(), place).expect("this machine keeps the Owner's key") };
        let challenge = self.host().challenge(call);
        let presented = Presented::Key { key: self.device.public(&key).expect("a key of the device"), signature: self.device.sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &challenge.message()).expect("the device's key signs") };
        self.host().call(CallReq { call, verb, input: frame.encode(), presented, for_whom: None, place })
    }

    pub fn owner_frame(&mut self, verb: Name, frame: ActInput, place: Place) -> CallAnswer {
        self.call(None, verb, frame, place)
    }

    /// A call that is done, by the Owner or a person on a device: its output, read as its form.
    pub fn done_by<T: Serialize, O: DeserializeOwned>(&mut self, who: Option<KeyHandle>, verb: Name, args: &T, place: Place) -> O {
        let frame = ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
        decode(&done(self.call(who, verb.clone(), frame, place), &verb).0)
    }

    pub fn owner_answer<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.owner_frame(verb, ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }, place)
    }

    /// A call of the Owner that is done: its output, read as its form.
    pub fn owner<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T, place: Place) -> O {
        decode(&done(self.owner_answer(verb.clone(), args, place), &verb).0)
    }

    /// One tick `ms` after now; no act of it may be refused.
    pub fn tick_after(&mut self, ms: u64) -> TickReport {
        self.clock.0.fetch_add(ms, Ordering::SeqCst);
        let report = self.host().tick(TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        report
    }

    /// Ticks a second apart until one lands nothing, at most `n`: the receipts of all of them. No act of them
    /// may be refused.
    pub fn ticks(&mut self, n: usize) -> Vec<Receipt> {
        let (receipts, refused) = self.ticks_and_refusals(n);
        assert!(refused.is_empty(), "{refused:?}");
        receipts
    }

    /// The same ticks, with what they refused.
    pub fn ticks_and_refusals(&mut self, n: usize) -> (Vec<Receipt>, Vec<Refusal>) {
        let (mut receipts, mut refused) = (Vec::new(), Vec::new());
        for _ in 0..n {
            self.clock.0.fetch_add(1_000, Ordering::SeqCst);
            let report = self.host().tick(TickBudget::default());
            let quiet = report.receipts.is_empty() && report.drained == 0 && !report.more;
            receipts.extend(report.receipts);
            refused.extend(report.refused);
            if quiet && !self.host().gate().owes_work() {
                break;
            }
        }
        (receipts, refused)
    }

    /// The Owner installs the pack with the core's own verb; one tick runs its test and brings it into force.
    /// Nothing by hand: no Grant given, no hold lifted.
    pub fn install(&mut self) -> TickReport {
        let installed = self.owner_frame(core_pack::verbs::INSTALL, ActInput { args: declaration().encode(), ..ActInput::default() }, core_vault::log::log_place());
        done(installed, &core_pack::verbs::INSTALL);
        self.tick_after(100)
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

    /// The Owner's open asks.
    pub fn open_asks(&mut self) -> Vec<OpenAskSeen> {
        self.owner(checkin_verbs::OPEN_ASKS, &(), core_vault::log::log_place())
    }

    /// The Owner confirms one open ask by hand, over its exact effect.
    fn answer(&mut self, ask: &OpenAskSeen) {
        let confirm = AnswerArgs { ask: ask.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: ask.effect };
        done(self.owner_answer(checkin_verbs::ANSWER, &confirm, core_vault::log::log_place()), &checkin_verbs::ANSWER);
    }

    /// The Owner confirms his one open ask.
    pub fn answer_the_one_open_ask(&mut self) {
        let asks = self.open_asks();
        let [ask] = asks.as_slice() else { panic!("one open ask, the held act's: {asks:?}") };
        self.answer(ask);
    }

    /// The confirm, and the ticks that resume the held act.
    pub fn confirm_the_one_open_ask(&mut self) -> Vec<Receipt> {
        self.answer_the_one_open_ask();
        self.ticks(8)
    }

    /// The Owner erases one row with the core's own verb: held for his confirm, then taken on by the ticks.
    pub fn erase(&mut self, key: &RowKey) -> Vec<Receipt> {
        self.erase_confirmed(key);
        self.ticks(8)
    }

    /// The Owner asks for the erase of one row and confirms it (the ask his erase opened, whatever else is open).
    /// No tick: the erase is taken on by the ticks that follow.
    pub fn erase_confirmed(&mut self, key: &RowKey) {
        let before: Vec<_> = self.open_asks().into_iter().map(|ask| ask.ask).collect();
        let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(key).expect("plain data"), ..ActInput::default() };
        let answer = self.owner_frame(memory_verbs::ERASE, frame, home());
        assert!(matches!(answer, CallAnswer::Held { .. }), "an Owner's erase is held for his own confirm: {answer:?}");
        let asks = self.open_asks();
        let opened: Vec<&OpenAskSeen> = asks.iter().filter(|ask| !before.contains(&ask.ask)).collect();
        let [ask] = opened.as_slice() else { panic!("the erase opened one ask: {asks:?}") };
        self.answer(ask);
    }

    /// The Owner switches on the normal Setting "keep what was sent": an intent then keeps its request and the far
    /// side's answer after its outcome is told.
    pub fn keep_what_was_sent(&mut self) {
        let on = SlotValue { key: KEEP_WHAT_WAS_SENT, place: SettingPlace::Vault, value: SettingValue::Bool(true) };
        done(self.owner_answer(Name::new("setting.set"), &on, core_vault::log::log_place()), &Name::new("setting.set"));
    }

    /// The Owner sets a Setting at the vault with the core's own verb: the Gate's answer as it is.
    pub fn set(&mut self, who: Option<KeyHandle>, key: Name, value: SettingValue) -> CallAnswer {
        let slot = SlotValue { key, place: SettingPlace::Vault, value };
        self.call(who, Name::new("setting.set"), ActInput { args: postcard::to_allocvec(&slot).expect("plain data"), ..ActInput::default() }, core_vault::log::log_place())
    }

    /// The rows of one of the pack's tables as they are stored, each read as its form, after a close.
    pub fn rows_of<T: DeserializeOwned>(&mut self, table: &Name) -> Vec<T> {
        self.stored_rows().into_iter().filter(|(key, _)| &key.table == table).filter_map(|(_, row)| row.read::<T>()).collect()
    }

    /// The Owner switches the pack off with the core's own verb: its verbs are gone, its rows stay.
    pub fn switch_the_pack_off(&mut self) {
        done(self.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_mail::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    }

    /// The core's own plain search, as the Owner, at the home world.
    pub fn core_search(&mut self, words: &str) -> Vec<memory_verbs::SearchHit> {
        let query = memory_verbs::SearchQuery { words: Some(words.into()), vector: None, tables: vec![core_pack_api::rows::memory::TABLE_RECORD], limit: 0 };
        self.owner(memory_verbs::SEARCH, &query, home())
    }

    /// A second person let in by the Owner, with a key on a device of their own; with `member_at`, the Owner
    /// gives them, by the core's own verb, the role of a member reaching that place and NO power by name: what a
    /// member may do with mail is what mail's own preset for the role says.
    pub fn let_in(&mut self, label: &str, member_at: Option<Place>) -> KeyHandle {
        let place = core_vault::log::log_place();
        let invited: Invited = self.owner(people_verbs::INVITE, &InviteArgs { kind: PersonKind::Human, label: label.into(), lasts: 86_400_000, by_link: false }, place);
        done(self.owner_answer(people_verbs::ACCEPT, &InvitationArgs { invitation: invited.invitation }, place), &people_verbs::ACCEPT);
        let key = self.device.generate();
        let public = self.device.public(&key).expect("the device keeps the key it made");
        let vault = self.host().gate().open_report().expect("the vault reports how it stands").vault;
        let possession = self.device.sign(&key, PURPOSE_KEY_POSSESSION, &possession_message(vault, invited.person, public, KeyClass::Device)).expect("the device's key signs");
        let enrol = self.owner_answer(people_verbs::ENROL_KEY, &EnrolKeyArgs { person: invited.person, key: public, class: KeyClass::Device, possession: Some(possession) }, place);
        self.done_or_confirmed(enrol);
        if let Some(reach) = member_at {
            let give = Give::new(Holder::person(invited.person), Some(roles::MEMBER), Default::default(), Reach::At(reach), GrantKind::Ordinary);
            let given = self.owner_answer(GIVE, &give, place);
            self.done_or_confirmed(given);
        }
        key
    }

    /// An act of the Owner's that is done at once, or held for his own confirm and then confirmed.
    fn done_or_confirmed(&mut self, answer: CallAnswer) {
        match answer {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => drop(self.confirm_the_one_open_ask()),
            other => panic!("the Owner's act is done or held for his confirm: {other:?}"),
        }
    }

    /// One call of the person whose key is on the device.
    pub fn call_as<T: Serialize>(&mut self, key: &KeyHandle, verb: Name, args: &T, place: Place) -> CallAnswer {
        self.call(Some(*key), verb, ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }, place)
    }

    /// Every row of the vault as it is stored, read with the machine's keystore after the vault is closed (no verb
    /// shows every row). The vault stays closed until `reopen`.
    pub fn stored_rows(&mut self) -> Vec<(RowKey, Row)> {
        self.close();
        let mut keystore = Keystore::open(&self.keys()).expect("the keystore opens again");
        let (_, key) = keystore.file_key_for_folder(&self.data()).expect("the Store's file key, found by the folder");
        let store = core_store::Store::open(&self.data(), key, FORMAT_STAMP).expect("the Store opens again").0;
        store.snapshot().raw_rows().map(|(key, row)| (key.clone(), row.clone())).collect()
    }

    /// The tables whose rows hold `value`, after a close.
    pub fn tables_holding(&mut self, value: &[u8]) -> Vec<String> {
        self.stored_rows().into_iter().filter(|(key, row)| holds(&row.body, value) || holds(&key.key, value)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect()
    }

    /// The `n`th message the far side took for sending, read as mail.
    pub fn sent(&self, n: usize) -> pack_mail::parse::ParsedMessage {
        pack_mail::parse::parse_message(&self.far.lock().expect("the mailbox").sent[n]).expect("what was sent reads as mail")
    }

    /// The requests the far side took for sending.
    pub fn sends_seen(&self) -> usize {
        self.service.seen().iter().filter(|seen| seen.method == "POST" && seen.path.starts_with(SEND_PATH)).count()
    }
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).unwrap_or_else(|e| panic!("the output reads as its form: {e}"))
}

pub fn done(answer: CallAnswer, verb: &Name) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the call of {verb} is done: {other:?}"),
    }
}

pub fn refused(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("the call is refused: {other:?}"),
    }
}
