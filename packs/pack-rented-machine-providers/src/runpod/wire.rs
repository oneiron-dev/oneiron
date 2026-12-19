//! The RunPod wire of this filler, and its money math. Pure: values in, values out.
//!
//! RunPod is asked three things. ONE GET, the snapshot (`/v1/snapshot`): its `catalogue` (rows
//! `{class, region, cents}`, a listed rate in cents an hour), `expires` (the moment the snapshot
//! holds until, ms since the epoch), `end` (RunPod's guarantee that it ends a pod at its `stopAt`),
//! the verified `balance` in cents, the account's `pods` (`{account, key, id, rate}`) and its
//! `bills` (`{id, cents}`). ONE paid POST (`/v1/pods`) makes a pod under RunPod's idempotency key
//! `(account, key)`: a repeat of it makes no second pod. ONE DELETE ends the pod that the last part
//! of its path names. No request carries a login: this filler connects no account (PACK.md).

use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::{FarAnswer, LookUpFrame, LookUpVerdict, RequestFrame};
use serde::{Deserialize, Serialize};

/// The host every request of this wire goes to.
pub const HOST: &str = "rest.runpod.io";
const SNAPSHOT: &str = "/v1/snapshot";
const PODS: &str = "/v1/pods";

/// The table of request classes of this wire: one row per request it shapes.
pub fn requests() -> RequestTable {
    let shape = |method: &str, path: &str, class| RequestShape {
        host: HOST.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    RequestTable {
        shapes: vec![
            shape("GET", SNAPSHOT, RequestClass::Read),
            shape("POST", PODS, RequestClass::Pay),
            shape("DELETE", "/v1/pods/*", RequestClass::Write),
        ],
    }
}

/// One row of RunPod's catalogue: a class at a region and its listed rate, in cents an hour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub class: String,
    pub region: String,
    pub cents: u64,
}

/// A pod of the account as the snapshot lists it: the idempotency key it was made under, RunPod's
/// id of it, and the rate RunPod bills it at, in cents an hour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pod {
    pub account: String,
    pub key: String,
    pub id: String,
    pub rate: u64,
}

/// What RunPod billed for a pod, in cents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bill {
    pub id: String,
    pub cents: u64,
}

fn null_as_empty<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(de)?.unwrap_or_default())
}

/// The one GET's answer. A field RunPod leaves out reads as absent, and the body refuses on it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(default, deserialize_with = "null_as_empty")]
    pub catalogue: Vec<Listing>,
    pub expires: Option<u64>,
    pub end: Option<bool>,
    pub balance: Option<u64>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub pods: Vec<Pod>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub bills: Vec<Bill>,
}

impl Snapshot {
    /// The snapshot a 2xx answer holds; `None` for another status or a body that is not one.
    pub fn read(answer: &FarAnswer) -> Option<Snapshot> {
        let taken = (200..300).contains(&answer.status);
        taken
            .then(|| serde_json::from_slice(&answer.body).ok())
            .flatten()
    }

    /// The pod of RunPod's idempotency key `(account, key)`, and of the stored id when one is kept.
    pub fn pod(&self, account: &str, key: &str, id: Option<&str>) -> Option<&Pod> {
        self.pods.iter().find(|pod| {
            pod.account == account
                && pod.key == key
                && plain_id(&pod.id)
                && id.is_none_or(|stored| pod.id == stored)
        })
    }

    /// The cents RunPod billed for the pod `id`, once it billed it.
    pub fn bill(&self, id: &str) -> Option<u64> {
        self.bills
            .iter()
            .find(|bill| bill.id == id)
            .map(|bill| bill.cents)
    }
}

/// The query of the snapshot: the account, and the one idempotency key RunPod then lists alone.
fn asked_of(account: &str, key: Option<&str>) -> Vec<(String, String)> {
    let key = key.map(|key| ("key".to_string(), key.to_string()));
    let account = ("account".to_string(), account.to_string());
    std::iter::once(account).chain(key).collect()
}

