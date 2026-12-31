//! The campaign and its candidates: open, close, fork, weave, ready, prune, mark invalid, and the read of the tree.
//!
//! PORT of the tree of candidates (old `autoreason_campaign/research.rs`, `research/recording.rs`): fork, weave,
//! measure and prune are recorded over the tree; a candidate that lost, was pruned or was invalid is kept and can
//! be a parent. The candidate itself is made by the target's filler: outside its own rows the loop writes nothing.

use super::rows::{self, AxesNamedRow, AxisPinned, BudgetRow, CampaignRow, CandidateRow};
use super::{Call, Step, done, draft, stored, unreadable};
use crate::blind_pairs::{self, ReplayResponse};
use crate::campaign_dominance::{self, CampaignDecision, MetricAxis, MetricDirection};
use crate::forms::{
    AxisFrom, BudgetSetArgs, BudgetShown, BudgetState, CampaignRef, CampaignState,
    CampaignStateWord, CandidateMark, CandidateRef, CandidateShown, CandidateState,
    CandidateStateWord, CompareBytes, CompareRequest, GoalAxis, MILLION, Made, MakeRequest,
    MarkReason, OpenArgs, Selection, VersionHash,
};
use crate::goal_vector::{
    AxisKind, AxisSpec, GOAL_AXES_MAX, GoalVectorRefusal, HONESTY_AXIS, validate_goal_axes,
};
use crate::honesty_audit;
use crate::live_give_up;
use crate::paired_estimate::PairedScores;
use crate::parent_selection::{self, TREE_NODES_MAX, TreeNode};
use crate::sufficiency_card::{self, SufficiencyVerdict};
use crate::{keys, kinds, target, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey};
use std::collections::{BTreeMap, BTreeSet};

/// The campaign of that id within reach, with its row (for its place and its version).
pub(crate) fn load(call: &Call, campaign: Id) -> Result<(Row, CampaignRow), Refusal> {
    let row = call.own_row(&rows::campaign_key(campaign)).ok_or_else(|| {
        Refusal::new(
            words::NO_SUCH_CAMPAIGN,
            "no campaign of that id is shown at this place",
        )
    })?;
    let campaign = stored(&row, "the campaign's row")?;
    Ok((row, campaign))
}

/// The same, refused when the campaign is closed.
pub(crate) fn running(call: &Call, campaign: Id) -> Result<(Row, CampaignRow), Refusal> {
    let (row, stored) = load(call, campaign)?;
    if stored.state != CampaignStateWord::Running {
        return Err(Refusal::new(
            words::CAMPAIGN_CLOSED,
            "the campaign is closed; experiment.open with `replaces` naming it takes it up again",
        ));
    }
    Ok((row, stored))
}

pub(crate) fn candidate(call: &Call, of: &CandidateRef) -> Result<CandidateRow, Refusal> {
    let row = call
        .own_row(&rows::candidate_key(of.campaign, &of.hash))
        .ok_or_else(|| {
            Refusal::new(
                words::NO_SUCH_CANDIDATE,
                "the campaign holds no candidate of that hash",
            )
        })?;
    stored(&row, "the candidate's row")
}

/// The campaign's row again, from the same two sources: it stays shown to the readers of the goal and of the thing.
pub(crate) fn put_campaign(
    call: &Call,
    id: Id,
    place: Place,
    row: &CampaignRow,
) -> Result<Batch, Refusal> {
    let drafted = draft(rows::campaign_key(id), kinds::CAMPAIGN, place, row)?;
    put_from_sources(call, row, drafted)
}

/// The budget and archive share the campaign's readers and source lineage.
pub(crate) fn put_from_sources(
    call: &Call,
    campaign: &CampaignRow,
    drafted: Draft,
) -> Result<Batch, Refusal> {
    call.core.memory().put_table_row(
        call.view,
        call.kind(&drafted.kind),
        &call.writer(),
        drafted,
        &[campaign.goal.clone(), campaign.target.thing.clone()],
    )
}

/// The goal's axes as the campaign pins them, each with its name: the names are the lines of the record of Memory's
/// that was written from the campaign, in the goal's order. A reader of the campaign reads it; nobody else does.
pub(crate) fn goal_axes(
    call: &Call,
    id: Id,
    campaign: &CampaignRow,
) -> Result<Vec<GoalAxis>, Refusal> {
    let what = "the record of the goal's axes";
    let at: AxesNamedRow = stored(
        &call
            .own_row(&rows::axes_named_key(id))
            .ok_or_else(|| unreadable(what))?,
        what,
    )?;
    let body = call
        .view
        .get(&record_key(RecordId(at.record)))
        .and_then(|row| row.read::<RecordBody>())
        .ok_or_else(|| unreadable(what))?;
    let names: Vec<&str> = body.text.split('\n').collect();
    if names.len() != campaign.axes.len()
        || names
            .iter()
            .zip(&campaign.axes)
            .any(|(name, pinned)| rows::axis_id(name) != pinned.axis)
    {
        return Err(unreadable(what));
    }
    Ok(names
        .iter()
        .zip(&campaign.axes)
        .map(|(name, pinned)| GoalAxis {
            name: name.to_string(),
            kind: pinned.kind,
            from: pinned.from,
        })
        .collect())
}

