// PORTED FROM crates/oneiron/src/team/team_shape.rs @ fc850abbb26
//! The closed vocabulary of team shapes the planner commits to: who decides (the pattern) at a width. Solo is the
//! width-1 shape the planner starts from; the six others are the pattern skills. Width has no count cap: a team
//! runs at its floor or wider. The lessons are those of the team-shape skill, in the order it teaches them
//! (also from `crates/oneiron/src/agent_dispatch/team_shape.rs`).

use serde::{Deserialize, Serialize};

/// Who decides in a team. Whether a team converges on one answer or diverges is a setting of the pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoordinationPattern {
    Solo,
    CeoDecides,
    Committee,
    Vote,
    Market,
    Rotation,
    /// Peers on near-identical local jobs: each takes its own task of the board, and nobody decides between them
    /// (no ballot, no pick). The lead closes the board's task.
    Peer,
}

impl CoordinationPattern {
    pub const ALL: [Self; 7] = [
        Self::Solo,
        Self::CeoDecides,
        Self::Committee,
        Self::Vote,
        Self::Market,
        Self::Rotation,
        Self::Peer,
    ];

    /// The pattern a token names: its own word, or the old aliases `ceo` and `council`; case and outer blanks
    /// are ignored. `None` for any other word.
    #[must_use]
    pub fn from_token(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "solo" => Some(Self::Solo),
            "ceo_decides" | "ceo" => Some(Self::CeoDecides),
            "committee" | "council" => Some(Self::Committee),
            "vote" => Some(Self::Vote),
            "market" => Some(Self::Market),
            "rotation" => Some(Self::Rotation),
            "peer" => Some(Self::Peer),
            _ => None,
        }
    }

    /// The pattern's own word.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Solo => "solo",
            Self::CeoDecides => "ceo_decides",
            Self::Committee => "committee",
            Self::Vote => "vote",
            Self::Market => "market",
            Self::Rotation => "rotation",
            Self::Peer => "peer",
        }
    }

    /// Whether the pattern runs more than one agent by construction.
    #[must_use]
    pub const fn is_team(self) -> bool {
        !matches!(self, Self::Solo)
    }

    /// The smallest width at which the pattern means anything.
    #[must_use]
    pub const fn min_width(self) -> u32 {
        match self {
            Self::Solo => 1,
            Self::CeoDecides | Self::Market | Self::Peer => 2,
            Self::Committee | Self::Vote | Self::Rotation => 3,
        }
    }

    /// Solo is exactly one agent; a team runs at its floor or wider. No count cap.
    #[must_use]
    pub const fn admits_width(self, width: u32) -> bool {
        match self {
            Self::Solo => width == 1,
            _ => width >= self.min_width(),
        }
    }
}

/// A concrete shape a plan commits to: a pattern at a width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamShape {
    pub pattern: CoordinationPattern,
    pub width: u32,
}

impl TeamShape {
    pub const SOLO: Self = Self { pattern: CoordinationPattern::Solo, width: 1 };

    /// The stable token: `pattern`, or `pattern:width` past solo.
    #[must_use]
    pub fn token(&self) -> String {
        if self.pattern == CoordinationPattern::Solo {
            self.pattern.as_str().to_owned()
        } else {
            format!("{}:{}", self.pattern.as_str(), self.width)
        }
    }
}

/// The team-shape skill's lessons, in the order it teaches them; the planner puts the ones that fired in its `why`.
pub const TEAM_SHAPE_LESSONS: [&str; 7] = [
    "solo first: when one agent already succeeds often, adding agents tends to hurt",
    "a team must beat solo at equal budget, not at ten times the spend",
    "committee narrows ideas: strong for researching what exists, late on generative work",
    "vote judges between finished options; debate only on request",
    "market needs a referee signed before the work: a test, a holdout, a pinned judge",
    "width has no count cap; the budget is the cap, and the plan states it before launch",
    "a fresh agent takes over with the best result alone: the working folder and the notes of the run before stay behind",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_token_reads_back_and_takes_the_old_aliases() {
        for pattern in CoordinationPattern::ALL {
            assert_eq!(CoordinationPattern::from_token(pattern.as_str()), Some(pattern));
        }
        assert_eq!(CoordinationPattern::from_token(" CEO "), Some(CoordinationPattern::CeoDecides));
        assert_eq!(CoordinationPattern::from_token("council"), Some(CoordinationPattern::Committee));
        assert_eq!(CoordinationPattern::from_token("debate"), None);
    }

    #[test]
    fn solo_is_one_agent_and_a_team_has_a_floor_and_no_cap() {
        assert!(CoordinationPattern::Solo.admits_width(1));
        assert!(!CoordinationPattern::Solo.admits_width(2));
        assert!(!CoordinationPattern::Market.admits_width(1));
        assert!(CoordinationPattern::Market.admits_width(2));
        assert!(!CoordinationPattern::Vote.admits_width(2));
        assert!(CoordinationPattern::Vote.admits_width(u32::MAX));
        assert_eq!(TeamShape::SOLO.token(), "solo");
        assert_eq!(TeamShape { pattern: CoordinationPattern::Vote, width: 5 }.token(), "vote:5");
    }
}
