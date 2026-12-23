//! The body of the GCE pack: the four entries of `gpu.rent`, the outcome of a create or a delete, the account.
//!
//! This pack keeps NO row of a box (the one state of a box is gpu-jobs'): each entry is values in, requests out.
//! One create per box: the box's name and the create's request id are made from gpu-jobs' key; GCE is asked for the
//! box by its name and OUR LABELS, then for the operation of that request id, BEFORE any create; a box without our
//! labels is never adopted nor deleted. Money is guarded before this body runs (gpu-jobs' hold, `gpu.rent.accounts`,
//! the line's cap).

use super::classes::{self, ClassRow};
use super::declaration::declaration;
use super::forms::{AccountRow, AccountSeen, BoxesSeen, ConnectArgs, CreateRow, DeleteAskedRow, NotSwept, StoppedRow};
use super::wire::{self, Labels, Operation, Seen, Status};
use super::{PACK, keys, kinds, ports, purposes, verbs, words};
use crate::rent_port::{self as rent, BOX_HAS_NO_END, DELETE_FAILED, TERMS_CHANGED, RentDown, RentLookUp, RentQuoteAsk, RentReport, RentState, RentTerms, RentUp, UpTold};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::secret::Destination;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint, LoginUse, LookUpVerdict, OutcomeTold, OutsideOutcome, Pin, PortCall, RequestFrame, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct GceBody {
    declaration: Declaration,
}

impl GceBody {
    pub fn new() -> GceBody {
        GceBody { declaration: declaration() }
    }
}

impl Default for GceBody {
    fn default() -> Self {
        GceBody::new()
    }
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::UNREADABLE, format!("{what} does not read as its form"))
}

fn read<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(value), batch, ..Answer::default() })
}

/// The id of the account that names `project`.
pub fn account_id(project: &str) -> Id {
    Id::of(purposes::ACCOUNT, &[project.as_bytes()])
}

/// A row of this pack's own table by its id, cut to the call's place: a row out of reach is a row that is not there.
fn own_row<T: Serialize + DeserializeOwned>(cx: &ActContext, view: &dyn View, key: &RowKey) -> Option<(Row, T)> {
    let row = view.get(key).filter(|row| row.place.is_inside(&cx.place))?;
    let value = row.read_in_form::<T>().ok()?;
    Some((row, value))
}

fn account(cx: &ActContext, view: &dyn View, account: Id) -> Result<(Row, AccountRow), Refusal> {
    own_row::<AccountRow>(cx, view, &RowKey::by_id(kinds::ACCOUNT, account)).ok_or_else(|| Refusal::new(words::NO_SUCH_ACCOUNT, "no GCE account of that id is connected here"))
}

/// One read outside: the far side's answer, whatever its status.
fn read_outside(core: &dyn CoreCalls, operation: Name, request: RequestFrame) -> Result<FarAnswer, Refusal> {
    let bytes = core.call_port(&PortCall::new(ports::COMPUTE, operation), &request.encode(), None).answered()?;
    FarAnswer::read(&bytes).ok_or_else(|| unreadable("GCE's answer"))
}

/// Where the box of a key stands at GCE: by its zone when the quote bound it (Up), else found across the project's zones.
fn seen_at_gce(core: &dyn CoreCalls, gce: &Gce, name: &str, zone: Option<&str>) -> Result<Seen, Refusal> {
    Ok(match zone {
        Some(zone) => wire::read_get(&read_outside(core, ports::GET, gce.login(wire::get(&gce.row.project, zone, name)))?, &gce.labels),
        None => wire::read_find(&read_outside(core, ports::FIND, gce.login(wire::find(&gce.row.project, name)))?, name, &gce.labels),
    })
}

/// How the create or the delete of the key stands at GCE, read by its request id.
fn operation(core: &dyn CoreCalls, gce: &Gce, request_id: &str) -> Result<Operation, Refusal> {
    Ok(wire::read_operations(&read_outside(core, ports::OPERATIONS, gce.login(wire::operations(&gce.row.project, request_id)))?, request_id))
}

/// The request ids of the key's one create and one delete: functions of the key, the same at every repeat of
/// every act that asks for that box.
fn insert_id(key: &Id) -> String {
    wire::request_id(&[b"insert", key.as_bytes()])
}

fn delete_id(key: &Id) -> String {
    wire::request_id(&[b"delete", key.as_bytes()])
}

/// The id of the delete asked after the delete `failed` failed: derived from it (GCE ignores a repeat of a request
/// id it knows, so a failed delete is never asked again under its own).
fn next_delete_id(failed: &str) -> String {
    wire::request_id(&[b"delete again", failed.as_bytes()])
}

