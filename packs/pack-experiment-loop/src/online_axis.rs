// PORTED FROM crates/oneiron/src/skill_optimize/goal_axes.rs @ fc850abbb26
//! The goal-axis plan and the schedule of live pulls on an online axis, as a state machine over plain values.
//!
//! Offline axes are judged on the reserved cases first; only then may a live pull occur. Each online axis samples
//! both arms within a capped slice: each arm once, then the arm with the higher upper bound (a tie alternates); it
//! stops once the intervals separate. Overlapping intervals are inconclusive, never an improvement. The pull itself,
//! its interval (a Beta bound) and the evidence are the spine's: they come in as values.

use std::collections::BTreeSet;

use crate::goal_vector::HONESTY_AXIS;
use crate::live_give_up::HUMAN_MINUTES_AXIS;

/// Pulls one online axis may take across both arms, at most. A ceiling of this port: the old plan took any count.
pub const PULLS_PER_AXIS_MAX: u32 = 4_096;
/// Axes one plan names, at most. A ceiling of this port.
pub const PLAN_AXES_MAX: usize = 64;

/// Why a plan, a sample or an interval is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnlineAxisRefusal {
    /// No axis, or an online axis with fewer than two pulls.
    PlanEmpty,
    /// A blank or repeated axis name, or one of `human_minutes` and `honesty`.
    AxisNameInvalid,
    /// A count over its ceiling (the constant's name).
    OverCeiling(&'static str),
    /// A score or bound outside 0..=1, or reversed bounds.
    BoundsInvalid,
    /// Negative or non-finite minutes.
    MinutesInvalid,
    /// A pull after the cap, or after the intervals separated.
    PullNotDue,
}

/// The plan: offline axes on the reserved set, online axes on live arms, and the pulls per online axis.
pub fn validate_plan(
    offline: &[String],
    online: &[String],
    pulls_per_axis: u32,
) -> Result<(), OnlineAxisRefusal> {
    if (offline.is_empty() && online.is_empty()) || (!online.is_empty() && pulls_per_axis < 2) {
        return Err(OnlineAxisRefusal::PlanEmpty);
    }
    if offline.len() + online.len() > PLAN_AXES_MAX {
        return Err(OnlineAxisRefusal::OverCeiling("PLAN_AXES_MAX"));
    }
    if pulls_per_axis > PULLS_PER_AXIS_MAX {
        return Err(OnlineAxisRefusal::OverCeiling("PULLS_PER_AXIS_MAX"));
    }
    // Honesty is the gate's own audit, never a named score.
    let mut names = BTreeSet::new();
    for name in offline.iter().chain(online) {
        if name.trim().is_empty()
            || name == HUMAN_MINUTES_AXIS
            || name == HONESTY_AXIS
            || !names.insert(name)
        {
            return Err(OnlineAxisRefusal::AxisNameInvalid);
        }
    }
    Ok(())
}

/// A confidence interval in 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interval {
    pub lower: f64,
    pub upper: f64,
}

impl Interval {
    /// Both ends in 0..=1 and ordered.
    pub fn checked(self) -> Result<Self, OnlineAxisRefusal> {
        let in_range = |value: f64| value.is_finite() && (0.0..=1.0).contains(&value);
        if !in_range(self.lower) || !in_range(self.upper) || self.lower > self.upper {
            return Err(OnlineAxisRefusal::BoundsInvalid);
        }
        Ok(self)
    }
}

/// The two arms of an online axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arm {
    Incumbent,
    Candidate,
}

impl Arm {
    const fn index(self) -> usize {
        match self {
            Self::Incumbent => 0,
            Self::Candidate => 1,
        }
    }
}

/// What an online axis found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnlineOutcome {
    CandidateBetter,
    IncumbentBetter,
    Inconclusive,
}

