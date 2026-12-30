//! The broker's part of a named send (`core_pack_api::outside::named`): a named request is bound to
//! ONE entry of its own pack's vault map `<pack>.servers` and to the POST row its pack declared at
//! the host that map names. [`check_named`] checks it before anything is started;
//! [`start_checked`] checks it again, from the vault and folded authority as they stand, right
//! before the port starts it ([`OutsidePort::start_named`]).
//!
//! Who may write `<pack>.servers` is judged when it is written, by the ordinary rule of a risky
//! Setting (`core_setting::may_change`): the Owner, one acting under a Grant of the Owner's that
//! names the key, or, once the Owner moved the key's mark to normal, whoever the ordinary check of
//! Settings allows. Here the value in force is read as every Setting is read, and neither the
//! entry's signer nor the key's mark is asked again: an entry written under such a Grant, or after
//! the mark moved, is honoured. Only the vault's own settled row names a server: no default, preset
//! or pack does.
//!
//! The broker's own moves are reused and no table is widened: the route, `clean_request`, Secret's
//! admission and placement of the login under the one row that covers the request, the wire
//! request and its wipe, the answer's strip and the headers it hands on. Every refusal has a fixed
//! sentence: none repeats a host, a path, a name or a header a body wrote.

use super::{
    Leaving, asked_of, clean_request, handed, login_header_free, released, released_headers,
    route_check,
};
use crate::Gate;
use crate::effect::rows::IntentRow;
use crate::effect::{OutsidePort, words};
use crate::host::named::{End, Event, Job};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_grant::GrantState;
use core_grant::rows::{GrantRow, TABLE_GRANT, read_body as read_grant_body};
use core_pack_api::outside::named::{Endpoint, Frame};
use core_pack_api::{Access, FarAnswer, RequestFrame};
use core_rows::store::{RowKey, View};
use core_secret::CustodyRecord;
use core_secret::broker::{
    Binding, PlacedRequest, Placement, RequestClass, RequestShape, RequestTable, UseAsk, admit_use,
    place, plain_path,
};
use core_secret::custody::{CustodyReceipt, TABLE_CUSTODY, read_custody_record};
use core_setting::{ReadAt, SettingPlace, SlotStanding, Source, Value, value_in_force};

#[cfg(test)]
mod tests;

/// The last segment of a pack's own map of servers: `<pack>.servers`.
const SERVERS: &str = "servers";

/// The one method of a named request.
const POST: &str = "POST";

/// The one custom header a named send's login may be placed in beside `BearerHeader`.
const API_KEY_HEADER: &str = "x-api-key";

/// The headers that carry a login or say who asks. A named request's own headers name none of
/// them, whether its entry names a login or not: its login is its entry's, placed by the broker.
const IDENTITY_HEADERS: [&str; 8] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "x-api-key",
    "api-key",
    "x-goog-api-key",
    "x-auth-token",
    "x-access-token",
];

/// The wire headers the host writes itself: neither a named request's own headers nor a login's
/// placement may name any of them.
const HOST_HEADERS: [&str; 5] = [
    "host",
    "content-length",
    "connection",
    "transfer-encoding",
    "idempotency-key",
];

/// A login placed for a start, and the broker's receipt of its use.
type Placed = (PlacedRequest, CustodyReceipt);

/// A named request checked against the entry it names: what the driver hands [`start_checked`].
/// Scrubbed: it holds the request, the entry read strictly and the handles of its login, never a
/// kept value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The pack whose act sends, and whose own map names the server.
    pub pack: Name,
    /// The verb of `pack` whose act sends.
    pub verb: Name,
    /// The act id the send leaves under.
    pub sent_under: Id,
    /// The Grants the act runs under, verified standing.
    pub under: Vec<Id>,
    /// The entry the request names, read strictly.
    pub endpoint: Endpoint,
    /// The named request, as it was checked.
    pub frame: Frame,
}