/// How many deletes of one box are read down their chain of ids in one call. The walk starts at the newest delete
/// journalled (its asked row), so it is not reached in practice; past it the next id is the one to ask (a repeat of
/// an id GCE knows does nothing again), so a delete is asked again until GCE confirms one.
const MOST_DELETES: usize = 8;

/// The key's deletes as they stand: the id of the newest that has not failed (or of the next to ask), its operation,
/// and whether a delete before it failed. With the box `standing`, a delete DONE counts as failed.
struct Deletes {
    id: String,
    op: Operation,
    failed: bool,
}

/// The id a box's walk of deletes starts at: the newest delete journalled for it (its asked row), else `first`.
fn newest_delete(cx: &ActContext, view: &dyn View, key: &Id, first: String) -> String {
    own_row::<DeleteAskedRow>(cx, view, &asked_key(key)).map_or(first, |(_, asked)| asked.delete)
}

fn deletes(core: &dyn CoreCalls, gce: &Gce, mut id: String, standing: bool) -> Result<Deletes, Refusal> {
    for at in 0..MOST_DELETES {
        match operation(core, gce, &id)? {
            Operation::Failed(_) => {}
            Operation::Done { .. } if standing => {}
            op => return Ok(Deletes { id, op, failed: at > 0 }),
        }
        id = next_delete_id(&id);
    }
    Ok(Deletes { id, op: Operation::None, failed: true })
}

/// The account an entry acts under: its row, its id, and the labels a box of `key` carries under it.
struct Gce {
    id: Id,
    row: AccountRow,
    labels: Labels,
}

impl Gce {
    fn of(cx: &ActContext, view: &dyn View, id: Id, key: &Id) -> Result<Gce, Refusal> {
        let (stored, row) = account(cx, view, id)?;
        Ok(Gce { id, labels: Labels { tag: wire::account_tag(&stored.place.world, &id), key: wire::key_label(key) }, row })
    }

    /// The request with the account's kept login, bound to GCE's compute host alone.
    fn login(&self, mut request: RequestFrame) -> RequestFrame {
        request.login = Some(LoginUse { login: self.row.login, account: self.id, destination: Destination { host: wire::HOST.into(), subdomains: false } });
        request
    }
}

fn class_rows(cx: &ActContext) -> Vec<ClassRow> {
    classes::rows(cx.settings.get(&keys::CLASSES))
}

/// A box of the key's name that does not carry our labels: reported, never adopted, never deleted.
const UNKNOWN_BOX: RentState = RentState::Refused { word: words::UNKNOWN_BOX };

/// What a box of ours that GCE holds says. Up answers the rate it was RENTED at (its label, written from the handed
/// terms), never today's row: a box whose label does not read cannot tell.
fn state_of_box(name: &str, zone: &str, status: Status, rate: Option<u64>) -> RentState {
    match (status, rate) {
        (Status::Running, Some(rate)) => RentState::Up { resource: format!("{zone}/{name}"), rate, machine: None },
        (Status::Running, None) => RentState::CannotTell,
        (Status::Starting, _) => RentState::Asked,
        // Stopped, and nobody asked for its delete: GCE took it away (a spot box, or the end GCE enforces).
        (Status::Ended, _) => RentState::TakenAway,
    }
}

/// The quote binds the class and the ZONE: the terms' `region` is the zone the box is then made in.
fn quote(cx: &ActContext, view: &dyn View, ask: RentQuoteAsk) -> Result<Answer, Refusal> {
    account(cx, view, ask.account)?;
    let rows = class_rows(cx);
    let row = classes::pick(&rows, &ask.class, &ask.region, &ask.request).ok_or_else(|| Refusal::new(words::NO_SUCH_CLASS, format!("no row of {} offers that class at that region", keys::CLASSES)))?;
    // Every row offered names its disk's rate (classes.rs): the quote says what the kept disk bills.
    let kept_disk_rate = Some(row.disk_rate);
    let terms = RentTerms { class: row.class.clone(), region: row.zone.clone(), rate: row.rate, startup_ms: row.startup_ms, teardown_ms: row.teardown_ms, rounding_ms: row.rounding_ms, provider_ends_box: row.ends, quoted_at: cx.at, kept_disk_rate };
    answer(&terms, Batch::new())
}

