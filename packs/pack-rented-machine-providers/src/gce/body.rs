//! The body of the GCE pack: the four entries of `gpu.rent`, the outcome of a create or a delete, the account.
//!
//! This pack keeps NO row of a box (the one state of a box is gpu-jobs'): each entry is values in, requests out.
//! One create per box: the box's name and the create's request id are made from gpu-jobs' key; GCE is asked for the
//! box by its name and OUR LABELS, then for the operation of that request id, BEFORE any create; a box without our
//! labels is never adopted nor deleted. Money is guarded before this body runs (gpu-jobs' hold, `gpu.rent.accounts`,
//! the line's cap).

use super::classes::{self, ClassRow};
use super::declaration::declaration;
use super::forms::{AccountRow, AccountSeen, ConnectArgs};
use super::wire::{self, Labels, Operation, Seen};
use super::{PACK, keys, kinds, ports, purposes, verbs, words};
use crate::rent_port::{BOX_HAS_NO_END, RentDown, RentLookUp, RentQuoteAsk, RentState, RentTerms, RentUp};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::secret::Destination;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint, LoginUse, LookUpVerdict, OutcomeTold, Pin, PortCall, RequestFrame, read_input};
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

/// Where the box of a key stands at GCE: by its zone when the caller hands it, else found across the project's zones.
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

/// The rate of a box of `class` at `zone`, from the classes rows; 0 when no row offers it any more.
fn rate_of(cx: &ActContext, class: &str, zone: &str) -> u64 {
    class_rows(cx).iter().find(|row| row.class == class && row.zone == zone).map_or(0, |row| row.rate)
}

/// A box of the key's name that does not carry our labels: reported, never adopted, never deleted.
const UNKNOWN_BOX: RentState = RentState::Refused { word: words::UNKNOWN_BOX };

/// What a box of ours that GCE holds says.
fn state_of_box(cx: &ActContext, name: &str, zone: &str, class: &str, running: bool) -> RentState {
    match running {
        true => RentState::Up { resource: format!("{zone}/{name}"), rate: rate_of(cx, class, zone), machine: None },
        // Stopped, and nobody asked for its delete: GCE took it away (a spot box, or the end GCE enforces).
        false => RentState::TakenAway,
    }
}

/// The quote binds the class and the ZONE: the terms' `region` is the zone the box is then made in.
fn quote(cx: &ActContext, view: &dyn View, ask: RentQuoteAsk) -> Result<Answer, Refusal> {
    account(cx, view, ask.account)?;
    let rows = class_rows(cx);
    let row = classes::pick(&rows, &ask.class, &ask.region, &ask.request).ok_or_else(|| Refusal::new(words::NO_SUCH_CLASS, format!("no row of {} offers that class at that region", keys::CLASSES)))?;
    let kept_disk_rate = Some(row.disk_rate).filter(|rate| *rate > 0);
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
    // quoted rate: a row changed since the quote rents nothing.
    let rows = class_rows(cx);
    let class = rows.iter().find(|row| row.class == terms.class && row.zone == terms.region && row.rate == terms.rate);
    let class = class.ok_or_else(|| Refusal::new(words::NO_SUCH_CLASS, format!("no row of {} offers {} at the zone {} at the quoted rate", keys::CLASSES, terms.class, terms.region)))?;
    // CHOICE[GQ-4]: every create names an end GCE enforces; terms that cannot end a box create nothing.
    let ends_at = wire::termination_time(ask.ends_at).filter(|_| terms.provider_ends_box && wire::end_is_enforceable(cx.at, ask.ends_at));
    let Some(ends_at) = ends_at else { return answer(&RentState::Refused { word: BOX_HAS_NO_END }, Batch::new()) };
    let image = match cx.settings.get(&keys::BOOT_IMAGE) {
        Some(Value::Text(image)) if !image.trim().is_empty() => image.clone(),
        _ => return Err(Refusal::new(words::NO_BOOT_IMAGE, format!("no box is asked for until the Owner sets {}", keys::BOOT_IMAGE))),
    };
    let link = String::from_utf8(ask.link.clone()).map_err(|_| unreadable("the pairing link"))?;
    // Find before create, by the name AND our labels: a box of the key may stand from an earlier act.
    let state = match seen_at_gce(core, &gce, &name, Some(&class.zone))? {
        Seen::Box { zone, running: true, .. } => RentState::Up { resource: format!("{zone}/{name}"), rate: terms.rate, machine: None },
        Seen::Box { .. } => RentState::TakenAway,
        Seen::NotOurs => UNKNOWN_BOX,
        Seen::CannotTell => RentState::CannotTell,
        // No box: our create may be out, done or refused; only no operation of the key's id lets a create leave.
        Seen::NotThere => match operation(core, &gce, &insert_id(&ask.key))? {
            Operation::NotDone => RentState::Asked,
            Operation::Failed(word) => RentState::Refused { word },
            Operation::Done => RentState::TakenAway,
            Operation::CannotTell => RentState::CannotTell,
            Operation::None => {
                let ask_gce = wire::BoxAsk { project: &gce.row.project, zone: &class.zone, name: &name, machine_type: &class.class, image: &image, spot: class.spot, ends_at: &ends_at, labels: &gce.labels, link: &link, request_id: &insert_id(&ask.key) };
                // NOT PASSED G103/MW-1: the create is a paid effect journalled with this act; it leaves under a hold.
                core.call_port(&PortCall::new(ports::COMPUTE, ports::INSERT), &gce.login(wire::insert(&ask_gce)).encode(), None).journalled()?;
                RentState::Asked
            }
        },
    };
    answer(&state, Batch::new())
}

