//! The warm trees on a machine's disks: what each takes, who holds it, and which may go to make room.
//!
//! A machine reports what it measured. One issuer makes the standing request: the home machine's Schedule, or the
//! Owner's own word. The machine reads the request back, checks every pick again and reclaims what still may go. The
//! vault itself removes nothing.
//!
//! One pure function, [`plan`], says what may go: for a dry run, for the request and for the check at service.

use super::super::body::{Call, answer, parted, refuse};
use super::snapshot::Stamp;
use super::{INVENTORY_FORM as PAGE_FORM, OLD_SAMPLE, WRONG_MACHINE};
use crate::forms::{OfferRow, OrderRow, names};
use crate::{PACK, effects, fit, keys, kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Expected, KindDecl, RowKey, Shape};
use core_pack_api::{Answer, Declaration, FormWalker, Undo, VerbDecl};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// A machine reports the warm trees it measured.
pub const REPORT: Name = Name::new("gpu.cache.report");
/// The trees of one machine, a page at a time.
pub const INVENTORY: Name = Name::new("gpu.cache.inventory");
/// What would go, for whoever may ask; and the Owner's standing request that it go. The Owner asks at the vault's
/// place, where the Schedule's request stands: the Gate holds a write to the place its act was judged at.
pub const PRUNE: Name = Name::new("gpu.cache.prune");
/// The Schedule's own turn: the standing request of every machine that has something to reclaim.
pub const MAINTAIN: Name = Name::new("gpu.cache.maintain");
/// A machine's last report, keyed by the machine.
pub const SAMPLE: Name = Name::new("gpu.cache.sample");
/// The request that stands for a machine, keyed by the machine.
pub const REQUEST: Name = Name::new("gpu.cache.request");

/// The most the trees of ONE volume may take, in MiB. The tighter of the vault's and the machine's value holds.
pub const CAP_MIB: Name = Name::new("gpu.cache.cap_mib");
/// How long after its last use a tree goes without any pressure. The longer value holds.
pub const IDLE_MS: Name = Name::new("gpu.cache.idle_ms");
/// How long after its last use or its making a tree stays whatever the pressure. The longer value holds.
pub const PROTECT_MS: Name = Name::new("gpu.cache.protect_ms");
/// How often a machine reports and the home machine looks. A report two of these old is stale.
pub const EVERY: Name = Name::new("gpu.cache.every");

/// Makes a tree's opaque key from the name an order wishes for: the vault is told no path and no name.
pub const KEY: Purpose = Purpose::new("gpu.cache_key");

const SAMPLE_FORM: Name = Name::new("gpu.form.cache_sample");
const INVENTORY_FORM: Name = Name::new("gpu.form.cache_inventory");
const PRUNE_FORM: Name = Name::new("gpu.form.cache_prune");
const PRUNED_FORM: Name = Name::new("gpu.form.cache_pruned");

const CAP: i64 = 150 * 1024;
const IDLE: i64 = 3 * 24 * 3_600_000;
const PROTECT: i64 = 6 * 3_600_000;
const CADENCE: u64 = 3_600_000;
const MIB: u64 = 1 << 20;

/// The key of the warm input `name`, the same on every machine and in every lane.
pub fn key(name: &str) -> Id {
    Id::of(KEY, &[name.as_bytes()])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    /// Being made: no job may use it yet.
    Filling,
    /// A warm input.
    Ready,
    /// What a reclaim that was cut short left on the disk: no job can use it, and it still takes room.
    Left,
}

/// One tree as its machine measured it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tree {
    pub key: Id,
    /// Which making of the tree this is. A tree made again under the same key is another generation.
    pub generation: u64,
    pub stage: Stage,
    /// The bytes its blocks take on the volume. `None`: it could not be measured whole.
    pub charge: Option<u64>,
    pub made_at: Moment,
    pub last_use: Moment,
    /// How often it was used.
    pub uses: u64,
    /// How many jobs use it now.
    pub live: u32,
    /// How many starts to come count on it.
    pub bookings: u32,
    /// Its machine never reclaims it: it holds model files.
    pub kept: bool,
}