/// A named send the port started ([`start_checked`]). Its job is drained through
/// [`Started::drain`] alone, so that every event is released as every answer is; the login placed
/// in it is wiped when this is dropped.
pub struct Started {
    pub(in crate::effect) permit: Option<crate::effect::SendPermit>,
    job: Box<dyn Job>,
    placed: Option<PlacedRequest>,
    /// Cumulative raw body bytes received so far, fed to `ReleasePrefix` across arbitrary chunk
    /// boundaries and wiped on drop / withhold.
    raw: Vec<u8>,
    /// Cumulative safe body bytes emitted so far; any rewrite of already-emitted bytes withholds.
    sent: Vec<u8>,
    /// Secret withheld the rest of the answer: no byte more is handed.
    withheld: bool,
    /// Last HTTP status observed on this named response head.
    pub(crate) last_status: Option<u16>,
    /// The broker's receipt of the use of the login, when the request names one.
    pub used: Option<CustodyReceipt>,
}

impl Drop for Started {
    fn drop(&mut self) {
        self.wipe_wire();
    }
}

/// Checks one named request before anything is started (`intent.request`: its named frame, and
/// nothing else). Its act's Grants stand, its verb is a write of its own pack, its route holds,
/// its bytes carry no login of their own and its headers none that says who asks or that the host
/// writes. It names an entry of its own pack's `<pack>.servers` in force at the vault, which
/// reads strictly and is the one it was built against (its pin); it goes to the entry's host and
/// port with the entry's transport, by POST under a row its pack declared at the host that map
/// names, at that row's suffix under the entry's base, with exactly the entry's login and
/// account, or with none where the entry names none. Secret admits the login as at every use (a
/// paid one needs the act's hold) under a safe placement (`BearerHeader` or `x-api-key`) and
/// places it; the placed value is wiped at once, so that a login with no kept value on this
/// machine fails here, before any start.
pub fn check_named(gate: &Gate, view: &dyn View, intent: &IntentRow) -> Result<Checked, Refusal> {
    verified(gate, view, intent).map(|(checked, _wiped)| checked)
}

/// Starts one checked named request through `port`, right before it leaves: everything
/// [`check_named`] checks is checked again from `view` and the Gate's folded authority as they
/// stand now, and must give the same target as `checked`; then the login is placed, and the wire
/// request is handed to [`OutsidePort::start_named`] and wiped. A refusal starts nothing: the
/// entry removed, replaced, its base replaced or the map cleared since the check, the act's Grant
/// ended, or the login taken back or its binding gone.
pub fn start_checked(
    gate: &Gate,
    view: &dyn View,
    intent: &IntentRow,
    checked: &Checked,
    port: &dyn OutsidePort,
) -> Result<Started, Refusal> {
    let frame = Frame::read(&intent.request)?;
    start_checked_frame(gate, view, intent, frame, checked, port)
}

/// Starts one already-decoded named [`Frame`] through `port` (used both by [`start_checked`] and
/// by pre-create HTTP fallback from an admitted duplex send).
pub(crate) fn start_checked_frame(
    gate: &Gate,
    view: &dyn View,
    intent: &IntentRow,
    frame: Frame,
    checked: &Checked,
    port: &dyn OutsidePort,
) -> Result<Started, Refusal> {
    let (again, placed) = verify_named_frame(gate, view, intent, frame)?;
    if again != *checked {
        return Err(not_declared(
            "the request, or the entry it names, is not the one that was checked",
        ));
    }
    let leaving = Leaving::of(intent);
    let (placed, used) = placed.unzip();
    let (endpoint, frame) = (again.endpoint, again.frame);
    super::check_port(port)?;
    let start = |wire: &[u8]| port.start_named(&endpoint, leaving.sent_under, wire);
    let job = handed(&leaving, Some(frame.request), placed.as_ref(), start)?;
    Ok(Started {
        permit: crate::effect::SendPermit::current(),
        job,
        placed,
        raw: Vec::new(),
        sent: Vec::new(),
        withheld: false,
        last_status: None,
        used,
    })
}

/// Builds and immediately wipes the [`WireRequest`] handed to [`OutsidePort::connect`].
pub(in crate::effect) fn wire_for_connect<T>(
    leaving: &Leaving,
    request: RequestFrame,
    placed: Option<&PlacedRequest>,
    ask: impl FnOnce(&[u8]) -> T,
) -> T {
    handed(leaving, Some(request), placed, ask)
}

