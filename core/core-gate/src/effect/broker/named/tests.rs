use super::*;
use crate::Origin;
use crate::effect::tests::{
    commit_rows, contains, gate_with, header, id, person, place as world, streams::Stream, times,
};
use crate::effect::{LoginUse, LookUp, OutsideRequest, SendOutcome, WireRequest, journal};
use core_checkin::classes;
use core_line::HoldId;
use core_pack::Tables;
use core_pack_api::outside::named::Quote;
use core_pack_api::{BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, Expected, Want};
use core_secret::broker::Destination;
use core_secret::custody::{KIND_CUSTODY_RECORD, PutAsk, PutBy};
use core_secret::{Keystore, SecretId, SecretValue};
use core_setting::{CompareRule, KeyDecl, PlaceKind};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const WIRE: Name = Name::new("wire");
const SERVE: Name = Name::new("wire.serve");
const MAP: Name = Name::new("wire.servers");
const OTHER: Name = Name::new("other");
const OTHER_SERVE: Name = Name::new("other.serve");
const OTHER_MAP: Name = Name::new("other.servers");
const PRESET: Name = Name::new("preset");
const USE: Name = Name::new("secret.use");
const BOX: &str = "box";
const URL: &str = "https://box.example:9443/infer/v1";
const HOST: &str = "box.example:9443";
const SUFFIX: &str = "/chat/completions";
const PATH: &str = "/infer/v1/chat/completions";
const LOGIN: &str = "sk-trialfake-0123456789abcdefABCDEF";

fn account() -> Id {
    id("account")
}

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

struct Bench {
    g: Gate,
    at: u64,
}

impl Bench {
    fn new() -> Self {
        let mut g = gate_with(None, true);
        g.tables = Arc::new(tables());
        let defaults = core_setting::first_commit(&g.tables.keys);
        commit_rows(&mut g, defaults, 1);
        Self { g, at: 1 }
    }

    fn commit(&mut self, batch: Batch) {
        self.at += 1;
        commit_rows(&mut self.g, batch, self.at);
    }

    fn write<'a>(&mut self, key: &Name, entries: impl IntoIterator<Item = (&'a str, Value)>) {
        let map = entries
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        let set = core_setting::set(
            &self.g.store.snapshot(),
            &self.g.tables.keys,
            key,
            SettingPlace::Vault,
            Value::Map(map),
        )
        .unwrap();
        self.commit(set);
    }

    fn server(&mut self, login: Option<SecretId>) -> Frame {
        let slot = entry(URL, login);
        let f = frame(&MAP, BOX, &endpoint(&slot));
        self.write(&MAP, [(BOX, slot)]);
        f
    }

    fn kept(&mut self, host: &str, placement: Placement, paid: bool) -> SecretId {
        let record = put_login(&mut self.g.keystore, host, placement, paid);
        self.record(&record, false)
    }

    fn record(&mut self, record: &CustodyRecord, stored_form: bool) -> SecretId {
        let key = RowKey::by_id(TABLE_CUSTODY, record.id.0);
        let expected = self
            .g
            .store
            .snapshot()
            .get(&key)
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let draft = if stored_form {
            Draft::new(
                key.clone(),
                KIND_CUSTODY_RECORD,
                world(),
                core_secret::custody::row_body(record),
            )
        } else {
            Draft::of(key.clone(), KIND_CUSTODY_RECORD, world(), record)
        };
        self.commit(Batch::new().expect(key, expected).put(draft));
        record.id
    }

    // Inspect the real journal draft without persisting a duplicate obligation for each mutation.
    fn intent(&self, verb: Name, f: &Frame, hold: Option<HoldId>) -> IntentRow {
        let act = header("act", verb, Origin::Host);
        let mut send = OutsideRequest::new(Name::new("wire.provider"), f.encode());
        send.safe_to_repeat = Some(false);
        let batch = journal(&self.g.store.snapshot(), &act, &[send], hold, times(1)).unwrap();
        batch
            .wants
            .into_iter()
            .find_map(|w| match w {
                Want::Put(d) if d.key.table == crate::kinds::TABLE_INTENT => {
                    Some(core_rows::form::decode(&d.body).unwrap())
                }
                _ => None,
            })
            .expect("intent draft")
    }

    fn check(&self, row: &IntentRow) -> Result<Checked, Refusal> {
        check_named(&self.g, &self.g.store.snapshot(), row)
    }

    fn start(&self, row: &IntentRow, checked: &Checked, port: &Stand) -> Result<Started, Refusal> {
        start_checked(&self.g, &self.g.store.snapshot(), row, checked, port)
    }

    fn send(&self, f: &Frame, hold: Option<HoldId>, port: &Stand) -> Started {
        let row = self.intent(SERVE, f, hold);
        let checked = self.check(&row).unwrap();
        self.start(&row, &checked, port).unwrap()
    }

    #[track_caller]
    fn refused(&self, f: &Frame, word: Name) {
        let row = self.intent(SERVE, f, None);
        assert_eq!(self.check(&row).unwrap_err().word, word, "{}", f.name);
    }
}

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