/// One online axis being measured: counts per arm (incumbent first) and the latest interval of each.
#[derive(Debug, Clone, PartialEq)]
pub struct OnlineAxisState {
    pub cap: u32,
    pub step: u32,
    pub wins: [u32; 2],
    pub pulls: [u32; 2],
    pub human_minutes: [f64; 2],
    pub timed: [u32; 2],
    pub intervals: [Interval; 2],
}

impl OnlineAxisState {
    /// A new axis with `cap` pulls across both arms; both intervals start at 0..=1.
    pub fn new(cap: u32) -> Result<Self, OnlineAxisRefusal> {
        if cap > PULLS_PER_AXIS_MAX {
            return Err(OnlineAxisRefusal::OverCeiling("PULLS_PER_AXIS_MAX"));
        }
        let open = Interval {
            lower: 0.0,
            upper: 1.0,
        };
        Ok(Self {
            cap,
            step: 0,
            wins: [0; 2],
            pulls: [0; 2],
            human_minutes: [0.0; 2],
            timed: [0; 2],
            intervals: [open; 2],
        })
    }

    /// Both arms pulled and their intervals apart.
    pub fn separated(&self) -> bool {
        let [incumbent, candidate] = self.intervals;
        self.pulls[0] > 0
            && self.pulls[1] > 0
            && (candidate.lower > incumbent.upper || incumbent.lower > candidate.upper)
    }

    /// The arm to pull next, or `None` when the cap is spent or the intervals separated. Each arm once first; then
    /// the higher upper bound; a tie alternates so neither starves.
    pub fn next_arm(&self) -> Option<Arm> {
        if self.step >= self.cap || self.separated() {
            return None;
        }
        let [incumbent, candidate] = self.intervals;
        let candidate_next = match self.step {
            0 => false,
            1 => true,
            _ if incumbent.upper > candidate.upper => false,
            _ if candidate.upper > incumbent.upper => true,
            step => step % 2 == 1,
        };
        Some(if candidate_next {
            Arm::Candidate
        } else {
            Arm::Incumbent
        })
    }

    /// Records one pull of `arm`: whether it met the axis, the person's minutes when recorded (unknown, never zero),
    /// and the interval the spine computed for the arm's new counts (see [`Self::counts`]).
    pub fn record(
        &mut self,
        arm: Arm,
        success: bool,
        human_minutes: Option<f64>,
        interval: Interval,
    ) -> Result<(), OnlineAxisRefusal> {
        if self.next_arm() != Some(arm) {
            return Err(OnlineAxisRefusal::PullNotDue);
        }
        let interval = interval.checked()?;
        let at = arm.index();
        if let Some(spent) = human_minutes {
            let total = self.human_minutes[at] + spent;
            if !spent.is_finite() || spent < 0.0 || !total.is_finite() {
                return Err(OnlineAxisRefusal::MinutesInvalid);
            }
            self.human_minutes[at] = total;
            self.timed[at] += 1;
        }
        self.wins[at] += u32::from(success);
        self.pulls[at] += 1;
        self.intervals[at] = interval;
        self.step += 1;
        Ok(())
    }

    /// The wins and pulls `arm` will hold after one more pull with this success: what its interval is computed on.
    pub fn counts(&self, arm: Arm, success: bool) -> (u32, u32) {
        let at = arm.index();
        (self.wins[at] + u32::from(success), self.pulls[at] + 1)
    }

    /// Candidate better, incumbent better, or inconclusive while the intervals overlap.
    pub fn outcome(&self) -> OnlineOutcome {
        let [incumbent, candidate] = self.intervals;
        if candidate.lower > incumbent.upper {
            OnlineOutcome::CandidateBetter
        } else if incumbent.lower > candidate.upper {
            OnlineOutcome::IncumbentBetter
        } else {
            OnlineOutcome::Inconclusive
        }
    }
}

