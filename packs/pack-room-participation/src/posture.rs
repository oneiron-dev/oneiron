// PORTED FROM crates/oneiron/src/context_board/room.rs @ fc850abbb26
//! A room's posture for one agent: a mode and a bar, read from the Settings `room.posture` and `room.bar`. Where two
//! values meet (a room's and an agent's, a project's and a vault's), the stricter of each half stands.

/// How freely an agent speaks in a room, from the freest to the strictest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum PostureMode {
    /// It may speak up unasked, where it is the host or already takes part.
    #[default]
    Chime,
    /// It speaks only when it is named or holds a task there.
    AskedOnly,
    /// It is held back.
    Silent,
}

/// How much a reason to speak must weigh, from the lowest to the highest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum PostureBar {
    Low,
    #[default]
    Medium,
    High,
}

/// One agent's posture in one room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Posture {
    pub mode: PostureMode,
    pub bar: PostureBar,
}

impl PostureMode {
    /// The value of `room.posture` this mode is; `None` for any other name.
    pub fn from_setting(name: &str) -> Option<Self> {
        match name {
            "chime" => Some(Self::Chime),
            "asked_only" => Some(Self::AskedOnly),
            "silent" => Some(Self::Silent),
            _ => None,
        }
    }

    pub const fn setting(self) -> &'static str {
        match self {
            Self::Chime => "chime",
            Self::AskedOnly => "asked_only",
            Self::Silent => "silent",
        }
    }
}

impl PostureBar {
    /// The value of `room.bar` this bar is; `None` for any other name.
    pub fn from_setting(name: &str) -> Option<Self> {
        match name {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            _ => None,
        }
    }

    pub const fn setting(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

impl Posture {
    /// The posture where `self` and `other` meet: the stricter mode and the higher bar, each half alone.
    #[must_use]
    pub fn stricter(self, other: Self) -> Self {
        Self {
            mode: self.mode.max(other.mode),
            bar: self.bar.max(other.bar),
        }
    }

    /// Whether the agent may speak up unasked: only under `chime`; `asked_only` and `silent` hold it back.
    pub const fn may_chime(self) -> bool {
        matches!(self.mode, PostureMode::Chime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const MODES: [PostureMode; 3] = [
        PostureMode::Chime,
        PostureMode::AskedOnly,
        PostureMode::Silent,
    ];
    const BARS: [PostureBar; 3] = [PostureBar::Low, PostureBar::Medium, PostureBar::High];

    #[test]
    fn the_defaults_are_chime_and_medium_and_every_setting_name_reads_back() {
        assert_eq!(
            Posture::default(),
            Posture {
                mode: PostureMode::Chime,
                bar: PostureBar::Medium
            }
        );
        for mode in MODES {
            assert_eq!(PostureMode::from_setting(mode.setting()), Some(mode));
        }
        for bar in BARS {
            assert_eq!(PostureBar::from_setting(bar.setting()), Some(bar));
        }
        assert_eq!(PostureMode::from_setting("asked-only"), None);
        assert_eq!(PostureBar::from_setting("med"), None);
    }

    #[test]
    fn asked_only_and_silent_hold_an_agent_back() {
        let held: Vec<bool> = MODES
            .iter()
            .map(|&mode| {
                Posture {
                    mode,
                    bar: PostureBar::Low,
                }
                .may_chime()
            })
            .collect();
        assert_eq!(held, [true, false, false]);
    }

    proptest! {
        #[test]
        fn where_two_postures_meet_the_stricter_half_stands_in_either_order(a in 0usize..3, b in 0usize..3, c in 0usize..3, d in 0usize..3) {
            let one = Posture { mode: MODES[a], bar: BARS[b] };
            let two = Posture { mode: MODES[c], bar: BARS[d] };
            let met = one.stricter(two);
            prop_assert_eq!(met, two.stricter(one));
            prop_assert_eq!(met.mode, MODES[a.max(c)]);
            prop_assert_eq!(met.bar, BARS[b.max(d)]);
            prop_assert_eq!(met.stricter(one), met);
        }
    }
}