/// True when `request` is either a valid named frame or a valid duplex frame.
#[inline(never)]
pub(crate) fn is_named_or_duplex(request: &[u8]) -> bool {
    Frame::read(request).is_ok() || core_pack_api::outside::duplex::Frame::read(request).is_ok()
}

/// Validates a tagged duplex frame out-of-line so recursive call frames stay small.
#[inline(never)]
pub(crate) fn validate_duplex_frame(request: &[u8]) -> Result<(), Refusal> {
    core_pack_api::outside::duplex::Frame::read(request).map(|_| ())
}

/// Refuses a named or duplex frame (including any malformed duplex-tagged bytes) on the legacy
/// send and preflight path: they leave through the named/duplex broker alone, never as opaque
/// bytes on `OutsidePort::send`.
pub(super) fn reject_named_on_legacy(request: &[u8]) -> Result<(), Refusal> {
    if core_pack_api::outside::duplex::Frame::has_tag(request) {
        return Err(not_declared(
            "a duplex request leaves through the duplex broker alone",
        ));
    }
    match Frame::read(request).is_ok() {
        true => Err(not_declared(
            "a named request leaves through the named broker alone",
        )),
        false => Ok(()),
    }
}

/// Extends [`clean_request`] to a named or duplex frame: malformed duplex descriptors are refused
/// strictly, own headers carry no login or host header, named/session fields hold no value the
/// keystore knows, and the inner request holds none.
#[inline(never)]
pub(super) fn clean_if_named(gate: &Gate, request: &[u8]) -> Result<(), Refusal> {
    let known = |bytes: &[u8]| super::known_in_gate(gate, bytes);
    let carries = || {
        Err(Refusal::new(
            words::REQUEST_CARRIES_LOGIN,
            "the request's bytes hold a value the keystore knows; a request names a kept login by its handle and the broker places it at the send",
        ))
    };
    if core_pack_api::outside::duplex::Frame::has_tag(request) {
        let duplex = core_pack_api::outside::duplex::Frame::read(request)?;
        own_headers(&duplex.named.request.headers)?;
        let meta = [
            duplex.named.name.as_bytes(),
            duplex.named.quote.model.as_bytes(),
            duplex.session.codec.as_str().as_bytes(),
            duplex.session.state.as_slice(),
        ];
        if meta.iter().copied().any(known) {
            return carries();
        }
        let mut joined = Vec::with_capacity(
            meta.iter().map(|m| m.len()).sum::<usize>() + duplex.named.request.body.len(),
        );
        for m in meta {
            joined.extend_from_slice(m);
        }
        joined.extend_from_slice(&duplex.named.request.body);
        let split_hit = known(&joined);
        joined.fill(0);
        std::hint::black_box(joined.as_mut_slice());
        if split_hit {
            return carries();
        }
        return clean_request(gate, &duplex.named.request.encode());
    }
    let Ok(frame) = Frame::read(request) else {
        return Ok(());
    };
    own_headers(&frame.request.headers)?;
    let meta = [frame.name.as_bytes(), frame.quote.model.as_bytes()];
    if meta.iter().copied().any(known) {
        return carries();
    }
    let mut joined =
        Vec::with_capacity(meta.iter().map(|m| m.len()).sum::<usize>() + frame.request.body.len());
    for m in meta {
        joined.extend_from_slice(m);
    }
    joined.extend_from_slice(&frame.request.body);
    let split_hit = known(&joined);
    joined.fill(0);
    std::hint::black_box(joined.as_mut_slice());
    if split_hit {
        return carries();
    }
    clean_request(gate, &frame.request.encode())
}

impl Started {
    /// What the port's job told since the last drain, released as every answer is: the head's
    /// headers stripped and held to those an answer hands on (`FarAnswer::handed`), each chunk of
    /// the body stripped as it passes, the port's own sentence released as an answer is. Where
    /// Secret withholds the answer, no byte more is handed and the send ends as one whose outcome
    /// nobody can tell: no whole answer reached the reader.
    pub(crate) fn placed(&self) -> Option<&PlacedRequest> {
        self.placed.as_ref()
    }

