//! The three entries that fill the experiment loop's port `experiment.target` for a skill. The
//! campaign's thing is one version of the skill, by its row. Its versions include descendants by both forks and
//! same-name saves, each by its content hash. None of the three writes: the candidate was saved before, and
//! `skills.record_output` or `train.test` measured both versions. The loop reads the output's row itself and scores it.

use super::read::{hash_bytes, read as answer};
use super::tree::PinnedFiles;
use super::{Act, Version, decode, encode, no_such_skill, refuse, skill_key, trial_output_key};
use crate::experiment_forms::{
    CompareBytes, CompareRequest, Made, MakeRequest, OCCUPIED_MS, Ran, RunMeasure, RunRequest,
    VersionHash,
};
use crate::fork_identity::fork_instruction_text;
use crate::forms::{FilePart, TrialOutputRow};
use crate::needs::CapabilitySurface;
use crate::training_forms::{self as training, Outcome, RunSeen, Runs, Test, occurrence};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Answer, InnerCall};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

/// The links at birth. Admission and revert can move the head but never change these.
fn predecessors(version: &Version) -> Vec<Id> {
    [version.parent(), version.also(), version.meta.continues]
        .into_iter()
        .flatten()
        .collect()
}

/// The campaign's skill or a descendant. Even after reaching the root, check every
/// branch for a protected ancestor, including versions marked after the fork.
// CHOICE[skills-target]: a campaign brings nothing into use. Unlike automatic admission,
// measurement can include an unmarked written skill, but never a protected one.
fn one_of<'a>(
    versions: &'a [Version],
    thing: &RowKey,
    is_it: impl Fn(&Version) -> bool,
) -> Result<&'a Version, Refusal> {
    let root = versions
        .iter()
        .find(|version| &skill_key(version.id) == thing)
        .ok_or_else(no_such_skill)?;
    let protected = || {
        let why = "a skill marked protected is no target of a campaign";
        Refusal::new(words::PROTECTED, why)
    };
    if root.tier == Some(true) {
        return Err(protected());
    }
    let by_id: BTreeMap<_, _> = versions.iter().map(|one| (one.id, one)).collect();
    for found in versions.iter().filter(|one| is_it(one)) {
        let mut visited = BTreeSet::new();
        let mut pending = vec![found.id];
        let mut marked = false;
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            let Some(one) = by_id.get(&id) else {
                continue;
            };
            marked |= one.tier == Some(true);
            pending.extend(predecessors(one));
        }
        if visited.contains(&root.id) {
            return if marked { Err(protected()) } else { Ok(found) };
        }
    }
    Err(no_such_skill())
}

fn by_hash(hash: VersionHash) -> impl Fn(&Version) -> bool {
    move |version| hash_bytes(&version.meta.hash) == Some(hash)
}

/// `experiment.target.make`: the candidate is the version the change names.
pub(crate) fn make(act: &Act, args: MakeRequest) -> Result<Answer, Refusal> {
    let (hash, version) = linked(&act.versions_visible(), &args)?;
    answer(&Made { hash, version })
}

/// The change must descend from the campaign's skill and directly follow a named parent hash.
fn linked(versions: &[Version], args: &MakeRequest) -> Result<(VersionHash, RowKey), Refusal> {
    let not_a_fork = |why: &str| Refusal::new(words::NOT_A_FORK, why);
    let change = args
        .change
        .as_ref()
        .ok_or_else(|| not_a_fork("name the row of the fork or continuation as the change"))?;
    let candidate = one_of(versions, &args.thing, |one| &skill_key(one.id) == change)?;
    let parents = predecessors(candidate);
    if parents.is_empty() {
        return Err(not_a_fork(
            "the version named as the change has no predecessor",
        ));
    }
    let matches = versions.iter().any(|one| {
        parents.contains(&one.id)
            && hash_bytes(&one.meta.hash).is_some_and(|hash| args.parents.contains(&hash))
    });
    if !matches {
        return Err(not_a_fork(
            "the change follows another version than the parent the campaign names",
        ));
    }
    let hash = hash_bytes(&candidate.meta.hash).ok_or_else(no_such_skill)?;
    Ok((hash, change.clone()))
}

/// `experiment.target.compare`: the text and the program of a version.
pub(crate) fn compare(act: &Act, args: CompareRequest) -> Result<Answer, Refusal> {
    let versions = act.versions_visible();
    let version = one_of(&versions, &args.thing, by_hash(args.version))?;
    let (text, files) = PinnedFiles::read(act, version)?.into_parts();
    let bytes = comparable(&text, files, &version.surface())?;
    answer(&CompareBytes { bytes })
}

/// A version without its own name and version label, which a fork always has other ones of: two versions are equal when
/// nothing else sets them apart.
fn comparable(
    text: &str,
    files: Vec<FilePart>,
    needs: &CapabilitySurface,
) -> Result<Vec<u8>, Refusal> {
    let text = fork_instruction_text(text, "", "", needs).or_else(|_| {
        let why = "the frontmatter of the version's SKILL.md does not read";
        refuse(words::FILE_UNREADABLE, why)
    })?;
    Ok(encode(&(text, files)))
}