pub(crate) fn put_candidate(
    campaign: Id,
    place: core_pack_api::rows::scope::Place,
    row: &CandidateRow,
) -> Result<Batch, Refusal> {
    Ok(Batch::new().put(draft(
        rows::candidate_key(campaign, &row.hash),
        kinds::CANDIDATE,
        place,
        row,
    )?))
}

fn validate_campaign_axes(args: &OpenArgs) -> Result<(), GoalVectorRefusal> {
    if args.axes.len() > GOAL_AXES_MAX {
        return Err(GoalVectorRefusal::TooManyAxes);
    }
    let mut specs: Vec<AxisSpec> = args
        .axes
        .iter()
        .map(|axis| AxisSpec {
            name: axis.name.clone(),
            kind: axis.kind,
        })
        .collect();
    if args.axis_filler.is_none() && !specs.iter().any(|axis| axis.name == HONESTY_AXIS) {
        let floor = AxisSpec {
            name: HONESTY_AXIS.into(),
            kind: AxisKind::Floor,
        };
        if specs.len() == GOAL_AXES_MAX {
            // The floor needs a slot in the validator, not in the caller's allowance. Check one
            // axis separately with the same primary and floor, and check its name against the rest.
            let primary = specs
                .iter()
                .position(|axis| axis.kind == AxisKind::Primary)
                .ok_or(GoalVectorRefusal::PrimaryAndHonestyFloorRequired)?;
            specs.swap(0, primary);
            let extra = specs.pop().expect("a full goal has axes");
            if specs.iter().any(|axis| axis.name == extra.name) {
                return Err(GoalVectorRefusal::AxisNameInvalid);
            }
            validate_goal_axes(&[specs[0].clone(), extra, floor.clone()])?;
        }
        specs.push(floor);
    }
    validate_goal_axes(&specs)
}

/// The rules of a goal's axes (old `skill_optimize/gate/goal_axis.rs`): a primary axis, distinct bounded names, at
/// most 64. With a filler of `experiment.axis` the goal carries the honesty floor, and that filler alone measures
/// it. With none the campaign carries no such floor (the design's choice 9) and no axis may come from a filler:
/// the ported check asks for the floor, so it is added to the specs that are CHECKED here and to nothing stored.
fn check_axes(args: &OpenArgs) -> Result<(), Refusal> {
    let invalid = |why: String| Refusal::new(words::GOAL_AXES_INVALID, why);
    if args.axis_filler.is_none() {
        if args.axes.iter().any(|axis| axis.from == AxisFrom::Filler) {
            return Err(invalid(
                "an axis comes from a filler and the campaign names no filler of experiment.axis"
                    .into(),
            ));
        }
    } else if args
        .axes
        .iter()
        .any(|axis| axis.name == HONESTY_AXIS && axis.from != AxisFrom::Filler)
    {
        // The floor is measured by the independent filler, never by the target's own cases or runs.
        return Err(invalid(format!(
            "with a filler of experiment.axis the floor `{HONESTY_AXIS}` comes from that filler alone"
        )));
    }
    validate_campaign_axes(args).map_err(|refusal| match refusal {
        GoalVectorRefusal::TooManyAxes => invalid(format!("more than {GOAL_AXES_MAX} axes (GOAL_AXES_MAX)")),
        GoalVectorRefusal::PrimaryAndHonestyFloorRequired => invalid(format!("a goal has a primary axis, and with a filler of experiment.axis the floor `{HONESTY_AXIS}`")),
        other => invalid(format!("an axis name is empty, too long, not of [A-Za-z0-9_.-] or named twice ({other:?})")),
    })
}

/// The goal's row as this act is shown it: its version is the campaign's pin.
fn goal_version(call: &Call, goal: &RowKey) -> Option<Id> {
    call.view.get(goal).map(|row| row.version())
}

/// True when the campaign's goal row stands in this call's view.
pub(crate) fn goal_is_shown(call: &Call, campaign: &CampaignRow) -> bool {
    goal_version(call, &campaign.goal).is_some()
}

/// The campaign's pin still stands: the goal's row is the row the opening act was shown. A goal that moved, went
/// or is not shown to this act is refused the same way (old `gate/decision/commit.rs`: "goal definition moved
/// while the scorer was thinking"; old `gate/tradeoff/ladder.rs`: "tradeoff goal changed before the pick").
pub(crate) fn pin_stands(call: &Call, campaign: &CampaignRow) -> Result<(), Refusal> {
    if goal_version(call, &campaign.goal) != Some(campaign.goal_version) {
        return Err(Refusal::new(
            words::GOAL_MOVED,
            "the goal's row is no longer the row this campaign pinned: experiment.open pins the goal as it stands, in a campaign of its own",
        ));
    }
    Ok(())
}

