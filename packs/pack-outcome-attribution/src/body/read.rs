//! The reads: an executor's reliability (for `critic-review`), runs and their outcomes (for `task-types`), and the
//! entry that fills `skills.rank`. Every estimate is folded from the judgments THIS reader is shown, at the read: a
//! judgment whose outcome the reader may not read counts nothing for him, a withdrawn or erased one counts for no
//! one, and no estimate row is kept that an erase would have to reach.

use super::{AttributionBody, counts, done, judgment_at, setting_int};
use crate::forms::{
    Axis, JudgmentRow, OutcomeSeen, OutcomesAsked, OutcomesSeen, RankAnswer, RankRequest, RankScore, ReliabilityAnswer, ReliabilityAsked, Winner,
};
use crate::labels::{Charged, OutcomeLabel};
use crate::reliability_estimate::{AttributedOutcome, ReliabilityEstimate, SkillOrigin};
use crate::{declaration, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer};

/// Ceilings in code over lists a caller chose (rule 5: they keep the process alive; they are no policy).
const MAX_ROWS_ASKED: usize = 4096;
const MAX_OUTCOMES: usize = 1000;
const MAX_RANKED: usize = 4096;

impl AttributionBody {
    /// `attribution.reliability`: one executor at one type of work, over every skill. Zeros when the reader is shown
    /// no counted judgment of it: no estimate, not the prior.
    pub(super) fn reliability(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let asked: ReliabilityAsked = self.args(&verbs::RELIABILITY, cx, input)?;
        let mut estimate = prior(cx);
        let mut runs = 0u64;
        for (_, judgment) in judgments(view, cx) {
            if judgment.doer != asked.executor || asked.work_type.is_some_and(|work| judgment.type_id != Some(work)) || !counts(&judgment) {
                continue;
            }
            runs += 1;
            estimate.apply_attributed(outcome_charging(&judgment, Charged::Agent));
        }
        let answer = if runs == 0 {
            ReliabilityAnswer { alpha_milli: 0, beta_milli: 0, runs: 0 }
        } else {
            ReliabilityAnswer { alpha_milli: milli(estimate.alpha), beta_milli: milli(estimate.beta), runs }
        };
        done(&answer, Batch::new())
    }

    /// `attribution.outcomes`: the runs and their outcomes the reader may read, by type, or for the rows a proposal
    /// rests on (each answered, or named in `not_runs`).
    pub(super) fn outcomes(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let asked: OutcomesAsked = self.args(&verbs::OUTCOMES, cx, input)?;
        if asked.rows.len() > MAX_ROWS_ASKED {
            return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("at most {MAX_ROWS_ASKED} rows are asked at once")));
        }
        let count = match asked.count as usize {
            0 => MAX_OUTCOMES,
            n => n.min(MAX_OUTCOMES),
        };
        let of_type = |judgment: &JudgmentRow| asked.type_id.is_none_or(|wanted| judgment.type_id == Some(wanted));
        let mut seen = OutcomesSeen { outcomes: Vec::new(), not_runs: Vec::new(), more: false };
        if asked.rows.is_empty() {
            let all: Vec<(RowKey, JudgmentRow)> = judgments(view, cx).into_iter().filter(|(_, judgment)| of_type(judgment)).collect();
            seen.more = all.len() > count;
            seen.outcomes = all.into_iter().take(count).map(|(key, judgment)| outcome_seen(view, key, judgment)).collect();
        } else {
            for key in asked.rows {
                match judgment_at(view, cx, &key) {
                    Ok((_, judgment)) if of_type(&judgment) => seen.outcomes.push(outcome_seen(view, key, judgment)),
                    _ => seen.not_runs.push(key),
                }
            }
        }
        done(&seen, Batch::new())
    }

    /// The entry that fills `skills.rank.score`: each version handed in is scored by its estimate for the calling
    /// executor (the act's actor), with the bonus of an uncertain estimate (`attribution.pick.explore`). It scores
    /// only what it is handed and never widens.
    pub(super) fn rank(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let request: RankRequest = self.args(&verbs::RANK, cx, input)?;
        if request.found.len() > MAX_RANKED {
            return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("at most {MAX_RANKED} versions are ranked at once")));
        }
        // NAMES[skills]: the request names the type of task by a name, not by `task-types`' id: every type counts (L1).
        let executor = cx.actor.id;
        let judged: Vec<JudgmentRow> = judgments(view, cx).into_iter().map(|(_, judgment)| judgment).filter(|j| j.doer == executor && counts(j)).collect();
        let mut pulls = 0u32;
        let estimates: Vec<(Id, ReliabilityEstimate)> = request
            .found
            .iter()
            .map(|candidate| {
                let mut estimate = prior(cx);
                for judgment in judged.iter().filter(|judgment| judgment.skills.contains(&candidate.skill)) {
                    pulls = pulls.saturating_add(1);
                    estimate.apply_attributed(outcome_charging(judgment, Charged::Skill));
                }
                (candidate.skill, estimate)
            })
            .collect();
        let explore = setting_int(cx, &keys::PICK_EXPLORE, declaration::PICK_EXPLORE);
        let scores = estimates
            .into_iter()
            .map(|(skill, estimate)| RankScore { skill, score: (f64::from(estimate.pick_score(pulls, explore)) * 1_000_000.0).round() as i64 })
            .collect();
        done(&RankAnswer { scores }, Batch::new())
    }
}

