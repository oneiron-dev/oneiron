//! The broker's part of one send (DESIGN.md 4.3 item 10 and 3.16; step 2, seams 4 and 10; step 3,
//! 1.2 row "use"): the route is checked before the call leaves; a request that names a secret's
//! handle is admitted against the value's bindings and the verb's pack's table of requests (D10),
//! the value is placed into the request only at the send, and the far side's answer is stripped of
//! every secret value before it is written anywhere.
//!
//! Secret's own moves do the custody work (`broker::admit_use`, `broker::place`,
//! `PlacedRequest::strip_answer`, `Keystore::mask_known_values`); what is here is the Gate's part:
//! fetching the record and the table, the binding's purpose, the wire frame, the wipe.

use super::plain_read::PlainRead;
use super::rows::{Carried, IntentRow, RequestFrame, WireRequest};
use super::{LookUp, OutsidePort, SendOutcome, renewal, words};
use crate::Gate;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_pack_api::FarAnswer;
use core_scope::audience::Shown;
use core_secret::CustodyRecord;
use core_decls::secret::{RequestShape, RequestTable};
use core_secret::broker::{
    AdmittedUse, Binding, OutsideRequest as BrokerRequest, PlacedRequest, UseAsk,
    admit_uncovered_paid_read, admit_use,
};
use core_secret::custody::{CustodyReceipt, TABLE_CUSTODY};
use core_rows::store::{RowKey, View};

/// A named send (`core_pack_api::outside::named`): the request bound to one entry of its own pack's
/// `<pack>.servers`, checked, and checked again right before the port starts it.
pub mod named;

use super::{ReservationEnd, SendPermit};

/// The Run start and its incremented IntentRow are one commit. Covered named
/// attempts instead commit meter.started and consume the open marker together;
/// their tries must stay zero until settlement (meter::named::can_return).
pub(super) fn intent_permit(
    gate: &Gate,
    row: &super::IntentRow,
    times: crate::Times,
    within_ms: Option<u64>,
    running: Option<&core_run::TryRow>,
) -> Result<SendPermit, Refusal> {
    let view = gate.store.snapshot();
    let stored = super::rows::read_intent(&view, &row.key)?.ok_or_else(crate::meter::conflict)?;
    if stored.request_digest != super::request_digest(&row.port, &row.request)
        || stored.state != super::IntentState::IntentWritten
        || (stored.tries == 0
            && !gate
                .read_metered(row.key.sent_under(), times)?
                .is_some_and(|m| m.stage == crate::meter::Stage::Unknown))
    {
        return Err(crate::meter::conflict());
    }
    let epoch = super::check_sender(gate, &view, &stored)?;
    gate.send_permit(
        row.key.sent_under(),
        stored.tries.max(1),
        stored.request_digest,
        epoch,
        times,
        within_ms,
        running,
    )
}

pub(super) fn check_port(port: &dyn OutsidePort) -> Result<(), Refusal> {
    SendPermit::check_current(port)
}

pub(super) fn result(permit: &SendPermit, sent: Result<&Sent, &Refusal>) {
    permit.finish(match sent.map(|s| &s.outcome) {
        Err(_) | Ok(SendOutcome::Failed { .. }) => ReservationEnd::ProvedBeforeSend,
        Ok(SendOutcome::Sent { .. }) => ReservationEnd::Definitive,
        Ok(SendOutcome::Unknown) => ReservationEnd::StartedUnknown,
    });
}

/// What a send ended in, its answer stripped; and the broker's receipt of the use of a secret.
pub(super) struct Sent {
    pub outcome: SendOutcome,
    pub used: Option<CustodyReceipt>,
    /// Secret withheld the answer (`secret.answer_withheld`): `outcome` then carries the far side's status and no
    /// byte of its body. A read outside ends in this refusal; an effect is recorded by its status and the refusal
    /// is reported.
    pub withheld: Option<Refusal>,
}

/// What the broker reads of one request that leaves: an intent's (an effect outside), or a read outside's.
#[derive(Clone, Copy)]
pub(super) struct Leaving<'a> {
    pub verb: &'a Name,
    pub hold: Option<core_line::HoldId>,
    pub carried: Option<&'a Carried>,
    pub request: &'a [u8],
    /// The id the far side is sent and asked under, and the request's number within its act.
    pub sent_under: Id,
    pub number: u16,
    /// Whether the request may be sent once more: a read always; an effect by the word frozen on its intent
    /// (`None`: not frozen yet, so the declaration in force says).
    pub may_repeat: Option<bool>,
    /// True: `request` is the look-up's own request of an effect, not the effect's.
    pub is_look_up: bool,
    /// The pack whose act called the core's verb that made the request ([`IntentRow::called_by`]): its rows sort it.
    pub called_by: Option<&'a Name>,
    /// MW-1: the time an awaited send has left, worked out by the Gate at the send; the port gives the request up at it.
    pub within_ms: Option<u64>,
    /// Need WEB-N2: the request is a paid read (`super::paid`), which goes on its act's hold, or with none where no
    /// line covers it: its act's row of it stands before it leaves.
    pub paid_read: bool,
    /// G26: the request is a plain read of any host, as the read door let it through ([`super::plain_read`]).
    pub plain: Option<&'a PlainRead>,
    /// The moment a request that is paid for on a hold leaves at (an effect's, a paid read's), judged against the one
    /// book of its line; none where nothing paid leaves (a free read, a look-up, an answer that is only fetched).
    pub leaves_at: Option<core_rows::scope::Moment>,
}