/// One mapped template root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Root {
    pub id: Id,
    pub volume: Id,
    /// The place whose work it serves.
    pub lane: Place,
    /// `None`: the folder could not be read, or is not the one that was mapped. That is not "no trees".
    pub trees: Option<Vec<Tree>>,
}

/// What a look-up found of a reclaim whose outcome was never written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Found {
    Gone,
    Left,
    Untouched,
    /// The root was not there to look into.
    Unseen,
}

/// Why a pick was not reclaimed. Nothing was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Skip {
    /// The vault did not answer the machine's own key.
    Authority,
    /// The request does not stand as it was read: withdrawn, replaced, too old, or its author may ask no more.
    Withdrawn,
    /// `gpu.machine.execution` is not `on` there, or the carrier was stopped.
    Paused,
    /// The machine's last report is too old to act on.
    Stale,
    /// Not the tree that was picked: used since, made again, or not there.
    Changed,
    Held(Keep),
    /// Another holder has the fence that a use and a reclaim both take.
    Fenced,
    /// The folder is not the root that was mapped.
    Root,
}

/// What became of one pick on its machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    /// It is gone. `bytes`: what its removal gave back, as measured, not what the plan counted on.
    Freed {
        bytes: u64,
    },
    /// A pause or a fault cut the removal short after this much. The next report shows what still stands.
    Cut {
        bytes: u64,
    },
    Skipped(Skip),
    /// The machine stopped between the intent and the outcome. It looked, and did not try again.
    Unknown(Found),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    pub root: Id,
    pub key: Id,
    pub generation: u64,
    pub end: End,
}

/// What a machine did about the last request it served.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Served {
    pub request: Id,
    pub at: Moment,
    pub ended: Vec<Ended>,
}

/// The input of `gpu.cache.report`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    pub stamp: Stamp,
    pub roots: Vec<Root>,
    pub served: Option<Served>,
}

/// The Settings in force on the machine that reported, as read there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    pub cap_mib: u64,
    pub idle_ms: u64,
    pub protect_ms: u64,
    pub every_ms: u64,
    /// `gpu.machine.execution` is `on`. With any other value nothing is reclaimed there.
    pub reclaims: bool,
}

impl Policy {
    fn here(c: &Call) -> Policy {
        // A cadence is a period or a map of one. A wall time has no period: such a machine reports every hour.
        let every = c.setting(&EVERY).and_then(|cadence| {
            let period = cadence.as_map().and_then(|map| map.get("every_ms"));
            period.unwrap_or(cadence).as_int()
        });
        let execution = c.setting(&keys::MACHINE_EXECUTION).and_then(Value::as_name);
        Policy {
            cap_mib: c.setting_int(&CAP_MIB, CAP),
            idle_ms: c.setting_int(&IDLE_MS, IDLE),
            protect_ms: c.setting_int(&PROTECT_MS, PROTECT),
            every_ms: every.map_or(CADENCE, |ms| ms.max(0) as u64),
            reclaims: execution.is_some_and(|value| value.as_str() == fit::EXECUTION_ON),
        }
    }

    /// Two cadences, by the pack's one rule for a window over a cadence.
    fn stale_after(&self) -> u64 {
        fit::window_of(0, self.every_ms)
    }

    fn protected_until(&self, tree: &Tree) -> Moment {
        let since = tree.last_use.max(tree.made_at);
        Moment(since.0.saturating_add(self.protect_ms))
    }
}

/// Why a tree stays. When several hold, the first in this order is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Keep {
    /// A job uses it.
    Live,
    /// A start to come counts on it.
    Booked,
    Filling,
    /// The queue is not seen whole, or the report is stale: nobody can say that nothing wants it.
    Unseen,
    /// An open order wishes for it, whatever its lane.
    Wanted,
    /// Inside `gpu.cache.protect_ms`, or kept by its machine.
    Protected,
    Unmeasured,
    /// Nothing holds it. It was used lately and its volume is within the cap.
    Room,
}

/// Why a tree goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    /// What an earlier reclaim left of it.
    Left,
    /// Not used for `gpu.cache.idle_ms`.
    Idle,
    /// The least recently used of a volume over `gpu.cache.cap_mib`.
    Pressure,
}

/// A tree stays or goes, for one reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fate {
    Stays(Keep),
    Goes(Why),
}

