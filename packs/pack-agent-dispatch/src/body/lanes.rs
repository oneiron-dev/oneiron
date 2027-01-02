//! The forks a being runs (`dispatch.fork`, one row a lane) and who may drive each now: `dispatch.forks.list`,
//! `dispatch.lane.{claim,renew,settle}` and `dispatch.fork.transition`, and what `dispatch.step` says of the fork its
//! child is ([`of_child`], [`settle_child`]).
//!
//! The moves are pure functions of a row. Each write expects the very version it read, so of two claims made at once
//! the Gate takes one, and the generation of the lane goes up by one each time it changes hands. An arrival counts on
//! `queue_rev` alone: it never touches the fence of whoever drives the lane, and that holder's settle says that a next
//! claim is due.

use super::{encode, exhaust, inbox};
use crate::forms::{
    CareEffort, ClaimFence, CloneArchetype, ExhaustArgs, ForkAnchor, ForkLifecycle,
    ForkLifecycleArgs, ForkLifecycleMoved, ForkRecord, ForkSpec, ForkState, ForkSummary,
    ForksListArgs, ForksListed, HarnessWant, LaneClaim, LaneClaimArgs, LaneClaimed, LaneId,
    LaneKey, LaneRenewArgs, LaneRenewed, LaneSettleArgs, LaneSettled, NAME_MAX_BYTES,
    NATIVE_REF_MAX_BYTES, SeatEnded, SettleDelivery, StepWork, WakeStrategy, this_vault,
};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowIndex, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, NextMove};
use std::collections::BTreeSet;

/// How many forks an answer holds at the most.
const PAGE: u32 = 200;
/// How many a brief line names, and the most letters of a name in it.
const BRIEF: u32 = 4;
const WORD: usize = 32;
/// A claim stands for at least a second and at most an hour before it is renewed.
const TTL_MS: std::ops::RangeInclusive<u64> = 1_000..=3_600_000;

/// The forks that have not ended, by principal. A being's ended attempts only grow in number, and the board reads the
/// open ones at every frame.
pub(crate) const OPEN_FORKS: RowIndex = RowIndex {
    name: Name::new("dispatch.open_forks"),
    table: kinds::FORK,
    keys: principal_of_open,
};

fn principal_of_open(row: &Row) -> BTreeSet<Vec<u8>> {
    match row.read_in_form::<ForkRecord>() {
        Ok(fork) if fork.state != ForkState::Ended => {
            BTreeSet::from([fork.lane.principal.to_stored().to_vec()])
        }
        _ => BTreeSet::new(),
    }
}

/// A lane's row hangs on its principal, whose erase takes it.
fn key(lane: &LaneKey) -> RowKey {
    let mut key = [&lane.principal.to_stored()[..], b"/"].concat();
    match &lane.lane {
        LaneId::Fork(id) => key.extend_from_slice(&[b"fork/", &id.to_stored()[..]].concat()),
        LaneId::Child(id) => key.extend_from_slice(&[b"child/", &id.to_stored()[..]].concat()),
        LaneId::Main => key.extend_from_slice(b"main"),
        LaneId::NamedGroup(name) => {
            key.extend_from_slice(&[b"group/", name.as_bytes()].concat());
        }
    }
    RowKey::new(kinds::FORK, key)
}

fn refused(word: Name, why: &'static str) -> Refusal {
    Refusal::new(word, why)
}

fn stale() -> Refusal {
    refused(
        words::LANE_STALE,
        "this claim does not drive the lane any more",
    )
}

fn no_such_fork() -> Refusal {
    refused(words::NO_SUCH_FORK, "no such fork is shown at this place")
}

fn kept(view: &dyn View, key: &RowKey) -> Result<Option<(Row, ForkRecord)>, Refusal> {
    let Some(row) = view.get(key) else {
        return Ok(None);
    };
    let fork = row
        .read_in_form()
        .map_err(|_| refused(words::UNREADABLE, "a stored fork does not read"))?;
    Ok(Some((row, fork)))
}