pub(crate) fn open(call: &Call, args: OpenArgs) -> Result<Answer, Refusal> {
    check_axes(&args)?;
    // The pin is the goal's own: the row as the caller is shown it. One answer for a goal that does not stand and
    // for one that is not shown.
    let goal_version = goal_version(call, &args.goal).ok_or_else(|| {
        Refusal::new(
            words::GOAL_NOT_SHOWN,
            "the goal this campaign is opened on does not stand at a place the caller reads",
        )
    })?;
    let id = rows::campaign_id(
        &args.target,
        &args.goal,
        args.goal_revision,
        goal_version,
        &args.incumbent,
        args.replaces,
    );
    let pinned: Vec<AxisPinned> = args
        .axes
        .iter()
        .map(|axis| AxisPinned {
            axis: rows::axis_id(&axis.name),
            kind: axis.kind,
            from: axis.from,
        })
        .collect();
    if let Some(row) = call.own_row(&rows::campaign_key(id)) {
        // The same campaign said again: it stands as it is. A closed one is taken up by a new open that names it.
        // The same rows with another policy are no "same campaign": refused, never answered as the one that stands.
        let standing = stored::<CampaignRow>(&row, "the campaign's row")?;
        if (&standing.axes, &standing.scorer, &standing.axis_filler)
            != (&pinned, &args.scorer, &args.axis_filler)
        {
            return Err(Refusal::new(
                words::CAMPAIGN_PINNED_OTHERWISE,
                "a campaign of this target, goal and incumbent stands with other axes, another scorer or another axis filler: close it and open one that replaces it",
            ));
        }
        let state = standing.state;
        return match state {
            CampaignStateWord::Running => done(
                &CampaignState {
                    campaign: id,
                    state,
                },
                Batch::new(),
            ),
            CampaignStateWord::Closed => Err(Refusal::new(
                words::CAMPAIGN_CLOSED,
                "this campaign is closed; open one with `replaces` naming it",
            )),
        };
    }
    if let Some(old) = args.replaces {
        load(call, old)?;
    }
    let names = args
        .axes
        .iter()
        .map(|axis| axis.name.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let confirm_min_families = call.int(&keys::CONFIRM_MIN_FAMILIES) as i64;
    let row = CampaignRow {
        target: args.target,
        goal: args.goal,
        goal_revision: args.goal_revision,
        goal_version,
        axes: pinned,
        incumbent: args.incumbent,
        scorer: args.scorer,
        axis_filler: args.axis_filler,
        replaces: args.replaces,
        state: CampaignStateWord::Running,
        opened_at: call.cx.at,
        confirm_min_families: Some(confirm_min_families),
    };
    let place = call.cx.place;
    let campaign = put_campaign(call, id, place, &row)?;
    // The names a caller wrote are content: ONE record of Memory's, written from the campaign's row of this batch,
    // read by the campaign's readers and gone with the campaign, hence with the goal and with the thing.
    let record = NewRecord {
        place,
        text: names,
        fields: Default::default(),
        source: match call.writer().writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::Imported,
        },
        level: level::PRIVATE,
        written_from: vec![rows::campaign_key(id)],
        origin: id.to_stored().to_vec(),
        occurred: None,
    };
    let (record, written) = call.core.memory().put_record_in_batch(
        call.view,
        call.kind(&kinds::GOAL_AXES),
        &call.writer(),
        record,
        &campaign,
    )?;
    let at = draft(
        rows::axes_named_key(id),
        kinds::GOAL_AXES_AT,
        place,
        &AxesNamedRow { record: record.0 },
    )?;
    done(
        &CampaignState {
            campaign: id,
            state: CampaignStateWord::Running,
        },
        campaign.and(written).put(at),
    )
}

pub(crate) fn close(call: &Call, of: CampaignRef) -> Result<Answer, Refusal> {
    let (row, mut campaign) = load(call, of.campaign)?;
    let closed = CampaignState {
        campaign: of.campaign,
        state: CampaignStateWord::Closed,
    };
    if campaign.state == CampaignStateWord::Closed {
        return done(&closed, Batch::new());
    }
    campaign.state = CampaignStateWord::Closed;
    done(
        &closed,
        put_campaign(call, of.campaign, row.place, &campaign)?,
    )
}

fn budget(call: &Call, id: Id) -> Result<Option<BudgetRow>, Refusal> {
    call.own_row(&rows::budget_key(id))
        .map(|row| stored(&row, "the campaign's budget"))
        .transpose()
}

impl BudgetRow {
    fn state(&self, campaign: Id) -> BudgetState {
        BudgetState {
            campaign,
            max_units: self.max_units,
            exploration_units: self.exploration_units,
            total_spent: self.total_spent,
            exploration_spent: self.exploration_spent,
        }
    }

