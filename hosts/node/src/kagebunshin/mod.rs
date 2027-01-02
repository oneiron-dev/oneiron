//! Kagebunshin: the native host supervisor of a Being's forks (F17 + F18 + F52), with no Python and no `sol`.
//!
//! A Being starts at zero forks. Each fork is one execution lane of it, bound to an anchor and keyed by
//! [`LaneKey`] (`(vault, PrincipalId, lane)`, the clock's own [`ClockLaneKey`]), so that any number of forks of the
//! same Being in the same room never share a lock, a journal or a workspace. A fork runs on any
//! [`ModelHarnessTuple`] through a [`drivers::HarnessDriver`]: the Oneiron-native / raw API driver (which retires
//! `sol` and `rlm.spawn` with a native recursive Shadow Clone loop), Claude Code, Antigravity (CLI and ACP) and
//! Codex.
//!
//! The pieces:
//! - [`door`]: the vault's door, spoken directly through `host_door_client` (no `oneiron call` subprocess, no
//!   `nyx-seat-client`), behind [`door::KagebunshinDoor`] so a test can stand in for it.
//! - [`supervisor`]: multi-Being × multi-fork supervision: fenced lane claims, heartbeat, incremental streams,
//!   results, run-id → process-group cancel, Wood Clone dormancy and attempt-scoped Shadow Clones.
//! - [`dormancy`]: the Wood Clone state machine and the W1/W2/W3 wake decision.
//! - [`room_seat`]: the room seat's debounce/burst settler, `/stop` bypass, subscription frames and idempotent
//!   delivery (retiring `nyx_seat_runner.py`).
//! - [`persist`]: crash-safe state (`tmp + sync_all + rename`, 0600).
//! - [`process`]: owned process groups: `SIGTERM` → grace → `SIGKILL`, zombies reaped, no `/proc` scan.
//! - [`retire`]: the systemd units and the cutover checklist that replace the Python watchers and `sol`.

pub mod door;
pub mod dormancy;
pub mod dreamer_recipe;
pub mod drivers;
pub mod persist;
pub mod process;
pub mod retire;
pub mod room_seat;
pub mod supervisor;

pub use crate::clock::{ClockAnchorKind, ClockLaneKey};
use core_base::{Id, Purpose};
use forms_dispatch::{CareEffort, CloneArchetype, ForkSpec, HarnessWant};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The lane key of a fork: the clock's own, so that a fork's supervisor lane and its clock lane are one.
pub type LaneKey = ClockLaneKey;

/// The id of a run as the vault's forms name it. A run of this host alone (a room seat's turn) has a name and no id of
/// the vault's: it gets one of its own, the same each time.
pub fn attempt_id(run: &str) -> Id {
    serde_json::from_value(run.into()).unwrap_or_else(|_| Id::of(Purpose::new("kagebunshin.attempt"), &[run.as_bytes()]))
}

/// The named presets over the fork dials (identity, read scope, comm, anchor, engine, lease and depth, settle).
/// They are presets, not a closed list of what may run: any record of dials can be built and run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForkArchetype {
    /// Durable fork bound to a conversation (channel, expanded thread, DM). Parks when idle, folds when quiet and
    /// reopens on the next reply.
    WoodClone,
    /// Attempt-scoped shallow fork of the Being: shares memory, runs on any tuple, returns a deliverable and a
    /// takeaway delta, and poofs when the attempt settles.
    ShadowClone,
    /// An independent critic or wide sweep that must not start from the parent's beliefs.
    Worker,
    /// An agent loop with no vault memory.
    FunctionFork,
    /// A read-only fork that answers one call.
    ReaderFork,
    /// A rootless wake-anchored run (Dreamer, Coach, watchers, timers).
    OccurrenceFork,
}

