use super::seat::{bind, definition_fields, installed, save};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_agent_dispatch::forms::*;
use pack_agent_dispatch::{PACK, body, declaration, kinds, outside, verbs, words};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};

fn review(place: Place) -> TeamLaunchArgs {
    let role = |name: &str, amount| TeamRoleSpec {
        role: name.into(),
        definition: id(name),
        version: None,
        need: verbs::INBOX,
        prompt: RowKey::by_id(kinds::NOTICE, id(name)),
        slip: TeamRoleSlip {
            narrowing: Narrowing {
                verbs: vec![verbs::INBOX],
                places: vec![place],
            },
            budget_ceiling: Some(amount),
        },
        turn_order: None,
    };
    TeamLaunchArgs {
        recipe: TeamRecipe {
            name: "Review".into(),
            roles: vec![role("author", 6), role("reviewer", 4)],
            who_decides: TeamDecisionMode::Referee,
            convergence: TeamConvergence::Phased,
            promises: vec![TeamPromise {
                name: "report".into(),
                holder_role: "reviewer".into(),
                summary: "Report discrepancies".into(),
            }],
            budget_ceiling: Some(12),
        },
        bounds: TeamCallerBounds {
            allowed_verbs: vec![verbs::INBOX],
            allowed_places: vec![place],
            budget_ceiling: Some(10),
        },
        approved_card_hash: None,
        auto_proceed: true,
        id: Some(id("start")),
    }
}

fn residents(place: Place) -> (Vault, TeamLaunchArgs, Vec<LetIn>) {
    let build = Build::default()
        .with_pack(
            pack_agent_definitions::declaration(),
            pack_agent_definitions::body(),
        )
        .with_pack(declaration(), body())
        .with_pack(pack_agent_loop::declaration(), pack_agent_loop::body());
    let mut vault = installed(build);
    let mut launch = review(place);
    let mut residents = Vec::new();
    for role in &mut launch.recipe.roles {
        let member = vault.let_in_agent(&role.role, Some(place));
        vault.name_agent(member.person);
        let mut fields = definition_fields(&role.role, vec![verbs::INBOX], None);
        fields.bound.places.push(place);
        let saved = save(&mut vault, fields, place);
        bind(&mut vault, member.person.0, &saved.made, place);
        role.definition = saved.made.definition;
        role.prompt = vault.keep_record(&role.role, place);
        residents.push(member);
    }
    launch.recipe.roles[0].version = Some(1);
    (vault, launch, residents)
}

fn check<T: serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(
    row: &Row,
    field: &str,
    expected: T,
) {
    assert_eq!(row.field_in_form::<T>(field).unwrap(), expected, "{field}");
}