fn up(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, ask: RentUp) -> Result<Answer, Refusal> {
    let gce = Gce::of(cx, view, ask.account, &ask.key)?;
    let name = wire::box_name(&ask.key);
    // NAMES[gpu-jobs]: Up rents by the terms the quote answered, handed in `RentUp.terms`: their class and zone, their
    // rate, their end. Without them, or with terms of another class or zone, no box is asked for.
    let terms = ask.terms.as_ref().filter(|terms| terms.class == ask.class && terms.region == ask.region);
    let terms = terms.ok_or_else(|| Refusal::new(words::TERMS_NOT_HANDED, "the start carries no terms of a quote for its class and zone"))?;
    // The provisioning model is the Owner's row of exactly that class and zone, and only while it still offers the
    // quoted terms: a row changed since the quote rents nothing, and the port's word says so (a state, not an error
    // of the entry: gpu-jobs refuses the rent with it and gives the hold back).
    let rows = class_rows(cx);
    let class = rows.iter().find(|row| row.class == terms.class && row.zone == terms.region && row.rate == terms.rate && terms.kept_disk_rate.is_none_or(|rate| rate == row.disk_rate));
    let Some(class) = class else { return answer(&RentState::Refused { word: TERMS_CHANGED }, Batch::new()) };
    // CHOICE[GQ-4]: every create names an end GCE enforces; terms that cannot end a box create nothing.
    let ends_at = wire::termination_time(ask.ends_at).filter(|_| terms.provider_ends_box && wire::end_is_enforceable(cx.at, ask.ends_at));
    let Some(ends_at) = ends_at else { return answer(&RentState::Refused { word: BOX_HAS_NO_END }, Batch::new()) };
    let image = match cx.settings.get(&keys::BOOT_IMAGE) {
        Some(Value::Text(image)) if !image.trim().is_empty() => image.clone(),
        _ => return Err(Refusal::new(words::NO_BOOT_IMAGE, format!("no box is asked for until the Owner sets {}", keys::BOOT_IMAGE))),
    };
    let link = String::from_utf8(ask.link.clone()).map_err(|_| unreadable("the pairing link"))?;
    let mut batch = Batch::new();
    // Find before create, by the name AND our labels: a box of the key may stand from an earlier act.
    let state = match seen_at_gce(core, &gce, &name, Some(&class.zone))? {
        Seen::Box { zone, status: Status::Running, .. } => RentState::Up { resource: format!("{zone}/{name}"), rate: terms.rate, machine: None },
        Seen::Box { status: Status::Starting, .. } => RentState::Asked,
        Seen::Box { .. } => RentState::TakenAway,
        Seen::NotOurs => UNKNOWN_BOX,
        Seen::CannotTell => RentState::CannotTell,
        // No box: our create may be out, done or refused; only no operation of the key's id lets a create leave.
        Seen::NotThere => match operation(core, &gce, &insert_id(&ask.key))? {
            Operation::NotDone => RentState::Asked,
            Operation::Failed(word) => RentState::Refused { word },
            // Made and no longer held: gone after our own delete, else taken away; read as the look-up reads it.
            Operation::Done { .. } => absent(cx, view, core, &gce, &ask.key, Some(true), RentState::CannotTell)?,
            Operation::CannotTell => RentState::CannotTell,
            // A create of this key journalled and not yet told (its row stands): one create per key, never a second.
            Operation::None if create_untold(cx, view, &ask.key) => RentState::Asked,
            Operation::None => {
                let ask_gce = wire::BoxAsk { project: &gce.row.project, zone: &class.zone, name: &name, machine_type: &class.class, image: &image, spot: class.spot, ends_at: &ends_at, labels: &gce.labels, rate: terms.rate, device_kind: &class.device_kind, devices: if classes::bundles_gpus(&class.class) { 0 } else { class.devices }, link: &link, request_id: &insert_id(&ask.key) };
                // NOT PASSED G103/MW-1: the create is a paid effect journalled with this act; it leaves under a hold.
                let sent = core.call_port(&PortCall::new(ports::COMPUTE, ports::INSERT), &gce.login(wire::insert(&ask_gce)).encode(), None).journalled()?;
                // The box's key under the create's request: the outcome entry tells gpu-jobs by it.
                let key = RowKey::by_id(kinds::CREATE, create_id(&sent.act, sent.number));
                let draft = Draft::in_form(key.clone(), kinds::CREATE, cx.place, &CreateRow { key: ask.key }).map_err(|_| unreadable("the create's row"))?;
                batch = batch.expect(key, Expected::Absent).put(draft);
                RentState::Asked
            }
        },
    };
    answer(&state, batch)
}

