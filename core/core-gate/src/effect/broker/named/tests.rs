//! Tests of the broker's named send ([`check_named`], [`start_checked`]), over
//! `Store::open_in_memory()`, a Gate made by hand and a stand-in port ([`Stand`]). Who may write a
//! pack's `<pack>.servers` is judged when it is written (`core_setting::may_change`); here the
//! entry in force is honoured whoever wrote it under that rule, and checked again right before the
//! port starts its request. Every test counts what the port started: nothing, where a check
//! refused.

use super::*;
use crate::commit;
use crate::effect::{
    IntentKey, IntentRow, IntentState, LoginUse, LookUp, SendOutcome, WireRequest,
};
use crate::folded::Folded;
use crate::types::{ActHeader, CallId, CommitPlan, Origin, Ports, ReceiptEnd, Times};
use crate::verbs::VerbTable;
use core_base::fingerprint::{Id, Purpose};
use core_checkin::classes;
use core_decls::grant::{Holder, HolderKind};
use core_line::HoldId;
use core_pack::Tables;
use core_pack_api::outside::named::Quote;
use core_pack_api::{BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected};
use core_secret::broker::{Destination, Placement, RequestClass};
use core_secret::custody::{KIND_CUSTODY_RECORD, PutAsk, PutBy};
use core_secret::{Keystore, SecretId, SecretValue};
use core_setting::{CompareRule, KeyDecl, PlaceKind};
use core_store::Store;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const P: Purpose = Purpose::new("test.named_broker");
/// The pack whose verb sends named requests, its verb and its own map of servers.
static WIRE: Name = Name::new("wire");
static SERVE: Name = Name::new("wire.serve");
const MAP: Name = Name::new("wire.servers");
/// Another pack, with a verb and a map of its own.
static OTHER: Name = Name::new("other");
static OTHER_SERVE: Name = Name::new("other.serve");
const OTHER_MAP: Name = Name::new("other.servers");
const PRESET: Name = Name::new("preset");
/// The core's own use of a kept login, and a verb no pack declares.
static USE: Name = Name::new("secret.use");
static NOBODY: Name = Name::new("nobody.serve");
/// The entry the requests name: its URL, its host and port, the suffix its pack declared and the
/// path they make.
const BOX: &str = "box";
const URL: &str = "https://box.example:9443/infer/v1";
const HOST: &str = "box.example:9443";
const SUFFIX: &str = "/chat/completions";
const PATH: &str = "/infer/v1/chat/completions";
/// A made-up login for the tests: never a real key.
const LOGIN: &str = "sk-trialfake-0123456789abcdefABCDEF";

fn id(text: &str) -> Id {
    Id::of(P, &[text.as_bytes()])
}

fn world() -> Place {
    Place::whole_world(id("world"))
}

fn ada() -> Holder {
    Holder {
        kind: HolderKind::Person,
        id: id("ada"),
    }
}

fn account() -> Id {
    id("account")
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|window| window == needle)
}

// ---------------------------------------------------------------------------------------------
// The packs, the Gate made by hand and its set-up rows
// ---------------------------------------------------------------------------------------------