fn endpoint(entry: &Value) -> Endpoint {
    Endpoint::parse(entry).expect("the entry reads")
}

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

fn forged(frame: &Frame, change: impl FnOnce(&mut Frame)) -> Frame {
    let mut forged = frame.clone();
    change(&mut forged);
    forged
}

fn with_header(frame: &Frame, name: &str, value: &str) -> Frame {
    let header = (name.to_string(), value.to_string());
    forged(frame, |f| f.request.headers.push(header))
}

fn login_of(frame: &mut Frame) -> &mut LoginUse {
    frame
        .request
        .login
        .as_mut()
        .expect("the request names a login")
}

#[derive(Default)]
struct Stand {
    starts: Mutex<Vec<(Endpoint, Id, WireRequest)>>,
    refuses: bool,
}

impl Stand {
    fn starts(&self) -> usize {
        self.starts.lock().unwrap().len()
    }
    fn last(&self) -> (Endpoint, Id, WireRequest) {
        self.starts.lock().unwrap().last().unwrap().clone()
    }
}

impl OutsidePort for Stand {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        panic!("named calls cannot use legacy send")
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
    fn start_named(&self, ep: &Endpoint, under: Id, bytes: &[u8]) -> Result<Box<dyn Job>, Refusal> {
        let wire = WireRequest::read(bytes).unwrap();
        let placed = wire
            .header
            .as_ref()
            .map_or("", |(_, v)| std::str::from_utf8(v).unwrap());
        let job = Stream::default();
        job.push(told(placed, self.refuses));
        self.starts.lock().unwrap().push((ep.clone(), under, wire));
        Ok(Box::new(job))
    }
}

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

#[test]
fn a_named_request_resolves_under_its_own_packs_map_by_its_own_packs_verb_alone() {
    let mut b = Bench::new();
    let written = entry(URL, None);
    let target = endpoint(&written);
    b.write(&OTHER_MAP, [(BOX, written)]);
    let f = frame(&OTHER_MAP, BOX, &target);
    for (verb, caller) in [
        (SERVE, None),
        (USE, None),
        (Name::new("nobody.serve"), None),
        (OTHER_SERVE, Some(WIRE)),
        (USE, Some(OTHER)),
    ] {
        let mut row = b.intent(verb, &f, None);
        row.called_by = caller;
        assert_eq!(b.check(&row).unwrap_err().word, words::REQUEST_NOT_DECLARED);
    }
    b.check(&b.intent(OTHER_SERVE, &f, None)).unwrap();
    let own = frame(&MAP, BOX, &target);
    b.refused(&own, words::REQUEST_NOT_DECLARED);
    let legacy = crate::effect::declared(
        &b.g.tables,
        &b.g.store.snapshot(),
        &OTHER_SERVE,
        &own.request,
    );
    assert_eq!(legacy.unwrap_err().word, words::REQUEST_NOT_DECLARED);
}