/// Whether a create of `key` is journalled and the core has not told its outcome yet (its row stands).
fn create_untold(cx: &ActContext, view: &dyn View, key: &Id) -> bool {
    let rows = view.scan(&kinds::CREATE, b"");
    rows.into_iter().filter(|(_, row)| row.kind == kinds::CREATE && row.place.is_inside(&cx.place)).any(|(_, row)| row.read_in_form::<CreateRow>().is_ok_and(|create| &create.key == key))
}

/// The id of a create's row: the create's request.
fn create_id(act: &Id, number: u32) -> Id {
    Id::of(purposes::CREATE, &[act.as_bytes(), &number.to_be_bytes()])
}

/// The box of a key that GCE does not hold: asked while a create of ours is not done; gone after our delete is
/// done; taken away after our create was done and no delete of ours was. With no operation of the key's create, GCE
/// proves nothing (the core sends a journalled create after the act's commit, and again): not there ONLY on the
/// offerer's word that the core told the create was not sent; else `unproven`.
fn absent(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, gce: &Gce, key: &Id, up_told: Option<bool>, unproven: RentState) -> Result<RentState, Refusal> {
    let stopped_ms = stopped_at(cx, view, key);
    Ok(match deletes(core, gce, newest_delete(cx, view, key, delete_id(key)), false)?.op {
        // Our delete done and no box: proof of gone. The billed time: from GCE's taking of the create (its
        // operation's `insertTime`) to where GCE stopped billing the machine: the box's own stop when a Down saw it
        // stopped (the kept span after it is the disk's, at `kept_disk_rate`), else the end of our delete (its
        // `endTime`); where GCE no longer gives either, nobody can tell, and nothing reads as owed nothing.
        Operation::Done { ended_ms, .. } => match operation(core, gce, &insert_id(key))? {
            Operation::Done { inserted_ms: Some(from), .. } => match ended_ms {
                Some(to) => RentState::Gone { billed_ms: Some(stopped_ms.map_or(to, |stop| stop.min(to)).saturating_sub(from)) },
                None => RentState::CannotTell,
            },
            _ => RentState::CannotTell,
        },
        Operation::NotDone => RentState::Asked,
        Operation::CannotTell => RentState::CannotTell,
        Operation::None | Operation::Failed(_) => match operation(core, gce, &insert_id(key))? {
            Operation::NotDone => RentState::Asked,
            Operation::Failed(word) => RentState::Refused { word },
            Operation::CannotTell => RentState::CannotTell,
            Operation::Done { .. } => RentState::TakenAway,
            Operation::None if up_told == Some(false) => RentState::NotThere,
            Operation::None => unproven,
        },
    })
}

fn look_up(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, ask: RentLookUp) -> Result<Answer, Refusal> {
    let gce = Gce::of(cx, view, ask.account, &ask.key)?;
    let name = wire::box_name(&ask.key);
    let state = match seen_at_gce(core, &gce, &name, None)? {
        Seen::Box { zone, status, rate, .. } => {
            let shown = state_of_box(&name, &zone, status, rate);
            match own_row::<DeleteAskedRow>(cx, view, &asked_key(&ask.key)) {
                // No delete of ours journalled: what GCE shows.
                None => shown,
                Some((_, asked)) => match deletes(core, &gce, asked.delete.clone(), true)? {
                    // Stopped while our delete is out: on its way to gone.
                    Deletes { op: Operation::NotDone, .. } if status == Status::Ended => RentState::Asked,
                    // The last delete sent failed and no new one is journalled (gpu-jobs' fifteenth issue): the port's
                    // word, and the offerer sends the next Down in the pass that reads it. Never a delete from here.
                    Deletes { op: Operation::None, failed: true, id } if id != asked.delete => RentState::Refused { word: DELETE_FAILED },
                    _ => shown,
                },
            }
        }
        Seen::NotOurs => UNKNOWN_BOX,
        Seen::CannotTell => RentState::CannotTell,
        Seen::NotThere => absent(cx, view, core, &gce, &ask.key, ask.up_told, RentState::CannotTell)?,
    };
    answer(&state, Batch::new())
}

/// The key of a box's asked row: the newest delete journalled for it.
fn asked_key(key: &Id) -> RowKey {
    RowKey::by_id(kinds::DELETE_ASKED, Id::of(purposes::DELETE_ASKED, &[key.as_bytes()]))
}

/// The key of a box's stop row.
fn stopped_key(key: &Id) -> RowKey {
    RowKey::by_id(kinds::BOX_STOPPED, Id::of(purposes::BOX_STOPPED, &[key.as_bytes()]))
}

