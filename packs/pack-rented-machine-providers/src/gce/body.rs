//! The body of the GCE pack: the four entries of `gpu.rent`, the outcome of a create or a delete, the account.
//!
//! One create per box: the box's name is made from gpu-jobs' key, GCE is asked for it by name BEFORE any create,
//! the create carries a request id GCE keeps for a repeat, and an unknown outcome is looked up by the name, never
//! sent again blindly. Money is guarded before this body runs (gpu-jobs' hold, `gpu.rent.accounts`, the line's cap).

use super::classes::{self, ClassRow};
use super::declaration::declaration;
use super::forms::{AccountRow, AccountSeen, BoxRow, BoxStand, ConnectArgs};
use super::wire::{self, CreateRead, Seen};
use super::{PACK, keys, kinds, ports, purposes, verbs, words};
use crate::rent_port::{BOX_HAS_NO_END, RentDown, RentLookUp, RentQuoteAsk, RentState, RentTerms, RentUp};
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

fn account(cx: &ActContext, view: &dyn View, account: Id) -> Result<AccountRow, Refusal> {
    own_row::<AccountRow>(cx, view, &RowKey::by_id(kinds::ACCOUNT, account)).map(|(_, row)| row).ok_or_else(|| Refusal::new(words::NO_SUCH_ACCOUNT, "no GCE account of that id is connected here"))
}

/// The request with the account's kept login, bound to GCE's compute host alone.
fn with_login(mut request: RequestFrame, account: Id, row: &AccountRow) -> RequestFrame {
    request.login = Some(LoginUse { login: row.login, account, destination: Destination { host: wire::HOST.into(), subdomains: false } });
    request
}

/// One read outside: the far side's answer, whatever its status.
fn read_outside(core: &dyn CoreCalls, operation: Name, request: RequestFrame) -> Result<FarAnswer, Refusal> {
    let bytes = core.call_port(&PortCall::new(ports::COMPUTE, operation), &request.encode(), None).answered()?;
    FarAnswer::read(&bytes).ok_or_else(|| unreadable("GCE's answer"))
}

/// Where the box of a key stands at GCE: by its zone when this pack knows it, else found across the project's zones.
fn seen_at_gce(core: &dyn CoreCalls, account: Id, row: &AccountRow, name: &str, zone: Option<&str>) -> Result<Seen, Refusal> {
    Ok(match zone {
        Some(zone) => wire::read_get(&read_outside(core, ports::GET, with_login(wire::get(&row.project, zone, name), account, row))?),
        None => wire::read_find(&read_outside(core, ports::FIND, with_login(wire::find(&row.project, name), account, row))?, name),
    })
}

/// The state gpu-jobs is told, from what GCE says and what this pack asked for.
fn state_of(seen: &Seen, stand: Option<&BoxStand>, name: &str, rate: u64) -> RentState {
    match (seen, stand) {
        (_, Some(BoxStand::CreateRefused { word })) => RentState::Refused { word: word.clone() },
        (Seen::Box { running: true, zone }, _) => RentState::Up { resource: format!("{zone}/{name}"), rate, machine: None },
        // Stopped while its delete is out: on its way to gone.
        (Seen::Box { running: false, .. }, Some(BoxStand::DeleteAsked)) => RentState::Asked,
        // Stopped, and nobody here asked: GCE took it away (a spot box, or the end GCE enforces).
        (Seen::Box { running: false, .. }, _) => RentState::TakenAway,
        (Seen::NotThere, Some(BoxStand::CreateAsked)) => RentState::Asked,
        (Seen::NotThere, Some(BoxStand::Created)) => RentState::TakenAway,
        (Seen::NotThere, Some(BoxStand::DeleteAsked)) => RentState::Gone { billed_ms: None },
        (Seen::NotThere, None) => RentState::NotThere,
        (Seen::CannotTell, _) => RentState::CannotTell,
    }
}

fn box_key(key: Id) -> RowKey {
    RowKey::by_id(kinds::BOX, key)
}

/// The box row put at its own place (or the call's, for a new row), expecting what the view gave.
fn put_box(cx: &ActContext, key: Id, before: Option<&Row>, row: &BoxRow) -> Result<Batch, Refusal> {
    let at = box_key(key);
    let (expected, place) = before.map_or((Expected::Absent, cx.place), |stored| (Expected::Version(stored.version()), stored.place));
    let draft = Draft::in_form(at.clone(), kinds::BOX, place, row).map_err(|_| unreadable("the box row"))?;
    Ok(Batch::new().expect(at, expected).put(draft))
}

fn class_rows(cx: &ActContext) -> Vec<ClassRow> {
    classes::rows(cx.settings.get(&keys::CLASSES))
}