/// A tree chosen to go, as the plan saw it. Only [`plan`] makes one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Pick {
    pub root: Id,
    pub key: Id,
    pub generation: u64,
    pub last_use: Moment,
    /// What the plan counts on. What comes back is measured after the reclaim ([`End::Freed`]).
    pub charge: u64,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub root: Id,
    pub volume: Id,
    pub tree: Tree,
    pub protected_until: Moment,
    pub fate: Fate,
}

/// One volume's account, over every root that lies on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Volume {
    pub id: Id,
    /// The bytes of the trees that were measured.
    pub charge: u64,
    /// False: a root or a tree on it could not be measured, so it takes more than `charge`.
    pub whole: bool,
    pub cap: u64,
    /// The bytes of the picks.
    pub goes: u64,
    /// How far over the cap it stays when every pick is gone, because the rest is held.
    pub shortfall: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub volumes: Vec<Volume>,
    /// Every tree, by volume, root, key and generation.
    pub trees: Vec<Listed>,
    /// In the order they go.
    pub picks: Vec<Pick>,
}

/// A tree that nothing holds. [`Free::of`] is the one way to get one and a [`Pick`] is made of nothing else, so no
/// pressure reaches a tree that is live, booked, being filled, wanted, protected or not seen whole.
struct Free<'a> {
    root: &'a Root,
    tree: &'a Tree,
    charge: u64,
}

impl<'a> Free<'a> {
    fn of(
        root: &'a Root,
        tree: &'a Tree,
        wanted: Option<&BTreeSet<Id>>,
        policy: &Policy,
        now: Moment,
    ) -> Result<Free<'a>, Keep> {
        if tree.live > 0 {
            return Err(Keep::Live);
        }
        if tree.bookings > 0 {
            return Err(Keep::Booked);
        }
        if tree.stage == Stage::Filling {
            return Err(Keep::Filling);
        }
        if wanted.ok_or(Keep::Unseen)?.contains(&tree.key) {
            return Err(Keep::Wanted);
        }
        if tree.kept || now < policy.protected_until(tree) {
            return Err(Keep::Protected);
        }
        let charge = tree.charge.ok_or(Keep::Unmeasured)?;
        Ok(Free { root, tree, charge })
    }

    /// Why it goes with no pressure at all.
    fn by_age(&self, policy: &Policy, now: Moment) -> Option<Why> {
        let idle = now.0.saturating_sub(self.tree.last_use.0) >= policy.idle_ms;
        match self.tree.stage {
            Stage::Left => Some(Why::Left),
            _ => idle.then_some(Why::Idle),
        }
    }

    /// The least recently used first, then by id: the same trees in any order give the same picks.
    fn rank(&self) -> (Moment, Id, Id, u64) {
        let tree = self.tree;
        (tree.last_use, tree.key, self.root.id, tree.generation)
    }

    fn pick(&self, why: Why) -> Pick {
        Pick {
            root: self.root.id,
            key: self.tree.key,
            generation: self.tree.generation,
            last_use: self.tree.last_use,
            charge: self.charge,
            why,
        }
    }
}