#[test]
fn b18_team_validate_and_launch_spawns_bounded_roles_with_approval_card() {
    let place = Place::whole_world(id("desk"));
    let (mut vault, mut launch, residents) = residents(place);
    launch.auto_proceed = false;
    launch.recipe.roles[1].slip.narrowing.places[0].project = Axis::One(id("project"));
    let request = TeamValidateArgs {
        recipe: launch.recipe.clone(),
        bounds: launch.bounds.clone(),
    };
    let report: TeamValidationReport = vault.owner(verbs::TEAM_VALIDATE, &request, place);
    assert!(report.valid && report.requires_approval);
    let card = report.card;
    assert_eq!(card.recipe_name, request.recipe.name);
    assert_eq!(card.who_decides, request.recipe.who_decides);
    assert_eq!(card.convergence, request.recipe.convergence);
    assert_eq!(card.promises, request.recipe.promises);
    assert_eq!(card.total_budget_ceiling, Some(10));
    assert_eq!(card.roles.len(), 2);
    for (index, role) in card.roles.iter().enumerate() {
        let spec = &request.recipe.roles[index];
        assert_eq!(role.role, spec.role);
        assert_eq!(role.slip, spec.slip);
        assert_eq!(role.definition, spec.definition);
        assert_eq!(role.resolved_version, 1);
        assert_eq!(role.agent, residents[index].person.0);
        assert_eq!(role.seat, pack_agent_loop::PACK);
    }
    let verb = verbs::TEAM_LAUNCH;
    for hash in [None, Some([0; 32])] {
        launch.approved_card_hash = hash;
        let answer = vault.owner_answer(verb.clone(), &launch, place);
        assert_eq!(refused(answer).word, words::APPROVAL_REQUIRED);
    }
    launch.approved_card_hash = Some(card.recipe_hash);
    let (bytes, receipt) = done(vault.owner_answer(verb.clone(), &launch, place), &verb);
    let started: TeamLaunched = decode(&bytes);
    assert_eq!(started.card, card);
    assert_eq!(started.spawned.len(), 2);
    assert_ne!(started.spawned[0].child, started.spawned[1].child);
    let (again, repeat) = done(vault.owner_answer(verb.clone(), &launch, place), &verb);
    assert_eq!(decode::<TeamLaunched>(&again), started);
    // The receipt includes Core bookkeeping even for an empty pack batch.
    assert!(
        repeat
            .changed
            .iter()
            .all(|key| { !key.table.is_under(&PACK) && key.table.as_str() != "run.pack_work" })
    );
    launch.recipe.roles[1].prompt = launch.recipe.roles[0].prompt.clone();
    let conflict = vault.owner_answer(verb, &launch, place);
    assert_eq!(refused(conflict).word, words::SPAWN_CONFLICT);

    let rows = Rows(vault.stored_rows().into_iter().collect());
    let mut queued = 0;
    for row in rows.0.values() {
        if row.kind.as_str() == "run.pack_work" && row.stamp.basis == receipt.id.0 {
            assert_eq!(row.field_in_form::<Name>("kind").unwrap(), verbs::STEP);
            queued += 1;
        }
    }
    assert_eq!(queued, started.spawned.len());
    let key = RowKey::by_id(kinds::TEAM_RUN, started.team_run);
    assert_eq!(rows.0[&key].stamp.basis, receipt.id.0);
    let run = &rows.0[&key];
    check(run, "recipe_hash", card.recipe_hash);
    check(run, "spawned", started.spawned.clone());
    for (spawned, spec) in started.spawned.iter().zip(request.recipe.roles) {
        let child = &rows.0[&RowKey::by_id(kinds::CHILD, spawned.child)];
        assert_eq!(child.stamp.basis, receipt.id.0);
        check(child, "agent", spawned.agent);
        check(child, "definition", spec.definition);
        check(child, "narrowing", Some(spec.slip.narrowing));
        check(child, "prompt", spec.prompt);
    }
}

#[test]
fn b18_team_validator_refuses_widened_verb_widened_place_or_exceeded_budget_before_spawning() {
    let place = Place::whole_world(id("desk"));
    let (mut vault, launch, _) = residents(place);
    let mut reject = |bad: TeamLaunchArgs, word| {
        let answer = vault.owner_answer(verbs::TEAM_LAUNCH, &bad, place);
        assert_eq!(refused(answer).word, word);
        let args = TeamValidateArgs {
            recipe: bad.recipe,
            bounds: bad.bounds,
        };
        let answer = vault.owner_answer(verbs::TEAM_VALIDATE, &args, place);
        assert_eq!(refused(answer).word, word);
    };
    let mut bad = launch.clone();
    bad.recipe.roles[1].slip.narrowing.verbs.push(verbs::SPAWN);
    reject(bad, words::SLIP_WIDENED);
    let mut bad = launch.clone();
    bad.bounds.allowed_places[0].project = Axis::One(id("only here"));
    bad.recipe.roles[0].slip.narrowing.places = bad.bounds.allowed_places.clone();
    reject(bad, words::SLIP_WIDENED);
    let mut bad = launch.clone();
    let outside = Place::whole_world(id("elsewhere"));
    bad.bounds.allowed_places.push(outside);
    bad.recipe.roles[1].slip.narrowing.places.push(outside);
    reject(bad, words::SLIP_WIDENED);
    for amount in [Some(5), None, Some(u64::MAX)] {
        let mut bad = launch.clone();
        bad.recipe.roles[1].slip.budget_ceiling = amount;
        reject(bad, words::BUDGET_EXCEEDED);
    }
    let mut bad = launch.clone();
    bad.recipe.budget_ceiling = Some(9);
    reject(bad, words::BUDGET_EXCEEDED);
    let mut bad = launch;
    bad.recipe.roles[1].definition = id("unsaved");
    reject(bad, outside::AGENTDEF_NO_SUCH_DEFINITION);
    assert!(
        vault
            .stored_rows()
            .iter()
            .all(|(key, _)| { key.table != kinds::CHILD && key.table != kinds::TEAM_RUN })
    );
}