impl<'a> Leaving<'a> {
    pub fn of(row: &'a IntentRow) -> Leaving<'a> {
        Leaving {
            verb: &row.verb,
            hold: row.hold,
            carried: row.carried.as_ref(),
            request: &row.request,
            sent_under: row.key.sent_under(),
            number: row.key.number,
            may_repeat: row.idempotent_outside,
            is_look_up: false,
            called_by: row.called_by.as_ref(),
            within_ms: None,
            paid_read: false,
            plain: None,
            leaves_at: None,
        }
    }
}

/// The checks that need no bytes, made before a try is made or claimed: the route (step 2, seam
/// 4) and the admission of the secret's use (SE-3: judged at each use).
pub(super) fn preflight(gate: &Gate, view: &dyn View, leaving: &Leaving) -> Result<(), Refusal> {
    named::reject_named_on_legacy(leaving.request)?;
    may_leave(gate, view, leaving)?;
    route_check(leaving)?;
    if let Some(frame) = RequestFrame::read(leaving.request) {
        admission(gate, view, leaving, &frame)?;
    }
    Ok(())
}

/// Scope's route check over what the act's view served, on the route it was judged on.
// TRIAL[gate-g7-3]: the header carries neither the rows served nor the route; `call` must hand them to `journal_with`, and no notion keeps the owner's choice of routes, so the check runs on the route frozen at the bind.
fn route_check(leaving: &Leaving) -> Result<(), Refusal> {
    let Some(carried) = leaving.carried else { return Ok(()) };
    let shown: Vec<Shown> = carried.rows.iter().map(|r| r.shown()).collect();
    carried.route.check_all(&shown)
}

/// Secret's admission of one use: the record as it stands now, the binding the request names, the
/// verb's pack's table of requests (D10), the act's hold for a paid use (LN-4). A paid read of an act that holds
/// nothing is one no line covers: it is admitted as that, and as nothing else (need WEB-N2, its row's money rule).
fn admission(gate: &Gate, view: &dyn View, leaving: &Leaving, frame: &RequestFrame) -> Result<Option<(CustodyRecord, AdmittedUse)>, Refusal> {
    // A plain read of any host was judged at the read door, against its floor and its pack's rows: it names no login.
    if leaving.plain.is_some() {
        return Ok(None);
    }
    match leaving.called_by {
        Some(pack) => declared_by(&gate.tables, view, Some(pack), leaving.verb, frame)?,
        None => declared(&gate.tables, view, leaving.verb, frame)?,
    }
    if !leaving.paid_read && leaving.hold.is_none() {
        let pack = leaving
            .called_by
            .or_else(|| gate.tables.verbs.owner_of(leaving.verb));
        let table = table_of_pack(&gate.tables, view, pack);
        let login = frame.login.as_ref().map(|l| &l.destination);
        if core_secret::broker::classify_for(&table, &asked_of(frame), login)
            == core_secret::broker::Classified::Listed(core_decls::secret::RequestClass::Pay)
        {
            return Err(Refusal::new(
                core_secret::words::PAID_WITHOUT_HOLD,
                "a paid use needs a hold on its line (LN-4)",
            ));
        }
    }
    let Some(login) = &frame.login else { return Ok(None) };
    // TRIAL[gate-g7-12]: "the purpose its verb declared": `VerbDecl` declares no purpose, so the verb's own name is the purpose of the binding the use is admitted under; Secret refuses a value that is not bound to it.
    let binding = Binding { account: login.account, destination: login.destination.clone(), purpose: leaving.verb.clone() };
    let record = view
        .get(&RowKey::by_id(TABLE_CUSTODY, login.login))
        .and_then(|r| r.read::<CustodyRecord>())
        .ok_or_else(|| Refusal::new(words::SECRET_RECORD_MISSING, "the request names a secret this machine keeps no record of"))?;
    // A nested use is admitted, its class (and so its pay) included, under the calling pack's table.
    let table = table_of_pack(&gate.tables, view, leaving.called_by.or_else(|| gate.tables.verbs.owner_of(leaving.verb)));
    let ask = UseAsk { granted: Some(binding), request: asked_of(frame), hold: leaving.hold.map(|h| h.0) };
    let uncovered = leaving.paid_read && leaving.hold.is_none();
    let admit = if uncovered { admit_uncovered_paid_read } else { admit_use };
    let admitted = admit(&record, ask, &table)?;
    Ok(Some((record, admitted)))
}

/// The table of request classes of the pack that owns `verb` (D10); empty when it declares none.
fn table_of(tables: &core_pack::Tables, view: &dyn View, verb: &Name) -> RequestTable {
    table_of_pack(tables, view, tables.verbs.owner_of(verb))
}

/// The table of request classes of `pack` (D10); empty for none or one that declares none. MW-1: a row at the host
/// a Setting names (`RequestShape::NAMED_BY_SETTING`) is read with that Setting's value at the vault in `view` as
/// its host, when the key is the pack's own and its value a text that is not empty; else it covers nothing.
/// G26: a row of any host (`RequestShape::ANY_HOST_UNDER`) is not among them: no effect, no login's use and no
/// look-up leaves under it, and the read door alone reads it ([`super::plain_read::at_the_door`]).
pub(super) fn table_of_pack(tables: &core_pack::Tables, view: &dyn View, pack: Option<&Name>) -> RequestTable {
    let Some(pack) = pack else { return RequestTable::default() };
    let mut table = crate::tables::requests_for_broker(tables, pack).cloned().unwrap_or_default();
    table.shapes.retain(|shape| !RequestShape::names_no_host(shape));
    let host_named = |key: &str| {
        let key = own_key(pack, key)?;
        crate::tables::value_at_vault(view, &tables.keys, &key)?.as_text().map(str::trim).filter(|host| !host.is_empty()).map(str::to_string)
    };
    table.shapes.retain_mut(|shape| match shape.setting_naming_the_host().map(str::to_string) {
        None => true,
        Some(key) => host_named(&key).map(|host| shape.host = host).is_some(),
    });
    table
}

/// The Setting a row of `pack` names, when its key is one of the pack's own.
pub(super) fn own_key(pack: &Name, key: &str) -> Option<Name> {
    let own = key.strip_prefix(pack.as_str()).is_some_and(|rest| rest.starts_with('.'));
    Name::parse(key).ok().filter(|_| own)
}

/// What a request in the contract's form asks of the far side, as the broker sorts it: the host, the method, the path.
pub(super) fn asked_of(frame: &RequestFrame) -> BrokerRequest {
    BrokerRequest { host: frame.host.clone(), method: frame.method.clone(), path: frame.path.clone() }
}

/// At the door of an effect outside, and again at each use (`admission`), for a PACK's request: it leaves only under
/// a row of the pack's own requests (host, method, path), with a kept login or without (the core audit's H6); a
/// request with a login leaves, besides, only to the destination its binding names (Secret's admission). A row at
/// the bound login's destination covers only a request that names a login and goes to its destination.
/// So a body cannot send what its view gave to a destination its pack did not declare, another pack's among them.
/// The path is plain, as Secret asks of a login's use, so that a row's pattern covers the path the far side reads.
/// A request through another pack's port is judged by the filler's rows: the fill runs as the filler's act.
/// Two requests are not held to the table, and no other:
/// - one of a verb of the core's own: the use of a kept login, held to the binding the Owner made;
/// - one that is not in the contract's form: it names no destination, and its wire request carries none (`wire_of`).
pub(crate) fn declared(tables: &core_pack::Tables, view: &dyn View, verb: &Name, frame: &RequestFrame) -> Result<(), Refusal> {
    match tables.verbs.owner_of(verb) {
        Some(pack) if *pack == core_pack::CORE => Ok(()),
        pack => declared_by(tables, view, pack, verb, frame),
    }
}

/// [`declared`], held to the table of `pack` (`None`: a pack not in force, whose table is empty). The core's own
/// `secret.use` called by a PACK's act (any depth) is held here to the CALLING pack's rows, as that pack's own
/// request would be: the core verb lends its hands, never a row the pack did not declare.
pub(crate) fn declared_by(tables: &core_pack::Tables, view: &dyn View, pack: Option<&Name>, verb: &Name, frame: &RequestFrame) -> Result<(), Refusal> {
    use core_secret::broker::{Classified, classify_for};
    let asked = asked_of(frame);
    // As Secret asks of a login's use: a path with an escape or a dot segment is one a row's pattern cannot sort.
    if !core_secret::broker::plain_path(&asked.path) {
        return Err(Refusal::new(core_secret::words::PATH_NOT_PLAIN, format!("{verb} asked for a path that is not plain (an escape, a dot segment, an empty segment or a fragment): the pack's table cannot sort it")));
    }
    let login = frame.login.as_ref().map(|l| &l.destination);
    match classify_for(&table_of_pack(tables, view, pack), &asked, login) {
        Classified::Listed(_) => Ok(()),
        Classified::Unlisted => Err(Refusal::new(words::REQUEST_NOT_DECLARED, format!("{verb} asked for {} {}{}{}, and no row of the declared requests of {} covers it: a request leaves only under a row of its own pack's table (`requests`: host, method, path), with a kept login or without; a host known only at run time is the row's `RequestShape::BOUND_LOGIN_DESTINATION`, or the host a Setting of the pack's names (`RequestShape::NAMED_BY_SETTING`)", asked.method, asked.host, asked.path, if login.is_some() { " under a kept login" } else { "" }, pack.map_or("a pack that is not in force".to_string(), |pack| format!("the pack {pack}"))))),
    }
}

/// At the read door: a request that travels as a read outside is one the pack's own table of request classes
/// sorts as a read, the same sorting the broker uses for a login's use (a row at the bound login's destination
/// sorts a read that names that login). The reach comes from the declared
/// operation, but the method and the path are the body's: a request of another class, or one no row of the table
/// covers, does not leave as a read (it would change the far side with no intent and no guard on a repeat).
pub(super) fn sorted_as_a_read(gate: &Gate, verb: &Name, request: &[u8]) -> Result<(), Refusal> {
    sorted(gate, verb, request, false).map(|_| ())
}

/// [`sorted_as_a_read`] at the door of an operation declared a read outside, which a PAID READ passes too (need
/// WEB-N2): a request the table sorts as `Pay`, as one search a provider charges for. `true`: the request is one, and
/// it leaves once for its act (`super::paid`). Only of a verb declared a write: a read keeps no answer for a repeat
/// and asks nobody, so it pays nothing. A look-up's own request is held to [`sorted_as_a_read`], and never pays.
pub(super) fn sorted_at_the_read_door(gate: &Gate, verb: &Name, request: &[u8]) -> Result<bool, Refusal> {
    let writes = gate.tables.verbs.get(verb).is_some_and(|entry| entry.decl.is_write());
    sorted(gate, verb, request, writes)
}

/// Whether the request is a paid read; refused when it is neither a read nor, where `may_pay`, a paid one.
fn sorted(gate: &Gate, verb: &Name, request: &[u8], may_pay: bool) -> Result<bool, Refusal> {
    use core_secret::broker::{Classified, RequestClass, classify_for};
    let not_a_read = |why: String| {
        let why = format!(
            "{why}; a request that changes the far side goes through an operation declared as an \
             effect outside, and a paid read is a write's"
        );
        Err(Refusal::new(words::READ_NOT_A_READ, why))
    };
    let Some(frame) = RequestFrame::read(request) else { return not_a_read("the request is not in the contract's form, so no row of the pack's table of request classes covers it".into()) };
    let asked = asked_of(&frame);
    match classify_for(&table_of(&gate.tables, &gate.store.snapshot(), verb), &asked, frame.login.as_ref().map(|l| &l.destination)) {
        Classified::Listed(RequestClass::Read) => Ok(false),
        Classified::Listed(RequestClass::Pay) if may_pay => Ok(true),
        Classified::Listed(class) => not_a_read(format!("the pack's table of request classes sorts {} {}{} as {class:?}, not as a read", asked.method, asked.host, asked.path)),
        Classified::Unlisted => not_a_read(format!("no row of the pack's table of request classes covers {} {}{}", asked.method, asked.host, asked.path)),
    }
}

/// The headers a bearer or proxy login is placed in: a request's own headers do not name them.
const LOGIN_HEADERS: [&str; 2] = ["authorization", "proxy-authorization"];

fn is_header_token(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// True when `bytes` holds any value the keystore or active short-lived renewal cache knows
/// (failing closed if Secret withholds the bytes).
pub(super) fn known_in_gate(gate: &Gate, bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    match gate.renewed.released(&gate.keystore, None, bytes) {
        Ok(mut out) => {
            let changed = out != bytes;
            wipe(&mut out);
            changed
        }
        Err(_) => true,
    }
}

/// At the door a body hands a request in, before it is journalled or sent: the request carries no login of its
/// own. Its own headers do not name the header a login is placed in, and none of its bytes is a value the keystore
/// or renewal cache knows: a login reaches a request by its handle (`LoginUse`), placed at send.
pub(crate) fn clean_request(gate: &Gate, request: &[u8]) -> Result<(), Refusal> {
    let carries = |what: &str| Err(Refusal::new(words::REQUEST_CARRIES_LOGIN, format!("{what}; a request names a kept login by its handle and the broker places it at the send")));
    let known = |bytes: &[u8]| known_in_gate(gate, bytes);
    let Some(frame) = RequestFrame::read(request) else {
        if known(request) {
            return carries("the request's bytes hold a value the keystore knows");
        }
        return named::clean_if_named(gate, request);
    };
    // The request's look-up is journalled and sent with it: its headers, query and path are held to the same rule.
    let asked = frame.look_up.as_ref();
    let (headers, query) = (frame.headers.iter().chain(asked.iter().flat_map(|l| &l.headers)), frame.query.iter().chain(asked.iter().flat_map(|l| &l.query)));
    for (name, value) in headers.clone() {
        if !is_header_token(name) || value.chars().any(char::is_control) {
            return carries("the request's own headers carry a non-token name or control byte");
        }
        if LOGIN_HEADERS.iter().any(|h| name.eq_ignore_ascii_case(h)) {
            return carries("the request's own headers name the header a login is placed in");
        }
    }
    let parts: Vec<&[u8]> = headers
        .clone()
        .chain(query.clone())
        .flat_map(|(name, value)| [name.as_bytes(), value.as_bytes()])
        .chain([
            frame.method.as_bytes(),
            frame.host.as_bytes(),
            frame.path.as_bytes(),
            frame.body.as_slice(),
            asked.map_or(&[][..], |l| l.method.as_bytes()),
            asked.map_or(&[][..], |l| l.path.as_bytes()),
        ])
        .collect();
    if parts.iter().copied().any(known) {
        return carries("the request's bytes hold a value the keystore knows");
    }
    // Check across concatenated fields so splitting a secret across adjacent fields is caught.
    let total: usize = parts.iter().map(|p| p.len()).sum();
    let mut joined = Vec::with_capacity(total);
    for p in &parts {
        joined.extend_from_slice(p);
    }
    let split_hit = known(&joined);
    wipe(&mut joined);
    if split_hit {
        return carries("the request's combined bytes hold a value the keystore knows");
    }
    // Also check concatenated values (headers, query, body) so splitting a secret across two
    // header or query values (separated by another field name in `parts`) is caught.
    if !frame.headers.is_empty()
        || !frame.query.is_empty()
        || asked.is_some_and(|l| !l.headers.is_empty() || !l.query.is_empty())
    {
        let val_parts: Vec<&[u8]> = headers
            .chain(query)
            .map(|(_, value)| value.as_bytes())
            .chain([frame.body.as_slice()])
            .collect();
        let val_total: usize = val_parts.iter().map(|p| p.len()).sum();
        let mut val_joined = Vec::with_capacity(val_total);
        for p in &val_parts {
            val_joined.extend_from_slice(p);
        }
        let val_hit = known(&val_joined);
        wipe(&mut val_joined);
        if val_hit {
            return carries("the request's combined bytes hold a value the keystore knows");
        }
    }
    Ok(())
}

/// The wire request of one request that leaves, for a send or for a look-up: the route checked again, the secret
/// admitted and placed, the wire frame handed to `ask` with no lock held and outside any commit, the bytes wiped.
/// Gives what the port said, the placed request to strip its answer with, and the broker's receipt of the use. A
/// refusal means nothing left: the route or the secret refused the request at the last check.
fn with_wire<T>(gate: &Gate, view: &dyn View, leaving: &Leaving, port: &dyn OutsidePort, renew: bool, ask: impl FnOnce(&[u8]) -> T) -> Result<(T, Option<PlacedRequest>, Option<CustodyReceipt>), Refusal> {
    named::reject_named_on_legacy(leaving.request)?;
    route_check(leaving)?;
    let frame = RequestFrame::read(leaving.request);
    let admitted = match &frame {
        Some(f) => admission(gate, view, leaving, f)?,
        None => None,
    };
    let mut used = None;
    let placed = match admitted {
        Some((record, admitted)) => {
            used = Some(admitted.receipt.clone());
            Some(renewal::place_for(gate, view, port, leaving, &record, admitted, renew)?)
        }
        None => None,
    };
    if let (Some(f), Some(p)) = (&frame, &placed) {
        login_header_free(f, p)?;
    }
    check_port(port)?;
    let said = handed(leaving, frame, placed.as_ref(), ask);
    Ok((said, placed, used))
}

/// The header a login is placed in is the broker's: a request whose own headers name it does not
/// leave.
fn login_header_free(frame: &RequestFrame, placed: &PlacedRequest) -> Result<(), Refusal> {
    let header = placed.secret_header().0;
    match frame.headers.iter().any(|(name, _)| name.eq_ignore_ascii_case(header)) {
        true => Err(Refusal::new(
            words::REQUEST_CARRIES_LOGIN,
            "the request's own headers name the header its login is placed in",
        )),
        false => Ok(()),
    }
}

/// The wire request of one request that leaves, its login placed, handed to `ask` with no lock held
/// and outside any commit; then its bytes, and the copy of the value its header held, are wiped.
pub(super) fn handed<T>(
    leaving: &Leaving,
    frame: Option<RequestFrame>,
    placed: Option<&PlacedRequest>,
    ask: impl FnOnce(&[u8]) -> T,
) -> T {
    let mut wire = wire_of(leaving, frame, placed);
    let mut bytes = postcard::to_allocvec(&wire).expect("a wire request encodes: plain data");
    if let Some((_, value)) = wire.header.as_mut() {
        wipe(value);
    }
    let said = ask(&bytes);
    wipe(&mut bytes);
    said
}

/// One send, its answer stripped. The placed request wipes its copy of the value when it is dropped here. A plain
/// read of any host is handed to the port with its floor: the port's refusal of an address the floor holds is the
/// read's own, and nothing left.
pub(super) fn send(gate: &Gate, view: &dyn View, leaving: &Leaving, port: &dyn OutsidePort) -> Result<Sent, Refusal> {
    if let Some(plain) = leaving.plain {
        let ask = |wire: &[u8]| port.send_plain_read(leaving.sent_under, wire, plain);
        let (said, placed, used) = with_wire(gate, view, leaving, port, false, ask)?;
        return Ok(stripped(gate, said?, placed.as_ref(), used));
    }
    Ok(send_or_later(gate, view, leaving, port, false)?.expect("a send that is not run beside the loop answers"))
}

/// [`send`] for an effect's own send, which its port may run beside the loop (`OutsidePort::send_beside`): `None`
/// when the request left and its answer comes later. Asked again once the port says the answer is here, it gives
/// that answer, stripped as every answer.
pub(super) fn send_beside(gate: &Gate, view: &dyn View, leaving: &Leaving, port: &dyn OutsidePort) -> Result<Option<Sent>, Refusal> {
    send_or_later(gate, view, leaving, port, true)
}

/// The legacy Beside contract says `Answered` hands back an already-left
/// request's answer by act. Only login-free, synchronous sends reach here.
/// Do not rebuild the wire, renew, grant a worker, or replay on a 401.
pub(super) fn take_receipt(
    gate: &Gate,
    view: &dyn View,
    leaving: &Leaving,
    port: &dyn OutsidePort,
) -> Result<Sent, Refusal> {
    preflight(gate, view, leaving)?;
    if port.beside(leaving.sent_under) != super::Beside::Answered {
        return Err(super::stale_epoch());
    }
    let outcome = port
        .send_beside(leaving.sent_under, &[])
        .ok_or_else(super::stale_epoch)?;
    Ok(stripped(gate, outcome, None, None))
}

/// The last look at the one book of the line this request is paid from, right before its bytes are handed on. An
/// answer that is only fetched leaves nothing, and neither it, a look-up nor a request that holds nothing is stopped.
/// True when `row`'s request frame is classified as `RequestClass::Pay` by the sending pack's
/// table or names a kept login whose custody record marks it paid.
pub(crate) fn is_paid_intent(gate: &Gate, view: &dyn View, row: &IntentRow) -> bool {
    let Some(frame) = RequestFrame::read(&row.request) else {
        return false;
    };
    let pack = row
        .called_by
        .as_ref()
        .or_else(|| gate.tables.verbs.owner_of(&row.verb));
    let table = table_of_pack(&gate.tables, view, pack);
    let login = frame.login.as_ref().map(|l| &l.destination);
    if core_secret::broker::classify_for(&table, &asked_of(&frame), login)
        == core_secret::broker::Classified::Listed(core_decls::secret::RequestClass::Pay)
    {
        return true;
    }
    if let Some(login) = &frame.login
        && view
            .get(&RowKey::by_id(TABLE_CUSTODY, login.login))
            .and_then(|r| r.read::<CustodyRecord>())
            .is_some_and(|record| record.paid)
    {
        return true;
    }
    false
}

fn may_leave(gate: &Gate, view: &dyn View, leaving: &Leaving) -> Result<(), Refusal> {
    match leaving.leaves_at {
        Some(now) => {
            crate::switch::dispatches(gate, view, leaving.hold, now)?;
            if let Some(hold) = leaving.hold
                && !core_line::read_hold_row(view, &hold)
                    .is_some_and(|h| h.stage == core_line::HoldStage::Held && h.amount > 0)
            {
                return Err(crate::meter::conflict());
            }
            Ok(())
        }
        None => Ok(()),
    }
}

fn send_or_later(gate: &Gate, view: &dyn View, leaving: &Leaving, port: &dyn OutsidePort, beside: bool) -> Result<Option<Sent>, Refusal> {
    may_leave(gate, view, leaving)?;
    let (said, placed, used) = with_wire(gate, view, leaving, port, false, |wire| if beside { port.send_beside(leaving.sent_under, wire) } else { Some(port.send(leaving.sent_under, wire)) })?;
    let Some(said) = said else { return Ok(None) };
    let mut sent = (said, placed, used);
    // A login that renews itself: "not authorized" forces one renewal and one more send (`renewal.rs`).
    if may_leave(gate, view, leaving).is_ok()
        && renewal::sends_once_more(gate, leaving, sent.1.as_ref(), &mut sent.0)
    {
        sent = with_wire(gate, view, leaving, port, true, |wire| port.send(leaving.sent_under, wire))?;
    }
    let (outcome, placed, used) = sent;
    Ok(Some(stripped(gate, outcome, placed.as_ref(), used)))
}

/// What the port said of one send, with every secret value stripped from it.
fn stripped(gate: &Gate, outcome: SendOutcome, placed: Option<&PlacedRequest>, used: Option<CustodyReceipt>) -> Sent {
    let mut withheld = None;
    let outcome = match outcome {
        SendOutcome::Sent { answer } => {
            let (answer, refusal) = strip_answer(gate, placed, answer);
            withheld = refusal;
            answer.map_or(SendOutcome::Unknown, |answer| SendOutcome::Sent { answer })
        }
        // The port's own sentence is released as an answer is; where it would carry a kept value it is not said.
        SendOutcome::Failed { why } => {
            let said = released(gate, placed, why.as_bytes()).ok().and_then(|bytes| String::from_utf8(bytes).ok());
            SendOutcome::Failed { why: said.unwrap_or_else(|| "the port's reason is not said: it would carry a kept value".to_string()) }
        }
        SendOutcome::Unknown => SendOutcome::Unknown,
    };
    Sent { outcome, used, withheld }
}

/// What a look-up found, its answer stripped; and the broker's receipt of the use of a secret.
pub(super) struct LookedUp {
    pub found: LookUp,
    pub used: Option<CustodyReceipt>,
    /// As [`Sent::withheld`]. A look-up whose answer was withheld and is not in the contract's form cannot tell.
    pub withheld: Option<Refusal>,
}

/// One look-up, its answer stripped as every answer. A request that carries its own look-up (the pack shaped it:
/// `RequestFrame::look_up`) is asked with that request, which leaves only when the pack's table of request classes
/// sorts it as a read: the route is checked, the login admitted for it and placed as for a read. For any other the
/// port is handed the send's wire request again, the login placed as for the send, and asks its own question.
pub(super) fn look_up(gate: &Gate, view: &dyn View, leaving: &Leaving, port: &dyn OutsidePort) -> Result<LookedUp, Refusal> {
    let own = RequestFrame::read(leaving.request).and_then(|frame| frame.look_up_request()).map(|frame| frame.encode());
    let asked = match &own {
        Some(request) => {
            sorted_as_a_read(gate, leaving.verb, request)?;
            Leaving { request, is_look_up: true, ..*leaving }
        }
        None => *leaving,
    };
    let (found, placed, used) = with_wire(gate, view, &asked, port, false, |wire| port.look_up(leaving.sent_under, wire))?;
    check_port(port)?;
    let mut withheld = None;
    let mut strip = |answer| {
        let (answer, refusal) = strip_answer(gate, placed.as_ref(), answer);
        withheld = refusal;
        answer
    };
    let found = match found {
        LookUp::Sent { answer } => strip(answer).map_or(LookUp::CannotTell, |answer| LookUp::Sent { answer }),
        LookUp::Answered { answer } => strip(answer).map_or(LookUp::CannotTell, |answer| LookUp::Answered { answer }),
        other => other,
    };
    Ok(LookedUp { found, used, withheld })
}

/// The far side's answer with every secret value stripped. An answer in the contract's form (`FarAnswer`) is
/// stripped in its BODY and in each handed header ([`released_headers`]) and framed again, so its lengths stay true; bytes that are not that form are stripped whole.
/// The strip is [`released`]. Where Secret withholds the answer, the second value is its refusal and the first is
/// what still stands of the answer with no byte of its body: the far side's status in the contract's form (so an
/// effect is still known as taken or not, and is never sent again blindly), else nothing.
fn strip_answer(gate: &Gate, placed: Option<&PlacedRequest>, answer: Vec<u8>) -> (Option<Vec<u8>>, Option<Refusal>) {
    let far = FarAnswer::read(&answer);
    let released = match &far {
        Some(far) => released(gate, placed, &far.body).map(|body| FarAnswer { status: far.status, body, headers: released_headers(gate, placed, far) }.encode()),
        None => released(gate, placed, &answer),
    };
    match released {
        Ok(answer) => (Some(answer), None),
        Err(withheld) => (far.map(|far| FarAnswer { status: far.status, body: Vec::new(), ..Default::default() }.encode()), Some(withheld)),
    }
}

/// The headers of a far side's answer as they may be shown. Each name and each value is stripped by Secret's
/// release in the bytes the port handed (before any change of case), like the body: a value is handed as
/// stripped; a NAME the strip changed held a secret value, and its header is dropped whole, as is one Secret
/// withholds or one that is no text after the strip. What is left is held to the contract's one rule
/// (`FarAnswer::handed`: the named headers, in lower case, inside its bounds), so a port that hands more reaches
/// no body with it. An answer whose BODY is withheld keeps none.
fn released_headers(gate: &Gate, placed: Option<&PlacedRequest>, far: &FarAnswer) -> Vec<(String, String)> {
    let stripped = |text: &str| String::from_utf8(released(gate, placed, text.as_bytes()).ok()?).ok();
    let shown: Vec<(String, String)> = far.headers.iter().filter_map(|(name, value)| Some((stripped(name).filter(|left| left == name)?, stripped(value)?))).collect();
    FarAnswer::handed(shown.iter().map(|(name, value)| (name.as_str(), value.as_str())))
}

/// Bytes that came back from outside, as they may be shown or written: Secret's one release, handed the placed
/// login and every short-lived value this open Gate holds for a login that renews itself, whichever request it
/// was bought for, in ONE call (`renewal::ShortLived::released`).
pub(super) fn released(gate: &Gate, placed: Option<&PlacedRequest>, bytes: &[u8]) -> Result<Vec<u8>, Refusal> {
    gate.renewed.released(&gate.keystore, placed, bytes)
}

fn wire_of(leaving: &Leaving, frame: Option<RequestFrame>, placed: Option<&PlacedRequest>) -> WireRequest {
    let act = leaving.sent_under;
    let number = leaving.number;
    match frame {
        Some(f) => WireRequest {
            act,
            number,
            destination: f.host,
            method: f.method,
            path: f.path,
            query: f.query,
            headers: f.headers,
            header: placed.map(|p| {
                let (name, value) = p.secret_header();
                (name.to_string(), value.to_vec())
            }),
            payload: f.body,
            is_look_up: leaving.is_look_up,
            within_ms: leaving.within_ms,
        },
        None => WireRequest {
            act,
            number,
            destination: String::new(),
            method: String::new(),
            path: String::new(),
            query: Vec::new(),
            headers: Vec::new(),
            header: None,
            payload: leaving.request.to_vec(),
            is_look_up: false,
            within_ms: leaving.within_ms,
        },
    }
}

/// Overwrites bytes that held a secret value. A best effort with no `unsafe` and no outside crate
/// (as Secret's own wipe; its notes, secret-2).
fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

fn check_embedder_placement(placement: &core_secret::broker::Placement) -> Result<(), Refusal> {
    use core_secret::broker::Placement;
    match placement {
        Placement::BearerHeader => Ok(()),
        Placement::Header(name)
            if !name.is_empty()
                && !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "host"
                        | "content-length"
                        | "connection"
                        | "transfer-encoding"
                        | "idempotency-key"
                ) =>
        {
            Ok(())
        }
        _ => Err(Refusal::new(
            core_secret::words::WRONG_SECRET,
            "a remote embedder login uses BearerHeader or a safe request header placement",
        )),
    }
}

impl Gate {
    /// Validates a kept login for a remote index embedder through `core_secret::broker`
    /// (`admit_use` and `place`) against `(login, account, hosts, path, purposes)` and returns the
    /// placed header together with the custody row's version. Never includes secret bytes in any
    /// refusal.
    pub fn place_embedder_login(
        &self,
        login: Id,
        account: Id,
        hosts: &[&str],
        path: &str,
        purposes: &[Name],
    ) -> Result<(PlacedRequest, Id), Refusal> {
        let snap = self.store.snapshot();
        let row = snap
            .get(&RowKey::by_id(TABLE_CUSTODY, login))
            .ok_or_else(|| {
                Refusal::new(
                    words::SECRET_RECORD_MISSING,
                    "the kept login is missing from custody",
                )
            })?;
        let record = core_secret::custody::read_custody_record(&row.body)
            .ok()
            .or_else(|| row.read::<CustodyRecord>())
            .ok_or_else(|| {
                Refusal::new(
                    words::SECRET_RECORD_MISSING,
                    "the kept login record could not be read",
                )
            })?;
        check_embedder_placement(&record.placement)?;
        let (binding, matched_host) = record
            .bindings
            .iter()
            .find_map(|binding| {
                if binding.account != account
                    || !purposes.iter().any(|purpose| binding.purpose == *purpose)
                {
                    return None;
                }
                let host = hosts.iter().copied().find(|host| {
                    core_secret::broker::destination_admits(&binding.destination, host)
                })?;
                Some((binding.clone(), host))
            })
            .ok_or_else(|| {
                Refusal::new(
                    core_secret::words::BINDING_NOT_ON_RECORD,
                    "the kept login has no binding matching this account, destination host and purpose",
                )
            })?;
        let request = BrokerRequest {
            host: matched_host.to_string(),
            method: "POST".to_string(),
            path: path.to_string(),
        };
        let table = RequestTable {
            shapes: vec![RequestShape {
                host: matched_host.to_string(),
                method: "POST".to_string(),
                path: path.to_string(),
                class: core_decls::secret::RequestClass::Send,
            }],
        };
        let ask = UseAsk {
            granted: Some(binding),
            request,
            hold: None,
        };
        let admitted = admit_use(&record, ask, &table)?;
        let placed = core_secret::broker::place(&self.keystore, &record, admitted)?;
        Ok((placed, row.version()))
    }
}

#[cfg(test)]
mod embedder_login_tests {
    use super::*;
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::types::Times;
    use core_base::fingerprint::Purpose;
    use core_rows::scope::{Moment, Place};
    use core_rows::store::{Batch, Draft, Expected};
    use core_secret::broker::{Destination, Placement};
    use core_secret::custody::{KIND_CUSTODY_RECORD, PutAsk, PutBy, take_back};
    use core_secret::{Keystore, SecretValue};