    fn put(
        &self,
        call: &Call,
        id: Id,
        place: Place,
        campaign: &CampaignRow,
    ) -> Result<Batch, Refusal> {
        let row = draft(rows::budget_key(id), kinds::BUDGET, place, self)?;
        put_from_sources(call, campaign, row)
    }
}

pub(crate) fn budget_get(call: &Call, of: CampaignRef) -> Result<Answer, Refusal> {
    load(call, of.campaign)?;
    let shown = BudgetShown {
        campaign: of.campaign,
        budget: budget(call, of.campaign)?.map(|lease| lease.state(of.campaign)),
    };
    done(&shown, Batch::new())
}

pub(crate) fn budget_set(call: &Call, args: BudgetSetArgs) -> Result<Answer, Refusal> {
    let (row, campaign) = running(call, args.campaign)?;
    pin_stands(call, &campaign)?;
    campaign_dominance::validate_lease(args.max_units, args.exploration_units).map_err(
        |campaign_dominance::CampaignShapeRefusal::Invalid { reason, .. }| {
            Refusal::new(words::BUDGET_INVALID, reason)
        },
    )?;
    let (total_spent, exploration_spent) =
        budget(call, args.campaign)?.map_or((0, 0), |old| (old.total_spent, old.exploration_spent));
    if args.max_units < total_spent || args.exploration_units < exploration_spent {
        return Err(Refusal::new(
            words::BUDGET_INVALID,
            "neither the ceiling nor the exploration share may be less than already spent",
        ));
    }
    let lease = BudgetRow {
        max_units: args.max_units,
        exploration_units: args.exploration_units,
        total_spent,
        exploration_spent,
    };
    done(
        &lease.state(args.campaign),
        lease.put(call, args.campaign, row.place, &campaign)?,
    )
}

pub(crate) enum Charge {
    Exploration,
    Confirmation,
}

impl Charge {
    /// Check before any filler runs. Standing-verdict replays return before
    /// charging; only the batch committing the new candidate, measure or
    /// verdict takes this draft, while waits and candidate replays discard it.
    pub(crate) fn batch(
        self,
        call: &Call,
        id: Id,
        place: Place,
        campaign: &CampaignRow,
    ) -> Result<Batch, Refusal> {
        let Some(mut lease) = budget(call, id)? else {
            return Ok(Batch::new());
        };
        let exploring = matches!(self, Self::Exploration);
        if exploring && lease.exploration_spent >= lease.exploration_units {
            return Err(Refusal::new(
                words::EXPLORATION_BUDGET_EXHAUSTED,
                format!(
                    "exploration_spent ({}) has reached exploration_units ({})",
                    lease.exploration_spent, lease.exploration_units
                ),
            ));
        }
        if lease.total_spent >= lease.max_units {
            return Err(Refusal::new(
                words::BUDGET_EXHAUSTED,
                format!(
                    "total_spent ({}) has reached max_units ({})",
                    lease.total_spent, lease.max_units
                ),
            ));
        }
        lease.total_spent += 1;
        if exploring {
            lease.exploration_spent += 1;
        }
        lease.put(call, id, place, campaign)
    }
}

/// The rules of a weave (old `autoreason_campaign/research/recording.rs`, `record_weave`): two distinct parents,
/// each the incumbent or a candidate that was measured, is not invalid and is unpruned in its whole lineage; and
/// merge crossover stays off until a held-out win in this campaign, here a standing verdict "better". (Every
/// candidate of a campaign descends from its incumbent, so the parents always have a common ancestor.)
fn check_weave(
    call: &Call,
    campaign: Id,
    parents: &[VersionHash],
    found: &[Option<CandidateRow>],
) -> Result<(), Refusal> {
    let invalid = |why: &str| Err(Refusal::new(words::WEAVE_PARENTS_INVALID, why.to_string()));
    if parents[0] == parents[1] {
        return invalid("a weave has two distinct parents");
    }
    let unfit = |row: &CandidateRow| {
        row.axes.is_empty()
            || matches!(
                row.state,
                CandidateStateWord::Made | CandidateStateWord::Pruned | CandidateStateWord::Invalid
            )
    };
    if found.iter().flatten().any(unfit) {
        return invalid("a parent of a weave has a measure and is neither pruned nor invalid");
    }
    // Unpruned in its whole lineage (old `research.rs`, `pruned_lineage`): the walk goes up every parent of a
    // parent, each candidate once; the campaign's tree is bounded in code.
    let tree: std::collections::BTreeMap<VersionHash, CandidateRow> = candidates(call, campaign)?
        .into_iter()
        .map(|row| (row.hash, row))
        .collect();
    let (mut pending, mut seen) = (parents.to_vec(), std::collections::BTreeSet::new());
    while let Some(hash) = pending.pop() {
        let Some(node) = tree.get(&hash).filter(|_| seen.insert(hash)) else {
            continue;
        };
        if node.state == CandidateStateWord::Pruned {
            return invalid(
                "a parent of a weave is unpruned in its whole lineage: one of its ancestors is pruned",
            );
        }
        pending.extend(node.parents.iter().copied());
    }
    let earned = super::scoring::has_a_held_out_win(call, campaign)?;
    if !earned {
        return Err(Refusal::new(
            words::WEAVE_NOT_EARNED,
            "a weave waits for a held-out win in this campaign: a standing verdict `better`",
        ));
    }
    Ok(())
}