/// Which trees may go. Each volume is counted by itself. Every free tree that is idle goes; then, while the volume
/// is over its cap, the least recently used of the free ones. Pressure shortens the idle age and nothing else.
///
/// `wanted`: the keys that open orders wish for, of every lane. `None`: they are not all known, and nothing goes.
pub fn plan(roots: &[Root], wanted: Option<&BTreeSet<Id>>, policy: &Policy, now: Moment) -> Plan {
    let mut plan = Plan::default();
    let ids: BTreeSet<Id> = roots.iter().map(|root| root.volume).collect();
    for id in ids {
        let here = || roots.iter().filter(move |root| root.volume == id);
        let trees = || here().flat_map(|root| root.trees.iter().flatten().map(move |t| (root, t)));
        let charge = trees()
            .filter_map(|(_, tree)| tree.charge)
            .fold(0, u64::saturating_add);
        let cap = policy.cap_mib.saturating_mul(MIB);
        let list = |root: &Root, tree: &Tree, fate| Listed {
            root: root.id,
            volume: id,
            tree: tree.clone(),
            protected_until: policy.protected_until(tree),
            fate,
        };
        let mut free = Vec::new();
        for (root, tree) in trees() {
            match Free::of(root, tree, wanted, policy, now) {
                Ok(tree) => free.push(tree),
                Err(keep) => plan.trees.push(list(root, tree, Fate::Stays(keep))),
            }
        }
        // What goes by age counts first: pressure takes only what is still too much after it.
        free.sort_by_key(|tree| (tree.by_age(policy, now).is_none(), tree.rank()));
        let mut left = charge;
        for tree in free {
            let pressed = (left > cap).then_some(Why::Pressure);
            let why = tree.by_age(policy, now).or(pressed);
            let fate = why.map_or(Fate::Stays(Keep::Room), Fate::Goes);
            if let Fate::Goes(why) = fate {
                left = left.saturating_sub(tree.charge);
                plan.picks.push(tree.pick(why));
            }
            plan.trees.push(list(tree.root, tree.tree, fate));
        }
        plan.volumes.push(Volume {
            id,
            charge,
            whole: here().all(|root| root.trees.is_some())
                && trees().all(|(_, tree)| tree.charge.is_some()),
            cap,
            goes: charge - left,
            shortfall: left.saturating_sub(cap),
        });
    }
    plan.trees
        .sort_by_key(|t| (t.volume, t.root, t.tree.key, t.tree.generation));
    plan
}

/// A `gpu.cache.request` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// The act that wrote it. A machine tries a pick once under one id.
    pub id: Id,
    pub at: Moment,
    /// The Owner who asked, or this pack: the Schedule.
    pub by: Holder,
    /// The report it was made from.
    pub base: Stamp,
    /// The queue's cut: the open orders that held a tree of this machine when the picks were made. A machine whose
    /// copy lacks one of them does not see the queue whole, and reclaims nothing.
    pub cut: Vec<Id>,
    pub picks: Vec<Pick>,
}

/// The answer of `gpu.cache.inventory`. No answer at all: no report of the machine reaches the caller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    pub stamp: Stamp,
    pub age_ms: u64,
    pub stale: bool,
    /// The caller is shown the roots inside the place of the call and no others: sums and fates count those roots
    /// and the orders of that place alone. What another lane holds can still keep a tree that is shown to go.
    pub scoped: bool,
    pub policy: Policy,
    pub volumes: Vec<Volume>,
    /// How many trees there are to page through.
    pub count: u32,
    pub trees: Vec<Listed>,
    /// The request that stands, told to the Owner and to the machine itself.
    pub request: Option<Request>,
    pub served: Option<Served>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ask {
    /// Say what would go, and write nothing.
    DryRun,
    /// Ask the machine to reclaim it.
    MakeRoom,
    /// Take the request back. The Schedule asks again at its next turn; a larger cap is the lasting way.
    Withdraw,
}

/// The input of `gpu.cache.prune`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prune {
    pub machine: Id,
    pub ask: Ask,
}

/// The answer of `gpu.cache.prune`: the plan as the caller may see it, under [`Inventory`]'s rules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pruned {
    pub stamp: Stamp,
    pub stale: bool,
    pub scoped: bool,
    pub plan: Plan,
}

/// Leave to reclaim one tree. [`checked_prune`] alone gives it, and it reads from no bytes.
#[derive(Debug)]
pub struct Cleared<'a> {
    request: Id,
    pick: &'a Pick,
}

impl Cleared<'_> {
    pub fn request(&self) -> Id {
        self.request
    }
    pub fn pick(&self) -> &Pick {
        self.pick
    }
}

/// The check at service. `now` is what the machine's own key reads at this moment, so the Gate, the request, the
/// queue and the Settings are all asked again; `None` when its copy of the vault is not whole. `pick` is what the
/// request `request` held when it was first read.
pub fn checked_prune<'a>(
    request: Id,
    pick: &'a Pick,
    now: Option<&Inventory>,
) -> Result<Cleared<'a>, Skip> {
    let now = now
        .filter(|seen| !seen.scoped)
        .ok_or(Skip::Held(Keep::Unseen))?;
    if !now.policy.reclaims {
        return Err(Skip::Paused);
    }
    if now.stale {
        return Err(Skip::Stale);
    }
    let stands = |standing: &Request| standing.id == request && standing.picks.contains(pick);
    if !now.request.as_ref().is_some_and(stands) {
        return Err(Skip::Withdrawn);
    }
    let same = |t: &&Listed| {
        (t.root, t.tree.key, t.tree.generation) == (pick.root, pick.key, pick.generation)
            && t.tree.last_use == pick.last_use
    };
    match now.trees.iter().find(same).ok_or(Skip::Changed)?.fate {
        Fate::Goes(_) => Ok(Cleared { request, pick }),
        Fate::Stays(keep) => Err(Skip::Held(keep)),
    }
}