/// The one GET: RunPod's snapshot of the account; with `key`, the pods of that key alone.
pub fn snapshot(account: &str, key: Option<&str>) -> RequestFrame {
    RequestFrame {
        host: HOST.into(),
        method: "GET".into(),
        path: SNAPSHOT.into(),
        query: asked_of(account, key),
        ..RequestFrame::default()
    }
}

/// The look-up of a create or an end whose send ended unknown: the snapshot of its key.
fn by_key(account: &str, key: &str) -> LookUpFrame {
    LookUpFrame {
        method: "GET".into(),
        path: SNAPSHOT.into(),
        query: asked_of(account, Some(key)),
        headers: Vec::new(),
    }
}

/// The paid POST's body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Create {
    pub account: String,
    pub key: String,
    pub class: String,
    pub region: String,
    /// The absolute end, ms since the epoch: RunPod stops the pod then, however late it booted.
    #[serde(rename = "stopAt")]
    pub stop_at: u64,
    pub package: String,
    #[serde(rename = "gpuCount")]
    pub gpu_count: u64,
    #[serde(rename = "scratchGiB")]
    pub scratch_gib: u64,
    /// The pod streams the bytes the run must bring home as it makes them.
    pub stream: bool,
}

/// The create of a pod: the paid POST with empty headers and query, and look-up by key.
pub fn create(ask: &Create) -> RequestFrame {
    RequestFrame {
        host: HOST.into(),
        method: "POST".into(),
        path: PODS.into(),
        body: serde_json::to_vec(ask).expect("a create is plain data"),
        look_up: Some(by_key(&ask.account, &ask.key)),
        ..RequestFrame::default()
    }
}

/// The end of the pod `id`; `None` for an id that cannot stand as the last part of a path.
pub fn end(id: &str, account: &str, key: &str) -> Option<RequestFrame> {
    plain_id(id).then(|| RequestFrame {
        host: HOST.into(),
        method: "DELETE".into(),
        path: format!("{PODS}/{id}"),
        look_up: Some(by_key(account, key)),
        ..RequestFrame::default()
    })
}

/// A pod id that stands as one plain part of a path: letters, digits, `-`, `_` and `.`.
pub fn plain_id(id: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    !id.is_empty() && id != "." && id != ".." && id.bytes().all(plain)
}

/// RunPod's answer to the POST: the pod it made, or holds already under the same key.
#[derive(Deserialize)]
struct Made {
    #[serde(alias = "resource", alias = "podId", alias = "pod_id")]
    id: String,
    account: Option<String>,
    key: Option<String>,
}

/// The id of the pod a create's answer names: RunPod's answer to the POST, or the snapshot the
/// look-up of its key found.
pub fn created(answer: &FarAnswer, account: &str, key: &str) -> Option<String> {
    if !(200..300).contains(&answer.status) {
        return None;
    }
    let made = serde_json::from_slice::<Made>(&answer.body)
        .ok()
        .filter(|made| {
            made.account.as_deref().is_none_or(|a| a == account)
                && made.key.as_deref().is_none_or(|k| k == key)
        })
        .map(|made| made.id);
    let found = || Some(Snapshot::read(answer)?.pod(account, key, None)?.id.clone());
    made.or_else(found).filter(|id| plain_id(id))
}

/// The look-up of a create: its key's pod listed is the create taken; otherwise nobody can tell,
/// so the create is never sent a second time and restart correlates by the original key.
pub fn create_looked_up(answer: &FarAnswer) -> LookUpVerdict {
    match Snapshot::read(answer) {
        Some(snapshot) if !snapshot.pods.is_empty() => LookUpVerdict::Taken(answer.clone()),
        _ => LookUpVerdict::CannotTell,
    }
}

/// The look-up of an end: an empty pod list is the end taken; otherwise nobody can tell
/// without filtering by key, so the outcome and guard reconcile against a live snapshot.
pub fn end_looked_up(answer: &FarAnswer) -> LookUpVerdict {
    match Snapshot::read(answer) {
        Some(snapshot) if snapshot.pods.is_empty() => LookUpVerdict::Taken(answer.clone()),
        _ => LookUpVerdict::CannotTell,
    }
}