fn shown(
    cx: &ActContext,
    view: &dyn View,
    lane: &LaneKey,
) -> Result<(RowKey, Row, ForkRecord), Refusal> {
    let key = key(lane);
    let (row, fork) = kept(view, &key)?
        .filter(|(row, _)| row.place.is_inside(&cx.place))
        .ok_or_else(no_such_fork)?;
    Ok((key, row, fork))
}

fn written(
    key: RowKey,
    place: core_pack_api::rows::scope::Place,
    before: Option<&Row>,
    fork: &ForkRecord,
) -> Result<Batch, Refusal> {
    let draft = Draft::in_form(key.clone(), kinds::FORK, place, fork)
        .map_err(|_| refused(words::UNREADABLE, "the fork does not encode"))?;
    let is = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
    Ok(Batch::new().expect(key, is).put(draft))
}

/// A being drives its own lanes, and an Owner any. The power of the verb alone opens no lane of another.
fn may_drive(cx: &ActContext, core: &dyn CoreCalls, principal: Id) -> Result<(), Refusal> {
    if cx.actor.person_id() == Some(principal)
        || core.owners().is_ok_and(|owners| cx.actor_is_owner(&owners))
    {
        return Ok(());
    }
    Err(refused(
        words::NOT_ALLOWED,
        "a lane is driven by its own principal or an Owner",
    ))
}

fn checked(spec: &ForkSpec) -> Result<(), Refusal> {
    match spec.fault() {
        None => Ok(()),
        Some(why) => Err(refused(words::FORK_INVALID, why)),
    }
}

pub(super) fn check(spec: Option<&ForkSpec>) -> Result<(), Refusal> {
    spec.map_or(Ok(()), checked)
}

fn short(text: Option<&String>, most: usize) -> Result<(), Refusal> {
    if text.is_some_and(|text| text.is_empty() || text.len() > most) {
        return Err(refused(
            words::FORK_INVALID,
            "a native thread's reference and cursor hold 1 to 1024 bytes",
        ));
    }
    Ok(())
}

// ---- the moves ----

fn live<'a>(fork: &'a ForkRecord, at: Moment) -> Option<&'a LaneClaim> {
    fork.claim.as_ref().filter(|claim| at <= claim.expires_at)
}

fn until(at: Moment, ttl_ms: u64) -> Moment {
    let ttl = ttl_ms.clamp(*TTL_MS.start(), *TTL_MS.end());
    Moment(at.0.saturating_add(ttl))
}

fn fence(fork: &ForkRecord, claim: &LaneClaim) -> ClaimFence {
    ClaimFence {
        home_term: fork.home_term,
        lane: fork.lane.clone(),
        generation: fork.generation,
        run_id: claim.run_id,
        fork_incarnation: claim.fork_incarnation,
        stop_rev: fork.stop_rev,
        queue_rev: claim.queue_rev,
        expires_at: claim.expires_at,
    }
}

/// The claim `given` proves, if it is the one that stands. `queue_rev` is not asked: an arrival is no change of hands.
fn held<'a>(fork: &'a ForkRecord, given: &ClaimFence) -> Result<&'a LaneClaim, Refusal> {
    fork.claim
        .as_ref()
        .filter(|claim| {
            given.generation == fork.generation
                && given.stop_rev == fork.stop_rev
                && given.home_term == fork.home_term
                && given.run_id == claim.run_id
                && given.fork_incarnation == claim.fork_incarnation
        })
        .ok_or_else(stale)
}

pub(crate) fn claim(
    fork: &mut ForkRecord,
    args: &LaneClaimArgs,
    at: Moment,
) -> Result<LaneClaimed, Refusal> {
    if fork.state == ForkState::Ended {
        return Err(refused(words::FORK_ENDED, "the fork has ended"));
    }
    if args.home_term < fork.home_term {
        return Err(stale());
    }
    // A later term is a new home: no claim of the old one stands.
    if args.home_term == fork.home_term
        && let Some(standing) = live(fork, at)
    {
        if standing.run_id != args.run_id {
            let (holder, expires_at) = (standing.run_id, standing.expires_at);
            fork.queue_rev += 1;
            return Ok(LaneClaimed::Queued {
                holder,
                generation: fork.generation,
                queue_rev: fork.queue_rev,
                expires_at,
            });
        }
        if args.fork_incarnation < standing.fork_incarnation {
            return Err(stale());
        }
        if args.fork_incarnation == standing.fork_incarnation {
            return Ok(LaneClaimed::Claimed(fence(fork, standing)));
        }
    }
    fork.generation += 1;
    fork.home_term = args.home_term;
    fork.state = ForkState::Active;
    let taken = LaneClaim {
        run_id: args.run_id,
        fork_incarnation: args.fork_incarnation,
        queue_rev: fork.queue_rev,
        expires_at: until(at, args.ttl_ms),
    };
    let given = fence(fork, &taken);
    fork.claim = Some(taken);
    Ok(LaneClaimed::Claimed(given))
}