/// A `gpu.cache.sample` row.
#[derive(Serialize, Deserialize)]
struct Reported {
    sample: Sample,
    policy: Policy,
}

/// The orders that wish for each key.
type Claims = BTreeMap<Id, BTreeSet<Id>>;

/// One machine as a caller may see it. The cut to the caller's place comes before anything is counted or ranked.
struct Reading {
    sample: Sample,
    policy: Policy,
    age_ms: u64,
    scoped: bool,
    claims: Option<Claims>,
}

/// The machine calls for itself, and no body in between.
fn by_itself(c: &Call, machine: Id) -> bool {
    c.cx.actor == Holder::machine(machine) && !c.core.called_by_a_body()
}

/// `None`: the whole machine. The Owner, the machine itself and the pack's own job see that. Anyone else is cut to
/// the place of the call.
fn cut_of(c: &Call, machine: Id) -> Result<Option<Place>, Refusal> {
    let direct = !c.core.called_by_a_body();
    let whole =
        by_itself(c, machine) || (direct && (c.own || c.cx.actor_is_owner(&c.core.owners()?)));
    Ok((!whole).then_some(c.cx.place))
}

/// The last report, when the machine itself wrote it, on itself: its own Settings went into it.
fn reported(c: &Call, machine: Id) -> Option<Reported> {
    let row = c.view.get(&RowKey::by_id(SAMPLE, machine))?;
    let reported: Reported = row.read_in_form().ok()?;
    let writers = [
        row.stamp.who,
        row.stamp.machine,
        reported.sample.stamp.machine,
    ];
    (writers == [machine; 3]).then_some(reported)
}

/// What the open orders wish for, those of `inside` or of every lane. An order is open until its last attempt has
/// ended, so what runs and what is placed counts too. `None`: an open order does not read here.
fn claims(c: &Call, inside: Option<Place>) -> Option<Claims> {
    let mut claims = Claims::new();
    for (at, open) in c.view.scan(&kinds::OPEN, &[]) {
        if inside.is_some_and(|place| !open.place.is_inside(&place)) {
            continue;
        }
        let (id, _) = parted(&at)?;
        let order: OrderRow = order_row(c, id)?;
        for input in &order.wishes.warm {
            claims.entry(key(&input.name)).or_default().insert(id);
        }
    }
    Some(claims)
}

fn order_row(c: &Call, id: Id) -> Option<OrderRow> {
    let row = c.view.get(&RowKey::by_id(kinds::ORDER, id))?;
    row.read_in_form().ok()
}

impl Reading {
    fn of(c: &Call, machine: Id, cut: Option<Place>) -> Option<Reading> {
        let Reported {
            mut sample,
            mut policy,
        } = reported(c, machine)?;
        if let Some(place) = cut {
            sample.roots.retain(|root| root.lane.is_inside(&place));
            sample.served = None;
            if sample.roots.is_empty() {
                return None;
            }
        }
        // The machine's own Settings are live on it alone. Another machine takes them as they were reported.
        if by_itself(c, machine) {
            policy = Policy::here(c);
        }
        Some(Reading {
            age_ms: c.cx.at.0.saturating_sub(sample.stamp.at.0),
            scoped: cut.is_some(),
            claims: claims(c, cut),
            sample,
            policy,
        })
    }

    fn stale(&self) -> bool {
        self.age_ms > self.policy.stale_after()
    }

    fn plan(&self, now: Moment) -> Plan {
        let seen = self.claims.as_ref().filter(|_| !self.stale());
        let wanted: Option<BTreeSet<Id>> = seen.map(|claims| claims.keys().copied().collect());
        plan(&self.sample.roots, wanted.as_ref(), &self.policy, now)
    }