/// Scratch disk size in GiB from `Request.disk_mib`: `ceil(disk_mib / 1024)` (`0` when `0`).
pub fn scratch_gib(disk_mib: u64) -> u64 {
    disk_mib.div_ceil(1024)
}

/// Startup: the boot (0.25 h) and the pull of the package (0.35 h).
pub const STARTUP_MS: u64 = 2_160_000;
/// Teardown (0.15 h).
pub const TEARDOWN_MS: u64 = 540_000;
/// The quote-to-end overhead, startup plus teardown (0.75 h): the run is the span less it.
pub const OVERHEAD_MS: u64 = STARTUP_MS + TEARDOWN_MS;

const HOUR_MS: u128 = 3_600_000;
/// The rates below are in hundred-thousandths of a cent an hour, so that every margin is whole.
const PER_CENT: u128 = 100_000;

/// The rate charged against the policy: the listed rate plus 5 %, plus a cent an hour, plus 0.014
/// cent an hour for each GiB of scratch ($0.00014), in hundred-thousandths of a cent an hour.
fn charged(listed: u64, scratch_gib: u64) -> u128 {
    u128::from(listed) * 105_000 + 100_000 + u128::from(scratch_gib) * 1_400
}

fn whole(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// The opening amount of a lease, in cents: the charged rate over the whole span from the quote to
/// the end, rounded up to the cent, plus one cent. 100 cents an hour, 40 GiB and a run of 0.5 h:
/// `ceil((1 × 1.05 + 0.01 + 40 × 0.00014) × (0.5 + 0.25 + 0.35 + 0.15)) + 1` = 135 cents.
pub fn opening(listed: u64, scratch_gib: u64, span_ms: u64) -> u64 {
    let units = charged(listed, scratch_gib).saturating_mul(u128::from(span_ms));
    whole(units.div_ceil(HOUR_MS * PER_CENT)).saturating_add(1)
}

/// What a lease books, in cents: at least the opening plus 5 % and two cents, rounded up (135:
/// 144).
pub fn booked(opening: u64) -> u64 {
    whole((u128::from(opening) * 105 + 200).div_ceil(100))
}

/// The port's rate for a listed rate: per second, in whole cents, rounded up, never 0 for a priced
/// row.
pub fn rate_per_second(listed: u64, scratch_gib: u64) -> u64 {
    whole(charged(listed, scratch_gib).div_ceil(PER_CENT * 3_600))
}

/// True for a pod RunPod bills above its listed rate plus 5 % and a cent an hour: it is stopped.
pub fn overpriced(listed: u64, billed: u64) -> bool {
    u128::from(billed) * 100 > u128::from(listed) * 105 + 100
}

/// What the caller and the policy let a listing be.
pub struct Wanted<'a> {
    /// The caller's explicit classes in caller order; `None`: wildcard (`""` or `"any"`).
    classes: Option<Vec<&'a str>>,
    region: Option<&'a str>,
    /// The allow-list of classes the policy permits; `None`: all classes allowed.
    permit: Option<&'a [String]>,
    /// The highest listed rate taken, in cents an hour; `None`: no bound of that kind.
    rate_cents: Option<u64>,
}

/// A text that names something: neither empty nor `any`.
fn named(text: &str) -> Option<&str> {
    let text = text.trim();
    (!text.is_empty() && text != "any").then_some(text)
}

