//! Forks of one being: what a fork is for, where it is anchored, who may drive its lane now, and how it settles.
//!
//! A fork is never a task: nothing here names a `tasks.task` to be made, and an attempt's `task` only points at one
//! that stands. A LANE is the unit of exclusion, one per fork (or child, or the principal's main line): whoever holds
//! its claim drives it. A lane is keyed by vault, principal and lane alone. The world of a conversation is part of its
//! place, so it is in the fork's own key and never multiplies the locks of a lane.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::form;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The purpose of a fork's key. Its publisher declares it.
pub const FORK_KEY: Purpose = Purpose::new("dispatch.fork.key");
/// The most bytes a takeaway ever keeps, whatever a policy says.
pub const TAKEAWAY_MAX_BYTES: u32 = 4_096;
/// The most bytes of a free name here: a custom archetype, a slot, a lane group, a model, a harness.
pub const NAME_MAX_BYTES: usize = 200;
/// The most bytes of a native thread's reference, and of the cursor kept beside it.
pub const NATIVE_REF_MAX_BYTES: usize = 1_024;

/// What kind of fork this is. An archetype is a description: it gives no power and takes none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloneArchetype {
    /// A lasting fork of a conversation, anchored at its place. It sleeps when idle and a later reply wakes it.
    WoodClone,
    /// One attempt that shares the being's memory, returns a deliverable and a takeaway, and ends with the attempt.
    ShadowClone,
    /// An independent attempt (a critic, one of a swarm) given an explicit slice and none of its parent's beliefs.
    Worker,
    /// A call with no loop over the vault's memory.
    FunctionFork,
    /// A helper that reads one chunk.
    ReaderFork,
    /// A run a wake started, with no parent.
    OccurrenceFork,
    /// The being's home line, made when it is first needed.
    HomeFork,
    Custom(String),
}

/// What a fork hangs on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForkAnchor {
    Conversation {
        place: Place,
        room: Id,
        thread: Option<Id>,
    },
    /// `task` points at a task that already stands. Starting an attempt makes none.
    Attempt {
        task: Option<Id>,
        attempt: Id,
    },
    Occurrence {
        wake_id: Id,
    },
    Home,
    Call,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CareEffort {
    Light,
    Medium,
    High,
    XHigh,
    Max,
    /// The model has no such dial.
    NotApplicable,
}

