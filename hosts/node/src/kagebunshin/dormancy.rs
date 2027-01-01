//! The Wood Clone's dormancy: its live session parks when idle (parking belongs to the session, not the archetype),
//! its lane folds when quiet and reopens on the next reply (a thread has no terminal close), and every wake chooses
//! one of three strategies:
//!
//! - **W1 warm resume**: the native thread is live, on the same harness instance, with a small drift.
//! - **W2 re-anchor in place**: after native compaction, an epoch jump or a drift larger than a keyframe.
//! - **W3 cold rehydrate**: expired, crashed or ambiguous delivery, a harness or model-family switch, authority
//!   narrowed, a delivered row erased, or a cold start cheaper than an uncached warm read.

use super::{DormancyPolicy, HarnessKind, ModelHarnessTuple, WakeStrategy};
use serde::{Deserialize, Serialize};

/// Where a Wood Clone stands (the UI's Waking · Active · Sleeping · Folded).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum WoodState {
    /// Its session is attached and busy or idle.
    Active { since_ms: u64, idle_since_ms: Option<u64> },
    /// Its session is parked: the native thread is kept by reference, the process is released.
    Sleeping {
        parked_at_ms: u64,
        native_ref: Option<String>,
        instance: String,
        tuple: ModelHarnessTuple,
        delivered_epoch: u64,
    },
    /// The lane is folded: quiet, nothing live; the next reply reopens it.
    Folded { folded_at_ms: u64, replies: u64 },
}

/// Everything a wake decision reads about the world since the clone slept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WakeContext {
    pub now_ms: u64,
    pub native_ref_valid: bool,
    pub same_instance: bool,
    /// Rows changed since the native thread's delivered frontier.
    pub drift_rows: u64,
    /// The drift a delta may carry before a keyframe is cheaper (`W2`).
    pub keyframe_rows: u64,
    pub compacted_since_park: bool,
    pub epoch_jumped: bool,
    pub expired: bool,
    pub crashed: bool,
    pub ambiguous_delivery: bool,
    pub harness_switched: bool,
    pub authority_narrowed: bool,
    pub erased_delivered_row: bool,
    pub cold_cheaper: bool,
}

/// The wake strategy for `ctx`: W3 triggers first, then W2, else W1.
pub fn choose_wake(ctx: &WakeContext) -> WakeStrategy {
    let cold = !ctx.native_ref_valid
        || !ctx.same_instance
        || ctx.expired
        || ctx.crashed
        || ctx.ambiguous_delivery
        || ctx.harness_switched
        || ctx.authority_narrowed
        || ctx.erased_delivered_row
        || ctx.cold_cheaper;
    if cold {
        return WakeStrategy::W3ColdRehydrate;
    }
    if ctx.compacted_since_park || ctx.epoch_jumped || ctx.drift_rows > ctx.keyframe_rows {
        return WakeStrategy::W2ReanchorInPlace;
    }
    WakeStrategy::W1WarmResume
}

/// What a wake did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WakeDecision {
    pub strategy: WakeStrategy,
    /// The lane was folded and this reply reopened it.
    pub reopened: bool,
    /// The native thread to resume (W1/W2); `None` for a fresh session (W3).
    pub resume_ref: Option<String>,
}

/// One Wood Clone's durable dormancy record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WoodClone {
    pub state: WoodState,
    pub tuple: ModelHarnessTuple,
    pub instance: String,
    pub native_ref: Option<String>,
    pub delivered_epoch: u64,
    /// Replies the lane has answered.
    pub replies: u64,
}

impl WoodClone {
    pub fn open(now_ms: u64, tuple: ModelHarnessTuple, instance: &str) -> Self {
        Self {
            state: WoodState::Active {
                since_ms: now_ms,
                idle_since_ms: Some(now_ms),
            },
            tuple,
            instance: instance.into(),
            native_ref: None,
            delivered_epoch: 0,
            replies: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self.state, WoodState::Active { .. })
    }

    /// A turn began: busy, not idle.
    pub fn busy(&mut self, now_ms: u64) {
        if let WoodState::Active { idle_since_ms, .. } = &mut self.state {
            *idle_since_ms = None;
        } else {
            self.state = WoodState::Active {
                since_ms: now_ms,
                idle_since_ms: None,
            };
        }
    }

    /// A turn settled: the native thread it left, one more reply, and idle from now.
    pub fn settled(&mut self, now_ms: u64, native_ref: Option<String>, delivered_epoch: u64) {
        if native_ref.is_some() {
            self.native_ref = native_ref;
        }
        self.delivered_epoch = self.delivered_epoch.max(delivered_epoch);
        self.replies += 1;
        if let WoodState::Active { idle_since_ms, .. } = &mut self.state {
            *idle_since_ms = Some(now_ms);
        }
    }

