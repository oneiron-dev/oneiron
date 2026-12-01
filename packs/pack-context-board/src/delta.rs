//! Keyframes and deltas: a frame as a full text or as the lines that changed against a base the caller names.
//! Pure. What a connection was last handed, and the coalescing of frames on a carrier, are a host's.
//!
//! SIGNATURES ONLY: the bodies are ported behind them.
#![allow(unused_variables)]

use crate::forms::DeltaLine;
use std::collections::BTreeMap;

/// One frame as a delta is made from it: its epoch, its full text, and its lines by key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub epoch: u64,
    pub keyframe: String,
    pub rows: BTreeMap<String, String>,
}

/// A full frame, or the changed lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameKind {
    Keyframe(String),
    Delta(Vec<DeltaLine>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamFrame {
    pub epoch: u64,
    pub kind: FrameKind,
}

/// The base a caller named, as the board found it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base<'a> {
    /// A kept frame of the same run that can be a base.
    Known(&'a Snapshot),
    /// No such frame, a frame of another run, a folded frame or a sealed one: the answer is a full frame.
    NotABase,
}

impl Snapshot {
    pub fn as_keyframe(&self) -> StreamFrame {
        todo!("ported behind this signature")
    }
    /// The frame to hand a reader who holds `previous`: a keyframe when there is none, when the epoch differs or
    /// when a line of the previous is gone; the changed lines otherwise (keys and lines one physical line each,
    /// in key order, the last write of a key winning); `None` when nothing changed.
    pub fn frame_since(&self, previous: Option<&Snapshot>) -> Option<StreamFrame> {
        todo!("ported behind this signature")
    }
    /// The frame against the base the caller named: always a frame; a full one unless the base is known and a
    /// delta against it exists.
    pub fn frame_against(&self, base: Base<'_>) -> StreamFrame {
        todo!("ported behind this signature")
    }
}

/// What applying a frame did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyOutcome {
    KeyframeTaken { previous_epoch: Option<u64> },
    DeltaApplied { rows: usize },
    IgnoredStale { held_epoch: Option<u64> },
    IgnoredUntilKeyframe { held_epoch: Option<u64> },
}

/// What a reader holds after the frames applied so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppliedState {
    pub epoch: Option<u64>,
    pub keyframe: Option<String>,
    pub delta_overlay: BTreeMap<String, String>,
}

impl AppliedState {
    /// Applies one frame: a keyframe of an older epoch and a delta of another epoch are ignored.
    pub fn apply(&mut self, frame: StreamFrame) -> ApplyOutcome {
        todo!("ported behind this signature")
    }
}
