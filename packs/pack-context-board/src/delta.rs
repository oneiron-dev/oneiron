// PORTED FROM crates/oneiron/src/context_board/stream/frames.rs @ fc850abbb26
//! Keyframes and deltas: a frame as a full text or as the lines that changed against a base the caller names.
//! Pure. What a connection was last handed, and the coalescing of frames on a carrier, are a host's.

use crate::forms::DeltaLine;
use crate::frame::one_line;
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
        StreamFrame { epoch: self.epoch, kind: FrameKind::Keyframe(self.keyframe.clone()) }
    }
    /// The frame to hand a reader who holds `previous`: a keyframe when there is none, when the epoch differs or
    /// when a line of the previous is gone; the changed lines otherwise (keys and lines one physical line each,
    /// in key order, the last write of a key winning); `None` when nothing changed.
    pub fn frame_since(&self, previous: Option<&Snapshot>) -> Option<StreamFrame> {
        let Some(old) = previous else { return Some(self.as_keyframe()) };
        if old.epoch != self.epoch || old.rows.keys().any(|key| !self.rows.contains_key(key)) {
            return Some(self.as_keyframe());
        }
        // Fence before ordering: two keys that meet after the fence keep the last write, as the overlay does.
        let mut fenced = BTreeMap::new();
        for (key, line) in self.rows.iter().filter(|(key, line)| old.rows.get(*key) != Some(*line)) {
            fenced.insert(one_line(key), one_line(line));
        }
        let lines: Vec<DeltaLine> = fenced.into_iter().map(|(key, line)| DeltaLine { key, line }).collect();
        (!lines.is_empty()).then_some(StreamFrame { epoch: self.epoch, kind: FrameKind::Delta(lines) })
    }
    /// The frame against the base the caller named: always a frame. A full one unless the base is known and can be
    /// a base; against such a base the changed lines, which are none when nothing changed.
    pub fn frame_against(&self, base: Base<'_>) -> StreamFrame {
        match base {
            Base::Known(previous) => self.frame_since(Some(previous)).unwrap_or(StreamFrame { epoch: self.epoch, kind: FrameKind::Delta(Vec::new()) }),
            Base::NotABase => self.as_keyframe(),
        }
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
        match frame.kind {
            FrameKind::Keyframe(text) => {
                if self.epoch.is_some_and(|held| frame.epoch < held) {
                    return ApplyOutcome::IgnoredStale { held_epoch: self.epoch };
                }
                let previous_epoch = self.epoch;
                self.epoch = Some(frame.epoch);
                self.keyframe = Some(text);
                self.delta_overlay.clear();
                ApplyOutcome::KeyframeTaken { previous_epoch }
            }
            FrameKind::Delta(lines) => {
                if self.epoch != Some(frame.epoch) {
                    return if self.epoch.is_some_and(|held| frame.epoch < held) { ApplyOutcome::IgnoredStale { held_epoch: self.epoch } } else { ApplyOutcome::IgnoredUntilKeyframe { held_epoch: self.epoch } };
                }
                let rows = lines.len();
                for line in lines {
                    self.delta_overlay.insert(one_line(&line.key), one_line(&line.line));
                }
                ApplyOutcome::DeltaApplied { rows }
            }
        }
    }
}