impl ForkArchetype {
    pub const ALL: [Self; 6] = [
        Self::WoodClone,
        Self::ShadowClone,
        Self::Worker,
        Self::FunctionFork,
        Self::ReaderFork,
        Self::OccurrenceFork,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            Self::WoodClone => "wood_clone",
            Self::ShadowClone => "shadow_clone",
            Self::Worker => "worker",
            Self::FunctionFork => "function_fork",
            Self::ReaderFork => "reader_fork",
            Self::OccurrenceFork => "occurrence_fork",
        }
    }

    /// The archetype a launch names: its wire name, or the short words of the seat-attach launches (`wood`, `shadow`).
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "wood_clone" | "wood" => Self::WoodClone,
            "shadow_clone" | "shadow" => Self::ShadowClone,
            "worker" => Self::Worker,
            "function_fork" | "function" => Self::FunctionFork,
            "reader_fork" | "reader" => Self::ReaderFork,
            "occurrence_fork" | "occurrence" => Self::OccurrenceFork,
            _ => return None,
        })
    }

    /// The preset a fork's spec names. A home line lasts as a Wood Clone does; an archetype of somebody's own is the
    /// preset of that name, else the one that settles as its spec says.
    pub fn of_spec(spec: &ForkSpec) -> Self {
        match &spec.archetype {
            CloneArchetype::WoodClone | CloneArchetype::HomeFork => Self::WoodClone,
            CloneArchetype::ShadowClone => Self::ShadowClone,
            CloneArchetype::Worker => Self::Worker,
            CloneArchetype::FunctionFork => Self::FunctionFork,
            CloneArchetype::ReaderFork => Self::ReaderFork,
            CloneArchetype::OccurrenceFork => Self::OccurrenceFork,
            CloneArchetype::Custom(name) => {
                Self::parse(name).unwrap_or(if spec.settle.poof_on_end { Self::Worker } else { Self::WoodClone })
            }
        }
    }

    /// What binds a fork of this archetype, and so its lane.
    pub fn anchor_kind(self) -> ClockAnchorKind {
        match self {
            Self::WoodClone => ClockAnchorKind::Thread,
            Self::ShadowClone | Self::Worker | Self::FunctionFork => ClockAnchorKind::Attempt,
            Self::ReaderFork => ClockAnchorKind::Call,
            Self::OccurrenceFork => ClockAnchorKind::Occurrence,
        }
    }

    /// Whether the fork reads and writes the Being's own memory (self, diary, skills, working set).
    pub fn shares_memory(self) -> bool {
        matches!(self, Self::WoodClone | Self::ShadowClone | Self::OccurrenceFork)
    }

    /// Whether the fork must change nothing where it runs (a harness sandbox is made read-only for it).
    pub fn read_only(self) -> bool {
        matches!(self, Self::ShadowClone | Self::ReaderFork)
    }

    /// Whether the fork ends with its anchor (`fork.on_settle` poofs it); a Wood Clone only folds.
    pub fn poofs_on_settle(self) -> bool {
        !matches!(self, Self::WoodClone)
    }

    /// The stream label of the result the fork delivers through `seatattach.result`.
    pub fn stream_label(self, failed: bool) -> &'static str {
        match (failed, self) {
            (true, _) => STREAM_FAILURE,
            (false, Self::ShadowClone) => STREAM_SHADOW,
            (false, _) => STREAM_REPORT,
        }
    }
}

pub const STREAM_REPORT: &str = "wood_clone.report";
pub const STREAM_SHADOW: &str = "shadow_clone.summary";
pub const STREAM_FAILURE: &str = "wood_clone.failure";

/// The harness kinds a fork can run on. A harness instance (which machine, which login) is chosen at bind time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HarnessKind {
    /// Oneiron assembles the context itself and calls the model directly (the vault's own loop seat).
    OneironNative,
    /// A raw OpenAI- or Anthropic-compatible endpoint (a loopback CPA), driven by the host in pure Rust.
    RawApiCpa,
    ClaudeCode,
    AntigravityCli,
    AntigravityAcp,
    Codex,
}

impl HarnessKind {
    pub const ALL: [Self; 6] = [
        Self::OneironNative,
        Self::RawApiCpa,
        Self::ClaudeCode,
        Self::AntigravityCli,
        Self::AntigravityAcp,
        Self::Codex,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            Self::OneironNative => "oneiron-native",
            Self::RawApiCpa => "raw-api-cpa",
            Self::ClaudeCode => "claude-code",
            Self::AntigravityCli => "antigravity-cli",
            Self::AntigravityAcp => "antigravity-acp",
            Self::Codex => "codex",
        }
    }

    /// A harness a launch names, under its wire name or the names the seat-attach launches used.
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "oneiron-native" | "oneiron" | "native" | "loop" => Self::OneironNative,
            "raw-api-cpa" | "raw-api" | "cpa" => Self::RawApiCpa,
            "claude-code" | "claude" => Self::ClaudeCode,
            "antigravity-cli" | "agy" | "antigravity" => Self::AntigravityCli,
            "antigravity-acp" | "acp" => Self::AntigravityAcp,
            "codex" => Self::Codex,
            _ => return None,
        })
    }

    /// The harness signed in for a model when the launch names none (`muse-`/`meta-` models go to the raw CPA
    /// endpoint, never to a `prime-agent`/`sol` wrapper).
    pub fn for_model(model: &str) -> Option<Self> {
        let digit_after_o =
            model.starts_with('o') && model.as_bytes().get(1).is_some_and(u8::is_ascii_digit);
        if model.starts_with("claude-") {
            Some(Self::ClaudeCode)
        } else if model.starts_with("gemini-") {
            Some(Self::AntigravityCli)
        } else if model.starts_with("muse-") || model.starts_with("meta-") {
            Some(Self::RawApiCpa)
        } else if model.starts_with("codex") || model.starts_with("gpt-") || digit_after_o {
            Some(Self::Codex)
        } else {
            None
        }
    }

    pub fn delivery(self) -> ContextDelivery {
        ContextDelivery::of(self)
    }
}