/// Where GCE stopped billing the box of `key`, as a Down that saw it stopped kept it.
fn stopped_at(cx: &ActContext, view: &dyn View, key: &Id) -> Option<u64> {
    own_row::<StoppedRow>(cx, view, &stopped_key(key)).map(|(_, row)| row.stopped_ms)
}

/// `batch` with the box's stop row and asked row deleted, each where `reach` lets the act meet it: once the box is
/// gone nothing of it is kept.
fn forget_box(view: &dyn View, key: &Id, reach: impl Fn(&Row) -> bool, mut batch: Batch) -> Batch {
    for row_key in [stopped_key(key), asked_key(key)] {
        if let Some(row) = view.get(&row_key).filter(|row| reach(row)) {
            batch = batch.expect(row_key.clone(), Expected::Version(row.version())).delete(row_key);
        }
    }
    batch
}

fn down(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, ask: RentDown) -> Result<Answer, Refusal> {
    let gce = Gce::of(cx, view, ask.account, &ask.key)?;
    let name = wire::box_name(&ask.key);
    // The resource gpu-jobs hands back is a wish: a 404 in its zone would not prove the box gone from another zone,
    // so the box is found across the project's zones.
    let mut batch = Batch::new();
    let state = match seen_at_gce(core, &gce, &name, None)? {
        // Deletes nothing it has not verified as ours by its labels.
        Seen::NotOurs => UNKNOWN_BOX,
        Seen::CannotTell => RentState::CannotTell,
        // No box: gone only on proof (a 404 is none while a create or delete of ours may still be out, and in an
        // account the box was not made in nothing is found).
        // No box of the key, and gpu-jobs hands another box by its name: the Owner's let-go of a box no key knows.
        Seen::NotThere if ask.resource.as_deref().is_some_and(|resource| resource.rsplit('/').next() != Some(name.as_str())) => {
            let resource = ask.resource.as_deref().unwrap_or_default();
            let (state, stray) = down_stray(cx, view, core, &gce, &ask.key, resource)?;
            batch = stray;
            state
        }
        Seen::NotThere => match absent(cx, view, core, &gce, &ask.key, ask.up_told, RentState::Asked)? {
            // Nothing was made: the create was told not sent, or GCE's operation of it failed.
            RentState::NotThere | RentState::Refused { .. } => RentState::Gone { billed_ms: Some(0) },
            // Gone: no told row of the key outlives the box.
            gone @ RentState::Gone { .. } => {
                batch = forget_box(view, &ask.key, |row| row.place.is_inside(&cx.place), batch);
                gone
            }
            // Asked, cannot tell, or taken away by GCE (its billed time unknown): as told.
            other => other,
        },
        Seen::Box { zone, stopped_ms, .. } => {
            // GCE stopped it by itself: where its machine stopped billing is kept until the box is gone.
            if let (Some(stopped_ms), None) = (stopped_ms, stopped_at(cx, view, &ask.key)) {
                let draft = Draft::in_form(stopped_key(&ask.key), kinds::BOX_STOPPED, cx.place, &StoppedRow { stopped_ms }).map_err(|_| unreadable("the stop row"))?;
                batch = batch.expect(stopped_key(&ask.key), Expected::Absent).put(draft);
            }
            let first = newest_delete(cx, view, &ask.key, delete_id(&ask.key));
            let (state, asked) = ask_delete(cx, view, core, &gce, &ask.key, (&zone, &name), None, first, std::mem::replace(&mut batch, Batch::new()))?;
            batch = asked;
            state
        }
    };
    answer(&state, batch)
}

/// The delete of a standing box `zone/name` for `key`, walked from `first`: a delete out is Asked; none out, or the
/// last one failed (GCE ignores a repeat of an id it knows): a new request, asked at once under the newest id, and
/// the asked row says which, so the look-up stops giving the failed word. A box GCE stopped is deleted with its disk
/// (the create's boot disk is `autoDelete`).
#[allow(clippy::too_many_arguments)]
fn ask_delete(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, gce: &Gce, key: &Id, (zone, name): (&str, &str), resource: Option<String>, first: String, batch: Batch) -> Result<(RentState, Batch), Refusal> {
    let now = deletes(core, gce, first, true)?;
    match now.op {
        Operation::NotDone => Ok((RentState::Asked, batch)),
        Operation::CannotTell => Ok((RentState::CannotTell, batch)),
        _ => {
            core.call_port(&PortCall::new(ports::COMPUTE, ports::DELETE), &gce.login(wire::delete(&gce.row.project, zone, name, &now.id)).encode(), None).journalled()?;
            let expected = own_row::<DeleteAskedRow>(cx, view, &asked_key(key)).map_or(Expected::Absent, |(row, _)| Expected::Version(row.version()));
            let draft = Draft::in_form(asked_key(key), kinds::DELETE_ASKED, cx.place, &DeleteAskedRow { key: *key, account: gce.id, delete: now.id, resource }).map_err(|_| unreadable("the asked row"))?;
            Ok((RentState::Asked, batch.expect(asked_key(key), expected).put(draft)))
        }
    }
}