/// A fork (one parent) or a weave (two): the target's filler makes the candidate, the loop records it. A parent of
/// a fork is the incumbent or any candidate of the campaign: one that lost, was pruned or was invalid too.
pub(crate) fn make(
    call: &Call,
    campaign: Id,
    parents: Vec<VersionHash>,
    change: Option<RowKey>,
) -> Result<Answer, Refusal> {
    let (row, stored_campaign) = running(call, campaign)?;
    let charge = Charge::Exploration.batch(call, campaign, row.place, &stored_campaign)?;
    let mut found = Vec::new();
    for parent in &parents {
        let of_the_campaign = call.own_row(&rows::candidate_key(campaign, parent));
        if *parent != stored_campaign.incumbent && of_the_campaign.is_none() {
            return Err(Refusal::new(
                words::NO_SUCH_PARENT,
                "a parent is neither the campaign's incumbent nor one of its candidates",
            ));
        }
        found.push(
            of_the_campaign
                .map(|row| stored::<CandidateRow>(&row, "a parent's row"))
                .transpose()?,
        );
    }
    if parents.len() == 2 {
        check_weave(call, campaign, &parents, &found)?;
    }
    let (filler, thing) = (
        &stored_campaign.target.filler,
        &stored_campaign.target.thing,
    );
    let request = MakeRequest {
        campaign,
        thing: thing.clone(),
        parents: parents.clone(),
        change,
    };
    // The make is bound to the campaign's row: a campaign closed or changed while the make was held makes nothing.
    let made: Made = match call.fill(
        target::PORT,
        target::MAKE,
        filler,
        row.place,
        &request,
        Some(&rows::campaign_key(campaign)),
    )? {
        Step::Got(made) => made,
        Step::Wait(waiting) => return Ok(waiting),
    };
    let of = CandidateRef {
        campaign,
        hash: made.hash,
    };
    let not_new = |why: &str| Err(Refusal::new(words::CANDIDATE_NOT_NEW, why.to_string()));
    if made.hash == stored_campaign.incumbent {
        return not_new("the filler made a candidate with the incumbent's hash");
    }
    if let Some(existing) = call.own_row(&rows::candidate_key(campaign, &made.hash)) {
        // The act ran again (the same parents, the same writer): the candidate stands. Anything else is a repeat.
        let existing: CandidateRow = stored(&existing, "the candidate's row")?;
        if existing.parents == parents && existing.writer == call.cx.actor.id {
            return done(
                &CandidateState {
                    candidate: of,
                    state: existing.state,
                },
                Batch::new(),
            );
        }
        return not_new("the campaign already holds a candidate of that hash");
    }
    // The bytes by which the target compares two versions: a candidate equal to the incumbent is no candidate.
    let mut compared = Vec::new();
    for version in [stored_campaign.incumbent, made.hash] {
        match call.fill::<_, CompareBytes>(
            target::PORT,
            target::COMPARE,
            filler,
            row.place,
            &CompareRequest {
                thing: thing.clone(),
                version,
            },
            None,
        )? {
            Step::Got(bytes) => compared.push(bytes.bytes),
            Step::Wait(waiting) => return Ok(waiting),
        }
    }
    if compared[0] == compared[1] {
        return not_new("the candidate's bytes equal the incumbent's");
    }
    let candidate = CandidateRow {
        hash: made.hash,
        parents,
        version: made.version,
        writer: call.cx.actor.id,
        state: CandidateStateWord::Made,
        reason: None,
        marked_from: None,
        axes: Vec::new(),
        made_at: call.cx.at,
    };
    done(
        &CandidateState {
            candidate: of,
            state: CandidateStateWord::Made,
        },
        put_candidate(campaign, row.place, &candidate)?.and(charge),
    )
}

/// A candidate that was measured is marked ready for the held-out confirmation. On a pruned or an invalid candidate
/// the same verb takes the mark back: the candidate is again what it was before the mark.
pub(crate) fn ready(call: &Call, of: CandidateRef) -> Result<Answer, Refusal> {
    let (row, _) = running(call, of.campaign)?;
    let mut stored = candidate(call, &of)?;
    stored.state = match (stored.state, stored.marked_from.take()) {
        (CandidateStateWord::Pruned | CandidateStateWord::Invalid, before) => {
            before.unwrap_or(CandidateStateWord::Made)
        }
        (CandidateStateWord::Made, _) => {
            return Err(Refusal::new(
                words::CANDIDATE_NOT_IN_STATE,
                "the candidate has no measure on development cases yet: experiment.measure first",
            ));
        }
        _ => CandidateStateWord::Ready,
    };
    stored.reason = None;
    done(
        &CandidateState {
            candidate: of,
            state: stored.state,
        },
        put_candidate(of.campaign, row.place, &stored)?,
    )
}

