//! Tests of the broker's named send ([`check_named`], [`start_checked`]), over
//! `Store::open_in_memory()`, a Gate made by hand and a stand-in port ([`Stand`]). Who may write a
//! pack's `<pack>.servers` is judged when it is written (`core_setting::may_change`); here the
//! entry in force is honoured whoever wrote it under that rule, and checked again right before the
//! port starts its request. Every test counts what the port started: nothing, where a check
//! refused.

use super::*;
use crate::commit;
use crate::effect::{
    Carried, CarriedRow, IntentKey, IntentRow, IntentState, LoginUse, LookUp, SendOutcome,
    WireRequest,
};
use crate::folded::Folded;
use crate::types::{ActHeader, CallId, CommitPlan, Origin, Ports, ReceiptEnd, Times};
use crate::verbs::VerbTable;
use core_base::fingerprint::{Id, Purpose};
use core_checkin::classes;
use core_decls::grant::{Holder, HolderKind};
use core_line::HoldId;
use core_pack::Tables;
use core_pack_api::outside::named::{Quote, Transport, words as named_words};
use core_pack_api::{BodyForm, Declaration, EffectDecl, LookUpFrame, Undo, VerbDecl, Version};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, Draft, Expected};
use core_scope::route::Route;
use core_secret::broker::{Destination, Placement, RequestClass};
use core_secret::custody::{KIND_CUSTODY_RECORD, PutAsk, PutBy, take_back};
use core_secret::{Keystore, SecretId, SecretValue};
use core_setting::{Caller, CompareRule, KeyDecl, MayChange, OwnerGrant, PlaceKind, SetBy};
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
/// A pack whose map names a server by its default.
static PRESET_SERVE: Name = Name::new("preset.serve");
const PRESET: Name = Name::new("preset");
const PRESET_MAP: Name = Name::new("preset.servers");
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
    }
}