    pub(crate) fn had_error(&self) -> bool {
        self.withheld || self.last_status.is_some_and(|status| status >= 400)
    }

    fn wipe_wire(&mut self) {
        for buf in [&mut self.raw, &mut self.sent] {
            buf.fill(0);
            std::hint::black_box(buf.as_mut_slice());
            buf.clear();
        }
    }

    fn push_raw(&mut self, chunk: &[u8]) {
        if self.raw.capacity() - self.raw.len() < chunk.len() {
            let mut grown = Vec::with_capacity(
                (self.raw.len() + chunk.len()).max(self.raw.capacity().saturating_mul(2)),
            );
            grown.extend_from_slice(&self.raw);
            self.raw.fill(0);
            std::hint::black_box(self.raw.as_mut_slice());
            self.raw = grown;
        }
        self.raw.extend_from_slice(chunk);
    }

    fn feed_wire(&mut self, gate: &Gate, chunk: &[u8], end: bool) -> Vec<Event> {
        if self.withheld {
            return Vec::new();
        }
        self.push_raw(chunk);
        let mut prefix = gate.renewed.prefix(&gate.keystore, self.placed.as_ref());
        let Ok(mut safe) = prefix.feed(&self.raw) else {
            self.withheld = true;
            self.wipe_wire();
            return Vec::new();
        };
        if end {
            match prefix.finish() {
                Ok(tail) => safe.extend_from_slice(&tail),
                Err(_) => {
                    self.withheld = true;
                    self.wipe_wire();
                    return Vec::new();
                }
            }
        }
        if safe.starts_with(&self.sent) {
            let from = self.sent.len();
            let delta = safe[from..].to_vec();
            self.sent = safe;
            if end {
                self.wipe_wire();
            }
            if delta.is_empty() {
                Vec::new()
            } else {
                vec![Event::Chunk(delta)]
            }
        } else if !end && self.sent.starts_with(&safe) {
            Vec::new()
        } else {
            self.withheld = true;
            self.wipe_wire();
            Vec::new()
        }
    }

    pub fn drain(&mut self, gate: &Gate) -> Vec<Event> {
        let told = self.job.drain();
        if self.permit.as_ref().is_some_and(|p| !p.authority_valid()) {
            return vec![Event::End(End::Unknown)];
        }
        told.into_iter()
            .flat_map(|event| self.released(gate, event))
            .collect()
    }

    fn released(&mut self, gate: &Gate, event: Event) -> Vec<Event> {
        match event {
            Event::Head { .. } if self.withheld => Vec::new(),
            Event::Head { status, headers } => {
                self.last_status = Some(status);
                let head = FarAnswer {
                    status,
                    headers,
                    ..FarAnswer::default()
                };
                let headers = released_headers(gate, self.placed.as_ref(), &head);
                vec![Event::Head { status, headers }]
            }
            Event::Chunk(chunk) => self.feed_wire(gate, &chunk, false),
            Event::End(end) => {
                let mut events = if matches!(end, End::Answered) {
                    self.feed_wire(gate, &[], true)
                } else {
                    self.wipe_wire();
                    Vec::new()
                };
                events.push(Event::End(self.ended(gate, end)));
                events
            }
        }
    }

    /// How the send ended, as it may be told.
    fn ended(&self, gate: &Gate, end: End) -> End {
        match end {
            _ if self.withheld => End::Unknown,
            End::BeforeBytes { why } => {
                let said = released(gate, self.placed.as_ref(), why.as_bytes()).ok();
                let said = said.and_then(|bytes| String::from_utf8(bytes).ok());
                let unsaid = "the port's reason is not said: it would carry a kept value";
                End::BeforeBytes {
                    why: said.unwrap_or_else(|| unsaid.to_string()),
                }
            }
            end => end,
        }
    }
}