/// Every judgment the act's view gives inside the call's place, in key order (the same rows give the same order).
pub(super) fn judgments(view: &dyn View, cx: &ActContext) -> Vec<(RowKey, JudgmentRow)> {
    view.scan(&kinds::JUDGMENT, &[])
        .into_iter()
        .filter(|(_, row)| row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| Some((RowKey::new(kinds::JUDGMENT, key), row.read_in_form::<JudgmentRow>().ok()?)))
        .collect()
}

/// A judgment as the estimate folds it: a success is a win; a failure weighs the shares that charge `whom`.
pub(super) fn outcome_charging(judgment: &JudgmentRow, whom: Charged) -> AttributedOutcome {
    let loss: u32 = judgment.shares.iter().filter(|(label, _)| label.charged() == whom).map(|(_, share)| u32::from(*share)).sum();
    AttributedOutcome { win: judgment.succeeded, loss: loss as f32 / 1000.0 }
}

/// Where an estimate starts: the prior of an origin not known here (`attribution.prior.unvetted`). The origin of a
/// version is read from `skills` when that pack is on the branch (NAMES[skills]).
pub(super) fn prior(cx: &ActContext) -> ReliabilityEstimate {
    let pair = match cx.settings.get(&keys::PRIOR_UNVETTED) {
        Some(Value::List(values)) => match values.as_slice() {
            [Value::Int(s), Value::Int(f)] => Some([*s, *f]),
            _ => None,
        },
        _ => None,
    };
    ReliabilityEstimate::from_prior(SkillOrigin::Unvetted, pair)
}

fn milli(value: f32) -> u64 {
    (f64::from(value) * 1000.0).round().max(0.0) as u64
}

fn outcome_seen(view: &dyn View, row: RowKey, judgment: JudgmentRow) -> OutcomeSeen {
    let at = view.get(&row).map(|stored| stored.stamp.when).unwrap_or_default();
    // What won a run: a run that succeeded is won by the versions it used and by its executor; a failure won nothing.
    let winners = if judgment.succeeded {
        judgment
            .skills
            .iter()
            .map(|skill| Winner { axis: Axis::WinningPattern, winner: hex(skill) })
            .chain(std::iter::once(Winner { axis: Axis::WinningModel, winner: hex(&judgment.doer) }))
            .collect()
    } else {
        Vec::new()
    };
    let shares = judgment.shares.iter().filter(|(label, share)| *share > 0 || *label == OutcomeLabel::Unclear).copied().collect();
    OutcomeSeen { row, run: judgment.run, type_id: judgment.type_id, succeeded: judgment.succeeded, state: judgment.state, shares, winners, at }
}

/// The lower-case hex of an id's stored bytes.
pub(super) fn hex(id: &Id) -> String {
    id.to_stored().iter().map(|byte| format!("{byte:02x}")).collect()
}