impl fmt::Display for HarnessKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.wire())
    }
}

/// The care ladder, never baked into a model slug. `NotApplicable` is for models with no reasoning dial.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    Light,
    Medium,
    #[default]
    High,
    #[serde(rename = "xhigh")]
    XHigh,
    Max,
    NotApplicable,
}

impl Effort {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
            Self::NotApplicable => "not_applicable",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "light" | "low" => Self::Light,
            "medium" => Self::Medium,
            "high" => Self::High,
            "xhigh" | "x-high" | "extra-high" => Self::XHigh,
            "max" => Self::Max,
            "not_applicable" | "n/a" => Self::NotApplicable,
            _ => return None,
        })
    }

    /// The OpenAI-compatible `reasoning_effort` value: the ladder's own word; none where it does not apply.
    pub fn reasoning_effort(self) -> Option<&'static str> {
        (self != Self::NotApplicable).then(|| self.wire())
    }

    /// An Anthropic `thinking.budget_tokens` for the ladder; none where it does not apply.
    pub fn thinking_budget(self) -> Option<u64> {
        match self {
            Self::Light => Some(2_048),
            Self::Medium => Some(8_192),
            Self::High => Some(16_384),
            Self::XHigh => Some(32_768),
            Self::Max => Some(63_999),
            Self::NotApplicable => None,
        }
    }
}

impl From<CareEffort> for Effort {
    fn from(effort: CareEffort) -> Self {
        match effort {
            CareEffort::Light => Self::Light,
            CareEffort::Medium => Self::Medium,
            CareEffort::High => Self::High,
            CareEffort::XHigh => Self::XHigh,
            CareEffort::Max => Self::Max,
            CareEffort::NotApplicable => Self::NotApplicable,
        }
    }
}

impl From<Effort> for CareEffort {
    fn from(effort: Effort) -> Self {
        match effort {
            Effort::Light => Self::Light,
            Effort::Medium => Self::Medium,
            Effort::High => Self::High,
            Effort::XHigh => Self::XHigh,
            Effort::Max => Self::Max,
            Effort::NotApplicable => Self::NotApplicable,
        }
    }
}

/// What a fork runs on: a portable `want`, bound to a harness instance at run time.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelHarnessTuple {
    pub model: String,
    pub harness: HarnessKind,
    #[serde(default)]
    pub effort: Effort,
}

impl ModelHarnessTuple {
    pub fn new(model: &str, harness: HarnessKind, effort: Effort) -> Self {
        Self {
            model: model.into(),
            harness,
            effort,
        }
    }

    /// A tuple for a model alone: its harness by prefix.
    pub fn for_model(model: &str, effort: Effort) -> Option<Self> {
        Some(Self::new(model, HarnessKind::for_model(model)?, effort))
    }

    /// The tuple as the spec of a fork asks for it.
    pub fn want(&self) -> HarnessWant {
        HarnessWant {
            model: Some(self.model.clone()),
            harness: Some(self.harness.wire().into()),
            effort: Some(self.effort.into()),
        }
    }

    /// Whether moving from `self` to `next` leaves the native thread behind (a harness or model-family switch).
    pub fn switches_from(&self, next: &Self) -> bool {
        let family = |m: &str| m.split('-').next().unwrap_or(m).to_owned();
        self.harness != next.harness || family(&self.model) != family(&next.model)
    }
}

/// The two context regimes: Oneiron assembles the whole context each turn, or a harness keeps its own thread and
/// Oneiron streams frames into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextRegime {
    Resident,
    #[serde(rename = "stream_v2")]
    StreamV2,
}

/// How a fork is woken after it slept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WakeStrategy {
    /// Resume the live native thread with a delta (corrections first).
    W1WarmResume,
    /// Re-anchor in place with a keyframe (`board.refresh`), after native compaction or a large drift.
    W2ReanchorInPlace,
    /// A fresh native session with a keyframe and the recent window.
    W3ColdRehydrate,
}

/// How faithfully an adapter keeps a transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptFidelity {
    FullNative,
    ObservedStream,
    DoorOnly,
}