    fn test_id(label: &str) -> Id {
        Id::of(
            Purpose::new("test.broker.embedder_login"),
            &[label.as_bytes()],
        )
    }

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn open_gate() -> Gate {
        OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(10))
            .start(Start::OwnersKey)
            .first_person("Owner")
            .open()
            .expect("open gate")
    }

    #[test]
    fn place_embedder_login_enforces_host_purpose_account_and_revocation() {
        let mut gate = open_gate();
        let owner = gate.first_person().expect("owner").0;
        let account = test_id("acct");
        let purpose = Name::new("wire_embed.serve");
        let wrong_purpose = Name::new("mail.send");
        let secret_text = "embed-broker-unit-secret-0001";
        let place = Place::whole_world(test_id("world"));

        let ask = PutAsk {
            place,
            bindings: vec![Binding {
                account,
                destination: Destination {
                    host: "embed.example.test".into(),
                    subdomains: false,
                },
                purpose: purpose.clone(),
            }],
            placement: Placement::BearerHeader,
            paid: false,
            by: PutBy::Owner(owner),
            now: Moment(11),
        };
        let kept =
            core_secret::custody::put(&mut gate.keystore, SecretValue::from_text(secret_text), ask)
                .expect("put secret");
        let login = kept.record.id.0;
        let key = RowKey::by_id(TABLE_CUSTODY, login);
        let batch = Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(Draft::of(
                key.clone(),
                KIND_CUSTODY_RECORD,
                place,
                &kept.record,
            ));
        let commit =
            crate::tick::CoreCommit::new(&gate, Name::new("gate.test.embed_login"), b"put")
                .batch(batch);
        crate::tick::land(&mut gate, commit, at(12)).expect("land custody");

        let (placed, version) = gate
            .place_embedder_login(
                login,
                account,
                &["embed.example.test"],
                "/v1/embeddings",
                &[purpose.clone()],
            )
            .expect("valid login places");
        assert_eq!(placed.secret_header().0, "authorization");
        assert_eq!(
            placed.secret_header().1,
            format!("Bearer {secret_text}").as_bytes()
        );
        assert_eq!(
            version,
            gate.store.snapshot().get(&key).expect("row").version()
        );

        // Wrong host, wrong purpose, wrong account, missing login all refuse with zero secret bytes.
        for err in [
            gate.place_embedder_login(
                login,
                account,
                &["other.example.test"],
                "/v1/embeddings",
                &[purpose.clone()],
            )
            .unwrap_err(),
            gate.place_embedder_login(
                login,
                account,
                &["embed.example.test"],
                "/v1/embeddings",
                &[wrong_purpose],
            )
            .unwrap_err(),
            gate.place_embedder_login(
                login,
                test_id("other-acct"),
                &["embed.example.test"],
                "/v1/embeddings",
                &[purpose.clone()],
            )
            .unwrap_err(),
            gate.place_embedder_login(
                test_id("missing"),
                account,
                &["embed.example.test"],
                "/v1/embeddings",
                &[purpose.clone()],
            )
            .unwrap_err(),
        ] {
            assert!(!err.why.contains(secret_text));
        }

        // Revocation (take_back) refuses subsequent placement.
        let closed = take_back(&kept.record, &[], owner).expect("take_back");
        let tb_batch = Batch::new().put(Draft::of(key, KIND_CUSTODY_RECORD, place, &closed.record));
        let tb_commit =
            crate::tick::CoreCommit::new(&gate, Name::new("gate.test.embed_login"), b"tb")
                .batch(tb_batch);
        crate::tick::land(&mut gate, tb_commit, at(13)).expect("land take_back");
        let revoked = gate
            .place_embedder_login(
                login,
                account,
                &["embed.example.test"],
                "/v1/embeddings",
                &[purpose],
            )
            .unwrap_err();
        assert!(!revoked.why.contains(secret_text));
    }
}