/// A pack whose verb `<pack>.serve` sends: its risky map `<pack>.servers` at the vault alone, with
/// `preset` as its default, and two rows at the host that map names: a POST at [`SUFFIX`] and a
/// GET.
fn pack(pack: &Name, preset: BTreeMap<String, Value>) -> Declaration {
    let named = |last: &str| Name::parse(&format!("{pack}.{last}")).expect("a name");
    let mut d = Declaration::new(pack.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let effect = named("answered");
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    let (form, class) = (named("bytes"), classes::REVERSIBLE_WORK);
    let serve = VerbDecl::write(
        named("serve"),
        form.clone(),
        form,
        class,
        Undo::OneWay,
        &[effect],
    );
    let describe = VerbDecl::read(named("describe"), named("bytes"), named("bytes"));
    d.verbs = vec![serve, describe];
    let map = named(SERVERS);
    let (default, strictest) = (Value::Map(preset), Value::Map(BTreeMap::new()));
    let key = KeyDecl::new(map.clone(), default, strictest, CompareRule::NotComparable);
    d.keys = vec![key.at(&[PlaceKind::Vault]).risky()];
    let row =
        |method, path, class| RequestShape::at_the_host_a_setting_names(&map, method, path, class);
    d.requests.shapes = vec![
        row("POST", SUFFIX, RequestClass::Send),
        row("GET", "/models", RequestClass::Read),
    ];
    d
}

/// The core, with its own `secret.use`, and three packs: `wire` and `other`, whose maps are empty
/// by default, and `preset`, whose map names [`BOX`] by its default.
fn tables() -> Tables {
    let mut core = Declaration::new(core_pack::CORE, Version::new(0, 0, 1));
    core.body = BodyForm::Compiled;
    core.kinds = crate::kinds::kinds();
    let outside = Name::new("secret.outside_use");
    core.effects = vec![EffectDecl {
        name: outside.clone(),
        guarded: false,
    }];
    let (form, class) = (Name::new("secret.use_args"), classes::OUTBOUND_SEND);
    let used = VerbDecl::write(
        USE.clone(),
        form.clone(),
        form,
        class,
        Undo::OneWay,
        &[outside],
    );
    core.verbs = vec![used];
    let preset = BTreeMap::from([(BOX.to_string(), entry(URL, None))]);
    let packs = [
        pack(&WIRE, BTreeMap::new()),
        pack(&OTHER, BTreeMap::new()),
        pack(&PRESET, preset),
    ];
    core_pack::put_together(&core, &packs).expect("the trial tables put together")
}

/// A Gate made by hand over an empty store, the defaults its packs declared accepted, and the
/// clock of the rows a test sets up.
struct Bench {
    g: Gate,
    at: u64,
}

impl Bench {
    fn new() -> Bench {
        let (store, handle) = Store::open_in_memory();
        let copy = CopyState {
            storage: id("copy"),
            joined: true,
        };
        let (tables, verbs) = (Arc::new(tables()), Arc::new(VerbTable::default()));
        let (keystore, folded, machine) = (Keystore::in_memory(), Folded::empty(), id("machine"));
        let ports = Ports::default();
        let g = Gate::from_parts(
            store, handle, keystore, folded, tables, verbs, machine, copy, ports,
        );
        let mut bench = Bench { g, at: 0 };
        bench.commit(core_setting::first_commit(&bench.g.tables.keys));
        bench
    }

    /// One commit of rows the test sets up, as the host's own.
    fn commit(&mut self, batch: Batch) {
        self.at += 1;
        let header = ActHeader {
            call: CallId(id(&format!("set up {}", self.at))),
            verb: Name::new("test.set_up"),
            actor: ada(),
            for_whom: ada(),
            place: world(),
            under: Vec::new(),
            origin: Origin::Host,
            proved: None,
        };
        let plan = CommitPlan {
            header,
            end: ReceiptEnd::Applied,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        let at = Times {
            recording: Moment(self.at),
            authority: Moment(self.at),
        };
        commit::commit_at(&mut self.g, plan, at).expect("the set-up rows land");
    }

    /// The map `key` at the vault, as its writer leaves it: these entries and no other.
    fn write(&mut self, key: &Name, entries: Vec<(&str, Value)>) {
        let map = entries
            .into_iter()
            .map(|(name, entry)| (name.to_string(), entry));
        let (keys, vault) = (&self.g.tables.keys, SettingPlace::Vault);
        let set = core_setting::set(
            &self.g.store.snapshot(),
            keys,
            key,
            vault,
            Value::Map(map.collect()),
        );
        self.commit(set.expect("the map is set"));
    }

    /// The map `key` cleared at the vault: its default is in force again.
    fn clear(&mut self, key: &Name) {
        let (keys, vault) = (&self.g.tables.keys, SettingPlace::Vault);
        let cleared = core_setting::clear(&self.g.store.snapshot(), keys, key, vault);
        self.commit(cleared.expect("the map is cleared"));
    }

    /// A login this machine's keystore keeps, bound to the account at `host` for [`SERVE`].
    fn kept(&mut self, host: &str, placement: Placement, paid: bool) -> SecretId {
        let record = put_login(&mut self.g.keystore, host, placement, paid);
        self.record(&record)
    }

    /// The record of a login written as a row, as it stands (the core's `secret.put` would).
    fn record(&mut self, record: &CustodyRecord) -> SecretId {
        let k = RowKey::by_id(TABLE_CUSTODY, record.id.0);
        let stored = self.g.store.snapshot().get(&k).map(|row| row.version());
        let expected = stored.map_or(Expected::Absent, Expected::Version);
        let draft = Draft::of(k.clone(), KIND_CUSTODY_RECORD, world(), record);
        self.commit(Batch::new().expect(k, expected).put(draft));
        record.id
    }

    /// The record of a login, changed as the Owner changes it: taken back, its bindings changed.
    fn change(&mut self, login: SecretId, change: impl FnOnce(CustodyRecord) -> CustodyRecord) {
        let k = RowKey::by_id(TABLE_CUSTODY, login.0);
        let stored = self.g.store.snapshot().get(&k);
        let record = stored.and_then(|row| row.read::<CustodyRecord>());
        self.record(&change(record.expect("the record is stored")));
    }

    /// The record of a login written in Secret's stored form (`row_body`), as `secret.put` may write.
    fn record_in_form(&mut self, record: &CustodyRecord) -> SecretId {
        let k = RowKey::by_id(TABLE_CUSTODY, record.id.0);
        let stored = self.g.store.snapshot().get(&k).map(|row| row.version());
        let expected = stored.map_or(Expected::Absent, Expected::Version);
        let body = core_secret::custody::row_body(record);
        let draft = Draft::new(k.clone(), KIND_CUSTODY_RECORD, world(), body);
        self.commit(Batch::new().expect(k, expected).put(draft));
        record.id
    }

    fn check(&self, row: &IntentRow) -> Result<Checked, Refusal> {
        check_named(&self.g, &self.g.store.snapshot(), row)
    }

    fn start(
        &self,
        row: &IntentRow,
        checked: &Checked,
        port: &dyn OutsidePort,
    ) -> Result<Started, Refusal> {
        start_checked(&self.g, &self.g.store.snapshot(), row, checked, port)
    }
}

/// A login put into `keystore`'s custody, bound to the account at `host` for [`SERVE`].
fn put_login(
    keystore: &mut Keystore,
    host: &str,
    placement: Placement,
    paid: bool,
) -> CustodyRecord {
    let (bindings, by) = (vec![binding(host)], PutBy::Owner(id("owner")));
    let ask = PutAsk {
        place: world(),
        bindings,
        placement,
        paid,
        by,
        now: Moment(5),
    };
    let value = SecretValue::from_text(LOGIN);
    let kept = core_secret::custody::put(keystore, value, ask).expect("the value is kept");
    kept.record
}

/// The binding of the tests' logins: the account at `host`, for the verb [`SERVE`].
fn binding(host: &str) -> Binding {
    let destination = Destination {
        host: host.to_string(),
        subdomains: false,
    };
    Binding {
        account: account(),
        destination,
        purpose: SERVE.clone(),
    }
}

// ---------------------------------------------------------------------------------------------
// Entries, frames and the requests that leave
// ---------------------------------------------------------------------------------------------

/// An entry of a map of servers as its writer writes it: its URL, `sse`, and its login with the
/// account when it names one.
fn entry(url: &str, login: Option<SecretId>) -> Value {
    let text = |text: &str| Value::Text(text.to_string());
    let mut entry = BTreeMap::from([
        ("url".to_string(), text(url)),
        ("transport".to_string(), text("sse")),
    ]);
    if let Some(login) = login {
        entry.insert("login".to_string(), text(&login.0.to_hex()));
        entry.insert("account".to_string(), text(&account().to_hex()));
    }
    Value::Map(entry)
}

/// The entry as it reads.
fn endpoint(entry: &Value) -> Endpoint {
    Endpoint::parse(entry).expect("the entry reads")
}

/// The request a body builds against the entry `name` of the map `key`: a POST at [`SUFFIX`] under
/// the entry's base, to its host, with its login bound to its host when it names one.
fn frame(key: &Name, name: &str, endpoint: &Endpoint) -> Frame {
    let destination = Destination {
        host: endpoint.host.clone(),
        subdomains: false,
    };
    let login = endpoint.login.zip(endpoint.account);
    let login = login.map(|(login, account)| LoginUse {
        login,
        account,
        destination,
    });
    let request = RequestFrame {
        host: endpoint.host.clone(),
        method: "POST".to_string(),
        path: endpoint.path(SUFFIX).expect("the suffix is plain"),
        headers: vec![("content-type".to_string(), "application/json".to_string())],
        body: br#"{"model":"m","stream":true}"#.to_vec(),
        login,
        ..RequestFrame::default()
    };
    let quote = Quote {
        model: "m".to_string(),
        context_tokens: 12,
        max_output_tokens: 64,
    };
    let (digest, transport) = (endpoint.digest, endpoint.transport);
    let (key, name) = (key.clone(), name.to_string());
    Frame {
        key,
        name,
        digest,
        transport,
        request,
        quote,
    }
}

/// `frame` with one change, as a body could forge it.
fn forged(frame: &Frame, change: impl FnOnce(&mut Frame)) -> Frame {
    let mut forged = frame.clone();
    change(&mut forged);
    forged
}

/// `frame`'s request at another path.
fn at(frame: &Frame, path: &str) -> Frame {
    forged(frame, |f| f.request.path = path.to_string())
}

/// `frame`'s request with one header more.
fn with_header(frame: &Frame, name: &str, value: &str) -> Frame {
    let header = (name.to_string(), value.to_string());
    forged(frame, |f| f.request.headers.push(header))
}

/// The login a request names.
fn login_of(frame: &mut Frame) -> &mut LoginUse {
    frame
        .request
        .login
        .as_mut()
        .expect("the request names a login")
}

/// An intent of `verb` that leaves: these bytes, the act's hold, nothing carried, no Grants.
fn intent(verb: &Name, request: &[u8], hold: Option<HoldId>) -> IntentRow {
    let key = IntentKey {
        call: CallId(id("act")),
        number: 0,
    };
    IntentRow {
        key,
        verb: verb.clone(),
        actor: ada(),
        for_whom: ada(),
        place: world(),
        under: Vec::new(),
        outer: None,
        port: Name::new("wire.provider"),
        request: request.to_vec(),
        request_digest: id("request_digest"),
        hold,
        idempotent_outside: Some(false),
        answer_bound: None,
        carried: None,
        state: IntentState::IntentWritten,
        work: key.work(),
        tries: 0,
        ask: None,
        again_by: None,
        used: None,
        outcome: None,
        not_here_reported: false,
        written: Moment(1),
        told: None,
        operation: None,
        bound: None,
        look_up: None,
        sent_by: None,
        never_sent_again: false,
        called_by: None,
        read: Vec::new(),
        until: None,
        paid_charge: None,
        reservation: None,
        not_here_since: None,
        reissued: None,
        bound_call: None,
        ask_round: 0,
        last_try_verified_not_there: false,
    }
}

// ---------------------------------------------------------------------------------------------
// The stand-in ports
// ---------------------------------------------------------------------------------------------

/// A port that fills the named start. It keeps what each start was handed, and its job tells what a
/// careless far side answers: the placed login repeated in a header that is handed on and across
/// the edge of two chunks of the body, or, where it `refuses`, in its reason. It counts the
/// ordinary sends it is asked: a named send makes none.
#[derive(Default)]
struct Stand {
    starts: Mutex<Vec<(Endpoint, Id, Vec<u8>)>>,
    sends: Mutex<usize>,
    refuses: bool,
}

impl Stand {
    fn starts(&self) -> usize {
        self.starts.lock().expect("the stand-in's lock").len()
    }

    fn sends(&self) -> usize {
        *self.sends.lock().expect("the stand-in's lock")
    }

    /// The endpoint, the act and the wire request of the last start.
    fn last(&self) -> (Endpoint, Id, WireRequest) {
        let starts = self.starts.lock().expect("the stand-in's lock");
        let (endpoint, act, wire) = starts.last().expect("a start was made");
        let wire = WireRequest::read(wire).expect("the port is handed a wire request");
        (endpoint.clone(), *act, wire)
    }
}

impl OutsidePort for Stand {
    fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
        *self.sends.lock().expect("the stand-in's lock") += 1;
        SendOutcome::Unknown
    }

    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }

    fn start_named(
        &self,
        endpoint: &Endpoint,
        sent_under: Id,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn Job>, Refusal> {
        let started = (endpoint.clone(), sent_under, wire_bytes.to_vec());
        self.starts
            .lock()
            .expect("the stand-in's lock")
            .push(started);
        let wire = WireRequest::read(wire_bytes).expect("the port is handed a wire request");
        let placed = wire.header.map(|(_, value)| value).unwrap_or_default();
        let placed = String::from_utf8(placed).expect("a placed header is text");
        Ok(Box::new(Told(told(&placed, self.refuses))))
    }
}

/// What a careless far side tells of one start, `placed` the value of the header it was sent.
fn told(placed: &str, refuses: bool) -> Vec<Event> {
    if refuses {
        let why = format!("no seat for {placed}");
        return vec![Event::End(End::BeforeBytes { why })];
    }
    let headers = [
        ("content-type", "text/event-stream".to_string()),
        ("set-cookie", "session=1".to_string()),
        (
            "location",
            format!("https://box.example:9443/again?key={placed}"),
        ),
    ];
    let headers = headers
        .into_iter()
        .map(|(name, value)| (name.to_string(), value));
    let body = format!("data: {{\"echo\":\"{placed}\"}}\n\n").into_bytes();
    let (first, second) = body.split_at(body.len() / 2);
    vec![
        Event::Head {
            status: 200,
            headers: headers.collect(),
        },
        Event::Chunk(first.to_vec()),
        Event::Chunk(second.to_vec()),
        Event::End(End::Answered),
    ]
}

/// A job that tells what it was given, once.
struct Told(Vec<Event>);

impl Job for Told {
    fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.0)
    }
}

