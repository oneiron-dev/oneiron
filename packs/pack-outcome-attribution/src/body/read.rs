//! The reads: an executor's reliability (for `critic-review`), runs and their outcomes (for `task-types`), and the
//! entry that fills `skills.rank`. Every estimate is folded from the judgments THIS reader is shown, at the read: a
//! judgment whose outcome the reader may not read counts nothing for him, a withdrawn or erased one counts for no
//! one, and no estimate row is kept that an erase would have to reach.

use super::{AttributionBody, counts, done, judgment_at, setting_int};
use crate::forms::{
    Axis, JudgmentRow, OutcomeSeen, UseRow, OutcomesAsked, OutcomesSeen, RankAnswer, RankRequest, RankScore, ReliabilityAnswer, ReliabilityAsked, Winner,
};
use crate::labels::{Charged, OutcomeLabel};
use crate::reliability_estimate::{AttributedOutcome, ReliabilityEstimate, SkillOrigin};
use crate::{declaration, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer};
use std::collections::{BTreeMap, BTreeSet};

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
        for Seen { judgment, .. } in judgments(view, cx) {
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
            let all: Vec<Seen> = judgments(view, cx).into_iter().filter(|seen| of_type(&seen.judgment)).collect();
            seen.more = all.len() > count;
            seen.outcomes = all.into_iter().take(count).map(|judged| outcome_seen(view, judged)).collect();
        } else {
            let uses = uses_by_run(view);
            for key in asked.rows {
                match judgment_at(view, cx, &key) {
                    Ok((_, judgment)) if of_type(&judgment) => {
                        let skills = skills_of(&uses, &judgment);
                        seen.outcomes.push(outcome_seen(view, Seen { key, judgment, skills }));
                    }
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
        let judged: Vec<Seen> = judgments(view, cx).into_iter().filter(|seen| seen.judgment.doer == executor && counts(&seen.judgment)).collect();
        let mut pulls = 0u32;
        let estimates: Vec<(Id, ReliabilityEstimate)> = request
            .found
            .iter()
            .map(|candidate| {
                let mut estimate = prior(cx);
                for seen in judged.iter().filter(|seen| seen.skills.contains(&candidate.skill)) {
                    pulls = pulls.saturating_add(1);
                    estimate.apply_attributed(outcome_charging(&seen.judgment, Charged::Skill));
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

/// A judgment as a read sees it, with the versions its try used.
pub(super) struct Seen {
    pub key: RowKey,
    pub judgment: JudgmentRow,
    pub skills: BTreeSet<Id>,
}

/// Every judgment the act's view gives inside the call's place, in key order (the same rows give the same order),
/// each with the versions its try used as the witnessed uses the act is shown name them NOW: a judgment keeps no
/// version's id, so the erase of a load (with its version) takes the use, and no row of this pack names it after.
pub(super) fn judgments(view: &dyn View, cx: &ActContext) -> Vec<Seen> {
    let uses = uses_by_run(view);
    view.scan(&kinds::JUDGMENT, &[])
        .into_iter()
        .filter(|(_, row)| row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| {
            let judgment = row.read_in_form::<JudgmentRow>().ok()?;
            // An archived task (the judgment's source) is passed over, not erased: its judgment stands for a restore.
            view.get(&RowKey::by_id(TABLE_ENTITY, judgment.task))?;
            let skills = skills_of(&uses, &judgment);
            Some(Seen { key: RowKey::new(kinds::JUDGMENT, key), judgment, skills })
        })
        .collect()
}

/// The witnessed uses the act is shown, by run.
pub(super) fn uses_by_run(view: &dyn View) -> BTreeMap<Id, BTreeSet<Id>> {
    let mut uses: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
    for used in view.scan(&kinds::USE, &[]).into_iter().filter_map(|(_, row)| row.read_in_form::<UseRow>().ok()) {
        uses.entry(used.run).or_default().insert(used.skill);
    }
    uses
}

/// The witnessed uses of `skill` whose run is one of `tries` (a try's id, or its task's): the rows that select the
/// judgments of those tries for `skill`, as [`skills_of_run`] reads them.
pub(super) fn uses_selecting(view: &dyn View, skill: Id, tries: &BTreeSet<Id>) -> Vec<RowKey> {
    view.scan(&kinds::USE, &[])
        .into_iter()
        .filter(|(_, row)| row.read_in_form::<UseRow>().is_ok_and(|used| used.skill == skill && tries.contains(&used.run)))
        .map(|(key, _)| RowKey::new(kinds::USE, key))
        .collect()
}

/// The versions a judged try used: a load names the run by the try's id, or by its task's.
fn skills_of(uses: &BTreeMap<Id, BTreeSet<Id>>, judgment: &JudgmentRow) -> BTreeSet<Id> {
    skills_of_run(uses, judgment.run, judgment.task)
}

/// The versions the try `run` of `task` used, as the witnessed uses by run name them.
pub(super) fn skills_of_run(uses: &BTreeMap<Id, BTreeSet<Id>>, run: Id, task: Id) -> BTreeSet<Id> {
    [run, task].iter().filter_map(|run| uses.get(run)).flatten().copied().collect()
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

fn outcome_seen(view: &dyn View, Seen { key: row, judgment, skills }: Seen) -> OutcomeSeen {
    let at = view.get(&row).map(|stored| stored.stamp.when).unwrap_or_default();
    // What won a run: a run that succeeded is won by the versions it used and by its executor; a failure won nothing.
    let winners = if judgment.succeeded {
        skills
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

#[cfg(test)]
mod tests {
    use super::outcome_charging;
    use crate::forms::{JudgmentRow, OutcomeState};
    use crate::labels::{Charged, OutcomeLabel};
    use crate::reliability_estimate::{ReliabilityEstimate, SkillOrigin};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::store::RowKey;

    /// A share "changed preference" changes no estimate (the brief's section 3): a judged failure whose shares are a
    /// changed preference and an environment folds into the agent's and the skill's estimates as nothing, and the
    /// same split with a lapse in place of the preference moves the agent's alone, by that share.
    #[test]
    fn a_changed_preference_share_moves_no_estimate_and_a_lapse_share_moves_the_agents_alone() {
        let id = Id::of(Purpose::new("attribution.tests"), &[b"try"]);
        let judged = |shares: Vec<(OutcomeLabel, u16)>| JudgmentRow {
            outcome: RowKey::by_id(crate::kinds::JUDGMENT, id),
            run: id,
            task: id,
            doer: id,
            ended_by: id,
            type_id: None,
            succeeded: false,
            state: OutcomeState::Judged,
            shares,
            judge: "label".into(),
            labelled_by: None,
        };
        let folded = |judgment: &JudgmentRow, whom: Charged| {
            let mut estimate = ReliabilityEstimate::from_prior(SkillOrigin::Unvetted, Some([1, 1]));
            estimate.apply_attributed(outcome_charging(judgment, whom));
            (estimate.alpha, estimate.beta)
        };
        let prior = (1.0, 1.0);
        let preference = judged(vec![(OutcomeLabel::Environment, 400), (OutcomeLabel::PreferenceShift, 600)]);
        assert_eq!(folded(&preference, Charged::Agent), prior);
        assert_eq!(folded(&preference, Charged::Skill), prior);
        let lapse = judged(vec![(OutcomeLabel::ExecutionLapse, 600), (OutcomeLabel::Environment, 400)]);
        assert_eq!(folded(&lapse, Charged::Agent), (1.0, 1.6));
        assert_eq!(folded(&lapse, Charged::Skill), prior);
    }
}