fn quote(cx: &ActContext, view: &dyn View, ask: RentQuoteAsk) -> Result<Answer, Refusal> {
    account(cx, view, ask.account)?;
    let rows = class_rows(cx);
    let row = classes::pick(&rows, &ask.class, &ask.region, &ask.request).ok_or_else(|| Refusal::new(words::NO_SUCH_CLASS, format!("no row of {} offers that class at that region", keys::CLASSES)))?;
    let terms = RentTerms { class: row.class.clone(), region: row.region.clone(), rate: row.rate, startup_ms: row.startup_ms, teardown_ms: row.teardown_ms, rounding_ms: row.rounding_ms, provider_ends_box: row.ends, quoted_at: cx.at };
    answer(&terms, Batch::new())
}

fn up(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, ask: RentUp) -> Result<Answer, Refusal> {
    let gce = account(cx, view, ask.account)?;
    let name = wire::box_name(&ask.key);
    let known = own_row::<BoxRow>(cx, view, &box_key(ask.key));
    if let Some((_, row)) = &known {
        // The key's box was asked for already: find it, never make a second.
        if row.account != ask.account {
            return Err(Refusal::new(words::NO_SUCH_ACCOUNT, "the key's box was asked for under another account"));
        }
        if let BoxStand::CreateRefused { word } = &row.stand {
            return answer(&RentState::Refused { word: word.clone() }, Batch::new());
        }
        let seen = seen_at_gce(core, ask.account, &gce, &name, Some(&row.zone))?;
        return answer(&state_of(&seen, Some(&row.stand), &name, row.rate), Batch::new());
    }
    let rows = class_rows(cx);
    let class = classes::pick(&rows, &ask.class, &ask.region, &Default::default()).filter(|row| row.class == ask.class && row.region == ask.region);
    let class = class.ok_or_else(|| Refusal::new(words::NO_SUCH_CLASS, format!("no row of {} offers {} at {}", keys::CLASSES, ask.class, ask.region)))?;
    // CHOICE[GQ-4]: every create names an end GCE enforces; a class that cannot end a box creates nothing.
    let ends_at = wire::termination_time(ask.ends_at).filter(|_| class.ends && ask.ends_at.0 > cx.at.0);
    let Some(ends_at) = ends_at else { return answer(&RentState::Refused { word: BOX_HAS_NO_END }, Batch::new()) };
    let image = match cx.settings.get(&keys::BOOT_IMAGE) {
        Some(Value::Text(image)) if !image.trim().is_empty() => image.clone(),
        _ => return Err(Refusal::new(words::NO_BOOT_IMAGE, format!("no box is asked for until the Owner sets {}", keys::BOOT_IMAGE))),
    };
    let link = String::from_utf8(ask.link.clone()).map_err(|_| unreadable("the pairing link"))?;
    // Find before create: a box of this name may stand from an act whose row this machine does not hold.
    let seen = seen_at_gce(core, ask.account, &gce, &name, Some(&class.zone))?;
    let mut row = BoxRow { account: ask.account, name: name.clone(), zone: class.zone.clone(), class: class.class.clone(), region: class.region.clone(), rate: class.rate, stand: BoxStand::Created, act: cx.act, at: cx.at };
    match seen {
        Seen::NotThere => {}
        Seen::Box { .. } => return answer(&state_of(&seen, Some(&BoxStand::Created), &name, class.rate), put_box(cx, ask.key, None, &row)?),
        Seen::CannotTell => return answer(&RentState::CannotTell, Batch::new()),
    }
    let ask_gce = wire::BoxAsk { project: &gce.project, zone: &class.zone, name: &name, machine_type: &class.class, image: &image, spot: class.spot, ends_at: &ends_at, tag: &wire::vault_tag(&cx.place), link: &link, request_id: &wire::request_id(&[b"insert", ask.key.as_bytes()]) };
    // NOT PASSED G103/MW-1: the create is an effect journalled with this act; its outcome settles at `box.outcome`.
    core.call_port(&PortCall::new(ports::COMPUTE, ports::INSERT), &with_login(wire::insert(&ask_gce), ask.account, &gce).encode(), None).journalled()?;
    row.stand = BoxStand::CreateAsked;
    answer(&RentState::Asked, put_box(cx, ask.key, None, &row)?)
}

fn look_up(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, ask: RentLookUp) -> Result<Answer, Refusal> {
    let gce = account(cx, view, ask.account)?;
    let name = wire::box_name(&ask.key);
    let known = own_row::<BoxRow>(cx, view, &box_key(ask.key)).map(|(_, row)| row);
    if let Some(BoxStand::CreateRefused { word }) = known.as_ref().map(|row| &row.stand) {
        return answer(&RentState::Refused { word: word.clone() }, Batch::new());
    }
    let seen = seen_at_gce(core, ask.account, &gce, &name, known.as_ref().map(|row| row.zone.as_str()))?;
    answer(&state_of(&seen, known.as_ref().map(|row| &row.stand), &name, known.as_ref().map_or(0, |row| row.rate)), Batch::new())
}