pub(crate) fn renew(
    fork: &mut ForkRecord,
    args: &LaneRenewArgs,
    at: Moment,
) -> Result<LaneRenewed, Refusal> {
    let mut claim = held(fork, &args.fence)?.clone();
    if at > claim.expires_at {
        return Err(stale());
    }
    claim.expires_at = claim.expires_at.max(until(at, args.ttl_ms));
    let fence = fence(fork, &claim);
    fork.claim = Some(claim);
    Ok(LaneRenewed { fence })
}

/// The lane is let go. What came while it was held wakes the fork again at once.
fn let_go(fork: &mut ForkRecord) -> bool {
    let claim = fork.claim.take();
    let due = claim.is_some_and(|claim| fork.queue_rev > claim.queue_rev);
    fork.state = if due {
        ForkState::Waking
    } else {
        ForkState::Sleeping
    };
    due
}

/// A claim that lapsed but that nobody took over still settles: its work was done under the newest generation.
pub(crate) fn settle(fork: &mut ForkRecord, args: &LaneSettleArgs) -> Result<LaneSettled, Refusal> {
    held(fork, &args.fence)?;
    let mut claim_due = let_go(fork);
    if args.ended && fork.spec.settle.poof_on_end {
        fork.state = ForkState::Ended;
        claim_due = false;
    }
    if args.native_thread_ref.is_some() {
        fork.native_thread_ref = args.native_thread_ref.clone();
    }
    if let Some(said) = &args.takeaway {
        fork.takeaway = bounded(said, fork.spec.settle.takeaway_max_bytes);
    }
    Ok(LaneSettled {
        generation: fork.generation,
        queue_rev: fork.queue_rev,
        claim_due,
        state: fork.state,
    })
}

pub(crate) fn transition(
    fork: &mut ForkRecord,
    args: &ForkLifecycleArgs,
    at: Moment,
) -> Result<ForkLifecycleMoved, Refusal> {
    use ForkState::{Active, Ended, Folded, Sleeping, Waking};
    let from = fork.state;
    let stops = args.step == ForkLifecycle::Stop;
    if let Some(given) = &args.fence {
        held(fork, given)?;
    } else if !stops && live(fork, at).is_some() {
        return Err(refused(
            words::LANE_BUSY,
            "a live claim drives this fork: move it with that claim's fence, or stop it",
        ));
    }
    if from == Ended && !stops {
        return Err(refused(words::FORK_ENDED, "the fork has ended"));
    }
    let mut strategy = None;
    match (&args.step, from) {
        (
            ForkLifecycle::Park {
                native_thread_ref,
                cursor,
            },
            Active | Waking,
        ) => {
            let_go(fork);
            fork.native_thread_ref = native_thread_ref.clone();
            fork.cursor = cursor.clone();
        }
        (ForkLifecycle::Resume { strategy: how }, Sleeping | Waking) => {
            if *how == WakeStrategy::W3 {
                (fork.native_thread_ref, fork.cursor) = (None, None);
            }
            fork.state = Waking;
            fork.woken_by = Some(*how);
            strategy = Some(*how);
        }
        (ForkLifecycle::Fold, Active | Waking | Sleeping) => {
            fork.claim = None;
            fork.state = Folded;
        }
        (ForkLifecycle::Reopen, Folded) => fork.state = Waking,
        (ForkLifecycle::Stop, Ended) => {}
        (ForkLifecycle::Stop, _) => {
            fork.stop_rev += 1;
            fork.claim = None;
            if fork.spec.settle.poof_on_end {
                fork.state = Ended;
            } else if from != Folded {
                fork.state = Sleeping;
            }
        }
        _ => {
            return Err(refused(
                words::FORK_STATE,
                "the fork does not move so from where it stands",
            ));
        }
    }
    Ok(ForkLifecycleMoved {
        fork: fork.fork,
        from,
        to: fork.state,
        stop_rev: fork.stop_rev,
        strategy,
        native_thread_ref: fork.native_thread_ref.clone(),
        cursor: fork.cursor.clone(),
    })
}