#[cfg(test)]
mod t3_broker_tests {
    use super::*;
    use crate::ReadState;
    use crate::effect::rows::intents_of_act;
    use crate::host::named::{
        End, Event as NamedEvent, Facts, Issued, Issuer, IssuerFacts, Job, Verified,
    };
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::tick::TickBudget;
    use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
    use core_base::fingerprint::Purpose;
    use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
    use core_machine::MachineId;
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::decls::secret::{RequestClass, RequestShape};
    use core_pack_api::decls::setting::{SettingPlace, SlotValue};
    use core_pack_api::outside::duplex::{Fallback, Frame as DuplexFrame, Session};
    use core_pack_api::outside::named::{
        Endpoint, Finished, Frame as NamedFrame, Outcome, Piece, Quote, Reader, Reported,
    };
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, LoginUse, Pin, PortAnswer, PortCall, PortDecl, PortOperation,
        Reach, Undo, VerbDecl, Version,
    };
    use core_rows::scope::{Moment, Place};
    use core_rows::store::{Batch, Draft, Expected, KindDecl, Shape};
    use core_secret::broker::{Destination, Placement, STRIPPED, percent_encoded, place_renewed};
    use core_secret::custody::{KIND_CUSTODY_RECORD, PutAsk, PutBy, take_back};
    use core_secret::{Keystore, SecretValue};
    use core_setting::{CompareRule, KeyDecl, PlaceKind, Value};
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::{Arc, Mutex, OnceLock};

    const PACK: Name = Name::new("t3lab");
    const BUDGET: Name = Name::new("budget");
    const LIMITS: Name = Name::new("budget.limits");
    const READ_LIMITS: Name = Name::new("budget.limits.read");
    const SERVE: Name = Name::new("t3lab.serve");
    const WIRE_PORT: Name = Name::new("t3lab.wire");
    const WIRE_SEND: Name = Name::new("t3lab.wire.send");
    const SERVERS: Name = Name::new("t3lab.servers");
    const CODEC: Name = Name::new("t3lab.codec");
    const FORM: Name = Name::new("t3lab.form");
    const UNIT: Name = Name::new("t3lab.credits");
    const SUFFIX: &str = "/chat";
    const URL: &str = "https://t3lab.example:9443/v1";
    const HOST: &str = "t3lab.example:9443";
    const LOGIN: &str = "sk-t3named+0123/4567=89ab:cdefABCDEF";
    const RENEWED: &str = "oauth-t3-short-lived-token-987654";
    const PLACED_ONLY: &str = "placed-only-live-token-5544332211";

    fn id(label: &str) -> Id {
        Id::of(
            Purpose::new("test.broker.t3_named_stream"),
            &[label.as_bytes()],
        )
    }

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn contains(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }

    fn budget_decl() -> Declaration {
        let mut d = Declaration::new(BUDGET, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(LIMITS, LIMITS, Shape::Table)];
        d.verbs = vec![VerbDecl::read(READ_LIMITS, FORM, FORM)];
        d.grant_asked.powers.insert(READ_LIMITS);
        d
    }

    fn decl() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        let effect = Name::new("t3lab.work");
        d.effects = vec![EffectDecl {
            name: effect.clone(),
            guarded: false,
        }];
        d.keys = vec![
            KeyDecl::new(
                SERVERS,
                Value::Map(BTreeMap::new()),
                Value::Map(BTreeMap::new()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        ];
        d.ports_offered = vec![
            PortDecl::new(WIRE_PORT, FORM, FORM)
                .with(PortOperation::new(WIRE_SEND, Reach::EffectOutside, FORM, FORM).awaited()),
        ];
        d.requests.shapes = vec![RequestShape::at_the_host_a_setting_names(
            &SERVERS,
            "POST",
            SUFFIX,
            RequestClass::Send,
        )];
        d.verbs = vec![
            VerbDecl::write(SERVE, FORM, FORM, REVERSIBLE_WORK, Undo::OneWay, &[effect])
                .calling(WIRE_PORT, WIRE_SEND),
        ];
        d.grant_asked.powers.insert(SERVE);
        d
    }

    struct AllowIssuer;

    impl Issuer for AllowIssuer {
        fn reads(&self) -> Name {
            READ_LIMITS
        }
        fn issue(
            &self,
            _: &Verified,
            facts: &Facts,
            context: &IssuerFacts,
        ) -> Result<Issued, Refusal> {
            Ok(Issued {
                scope: context.place,
                amount: context.amount,
                unit: Unit::new(context.line.class, context.line.unit.clone()),
                evidence: postcard::to_allocvec(&(facts.sent_under, context.amount)).unwrap(),
            })
        }
    }

    struct EchoReader {
        leak_placed_only: bool,
        buf: Vec<u8>,
    }

    impl Reader for EchoReader {
        fn head(&mut self, _: u16, _: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
            Ok(Vec::new())
        }
        fn body(&mut self, chunk: &[u8]) -> Result<Vec<Piece>, Refusal> {
            self.buf.extend_from_slice(chunk);
            Ok(Vec::new())
        }
        fn end(self: Box<Self>) -> Result<(Vec<Piece>, Finished), Refusal> {
            let answer = if self.leak_placed_only {
                format!("reconstructed:{PLACED_ONLY}").into_bytes()
            } else {
                self.buf
            };
            Ok((
                Vec::new(),
                Finished {
                    answer,
                    reported: Reported::default(),
                },
            ))
        }
    }

    struct LabBody(Name);

    impl CompiledBody for LabBody {
        fn pin(&self) -> Pin {
            if self.0 == BUDGET {
                budget_decl().pin()
            } else {
                decl().pin()
            }
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if *name == READ_LIMITS {
                return Ok(Answer::default());
            }
            assert_eq!(*name, SERVE);
            let act: ActInput = postcard::from_bytes(input).expect("act input");
            let entry_name = String::from_utf8(act.args).expect("entry name");
            let entry_val = cx
                .settings
                .get(&SERVERS)
                .and_then(Value::as_map)
                .and_then(|m| m.get(&entry_name))
                .expect("server entry");
            let ep = Endpoint::parse(entry_val)?;
            let login = ep.login.zip(ep.account).map(|(login, account)| LoginUse {
                login,
                account,
                destination: Destination {
                    host: ep.host.clone(),
                    subdomains: false,
                },
            });
            let frame = NamedFrame {
                key: SERVERS,
                name: entry_name,
                digest: ep.digest,
                transport: ep.transport,
                request: RequestFrame {
                    host: ep.host.clone(),
                    method: "POST".into(),
                    path: ep.path(SUFFIX)?,
                    headers: vec![("content-type".into(), "application/json".into())],
                    body: br#"{"prompt":"hi"}"#.to_vec(),
                    login,
                    ..RequestFrame::default()
                },
                quote: Quote {
                    model: "t3-model".into(),
                    context_tokens: 1,
                    max_output_tokens: 1,
                },
            };
            let call = PortCall::new(WIRE_PORT, WIRE_SEND);
            match core.call_port(&call, &frame.encode(), None) {
                PortAnswer::Held(held) => Ok(Answer {
                    waits_on: Some(held),
                    ..Answer::default()
                }),
                other => panic!("expected Held, got {other:?}"),
            }
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
        fn named_reader(&self, frame: &NamedFrame) -> Option<Box<dyn Reader>> {
            Some(Box::new(EchoReader {
                leak_placed_only: frame.quote.model == "leak-placed-only",
                buf: Vec::new(),
            }))
        }
    }

    struct ScriptJob(VecDeque<Vec<NamedEvent>>);

    impl Job for ScriptJob {
        fn drain(&mut self) -> Vec<NamedEvent> {
            self.0.pop_front().unwrap_or_default()
        }
    }

    struct TestPort {
        line: Arc<OnceLock<LineId>>,
        next_batches: Mutex<VecDeque<Vec<NamedEvent>>>,
        look_up_answer: Mutex<Option<Finished>>,
    }

    impl OutsidePort for TestPort {
        fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
            SendOutcome::Unknown
        }
        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
        fn start_named(&self, _: &Endpoint, _: Id, _: &[u8]) -> Result<Box<dyn Job>, Refusal> {
            let batches = std::mem::take(&mut *self.next_batches.lock().unwrap());
            Ok(Box::new(ScriptJob(batches)))
        }
        fn look_up_named(&self, _: Id, _: Id) -> Option<Finished> {
            self.look_up_answer.lock().unwrap().clone()
        }
        fn meters_operation(&self, operation: Option<&Name>) -> bool {
            operation == Some(&WIRE_SEND)
        }
        fn meter_quote(
            &self,
            read: &ReadState,
            call: CallId,
            person: Id,
            _: Place,
            _: Option<&Name>,
            bytes: &[u8],
            _: Moment,
        ) -> Result<crate::meter::Quote, Refusal> {
            let named = NamedFrame::read(bytes)?;
            let line = *self.line.get().expect("credit line set");
            let row = core_line::read_line(&read.snapshot, &line).expect("line row exists");
            let key = crate::effect::IntentKey { call, number: 0 };
            Ok(crate::meter::Quote {
                request: IssuerRequest {
                    issuer: row.issuer,
                    generation: row.generation,
                    hold: HoldRequest {
                        line,
                        amount: 0,
                        unit: row.unit,
                        held_for: HeldFor::Act(call.0),
                    },
                },
                effect: key.sent_under(),
                client: row.issuer,
                person,
                provider: named.name,
                account: "local".into(),
                parents: Vec::new(),
                mode: crate::meter::Mode::Measured,
                quantum_ms: 1,
                units: 1,
                restrictions: Vec::new(),
            })
        }
    }

    fn drain_until_end(started: &mut named::Started, gate: &Gate) -> Vec<NamedEvent> {
        let mut drained = Vec::new();
        for _ in 0..512 {
            drained.extend(started.drain(gate));
            if matches!(drained.last(), Some(NamedEvent::End(_))) {
                break;
            }
        }
        drained
    }

    #[test]
    fn named_stream_release_prefix_and_clean_request_block_split_and_renewed_secrets() {
        let line = Arc::new(OnceLock::new());
        let port = Arc::new(TestPort {
            line: Arc::clone(&line),
            next_batches: Mutex::new(VecDeque::new()),
            look_up_answer: Mutex::new(None),
        });
        let mut ports = Ports::default();
        ports.outside.insert(WIRE_PORT, port.clone());
        ports.named_issuer = Some(Arc::new(AllowIssuer));
        let pack_decl = decl();
        let bud_decl = budget_decl();
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![pack_decl.clone(), bud_decl.clone()],
            bodies: vec![Arc::new(LabBody(PACK)), Arc::new(LabBody(BUDGET))],
            ports,
            start: Start::NoRootYet,
            first_person: "Owner".into(),
            times: at(1_000),
        })
        .expect("open gate");

        let mut clock = 1_010u64;
        let mut seq = 0u64;
        let call_verb =
            |gate: &mut Gate, clock: &mut u64, seq: &mut u64, verb: Name, args: Vec<u8>| {
                *clock += 10;
                *seq += 1;
                let req = CallReq {
                    call: CallId::of(&[verb.as_str().as_bytes(), &seq.to_be_bytes()]),
                    verb,
                    input: ActInput {
                        args,
                        ..ActInput::default()
                    }
                    .encode(),
                    presented: core_people::Presented::OneMachine,
                    for_whom: None,
                    place: core_vault::log::log_place(),
                };
                gate.call(req, at(*clock))
            };

        for encoded in [pack_decl.encode(), bud_decl.encode()] {
            assert!(matches!(
                call_verb(
                    &mut gate,
                    &mut clock,
                    &mut seq,
                    Name::new("pack.install"),
                    encoded,
                ),
                CallAnswer::Done { .. }
            ));
            clock += 10;
            let _ = gate.tick(at(clock), TickBudget::default());
        }

        let owner = gate.first_person().expect("owner").0;
        let account = id("account");
        let place = core_vault::log::log_place();

        let spec = LineSpec {
            payer: owner,
            unit: Unit::new(UnitClass::Credit, UNIT),
            place,
            issuer: Some(MachineId(gate.machine())),
        };
        let opened_out = match call_verb(
            &mut gate,
            &mut clock,
            &mut seq,
            Name::new("line.open"),
            postcard::to_allocvec(&spec).unwrap(),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for line.open, got {other:?}"),
        };
        let opened: LineId = postcard::from_bytes(&opened_out).expect("line id");
        line.set(opened).expect("line set once");

        // Keep LOGIN bound to HOST for SERVE.
        let kept = core_secret::custody::put(
            &mut gate.keystore,
            SecretValue::from_text(LOGIN),
            PutAsk {
                place,
                bindings: vec![Binding {
                    account,
                    destination: Destination {
                        host: HOST.into(),
                        subdomains: false,
                    },
                    purpose: SERVE,
                }],
                placement: Placement::BearerHeader,
                paid: false,
                by: PutBy::Owner(owner),
                now: Moment(clock),
            },
        )
        .expect("put login");
        let login_id = kept.record.id.0;
        let custody_key = RowKey::by_id(TABLE_CUSTODY, login_id);
        let put_batch = Batch::new()
            .expect(custody_key.clone(), Expected::Absent)
            .put(Draft::of(
                custody_key.clone(),
                KIND_CUSTODY_RECORD,
                place,
                &kept.record,
            ));
        clock += 10;
        let put_commit =
            crate::tick::CoreCommit::new(&gate, Name::new("gate.test.t3_put"), b"put")
                .batch(put_batch);
        crate::tick::land(&mut gate, put_commit, at(clock)).expect("land custody");

        // Cache a short-lived renewed OAuth token in gate.renewed.
        gate.renewed
            .keep((id("oauth-login"), 1), RENEWED.as_bytes(), None);

        // Write vault server entries: one authenticated, one unauthenticated.
        let authed_entry = Value::Map(BTreeMap::from([
            ("url".into(), Value::Text(URL.into())),
            ("transport".into(), Value::Text("sse".into())),
            ("login".into(), Value::Text(login_id.to_hex())),
            ("account".into(), Value::Text(account.to_hex())),
        ]));
        let plain_entry = Value::Map(BTreeMap::from([
            ("url".into(), Value::Text(URL.into())),
            ("transport".into(), Value::Text("sse".into())),
        ]));
        let slot = SlotValue {
            key: SERVERS,
            place: SettingPlace::Vault,
            value: Value::Map(BTreeMap::from([
                ("authed".into(), authed_entry),
                ("plain".into(), plain_entry),
            ])),
        };
        assert!(matches!(
            call_verb(
                &mut gate,
                &mut clock,
                &mut seq,
                Name::new("setting.set"),
                postcard::to_allocvec(&slot).unwrap()
            ),
            CallAnswer::Done { .. }
        ));

        // Park both an authenticated and an unauthenticated named intent.
        let authed_call =
            match call_verb(&mut gate, &mut clock, &mut seq, SERVE, b"authed".to_vec()) {
                CallAnswer::Held { receipt, .. } => receipt.call,
                other => panic!("expected Held for authed, got {other:?}"),
            };
        let plain_call =
            match call_verb(&mut gate, &mut clock, &mut seq, SERVE, b"plain".to_vec()) {
                CallAnswer::Held { receipt, .. } => receipt.call,
                other => panic!("expected Held for plain, got {other:?}"),
            };
        let authed_row = intents_of_act(&gate.store.snapshot(), &authed_call)
            .unwrap()
            .pop()
            .expect("authed intent row");
        let plain_row = intents_of_act(&gate.store.snapshot(), &plain_call)
            .unwrap()
            .pop()
            .expect("plain intent row");

        // 1. Named streaming via ReleasePrefix strips chunk-split placed login & renewed token.
        let checked =
            named::check_named(&gate, &gate.store.snapshot(), &authed_row).expect("check");
        let stream_payload = format!("data: first={LOGIN} second={RENEWED} done\n");
        let mut batches = VecDeque::new();
        batches.push_back(vec![NamedEvent::Head {
            status: 200,
            headers: vec![
                ("content-type".into(), "text/event-stream".into()),
                ("location".into(), format!("https://{HOST}/r?k={LOGIN}")),
            ],
        }]);
        for piece in stream_payload.as_bytes().chunks(5) {
            batches.push_back(vec![NamedEvent::Chunk(piece.to_vec())]);
        }
        batches.push_back(vec![NamedEvent::End(End::Answered)]);
        *port.next_batches.lock().unwrap() = batches;

        let mut started = named::start_checked(
            &gate,
            &gate.store.snapshot(),
            &authed_row,
            &checked,
            port.as_ref(),
        )
        .expect("start authed");
        let drained = drain_until_end(&mut started, &gate);
        let streamed_body: Vec<u8> = drained
            .iter()
            .filter_map(|e| match e {
                NamedEvent::Chunk(c) => Some(c.as_slice()),
                _ => None,
            })
            .flatten()
            .copied()
            .collect();
        assert!(contains(&streamed_body, b"data: first="));
        assert!(contains(&streamed_body, STRIPPED));
        assert!(!contains(&streamed_body, LOGIN.as_bytes()));
        assert!(!contains(&streamed_body, RENEWED.as_bytes()));
        assert_eq!(drained.last(), Some(&NamedEvent::End(End::Answered)));
        assert!(!started.had_error());

        // 2. Unauthenticated named stream with chunk-split percent-encoded keystore secret is
        // withheld by ReleasePrefix (End::Unknown, had_error() == true).
        let plain_checked =
            named::check_named(&gate, &gate.store.snapshot(), &plain_row).expect("check plain");
        let pct_login: Vec<u8> = LOGIN
            .as_bytes()
            .iter()
            .flat_map(|b| format!("%{b:02x}").into_bytes())
            .collect();
        let mut plain_batches = VecDeque::new();
        plain_batches.push_back(vec![NamedEvent::Head {
            status: 200,
            headers: vec![("content-type".into(), "text/event-stream".into())],
        }]);
        for piece in [&b"ok "[..], pct_login.as_slice(), b" end"]
            .concat()
            .chunks(4)
        {
            plain_batches.push_back(vec![NamedEvent::Chunk(piece.to_vec())]);
        }
        plain_batches.push_back(vec![NamedEvent::End(End::Answered)]);
        *port.next_batches.lock().unwrap() = plain_batches;

        let mut plain_started = named::start_checked(
            &gate,
            &gate.store.snapshot(),
            &plain_row,
            &plain_checked,
            port.as_ref(),
        )
        .expect("start plain");
        let plain_drained = drain_until_end(&mut plain_started, &gate);
        let plain_body: Vec<u8> = plain_drained
            .iter()
            .filter_map(|e| match e {
                NamedEvent::Chunk(c) => Some(c.as_slice()),
                _ => None,
            })
            .flatten()
            .copied()
            .collect();
        assert!(!contains(&plain_body, &pct_login));
        assert_eq!(plain_drained.last(), Some(&NamedEvent::End(End::Unknown)));
        assert!(plain_started.had_error());

        // 3. live::pump_with_placed threads PlacedRequest into live.rs even when live::start had
        // placed = None, blocking a token present only in PlacedRequest.
        let renewed_record = core_secret::custody::put(
            &mut gate.keystore,
            SecretValue::from_text("refresh-only-value-0001"),
            PutAsk {
                place,
                bindings: vec![Binding {
                    account,
                    destination: Destination {
                        host: HOST.into(),
                        subdomains: false,
                    },
                    purpose: SERVE,
                }],
                placement: Placement::BearerRenewed {
                    issuer: Destination {
                        host: "issuer.example".into(),
                        subdomains: false,
                    },
                    path: "/token".into(),
                },
                paid: false,
                by: PutBy::Owner(owner),
                now: Moment(clock),
            },
        )
        .expect("put refresh")
        .record;
        let use_it = admit_use(
            &renewed_record,
            UseAsk {
                granted: Some(Binding {
                    account,
                    destination: Destination {
                        host: HOST.into(),
                        subdomains: false,
                    },
                    purpose: SERVE,
                }),
                request: BrokerRequest {
                    host: HOST.into(),
                    method: "POST".into(),
                    path: "/v1/chat".into(),
                },
                hold: None,
            },
            &RequestTable::default(),
        )
        .expect("admit");
        let placed_only = place_renewed(
            &gate.keystore,
            &renewed_record,
            use_it,
            PLACED_ONLY.as_bytes(),
        )
        .expect("place_renewed");
        let mut leak_frame = NamedFrame::read(&authed_row.request).expect("named frame");
        leak_frame.quote.model = "leak-placed-only".into();
        let live_events = VecDeque::from([vec![
            NamedEvent::Head {
                status: 200,
                headers: vec![],
            },
            NamedEvent::Chunk(b"trigger".to_vec()),
            NamedEvent::End(End::Answered),
        ]]);
        let mut stream = crate::live::start(
            &gate,
            authed_row.key,
            &leak_frame,
            Box::new(ScriptJob(live_events)),
            None,
        )
        .expect("live::start");
        let outcome =
            crate::live::pump_with_placed(&gate, &mut stream, Some(&placed_only), &|| true);
        assert_eq!(
            outcome,
            Some(Outcome::Unknown),
            "pump_with_placed must withhold a secret carried only in PlacedRequest"
        );

        // 4. recover_named strips placed logins (including percent-encoded forms of the placed
        // login) and fails closed if verification fails after revocation.
        let pct_upper = percent_encoded(LOGIN.as_bytes(), b"0123456789ABCDEF");
        assert_ne!(
            pct_upper.as_slice(),
            LOGIN.as_bytes(),
            "percent-encoded placed login must differ from raw LOGIN"
        );
        assert!(
            pct_upper.contains(&b'%'),
            "percent-encoded placed login must contain %XX escapes"
        );
        *port.look_up_answer.lock().unwrap() = Some(Finished {
            answer: [
                &b"recovered "[..],
                LOGIN.as_bytes(),
                b" ",
                pct_upper.as_slice(),
            ]
            .concat(),
            reported: Reported::default(),
        });
        clock += 10;
        let recovered = gate
            .recover_named(&authed_row, at(clock))
            .expect("recover_named strips placed login");
        assert!(recovered.answer.starts_with(b"recovered "));
        assert!(contains(&recovered.answer, STRIPPED));
        assert!(!contains(&recovered.answer, LOGIN.as_bytes()));
        assert!(!contains(&recovered.answer, &pct_upper));
        assert_eq!(
            recovered.answer,
            [&b"recovered "[..], STRIPPED, b" ", STRIPPED].concat(),
            "recover_named must strip both raw and percent-encoded forms of placed login"
        );

        // Revoke the login: recover_named must now fail closed (None) even on a benign answer.
        let closed = take_back(&kept.record, &[], owner).expect("take_back");
        let revoke_batch = Batch::new().put(Draft::of(
            custody_key,
            KIND_CUSTODY_RECORD,
            place,
            &closed.record,
        ));
        clock += 10;
        let revoke_commit =
            crate::tick::CoreCommit::new(&gate, Name::new("gate.test.t3_revoke"), b"rev")
                .batch(revoke_batch);
        crate::tick::land(&mut gate, revoke_commit, at(clock)).expect("land revoke");
        *port.look_up_answer.lock().unwrap() = Some(Finished {
            answer: b"benign recovered answer".to_vec(),
            reported: Reported::default(),
        });
        clock += 10;
        assert!(
            gate.recover_named(&authed_row, at(clock)).is_none(),
            "recover_named must fail closed when verify_named_frame fails"
        );

        // 5. clean_request & clean_if_named block gate.renewed tokens, frame.method secrets,
        // proxy-authorization / non-token / CRLF headers, and cross-field split secrets.
        let req_frame = |method: &str,
                         host: &str,
                         path: &str,
                         headers: Vec<(String, String)>,
                         query: Vec<(String, String)>,
                         body: &[u8]| {
            RequestFrame {
                host: host.into(),
                method: method.into(),
                path: path.into(),
                headers,
                query,
                body: body.to_vec(),
                ..RequestFrame::default()
            }
        };
        let (r_a, r_b) = RENEWED.split_at(RENEWED.len() / 2);
        let (l_a, l_b) = LOGIN.split_at(LOGIN.len() / 2);

        let blocked_plain = [
            (
                "renewed in body",
                req_frame("POST", HOST, "/p", vec![], vec![], RENEWED.as_bytes()),
            ),
            (
                "renewed in method",
                req_frame(RENEWED, HOST, "/p", vec![], vec![], b""),
            ),
            (
                "keystore secret in method",
                req_frame(LOGIN, HOST, "/p", vec![], vec![], b""),
            ),
            (
                "proxy-authorization header",
                req_frame(
                    "POST",
                    HOST,
                    "/p",
                    vec![("Proxy-Authorization".into(), "Basic abc".into())],
                    vec![],
                    b"ok",
                ),
            ),
            (
                "non-token header name",
                req_frame(
                    "POST",
                    HOST,
                    "/p",
                    vec![("bad header".into(), "val".into())],
                    vec![],
                    b"ok",
                ),
            ),
            (
                "CRLF in header value",
                req_frame(
                    "POST",
                    HOST,
                    "/p",
                    vec![("x-note".into(), "ok\r\nX-Evil: 1".into())],
                    vec![],
                    b"ok",
                ),
            ),
            (
                "split secret across path and body",
                req_frame(
                    "POST",
                    HOST,
                    &format!("/{l_a}"),
                    vec![],
                    vec![],
                    l_b.as_bytes(),
                ),
            ),
            (
                "split renewed token across two header values",
                req_frame(
                    "POST",
                    HOST,
                    "/p",
                    vec![("x-a".into(), r_a.into()), ("x-b".into(), r_b.into())],
                    vec![],
                    b"ok",
                ),
            ),
        ];
        for (why, frame) in blocked_plain {
            assert_eq!(
                clean_request(&gate, &frame.encode()).expect_err(why).word,
                words::REQUEST_CARRIES_LOGIN,
                "clean_request must reject {why}"
            );
        }
        clean_request(
            &gate,
            &req_frame(
                "POST",
                HOST,
                "/p",
                vec![("content-type".into(), "application/json".into())],
                vec![("k".into(), "v".into())],
                b"hello",
            )
            .encode(),
        )
        .expect("clean plain request passes");

        // Named & duplex frames through clean_if_named.
        let base_named = NamedFrame::read(&plain_row.request).expect("plain named frame");
        let mut named_renewed = base_named.clone();
        named_renewed.quote.model = RENEWED.into();
        let mut named_split = base_named.clone();
        named_split.quote.model = r_a.into();
        named_split.request.body = r_b.as_bytes().to_vec();
        let mut named_proxy = base_named.clone();
        named_proxy
            .request
            .headers
            .push(("Proxy-Authorization".into(), "Basic x".into()));
        let mut named_crlf = base_named.clone();
        named_crlf
            .request
            .headers
            .push(("x-test".into(), "a\r\nb".into()));
        for (why, f) in [
            ("named renewed in model", named_renewed),
            ("named split across model and body", named_split),
            ("named proxy-authorization", named_proxy),
            ("named CRLF header", named_crlf),
        ] {
            assert_eq!(
                clean_request(&gate, &f.encode()).expect_err(why).word,
                words::REQUEST_CARRIES_LOGIN,
                "clean_if_named must reject {why}"
            );
        }

        let mut duplex_named = base_named.clone();
        duplex_named.request.body = l_b.as_bytes().to_vec();
        let duplex_split = DuplexFrame::new(
            duplex_named,
            Session {
                codec: CODEC,
                predecessor: None,
                fallback: Fallback::None,
                max_steps: 4,
                max_message_bytes: 4096,
                state: l_a.as_bytes().to_vec(),
            },
        )
        .expect("duplex frame")
        .encode()
        .expect("encode duplex");
        assert_eq!(
            clean_request(&gate, &duplex_split)
                .expect_err("duplex split across session.state and body")
                .word,
            words::REQUEST_CARRIES_LOGIN
        );

        clean_request(&gate, &base_named.encode()).expect("clean named frame passes");
    }
}