/// The Owner's let-go of a box no key of ours names (gpu-jobs' `gpu.unknown_box.let_go` hands its `zone/name`): the
/// box is taken down only when this account's listing under the vault's tag shows it, so it is listed in an account
/// of this vault AND carries the vault's own tag; a name the tag does not cover is never deleted. Asked only when a
/// delete is journalled or out; gone only when a whole listing no longer shows it and a whole find of its name shows no box; a
/// box that stands without the tag is refused with `rented.gce.unknown_box`; otherwise nobody can tell.
fn down_stray(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, gce: &Gce, key: &Id, resource: &str) -> Result<(RentState, Batch), Refusal> {
    let Some((zone, name)) = resource.split_once('/').filter(|(zone, name)| wire::plain_segment(zone) && wire::plain_segment(name)) else { return Ok((UNKNOWN_BOX, Batch::new())) };
    let far = read_outside(core, ports::FIND, gce.login(wire::find_tagged(&gce.row.project, &gce.labels.tag)))?;
    let Some((whole, listed)) = wire::read_tagged(&far, &gce.labels.tag) else { return Ok((RentState::CannotTell, Batch::new())) };
    if listed.iter().any(|shown| shown.resource == resource) {
        let first = newest_delete(cx, view, key, wire::request_id(&[b"delete unknown box", resource.as_bytes()]));
        return ask_delete(cx, view, core, gce, key, (zone, name), Some(resource.to_string()), first, Batch::new());
    }
    if !whole {
        return Ok((RentState::CannotTell, Batch::new()));
    }
    // Not under the tag: found by its name across the zones; any box of that name stands without the tag.
    Ok(match seen_at_gce(core, gce, name, None)? {
        Seen::NotThere => (RentState::Gone { billed_ms: None }, forget_box(view, key, |row| row.place.is_inside(&cx.place), Batch::new())),
        Seen::CannotTell => (RentState::CannotTell, Batch::new()),
        Seen::NotOurs | Seen::Box { .. } => (UNKNOWN_BOX, Batch::new()),
    })
}

/// The core's word for a request that LEFT and that the far side answered with a status of the 4xx class
/// (`core-gate`, `effect::words::SEND_FAILED`): it names no status and no error, so it proves nothing about a box.
/// Every other word of a failed outcome is the core's refusal before the request left (need RP-1).
pub const FAR_SIDE_ANSWERED_4XX: Name = Name::new("gate.send_failed");

/// GCE's answers to `instances.insert` that refuse the create and make nothing (GCE's error reference): 400
/// `invalid`/`badRequest`, 401 `authError`, 403 `quotaExceeded`/`forbidden`, 404 `notFound` (project, zone, image or
/// machine type), 429 `rateLimitExceeded`. 409 `alreadyExists` is NOT among them: a box of the name stands.
const REFUSED_AND_MADE_NOTHING: [u16; 5] = [400, 401, 403, 404, 429];

/// What the core told of a create, as `gpu.rent.up_told` carries it (the lead's ruling of 3 Dec 00:56): SENT only
/// when GCE's answer is an operation it accepted; NOT SENT alone only on proof that no box was or will be made (the
/// core's refusal before the request left; GCE's own refusal by a status of [`REFUSED_AND_MADE_NOTHING`]; an
/// operation answered DONE with an error); every other answer is NOT CONFIRMED, with the word: the core's "not
/// confirmed", 409 `alreadyExists`, and a failed outcome of a request that left, which carries no status.
pub fn told_create(outcome: &OutsideOutcome) -> UpToldWord {
    let doubt = |word: Name| UpToldWord { sent: false, not_confirmed: true, word: word.to_string() };
    let not_confirmed = doubt(words::CREATE_NOT_CONFIRMED);
    let refused = |word: Name| UpToldWord { sent: false, not_confirmed: false, word: word.to_string() };
    match outcome {
        OutsideOutcome::Failed { word } if word == &FAR_SIDE_ANSWERED_4XX => doubt(word.clone()),
        OutsideOutcome::Failed { word } => refused(word.clone()),
        OutsideOutcome::NotConfirmed => not_confirmed,
        OutsideOutcome::Sent { answer } => match FarAnswer::read(answer) {
            Some(far) if (200..300).contains(&far.status) => match wire::read_insert(&far) {
                Some(Operation::NotDone | Operation::Done { .. }) => UpToldWord { sent: true, not_confirmed: false, word: String::new() },
                Some(Operation::Failed(word)) => refused(word),
                _ => not_confirmed,
            },
            Some(far) if REFUSED_AND_MADE_NOTHING.contains(&far.status) => refused(wire::refusal_word(&far)),
            _ => not_confirmed,
        },
    }
}