#[test]
fn b18_team_record_outcome_accepts_anchored_verdict_and_refuses_spawned_agent_self_agreement() {
    let place = Place::whole_world(id("desk"));
    let (mut vault, launch, members) = residents(place);
    let judge = vault.let_in("judge", Some(place));
    let started: TeamLaunched = vault.owner(verbs::TEAM_LAUNCH, &launch, place);
    let verb = verbs::TEAM_RECORD_OUTCOME;
    let args = TeamOutcomeArgs {
        team_run: started.team_run,
        anchor: TeamOutcomeAnchor::OwnerVerdict,
        reliability: 1_000_000,
        edit_cost: 0,
        succeeded: true,
    };
    let external = TeamOutcomeArgs {
        anchor: TeamOutcomeAnchor::HeldOutVerdict(id("independent verdict")),
        reliability: 720_000,
        edit_cost: 32_000,
        succeeded: false,
        ..args
    };
    for member in members {
        for attempt in [args, external] {
            let answer = vault.call_as(&member.key, verb.clone(), &attempt, place);
            assert_eq!(refused(answer).word, words::SELF_AGREEMENT_REFUSED);
        }
    }
    let not_owner = vault.call_as(&judge.key, verb.clone(), &args, place);
    assert_eq!(refused(not_owner).word, words::NOT_ALLOWED);
    for bad in [
        TeamOutcomeArgs {
            reliability: 1_000_001,
            ..args
        },
        TeamOutcomeArgs {
            edit_cost: 1_000_001,
            ..args
        },
    ] {
        let answer = vault.owner_answer(verb.clone(), &bad, place);
        assert_eq!(refused(answer).word, words::RECIPE_INVALID);
    }
    let missing = TeamOutcomeArgs {
        team_run: id("missing"),
        ..args
    };
    let answer = vault.owner_answer(verb.clone(), &missing, place);
    assert_eq!(refused(answer).word, words::NO_SUCH_TEAM_RUN);
    let owner = vault.owner_person().0;
    let mut noted = TeamOutcomeInput {
        team_run: args.team_run,
        anchor: args.anchor,
        reliability: args.reliability,
        edit_cost: args.edit_cost,
        succeeded: args.succeeded,
        owner_note: Some("é".repeat(257)),
    };
    let long = vault.owner_answer(verb.clone(), &noted, place);
    assert_eq!(refused(long).word, words::RECIPE_INVALID);
    noted.owner_note = Some("Reviewed by owner".into());
    let first: TeamOutcomeRecorded = vault.owner(verb.clone(), &noted, place);
    let second: TeamOutcomeRecorded = vault.done_by(Some(judge.key), verb, &external, place);
    let rows = Rows(vault.stored_rows().into_iter().collect());
    let outcomes = rows.0.keys().filter(|key| key.table == kinds::TEAM_OUTCOME);
    assert_eq!(outcomes.count(), 2);
    for (answer, request, actor) in [(first, args, owner), (second, external, judge.person.0)] {
        let key = RowKey::by_id(kinds::TEAM_OUTCOME, answer.outcome);
        let row = &rows.0[&key];
        check(row, "team_run", started.team_run);
        check(row, "recorded_by", actor);
        check(row, "anchor", request.anchor);
        check(row, "reliability", request.reliability);
        check(row, "edit_cost", request.edit_cost);
        check(row, "succeeded", request.succeeded);
        assert!(
            row.field_in_form::<serde::de::IgnoredAny>("owner_note")
                .is_err()
        );
    }
}

#[test]
fn b18_team_recipe_validation_rejects_duplicate_roles_empty_roles_or_unknown_promise_holder() {
    let place = Place::whole_world(id("desk"));
    let dispatch = body();
    let cx = call_of_a_person(place, 10, Default::default());
    let core = BodyAlone::new(&dispatch, cx, Rows::default(), []);
    let launch = review(place);
    let reject = |recipe| {
        let args = TeamValidateArgs {
            recipe,
            bounds: launch.bounds.clone(),
        };
        let err = core.call(&verbs::TEAM_VALIDATE, encode(&args)).unwrap_err();
        assert_eq!(err.word, words::RECIPE_INVALID);
    };
    let invalid: [fn(&mut TeamRecipe); 5] = [
        |r| r.roles[0].role = r.roles[1].role.clone(),
        |r| {
            r.roles.clear();
            r.promises.clear();
        },
        |r| r.promises[0].holder_role = "absent".into(),
        |r| r.roles[0].role = "  ".into(),
        |r| r.promises[0].summary = "é".repeat(257),
    ];
    for change in invalid {
        let mut recipe = launch.recipe.clone();
        change(&mut recipe);
        reject(recipe);
    }
    assert!(core.verbs.borrow().is_empty());
}
