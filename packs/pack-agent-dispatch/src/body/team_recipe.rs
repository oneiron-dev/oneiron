//! Team starts are planned in full before any child work is returned to the Gate.

use super::{decode_exact, encode, spawn};
use crate::forms::{
    SpawnArgs, Spawned, TeamApprovalCard, TeamCallerBounds, TeamLaunchArgs, TeamLaunched,
    TeamOutcomeAnchor, TeamOutcomeInput, TeamOutcomeRecord, TeamOutcomeRecorded, TeamRecipe,
    TeamRoleCard, TeamRoleSlip, TeamRoleSpawned, TeamRunRecord, TeamValidateArgs,
    TeamValidationReport,
};
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, ContentHash, CoreCalls};
use forms_agentdef::DefinitionSeen;
use serde::Serialize;
use std::collections::BTreeSet;

fn invalid() -> Refusal {
    Refusal::new(
        words::RECIPE_INVALID,
        "invalid recipe name, roles or promises",
    )
}

fn text(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.len() <= limit && value.trim() == value
}

fn check_recipe(recipe: &TeamRecipe) -> Result<(), Refusal> {
    if !text(&recipe.name, 128)
        || !(1..=32).contains(&recipe.roles.len())
        || recipe.promises.len() > 64
    {
        return Err(invalid());
    }
    let mut roles = BTreeSet::new();
    for role in &recipe.roles {
        if !text(&role.role, 64) || !roles.insert(role.role.as_str()) {
            return Err(invalid());
        }
    }
    for promise in &recipe.promises {
        if !text(&promise.name, 128)
            || !text(&promise.summary, 512)
            || !roles.contains(promise.holder_role.as_str())
        {
            return Err(invalid());
        }
    }
    Ok(())
}

fn check_slip(
    place: &Place,
    bounds: &TeamCallerBounds,
    slip: &TeamRoleSlip,
) -> Result<(), Refusal> {
    let cut = &slip.narrowing;
    let inside = |p: &Place| {
        p.is_inside(place) && bounds.allowed_places.iter().any(|outer| p.is_inside(outer))
    };
    // As in spawn, an empty place list means the whole launch place, not no places.
    if !cut
        .verbs
        .iter()
        .all(|verb| bounds.allowed_verbs.contains(verb))
        || (cut.places.is_empty() && !inside(place))
        || !cut.places.iter().all(inside)
    {
        return Err(Refusal::new(
            words::SLIP_WIDENED,
            "a role exceeds the caller's bounds",
        ));
    }
    Ok(())
}

fn budget_exceeded() -> Refusal {
    Refusal::new(
        words::BUDGET_EXCEEDED,
        "the role ceilings do not fit the budget",
    )
}

fn budget(recipe: &TeamRecipe, bounds: &TeamCallerBounds) -> Result<Option<u64>, Refusal> {
    let limit = bounds
        .budget_ceiling
        .into_iter()
        .chain(recipe.budget_ceiling)
        .min();
    let mut total = 0u64;
    let mut complete = true;
    for role in &recipe.roles {
        match role.slip.budget_ceiling {
            Some(amount) => total = total.checked_add(amount).ok_or_else(budget_exceeded)?,
            None if limit.is_some() => return Err(budget_exceeded()),
            None => complete = false,
        }
    }
    if limit.is_some_and(|cap| total > cap) {
        return Err(budget_exceeded());
    }
    Ok(complete.then_some(total))
}

/// Keep the exact starts behind the card. Enqueue never chooses a version or a seat again.
struct Plan {
    card: TeamApprovalCard,
    starts: Vec<(SpawnArgs, DefinitionSeen)>,
}