#[test]
fn a_default_map_names_no_server_for_a_named_send() {
    let mut b = Bench::new();
    let key = Name::new("preset.servers");
    let server = entry(URL, None);
    let frame = frame(&key, BOX, &endpoint(&server));
    let row = b.intent(Name::new("preset.serve"), &frame, None);
    assert_eq!(b.check(&row).unwrap_err().word, words::REQUEST_NOT_DECLARED);
    b.write(&key, [(BOX, server)]);
    b.check(&row).unwrap();
}

#[test]
fn a_paid_named_send_without_a_login_still_needs_a_hold_on_its_line() {
    let mut b = Bench::new();
    let f = b.server(None);
    Arc::make_mut(&mut b.g.tables)
        .requests
        .entry(WIRE)
        .or_default()
        .shapes
        .push(RequestShape::at_the_host_a_setting_names(
            &MAP,
            "POST",
            SUFFIX,
            RequestClass::Pay,
        ));
    b.refused(&f, core_secret::words::PAID_WITHOUT_HOLD);
    b.check(&b.intent(SERVE, &f, Some(HoldId(id("hold")))))
        .unwrap();
}

#[test]
fn a_login_is_placed_exactly_as_its_entry_names_it_or_none_is() {
    use Placement::{BearerHeader, BearerRenewed, Header};
    use core_secret::words::{
        BINDING_NOT_ON_RECORD, CANNOT_OPEN, PAID_WITHOUT_HOLD, WRONG_DESTINATION, WRONG_SECRET,
    };
    use words::{REQUEST_CARRIES_LOGIN, REQUEST_NOT_DECLARED, SECRET_RECORD_MISSING};
    let mut b = Bench::new();
    let stored = put_login(&mut b.g.keystore, HOST, BearerHeader, false);
    let far = put_login(&mut Keystore::in_memory(), HOST, BearerHeader, false);
    let issuer = Destination {
        host: "issuer.example".into(),
        subdomains: false,
    };
    let logins = BTreeMap::from([
        ("bearer", b.kept(HOST, BearerHeader, false)),
        ("paid", b.kept(HOST, BearerHeader, true)),
        ("api_key", b.kept(HOST, Header("X-Api-Key".into()), false)),
        (
            "api_key_lower",
            b.kept(HOST, Header("x-api-key".into()), false),
        ),
        (
            "other_header",
            b.kept(HOST, Header("x-box-key".into()), false),
        ),
        (
            "raw_auth",
            b.kept(HOST, Header("authorization".into()), false),
        ),
        ("in_form", b.record(&stored, true)),
        (
            "renewing",
            b.kept(
                HOST,
                BearerRenewed {
                    issuer,
                    path: "/token".into(),
                },
                false,
            ),
        ),
        (
            "elsewhere",
            b.kept("elsewhere.example", BearerHeader, false),
        ),
        ("far", b.record(&far, false)),
        ("missing", SecretId(id("no record"))),
    ]);
    let entries = logins
        .iter()
        .map(|(&name, &login)| (name, entry(URL, Some(login))));
    b.write(&MAP, entries.chain([("open", entry(URL, None))]));
    let built = |name: &str| {
        frame(
            &MAP,
            name,
            &endpoint(&entry(URL, logins.get(name).copied())),
        )
    };
    let bearer = built("bearer");
    let open = built("open");
    for f in [&bearer, &open] {
        b.check(&b.intent(SERVE, f, None)).unwrap();
    }
    for f in [
        forged(&bearer, |f| f.request.login = None),
        forged(&open, |f| f.request.login = bearer.request.login.clone()),
        forged(&bearer, |f| login_of(f).account = id("another")),
        forged(&bearer, |f| login_of(f).login = id("another")),
    ] {
        b.refused(&f, REQUEST_NOT_DECLARED);
    }
    let change_host =
        |f: &Frame, host: &str| forged(f, |f| login_of(f).destination.host = host.into());
    b.refused(&change_host(&bearer, "box.example"), BINDING_NOT_ON_RECORD);
    b.refused(
        &change_host(&built("elsewhere"), "elsewhere.example"),
        WRONG_DESTINATION,
    );
    for (name, error) in [
        ("missing", SECRET_RECORD_MISSING),
        ("paid", PAID_WITHOUT_HOLD),
        ("renewing", WRONG_SECRET),
        ("far", CANNOT_OPEN),
        ("other_header", WRONG_SECRET),
        ("raw_auth", WRONG_SECRET),
    ] {
        b.refused(&built(name), error);
    }
    for f in [
        with_header(&built("api_key"), "X-Api-Key", "1"),
        with_header(&bearer, "Authorization", "Bearer x"),
        with_header(&bearer, "x-api-key", "sk-forged"),
    ] {
        b.refused(&f, REQUEST_CARRIES_LOGIN);
    }
    let stand = Stand::default();
    let bearer = format!("Bearer {LOGIN}");
    for (name, hold, header, value) in [
        ("api_key", None, "x-api-key", LOGIN),
        ("api_key_lower", None, "x-api-key", LOGIN),
        ("in_form", None, "authorization", bearer.as_str()),
        (
            "paid",
            Some(HoldId(id("hold"))),
            "authorization",
            bearer.as_str(),
        ),
    ] {
        let started = b.send(&built(name), hold, &stand);
        let (_, _, wire) = stand.last();
        let (placed, bytes) = wire.header.unwrap();
        assert_eq!(
            (placed.as_str(), bytes.as_slice()),
            (header, value.as_bytes()),
            "{name}"
        );
        let Some(CustodyReceipt::Used { hold: charged, .. }) = &started.used else {
            panic!("{name} needs a receipt")
        };
        assert_eq!(*charged, hold.map(|h| h.0));
    }
    assert_eq!(stand.starts(), 4);
}