/// How a fold is carried into the harness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoldMode {
    Span,
    WholeWindowWithKeepHints,
}

/// The machine-readable context delivery table every adapter declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextDelivery {
    pub regime: ContextRegime,
    /// Oneiron assembles the prompt (cached prefix + append-only log + live board tail).
    pub assembles: bool,
    pub history_inject: bool,
    /// The harness compacts its own thread (a wake after compaction is W2).
    pub native_compaction: bool,
    pub fold: FoldMode,
    pub transcript: TranscriptFidelity,
    pub prompt_cache: bool,
    pub resume: bool,
    pub steer_mid_turn: bool,
    /// The harness may resume a session on its own at start (Antigravity): quiesce it before MCP attaches.
    pub startup_auto_resume: bool,
    /// The harness may start turns of its own after a settle (background commands, timers): adopt or fence them.
    pub unsolicited_turn_adopt: bool,
    pub wake_strategies: [bool; 3],
}

impl ContextDelivery {
    pub fn of(harness: HarnessKind) -> Self {
        let resident = Self {
            regime: ContextRegime::Resident,
            assembles: true,
            history_inject: true,
            native_compaction: false,
            fold: FoldMode::Span,
            transcript: TranscriptFidelity::FullNative,
            prompt_cache: true,
            resume: false,
            steer_mid_turn: true,
            startup_auto_resume: false,
            unsolicited_turn_adopt: false,
            // A resident fork is assembled fresh each turn: there is no native thread to resume.
            wake_strategies: [false, true, true],
        };
        let stream = Self {
            regime: ContextRegime::StreamV2,
            assembles: false,
            history_inject: false,
            native_compaction: true,
            fold: FoldMode::WholeWindowWithKeepHints,
            transcript: TranscriptFidelity::ObservedStream,
            prompt_cache: true,
            resume: true,
            steer_mid_turn: false,
            startup_auto_resume: false,
            unsolicited_turn_adopt: false,
            wake_strategies: [true, true, true],
        };
        match harness {
            HarnessKind::OneironNative | HarnessKind::RawApiCpa => resident,
            HarnessKind::ClaudeCode | HarnessKind::Codex => stream,
            HarnessKind::AntigravityCli => Self {
                transcript: TranscriptFidelity::DoorOnly,
                ..stream
            },
            HarnessKind::AntigravityAcp => Self {
                steer_mid_turn: true,
                startup_auto_resume: true,
                unsolicited_turn_adopt: true,
                ..stream
            },
        }
    }

    pub fn allows(&self, strategy: WakeStrategy) -> bool {
        self.wake_strategies[match strategy {
            WakeStrategy::W1WarmResume => 0,
            WakeStrategy::W2ReanchorInPlace => 1,
            WakeStrategy::W3ColdRehydrate => 2,
        }]
    }
}

/// The process-idle clock of `fork.dormancy` v1: every value is a Setting, changeable at any time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DormancyPolicy {
    /// A verified fast-resume harness (Claude Code, Codex) is released after this much idle.
    pub fast_resume_idle_ms: u64,
    /// While a person views the fork in the UI: this much idle in all, counted from the start of the idle.
    pub viewed_idle_ms: u64,
    /// Heavy startup / Antigravity ACP / a harness that cannot resume.
    pub heavy_idle_ms: u64,
    /// A delegated daemon.
    pub delegated_idle_ms: u64,
    /// Native / print / raw API: nothing to keep, released at once.
    pub resident_idle_ms: u64,
    /// A running background task of the harness (a command, a dev server) holds the process with no ceiling: it
    /// dies with the process. An Antigravity ACP fork separates that hold from the idle park.
    pub hold_for_background_task: bool,
}

impl Default for DormancyPolicy {
    fn default() -> Self {
        Self {
            fast_resume_idle_ms: 2 * 60_000,
            viewed_idle_ms: 8 * 60_000,
            heavy_idle_ms: 30 * 60_000,
            delegated_idle_ms: 90 * 60_000,
            resident_idle_ms: 0,
            hold_for_background_task: true,
        }
    }
}