fn plan(
    cx: &ActContext,
    core: &dyn CoreCalls,
    recipe: TeamRecipe,
    bounds: TeamCallerBounds,
) -> Result<Plan, Refusal> {
    check_recipe(&recipe)?;
    for role in &recipe.roles {
        check_slip(&cx.place, &bounds, &role.slip)?;
    }
    let total_budget_ceiling = budget(&recipe, &bounds)?;
    let mut roles = Vec::with_capacity(recipe.roles.len());
    let mut starts = Vec::with_capacity(recipe.roles.len());
    for role in &recipe.roles {
        let args = SpawnArgs {
            definition: role.definition,
            version: role.version,
            need: role.need.clone(),
            prompt: role.prompt.clone(),
            narrowing: Some(role.slip.narrowing.clone()),
            id: None,
        };
        let (seen, agent) = spawn::resident(core, &args)?;
        let seat = spawn::read_seat(core, &args, &seen, agent)?;
        roles.push(TeamRoleCard {
            role: role.role.clone(),
            definition: role.definition,
            resolved_version: seen.made.version,
            agent,
            seat,
            slip: role.slip.clone(),
        });
        starts.push((args, seen));
    }
    // Bind both the unsummarised terms (including prompt references) and what resolved today.
    let recipe_hash = ContentHash::of(&encode(&(cx.place, &recipe, bounds, &roles))).0;
    let card = TeamApprovalCard {
        recipe_name: recipe.name,
        recipe_hash,
        who_decides: recipe.who_decides,
        convergence: recipe.convergence,
        total_budget_ceiling,
        roles,
        promises: recipe.promises,
    };
    Ok(Plan { card, starts })
}

pub(super) fn validate(
    cx: &ActContext,
    core: &dyn CoreCalls,
    args: TeamValidateArgs,
) -> Result<Answer, Refusal> {
    let plan = plan(cx, core, args.recipe, args.bounds)?;
    Ok(Answer {
        output: encode(&TeamValidationReport {
            valid: true,
            card: plan.card,
            requires_approval: true,
        }),
        ..Answer::default()
    })
}

fn new_row(kind: Name, id: Id, place: Place, record: &impl Serialize) -> Result<Batch, Refusal> {
    let key = RowKey::by_id(kind.clone(), id);
    let draft = Draft::in_form(key.clone(), kind, place, record)
        .map_err(|_| Refusal::new(words::UNREADABLE, "cannot encode team record"))?;
    Ok(Batch::new().expect(key, Expected::Absent).put(draft))
}

fn run(view: &dyn View, team_run: Id) -> Result<Option<TeamRunRecord>, Refusal> {
    view.get(&RowKey::by_id(kinds::TEAM_RUN, team_run))
        .map(|row| {
            row.read_in_form()
                .map_err(|_| Refusal::new(words::UNREADABLE, "cannot read team run"))
        })
        .transpose()
}

pub(super) fn launch(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: TeamLaunchArgs,
) -> Result<Answer, Refusal> {
    let team_run = Id::of(
        purposes::TEAM_RUN_ID,
        &[
            &cx.actor.id.to_stored(),
            &args.id.unwrap_or(cx.act).to_stored(),
        ],
    );
    let plan = plan(cx, core, args.recipe, args.bounds)?;
    let existing = run(view, team_run)?;
    if let Some(prior) = &existing
        && (prior.asker != cx.actor.id
            || prior.place != cx.place
            || prior.recipe_hash != plan.card.recipe_hash)
    {
        return Err(spawn::conflict());
    }
    // Entry requires the launch power. Auto-proceed waives only the card confirmation.
    if !args.auto_proceed && args.approved_card_hash != Some(plan.card.recipe_hash) {
        return Err(Refusal::new(
            words::APPROVAL_REQUIRED,
            "approve this exact team card first",
        ));
    }
    if let Some(prior) = existing {
        return Ok(Answer {
            output: encode(&TeamLaunched {
                team_run,
                card: plan.card,
                spawned: prior.spawned,
            }),
            ..Answer::default()
        });
    }
    enqueue(cx, view, core, team_run, plan)
}