/// A port that fills nothing named: closed, as every port is by default.
struct Closed;

impl OutsidePort for Closed {
    fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
        SendOutcome::Unknown
    }

    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

// ---------------------------------------------------------------------------------------------
// Who wrote the entry: judged when it was written, honoured when it is read
// ---------------------------------------------------------------------------------------------

#[test]
fn a_named_request_resolves_under_its_own_packs_map_by_its_own_packs_verb_alone() {
    let mut b = Bench::new();
    let written = entry(URL, None);
    b.write(&OTHER_MAP, vec![(BOX, written.clone())]);
    let target = endpoint(&written);
    let other = frame(&OTHER_MAP, BOX, &target).encode();
    let refusals = [
        ("another pack's map", intent(&SERVE, &other, None)),
        ("a verb of the core's own", intent(&USE, &other, None)),
        ("a verb no pack declares", intent(&NOBODY, &other, None)),
        (
            "its verb called by another pack",
            IntentRow {
                called_by: Some(WIRE.clone()),
                ..intent(&OTHER_SERVE, &other, None)
            },
        ),
        (
            "the core's verb called by the pack",
            IntentRow {
                called_by: Some(OTHER.clone()),
                ..intent(&USE, &other, None)
            },
        ),
    ];
    for (what, sent) in &refusals {
        let refused = b.check(sent).expect_err(what);
        assert_eq!(refused.word, words::REQUEST_NOT_DECLARED, "{what}");
    }
    b.check(&intent(&OTHER_SERVE, &other, None))
        .expect("its own verb, under its own map");
    // The map of `wire` names no server, and no table is widened by a map: the legacy route of
    // `other` does not cover the request either.
    let own = frame(&MAP, BOX, &target);
    let refused = b
        .check(&intent(&SERVE, &own.encode(), None))
        .expect_err("its map is empty");
    assert_eq!(refused.word, words::REQUEST_NOT_DECLARED);
    let (tables, view) = (&b.g.tables, b.g.store.snapshot());
    let legacy = crate::effect::declared(tables, &view, &OTHER_SERVE, &own.request);
    assert_eq!(
        legacy.expect_err("a map widens no table").word,
        words::REQUEST_NOT_DECLARED
    );
}