#[test]
fn the_owners_entry_starts_with_its_login_placed_and_what_comes_back_is_released() {
    let mut b = Bench::new();
    let login = b.kept(HOST, Placement::BearerHeader, false);
    let f = b.server(Some(login));
    let target = endpoint(&entry(URL, Some(login)));
    let sent = b.intent(SERVE, &f, None);
    let checked = b.check(&sent).unwrap();
    assert_eq!(
        checked,
        Checked {
            pack: WIRE,
            verb: SERVE,
            sent_under: id("act"),
            under: Vec::new(),
            endpoint: target.clone(),
            frame: f
        }
    );
    assert!(!format!("{checked:?}").contains(LOGIN));
    let stand = Stand::default();
    let mut started = b.start(&sent, &checked, &stand).unwrap();
    let (to, act, wire) = stand.last();
    assert_eq!((to, act), (target, id("act")));
    assert_eq!(
        (
            wire.destination.as_str(),
            wire.method.as_str(),
            wire.path.as_str()
        ),
        (HOST, "POST", PATH)
    );
    assert_eq!(
        wire.header,
        Some((
            "authorization".into(),
            format!("Bearer {LOGIN}").into_bytes()
        ))
    );
    assert!(matches!(&started.used,Some(CustodyReceipt::Used{secret,..}) if *secret==login));
    let told = started.drain(&b.g);
    let Some(Event::Head {
        status: 200,
        headers,
    }) = told.first()
    else {
        panic!("missing head")
    };
    assert!(headers.iter().any(|(key, _)| key == "content-type"));
    assert!(
        headers
            .iter()
            .all(|(key, value)| key != "set-cookie" && !value.contains(LOGIN))
    );
    let body: Vec<u8> = told
        .iter()
        .filter_map(|e| match e {
            Event::Chunk(data) => Some(data.as_slice()),
            _ => None,
        })
        .flatten()
        .copied()
        .collect();
    assert!(contains(&body, b"data: "));
    assert!(!contains(&body, LOGIN.as_bytes()));
    assert_eq!(told.last(), Some(&Event::End(End::Answered)));
    assert!(started.drain(&b.g).is_empty());
    assert_eq!(stand.starts(), 1);
}