fn enqueue(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    team_run: Id,
    plan: Plan,
) -> Result<Answer, Refusal> {
    let mut answer = Answer::default();
    let mut spawned = Vec::with_capacity(plan.starts.len());
    for (index, ((mut args, seen), role)) in
        plan.starts.into_iter().zip(&plan.card.roles).enumerate()
    {
        args.id = Some(Id::of(
            purposes::RUN_ID,
            &[&team_run.to_stored(), &(index as u32).to_le_bytes()],
        ));
        let start = spawn::enqueue(
            cx,
            view,
            core,
            args,
            seen,
            role.agent,
            role.seat.clone(),
            None,
            None,
        )?;
        // A fresh team cannot adopt a child already started by another act.
        if start.work.is_empty() {
            return Err(spawn::conflict());
        }
        let Spawned { child } = decode_exact(&start.output, "spawned child")?;
        spawned.push(TeamRoleSpawned {
            role: role.role.clone(),
            agent: role.agent,
            child,
        });
        answer.batch = answer.batch.and(start.batch);
        answer.work.extend(start.work);
    }
    let record = TeamRunRecord {
        team_run,
        asker: cx.actor.id,
        place: cx.place,
        recipe_hash: plan.card.recipe_hash,
        who_decides: plan.card.who_decides,
        total_budget_ceiling: plan.card.total_budget_ceiling,
        spawned,
        at: cx.at,
    };
    answer.batch = answer
        .batch
        .and(new_row(kinds::TEAM_RUN, team_run, cx.place, &record)?);
    answer.output = encode(&TeamLaunched {
        team_run,
        card: plan.card,
        spawned: record.spawned,
    });
    Ok(answer)
}

pub(super) fn record_outcome(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: TeamOutcomeInput,
) -> Result<Answer, Refusal> {
    let team = run(view, args.team_run)?
        .filter(|record| record.team_run == args.team_run && record.place == cx.place)
        .ok_or_else(|| Refusal::new(words::NO_SUCH_TEAM_RUN, "no such team run here"))?;
    if team.spawned.iter().any(|role| role.agent == cx.actor.id) {
        return Err(Refusal::new(
            words::SELF_AGREEMENT_REFUSED,
            "a team member cannot grade its team",
        ));
    }
    if args.anchor == TeamOutcomeAnchor::OwnerVerdict
        && (core.called_by_a_body() || !cx.actor_is_owner(&core.owners()?))
    {
        return Err(Refusal::new(
            words::NOT_ALLOWED,
            "only an Owner can give an Owner verdict",
        ));
    }
    if args.reliability > 1_000_000 || args.edit_cost > 1_000_000 {
        return Err(Refusal::new(
            words::RECIPE_INVALID,
            "outcome scores must be in 0..=1000000",
        ));
    }
    if let Some(note) = &args.owner_note
        && (args.anchor != TeamOutcomeAnchor::OwnerVerdict || note.len() > 512)
    {
        return Err(Refusal::new(
            words::RECIPE_INVALID,
            "expected an Owner verdict and at most 512 note bytes",
        ));
    }
    let outcome = Id::of(
        purposes::TEAM_OUTCOME_ID,
        &[&cx.act.to_stored(), &encode(&args)],
    );
    let record = TeamOutcomeRecord {
        outcome,
        team_run: team.team_run,
        recorded_by: cx.actor.id,
        anchor: args.anchor,
        reliability: args.reliability,
        edit_cost: args.edit_cost,
        succeeded: args.succeeded,
        at: cx.at,
    };
    Ok(Answer {
        output: encode(&TeamOutcomeRecorded {
            outcome,
            team_run: team.team_run,
            reliability: args.reliability,
            edit_cost: args.edit_cost,
            succeeded: args.succeeded,
        }),
        batch: new_row(kinds::TEAM_OUTCOME, outcome, cx.place, &record)?,
        ..Answer::default()
    })
}