/// The checks of [`check_named`], in their order, with the login placed for a start.
fn verified(
    gate: &Gate,
    view: &dyn View,
    intent: &IntentRow,
) -> Result<(Checked, Option<Placed>), Refusal> {
    let frame = Frame::read(&intent.request)?;
    verify_named_frame(gate, view, intent, frame)
}

/// Shared broker verification for both plain named sends and duplex sessions: Grants, pack
/// ownership, route, clean_request, `<pack>.servers` lookup & digest/host/transport/login/path
/// binding, declared POST row, and Secret admission & placement.
pub(crate) fn verify_named_frame(
    gate: &Gate,
    view: &dyn View,
    intent: &IntentRow,
    frame: Frame,
) -> Result<(Checked, Option<Placed>), Refusal> {
    let leaving = Leaving::of(intent);
    grants_stand(gate, view, &intent.under)?;
    let pack = sending_pack(gate, &leaving)?;
    route_check(&leaving)?;
    // Checks full frame bytes for kept values, its own headers, and the inner request.
    clean_request(gate, leaving.request)?;
    let (endpoint, row) = target(gate, view, &pack, &frame)?;
    let placed = login_placed(gate, view, &leaving, &frame.request, row)?;
    let checked = Checked {
        pack,
        verb: leaving.verb.clone(),
        sent_under: leaving.sent_under,
        under: intent.under.clone(),
        endpoint,
        frame,
    };
    Ok((checked, placed))
}

/// Every Grant the act runs under still stands, both in the Gate's folded authority and in `view`.
fn grants_stand(gate: &Gate, view: &dyn View, under: &[Id]) -> Result<(), Refusal> {
    crate::commit::power_still_stands(&gate.folded, under)?;
    match under.iter().any(|id| grant_ended_in_view(view, *id)) {
        true => Err(Refusal::new(
            crate::words::POWER_ENDED,
            "a Grant the act runs under has ended",
        )),
        false => Ok(()),
    }
}

fn grant_ended_in_view(view: &dyn View, id: Id) -> bool {
    let key = RowKey::by_id(TABLE_GRANT, id);
    let row = view
        .get(&key)
        .and_then(|row| read_grant_body::<GrantRow>(&row));
    matches!(
        row,
        Some(
            GrantRow::Vault {
                state: GrantState::Ended,
                ..
            } | GrantRow::OwnData {
                state: GrantState::Ended,
                ..
            } | GrantRow::LegacyOpening(core_grant::LegacyOpeningGrant {
                state: GrantState::Ended,
                ..
            })
        )
    )
}

/// The pack whose act sends: the owner of the write verb, never the core (no verb of the core's
/// own, `secret.use` among them, reaches a server a map names), never other than the pack that
/// called.
fn sending_pack(gate: &Gate, leaving: &Leaving) -> Result<Name, Refusal> {
    let writes = gate
        .tables
        .verbs
        .get(leaving.verb)
        .is_some_and(|entry| matches!(entry.decl.access, Access::Write { .. }));
    let owner = gate.tables.verbs.owner_of(leaving.verb);
    let pack = owner.filter(|pack| writes && **pack != core_pack::CORE);
    let pack = pack.filter(|pack| leaving.called_by.is_none_or(|caller| caller == *pack));
    pack.cloned()
        .ok_or_else(|| not_declared("a named request is sent by a write verb of its own pack"))
}

/// The entry the request names, resolved strictly under its own pack's map at the vault (the key
/// `<pack>.servers` that pack declared), and the row of its pack's table that covers it.
fn target(
    gate: &Gate,
    view: &dyn View,
    pack: &Name,
    frame: &Frame,
) -> Result<(Endpoint, RequestShape), Refusal> {
    let own = Name::parse(&format!("{pack}.{SERVERS}")).ok();
    let declared = |key: &Name| *key == frame.key && gate.tables.keys.owner_of(key) == Some(pack);
    let key = own.filter(declared).ok_or_else(|| {
        not_declared("the request names a map that is not its own pack's map of servers")
    })?;
    if !plain_path(&frame.request.path) || frame.request.path.contains('?') {
        let why = "a named request's path is plain: no escape, query, dot or empty segment";
        return Err(Refusal::new(core_secret::words::PATH_NOT_PLAIN, why));
    }
    let endpoint = Endpoint::parse(&entry_in_force(gate, view, &key, &frame.name)?)?;
    verify(&endpoint, frame)?;
    let row = declared_row(gate, pack, &key, &endpoint, &frame.request)?;
    Ok((endpoint, row))
}