    /// Park the session when its idle outran the policy's budget for this harness (held uncapped while a background
    /// task runs). `true` when it parked.
    pub fn park_if_idle(
        &mut self,
        now_ms: u64,
        policy: &DormancyPolicy,
        viewed: bool,
        background_task: bool,
    ) -> bool {
        let WoodState::Active {
            idle_since_ms: Some(idle),
            ..
        } = self.state
        else {
            return false;
        };
        let Some(budget) = policy.idle_budget_ms(self.tuple.harness, viewed, background_task) else {
            return false;
        };
        if now_ms.saturating_sub(idle) < budget {
            return false;
        }
        self.state = WoodState::Sleeping {
            parked_at_ms: now_ms,
            native_ref: self.native_ref.clone(),
            instance: self.instance.clone(),
            tuple: self.tuple.clone(),
            delivered_epoch: self.delivered_epoch,
        };
        true
    }

    /// Fold the quiet lane: nothing live is kept.
    pub fn fold(&mut self, now_ms: u64) {
        self.state = WoodState::Folded {
            folded_at_ms: now_ms,
            replies: self.replies,
        };
    }

    /// A reply arrived for this lane, to be answered on `next` (the tuple may have changed): reopen it if folded,
    /// choose the wake, and become active. The context's harness switch and delivered frontier are filled in here
    /// from the clone's own record.
    pub fn on_reply(&mut self, mut ctx: WakeContext, next: &ModelHarnessTuple) -> WakeDecision {
        let reopened = matches!(self.state, WoodState::Folded { .. });
        ctx.harness_switched |= self.tuple.switches_from(next);
        if self.native_ref.is_none() {
            ctx.native_ref_valid = false;
        }
        let strategy = match self.state {
            // A lane that never parked keeps its live session: resume it as a warm thread unless a cold trigger fired.
            WoodState::Active { .. } if !ctx.harness_switched && !ctx.authority_narrowed && !ctx.erased_delivered_row => {
                if self.native_ref.is_some() {
                    choose_wake(&WakeContext {
                        native_ref_valid: true,
                        same_instance: true,
                        ..ctx.clone()
                    })
                } else {
                    WakeStrategy::W3ColdRehydrate
                }
            }
            _ => choose_wake(&ctx),
        };
        // A resident harness assembles each turn: it has no native thread to resume warm.
        let strategy = if next.harness.delivery().allows(strategy) {
            strategy
        } else {
            WakeStrategy::W2ReanchorInPlace
        };
        let resume_ref = match strategy {
            WakeStrategy::W3ColdRehydrate => None,
            _ => self.native_ref.clone(),
        };
        if strategy == WakeStrategy::W3ColdRehydrate {
            self.native_ref = None;
        }
        self.tuple = next.clone();
        self.state = WoodState::Active {
            since_ms: ctx.now_ms,
            idle_since_ms: None,
        };
        WakeDecision {
            strategy,
            reopened,
            resume_ref,
        }
    }

