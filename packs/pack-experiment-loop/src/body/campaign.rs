//! The campaign and its candidates: open, close, fork, weave, ready, prune, mark invalid, and the read of the tree.
//!
//! PORT of the tree of candidates (old `autoreason_campaign/research.rs`, `research/recording.rs`): fork, weave,
//! measure and prune are recorded over the tree; a candidate that lost, was pruned or was invalid is kept and can
//! be a parent. The candidate itself is made by the target's filler: outside its own rows the loop writes nothing.

use super::rows::{self, AxesNamedRow, AxisPinned, CampaignRow, CandidateRow};
use super::{Call, Step, done, draft, stored, unreadable};
use crate::forms::{
    AxisFrom, CampaignRef, CampaignState, CampaignStateWord, CandidateMark, CandidateRef,
    CandidateShown, CandidateState, CandidateStateWord, CompareBytes, CompareRequest, GoalAxis,
    Made, MakeRequest, OpenArgs, Selection, VersionHash,
};
use crate::goal_vector::{
    AxisKind, AxisSpec, GOAL_AXES_MAX, GoalVectorRefusal, HONESTY_AXIS, validate_goal_axes,
};
use crate::parent_selection::TREE_NODES_MAX;
use crate::{keys, kinds, target, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, WriterClass, record_key,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Row, RowKey};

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
fn put_campaign(
    call: &Call,
    id: Id,
    place: core_pack_api::rows::scope::Place,
    row: &CampaignRow,
) -> Result<Batch, Refusal> {
    let drafted = draft(rows::campaign_key(id), kinds::CAMPAIGN, place, row)?;
    call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::CAMPAIGN),
        &call.writer(),
        drafted,
        &[row.goal.clone(), row.target.thing.clone()],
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
    let confirm_min_families =
        i64::try_from(call.int(&keys::CONFIRM_MIN_FAMILIES)).unwrap_or(i64::MAX);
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
        put_candidate(campaign, row.place, &candidate)?,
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

/// A prune or an invalid mark: the candidate is kept, with the reason, and can still be a parent.
pub(crate) fn mark(
    call: &Call,
    mark: CandidateMark,
    state: CandidateStateWord,
) -> Result<Answer, Refusal> {
    let (row, _) = load(call, mark.candidate.campaign)?;
    let mut stored = candidate(call, &mark.candidate)?;
    if !matches!(
        stored.state,
        CandidateStateWord::Pruned | CandidateStateWord::Invalid
    ) {
        stored.marked_from = Some(stored.state);
    }
    stored.state = state;
    stored.reason = Some(mark.reason);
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

pub(crate) fn select(call: &Call, of: CampaignRef) -> Result<Selection, Refusal> {
    let (_, campaign) = load(call, of.campaign)?;
    let goal_axes = goal_axes(call, of.campaign, &campaign)?;
    let mut found = candidates(call, of.campaign)?;
    // The best measured first, by the primary axes' gain; then the older; then the hash. An unmeasured one last.
    let primary = |row: &CandidateRow| {
        row.axes
            .iter()
            .filter(|axis| axis.kind == AxisKind::Primary)
            .map(|axis| i64::from(axis.after) - i64::from(axis.before))
            .max()
    };
    found.sort_by(|a, b| {
        primary(b)
            .cmp(&primary(a))
            .then(a.made_at.cmp(&b.made_at))
            .then(a.hash.cmp(&b.hash))
    });
    let candidates = found
        .into_iter()
        .map(|row| CandidateShown {
            hash: row.hash,
            parents: row.parents,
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
