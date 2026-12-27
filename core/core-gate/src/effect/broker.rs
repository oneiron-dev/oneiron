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

/// The header a bearer login is placed in: a request's own headers do not name it.
const LOGIN_HEADER: &str = "authorization";

/// At the door a body hands a request in, before it is journalled or sent: the request carries no login of its
/// own. Its own headers do not name the header a login is placed in, and none of its bytes is a value the keystore
/// knows: a login reaches a request by its handle (`LoginUse`), placed by the broker at the send.
pub(crate) fn clean_request(gate: &Gate, request: &[u8]) -> Result<(), Refusal> {
    let carries = |what: &str| Err(Refusal::new(words::REQUEST_CARRIES_LOGIN, format!("{what}; a request names a kept login by its handle and the broker places it at the send")));
    let known = |bytes: &[u8]| core_secret::broker::release(&gate.keystore, None, bytes) != bytes;
    let Some(frame) = RequestFrame::read(request) else {
        if known(request) {
            return carries("the request's bytes hold a value the keystore knows");
        }
        return named::clean_if_named(gate, request);
    };
    // The request's look-up is journalled and sent with it: its headers, query and path are held to the same rule.
    let asked = frame.look_up.as_ref();
    let (headers, query) = (frame.headers.iter().chain(asked.iter().flat_map(|l| &l.headers)), frame.query.iter().chain(asked.iter().flat_map(|l| &l.query)));
    if headers.clone().any(|(name, _)| name.eq_ignore_ascii_case(LOGIN_HEADER)) {
        return carries("the request's own headers name the header a login is placed in");
    }
    let texts = headers.chain(query).flat_map(|(name, value)| [name.as_bytes(), value.as_bytes()]);
    if texts.chain([frame.host.as_bytes(), frame.path.as_bytes(), frame.body.as_slice(), asked.map_or(&[][..], |l| l.path.as_bytes())]).any(known) {
        return carries("the request's bytes hold a value the keystore knows");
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