// Guards against a pack's shipped default directing sends to a server the owner never wrote.
#[test]
fn a_default_map_names_no_server_for_a_named_send() {
    let mut b = Bench::new();
    let preset_map = Name::new("preset.servers");
    let preset_serve = Name::new("preset.serve");
    let target = endpoint(&entry(URL, None));
    let bytes = frame(&preset_map, BOX, &target).encode();
    let refused = b
        .check(&intent(&preset_serve, &bytes, None))
        .expect_err("a preset names none");
    assert_eq!(refused.word, words::REQUEST_NOT_DECLARED);
    b.write(&preset_map, vec![(BOX, entry(URL, None))]);
    b.check(&intent(&preset_serve, &bytes, None))
        .expect("the vault's own entry names it");
}

// Guards against a paid named send being charged with no hold judging the spend.
#[test]
fn a_paid_named_send_without_a_login_still_needs_a_hold_on_its_line() {
    let mut b = Bench::new();
    b.write(&MAP, vec![(BOX, entry(URL, None))]);
    let mut tables = tables();
    tables
        .requests
        .entry(WIRE.clone())
        .or_default()
        .shapes
        .push(RequestShape::at_the_host_a_setting_names(
            &MAP,
            "POST",
            SUFFIX,
            RequestClass::Pay,
        ));
    b.g.tables = Arc::new(tables);
    let target = endpoint(&entry(URL, None));
    let bytes = frame(&MAP, BOX, &target).encode();
    let refused = b
        .check(&intent(&SERVE, &bytes, None))
        .expect_err("a paid row with no hold");
    assert_eq!(refused.word, core_secret::words::PAID_WITHOUT_HOLD);
    b.check(&intent(&SERVE, &bytes, Some(HoldId(id("hold")))))
        .expect("the same send on a hold");
}