impl<'a> Wanted<'a> {
    /// `class`: `""` or `"any"` (provider picks lowest eligible rate), or an explicit `,`-separated
    /// list in caller order; `region`: `""` or `"any"`, or one region.
    pub fn of(
        class: &'a str,
        region: &'a str,
        permit: Option<&'a [String]>,
        rate_cents: Option<u64>,
    ) -> Wanted<'a> {
        let parts = |list: &'a str| list.split(',').map(str::trim).filter(|c| !c.is_empty());
        let classes = named(class)
            .map(|raw| parts(raw).collect::<Vec<_>>())
            .filter(|list| !list.is_empty() && list.as_slice() != ["any"]);
        Wanted {
            classes,
            region: named(region),
            permit,
            rate_cents,
        }
    }

    /// A listing the caller and the policy name, whatever its rate.
    fn names(&self, listing: &Listing) -> bool {
        let class = listing.class.as_str();
        self.classes
            .as_ref()
            .is_none_or(|list| list.contains(&class))
            && self.region.is_none_or(|region| region == listing.region)
            && self
                .permit
                .is_none_or(|permit| permit.iter().any(|p| p == class))
    }

    /// A listing that can be rented: named, priced (0 is unpriced), not above the highest rate
    /// taken.
    fn eligible(&self, listing: &Listing) -> bool {
        let taken = self.rate_cents.is_none_or(|most| listing.cents <= most);
        self.names(listing) && listing.cents > 0 && taken
    }

    /// The order candidates are tried in: for an explicit caller class list, caller order; for a
    /// wildcard (`""` or `"any"`), lowest eligible listed rate with deterministic tie-break by
    /// `class`, then `region`. `policy.classes` is an allow-list only, never an ordering.
    fn rank(&self, listing: &Listing) -> (usize, u64, String, String) {
        let class = listing.class.as_str();
        let order = self
            .classes
            .as_ref()
            .and_then(|list| list.iter().position(|c| *c == class))
            .unwrap_or(0);
        (
            order,
            listing.cents,
            listing.class.clone(),
            listing.region.clone(),
        )
    }
}

/// The eligible candidates of a catalogue, in the order they are tried.
pub fn candidates(catalogue: &[Listing], wanted: &Wanted) -> Vec<Listing> {
    let mut found: Vec<Listing> = catalogue
        .iter()
        .filter(|l| wanted.eligible(l))
        .cloned()
        .collect();
    found.sort_by_key(|listing| wanted.rank(listing));
    found.dedup();
    found
}

/// True when a listing the caller and the policy name is listed at 0: unpriced, and refused.
pub fn unpriced(catalogue: &[Listing], wanted: &Wanted) -> bool {
    catalogue
        .iter()
        .any(|listing| listing.cents == 0 && wanted.names(listing))
}

/// The issuer's limits and facts, as the policy names them, in cents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The campaign ceiling, not clamped.
    pub owner_cents: u64,
    pub committed: u64,
    pub outstanding: u64,
    /// A narrower permission; `None`: none.
    pub permission: Option<u64>,
}

/// What this filler's own leases hold, ON TOP of the issuer's `committed` and `outstanding`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ledger {
    /// Open leases' booked cents, and closed leases' measured cents (booked until measured).
    pub committed: u64,
    /// Open leases' booked cents.
    pub open_booked: u64,
    /// The leases still open.
    pub open: u64,
    /// Every lease made, closed ones included.
    pub made: u64,
}

impl Ledger {
    /// The ledger with one more lease: open with its booking, or closed with what it measured.
    pub fn with(self, open: bool, booked: u64, measured: Option<u64>) -> Ledger {
        let (spent, held) = if open {
            (booked, booked)
        } else {
            (measured.unwrap_or(booked), 0)
        };
        Ledger {
            committed: self.committed.saturating_add(spent),
            open_booked: self.open_booked.saturating_add(held),
            open: self.open + u64::from(open),
            made: self.made + 1,
        }
    }
}

/// What the ceiling and the permission leave, in cents, before any balance is read:
/// `min(owner_cents - (committed + the filler's committed), any narrower permission)`,
/// never below 0. At 0 nothing is asked of RunPod: no transfer to a zero-cap provider.
pub fn cap_room(limits: &Limits, own: &Ledger) -> u64 {
    let spent = limits.committed.saturating_add(own.committed);
    let cap = limits.owner_cents.saturating_sub(spent);
    limits
        .permission
        .map_or(cap, |permission| cap.min(permission))
}

/// The effective headroom, in cents: `min(owner_cents - (committed + the filler's committed),
/// balance - (outstanding + the filler's open bookings), any narrower permission)`, never below 0.
pub fn headroom(limits: &Limits, balance: u64, own: &Ledger) -> u64 {
    let held = limits.outstanding.saturating_add(own.open_booked);
    cap_room(limits, own).min(balance.saturating_sub(held))
}