/// The entry `name` of the map `key` in force at the vault, read as every Setting is read: who
/// may write the key was judged when it was written, so neither the entry's signer nor the key's
/// mark is asked again. Only the vault's own non-conflicting row counts: no default, preset or
/// pack names a server.
fn entry_in_force(gate: &Gate, view: &dyn View, key: &Name, name: &str) -> Result<Value, Refusal> {
    let in_force = value_in_force(view, &gate.tables.keys, key, &ReadAt::vault())?;
    let standing = matches!(
        in_force.standing,
        SlotStanding::Settled | SlotStanding::Pending | SlotStanding::Held
    );
    let written =
        !name.is_empty() && in_force.source == Source::Row(SettingPlace::Vault) && standing;
    let map = in_force.value.as_map().filter(|_| written);
    map.and_then(|map| map.get(name)).cloned().ok_or_else(|| {
        not_declared("no entry of that name stands in the vault's own map of its pack's servers")
    })
}

/// The request is the one its entry names: built against this entry (its pin), read with its
/// transport, sent to its host and port, with exactly its login and account or none where it
/// names none, and with no query and no look-up of its own.
fn verify(endpoint: &Endpoint, frame: &Frame) -> Result<(), Refusal> {
    let request = &frame.request;
    let login = request
        .login
        .as_ref()
        .map(|login| (login.login, login.account));
    let held = [
        (
            frame.digest == endpoint.digest,
            "the entry is not the one the request was built against",
        ),
        (
            frame.transport == endpoint.transport,
            "the request reads another transport than its entry's",
        ),
        (
            request.host == endpoint.host,
            "the request goes to another host or port than its entry's",
        ),
        (
            login == endpoint.login.zip(endpoint.account),
            "the request's login or account is not its entry's",
        ),
        (
            request.query.is_empty() && request.look_up.is_none(),
            "a named request carries no query and no look-up",
        ),
    ];
    match held.into_iter().find(|(holds, _)| !holds) {
        Some((_, why)) => Err(not_declared(why)),
        None => Ok(()),
    }
}

/// The row of its pack's own table that covers a named request: a POST at the host the pack's map
/// names, whose suffix, under the entry's base, is the request's path. The suffix is the pack's
/// declaration, never the body's; the row is read here, and no table is widened. Where more than
/// one matching row is declared and one is `Pay`, the paid row wins.
fn declared_row(
    gate: &Gate,
    pack: &Name,
    key: &Name,
    endpoint: &Endpoint,
    request: &RequestFrame,
) -> Result<RequestShape, Refusal> {
    let table = crate::tables::requests_for_broker(&gate.tables, pack);
    let rows = table.into_iter().flat_map(|table| &table.shapes);
    let at_the_map = |row: &&RequestShape| row.setting_naming_the_host() == Some(key.as_str());
    let posted = |row: &&RequestShape| row.method == POST && request.method == POST;
    let suffix = |row: &&RequestShape| {
        let path = endpoint.path(&row.path);
        path.is_ok_and(|path| path == request.path)
    };
    let matching: Vec<&RequestShape> = rows
        .filter(at_the_map)
        .filter(posted)
        .filter(suffix)
        .collect();
    let paid = matching.iter().find(|row| row.class == RequestClass::Pay);
    paid.or_else(|| matching.first())
        .copied()
        .cloned()
        .ok_or_else(|| {
            not_declared("no POST row its pack declared at its map's host gives the request's path")
        })
}