    /// The open orders that hold a tree here.
    fn queue_cut(&self) -> Vec<Id> {
        let trees = self
            .sample
            .roots
            .iter()
            .flat_map(|r| r.trees.iter().flatten());
        let keys: BTreeSet<Id> = trees.map(|tree| tree.key).collect();
        let claims = self.claims.iter().flatten();
        let held = claims.filter(|(key, _)| keys.contains(key));
        let orders: BTreeSet<Id> = held.flat_map(|(_, orders)| orders).copied().collect();
        orders.into_iter().collect()
    }

    /// The request to make now: none while the machine reclaims nothing, its report is stale or nothing would go.
    fn request(&self, c: &Call) -> Option<Request> {
        if !self.policy.reclaims || self.stale() {
            return None;
        }
        let picks = self.plan(c.cx.at).picks;
        (!picks.is_empty()).then(|| Request {
            id: c.cx.act,
            at: c.cx.at,
            by: c.cx.actor,
            base: self.sample.stamp.clone(),
            cut: self.queue_cut(),
            picks,
        })
    }
}

/// The request, while it stands: no older than a report may be, made under the membership of now, by the pack
/// itself or by someone who is still an Owner.
fn standing(c: &Call, machine: Id, reading: &Reading) -> Option<Request> {
    let row = c.view.get(&RowKey::by_id(REQUEST, machine))?;
    let request: Request = row.read_in_form().ok()?;
    let owners = c.core.owners().unwrap_or_default();
    let is_owner = |person| owners.contains(&person);
    let by_an_issuer =
        request.by == pack_holder(&PACK) || request.by.person_id().is_some_and(is_owner);
    let old = fit::window_passed(request.at, c.cx.at, reading.policy.stale_after());
    let joined_again = request.base.membership != reading.sample.stamp.membership;
    (by_an_issuer && !old && !joined_again).then_some(request)
}

fn report(c: &Call) -> Result<Answer, Refusal> {
    let sample: Sample = c.args()?;
    let stamp = &sample.stamp;
    if !by_itself(c, stamp.machine) {
        return Err(refuse(
            WRONG_MACHINE,
            "only the machine that holds the trees can report them",
        ));
    }
    let old = reported(c, stamp.machine);
    if stamp.at > c.cx.at || old.is_some_and(|old| !stamp.follows(&old.sample.stamp)) {
        return Err(refuse(
            OLD_SAMPLE,
            "a future or out-of-order report of the machine's trees",
        ));
    }
    // A root or a tree told twice would be counted twice.
    let (mut roots, mut trees) = (BTreeSet::new(), BTreeSet::new());
    for root in &sample.roots {
        let mut once = roots.insert(root.id);
        for tree in root.trees.iter().flatten() {
            once &= trees.insert((root.id, tree.key, tree.generation));
        }
        if !once {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "the report names a root or a tree twice",
            ));
        }
    }
    let row = c.draft(
        RowKey::by_id(SAMPLE, stamp.machine),
        &Reported {
            policy: Policy::here(c),
            sample,
        },
    )?;
    Ok(Answer {
        batch: c.put_as_read(Batch::new(), row),
        ..Answer::default()
    })
}

fn inventory(c: &Call) -> Result<Answer, Refusal> {
    let (machine, offset, limit): (Id, u32, u32) = c.args()?;
    let Some(mut reading) = Reading::of(c, machine, cut_of(c, machine)?) else {
        return Ok(answer(&None::<Inventory>));
    };
    let request = if reading.scoped {
        None
    } else {
        standing(c, machine, &reading)
    };
    // The machine is about to act on its own copy: an order the picks were made over and that is not here says that
    // the copy is not whole.
    let missing = |request: &Request| request.cut.iter().any(|id| order_row(c, *id).is_none());
    if by_itself(c, machine) && request.as_ref().is_some_and(missing) {
        reading.claims = None;
    }
    let Plan { volumes, trees, .. } = reading.plan(c.cx.at);
    let count = u32::try_from(trees.len()).unwrap_or(u32::MAX);
    let page = trees.into_iter().skip(offset as usize);
    Ok(answer(&Some(Inventory {
        age_ms: reading.age_ms,
        stale: reading.stale(),
        scoped: reading.scoped,
        policy: reading.policy,
        volumes,
        count,
        trees: page.take(limit as usize).collect(),
        request,
        stamp: reading.sample.stamp,
        served: reading.sample.served,
    })))
}