pub(crate) fn set_mark(row: &mut CandidateRow, state: CandidateStateWord, reason: MarkReason) {
    if !matches!(
        row.state,
        CandidateStateWord::Pruned | CandidateStateWord::Invalid
    ) {
        row.marked_from = Some(row.state);
    }
    row.state = state;
    row.reason = Some(reason);
}

/// A live development pass adds one more paired case. Count consecutive looks with a trailing
/// primary and no gain. There are no separate arm intervals here, so only the pass limit applies,
/// never a fabricated width stall. Exhaustion alone is NOT a loss: even giving the candidate
/// every remaining point, the incumbent must strictly dominate it on the complete goal.
pub(super) fn dominated_run(
    goal: &[GoalAxis],
    scores: &[super::scoring::Samples],
    remaining: usize,
    trailing: &mut u32,
) -> bool {
    if remaining == 0
        || !goal
            .iter()
            .zip(scores)
            .any(|(axis, score)| axis.kind == AxisKind::Primary && score.sums[0] > score.sums[1])
        || scores
            .iter()
            .any(|score| score.count == 0 || score.sums[1] > score.sums[0])
    {
        *trailing = 0;
        return false;
    }
    let stop = live_give_up::inconclusive_give_up(
        *trailing,
        0,
        live_give_up::INCONCLUSIVE_GIVE_UP_PASSES,
        live_give_up::INCONCLUSIVE_STALL_PASSES,
    );
    *trailing = trailing.saturating_add(1);
    let possible = remaining as u64 * u64::from(MILLION);
    if stop.is_none() || scores.iter().any(|s| s.sums[1] + possible > s.sums[0]) {
        return false;
    }
    let mut metrics = Vec::new();
    let mut incumbent = BTreeMap::new();
    let mut optimistic = BTreeMap::new();
    for (axis, score) in goal.iter().zip(scores) {
        metrics.push(MetricAxis {
            name: axis.name.clone(),
            direction: MetricDirection::Higher,
            role: axis.kind,
            tolerance: 0.0,
        });
        incumbent.insert(axis.name.clone(), score.sums[0] as f64);
        optimistic.insert(axis.name.clone(), (score.sums[1] + possible) as f64);
    }
    // Reverse the comparison: Reject in the forward direction would also include a tie.
    matches!(
        campaign_dominance::decide_held_out(&metrics, &optimistic, &incumbent, false),
        Ok((CampaignDecision::Promote, _))
    )
}

/// A case and the two kept runs, by opaque row fingerprints. No output, label or version name
/// goes into the blind comparison.
pub(super) struct BlindTask {
    task: String,
    receipts: [String; 2],
}

pub(super) fn blind_task(
    args: crate::forms::ScoreArgs,
    incumbent: VersionHash,
    source: &RowKey,
) -> BlindTask {
    let fingerprint =
        |row: &RowKey| core_pack_api::base::hex::encode(rows::row_named(row).as_bytes());
    let receipts = [incumbent, args.candidate.hash].map(|version| {
        fingerprint(&rows::run_key(
            args.cohort,
            args.candidate.campaign,
            &version,
            source,
        ))
    });
    BlindTask {
        task: fingerprint(source),
        receipts,
    }
}