impl DormancyPolicy {
    /// How long an idle fork's process is kept before it parks; `None`: held, with no ceiling, for a running
    /// background task.
    pub fn idle_budget_ms(
        &self,
        harness: HarnessKind,
        viewed: bool,
        background_task: bool,
    ) -> Option<u64> {
        if background_task && self.hold_for_background_task && !harness.delivery().assembles {
            return None;
        }
        let base = match harness {
            HarnessKind::OneironNative | HarnessKind::RawApiCpa => return Some(self.resident_idle_ms),
            HarnessKind::ClaudeCode | HarnessKind::Codex => self.fast_resume_idle_ms,
            HarnessKind::AntigravityCli => self.resident_idle_ms,
            HarnessKind::AntigravityAcp => self.heavy_idle_ms,
        };
        Some(if viewed && harness.delivery().resume {
            base.max(self.viewed_idle_ms)
        } else {
            base
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archetypes_map_to_anchors_labels_and_settle() {
        for a in ForkArchetype::ALL {
            assert_eq!(ForkArchetype::parse(a.wire()), Some(a));
        }
        assert_eq!(ForkArchetype::parse("shadow"), Some(ForkArchetype::ShadowClone));
        assert_eq!(ForkArchetype::WoodClone.anchor_kind(), ClockAnchorKind::Thread);
        assert_eq!(ForkArchetype::ShadowClone.anchor_kind(), ClockAnchorKind::Attempt);
        assert!(!ForkArchetype::WoodClone.poofs_on_settle());
        assert!(ForkArchetype::ShadowClone.poofs_on_settle());
        assert!(ForkArchetype::ShadowClone.read_only() && !ForkArchetype::WoodClone.read_only());
        assert_eq!(ForkArchetype::WoodClone.stream_label(false), STREAM_REPORT);
        assert_eq!(ForkArchetype::ShadowClone.stream_label(false), STREAM_SHADOW);
        assert_eq!(ForkArchetype::ShadowClone.stream_label(true), STREAM_FAILURE);
    }

    #[test]
    fn harness_routing_effort_and_tuples() {
        for h in HarnessKind::ALL {
            assert_eq!(HarnessKind::parse(h.wire()), Some(h));
        }
        assert_eq!(HarnessKind::for_model("muse-ember-1.1"), Some(HarnessKind::RawApiCpa));
        assert_eq!(HarnessKind::for_model("claude-opus-5-5"), Some(HarnessKind::ClaudeCode));
        assert_eq!(HarnessKind::for_model("gemini-4-neon-xhigh"), Some(HarnessKind::AntigravityCli));
        assert_eq!(HarnessKind::for_model("gpt-6.3-codex"), Some(HarnessKind::Codex));
        assert_eq!(HarnessKind::for_model("o4-mini"), Some(HarnessKind::Codex));
        assert_eq!(HarnessKind::for_model("unknown"), None);
        assert_eq!(Effort::Max.reasoning_effort(), Some("max"));
        assert_eq!(Effort::NotApplicable.reasoning_effort(), None);
        assert_eq!(serde_json::to_value(Effort::XHigh).unwrap(), "xhigh");
        assert_eq!(serde_json::from_value::<Effort>("max".into()).unwrap(), Effort::Max);
        let ember = ModelHarnessTuple::for_model("muse-ember-1.1", Effort::Max).unwrap();
        let claude = ModelHarnessTuple::for_model("claude-opus-5-5", Effort::High).unwrap();
        assert!(ember.switches_from(&claude));
        assert!(!ember.switches_from(&ModelHarnessTuple { effort: Effort::Light, ..ember.clone() }));
    }

    #[test]
    fn delivery_table_and_dormancy_settings() {
        assert_eq!(HarnessKind::RawApiCpa.delivery().regime, ContextRegime::Resident);
        assert_eq!(HarnessKind::ClaudeCode.delivery().regime, ContextRegime::StreamV2);
        assert!(HarnessKind::AntigravityAcp.delivery().startup_auto_resume);
        assert!(!HarnessKind::RawApiCpa.delivery().allows(WakeStrategy::W1WarmResume));
        assert!(HarnessKind::Codex.delivery().allows(WakeStrategy::W1WarmResume));
        let p = DormancyPolicy::default();
        assert_eq!(p.idle_budget_ms(HarnessKind::ClaudeCode, false, false), Some(120_000));
        assert_eq!(p.idle_budget_ms(HarnessKind::ClaudeCode, true, false), Some(480_000));
        assert_eq!(p.idle_budget_ms(HarnessKind::AntigravityAcp, false, false), Some(1_800_000));
        assert_eq!(p.idle_budget_ms(HarnessKind::AntigravityAcp, false, true), None);
        assert_eq!(p.idle_budget_ms(HarnessKind::RawApiCpa, true, true), Some(0));
        let custom: DormancyPolicy = serde_json::from_str(r#"{"fast_resume_idle_ms": 5}"#).unwrap();
        assert_eq!(custom.fast_resume_idle_ms, 5);
        assert_eq!(custom.heavy_idle_ms, 1_800_000);
    }
}