fn intent_under(verb: &Name, request: &[u8], hold: Option<HoldId>, under: Vec<Id>) -> IntentRow {
    IntentRow {
        under,
        ..intent(verb, request, hold)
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
fn an_entry_written_under_an_owners_grant_that_names_the_key_is_honoured() {
    let mut b = Bench::new();
    let mark = core_setting::mark_in_force(&b.g.store.snapshot(), &b.g.tables.keys, &MAP);
    assert_eq!(
        mark.expect("the mark reads"),
        SetBy::Risky,
        "the map is risky"
    );
    let grants = [OwnerGrant {
        grant: id("grant"),
        keys: vec![MAP],
    }];
    let member = Caller {
        is_owner: false,
        owner_grants: &grants,
    };
    let may = core_setting::may_change(&MAP, SetBy::Risky, &member);
    assert_eq!(
        may.expect("the Grant names the key"),
        MayChange::UnderOwnerGrant(id("grant"))
    );
    let written = entry(URL, None);
    b.write(&MAP, vec![(BOX, written.clone())]);
    let target = endpoint(&written);
    let bytes = frame(&MAP, BOX, &target).encode();
    let sent = intent(&SERVE, &bytes, None);
    let checked = b
        .check(&sent)
        .expect("its signer and the key's mark are not asked again");
    assert_eq!((&checked.pack, &checked.endpoint), (&WIRE, &target));
    let stand = Stand::default();
    b.start(&sent, &checked, &stand).expect("it starts");
    let (_, _, wire) = stand.last();
    assert_eq!(
        wire.header, None,
        "an entry that names no login has none placed"
    );
    assert_eq!((stand.starts(), stand.sends()), (1, 0));
}

#[test]
fn an_entry_written_after_the_owner_moved_the_mark_to_normal_is_honoured() {
    let mut b = Bench::new();
    let owner = Caller {
        is_owner: true,
        owner_grants: &[],
    };
    let (keys, normal) = (&b.g.tables.keys, SetBy::Normal);
    let moved = core_setting::move_mark(&b.g.store.snapshot(), keys, &MAP, normal, &owner);
    b.commit(moved.expect("the Owner moves the mark"));
    let mark = core_setting::mark_in_force(&b.g.store.snapshot(), &b.g.tables.keys, &MAP);
    let mark = mark.expect("the mark reads");
    assert_eq!(mark, SetBy::Normal);
    let member = Caller {
        is_owner: false,
        owner_grants: &[],
    };
    let may = core_setting::may_change(&MAP, mark, &member);
    assert_eq!(
        may.expect("the ordinary check decides"),
        MayChange::Ordinary
    );
    let written = entry(URL, None);
    b.write(&MAP, vec![(BOX, written.clone())]);
    let bytes = frame(&MAP, BOX, &endpoint(&written)).encode();
    let sent = intent(&SERVE, &bytes, None);
    let checked = b
        .check(&sent)
        .expect("an entry written under the normal mark is honoured");
    let stand = Stand::default();
    b.start(&sent, &checked, &stand).expect("it starts");
    assert_eq!((stand.starts(), stand.sends()), (1, 0));
}

#[test]
fn a_member_with_the_ordinary_right_alone_writes_no_server_and_no_default_names_one() {
    let mut b = Bench::new();
    let grants = [OwnerGrant {
        grant: id("another grant"),
        keys: vec![OTHER_MAP],
    }];
    let member = Caller {
        is_owner: false,
        owner_grants: &grants,
    };
    let may = core_setting::may_change(&MAP, SetBy::Risky, &member);
    let refused = may.expect_err("a Grant that names another key names none of this one");
    assert_eq!(refused.word, core_setting::words::RISKY_NEEDS_OWNER);
    // Nothing was written: the map's default, empty, is in force and names no server.
    let target = endpoint(&entry(URL, None));
    let bytes = frame(&MAP, BOX, &target).encode();
    let refused = b
        .check(&intent(&SERVE, &bytes, None))
        .expect_err("no entry stands");
    assert_eq!(refused.word, words::REQUEST_NOT_DECLARED);
    // A pack's preset names the server, read as every Setting is read: it is no entry of the vault.
    let (keys, vault) = (&b.g.tables.keys, ReadAt::vault());
    let preset = value_in_force(&b.g.store.snapshot(), keys, &PRESET_MAP, &vault);
    let preset = preset.expect("the preset reads");
    assert_eq!(preset.source, Source::Default);
    assert!(
        preset
            .value
            .as_map()
            .is_some_and(|map| map.contains_key(BOX))
    );
    let bytes = frame(&PRESET_MAP, BOX, &target).encode();
    let refused = b
        .check(&intent(&PRESET_SERVE, &bytes, None))
        .expect_err("a preset names none");
    assert_eq!(refused.word, words::REQUEST_NOT_DECLARED);
    // The same entry, once written in the vault's own map, names it.
    b.write(&PRESET_MAP, vec![(BOX, entry(URL, None))]);
    b.check(&intent(&PRESET_SERVE, &bytes, None))
        .expect("the vault's own entry");
}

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

// ---------------------------------------------------------------------------------------------
// Forged frames
// ---------------------------------------------------------------------------------------------

#[test]
fn forged_frames_are_refused_before_anything_starts() {
    let mut b = Bench::new();
    b.kept(HOST, Placement::BearerHeader, false);
    let written = entry(URL, None);
    let plain_http = entry("http://box.example/infer/v1", None);
    b.write(&MAP, vec![(BOX, written.clone()), ("plain", plain_http)]);
    let f = frame(&MAP, BOX, &endpoint(&written));
    let encoded = f.encode();
    let (not, plain) = (
        words::REQUEST_NOT_DECLARED,
        core_secret::words::PATH_NOT_PLAIN,
    );
    let carries = words::REQUEST_CARRIES_LOGIN;
    let look_up = LookUpFrame {
        method: "GET".to_string(),
        path: "/infer/v1/jobs".to_string(),
        ..LookUpFrame::default()
    };
    let cases = [
        (
            "a request's own bytes",
            f.request.encode(),
            named_words::FRAME,
        ),
        (
            "bytes of no form",
            b"POST /infer/v1/chat/completions".to_vec(),
            named_words::FRAME,
        ),
        (
            "a frame cut short",
            encoded[..encoded.len() - 1].to_vec(),
            named_words::FRAME,
        ),
        (
            "another pin",
            forged(&f, |f| f.digest = id("another pin")).encode(),
            not.clone(),
        ),
        (
            "another name",
            forged(&f, |f| f.name = "nobody".into()).encode(),
            not.clone(),
        ),
        (
            "an entry that does not read",
            forged(&f, |f| f.name = "plain".into()).encode(),
            named_words::SCHEME,
        ),
        (
            "another transport",
            forged(&f, |f| f.transport = Transport::Json).encode(),
            not.clone(),
        ),
        (
            "another pack's map",
            forged(&f, |f| f.key = OTHER_MAP).encode(),
            not.clone(),
        ),
        (
            "GET",
            forged(&f, |f| f.request.method = "GET".into()).encode(),
            not.clone(),
        ),
        (
            "a GET its pack declared",
            forged(&at(&f, "/infer/v1/models"), |f| {
                f.request.method = "GET".into()
            })
            .encode(),
            not.clone(),
        ),
        (
            "another port",
            forged(&f, |f| f.request.host = "box.example:443".into()).encode(),
            not.clone(),
        ),
        (
            "another host",
            forged(&f, |f| f.request.host = "evil.example:9443".into()).encode(),
            not.clone(),
        ),
        (
            "another base",
            at(&f, "/infer/v2/chat/completions").encode(),
            not.clone(),
        ),
        ("no base", at(&f, SUFFIX).encode(), not.clone()),
        (
            "a suffix its pack did not declare",
            at(&f, "/infer/v1/chat/completions/more").encode(),
            not.clone(),
        ),
        (
            "a redirect in the path",
            at(&f, "/infer/v1/chat/completions?next=https://evil.example").encode(),
            plain.clone(),
        ),
        (
            "an encoded segment",
            at(&f, "/infer/v1/chat/%2e%2e/completions").encode(),
            plain.clone(),
        ),
        (
            "a dot segment",
            at(&f, "/infer/v1/../v1/chat/completions").encode(),
            plain.clone(),
        ),
        (
            "another authority",
            at(&f, "//evil.example/infer/v1/chat/completions").encode(),
            plain.clone(),
        ),
        (
            "a backslash",
            at(&f, "/infer/v1\\chat/completions").encode(),
            plain.clone(),
        ),
        (
            "a query",
            forged(&f, |f| f.request.query.push(("next".into(), "evil".into()))).encode(),
            not.clone(),
        ),
        (
            "a look-up",
            forged(&f, |f| f.request.look_up = Some(look_up)).encode(),
            not.clone(),
        ),
        (
            "authorization",
            with_header(&f, "Authorization", "Bearer sk-forged").encode(),
            carries.clone(),
        ),
        (
            "x-api-key",
            with_header(&f, "X-Api-Key", "sk-forged").encode(),
            carries.clone(),
        ),
        (
            "a cookie",
            with_header(&f, "cookie", "session=1").encode(),
            carries.clone(),
        ),
        (
            "a line break",
            with_header(&f, "x-note", "a\r\nauthorization: Bearer x").encode(),
            carries.clone(),
        ),
        (
            "a name that is no token",
            with_header(&f, "x note", "a").encode(),
            carries.clone(),
        ),
        (
            "a kept value in the body",
            forged(&f, |f| f.request.body = LOGIN.into()).encode(),
            carries.clone(),
        ),
        (
            "a kept value in the server name",
            forged(&f, |f| f.name = LOGIN.into()).encode(),
            carries.clone(),
        ),
        (
            "a kept value in the quote",
            forged(&f, |f| f.quote.model = LOGIN.into()).encode(),
            carries,
        ),
    ];
    for (what, bytes, word) in cases {
        let refused = b.check(&intent(&SERVE, &bytes, None)).expect_err(what);
        assert_eq!(refused.word, word, "{what}");
    }
    // The route the act was judged on is checked as for every request that leaves.
    let served = CarriedRow {
        row: id("a private row"),
        place: world(),
        written: Moment(1),
        level: level::PRIVATE,
    };
    let bound = Place::whole_world(id("another world"));
    let route = Route::new(Name::new("route.provider"), bound, level::PUBLIC);
    let carried = Carried {
        route,
        rows: vec![served],
    };
    let sent = IntentRow {
        carried: Some(carried),
        ..intent(&SERVE, &encoded, None)
    };
    let refused = b
        .check(&sent)
        .expect_err("the route refuses the row it carries");
    assert_eq!(refused.word, core_scope::words::ROUTE_OUTSIDE);
    b.check(&intent(&SERVE, &encoded, None))
        .expect("the frame as it was built");
}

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

#[test]
fn a_change_between_the_check_and_the_start_starts_nothing() {
    type Change = fn(&mut Bench, SecretId);
    let not = words::REQUEST_NOT_DECLARED;
    let changes: [(&str, Change, Name); 7] = [
        (
            "the entry removed",
            |b, _| b.write(&MAP, vec![("spare", entry(URL, None))]),
            not.clone(),
        ),
        (
            "the entry replaced",
            |b, login| {
                b.write(
                    &MAP,
                    vec![(BOX, entry("https://box.example:9444/infer/v1", Some(login)))],
                )
            },
            not.clone(),
        ),
        (
            "its base replaced",
            |b, login| {
                b.write(
                    &MAP,
                    vec![(BOX, entry("https://box.example:9443/infer/v2", Some(login)))],
                )
            },
            not.clone(),
        ),
        (
            "its login replaced",
            |b, _| {
                let another = b.kept(HOST, Placement::BearerHeader, false);
                b.write(&MAP, vec![(BOX, entry(URL, Some(another)))]);
            },
            not.clone(),
        ),
        ("the map cleared", |b, _| b.clear(&MAP), not),
        (
            "the login taken back",
            |b, login| {
                b.change(login, |record| {
                    take_back(&record, &[], id("owner"))
                        .expect("taken back")
                        .record
                })
            },
            core_secret::words::NOT_KEPT,
        ),
        (
            "the login's binding taken back",
            |b, login| {
                b.change(login, |record| CustodyRecord {
                    bindings: Vec::new(),
                    ..record
                })
            },
            core_secret::words::BINDING_NOT_ON_RECORD,
        ),
    ];
    for (what, change, word) in changes {
        let mut b = Bench::new();
        let login = b.kept(HOST, Placement::BearerHeader, false);
        let written = entry(URL, Some(login));
        b.write(&MAP, vec![(BOX, written.clone())]);
        let bytes = frame(&MAP, BOX, &endpoint(&written)).encode();
        let sent = intent(&SERVE, &bytes, None);
        let checked = b.check(&sent).expect(what);
        change(&mut b, login);
        let stand = Stand::default();
        let refused = b.start(&sent, &checked, &stand).err().expect(what);
        assert_eq!(refused.word, word, "{what}");
        assert_eq!(
            (stand.starts(), stand.sends()),
            (0, 0),
            "{what}: nothing started"
        );
    }
}

#[test]
fn a_checked_target_starts_only_the_request_it_was_checked_for_through_a_port_that_starts_one() {
    let mut b = Bench::new();
    let written = entry(URL, None);
    b.write(&MAP, vec![(BOX, written.clone())]);
    let f = frame(&MAP, BOX, &endpoint(&written));
    let bytes = f.encode();
    let sent = intent(&SERVE, &bytes, None);
    let checked = b.check(&sent).expect("checked");
    let stand = Stand::default();
    // Rewritten as it stood, the entry is the same target.
    b.write(&MAP, vec![(BOX, written.clone())]);
    // Another request than the one checked: its body changed since.
    let other = forged(&f, |f| f.request.body = b"{}".to_vec()).encode();
    let refused = b
        .start(&intent(&SERVE, &other, None), &checked, &stand)
        .err();
    assert_eq!(
        refused.expect("another request").word,
        words::REQUEST_NOT_DECLARED
    );
    // A target changed by hand is not the entry in force.
    let mut moved = checked.clone();
    moved.endpoint.base = "/elsewhere".to_string();
    let refused = b.start(&sent, &moved, &stand).err();
    assert_eq!(
        refused.expect("another target").word,
        words::REQUEST_NOT_DECLARED
    );
    assert_eq!(stand.starts(), 0);
    // A port that fills no named start is closed: it starts nothing.
    let refused = b.start(&sent, &checked, &Closed).err();
    assert_eq!(
        refused.expect("closed").word,
        crate::words::NOT_AVAILABLE_HERE
    );
    b.start(&sent, &checked, &stand)
        .expect("the request it was checked for");
    assert_eq!((stand.starts(), stand.sends()), (1, 0));
}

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

struct InertBody;

impl core_pack_api::CompiledBody for InertBody {
    fn pin(&self) -> core_pack_api::Pin {
        pack(&WIRE, BTreeMap::new()).pin()
    }

    fn call(
        &self,
        _verb: &Name,
        _cx: &core_pack_api::ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn core_pack_api::CoreCalls,
    ) -> Result<core_pack_api::Answer, Refusal> {
        Ok(core_pack_api::Answer::default())
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &core_pack_api::ActContext,
        _view: &dyn View,
        _point: &core_pack_api::HookPoint,
    ) -> Result<Vec<core_pack_api::HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct RootedBench {
    gate: Gate,
    owner: core_secret::KeyHandle,
    _folder: tempfile::TempDir,
}

impl RootedBench {
    fn open() -> RootedBench {
        use crate::open::{OpenArgs, Start, StoreAt};
        let folder = tempfile::tempdir().expect("a temporary folder");
        let decl = pack(&WIRE, BTreeMap::new());
        let args = OpenArgs {
            store: StoreAt::Folder(folder.path().join("vault")),
            keystore: Keystore::open(&folder.path().join("keys")).expect("keystore opens"),
            compiled: vec![decl.clone()],
            bodies: vec![Arc::new(InertBody)],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".to_string(),
            times: Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            },
        };
        let gate = Gate::open(args).expect("rooted vault opens");
        let owner = gate.signing_key.expect("owner signing key");
        let mut b = RootedBench {
            gate,
            owner,
            _folder: folder,
        };
        let installed = b.call_raw(
            owner,
            "install wire",
            Name::new("pack.install"),
            decl.encode(),
            crate::open::vault_place(),
            1_100,
        );
        assert!(matches!(installed, crate::types::CallAnswer::Done { .. }));
        b.gate.tick(
            Times {
                recording: Moment(1_110),
                authority: Moment(1_110),
            },
            crate::tick::TickBudget::default(),
        );
        b
    }

    fn call<T: serde::Serialize>(
        &mut self,
        key: core_secret::KeyHandle,
        label: &str,
        verb: Name,
        args: &T,
        ms: u64,
    ) -> crate::types::CallAnswer {
        let bytes = postcard::to_allocvec(args).expect("args encode");
        self.call_raw(key, label, verb, bytes, crate::open::vault_place(), ms)
    }

    fn call_signing<T: serde::Serialize>(
        &mut self,
        key: core_secret::KeyHandle,
        label: &str,
        verb: Name,
        args: &T,
        ms: u64,
    ) -> crate::types::CallAnswer {
        let kept = self.gate.signing_key.replace(key);
        let answer = self.call(key, label, verb, args, ms);
        self.gate.signing_key = kept;
        answer
    }

    fn call_raw(
        &mut self,
        key: core_secret::KeyHandle,
        label: &str,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        ms: u64,
    ) -> crate::types::CallAnswer {
        use crate::types::CallReq;
        use core_pack_api::{ActInput, PlaceFrom};
        use core_people::Presented;
        let t = Times {
            recording: Moment(ms),
            authority: Moment(ms),
        };
        let call = CallId::of(&[label.as_bytes()]);
        let message = self.gate.challenge_for(call, t).message();
        let presented = Presented::Key {
            key: self.gate.keystore.public(&key).expect("caller key"),
            signature: self
                .gate
                .keystore
                .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                .expect("caller signs"),
        };
        let from_input = self
            .gate
            .tables
            .verbs
            .get(&verb)
            .is_some_and(|e| e.decl.place == PlaceFrom::Input);
        let input = ActInput {
            place: from_input.then_some(place),
            args,
            ..ActInput::default()
        }
        .encode();
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn member(&mut self, label: &str, ms: u64) -> (Holder, core_secret::KeyHandle) {
        use crate::core_body::part_b::people as pv;
        use crate::types::{CallAnswer, CallReq};
        use core_pack_api::ActInput;
        use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
        use core_people::{PersonKind, Presented};
        let me = self.owner;
        let invite = pv::InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 1_000_000,
            by_link: false,
            asks_account: false,
        };
        let CallAnswer::Done { output, .. } =
            self.call(me, &format!("inv {label}"), pv::INVITE, &invite, ms)
        else {
            panic!("invite applied")
        };
        let invited: pv::Invited = postcard::from_bytes(&output).expect("invited");
        let accept = pv::InvitationArgs {
            invitation: invited.invitation,
        };
        assert!(matches!(
            self.call(me, &format!("acc {label}"), pv::ACCEPT, &accept, ms + 1),
            CallAnswer::Done { .. }
        ));
        let key = self.gate.keystore.generate();
        let public = self.gate.keystore.public(&key).expect("public");
        let msg = possession_message(
            self.gate.folded.vault.vault(),
            invited.person,
            public,
            KeyClass::Device,
        );
        let possession = self
            .gate
            .keystore
            .sign(&key, PURPOSE_KEY_POSSESSION, &msg)
            .expect("signs");
        let enrol = pv::EnrolKeyArgs {
            person: invited.person,
            key: public,
            class: KeyClass::Device,
            possession: Some(possession),
        };
        let CallAnswer::Held { held, .. } =
            self.call(me, &format!("enrol {label}"), pv::ENROL_KEY, &enrol, ms + 2)
        else {
            panic!("enrolment held for owner confirm")
        };
        let t = Times {
            recording: Moment(ms + 2),
            authority: Moment(ms + 2),
        };
        let confirmed = crate::walk::bench::confirm_held(&mut self.gate, &held, t, |gate, a, t| {
            let call = CallId::of(&[format!("confirm {label}").as_bytes()]);
            let message = gate.challenge_for(call, t).message();
            let presented = Presented::Key {
                key: gate.keystore.public(&me).expect("owner key"),
                signature: gate
                    .keystore
                    .sign(&me, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                    .expect("owner signs"),
            };
            let input = ActInput {
                args: postcard::to_allocvec(a).expect("encodes"),
                ..ActInput::default()
            }
            .encode();
            gate.call(
                CallReq {
                    call,
                    verb: Name::new("checkin.answer"),
                    input,
                    presented,
                    for_whom: None,
                    place: crate::open::vault_place(),
                },
                t,
            )
        });
        assert!(confirmed.refused.is_empty(), "{:?}", confirmed.refused);
        (Holder::person(invited.person), key)
    }

    fn give(
        &mut self,
        label: &str,
        holder: Holder,
        role: Option<Name>,
        powers: &[Name],
        ms: u64,
    ) -> core_grant::GrantId {
        use crate::core_body::part_b::grant as gv;
        use crate::types::CallAnswer;
        use core_grant::fold::Give;
        use core_grant::{GrantKind, Reach};
        let give = Give {
            holder,
            role,
            powers: powers.iter().cloned().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        assert!(matches!(
            self.call(self.owner, label, gv::GIVE, &give, ms),
            CallAnswer::Done { .. }
        ));
        let want = powers.first().expect("at least one power");
        self.gate
            .folded
            .grant
            .standing_of(&holder)
            .into_iter()
            .find(|g| g.powers.contains(want))
            .expect("standing grant")
            .id
    }
}

#[test]
fn rooted_vault_honours_grant_and_normal_mark_writes_and_refuses_revoked_grant() {
    use crate::core_body::part_a::setting::{
        CLEAR, Change, MOVE_MARK, MarkMove, SET, Slot, SlotValue,
    };
    use crate::core_body::part_b::grant as gv;
    use crate::types::CallAnswer;
    use core_decls::grant::roles;
    use core_grant::fold::TakeBack;

    let mut b = RootedBench::open();
    let (lin, lin_key) = b.member("Lin", 2_000);
    let (mina, mina_key) = b.member("Mina", 2_100);
    b.give(
        "lin ordinary",
        lin,
        Some(roles::MEMBER),
        &[SET, CLEAR],
        2_200,
    );
    b.give(
        "mina ordinary",
        mina,
        Some(roles::MEMBER),
        &[SET, CLEAR],
        2_210,
    );
    let serve_grant = b.give("lin serve", lin, None, std::slice::from_ref(&SERVE), 2_220);

    let first_entry = entry(URL, None);
    let first_map = Value::Map(BTreeMap::from([(BOX.to_string(), first_entry.clone())]));
    let slot_value = SlotValue {
        key: MAP,
        place: SettingPlace::Vault,
        value: first_map,
    };

    // 1. Ordinary member without a key-specific Grant cannot write the risky key.
    let CallAnswer::Refused { refusal, .. } =
        b.call_signing(lin_key, "lin risky denied", SET, &slot_value, 2_300)
    else {
        panic!("ordinary member must be refused on risky key")
    };
    assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER);
    let first_target = endpoint(&first_entry);
    let first_bytes = frame(&MAP, BOX, &first_target).encode();
    let first_sent = intent_under(&SERVE, &first_bytes, None, vec![serve_grant.0]);
    assert_eq!(
        check_named(&b.gate, &b.gate.store.snapshot(), &first_sent)
            .expect_err("no entry written")
            .word,
        words::REQUEST_NOT_DECLARED
    );

    // 2. Entry written & signed by Lin under a key-specific Owner Grant is honoured.
    let key_power = core_grant::judge::setting_key_power(&MAP).expect("setting key power");
    b.give("lin map grant", lin, None, &[key_power], 2_400);
    let CallAnswer::Done { output, .. } =
        b.call_signing(lin_key, "lin under grant", SET, &slot_value, 2_410)
    else {
        panic!("delegated grant write must succeed")
    };
    let change: Change = postcard::from_bytes(&output).expect("change");
    assert!(
        change.signed,
        "written as a signed act by Lin, not the Owner"
    );
    let checked = check_named(&b.gate, &b.gate.store.snapshot(), &first_sent)
        .expect("entry written under key-specific Owner Grant is honoured");
    let stand = Stand::default();
    start_checked(
        &b.gate,
        &b.gate.store.snapshot(),
        &first_sent,
        &checked,
        &stand,
    )
    .expect("delegated grant write starts cleanly");
    assert_eq!((stand.starts(), stand.sends()), (1, 0));

    // 3. Entry written & signed by Mina after Owner moves the key mark to Normal is honoured.
    let relax = MarkMove {
        key: MAP,
        to: SetBy::Normal,
    };
    assert!(matches!(
        b.call(b.owner, "owner relaxes mark", MOVE_MARK, &relax, 2_500),
        CallAnswer::Done { .. }
    ));
    let second_entry = entry("https://box.example:9444/infer/v2", None);
    let second_map = Value::Map(BTreeMap::from([(BOX.to_string(), second_entry.clone())]));
    let second_slot = SlotValue {
        key: MAP,
        place: SettingPlace::Vault,
        value: second_map,
    };
    let CallAnswer::Done { output, .. } =
        b.call_signing(mina_key, "mina normal mark", SET, &second_slot, 2_510)
    else {
        panic!("normal-mark member write must succeed")
    };
    let change: Change = postcard::from_bytes(&output).expect("change");
    assert!(
        change.signed,
        "written as a signed act by Mina under normal mark"
    );
    let second_target = endpoint(&second_entry);
    let second_bytes = frame(&MAP, BOX, &second_target).encode();
    let second_sent = intent_under(&SERVE, &second_bytes, None, vec![serve_grant.0]);
    let checked2 = check_named(&b.gate, &b.gate.store.snapshot(), &second_sent)
        .expect("entry written under normal mark is honoured");
    start_checked(
        &b.gate,
        &b.gate.store.snapshot(),
        &second_sent,
        &checked2,
        &stand,
    )
    .expect("normal-mark write starts cleanly");
    assert_eq!((stand.starts(), stand.sends()), (2, 0));

    // 4. Grant taken back between check_named and start_checked refuses launch.
    let take_back_args = TakeBack { grant: serve_grant };
    assert!(matches!(
        b.call(
            b.owner,
            "revoke serve grant",
            gv::TAKE_BACK,
            &take_back_args,
            2_600
        ),
        CallAnswer::Done { .. }
    ));
    let refused = start_checked(
        &b.gate,
        &b.gate.store.snapshot(),
        &second_sent,
        &checked2,
        &stand,
    )
    .err()
    .expect("revoked grant refuses start");
    assert_eq!(refused.word, crate::words::POWER_ENDED);
    assert_eq!((stand.starts(), stand.sends()), (2, 0));

    // 5. Map cleared between check_named and start_checked refuses launch.
    let owner_sent = intent(&SERVE, &second_bytes, None);
    let checked_owner = check_named(&b.gate, &b.gate.store.snapshot(), &owner_sent)
        .expect("owner act checks before clear");
    let clear_args = Slot {
        key: MAP,
        place: SettingPlace::Vault,
    };
    assert!(matches!(
        b.call(b.owner, "clear map", CLEAR, &clear_args, 2_700),
        CallAnswer::Done { .. }
    ));
    let refused = start_checked(
        &b.gate,
        &b.gate.store.snapshot(),
        &owner_sent,
        &checked_owner,
        &stand,
    )
    .err()
    .expect("cleared map refuses start");
    assert_eq!(refused.word, words::REQUEST_NOT_DECLARED);
    assert_eq!((stand.starts(), stand.sends()), (2, 0));
}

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

#[test]
fn host_headers_read_verbs_lookups_conflicts_and_unsafe_placements_are_refused() {
    let mut b = Bench::new();
    let written = entry(URL, None);
    b.write(&MAP, vec![(BOX, written.clone()), ("", written.clone())]);
    let f = frame(&MAP, BOX, &endpoint(&written));
    let encoded = f.encode();

    for name in [
        "Host",
        "Content-Length",
        "Transfer-Encoding",
        "Connection",
        "Idempotency-Key",
        "X-Auth-Token",
        "X-Access-Token",
    ] {
        let bad = with_header(&f, name, "spoofed").encode();
        let refused = b.check(&intent(&SERVE, &bad, None)).expect_err(name);
        assert_eq!(refused.word, words::REQUEST_CARRIES_LOGIN, "{name}");
    }

    // Read-only verb of the same pack cannot send a named POST request.
    let describe = Name::new("wire.describe");
    let refused = b
        .check(&intent(&describe, &encoded, None))
        .expect_err("read verb refused");
    assert_eq!(refused.word, words::REQUEST_NOT_DECLARED);

    // A grant ended in view (TABLE_GRANT) between check_named and start_checked refuses launch.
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
    let granted_intent = intent_under(&SERVE, &encoded, None, vec![grant_id.0]);
    let checked_grant = b.check(&granted_intent).expect("standing grant passes");
    let v = b.g.store.snapshot().get(&gk).expect("grant row").version();
    let ended_row = Draft::of(
        gk.clone(),
        core_grant::rows::KIND_GRANT,
        world(),
        &core_grant::rows::GrantRow::vault(grant, core_grant::GrantState::Ended),
    );
    b.commit(Batch::new().expect(gk, Expected::Version(v)).put(ended_row));
    let stand_grant = Stand::default();
    assert_eq!(
        b.start(&granted_intent, &checked_grant, &stand_grant)
            .err()
            .expect("ended grant in view refuses start")
            .word,
        crate::words::POWER_ENDED
    );
    assert_eq!((stand_grant.starts(), stand_grant.sends()), (0, 0));

    // Empty server name is refused.
    let empty_name = forged(&f, |f| f.name = String::new()).encode();
    assert_eq!(
        b.check(&intent(&SERVE, &empty_name, None))
            .expect_err("empty name")
            .word,
        words::REQUEST_NOT_DECLARED
    );

    // Unsafe login placements are refused before launch: only BearerHeader and x-api-key are safe.
    let other_hdr = b.kept(HOST, Placement::Header("x-custom-auth".into()), false);
    let cookie_hdr = b.kept(HOST, Placement::Header("Cookie".into()), false);
    let api_key_alt = b.kept(HOST, Placement::Header("api-key".into()), false);
    let host_place = b.kept(HOST, Placement::Header("Host".into()), false);
    let bad_hdr_place = b.kept(HOST, Placement::Header("bad\r\nheader".into()), false);
    let issuer = Destination {
        host: "issuer.example".into(),
        subdomains: false,
    };
    let client_secret = b.kept(
        HOST,
        Placement::ClientSecret {
            issuer: issuer.clone(),
        },
        false,
    );
    let renewed_by_client = b.kept(
        HOST,
        Placement::BearerRenewedByClient {
            issuer,
            path: "/token".into(),
            client: core_secret::renewal::RenewalClient::Public { id: "c".into() },
        },
        false,
    );
    for (label, login) in [
        ("other header placement", other_hdr),
        ("cookie header placement", cookie_hdr),
        ("api-key header placement", api_key_alt),
        ("host placement", host_place),
        ("malformed header placement", bad_hdr_place),
        ("client secret placement", client_secret),
        ("renewed by client placement", renewed_by_client),
    ] {
        let e = entry(URL, Some(login));
        b.write(&MAP, vec![(BOX, e.clone())]);
        let bytes = frame(&MAP, BOX, &endpoint(&e)).encode();
        let refused = b.check(&intent(&SERVE, &bytes, None)).expect_err(label);
        assert_eq!(refused.word, core_secret::words::WRONG_SECRET, "{label}");
    }

    // A conflicted vault slot is refused even when its row holds a map.
    let conflict_row = core_setting::ValueRow {
        key: MAP,
        place: SettingPlace::Vault,
        value: core_setting::RowValue::Set(Value::Map(BTreeMap::from([(
            BOX.to_string(),
            written.clone(),
        )]))),
        standing: SlotStanding::Conflict,
    };
    let rk = core_setting::value_row_key(&MAP, &SettingPlace::Vault);
    let stored = b.g.store.snapshot().get(&rk).map(|r| r.version());
    let expected = stored.map_or(Expected::Absent, Expected::Version);
    let draft = Draft::in_form(
        rk.clone(),
        core_setting::KIND_VALUE,
        core_setting::store_place(&SettingPlace::Vault),
        &conflict_row,
    )
    .expect("conflict row encodes");
    b.commit(Batch::new().expect(rk, expected).put(draft));
    assert_eq!(
        b.check(&intent(&SERVE, &encoded, None))
            .expect_err("conflict refused")
            .word,
        words::REQUEST_NOT_DECLARED
    );
}

#[test]
fn legacy_broker_doors_refuse_a_named_frame_and_withheld_stream_ends_unknown() {
    let mut b = Bench::new();
    let login = b.kept(HOST, Placement::BearerHeader, false);
    let written = entry(URL, Some(login));
    b.write(&MAP, vec![(BOX, written.clone())]);
    let f = frame(&MAP, BOX, &endpoint(&written));
    let encoded = f.encode();
    let sent = intent(&SERVE, &encoded, None);

    // clean_request rejects a named frame with a spoofed identity or host header.
    let spoofed = with_header(&f, "Authorization", "Bearer fake-token").encode();
    assert_eq!(
        clean_request(&b.g, &spoofed)
            .expect_err("clean_request catches named auth header")
            .word,
        words::REQUEST_CARRIES_LOGIN
    );
    let spoofed_host = with_header(&f, "Host", "evil.example").encode();
    assert_eq!(
        clean_request(&b.g, &spoofed_host)
            .expect_err("clean_request catches named host header")
            .word,
        words::REQUEST_CARRIES_LOGIN
    );

    // Legacy preflight, send, send_beside and look_up refuse a named frame and never touch the port.
    let stand = Stand::default();
    let legacy = Leaving::of(&sent);
    assert_eq!(
        super::super::preflight(&b.g, &b.g.store.snapshot(), &legacy)
            .expect_err("legacy preflight refuses named frame")
            .word,
        words::REQUEST_NOT_DECLARED
    );
    assert_eq!(
        super::super::send(&b.g, &b.g.store.snapshot(), &legacy, &stand)
            .err()
            .expect("legacy send refuses named frame")
            .word,
        words::REQUEST_NOT_DECLARED
    );
    assert_eq!(
        super::super::send_beside(&b.g, &b.g.store.snapshot(), &legacy, &stand)
            .err()
            .expect("legacy send_beside refuses named frame")
            .word,
        words::REQUEST_NOT_DECLARED
    );
    assert_eq!(
        super::super::look_up(&b.g, &b.g.store.snapshot(), &legacy, &stand)
            .err()
            .expect("legacy look_up refuses named frame")
            .word,
        words::REQUEST_NOT_DECLARED
    );
    assert_eq!((stand.starts(), stand.sends()), (0, 0));

    // When StreamStrip / release withholds a body, Started hands no more bytes and ends Unknown.
    struct WithholdPort;
    impl OutsidePort for WithholdPort {
        fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
            SendOutcome::Unknown
        }
        fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
        fn start_named(
            &self,
            _endpoint: &Endpoint,
            _sent_under: Id,
            _wire_bytes: &[u8],
        ) -> Result<Box<dyn Job>, Refusal> {
            // Base64 of LOGIN wrapped with a line break: Secret's final check withholds the body.
            let body = b"ok c2stdHJpYWxm
YWtlLTAxMjM0NTY3ODlhYmNkZWZBQkNERUY="
                .to_vec();
            Ok(Box::new(Told(vec![
                Event::Head {
                    status: 200,
                    headers: vec![("content-type".into(), "text/event-stream".into())],
                },
                Event::Chunk(body),
                Event::End(End::Answered),
            ])))
        }
    }

    let checked = b.check(&sent).expect("checked");
    let mut started = b.start(&sent, &checked, &WithholdPort).expect("started");
    let events = started.drain(&b.g);
    assert_eq!(
        events.last(),
        Some(&Event::End(End::Unknown)),
        "a withheld answer ends Unknown"
    );
}