/// The three fields of `UpTold` that say what became of a create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpToldWord {
    pub sent: bool,
    pub not_confirmed: bool,
    pub word: String,
}

/// The outcome of a create or a delete, told once. A create's is told to gpu-jobs by the key its row keeps, and the
/// row is deleted; a delete's keeps nothing (what GCE did is read again by the request's id).
fn outcome(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, told: OutcomeTold) -> Result<Answer, Refusal> {
    let key = RowKey::by_id(kinds::CREATE, create_id(&told.act, told.request));
    let Some((row, create)) = own_row::<CreateRow>(cx, view, &key) else { return answer(&(), Batch::new()) };
    let UpToldWord { sent, not_confirmed, word } = told_create(&told.outcome);
    // NAMES[gpu-jobs] (eleventh issue, and `not_confirmed` by the lead's ruling): the offerer fills it itself.
    let call = PortCall::new(rent::PORT, rent::UP_TOLD).filled_by(rent::OFFERER);
    core.call_port(&call, &encode(&UpTold { key: create.key, sent, word, not_confirmed }), None).answered()?;
    answer(&(), Batch::new().expect(key.clone(), Expected::Version(row.version())).delete(key))
}

fn connect(cx: &ActContext, view: &dyn View, args: ConnectArgs) -> Result<Answer, Refusal> {
    // GCE's project ids: 6 to 30 lower-case letters, digits and hyphens, a letter first, no hyphen last.
    if !(6..=30).contains(&args.project.len()) || !wire::plain_segment(&args.project) {
        return Err(Refusal::new(words::BAD_PROJECT, "the project does not read as a GCE project id"));
    }
    let account = account_id(&args.project);
    let key = RowKey::by_id(kinds::ACCOUNT, account);
    let (expected, place) = match view.get(&key) {
        None => (Expected::Absent, cx.place),
        // An account connects again where it is, from a call that reaches it.
        Some(stored) if stored.place.is_inside(&cx.place) => (Expected::Version(stored.version()), stored.place),
        Some(_) => return Err(Refusal::new(words::NO_SUCH_ACCOUNT, "that account is connected at a place this call does not reach")),
    };
    let row = AccountRow { project: args.project.clone(), login: args.login };
    let draft = Draft::in_form(key.clone(), kinds::ACCOUNT, place, &row).map_err(|_| unreadable("the account row"))?;
    answer(&AccountSeen { account, project: args.project }, Batch::new().expect(key, expected).put(draft))
}

/// The boxes at GCE under the vault's tag for the account: a listing that is not whole says so.
fn boxes(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, account: Id) -> Result<Answer, Refusal> {
    let gce = Gce::of(cx, view, account, &account)?;
    let far = read_outside(core, ports::FIND, gce.login(wire::find_tagged(&gce.row.project, &gce.labels.tag)))?;
    let (whole, boxes) = wire::read_tagged(&far, &gce.labels.tag).unwrap_or((false, Vec::new()));
    answer(&BoxesSeen { whole, boxes }, Batch::new())
}