/// The box of a key that GCE does not hold: asked while a create of ours is not done; gone after our delete is
/// done; taken away after our create was done and no delete of ours was; not there when nothing of ours was asked.
fn absent(core: &dyn CoreCalls, gce: &Gce, key: &Id) -> Result<RentState, Refusal> {
    Ok(match operation(core, gce, &insert_id(key))? {
        Operation::NotDone => RentState::Asked,
        Operation::Failed(word) => RentState::Refused { word },
        Operation::CannotTell => RentState::CannotTell,
        Operation::None => RentState::NotThere,
        Operation::Done => match operation(core, gce, &delete_id(key))? {
            Operation::Done => RentState::Gone { billed_ms: None },
            Operation::NotDone => RentState::Asked,
            Operation::None | Operation::Failed(_) => RentState::TakenAway,
            Operation::CannotTell => RentState::CannotTell,
        },
    })
}

fn look_up(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, ask: RentLookUp) -> Result<Answer, Refusal> {
    let gce = Gce::of(cx, view, ask.account, &ask.key)?;
    let name = wire::box_name(&ask.key);
    let state = match seen_at_gce(core, &gce, &name, None)? {
        Seen::Box { zone, class, running: false } => match operation(core, &gce, &delete_id(&ask.key))? {
            // Stopped while our delete is out: on its way to gone.
            Operation::NotDone => RentState::Asked,
            _ => state_of_box(cx, &name, &zone, &class, false),
        },
        Seen::Box { zone, class, running } => state_of_box(cx, &name, &zone, &class, running),
        Seen::NotOurs => UNKNOWN_BOX,
        Seen::CannotTell => RentState::CannotTell,
        Seen::NotThere => absent(core, &gce, &ask.key)?,
    };
    answer(&state, Batch::new())
}

/// The zone of the resource gpu-jobs hands back (`<zone>/<name>`), when it names this key's box.
fn zone_of(resource: Option<&str>, name: &str) -> Option<String> {
    let (zone, named) = resource?.split_once('/')?;
    (named == name && wire::plain_segment(zone)).then(|| zone.to_string())
}

fn down(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, ask: RentDown) -> Result<Answer, Refusal> {
    let gce = Gce::of(cx, view, ask.account, &ask.key)?;
    let name = wire::box_name(&ask.key);
    let state = match seen_at_gce(core, &gce, &name, zone_of(ask.resource.as_deref(), &name).as_deref())? {
        // Deletes nothing it has not verified as ours by its labels.
        Seen::NotOurs => UNKNOWN_BOX,
        Seen::CannotTell => RentState::CannotTell,
        // No box: gone only when no create or delete of ours is still out (a 404 is no proof while one is).
        Seen::NotThere => match absent(core, &gce, &ask.key)? {
            RentState::Asked => RentState::Asked,
            RentState::CannotTell => RentState::CannotTell,
            _ => RentState::Gone { billed_ms: None },
        },
        Seen::Box { zone, .. } => match operation(core, &gce, &delete_id(&ask.key))? {
            Operation::NotDone => RentState::Asked,
            Operation::CannotTell => RentState::CannotTell,
            _ => {
                core.call_port(&PortCall::new(ports::COMPUTE, ports::DELETE), &gce.login(wire::delete(&gce.row.project, &zone, &name, &delete_id(&ask.key))).encode(), None).journalled()?;
                RentState::Asked
            }
        },
    };
    answer(&state, Batch::new())
}

/// The outcome of a create or a delete, told once. This pack keeps no row: what GCE did is read again by the
/// request's id at the next look-up.
fn outcome(told: OutcomeTold) -> Result<Answer, Refusal> {
    let _ = told;
    answer(&(), Batch::new())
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
            n if n == &verbs::UP => up(cx, view, core, RentUp::read(&args).ok_or_else(|| unreadable("the start's ask"))?),
            n if n == &verbs::DOWN => down(cx, view, core, read(&args, "the end's ask")?),
            n if n == &verbs::LOOK_UP => look_up(cx, view, core, read(&args, "the look-up's ask")?),
            n if n == &verbs::BOX_OUTCOME => outcome(read(&args, "the outcome told")?),
            n if n == &verbs::ACCOUNT_CONNECT => connect(cx, view, read(&args, "the connect's ask")?),
            n if n == &verbs::ACCOUNT_LIST => list(cx, view),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the pack {PACK} has no entry {name}"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    /// The look-up of a create or a delete is the get of the box by its name. A create: the box there is the create
    /// taken; 404 is "not there", and a send again is safe because GCE refuses a second box of the same name (409)
    /// and keeps the request id. A delete: 404 is the delete taken; the box still there is "not there", and the
    /// delete is sent again.
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        match (operation, answer.status) {
            (op, _) if op == &ports::INSERT => LookUpVerdict::by_status(answer),
            (op, 404) if op == &ports::DELETE => LookUpVerdict::Taken(answer.clone()),
            (op, 200) if op == &ports::DELETE => LookUpVerdict::NotThere,
            _ => LookUpVerdict::CannotTell,
        }
    }
}