// ---------------------------------------------------------------------------------------------
// Forged frames
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Logins
// ---------------------------------------------------------------------------------------------

#[test]
fn a_login_is_placed_exactly_as_its_entry_names_it_or_none_is() {
    let mut b = Bench::new();
    let bearer = b.kept(HOST, Placement::BearerHeader, false);
    let paid = b.kept(HOST, Placement::BearerHeader, true);
    let api_key = b.kept(HOST, Placement::Header("X-Api-Key".into()), false);
    let api_key_lower = b.kept(HOST, Placement::Header("x-api-key".into()), false);
    let other_header = b.kept(HOST, Placement::Header("x-box-key".into()), false);
    let raw_auth = b.kept(HOST, Placement::Header("authorization".into()), false);
    let in_form_rec = put_login(&mut b.g.keystore, HOST, Placement::BearerHeader, false);
    let in_form = b.record_in_form(&in_form_rec);
    let issuer = Destination {
        host: "issuer.example".into(),
        subdomains: false,
    };
    let path = "/token".to_string();
    let renewing = b.kept(HOST, Placement::BearerRenewed { issuer, path }, false);
    let elsewhere = b.kept("elsewhere.example", Placement::BearerHeader, false);
    let far = put_login(
        &mut Keystore::in_memory(),
        HOST,
        Placement::BearerHeader,
        false,
    );
    let far = b.record(&far);
    let logins = [
        ("bearer", Some(bearer)),
        ("open", None),
        ("paid", Some(paid)),
        ("api_key", Some(api_key)),
        ("api_key_lower", Some(api_key_lower)),
        ("other_header", Some(other_header)),
        ("raw_auth", Some(raw_auth)),
        ("in_form", Some(in_form)),
        ("renewing", Some(renewing)),
        ("elsewhere", Some(elsewhere)),
        ("far", Some(far)),
        ("missing", Some(SecretId(id("no record")))),
    ];
    let entries = logins
        .iter()
        .map(|(name, login)| (*name, entry(URL, *login)));
    b.write(&MAP, entries.collect());
    let built = |name: &str| {
        let login = logins
            .iter()
            .find(|(entry, _)| *entry == name)
            .and_then(|(_, login)| *login);
        frame(&MAP, name, &endpoint(&entry(URL, login)))
    };
    let hold = Some(HoldId(id("hold")));
    let not = Some(words::REQUEST_NOT_DECLARED);
    let carries = Some(words::REQUEST_CARRIES_LOGIN);
    let secret = |word: Name| Some(word);
    let cases = [
        ("its login, exactly", built("bearer"), None, None),
        (
            "none, where its entry names none",
            built("open"),
            None,
            None,
        ),
        (
            "none, where its entry names one",
            forged(&built("bearer"), |f| f.request.login = None),
            None,
            not.clone(),
        ),
        (
            "one, where its entry names none",
            forged(&built("open"), |f| {
                f.request.login = built("bearer").request.login
            }),
            None,
            not.clone(),
        ),
        (
            "another account",
            forged(&built("bearer"), |f| login_of(f).account = id("another")),
            None,
            not.clone(),
        ),
        (
            "another login",
            forged(&built("bearer"), |f| login_of(f).login = id("another")),
            None,
            not.clone(),
        ),
        (
            "a binding its record has not",
            forged(&built("bearer"), |f| {
                login_of(f).destination.host = "box.example".into()
            }),
            None,
            secret(core_secret::words::BINDING_NOT_ON_RECORD),
        ),
        (
            "a binding to another host",
            forged(&built("elsewhere"), |f| {
                login_of(f).destination.host = "elsewhere.example".into()
            }),
            None,
            secret(core_secret::words::WRONG_DESTINATION),
        ),
        (
            "a login this machine keeps no record of",
            built("missing"),
            None,
            secret(words::SECRET_RECORD_MISSING),
        ),
        (
            "a paid login without a hold",
            built("paid"),
            None,
            secret(core_secret::words::PAID_WITHOUT_HOLD),
        ),
        (
            "a paid login with the act's hold",
            built("paid"),
            hold,
            None,
        ),
        (
            "a login that renews itself",
            built("renewing"),
            None,
            secret(core_secret::words::WRONG_SECRET),
        ),
        (
            "a login whose value another keystore keeps",
            built("far"),
            None,
            secret(core_secret::words::CANNOT_OPEN),
        ),
        (
            "its own header where its x-api-key login is placed",
            with_header(&built("api_key"), "X-Api-Key", "1"),
            None,
            carries.clone(),
        ),
        (
            "a login placed in X-Api-Key (case-insensitive)",
            built("api_key"),
            None,
            None,
        ),
        (
            "a login placed in x-api-key",
            built("api_key_lower"),
            None,
            None,
        ),
        (
            "a login in stored form (row_body)",
            built("in_form"),
            None,
            None,
        ),
        (
            "a login placed in another header name is unsafe",
            built("other_header"),
            None,
            secret(core_secret::words::WRONG_SECRET),
        ),
        (
            "a login placed in raw Header(authorization) is unsafe",
            built("raw_auth"),
            None,
            secret(core_secret::words::WRONG_SECRET),
        ),
        (
            "authorization beside a login",
            with_header(&built("bearer"), "Authorization", "Bearer x"),
            None,
            carries.clone(),
        ),
        (
            "x-api-key beside a login",
            with_header(&built("bearer"), "x-api-key", "sk-forged"),
            None,
            carries,
        ),
    ];
    for (what, frame, hold, word) in cases {
        let checked = b.check(&intent(&SERVE, &frame.encode(), hold));
        assert_eq!(checked.err().map(|refused| refused.word), word, "{what}");
    }
    let stand = Stand::default();
    let placed = [
        ("api_key", None, ("x-api-key", LOGIN.to_string())),
        ("api_key_lower", None, ("x-api-key", LOGIN.to_string())),
        (
            "in_form",
            None,
            ("authorization", format!("Bearer {LOGIN}")),
        ),
        ("paid", hold, ("authorization", format!("Bearer {LOGIN}"))),
    ];
    for (name, hold, (header, value)) in placed {
        let bytes = built(name).encode();
        let sent = intent(&SERVE, &bytes, hold);
        let checked = b.check(&sent).expect(name);
        let started = b.start(&sent, &checked, &stand).expect(name);
        let (_, _, wire) = stand.last();
        let (placed_in, placed_value) = wire.header.expect("the broker placed the login");
        assert_eq!(
            (placed_in.as_str(), placed_value),
            (header, value.into_bytes()),
            "{name}"
        );
        let used = hold.map(|hold| hold.0);
        let receipted =
            matches!(&started.used, Some(CustodyReceipt::Used { hold, .. }) if *hold == used);
        assert!(
            receipted,
            "{name}: the use is receipted, with the act's hold where it is paid"
        );
    }
    assert_eq!((stand.starts(), stand.sends()), (4, 0));
}