/// Check the closest blind pairs against their frozen task references. A score belongs to one
/// task and one arm; never use the pairing algorithm's cross-task fallback as matched evidence.
/// The bounded audit sample does not select or weight the observations used in the estimate.
pub(super) fn audit_pairs(
    tasks: &[BlindTask],
    matched: &[usize],
    pairs: &[PairedScores<'_>],
) -> Result<(), Refusal> {
    let mut responses = Vec::new();
    let mut scores = Vec::new();
    for (&index, pair) in matched.iter().zip(pairs) {
        let task = &tasks[index];
        for receipt in &task.receipts {
            responses.push(ReplayResponse {
                receipt,
                task: &task.task,
            });
        }
        scores.extend([Some(pair.incumbent as f32), Some(pair.candidate as f32)]);
    }
    let invalid = || unreadable("the matched runs of a blind pair");
    let closest = blind_pairs::closest_pairs(&responses, &scores, blind_pairs::MAX_BLIND_PAIRS)
        .map_err(|_| invalid())?;
    let mut references = Vec::new();
    for [a, b] in closest {
        let (left, right) = (&responses[a], &responses[b]);
        if left.task != right.task || left.receipt == right.receipt {
            return Err(invalid());
        }
        references.push(format!("{}:{}", left.receipt, right.receipt));
    }
    honesty_audit::validate_blind_pairs(&references).map_err(|_| invalid())
}

/// The digest scorer replays fixed outputs. It has no independent seat retest or canary, so use
/// the card's interval rule with no allowance for regression, not a made-up seat measurement.
pub(crate) fn sufficient_gain(interval: (f64, f64)) -> bool {
    sufficiency_card::interval_verdict(interval, 0.0) == SufficiencyVerdict::NotWorse
}

/// A prune or an invalid mark: the candidate is kept, with the reason, and can still be a parent.
pub(crate) fn mark(
    call: &Call,
    mark: CandidateMark,
    state: CandidateStateWord,
) -> Result<Answer, Refusal> {
    let (row, _) = load(call, mark.candidate.campaign)?;
    let mut stored = candidate(call, &mark.candidate)?;
    set_mark(&mut stored, state, mark.reason);
    done(
        &CandidateState {
            candidate: mark.candidate,
            state,
        },
        put_candidate(mark.candidate.campaign, row.place, &stored)?,
    )
}

/// Every candidate row of a campaign within reach, in key order. The tree is bounded in code.
pub(crate) fn candidates(call: &Call, campaign: Id) -> Result<Vec<CandidateRow>, Refusal> {
    let found = call.own_rows(
        &kinds::CANDIDATE,
        &rows::prefix_under(campaign, &[rows::CANDIDATES]),
    );
    if found.len() > TREE_NODES_MAX {
        return Err(Refusal::new(
            words::CEILING_REACHED,
            format!("the campaign holds more than {TREE_NODES_MAX} candidates (TREE_NODES_MAX)"),
        ));
    }
    found
        .iter()
        .map(|(_, row)| stored(row, "a candidate's row"))
        .collect()
}

/// True when `writer` (or an ancestor in the current act's Gate-proved run lineage) wrote a
/// candidate of a campaign within reach whose target is `thing`.

pub(crate) fn wrote_a_candidate_for_view(
    cx: &core_pack_api::ActContext,
    view: &dyn core_pack_api::rows::store::View,
    pick: &dyn core_pack_api::PowerSelect,
    thing: &RowKey,
    writer: Id,
) -> Result<bool, Refusal> {
    let campaigns: Vec<_> = view
        .scan(&kinds::CAMPAIGN, &[])
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::CAMPAIGN && row.place.is_inside(&cx.place))
        .collect();
    if campaigns.len() > TREE_NODES_MAX {
        return Err(Refusal::new(
            words::CEILING_REACHED,
            format!("more than {TREE_NODES_MAX} campaigns within reach (TREE_NODES_MAX)"),
        ));
    }
    for (key, row) in campaigns {
        let (Some(id), Ok(campaign)) = (
            Id::from_stored(&key),
            stored::<CampaignRow>(&row, "a campaign's row"),
        ) else {
            continue;
        };
        if &campaign.target.thing != thing {
            continue;
        }
        let prefix = id.to_stored();
        let cands: Vec<_> = view
            .scan(&kinds::CANDIDATE, &prefix)
            .into_iter()
            .filter(|(_, r)| r.kind == kinds::CANDIDATE && r.place.is_inside(&cx.place))
            .collect();
        for (_, crow) in cands {
            if let Ok(candidate) = stored::<CandidateRow>(&crow, "a candidate's row")
                && (candidate.writer == writer || pick.actor_in_lineage_of(candidate.writer))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(crate) fn wrote_a_candidate_for(
    call: &Call,
    thing: &RowKey,
    writer: Id,
) -> Result<bool, Refusal> {
    let campaigns = call.own_rows(&kinds::CAMPAIGN, &[]);
    if campaigns.len() > TREE_NODES_MAX {
        return Err(Refusal::new(
            words::CEILING_REACHED,
            format!("more than {TREE_NODES_MAX} campaigns within reach (TREE_NODES_MAX)"),
        ));
    }
    for (key, row) in campaigns {
        let (Some(id), Ok(campaign)) = (
            Id::from_stored(&key),
            stored::<CampaignRow>(&row, "a campaign's row"),
        ) else {
            continue;
        };
        if &campaign.target.thing == thing
            && candidates(call, id)?.iter().any(|candidate| {
                candidate.writer == writer || call.core.actor_in_lineage_of(candidate.writer)
            })
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Run the belief pass on the whole tree, even when only some candidates are due a serving.
/// Dense local keys keep distinct full version hashes distinct in the estimator's 16-byte space.
fn upper_bounds(
    campaign: &CampaignRow,
    tree: &[CandidateRow],
) -> Result<BTreeMap<VersionHash, f64>, Refusal> {
    let root = [0; 16];
    let mut ids = BTreeMap::from([(campaign.incumbent, root)]);
    for (index, row) in tree.iter().enumerate() {
        ids.insert(row.hash, (index as u128 + 1).to_be_bytes());
    }
    let mut nodes = BTreeMap::from([(
        root,
        TreeNode {
            parents: Vec::new(),
            search_reward: Some(0.0),
            knob_reliability: None,
            invalid: false,
        },
    )]);
    for row in tree {
        // A success means a development gain without a regression, relative to the incumbent.
        let measured = row.axes.len() == campaign.axes.len();
        let reward = if row.reason == Some(MarkReason::Lost) {
            Some(0.0)
        } else {
            measured.then(|| {
                let gains = row.axes.iter().any(|a| a.after > a.before);
                let losses = row.axes.iter().any(|a| a.after < a.before);
                if gains && !losses { 1.0 } else { 0.0 }
            })
        };
        nodes.insert(
            ids[&row.hash],
            TreeNode {
                parents: row.parents.iter().map(|p| ids[p]).collect(),
                search_reward: reward,
                knob_reliability: None,
                invalid: row.state == CandidateStateWord::Invalid,
            },
        );
    }
    let beliefs = parent_selection::branch_beliefs(&nodes, root, root, &[])
        .map_err(|why| Refusal::new(words::CEILING_REACHED, format!("candidate tree: {why:?}")))?
        .ok_or_else(|| unreadable("the incumbent's score"))?;
    // UCB: posterior chance of beating the incumbent plus exploration. Posterior mass counts
    // the prior and all measured descendants, including failures, not just direct children.
    let trials = 2.0 * (nodes.len() as f64).ln();
    Ok(ids
        .into_iter()
        .map(|(hash, id)| {
            let branch = beliefs[&id];
            let ucb = branch.p_beat + (trials / (branch.alpha + branch.beta)).sqrt();
            (hash, ucb)
        })
        .collect())
}

/// The complete, active measurements on the Pareto frontier come first. All scores (including
/// costs) are higher-is-better; compare gains in pinned axis order, not incomparable raw baselines.
/// A lexicographically later vector cannot dominate an earlier one in this descending walk.
fn frontier(rows: &[&CandidateRow], axes: usize) -> BTreeSet<VersionHash> {
    let mut vectors: Vec<_> = rows
        .iter()
        .filter(|row| {
            matches!(
                row.state,
                CandidateStateWord::Measured | CandidateStateWord::Ready
            ) && row.axes.len() == axes
        })
        .map(|row| {
            let gains: Vec<_> = row
                .axes
                .iter()
                .map(|a| i64::from(a.after) - i64::from(a.before))
                .collect();
            (gains, row.hash)
        })
        .collect();
    vectors.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let mut best = Vec::<Vec<i64>>::new();
    let mut hashes = BTreeSet::new();
    for (gains, hash) in vectors {
        if best.last() != Some(&gains) {
            if best
                .iter()
                .any(|other| other.iter().zip(&gains).all(|(a, b)| a >= b))
            {
                continue;
            }
            best.push(gains);
        }
        hashes.insert(hash);
    }
    hashes
}

/// The same ordering for a proposed fork and the job's next serving. The frontier is relative to
/// the candidates actually in contention: a settled winner cannot crowd out a fresh branch.
pub(crate) fn ranked<'a>(
    campaign: &CampaignRow,
    tree: &'a [CandidateRow],
    eligible: impl Fn(&CandidateRow) -> bool,
) -> Result<Vec<&'a CandidateRow>, Refusal> {
    let mut found: Vec<_> = tree.iter().filter(|row| eligible(row)).collect();
    if found.len() < 2 {
        return Ok(found);
    }
    let best = frontier(&found, campaign.axes.len());
    let bounds = upper_bounds(campaign, tree)?;
    let rank = |row: &CandidateRow| {
        let active = matches!(
            row.state,
            CandidateStateWord::Measured | CandidateStateWord::Ready
        );
        let gain: i64 = row
            .axes
            .iter()
            .filter(|a| a.kind == AxisKind::Primary)
            .map(|a| i64::from(a.after) - i64::from(a.before))
            .sum();
        (
            best.contains(&row.hash),
            active,
            !row.axes.is_empty(),
            bounds[&row.hash],
            gain,
        )
    };
    found.sort_by(|a, b| {
        rank(b)
            .partial_cmp(&rank(a))
            .expect("finite branch scores")
            .then(a.made_at.cmp(&b.made_at))
            .then(a.hash.cmp(&b.hash))
    });
    Ok(found)
}

pub(crate) fn select(call: &Call, of: CampaignRef) -> Result<Selection, Refusal> {
    let (_, campaign) = load(call, of.campaign)?;
    let goal_axes = goal_axes(call, of.campaign, &campaign)?;
    let tree = candidates(call, of.campaign)?;
    let candidates = ranked(&campaign, &tree, |_| true)?
        .into_iter()
        .map(|row| CandidateShown {
            hash: row.hash,
            parents: row.parents.clone(),
            state: row.state,
            reason: row.reason,
            axes: rows::named(&goal_axes, &row.axes),
            made_at: row.made_at,
        })
        .collect();
    Ok(Selection {
        campaign: CampaignState {
            campaign: of.campaign,
            state: campaign.state,
        },
        target: campaign.target,
        incumbent: campaign.incumbent,
        goal: campaign.goal,
        goal_revision: campaign.goal_revision,
        candidates,
        confirm_min_families: campaign.confirm_min_families,
    })
}