/// The first `most` bytes of `said`, cut between two letters. Nothing said is no takeaway.
fn bounded(said: &str, most: u32) -> Option<String> {
    let said = said.trim();
    let most = (most.min(forms_dispatch::TAKEAWAY_MAX_BYTES)) as usize;
    let end = said.floor_char_boundary(most);
    (end > 0).then(|| said[..end].to_owned())
}

// ---- the verbs ----

fn made(lane: LaneKey, spec: ForkSpec, parent: Option<Id>, at: Moment) -> ForkRecord {
    let child = match lane.lane {
        LaneId::Child(child) => Some(child),
        _ => None,
    };
    ForkRecord {
        fork: spec.key(lane.vault, lane.principal),
        lane,
        child,
        parent,
        spec,
        state: ForkState::Waking,
        home_term: 0,
        generation: 0,
        stop_rev: 0,
        queue_rev: 0,
        claim: None,
        woken_by: None,
        native_thread_ref: None,
        cursor: None,
        takeaway: None,
        deliverable: None,
        at,
    }
}

/// The lane as this pack keeps it. A body is never told its vault's id, so whatever id a caller names, the lane is
/// the one of this vault, and the fork a spec names keeps one key.
fn here(lane: &LaneKey, spec: Option<&ForkSpec>) -> Result<LaneKey, Refusal> {
    let mut kept = LaneKey {
        vault: this_vault(),
        ..lane.clone()
    };
    if let LaneId::NamedGroup(name) = &lane.lane
        && (name.trim().is_empty() || name.len() > NAME_MAX_BYTES)
    {
        let why = "a lane group is named, in at most 200 bytes";
        return Err(refused(words::FORK_INVALID, why));
    }
    if let (LaneId::Fork(id), Some(spec)) = (&lane.lane, spec) {
        let own = spec.key(kept.vault, kept.principal).0;
        if *id != own && *id != spec.key(lane.vault, lane.principal).0 {
            let why = "the lane is not the one of the fork its spec names";
            return Err(refused(words::FORK_INVALID, why));
        }
        kept.lane = LaneId::Fork(own);
    }
    Ok(kept)
}

/// The fork of a lane that says what it is by itself: the main line, and a named group of it.
fn told_by(lane: &LaneId) -> Option<ForkSpec> {
    let slot = match lane {
        LaneId::Main => None,
        LaneId::NamedGroup(name) => Some(name.clone()),
        LaneId::Fork(_) | LaneId::Child(_) => return None,
    };
    Some(ForkSpec {
        archetype: CloneArchetype::HomeFork,
        anchor: ForkAnchor::Home,
        slot,
        settle: forms_dispatch::ForkSettlePolicy {
            delivery: SettleDelivery::NextFrame,
            poof_on_end: false,
            takeaway_max_bytes: forms_dispatch::TAKEAWAY_MAX_BYTES,
        },
        want: HarnessWant::default(),
        shares_vault_memory: true,
    })
}

