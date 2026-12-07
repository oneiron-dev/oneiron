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

/// The Grant asked for the Coach (choice 3) holds the power that writes its note, the power that reads its last
/// one, and the crafts' verbs; no delete, no admit, no archive, no derive (sentences 1, 4 and 5 lean on what is left
/// out).
#[test]
fn the_coachs_grant_holds_no_delete_no_admit_and_no_archive() {
    let agent = agent_waiting_for_g30();
    assert_eq!(agent.grant.powers.len(), agent_powers().len(), "no power named twice");
    assert!(agent.grant.powers.contains(&powers::WORK), "the power that writes the wake's note");
    assert!(agent.grant.powers.contains(&powers::READ), "the power that reads the job's last note (sentence 6.1: it holds read)");
    for refused in [powers::DERIVE, powers::DELETE, powers::DELETE_OWN, powers::ERASE, powers::ARCHIVE, verbs::SKILLS_ADMIT, verbs::SKILLS_ARCHIVE, verbs::DISPATCH_WAKE] {
        assert!(!agent.grant.powers.contains(&refused), "the Coach does not hold {refused}");
    }
    assert!(agent.name.is_under(&PACK));
    assert_eq!(agent.digest(), ContentHash::of(FILES[0].1));
}

/// The part of a text under `heading`, up to the next heading.
fn part(text: &str, heading: &str) -> String {
    text.split(heading).nth(1).map(|rest| rest.split("\n## ").next().unwrap_or(rest).to_string()).unwrap_or_default()
}

/// The steps of a wake, one string each: every recipe's `## Steps` part, a heal draft whole, and the definition's
/// start and end of every wake, cut where a line opens with a number or a dash. Not the definition's list of its Grant
/// (that would hold the list against itself) and not a recipe's cases.
fn the_steps() -> Vec<String> {
    let definition = String::from_utf8_lossy(FILES[0].1);
    let mut texts = vec![part(&definition, "## Every wake starts the same way"), part(&definition, "## Every wake ends the same way")];
    for (path, bytes) in FILES.iter().skip(1) {
        let text = String::from_utf8_lossy(bytes);
        texts.push(if path.starts_with("recipes/heal/") { text.into_owned() } else { part(&text, "## Steps") });
    }
    let mut steps: Vec<String> = Vec::new();
    for text in &texts {
        for (n, line) in text.lines().enumerate() {
            match (n > 0 && !line.starts_with(|c: char| c.is_ascii_digit() || c == '-'), steps.last_mut()) {
                (true, Some(step)) => *step += &format!(" {}", line.trim()),
                _ => steps.push(line.trim().to_string()),
            }
        }
    }
    steps
}

/// The verbs a text names in backticks.
fn named(text: &str) -> impl Iterator<Item = &str> {
    text.split('`').skip(1).step_by(2)
}

