//! The declaration's own checks: it validates with no body, its pin is stable, every name sits under the pack's, every
//! file is pinned by the hash of its bytes, and the jobs and the agent that wait for the core are refused today.

use crate::declaration::{FILES, agent_powers, agent_waiting_for_g30, jobs_waiting_for_g22};
use crate::{JOBS, PACK, declaration, files, keys, kinds, verbs};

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
    assert_eq!(d.keys.len(), 8 * 2 + 7);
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

/// The day G22 lands this test turns: a pack with no body that declares its jobs is refused today.
#[test]
fn todays_build_refuses_the_jobs_of_a_bodyless_pack() {
    let waiting = jobs_waiting_for_g22(declaration());
    assert_eq!(waiting.jobs.len(), 8);
    assert!(waiting.jobs.iter().all(|j| j.power == Some(verbs::DISPATCH_WAKE) && j.paid));
    assert_eq!(core_pack::validate(&waiting).map_err(|r| r.word), Err(core_pack::words::NOTHING_RUNS_IT));
}

/// The Grant asked for the Coach (choice 3) holds read, derive and the crafts' proposing verbs, and no delete, no
/// admit and no archive (sentences 1, 4 and 5 lean on what is left out).
#[test]
fn the_coachs_grant_holds_no_delete_no_admit_and_no_archive() {
    let agent = agent_waiting_for_g30();
    assert_eq!(agent.grant.powers.len(), agent_powers().len(), "no power named twice");
    assert!(agent.grant.powers.contains(&powers::READ) && agent.grant.powers.contains(&powers::DERIVE));
    for refused in [powers::DELETE, powers::DELETE_OWN, powers::ERASE, powers::ARCHIVE, powers::WORK, verbs::SKILLS_ADMIT, verbs::SKILLS_ARCHIVE, verbs::DISPATCH_WAKE] {
        assert!(!agent.grant.powers.contains(&refused), "the Coach does not hold {refused}");
    }
    assert!(agent.name.is_under(&PACK));
    assert_eq!(agent.digest(), ContentHash::of(FILES[0].1));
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