pub(super) fn run_claim(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: LaneClaimArgs,
) -> Result<Answer, Refusal> {
    may_drive(cx, core, args.lane.principal)?;
    check(args.spec.as_ref())?;
    let lane = here(&args.lane, args.spec.as_ref())?;
    let key = key(&lane);
    let before = kept(view, &key)?;
    let (row, was) = before.unzip();
    if row
        .as_ref()
        .is_some_and(|row| !row.place.is_inside(&cx.place))
    {
        return Err(no_such_fork());
    }
    let mut fork = match &was {
        Some(fork) => fork.clone(),
        None => {
            let spec = args.spec.clone().or_else(|| told_by(&lane.lane));
            let parent = core.agent_run().map(|run| run.id);
            made(lane, spec.ok_or_else(no_such_fork)?, parent, cx.at)
        }
    };
    if let Some(spec) = &args.spec {
        let asked = ForkSpec {
            want: fork.spec.want.clone(),
            ..spec.clone()
        };
        if asked != fork.spec {
            let why = "another fork stands on this lane";
            return Err(refused(words::SPAWN_CONFLICT, why));
        }
        fork.spec.want = spec.want.clone();
    }
    let claimed = claim(&mut fork, &args, cx.at)?;
    let batch = if was.as_ref() == Some(&fork) {
        Batch::new()
    } else {
        fork.at = cx.at;
        let place = row.as_ref().map_or(cx.place, |row| row.place);
        written(key, place, row.as_ref(), &fork)?
    };
    Ok(Answer {
        output: encode(&claimed),
        batch,
        ..Answer::default()
    })
}

/// One move of a fork that stands: read, moved, and written at the version it was read at.
fn moved<T: serde::Serialize>(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    lane: &LaneKey,
    with: impl FnOnce(&mut ForkRecord) -> Result<T, Refusal>,
) -> Result<Answer, Refusal> {
    may_drive(cx, core, lane.principal)?;
    let (key, row, was) = shown(cx, view, lane)?;
    let mut fork = was.clone();
    let output = encode(&with(&mut fork)?);
    let batch = if fork == was {
        Batch::new()
    } else {
        fork.at = cx.at;
        written(key, row.place, Some(&row), &fork)?
    };
    Ok(Answer {
        output,
        batch,
        ..Answer::default()
    })
}

pub(super) fn run_renew(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: LaneRenewArgs,
) -> Result<Answer, Refusal> {
    moved(cx, view, core, &args.fence.lane, |fork| {
        renew(fork, &args, cx.at)
    })
}

pub(super) fn run_settle(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: LaneSettleArgs,
) -> Result<Answer, Refusal> {
    short(args.native_thread_ref.as_ref(), NATIVE_REF_MAX_BYTES)?;
    moved(cx, view, core, &args.fence.lane, |fork| settle(fork, &args))
}

pub(super) fn run_transition(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: ForkLifecycleArgs,
) -> Result<Answer, Refusal> {
    if let ForkLifecycle::Park {
        native_thread_ref,
        cursor,
    } = &args.step
    {
        short(native_thread_ref.as_ref(), NATIVE_REF_MAX_BYTES)?;
        short(cursor.as_ref(), NATIVE_REF_MAX_BYTES)?;
    }
    moved(cx, view, core, &args.lane, |fork| {
        transition(fork, &args, cx.at)
    })
}

/// Whoever may drive a being's lanes lists its forks, and so does whoever may read its inbox.
pub(super) fn run_list(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: ForksListArgs,
) -> Result<Answer, Refusal> {
    if may_drive(cx, core, args.principal).is_err() {
        inbox::may_read(cx, core, args.principal)?;
    }
    let of = args.principal.to_stored();
    let open = (!args.include_ended)
        .then(|| view.indexed(&OPEN_FORKS, &of))
        .flatten();
    let rows = open.unwrap_or_else(|| view.scan(&kinds::FORK, &of));
    let mut forks = Vec::new();
    for (_, row) in rows {
        if !row.place.is_inside(&cx.place) {
            continue;
        }
        let fork: ForkRecord = row
            .read_in_form()
            .map_err(|_| refused(words::UNREADABLE, "a stored fork does not read"))?;
        let wanted = fork.lane.principal == args.principal
            && (args.include_ended || fork.state != ForkState::Ended)
            && args
                .archetype
                .as_ref()
                .is_none_or(|a| *a == fork.spec.archetype)
            && args.anchor.as_ref().is_none_or(|a| *a == fork.spec.anchor)
            && args.driven_by.is_none_or(|by| {
                let claim = live(&fork, cx.at);
                by.generation == fork.generation && claim.is_some_and(|c| c.run_id == by.run_id)
            });
        if wanted {
            forks.push(summary(fork));
        }
    }
    forks.sort_by_key(|fork| (std::cmp::Reverse(fork.at), fork.fork, fork.child));
    let total = u32::try_from(forks.len()).unwrap_or(u32::MAX);
    let most = if args.brief { BRIEF } else { PAGE };
    forks.truncate(args.size.unwrap_or(most).min(most) as usize);
    let line = (args.brief && !forks.is_empty()).then(|| in_brief(&forks, total));
    if args.brief {
        forks.clear();
    }
    Ok(Answer {
        output: encode(&ForksListed { forks, total, line }),
        ..Answer::default()
    })
}