/// Secret's admission of the login the request names, as at every use: its record as it stands
/// now, under a safe placement (`BearerHeader` or `x-api-key`), the binding of its account and
/// destination for the verb's purpose (the verb's own name, as for every use), under the one row
/// that covers this request (the declared row at the entry's host and path), with the act's hold
/// where the use is paid. Then the value is placed, and the header it is placed in is not one the
/// request's own headers name. `None`: the request names no login.
fn login_placed(
    gate: &Gate,
    view: &dyn View,
    leaving: &Leaving,
    request: &RequestFrame,
    row: RequestShape,
) -> Result<Option<Placed>, Refusal> {
    let Some(login) = &request.login else {
        return check_unpaid(row.class, leaving.hold.is_some()).map(|()| None);
    };
    let record = custody_record(view, login.login)?;
    safe_placement(&record.placement)?;
    let binding = Binding {
        account: login.account,
        destination: login.destination.clone(),
        purpose: leaving.verb.clone(),
    };
    let (host, path) = (request.host.clone(), request.path.clone());
    let table = RequestTable {
        shapes: vec![RequestShape { host, path, ..row }],
    };
    let ask = UseAsk {
        granted: Some(binding),
        request: asked_of(request),
        hold: leaving.hold.map(|hold| hold.0),
    };
    let admitted = admit_use(&record, ask, &table)?;
    let used = admitted.receipt.clone();
    let placed = place(&gate.keystore, &record, admitted)?;
    login_header_free(request, &placed)?;
    Ok(Some((placed, used)))
}

fn custody_record(view: &dyn View, login: Id) -> Result<CustodyRecord, Refusal> {
    let stored = view.get(&RowKey::by_id(TABLE_CUSTODY, login));
    let record = stored.and_then(|row| {
        read_custody_record(&row.body)
            .ok()
            .or_else(|| row.read::<CustodyRecord>())
    });
    record.ok_or_else(|| {
        let why = "the request names a login this machine keeps no record of";
        Refusal::new(words::SECRET_RECORD_MISSING, why)
    })
}

fn check_unpaid(class: RequestClass, has_hold: bool) -> Result<(), Refusal> {
    match class == RequestClass::Pay && !has_hold {
        true => Err(Refusal::new(
            core_secret::words::PAID_WITHOUT_HOLD,
            "a paid use needs a hold on its line",
        )),
        false => Ok(()),
    }
}

/// The only safe login placements of a named send: `BearerHeader`, and `Header` named `x-api-key`
/// (letter case ignored). Every other placement Secret makes is refused before launch.
fn safe_placement(placement: &Placement) -> Result<(), Refusal> {
    match placement {
        Placement::BearerHeader => Ok(()),
        Placement::Header(name) if name.eq_ignore_ascii_case(API_KEY_HEADER) => Ok(()),
        _ => Err(Refusal::new(
            core_secret::words::WRONG_SECRET,
            "a named send places a login only as BearerHeader or x-api-key",
        )),
    }
}

/// A named request's own headers: none says who asks, carries a login or names a header the host
/// writes, and each is one plain header on the wire: a name that is a token and a value with no
/// control character, so no line break that would add a header of its own.
pub(super) fn own_headers(headers: &[(String, String)]) -> Result<(), Refusal> {
    let identity = |name: &str| {
        IDENTITY_HEADERS
            .iter()
            .any(|one| name.eq_ignore_ascii_case(one))
    };
    let plain = |(name, value): &(String, String)| {
        is_token(name)
            && !identity(name)
            && !is_host_header(name)
            && !value.chars().any(char::is_control)
    };
    match headers.iter().all(plain) {
        true => Ok(()),
        false => Err(Refusal::new(
            words::REQUEST_CARRIES_LOGIN,
            "a named request's own header says who asks, carries a login or is no plain header",
        )),
    }
}

fn is_token(name: &str) -> bool {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte);
    !name.is_empty() && name.bytes().all(plain)
}

fn is_host_header(name: &str) -> bool {
    HOST_HEADERS
        .iter()
        .any(|one| name.eq_ignore_ascii_case(one))
}

/// The word of a named request that its pack's own map and table do not cover.
fn not_declared(why: &str) -> Refusal {
    Refusal::new(words::REQUEST_NOT_DECLARED, why)
}