fn down(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, ask: RentDown) -> Result<Answer, Refusal> {
    let gce = account(cx, view, ask.account)?;
    let name = wire::box_name(&ask.key);
    let known = own_row::<BoxRow>(cx, view, &box_key(ask.key));
    // The resource gpu-jobs hands back is a wish: the box is the key's, found by its name.
    let seen = seen_at_gce(core, ask.account, &gce, &name, known.as_ref().map(|(_, row)| row.zone.as_str()))?;
    let zone = match seen {
        Seen::NotThere => {
            // GCE says no box of that name stands: gone. The row goes with it.
            let batch = known.map_or_else(Batch::new, |(stored, _)| Batch::new().expect(box_key(ask.key), Expected::Version(stored.version())).delete(box_key(ask.key)));
            return answer(&RentState::Gone { billed_ms: None }, batch);
        }
        Seen::CannotTell => return answer(&RentState::CannotTell, Batch::new()),
        Seen::Box { zone, .. } => zone,
    };
    let request_id = wire::request_id(&[b"delete", ask.key.as_bytes(), cx.act.as_bytes()]);
    core.call_port(&PortCall::new(ports::COMPUTE, ports::DELETE), &with_login(wire::delete(&gce.project, &zone, &name, &request_id), ask.account, &gce).encode(), None).journalled()?;
    let (before, row) = match known {
        Some((stored, row)) => (Some(stored), BoxRow { stand: BoxStand::DeleteAsked, act: cx.act, at: cx.at, zone, ..row }),
        None => (None, BoxRow { account: ask.account, name, zone, class: String::new(), region: String::new(), rate: 0, stand: BoxStand::DeleteAsked, act: cx.act, at: cx.at }),
    };
    answer(&RentState::Asked, put_box(cx, ask.key, before.as_ref(), &row)?)
}

/// The outcome of a create or a delete, told once: the box row whose act it is settles from GCE's answer.
fn outcome(view: &dyn View, told: OutcomeTold) -> Result<Answer, Refusal> {
    let found = view.scan(&kinds::BOX, b"").into_iter().find_map(|(key, row)| {
        let value = row.read_in_form::<BoxRow>().ok().filter(|value| value.act == told.act)?;
        Some((RowKey::new(kinds::BOX, key), row, value))
    });
    let Some((key, stored, mut row)) = found else { return answer(&(), Batch::new()) };
    let gce_answer = match &told.outcome {
        OutsideOutcome::Sent { answer } => Some(FarAnswer::read(answer).ok_or_else(|| unreadable("the outcome's answer"))?),
        _ => None,
    };
    let next = match (&row.stand, &told.outcome, gce_answer) {
        (BoxStand::CreateAsked, OutsideOutcome::Sent { .. }, Some(far)) => match wire::read_create(&far) {
            CreateRead::Taken => Some(BoxStand::Created),
            CreateRead::Refused(word) => Some(BoxStand::CreateRefused { word }),
            CreateRead::CannotTell => None,
        },
        // It did not happen: the word it failed with is told on (the core's, such as a paid request without its hold).
        (BoxStand::CreateAsked, OutsideOutcome::Failed { word }, _) => Some(BoxStand::CreateRefused { word: word.clone() }),
        // A delete GCE answered 404 to: the box is not there.
        (BoxStand::DeleteAsked, OutsideOutcome::Sent { .. }, Some(far)) if far.status == 404 => {
            return answer(&(), Batch::new().expect(key.clone(), Expected::Version(stored.version())).delete(key));
        }
        (BoxStand::DeleteAsked, OutsideOutcome::Failed { .. }, _) => Some(BoxStand::Created),
        // Not confirmed, or a delete taken and not yet done: the next look-up asks GCE.
        _ => None,
    };
    let Some(stand) = next else { return answer(&(), Batch::new()) };
    row.stand = stand;
    let draft = Draft::in_form(key.clone(), kinds::BOX, stored.place, &row).map_err(|_| unreadable("the box row"))?;
    answer(&(), Batch::new().expect(key, Expected::Version(stored.version())).put(draft))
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
            n if n == &verbs::UP => up(cx, view, core, read(&args, "the start's ask")?),
            n if n == &verbs::DOWN => down(cx, view, core, read(&args, "the end's ask")?),
            n if n == &verbs::LOOK_UP => look_up(cx, view, core, read(&args, "the look-up's ask")?),
            n if n == &verbs::BOX_OUTCOME => outcome(view, read(&args, "the outcome told")?),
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