/// A name somebody gave, as one short word: it can close no bracket of the line and start no other fork in it.
fn word(name: &str) -> String {
    let plain = |c: &char| c.is_alphanumeric() || "-_./".contains(*c);
    name.chars().filter(plain).take(WORD).collect()
}

fn in_brief(forks: &[ForkSummary], total: u32) -> String {
    let one = |fork: &ForkSummary| {
        let kind = match &fork.spec.archetype {
            CloneArchetype::WoodClone => "wood".into(),
            CloneArchetype::ShadowClone => "shadow".into(),
            CloneArchetype::Worker => "worker".into(),
            CloneArchetype::FunctionFork => "function".into(),
            CloneArchetype::ReaderFork => "reader".into(),
            CloneArchetype::OccurrenceFork => "occurrence".into(),
            CloneArchetype::HomeFork => "home".into(),
            CloneArchetype::Custom(name) => word(name),
        };
        let of = match &fork.spec.anchor {
            ForkAnchor::Conversation { room, .. } => *room,
            _ => fork.child.unwrap_or(fork.fork.0),
        };
        let state = match fork.state {
            ForkState::Waking => "waking",
            ForkState::Active => "active",
            ForkState::Sleeping => "sleeping",
            ForkState::Folded => "folded",
            ForkState::Ended => "ended",
        };
        let effort = fork.spec.want.effort.and_then(|effort| match effort {
            CareEffort::Light => Some("light"),
            CareEffort::Medium => Some("medium"),
            CareEffort::High => Some("high"),
            CareEffort::XHigh => Some("xhigh"),
            CareEffort::Max => Some("max"),
            CareEffort::NotApplicable => None,
        });
        let model = fork.spec.want.model.as_deref().map(word);
        let want: Vec<String> = model.into_iter().chain(effort.map(Into::into)).collect();
        let of = of.short();
        if want.is_empty() {
            format!("{kind}:{of}[{state}]")
        } else {
            format!("{kind}:{of}[{state}:{}]", want.join("/"))
        }
    };
    let mut line = forks.iter().map(one).collect::<Vec<_>>().join(", ");
    let more = (total as usize).saturating_sub(forks.len());
    if more > 0 {
        line.push_str(&format!(" (+{more} more)"));
    }
    line
}

fn summary(fork: ForkRecord) -> ForkSummary {
    ForkSummary {
        fork: fork.fork,
        lane: fork.lane,
        child: fork.child,
        parent: fork.parent,
        spec: fork.spec,
        state: fork.state,
        generation: fork.generation,
        stop_rev: fork.stop_rev,
        queue_rev: fork.queue_rev,
        native_thread_ref: fork.native_thread_ref,
        takeaway: fork.takeaway,
        deliverable: fork.deliverable,
        at: fork.at,
    }
}

// ---- what the dispatcher's own step says of a fork ----

/// The fork a child is, and its row where one stands. A child whose start named no spec is a fork where somebody
/// claimed the child's own lane with one.
pub(super) struct OfChild {
    key: RowKey,
    row: Option<Row>,
    was: Option<ForkRecord>,
    fork: ForkRecord,
}

impl OfChild {
    pub(super) fn spec(&self) -> &ForkSpec {
        &self.fork.spec
    }

    /// Somebody stopped the fork for good while this very child was to run it. A fork whose driver settled it has
    /// ended too, but the seat still has its end to say.
    pub(super) fn stopped(&self, child: Id) -> bool {
        self.was.as_ref().is_some_and(|fork| {
            fork.child == Some(child) && fork.state == ForkState::Ended && fork.stop_rev > 0
        })
    }