    pub fn harness(&self) -> HarnessKind {
        self.tuple.harness
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kagebunshin::Effort;

    fn claude() -> ModelHarnessTuple {
        ModelHarnessTuple::new("claude-opus-5-5", HarnessKind::ClaudeCode, Effort::High)
    }

    fn warm(now_ms: u64) -> WakeContext {
        WakeContext {
            now_ms,
            native_ref_valid: true,
            same_instance: true,
            drift_rows: 3,
            keyframe_rows: 50,
            ..WakeContext::default()
        }
    }

    fn slept(policy: &DormancyPolicy) -> WoodClone {
        let mut wood = WoodClone::open(0, claude(), "bel/claude-pool-1");
        wood.busy(10);
        wood.settled(1_000, Some("native-thread-1".into()), 4);
        assert!(!wood.park_if_idle(60_000, policy, false, false), "idle under 2 min stays live");
        assert!(wood.park_if_idle(121_000, policy, false, false));
        assert!(matches!(wood.state, WoodState::Sleeping { ref native_ref, delivered_epoch: 4, .. }
            if native_ref.as_deref() == Some("native-thread-1")));
        wood
    }

    #[test]
    fn active_sleeping_then_w1_warm_resume_on_a_valid_ref_and_small_drift() {
        let policy = DormancyPolicy::default();
        let mut wood = slept(&policy);
        let d = wood.on_reply(warm(200_000), &claude());
        assert_eq!(d.strategy, WakeStrategy::W1WarmResume);
        assert_eq!(d.resume_ref.as_deref(), Some("native-thread-1"));
        assert!(!d.reopened && wood.is_active());
    }

    #[test]
    fn viewed_idle_holds_to_eight_minutes_and_a_background_task_holds_uncapped() {
        let policy = DormancyPolicy::default();
        let mut wood = WoodClone::open(0, claude(), "i");
        wood.settled(0, Some("t".into()), 1);
        assert!(!wood.park_if_idle(300_000, &policy, true, false));
        assert!(wood.park_if_idle(480_000, &policy, true, false));
        let acp = ModelHarnessTuple::new("gemini-4-neon", HarnessKind::AntigravityAcp, Effort::XHigh);
        let mut busy = WoodClone::open(0, acp, "i");
        busy.settled(0, Some("t".into()), 1);
        assert!(!busy.park_if_idle(10 * 3_600_000, &policy, false, true), "a running background task pins it");
        assert!(busy.park_if_idle(1_800_000, &policy, false, false));
    }

    #[test]
    fn w2_re_anchors_after_compaction_or_a_large_drift() {
        let policy = DormancyPolicy::default();
        let mut wood = slept(&policy);
        let ctx = WakeContext {
            compacted_since_park: true,
            ..warm(200_000)
        };
        let d = wood.on_reply(ctx, &claude());
        assert_eq!(d.strategy, WakeStrategy::W2ReanchorInPlace);
        assert_eq!(d.resume_ref.as_deref(), Some("native-thread-1"));
        let mut wood = slept(&policy);
        let ctx = WakeContext {
            drift_rows: 500,
            ..warm(200_000)
        };
        assert_eq!(wood.on_reply(ctx, &claude()).strategy, WakeStrategy::W2ReanchorInPlace);
    }

    #[test]
    fn w3_cold_rehydrates_on_narrowed_authority_an_erased_row_a_switch_or_expiry() {
        let policy = DormancyPolicy::default();
        let cases: [fn(WakeContext) -> WakeContext; 4] = [
            |c| WakeContext { authority_narrowed: true, ..c },
            |c| WakeContext { erased_delivered_row: true, ..c },
            |c| WakeContext { expired: true, ..c },
            |c| WakeContext { crashed: true, ..c },
        ];
        for case in cases {
            let mut wood = slept(&policy);
            let d = wood.on_reply(case(warm(200_000)), &claude());
            assert_eq!(d.strategy, WakeStrategy::W3ColdRehydrate);
            assert_eq!(d.resume_ref, None);
            assert_eq!(wood.native_ref, None, "a cold wake forgets the old thread");
        }
        let mut wood = slept(&policy);
        let codex = ModelHarnessTuple::new("gpt-6.3-codex", HarnessKind::Codex, Effort::High);
        let d = wood.on_reply(warm(200_000), &codex);
        assert_eq!(d.strategy, WakeStrategy::W3ColdRehydrate, "a harness switch is cold");
        assert_eq!(wood.tuple, codex);
    }

    #[test]
    fn a_folded_lane_reopens_on_reply_101() {
        let policy = DormancyPolicy::default();
        let mut wood = WoodClone::open(0, claude(), "i");
        for n in 0..100u64 {
            wood.busy(n * 10);
            wood.settled(n * 10 + 5, Some("native-thread-1".into()), n);
        }
        assert_eq!(wood.replies, 100);
        assert!(wood.park_if_idle(10_000_000, &policy, false, false));
        wood.fold(20_000_000);
        assert_eq!(
            wood.state,
            WoodState::Folded {
                folded_at_ms: 20_000_000,
                replies: 100
            }
        );
        // Reply #101: the thread has no terminal close; the fold reopens.
        let d = wood.on_reply(warm(30_000_000), &claude());
        assert!(d.reopened);
        assert!(wood.is_active());
        assert_eq!(d.strategy, WakeStrategy::W1WarmResume);
        wood.settled(30_000_100, None, 101);
        assert_eq!(wood.replies, 101);
        // A resident (raw API) clone has no native thread: a warm wake becomes a re-anchor.
        let ember = ModelHarnessTuple::new("muse-ember-1.1", HarnessKind::RawApiCpa, Effort::Max);
        let mut resident = WoodClone::open(0, ember.clone(), "cpa");
        resident.settled(0, Some("transcript".into()), 1);
        resident.fold(1);
        let d = resident.on_reply(warm(2), &ember);
        assert!(d.reopened);
        assert_eq!(d.strategy, WakeStrategy::W2ReanchorInPlace);
    }
}