/// `request` takes the place of what stands for the machine; `None` takes that away.
fn stand(c: &Call, batch: Batch, machine: Id, request: Option<Request>) -> Result<Batch, Refusal> {
    let key = RowKey::by_id(REQUEST, machine);
    let Some(request) = request else {
        let Some(stood) = c.view.get(&key) else {
            return Ok(batch);
        };
        let as_read = Expected::Version(stood.version());
        return Ok(batch.expect(key.clone(), as_read).delete(key));
    };
    // A report that comes in between makes this batch stale: the picks were made from the one before.
    let from = RowKey::by_id(SAMPLE, machine);
    let seen = c.view.get(&from).map(|row| row.version());
    let batch = batch.expect(from, seen.map_or(Expected::Absent, Expected::Version));
    Ok(c.put_as_read(batch, c.draft(key, &request)?))
}

fn prune(c: &Call) -> Result<Answer, Refusal> {
    let Prune { machine, ask } = c.args()?;
    let direct = !c.core.called_by_a_body();
    if ask != Ask::DryRun && !(direct && c.cx.actor_is_owner(&c.core.owners()?)) {
        return Err(refuse(
            words::NOT_ISSUER,
            "a request reaches every lane of the machine: only the Owner makes one or takes it back",
        ));
    }
    let Some(reading) = Reading::of(c, machine, cut_of(c, machine)?) else {
        return Ok(answer(&None::<Pruned>));
    };
    if ask == Ask::MakeRoom && !reading.policy.reclaims {
        let why = "nothing is reclaimed on this machine while its execution is not on";
        return Err(refuse(words::EXECUTION_OFF, why));
    }
    if ask == Ask::MakeRoom && reading.stale() {
        let why = "the machine's last report is too old to act on";
        return Err(refuse(OLD_SAMPLE, why));
    }
    let batch = match ask {
        Ask::DryRun => Batch::new(),
        Ask::MakeRoom => stand(c, Batch::new(), machine, reading.request(c))?,
        Ask::Withdraw => stand(c, Batch::new(), machine, None)?,
    };
    Ok(Answer {
        batch,
        ..answer(&Some(Pruned {
            stale: reading.stale(),
            scoped: reading.scoped,
            plan: reading.plan(c.cx.at),
            stamp: reading.sample.stamp,
        }))
    })
}

fn maintain(c: &Call) -> Result<Answer, Refusal> {
    if !c.own || c.core.called_by_a_body() {
        return Err(refuse(
            WRONG_MACHINE,
            "only the pack's own job looks after every machine",
        ));
    }
    let mut batch = Batch::new();
    for (at, _) in c.view.scan(&SAMPLE, &[]) {
        let Some(machine) = Id::from_stored(&at) else {
            continue;
        };
        if let Some(reading) = Reading::of(c, machine, None) {
            batch = stand(c, batch, machine, reading.request(c))?;
        }
    }
    Ok(Answer {
        batch,
        ..Answer::default()
    })
}

/// The ready trees of every machine whose report is fresh, each with the lane of its root: the warm facts that the
/// list shows are the ones that placement and service go by.
pub(crate) struct Warm(BTreeMap<Id, Vec<(Place, Id)>>);

impl Warm {
    pub(crate) fn of(c: &Call) -> Warm {
        let mut warm = BTreeMap::new();
        for (at, _) in c.view.scan(&SAMPLE, &[]) {
            let Some((machine, seen)) =
                Id::from_stored(&at).and_then(|id| Some((id, reported(c, id)?)))
            else {
                continue;
            };
            if fit::window_passed(seen.sample.stamp.at, c.cx.at, seen.policy.stale_after()) {
                continue;
            }
            let roots = seen.sample.roots.iter();
            let trees = roots.flat_map(|r| r.trees.iter().flatten().map(move |t| (r.lane, t)));
            let ready = trees.filter(|(_, tree)| tree.stage == Stage::Ready);
            warm.insert(
                machine,
                ready.map(|(lane, tree)| (lane, tree.key)).collect(),
            );
        }
        Warm(warm)
    }