    /// How the parent hears the end: the class of its wake.
    pub(super) fn class(&self) -> u8 {
        match self.fork.spec.settle.delivery {
            SettleDelivery::Steer => 1,
            SettleDelivery::Wake => 2,
            SettleDelivery::NextFrame => 3,
        }
    }
}

pub(super) fn of_child(
    view: &dyn View,
    work: &StepWork,
    at: Moment,
) -> Result<Option<OfChild>, Refusal> {
    let (vault, asker, child) = (this_vault(), work.asker, work.child);
    let lane = match &work.fork_spec {
        Some(spec) => spec.lane(vault, asker, child),
        None => LaneKey {
            vault,
            principal: asker,
            lane: LaneId::Child(child),
        },
    };
    let key = key(&lane);
    let (row, was) = kept(view, &key)?.unzip();
    let fork = match (&was, &work.fork_spec) {
        (Some(was), spec) => {
            let mut fork = was.clone();
            if was.child != Some(child) {
                // A later child of a fork that lasts.
                (fork.child, fork.state) = (Some(child), ForkState::Waking);
            }
            fork.spec.want = spec.as_ref().unwrap_or(&was.spec).want.clone();
            fork
        }
        (None, Some(spec)) => {
            let mut fork = made(lane, spec.clone(), work.parent, at);
            fork.child = Some(child);
            fork
        }
        (None, None) => return Ok(None),
    };
    Ok(Some(OfChild {
        key,
        row,
        was,
        fork,
    }))
}

/// `fork.on_settle`: the row of the fork after one try of its child. A fork that goes with its attempt ends with its
/// last try, which leaves its takeaway and where its deliverable is. Another sleeps and can be woken again. While the
/// work goes on, a live claim's own moves say how the fork stands.
pub(super) fn settle_child(
    cx: &ActContext,
    of: OfChild,
    next: &NextMove,
    attempt: ExhaustArgs,
    attached: bool,
    ended: Option<&SeatEnded>,
    may_keep_words: bool,
) -> Result<Batch, Refusal> {
    use forms_dispatch::SeatEnd;
    let OfChild {
        key,
        row,
        was,
        mut fork,
    } = of;
    // The row of a fork made at another place is not this act's to write.
    if row.as_ref().is_some_and(|row| row.place != cx.place) {
        return Ok(Batch::new());
    }
    if let NextMove::TryAgainAfter { .. } = next {
        if live(&fork, cx.at).is_none() && fork.state != ForkState::Ended {
            fork.state = match ended.map(|ended| &ended.end) {
                // A harness outside works on between two looks at it.
                Some(SeatEnd::Parked { .. }) if attached => ForkState::Active,
                Some(SeatEnd::Parked { after_ms: 0, .. }) => ForkState::Active,
                Some(SeatEnd::Parked { .. }) => ForkState::Sleeping,
                _ => ForkState::Waking,
            };
        }
    } else {
        if fork.spec.settle.poof_on_end {
            (fork.claim, fork.state) = (None, ForkState::Ended);
        } else if live(&fork, cx.at).is_none() {
            fork.state = ForkState::Sleeping;
        }
        if let Some(ended) = ended {
            if !ended.streams.is_empty() {
                fork.deliverable = Some(exhaust::key(attempt));
            }
            let most = fork.spec.settle.takeaway_max_bytes;
            let said = takeaway(ended, most).filter(|_| may_keep_words);
            fork.takeaway = said.or(fork.takeaway);
        }
    }
    if was.as_ref() == Some(&fork) {
        return Ok(Batch::new());
    }
    fork.at = cx.at;
    written(key, cx.place, row.as_ref(), &fork)
}

/// What the seat called its takeaway, else the last text it left. A stream that used a secret is never kept as text.
fn takeaway(ended: &SeatEnded, most: u32) -> Option<String> {
    let plain = || ended.streams.iter().rev().filter(|s| !s.used_a_secret);
    let named = plain().filter(|s| s.label.as_str().ends_with(".takeaway"));
    named
        .chain(plain())
        .find_map(|s| bounded(std::str::from_utf8(&s.bytes).ok()?, most))
}

#[cfg(test)]
#[path = "lanes_tests.rs"]
mod lanes_tests;