/// `experiment.target.run`: the answer of a version to a case, as a test of this campaign measured it on the run that
/// followed the version. The digest is the loop's to make, from the output's own row: this entry is not given that row,
/// which is sealed, and says none.
pub(crate) fn run(act: &Act, args: RunRequest) -> Result<Answer, Refusal> {
    let versions = act.versions_visible();
    let version = one_of(&versions, &args.thing, by_hash(args.version))?;
    let case = act.visible_row(&args.case).ok_or_else(|| {
        let why = "the row of the case is not shown at this place";
        Refusal::new(words::NOT_MEASURED, why)
    })?;
    let case = occurrence(&args.case, case.version());
    let key = trial_output_key(version.id, args.campaign, case);
    if let Some(row) = act.visible_row(&key) {
        let trial = row.read_in_form::<TrialOutputRow>().ok().filter(|trial| {
            trial.campaign == args.campaign
                && trial.skill == version.id
                && trial.hash == version.meta.hash
                && trial.occurrence == case
        });
        let Some(trial) = trial else {
            return refuse(
                words::NOT_MEASURED,
                "the trial does not match this version and case",
            );
        };
        return answer(&Ran {
            output: trial.output,
            digest: [0; 32],
            measures: trial.measures,
        });
    }
    let Runs { runs } = asked(act, &training::LIST, &())?;
    let runs = runs
        .into_iter()
        .map(|(run, _)| asked(act, &training::READ, &run))
        .collect::<Result<Vec<RunSeen>, Refusal>>()?;
    let (output, cost) = measured(&runs, args.campaign, &version.meta.hash, case)?;
    let cost = cost.map(|occupied_ms| RunMeasure {
        axis: OCCUPIED_MS.into(),
        value: cheapness(occupied_ms),
    });
    answer(&Ran {
        output: record_key(RecordId(output)),
        digest: [0; 32],
        measures: cost.into_iter().collect(),
    })
}

/// A read of the training pack, by the caller of this act: it shows a run to whoever started it, and to the Owner who
/// opened these reads to calls of other packs.
fn asked<T: DeserializeOwned>(act: &Act, verb: &Name, args: &impl Serialize) -> Result<T, Refusal> {
    let input = ActInput {
        args: encode(args),
        ..ActInput::default()
    };
    match act.core.call_verb(verb, &input.encode()) {
        InnerCall::Done(told) => decode(&told, "what the training pack tells of a run"),
        InnerCall::Refused(Refusal { word, why, .. }) => {
            refuse(words::NOT_MEASURED, format!("{verb}: {word}: {why}"))
        }
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
            refuse(words::NOT_MEASURED, format!("{verb} gave no answer"))
        }
    }
}

/// The record that holds the answer of the run that followed `recipe` to `case`, and what that run cost. A version's
/// first test in the campaign stands: no later one is picked after it was seen. A run with a held-out row in its
/// training part measures nothing.
fn measured(
    runs: &[RunSeen],
    campaign: Id,
    recipe: &str,
    case: Id,
) -> Result<(Id, Option<u64>), Refusal> {
    let answered = |test: &Test| match &test.outcome {
        Outcome::Scored(found) if test.campaign == campaign => found
            .outputs
            .iter()
            .find(|one| one.version == test.candidate && one.occurrence == case)
            .map(|one| one.output),
        _ => None,
    };
    let clean = |run: &&RunSeen| {
        run.receipt
            .as_ref()
            .is_some_and(|cut| cut.exact_overlaps == 0)
    };
    let found: Vec<(&RunSeen, &Test, Id)> = runs
        .iter()
        .filter(clean)
        .flat_map(|run| run.tests.iter().map(move |test| (run, test)))
        .filter_map(|(run, test)| Some((run, test, answered(test)?)))
        .collect();
    if found
        .iter()
        .any(|(_, test, _)| test.plan != found[0].1.plan)
    {
        let why = "the campaign's tests asked this case by more than one plan, so its versions \
                   were not asked alike: test them by one plan under a campaign of their own";
        return refuse(words::SEVERAL_PLANS, why);
    }
    let of_the_version = found.iter().filter(|(run, ..)| run.recipe == recipe);
    let first = of_the_version.min_by_key(|(_, test, _)| test.at);
    let Some((run, _, output)) = first else {
        let why = "no test of this campaign holds an answer of this version to the case: train a \
                   run that follows the version, with no held-out row in its training part, then \
                   call `train.test` with the campaign's id";
        return refuse(words::NOT_MEASURED, why);
    };
    Ok((*output, occupied_ms(run)))
}

/// What a run cost: the time its machine was taken, over every attempt. `None` where the compute did not tell all of it.
fn occupied_ms(run: &RunSeen) -> Option<u64> {
    let attempts = &run.evidence.as_ref()?.attempts;
    let told = attempts
        .iter()
        .map(|one| Some(one.end.as_ref()?.occupied_ms));
    told.sum::<Option<u64>>().filter(|_| !attempts.is_empty())
}

/// A cost on the scale of an axis, where a higher part of the million is the better one: nothing is the whole million,
/// an hour is half of it, and a dearer run never stands higher.
fn cheapness(occupied_ms: u64) -> u32 {
    const HOUR: u128 = 3_600_000;
    (1_000_000 * HOUR / (HOUR + u128::from(occupied_ms))) as u32
}

#[cfg(test)]
mod tests;