/// What the fork would like to run on. What is left out is the seat's to choose.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessWant {
    pub model: Option<String>,
    pub harness: Option<String>,
    pub effort: Option<CareEffort>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForkState {
    Waking,
    Active,
    Sleeping,
    Folded,
    /// For good. Only a fork that goes with its attempt ends.
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaneId {
    Fork(Id),
    Child(Id),
    Main,
    NamedGroup(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneKey {
    pub vault: Id,
    pub principal: Id,
    pub lane: LaneId,
}

/// The id of a fork, as [`fork_key`] derives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ForkKey(pub Id);

/// The vault of a fork whose maker is told no vault id. A pack's rows stand in one vault and its body is never told
/// which, so the publisher keys every fork it keeps by this one.
pub fn this_vault() -> Id {
    Id::of(FORK_KEY, &[b"this vault"])
}

/// The id of the fork of `principal` at `anchor`. The same four values give the same id on every machine, so a reply
/// finds the fork it belongs to. `slot` tells two forks at one anchor apart.
pub fn fork_key(vault: Id, principal: Id, anchor: &ForkAnchor, slot: Option<&str>) -> Id {
    let anchor = form::encode(anchor).expect("an anchor is plain data");
    let (vault, principal) = (vault.to_stored(), principal.to_stored());
    let parts: [&[u8]; 3] = [&vault, &principal, &anchor];
    match slot {
        None => Id::of(FORK_KEY, &parts),
        Some(slot) => Id::of(FORK_KEY, &[parts[0], parts[1], parts[2], slot.as_bytes()]),
    }
}

/// The proof that its holder drives the lane now. It is good while the lane's row says the same of every field but
/// `queue_rev`, which only says how much had arrived when the claim was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimFence {
    pub home_term: u64,
    pub lane: LaneKey,
    pub generation: u64,
    pub run_id: Id,
    pub fork_incarnation: u64,
    pub stop_rev: u64,
    pub queue_rev: u64,
    pub expires_at: Moment,
}

/// How the parent hears that a fork settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettleDelivery {
    /// It is read at the parent's next frame.
    NextFrame,
    /// It is a follow-up the parent is woken for.
    Wake,
    /// It is put before the parent within its present turn.
    Steer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkSettlePolicy {
    pub delivery: SettleDelivery,
    /// The fork ends with its attempt. Otherwise it stays, asleep.
    pub poof_on_end: bool,
    /// At most [`TAKEAWAY_MAX_BYTES`].
    pub takeaway_max_bytes: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkSpec {
    pub archetype: CloneArchetype,
    pub anchor: ForkAnchor,
    pub want: HarnessWant,
    /// What the fork is meant to read. The Gate alone says what it may.
    pub shares_vault_memory: bool,
    pub settle: ForkSettlePolicy,
    pub slot: Option<String>,
}

impl ForkSpec {
    fn of(
        archetype: CloneArchetype,
        anchor: ForkAnchor,
        want: HarnessWant,
        shares_vault_memory: bool,
        delivery: SettleDelivery,
        poof_on_end: bool,
    ) -> ForkSpec {
        ForkSpec {
            archetype,
            anchor,
            want,
            shares_vault_memory,
            settle: ForkSettlePolicy {
                delivery,
                poof_on_end,
                takeaway_max_bytes: TAKEAWAY_MAX_BYTES,
            },
            slot: None,
        }
    }

    pub fn wood_clone(place: Place, room: Id, thread: Option<Id>, want: HarnessWant) -> ForkSpec {
        let anchor = ForkAnchor::Conversation {
            place,
            room,
            thread,
        };
        let (kind, how) = (CloneArchetype::WoodClone, SettleDelivery::NextFrame);
        Self::of(kind, anchor, want, true, how, false)
    }

    pub fn shadow_clone(attempt: Id, task: Option<Id>, want: HarnessWant) -> ForkSpec {
        let anchor = ForkAnchor::Attempt { task, attempt };
        let (kind, how) = (CloneArchetype::ShadowClone, SettleDelivery::NextFrame);
        Self::of(kind, anchor, want, true, how, true)
    }

    pub fn worker(attempt: Id, want: HarnessWant) -> ForkSpec {
        let task = None;
        let anchor = ForkAnchor::Attempt { task, attempt };
        let (kind, how) = (CloneArchetype::Worker, SettleDelivery::Wake);
        Self::of(kind, anchor, want, false, how, true)
    }

    pub fn occurrence(wake_id: Id, want: HarnessWant) -> ForkSpec {
        let anchor = ForkAnchor::Occurrence { wake_id };
        let (kind, how) = (CloneArchetype::OccurrenceFork, SettleDelivery::NextFrame);
        Self::of(kind, anchor, want, true, how, true)
    }

    pub fn key(&self, vault: Id, principal: Id) -> ForkKey {
        let slot = self.slot.as_deref();
        ForkKey(fork_key(vault, principal, &self.anchor, slot))
    }

    /// The lane of this fork when `child` runs it. What lasts past one child has its own lane, so that two children
    /// of one conversation never drive it at once. An attempt and a call have the lane of their child.
    pub fn lane(&self, vault: Id, principal: Id, child: Id) -> LaneKey {
        let lane = match self.anchor {
            ForkAnchor::Attempt { .. } | ForkAnchor::Call => LaneId::Child(child),
            ForkAnchor::Conversation { .. } | ForkAnchor::Occurrence { .. } | ForkAnchor::Home => {
                LaneId::Fork(self.key(vault, principal).0)
            }
        };
        LaneKey {
            vault,
            principal,
            lane,
        }
    }

    /// What is wrong with the spec, where something is: free names are short and not empty.
    pub fn fault(&self) -> Option<&'static str> {
        let bad = |name: &str| name.trim().is_empty() || name.len() > NAME_MAX_BYTES;
        let bad_in = |name: &Option<String>| name.as_deref().is_some_and(bad);
        if matches!(&self.archetype, CloneArchetype::Custom(name) if bad(name)) {
            return Some("a custom archetype is named, in at most 200 bytes");
        }
        if bad_in(&self.slot) || bad_in(&self.want.model) || bad_in(&self.want.harness) {
            return Some(
                "a slot, a model and a harness are named in at most 200 bytes or left out",
            );
        }
        (self.settle.takeaway_max_bytes > TAKEAWAY_MAX_BYTES)
            .then_some("a takeaway keeps at most 4096 bytes")
    }
}

// ---- dispatch.forks.list ----

/// The forks of `principal` at this place and inside it, the newest change first. With no filter: every one that has
/// not ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForksListArgs {
    pub principal: Id,
    #[serde(default)]
    pub include_ended: bool,
    pub archetype: Option<CloneArchetype>,
    pub anchor: Option<ForkAnchor>,
    /// How many at the most (none: as many as an answer takes).
    pub size: Option<u32>,
    /// The forks as one line of text alone, for a board that draws them and for whoever needs no more.
    #[serde(default)]
    pub brief: bool,
    /// The fork a live claim of this run drives under this generation now, and no other.
    pub driven_by: Option<DrivenBy>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrivenBy {
    pub run_id: Id,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkSummary {
    pub fork: ForkKey,
    pub lane: LaneKey,
    /// The child that ran it last, if one did.
    pub child: Option<Id>,
    pub parent: Option<Id>,
    pub spec: ForkSpec,
    pub state: ForkState,
    pub generation: u64,
    pub stop_rev: u64,
    pub queue_rev: u64,
    pub native_thread_ref: Option<String>,
    pub takeaway: Option<String>,
    /// The settled try whose streams are the deliverable, read with `dispatch.exhaust`.
    pub deliverable: Option<RowKey>,
    pub at: Moment,
}

/// `total` counts every fork the filters leave, those past `size` too. A brief answer has `line` and no `forks`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForksListed {
    pub forks: Vec<ForkSummary>,
    pub total: u32,
    /// `wood:<room>[active], shadow:<child>[waking:<model>/<effort>] (+2 more)`; none with no fork.
    pub line: Option<String>,
}

// ---- dispatch.lane.* ----

/// `run_id` asks to drive the lane for `ttl_ms`. `spec` makes the fork where none stands yet; where one does it must
/// be the same fork, and its `want` is the newer one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneClaimArgs {
    pub lane: LaneKey,
    pub run_id: Id,
    /// The term of the home that asks. A lane that heard a later term refuses it.
    #[serde(default)]
    pub home_term: u64,
    /// The start of the run that asks: a run started again names a later one and takes its own claim over.
    #[serde(default)]
    pub fork_incarnation: u64,
    pub ttl_ms: u64,
    pub spec: Option<ForkSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaneClaimed {
    /// The lane is the asker's, under this fence.
    Claimed(ClaimFence),
    /// Another run drives it. The arrival is counted, its holder goes on undisturbed, and the holder's settle says
    /// that a next claim is due at once.
    Queued {
        holder: Id,
        generation: u64,
        queue_rev: u64,
        expires_at: Moment,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneRenewArgs {
    pub fence: ClaimFence,
    pub ttl_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneRenewed {
    pub fence: ClaimFence,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneSettleArgs {
    pub fence: ClaimFence,
    /// The fork's work is over, not only this turn of it.
    #[serde(default)]
    pub ended: bool,
    pub native_thread_ref: Option<String>,
    pub takeaway: Option<String>,
}

/// `claim_due`: something arrived while the claim stood, so the lane is to be claimed again at once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneSettled {
    pub generation: u64,
    pub queue_rev: u64,
    pub claim_due: bool,
    pub state: ForkState,
}

// ---- dispatch.fork.transition ----

/// How a sleeping fork is brought back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WakeStrategy {
    /// The native thread goes on, told what changed.
    W1,
    /// The native thread goes on, anchored again by a keyframe.
    W2,
    /// A fresh session from a keyframe and the recent window. The old native thread is forgotten.
    W3,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForkLifecycle {
    Park {
        native_thread_ref: Option<String>,
        cursor: Option<String>,
    },
    Resume {
        strategy: WakeStrategy,
    },
    Fold,
    Reopen,
    /// Whoever drives the lane drives it no more: its fence is refused from here on. A fork that goes with its
    /// attempt ends, another sleeps.
    Stop,
}

/// `fence` is asked of whoever moves a fork that a live claim drives, save for a stop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForkLifecycleArgs {
    pub lane: LaneKey,
    pub step: ForkLifecycle,
    pub fence: Option<ClaimFence>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkLifecycleMoved {
    pub fork: ForkKey,
    pub from: ForkState,
    pub to: ForkState,
    pub stop_rev: u64,
    /// For a resume: how, with what the last park kept for it.
    pub strategy: Option<WakeStrategy>,
    pub native_thread_ref: Option<String>,
    pub cursor: Option<String>,
}