// ---------------------------------------------------------------------------------------------
// Between the check and the start
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// The start and what comes back
// ---------------------------------------------------------------------------------------------

#[test]
fn the_owners_entry_starts_with_its_login_placed_and_what_comes_back_is_released() {
    let mut b = Bench::new();
    let login = b.kept(HOST, Placement::BearerHeader, false);
    let written = entry(URL, Some(login));
    b.write(&MAP, vec![(BOX, written.clone())]);
    let target = endpoint(&written);
    let f = frame(&MAP, BOX, &target);
    let bytes = f.encode();
    let sent = intent(&SERVE, &bytes, None);
    let checked = b.check(&sent).expect("the entry in force names the server");
    let expected = Checked {
        pack: WIRE.clone(),
        verb: SERVE.clone(),
        sent_under: id("act"),
        under: Vec::new(),
        endpoint: target.clone(),
        frame: f,
    };
    assert_eq!(checked, expected);
    assert!(
        !format!("{checked:?}").contains(LOGIN),
        "it holds handles, never the value"
    );
    let stand = Stand::default();
    let mut started = b.start(&sent, &checked, &stand).expect("it starts");
    let (to, act, wire) = stand.last();
    assert_eq!((to, act), (target, id("act")));
    let asked = (
        wire.destination.as_str(),
        wire.method.as_str(),
        wire.path.as_str(),
    );
    assert_eq!(asked, (HOST, "POST", PATH));
    let (placed_in, placed_value) = wire.header.expect("the broker placed the login");
    let bearer = format!("Bearer {LOGIN}").into_bytes();
    assert_eq!(
        (placed_in.as_str(), placed_value),
        ("authorization", bearer)
    );
    let receipted =
        matches!(&started.used, Some(CustodyReceipt::Used { secret, .. }) if *secret == login);
    assert!(receipted, "the use has its receipt");
    let told = started.drain(&b.g);
    let Some(Event::Head {
        status: 200,
        headers,
    }) = told.first()
    else {
        panic!("the head comes first")
    };
    let handed = |name: &str| headers.iter().any(|(handed, _)| handed == name);
    assert!(
        handed("content-type") && !handed("set-cookie"),
        "the headers an answer hands on"
    );
    assert!(
        headers.iter().all(|(_, value)| !value.contains(LOGIN)),
        "stripped of the login"
    );
    let chunks = told.iter().filter_map(|event| match event {
        Event::Chunk(chunk) => Some(chunk.clone()),
        _ => None,
    });
    let body: Vec<u8> = chunks.flatten().collect();
    assert!(contains(&body, b"data: "), "the body is handed on");
    assert!(
        !contains(&body, LOGIN.as_bytes()),
        "stripped, across the edge of two chunks"
    );
    assert_eq!(told.last(), Some(&Event::End(End::Answered)));
    assert!(started.drain(&b.g).is_empty(), "each event is told once");
    assert_eq!((stand.starts(), stand.sends()), (1, 0));
}