/// The sweep job: each account its view gives (the pack's own job is judged for the whole vault; any other caller
/// only inside its place), listed under the vault's tag and reported to gpu-jobs at the account's place (where its
/// unknown boxes are written for the Owner). A listing that does not read is reported as not whole, with no box. An
/// account whose listing or report is refused stops no other: it is answered by its id and the refusal's word, and
/// the receipt ends in `rented.gce.sweep_not_whole`. A WHOLE listing proves gone every box of the account it does
/// not show: the rows this pack kept for it are deleted.
fn sweep(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let own = cx.is_own_act_of(&PACK);
    let reach = |row: &Row| own || row.place.is_inside(&cx.place);
    let (mut batch, mut missed) = (Batch::new(), Vec::new());
    for (_, stored) in view.scan(&kinds::ACCOUNT, b"").into_iter().filter(|(_, row)| row.kind == kinds::ACCOUNT && reach(row)) {
        let Ok(row) = stored.read_in_form::<AccountRow>() else { continue };
        let id = account_id(&row.project);
        let gce = Gce { id, labels: Labels { tag: wire::account_tag(&stored.place.world, &id), key: String::new() }, row };
        let far = match read_outside(core, ports::FIND, gce.login(wire::find_tagged(&gce.row.project, &gce.labels.tag))) {
            Ok(far) => far,
            Err(refusal) => {
                missed.push(NotSwept { account: id, word: refusal.word });
                continue;
            }
        };
        let (whole, boxes) = wire::read_tagged(&far, &gce.labels.tag).unwrap_or((false, Vec::new()));
        if whole {
            for (_, asked) in view.scan(&kinds::DELETE_ASKED, b"").into_iter().filter(|(_, row)| row.kind == kinds::DELETE_ASKED && reach(row)) {
                let Ok(asked) = asked.read_in_form::<DeleteAskedRow>() else { continue };
                // A box no key of ours names (an unknown box let go) is matched by its resource, every other by its key's label.
                let still_shown = |shown: &rent::ReportedBox| asked.resource.as_ref().map_or(shown.key_label == wire::key_label(&asked.key), |resource| &shown.resource == resource);
                if asked.account == id && !boxes.iter().any(still_shown) {
                    batch = forget_box(view, &asked.key, reach, batch);
                }
            }
        }
        let call = PortCall::new(rent::PORT, rent::REPORT).filled_by(rent::OFFERER).at(stored.place);
        if let Err(refusal) = core.call_port(&call, &encode(&RentReport { account: id, whole, boxes }), None).answered() {
            missed.push(NotSwept { account: id, word: refusal.word });
        }
    }
    let ends_in = (!missed.is_empty()).then_some(words::SWEEP_NOT_WHOLE);
    Ok(Answer { output: encode(&missed), batch, ends_in, ..Answer::default() })
}

fn list(cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
    let accounts: Vec<AccountSeen> = view
        .scan(&kinds::ACCOUNT, b"")
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::ACCOUNT && row.place.is_inside(&cx.place))
        .filter_map(|(_, row)| row.read_in_form::<AccountRow>().ok())
        .map(|row| AccountSeen { account: account_id(&row.project), project: row.project })
        .collect();
    answer(&accounts, Batch::new())
}

impl CompiledBody for GceBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("the pack {PACK} has no verb {name}")))?;
        let args = read_input(verb, &cx.place, input)?.args;
        match name {
            n if n == &verbs::QUOTE => quote(cx, view, read(&args, "the quote's ask")?),
            n if n == &verbs::UP => up(cx, view, core, rent::read_whole(&args).ok_or_else(|| unreadable("the start's ask"))?),
            n if n == &verbs::DOWN => down(cx, view, core, rent::read_whole(&args).ok_or_else(|| unreadable("the end's ask"))?),
            n if n == &verbs::LOOK_UP => look_up(cx, view, core, rent::read_whole(&args).ok_or_else(|| unreadable("the look-up's ask"))?),
            n if n == &verbs::BOX_OUTCOME => outcome(cx, view, core, read(&args, "the outcome told")?),
            n if n == &verbs::ACCOUNT_CONNECT => connect(cx, view, read(&args, "the connect's ask")?),
            n if n == &verbs::ACCOUNT_LIST => list(cx, view),
            n if n == &verbs::BOX_LIST => boxes(cx, view, core, read(&args, "the account asked")?),
            n if n == &verbs::BOX_SWEEP => sweep(cx, view, core),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the pack {PACK} has no entry {name}"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    /// The look-up of a create or a delete is the get of the box by its name. A create: the box there is the create
    /// taken; a 404 proves nothing (GCE documents no absence as proof that a create never arrived: it may be
    /// PENDING), so nobody can tell and the Owner is asked. A delete: 404 is the delete taken; the box still there is
    /// "not there", and the delete is sent again under its request id, which GCE treats as the same request.
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        match (operation, answer.status) {
            (op, 200..=299) if op == &ports::INSERT => LookUpVerdict::Taken(answer.clone()),
            (op, 404) if op == &ports::DELETE => LookUpVerdict::Taken(answer.clone()),
            (op, 200) if op == &ports::DELETE => LookUpVerdict::NotThere,
            _ => LookUpVerdict::CannotTell,
        }
    }
}