    /// The offer as this order meets it: with the inputs it wishes for that stand on the machine, in a lane the
    /// order lies in.
    pub(crate) fn meets<'a>(
        &self,
        c: &Call,
        id: Id,
        order: &OrderRow,
        offer: &'a OfferRow,
    ) -> Cow<'a, OfferRow> {
        let row = || c.view.get(&RowKey::by_id(kinds::ORDER, id));
        self.meets_at(|| Some(row()?.place), order, offer)
    }

    /// The same for an order that lies at `lies`, whether or not it has a row.
    pub(crate) fn meets_at<'a>(
        &self,
        lies: impl FnOnce() -> Option<Place>,
        order: &OrderRow,
        offer: &'a OfferRow,
    ) -> Cow<'a, OfferRow> {
        let wished = order.wishes.warm.iter().map(|input| &input.name);
        let missing: Vec<&String> = wished
            .filter(|name| !offer.facts.warm.contains(name))
            .collect();
        let trees = self.0.get(&offer.facts.machine);
        let (false, Some(trees)) = (missing.is_empty(), trees) else {
            return Cow::Borrowed(offer);
        };
        let Some(place) = lies() else {
            return Cow::Borrowed(offer);
        };
        let mut offer = Cow::Borrowed(offer);
        for name in missing {
            let tree = key(name);
            let reaches = |(lane, held): &(Place, Id)| *held == tree && place.is_inside(lane);
            if trees.iter().any(reaches) {
                offer.to_mut().facts.warm.push(name.clone());
            }
        }
        offer
    }
}

pub(super) fn declare(d: &mut Declaration) {
    // A request can be taken back until it is served, a reclaimed tree cannot: none of them says it is undone.
    let write = |name, input, output| {
        VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::ROWS],
        )
    };
    d.verbs.extend([
        VerbDecl::read(INVENTORY, PAGE_FORM, INVENTORY_FORM),
        write(REPORT, SAMPLE_FORM, names::NOTHING),
        write(PRUNE, PRUNE_FORM, PRUNED_FORM),
        write(MAINTAIN, names::NOTHING, names::NOTHING),
    ]);
    d.kinds
        .extend([SAMPLE, REQUEST].map(|name| KindDecl::new(name.clone(), name, Shape::Table)));
    d.words.purposes.push(Name::new(KEY.as_str()));
    // One issuer: the home machine alone holds the orders of every lane.
    d.jobs.push(
        JobDecl::new(MAINTAIN, When::Setting(EVERY))
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(MAINTAIN),
    );
    d.grant_asked.powers.insert(MAINTAIN);
    let mark = |name, value, rule| {
        KeyDecl::new(name, Value::Int(value), Value::Int(value), rule)
            .at(&[PlaceKind::Vault, PlaceKind::Machine])
    };
    let cadence = Trigger::Every {
        period_ms: CADENCE,
        first: None,
    }
    .to_value();
    d.keys.extend([
        mark(CAP_MIB, CAP, CompareRule::SmallerIsStricter),
        mark(IDLE_MS, IDLE, CompareRule::LargerIsStricter),
        mark(PROTECT_MS, PROTECT, CompareRule::LargerIsStricter),
        KeyDecl::new(EVERY, cadence.clone(), cadence, CompareRule::NotComparable).on_change(
            ChangeHook {
                jobs_armed_again: vec![MAINTAIN],
                waits_cleared: vec![],
            },
        ),
    ]);
}

pub(super) fn walk(w: &mut impl FormWalker) {
    w.form::<Sample>(SAMPLE_FORM);
    w.form::<Option<Inventory>>(INVENTORY_FORM);
    w.form::<Prune>(PRUNE_FORM);
    w.form::<Option<Pruned>>(PRUNED_FORM);
}

pub(super) fn call(name: &Name, c: &Call) -> Option<Result<Answer, Refusal>> {
    match name {
        n if n == &REPORT => Some(report(c)),
        n if n == &INVENTORY => Some(inventory(c)),
        n if n == &PRUNE => Some(prune(c)),
        n if n == &MAINTAIN => Some(maintain(c)),
        _ => None,
    }
}