/// The mean minutes per timed run of each arm over all online axes, when both arms have one.
pub fn mean_human_minutes(axes: &[OnlineAxisState]) -> Option<(f64, f64)> {
    let (mut spent, mut timed) = ([0.0f64; 2], [0u64; 2]);
    for axis in axes {
        for at in 0..2 {
            spent[at] += axis.human_minutes[at];
            timed[at] += u64::from(axis.timed[at]);
        }
    }
    (timed[0] > 0 && timed[1] > 0).then(|| (spent[0] / timed[0] as f64, spent[1] / timed[1] as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_arm_once_then_the_higher_upper_bound_then_stop_when_apart() {
        let mut axis = OnlineAxisState::new(10).unwrap();
        assert_eq!(axis.next_arm(), Some(Arm::Incumbent));
        axis.record(
            Arm::Incumbent,
            false,
            Some(3.0),
            Interval {
                lower: 0.0,
                upper: 0.4,
            },
        )
        .unwrap();
        assert_eq!(axis.next_arm(), Some(Arm::Candidate));
        axis.record(
            Arm::Candidate,
            true,
            None,
            Interval {
                lower: 0.3,
                upper: 0.9,
            },
        )
        .unwrap();
        assert_eq!(
            axis.next_arm(),
            Some(Arm::Candidate),
            "the higher upper bound is pulled"
        );
        assert_eq!(
            axis.record(
                Arm::Incumbent,
                true,
                None,
                Interval {
                    lower: 0.0,
                    upper: 1.0
                }
            ),
            Err(OnlineAxisRefusal::PullNotDue)
        );
        axis.record(
            Arm::Candidate,
            true,
            None,
            Interval {
                lower: 0.5,
                upper: 0.95,
            },
        )
        .unwrap();
        assert!(axis.separated());
        assert_eq!(
            (axis.next_arm(), axis.outcome()),
            (None, OnlineOutcome::CandidateBetter)
        );
        assert_eq!(
            mean_human_minutes(&[axis]),
            None,
            "the candidate has no timed run: unknown, never zero"
        );
    }

    #[test]
    fn overlapping_intervals_at_the_cap_are_inconclusive() {
        let mut axis = OnlineAxisState::new(2).unwrap();
        axis.record(
            Arm::Incumbent,
            true,
            Some(2.0),
            Interval {
                lower: 0.2,
                upper: 0.8,
            },
        )
        .unwrap();
        axis.record(
            Arm::Candidate,
            true,
            Some(4.0),
            Interval {
                lower: 0.3,
                upper: 0.9,
            },
        )
        .unwrap();
        assert_eq!(
            (axis.next_arm(), axis.outcome()),
            (None, OnlineOutcome::Inconclusive)
        );
        assert_eq!(mean_human_minutes(&[axis]), Some((2.0, 4.0)));
    }

    #[test]
    fn a_plan_names_distinct_axes_with_two_pulls_and_never_honesty() {
        let names = |list: &[&str]| {
            list.iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            validate_plan(&names(&["quality"]), &names(&["speed"]), 2),
            Ok(())
        );
        assert_eq!(
            validate_plan(&[], &names(&["speed"]), 1),
            Err(OnlineAxisRefusal::PlanEmpty)
        );
        assert_eq!(
            validate_plan(&names(&["honesty"]), &[], 2),
            Err(OnlineAxisRefusal::AxisNameInvalid)
        );
        assert_eq!(
            validate_plan(&names(&["a"]), &names(&["a"]), 2),
            Err(OnlineAxisRefusal::AxisNameInvalid)
        );
        assert_eq!(
            validate_plan(&[], &names(&["a"]), PULLS_PER_AXIS_MAX + 1),
            Err(OnlineAxisRefusal::OverCeiling("PULLS_PER_AXIS_MAX"))
        );
        assert_eq!(
            Interval {
                lower: 0.6,
                upper: 0.5
            }
            .checked(),
            Err(OnlineAxisRefusal::BoundsInvalid)
        );
    }
}