/// EVERY POWER IN THE GRANT IS CALLED BY A STEP (the lead's ruling on the reading of coach-1): a craft's verb's power
/// is its own name, and a step names it; a core power is the power the core declares for a verb a step names (today
/// `memory.put_entity` and `memory.edit_document`, under `memory.write`). So no power sits in the Grant for its own
/// sake: `memory.read`, `memory.derive`, `skills.save`, `skills.list`, `tasks.get` and `feedback.bundle.read` are
/// called by no step and are not held.
#[test]
fn every_power_of_the_coachs_grant_is_the_power_of_a_verb_a_step_calls() {
    let steps = the_steps().join(" ");
    let called = |verb: &Name| steps.contains(&format!("`{verb}`"));
    let core = core_gate::core_body::all();
    for read_by in [core_verbs::MEMORY_READ_BY_KIND, core_verbs::MEMORY_READ_DOCUMENT] {
        let decl = core.iter().map(|v| &v.decl).find(|d| d.name == read_by).expect("a verb of the core's");
        assert_eq!(decl.power, powers::READ, "{read_by} is under the power the Grant names");
    }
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

/// AND THE OTHER WAY (the lead's ruling on the reading of coach-2): every step that READS names the verb it reads
/// through, and that verb is served by the Grant (a craft's verb the Grant holds, or a verb of the core's under a
/// power the Grant holds); a read no verb serves today carries its mark, `// NAMES[<pack>]` (a pack has not published
/// the verb) or `// NEED[<id>]` (the core has none: receipts, runs and a try's ancestry wait for G15), and says what
/// the wake does until then. The check is by step, not by clause: a step that names a served verb for one read and
/// leaves another unmarked passes it; the recipes keep one read a step where they can.
#[test]
fn every_step_that_reads_names_a_verb_the_grant_serves_or_carries_its_mark() {
    let held = agent_powers();
    let core = core_gate::core_body::all();
    let served = |verb: &str| held.iter().any(|p| p.as_str() == verb) || core.iter().any(|v| v.decl.name.as_str() == verb && held.contains(&v.decl.power));
    let reads = |step: &str| step.split(|c: char| !c.is_ascii_alphabetic()).any(|word| matches!(word.to_ascii_lowercase().as_str(), "read" | "reads" | "reread"));
    let steps = the_steps();
    assert!(steps.len() > 40, "the steps are cut: {}", steps.len());
    // A heal draft's heading and the paragraph under it say who reads the draft: no step.
    for step in steps.iter().filter(|step| !step.starts_with('#') && reads(step)) {
        let marked = step.contains("// NAMES[") || step.contains("// NEED[");
        assert!(marked || named(step).any(served), "a step reads through no verb the Grant serves and carries no mark: {step}");
    }
}

/// What `memory.write` opens TO AN AGENT TODAY is said in the definition: every verb of the core's under it, by name
/// (the core's writer admission for a kind will narrow it: CORE-WRITES-PACK-ROWS), but `schedule.arm`, which the
/// core refuses to every holder that is not a person (`schedule.not_armable`, the body of the core's Schedule): the
/// definition does not offer the Coach a call it can never make. A verb the core adds under the power fails this
/// test until the definition names it, so the Grant claims no narrowing the core does not give.
#[test]
fn the_definition_names_every_verb_memory_write_opens_to_an_agent_today_and_never_schedule_arm() {
    let definition = String::from_utf8_lossy(FILES[0].1);
    let under: Vec<Name> = core_gate::core_body::all().iter().filter(|v| v.decl.power == powers::WORK).map(|v| v.decl.name.clone()).collect();
    assert!(under.contains(&core_verbs::SCHEDULE_ARM), "schedule.arm is under memory.write: {under:?}");
    let opened: Vec<&Name> = under.iter().filter(|verb| **verb != core_verbs::SCHEDULE_ARM).collect();
    assert!(opened.contains(&&core_verbs::MEMORY_PUT_ENTITY) && opened.contains(&&core_verbs::MEMORY_EDIT_DOCUMENT), "{opened:?}");
    let unnamed: Vec<&&Name> = opened.iter().filter(|verb| !definition.contains(&format!("`{verb}`"))).collect();
    assert!(unnamed.is_empty(), "the definition names every verb `memory.write` opens to an agent today; it leaves out {unnamed:?}");
    assert!(!definition.contains(core_verbs::SCHEDULE_ARM.as_str()), "the definition offers no schedule.arm: an agent's arming is refused at once");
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

/// A recipe whose step names a verb another pack has not published (`// NAMES[<pack>]`), or whose filing waits for a
/// read the core lacks, says IT SHIPS SWITCHED OFF and its job ships off: `coach.judgments` and `coach.tune`
/// (typed-judgments), `coach.distill` (talk, G99), `coach.audits` (G15, tasks); the others ship on.
#[test]
fn a_job_whose_recipe_waits_for_another_packs_names_ships_switched_off() {
    for job in &JOBS {
        let recipe = FILES.iter().find(|(path, _)| *path == job.recipe).map(|(_, bytes)| String::from_utf8_lossy(bytes).split_whitespace().collect::<Vec<_>>().join(" ")).expect("the recipe");
        let waits = recipe.contains("IT SHIPS SWITCHED OFF");
        assert_eq!(job.on_by_default, !waits, "{} ships {}", job.name, if waits { "off" } else { "on" });
        assert!(!recipe.contains("// NAMES[") || waits, "{} waits for another pack's names and says it ships off", job.recipe);
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.1 198166f5217770f4a7420c368a5461ac17faf5d1968e6da46f1c16adf5fdf72a");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