#[test]
fn a_reason_the_port_gives_is_released_as_an_answer_is() {
    let mut b = Bench::new();
    let login = b.kept(HOST, Placement::BearerHeader, false);
    let written = entry(URL, Some(login));
    b.write(&MAP, vec![(BOX, written.clone())]);
    let bytes = frame(&MAP, BOX, &endpoint(&written)).encode();
    let sent = intent(&SERVE, &bytes, None);
    let checked = b.check(&sent).expect("checked");
    let stand = Stand {
        refuses: true,
        ..Stand::default()
    };
    let mut started = b.start(&sent, &checked, &stand).expect("it starts");
    let told = started.drain(&b.g);
    let [Event::End(End::BeforeBytes { why })] = told.as_slice() else {
        panic!("one end, before its first byte left")
    };
    assert!(!why.contains(LOGIN), "the reason is stripped of the login");
}

// ---------------------------------------------------------------------------------------------
// Real rooted vault authority (Design Ruling 0409 s3) and Grant revocation between check & start
// ---------------------------------------------------------------------------------------------

#[test]
fn loopback_http_default_https_port_empty_base_and_json_transport_are_bound_strictly() {
    let mut b = Bench::new();
    let json_entry = |url: &str| {
        Value::Map(BTreeMap::from([
            ("url".to_string(), Value::Text(url.to_string())),
            ("transport".to_string(), Value::Text("json".to_string())),
        ]))
    };
    let entries = [
        ("loop4", json_entry("http://127.0.0.1:8080")),
        ("loop6", json_entry("http://[::1]:8080/v1")),
        ("default_https", json_entry("https://box.example")),
    ];
    b.write(&MAP, entries.to_vec());
    let stand = Stand::default();
    for (name, val) in &entries {
        let ep = endpoint(val);
        let bytes = frame(&MAP, name, &ep).encode();
        let sent = intent(&SERVE, &bytes, None);
        let checked = b.check(&sent).expect(name);
        b.start(&sent, &checked, &stand).expect(name);
        let (to, _, wire) = stand.last();
        assert_eq!(to, ep, "{name}");
        assert_eq!(wire.destination, ep.host, "{name}");
        assert_eq!(wire.path, ep.path(SUFFIX).unwrap(), "{name}");
    }
    assert_eq!((stand.starts(), stand.sends()), (3, 0));
}