#[test]
fn a_reason_the_port_gives_is_released_as_an_answer_is() {
    let mut b = Bench::new();
    let login = b.kept(HOST, Placement::BearerHeader, false);
    let f = b.server(Some(login));
    let stand = Stand {
        refuses: true,
        ..Stand::default()
    };
    let told = b.send(&f, None, &stand).drain(&b.g);
    let [Event::End(End::BeforeBytes { why })] = told.as_slice() else {
        panic!("expected a refusal before sending")
    };
    assert!(!why.contains(LOGIN));
}

#[test]
fn loopback_http_default_https_port_empty_base_and_json_transport_are_bound_strictly() {
    let mut b = Bench::new();
    let json = |url: &str| {
        Value::Map(BTreeMap::from([
            ("url".into(), Value::Text(url.into())),
            ("transport".into(), Value::Text("json".into())),
        ]))
    };
    let entries = [
        ("loop4", json("http://127.0.0.1:8080")),
        ("loop6", json("http://[::1]:8080/v1")),
        ("default_https", json("https://box.example")),
    ];
    b.write(&MAP, entries.clone());
    let stand = Stand::default();
    for (name, val) in entries {
        let ep = endpoint(&val);
        b.send(&frame(&MAP, name, &ep), None, &stand);
        let (to, _, wire) = stand.last();
        assert_eq!(to, ep);
        assert_eq!(wire.destination, ep.host);
        assert_eq!(wire.path, ep.path(SUFFIX).unwrap());
    }
    assert_eq!(stand.starts(), 3);
}

#[test]
fn a_named_requests_own_headers_name_none_of_the_headers_the_host_writes() {
    let mut b = Bench::new();
    let f = b.server(None);
    for name in [
        "Host",
        "Content-Length",
        "Connection",
        "Transfer-Encoding",
        "Idempotency-Key",
    ] {
        b.refused(
            &with_header(&f, name, "spoofed"),
            words::REQUEST_CARRIES_LOGIN,
        );
    }
}

#[test]
fn a_named_request_to_another_host_or_port_than_its_entrys_is_refused() {
    let mut b = Bench::new();
    b.kept(HOST, Placement::BearerHeader, false);
    let f = b.server(None);
    b.check(&b.intent(SERVE, &f, None)).unwrap();
    for host in ["box.example:443", "evil.example:9443"] {
        let wrong = forged(&f, |f| f.request.host = host.into());
        b.refused(&wrong, words::REQUEST_NOT_DECLARED);
    }
}

#[test]
fn a_grant_ended_in_the_view_refuses_a_named_start_after_the_check() {
    use core_grant::{Giver, Grant, GrantId, GrantKind, Reach, rows::KIND_GRANT};
    let mut b = Bench::new();
    let f = b.server(None);
    let grant_id = GrantId(id("view grant"));
    let grant = Grant::new(
        grant_id,
        person("ada"),
        None,
        [SERVE].into(),
        Reach::Vault,
        Giver::Root,
        None,
        GrantKind::Ordinary,
    );
    let key = RowKey::by_id(TABLE_GRANT, grant_id.0);
    let change = |expected, state| {
        let row = GrantRow::vault(grant.clone(), state);
        Batch::new().expect(key.clone(), expected).put(Draft::of(
            key.clone(),
            KIND_GRANT,
            world(),
            &row,
        ))
    };
    b.commit(change(Expected::Absent, GrantState::Standing));
    let mut sent = b.intent(SERVE, &f, None);
    sent.under.push(grant_id.0);
    let checked = b.check(&sent).unwrap();
    let stand = Stand::default();
    b.start(&sent, &checked, &stand).unwrap();
    assert_eq!(stand.starts(), 1);

    // Only the row changes. The previous folded authority still admits the grant.
    let version = b.g.store.snapshot().get(&key).unwrap().version();
    b.commit(change(Expected::Version(version), GrantState::Ended));
    let err = b.start(&sent, &checked, &stand).err().expect("ended grant");
    assert_eq!(err.word, crate::words::POWER_ENDED);
    assert_eq!(stand.starts(), 1);
}
