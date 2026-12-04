//! The declaration's own checks: it validates with no body, its pin is stable, every name sits under the pack's, every
//! file is pinned by the hash of its bytes, and the Grant asked for the Coach is exactly the powers its steps call.

use crate::declaration::{FILES, agent_powers, agent_waiting_for_g30};
use crate::{JOBS, PACK, core_verbs, declaration, files, keys, kinds, verbs};

use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::{BodyForm, ContentHash};

#[test]
fn the_declaration_validates_with_no_body_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(core_pack::validate(&d), Ok(()));
    assert_eq!(d.content_hash(), declaration().content_hash());
    assert_eq!((d.name.clone(), d.body), (PACK, BodyForm::None));
    assert!(d.verbs.is_empty() && d.jobs.is_empty() && d.hooks.is_empty() && d.agents.is_empty() && d.grant_asked.powers.is_empty(), "nothing runs it");
    assert_eq!(d.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![kinds::NOTE]);
    assert_eq!(d.keys.len(), 8 + 7, "a cadence a job and seven numbers: no switch is declared before its job");
    assert!(JOBS.iter().all(|job| d.keys.iter().all(|k| k.name != job.on)), "no switch that no code reads");
    assert!(d.keys.iter().all(|k| k.name.as_str().starts_with("coach.")), "every key under the pack's name");
    let risky: Vec<_> = d.keys.iter().filter(|k| !k.set_by.is_normal()).map(|k| k.name.clone()).collect();
    assert_eq!(risky, vec![keys::LINE_WHEN_EMPTY], "one key is RISKY");
}

#[test]
fn every_file_is_pinned_by_the_hash_of_its_bytes_and_every_recipe_of_a_job_is_a_file() {
    let d = declaration();
    assert_eq!(d.files.len(), FILES.len());
    for ((path, bytes), pinned) in FILES.iter().zip(&d.files) {
        assert_eq!((pinned.path.as_str(), pinned.hash, pinned.len), (*path, ContentHash::of(bytes), bytes.len() as u64));
        assert!(bytes.len() > 200, "{path} is written");
    }
    for job in &JOBS {
        assert!(FILES.iter().any(|(path, _)| *path == job.recipe), "{} has its recipe", job.name);
    }
    assert!(FILES.iter().any(|(path, _)| *path == files::AGENT));
}

/// The Grant asked for the Coach (choice 3) holds the power that writes its note and the crafts' verbs, and no
/// delete, no admit, no archive, no read or derive over the vault (sentences 1, 4 and 5 lean on what is left out).
#[test]
fn the_coachs_grant_holds_no_delete_no_admit_and_no_archive() {
    let agent = agent_waiting_for_g30();
    assert_eq!(agent.grant.powers.len(), agent_powers().len(), "no power named twice");
    assert!(agent.grant.powers.contains(&powers::WORK), "the power that writes the wake's note");
    for refused in [powers::READ, powers::DERIVE, powers::DELETE, powers::DELETE_OWN, powers::ERASE, powers::ARCHIVE, verbs::SKILLS_ADMIT, verbs::SKILLS_ARCHIVE, verbs::DISPATCH_WAKE] {
        assert!(!agent.grant.powers.contains(&refused), "the Coach does not hold {refused}");
    }
    assert!(agent.name.is_under(&PACK));
    assert_eq!(agent.digest(), ContentHash::of(FILES[0].1));
}

/// The texts a wake's steps are: every recipe's `## Steps` part, and the definition's end of every wake. Not the
/// definition's list of its Grant (that would hold the list against itself) and not a recipe's cases.
fn the_steps() -> String {
    let part = |text: &str, heading: &str| text.split(heading).nth(1).map(|rest| rest.split("\n## ").next().unwrap_or(rest).to_string()).unwrap_or_default();
    let mut steps = part(&String::from_utf8_lossy(FILES[0].1), "## Every wake ends the same way");
    for (path, bytes) in FILES.iter().skip(1) {
        let text = String::from_utf8_lossy(bytes);
        steps += &if path.starts_with("recipes/heal/") { text.into_owned() } else { part(&text, "## Steps") };
    }
    steps
}

/// EVERY POWER IN THE GRANT IS CALLED BY A STEP (the lead's ruling on the reading of coach-1): a craft's verb's power
/// is its own name, and a step names it; a core power is the power the core declares for a verb a step names (today
/// `memory.put_entity` and `memory.edit_document`, under `memory.write`). So no power sits in the Grant for its own
/// sake: `memory.read`, `memory.derive`, `skills.save`, `skills.list`, `tasks.get` and `feedback.bundle.read` are
/// called by no step and are not held.
#[test]
fn every_power_of_the_coachs_grant_is_the_power_of_a_verb_a_step_calls() {
    let steps = the_steps();
    let called = |verb: &Name| steps.contains(&format!("`{verb}`"));
    let core = core_gate::core_body::all();
    for written_by in [core_verbs::MEMORY_PUT_ENTITY, core_verbs::MEMORY_EDIT_DOCUMENT] {
        let decl = core.iter().map(|v| &v.decl).find(|d| d.name == written_by).expect("a verb of the core's");
        assert_eq!(decl.power, powers::WORK, "{written_by} is under the power the Grant names");
    }
    for power in agent_powers() {
        let by_the_core: Vec<Name> = core.iter().filter(|v| v.decl.power == power).map(|v| v.decl.name.clone()).collect();
        if by_the_core.is_empty() {
            assert!(called(&power), "a step calls {power}");
        } else {
            assert!(by_the_core.iter().any(called), "a step calls a verb of the core's under {power}: {by_the_core:?}");
        }
    }
    for not_held in [verbs::SKILLS_ADMIT, verbs::SKILLS_ARCHIVE] {
        assert!(!agent_powers().contains(&not_held), "{not_held} is never the Coach's");
    }
}

/// The definition a person opens says the truth: it names every power of the Grant asked for the Coach, every job
/// with its recipe, and every recipe file of the pack.
#[test]
fn the_definition_names_every_power_of_the_grant_and_every_jobs_recipe() {
    let definition = String::from_utf8_lossy(FILES[0].1).into_owned();
    for power in agent_powers() {
        assert!(definition.contains(&format!("`{power}`")), "the definition names {power}");
    }
    for job in &JOBS {
        assert!(definition.contains(&format!("the job `{}`: `{}`", job.name, job.recipe)), "the definition names {} with its recipe", job.name);
    }
    for (path, _) in FILES.iter().skip(1) {
        assert!(definition.contains(&format!("`{path}`")), "the definition names {path}");
    }
}

/// A recipe whose step names a verb another pack has not published (`// NAMES[<pack>]`) ships with its job switched
/// off: `coach.judgments` and `coach.tune` (typed-judgments), `coach.distill` (skills, outcome-attribution); the
/// others ship on.
#[test]
fn a_job_whose_recipe_waits_for_another_packs_names_ships_switched_off() {
    for job in &JOBS {
        let recipe = FILES.iter().find(|(path, _)| *path == job.recipe).map(|(_, bytes)| String::from_utf8_lossy(bytes).split_whitespace().collect::<Vec<_>>().join(" ")).expect("the recipe");
        let waits = recipe.contains("// NAMES[") || job.name == crate::jobs::DISTILL;
        assert_eq!(job.on_by_default, !waits, "{} ships {}", job.name, if waits { "off" } else { "on" });
        assert!(!recipe.contains("// NAMES[") || recipe.contains("IT SHIPS SWITCHED OFF"), "{} says it ships off", job.recipe);
    }
}