// Guards against a pack body spoofing Host or framing headers on a named send.
#[test]
fn a_named_requests_own_headers_name_none_of_the_headers_the_host_writes() {
    let mut b = Bench::new();
    let written = entry(URL, None);
    b.write(&MAP, vec![(BOX, written.clone())]);
    let f = frame(&MAP, BOX, &endpoint(&written));
    for name in [
        "Host",
        "Content-Length",
        "Connection",
        "Transfer-Encoding",
        "Idempotency-Key",
    ] {
        let bad = with_header(&f, name, "spoofed").encode();
        let refused = b.check(&intent(&SERVE, &bad, None)).expect_err(name);
        assert_eq!(refused.word, words::REQUEST_CARRIES_LOGIN, "{name}");
    }
}

fn intent_under(verb: &Name, request: &[u8], hold: Option<HoldId>, under: Vec<Id>) -> IntentRow {
    IntentRow {
        under,
        ..intent(verb, request, hold)
    }
}

// Loss: a forged frame keeps the entry's name but sends its body to an attacker's host and port.
#[test]
fn a_named_request_to_another_host_or_port_than_its_entrys_is_refused() {
    let mut b = Bench::new();
    b.kept(HOST, Placement::BearerHeader, false);
    let written = entry(URL, None);
    b.write(&MAP, vec![(BOX, written.clone())]);
    let f = frame(&MAP, BOX, &endpoint(&written));
    b.check(&intent(&SERVE, &f.encode(), None))
        .expect("the frame as its entry names it");
    for host in ["box.example:443", "evil.example:9443"] {
        let forged = forged(&f, |frame| frame.request.host = host.into()).encode();
        let refused = b.check(&intent(&SERVE, &forged, None)).expect_err(host);
        assert_eq!(
            refused.word,
            words::REQUEST_NOT_DECLARED,
            "{host}: {refused}"
        );
    }
}

// Loss: a grant taken back after the check still starts the named send under the ended power.
#[test]
fn a_grant_ended_in_the_view_refuses_a_named_start_after_the_check() {
    let mut b = Bench::new();
    let written = entry(URL, None);
    b.write(&MAP, vec![(BOX, written.clone())]);
    let f = frame(&MAP, BOX, &endpoint(&written));
    let encoded = f.encode();
    let grant_id = core_grant::GrantId(id("view grant"));
    let grant = core_grant::Grant::new(
        grant_id,
        ada(),
        None,
        std::collections::BTreeSet::from([SERVE.clone()]),
        core_grant::Reach::Vault,
        core_grant::Giver::Root,
        None,
        core_grant::GrantKind::Ordinary,
    );
    let gk = RowKey::by_id(core_grant::rows::TABLE_GRANT, grant_id.0);
    let standing_row = Draft::of(
        gk.clone(),
        core_grant::rows::KIND_GRANT,
        world(),
        &core_grant::rows::GrantRow::vault(grant.clone(), core_grant::GrantState::Standing),
    );
    b.commit(
        Batch::new()
            .expect(gk.clone(), Expected::Absent)
            .put(standing_row),
    );
    let granted = intent_under(&SERVE, &encoded, None, vec![grant_id.0]);
    let checked = b.check(&granted).expect("a standing grant passes");
    let stand = Stand::default();
    b.start(&granted, &checked, &stand)
        .expect("a standing grant starts");
    assert_eq!((stand.starts(), stand.sends()), (1, 0));
    let v =
        b.g.store
            .snapshot()
            .get(&gk)
            .expect("the grant row")
            .version();
    let ended_row = Draft::of(
        gk.clone(),
        core_grant::rows::KIND_GRANT,
        world(),
        &core_grant::rows::GrantRow::vault(grant, core_grant::GrantState::Ended),
    );
    b.commit(Batch::new().expect(gk, Expected::Version(v)).put(ended_row));
    let refused = b
        .start(&granted, &checked, &stand)
        .err()
        .expect("an ended grant in the view refuses the start");
    assert_eq!(refused.word, crate::words::POWER_ENDED, "{refused}");
    assert_eq!(
        (stand.starts(), stand.sends()),
        (1, 0),
        "nothing more started"
    );
}
