//! The declaration's own checks and the pure parts: the declaration validates with no body and pins its files; the
//! model's switch has one row for each position; the texts name only what the pack declares and what the Dreamer may
//! call; the jobs and the agent kept ready are the brief's.

use crate::model::{self, TABLE};
use crate::{PACK, agent, cadence_keys, cleanup_modes, declaration, files, findings, jobs, keys, kinds, line_when_empty, model_switch, resident_dreaming};
use crate::{agent_when_a_bodyless_pack_brings_one, jobs_when_a_job_names_its_verb};
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::{ArmBy, JobPlace, Late, RunsOn, When};
use core_pack_api::decls::setting::Value;
use core_pack_api::{BodyForm, ContentHash};
use proptest::prelude::*;
use std::collections::BTreeSet;

#[test]
fn the_declaration_validates_with_one_coded_pass_pins_fifteen_files_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(core_pack::validate(&d), Ok(()));
    assert_eq!(d.content_hash(), declaration().content_hash());
    assert_eq!((d.name.clone(), d.body), (PACK, BodyForm::Compiled));
    assert_eq!(d.verbs.iter().map(|v| v.name.clone()).collect::<Vec<_>>(), vec![crate::verbs::PASS], "one verb: the pass");
    assert!(d.jobs.is_empty() && d.hooks.is_empty() && d.requests.shapes.is_empty(), "no job, no hook, no request of its own");
    let asked: BTreeSet<Name> = d.grant_asked.powers.iter().cloned().collect();
    let pages = [crate::verbs::PASS, core_pack_api::decls::grant::powers::READ];
    assert_eq!(asked, crate::body::outside::POWERS.into_iter().chain(pages).collect(), "the Grant asked is model-routing's four calls, and the pass with Memory's read, which a long pass needs for each page");
    assert!(!asked.iter().any(|p| p.as_str().starts_with("memory.") && *p != core_pack_api::decls::grant::powers::READ), "no power of Memory's but its read: the pass writes through the caller's act");
    assert!(d.agents.is_empty() && d.hears.is_empty() && d.ports_offered.is_empty() && d.ports_filled.is_empty());
    assert_eq!(d.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![kinds::NOTE, kinds::FINDING, kinds::SUGGESTION]);
    assert_eq!(d.keys.len(), 24);
    assert!(d.keys.iter().all(|k| k.name.is_under(&PACK) && k.set_by.is_normal()), "keys of its own, none risky (the brief's ruling (a))");
    let pinned: Vec<_> = d.files.iter().map(|f| (f.path.clone(), f.hash, f.len)).collect();
    let table = model::table_text();
    let pass = crate::body::PASS_TEXT;
    let bytes: Vec<_> = files::ALL
        .iter()
        .map(|(path, bytes)| (path.to_string(), ContentHash::of(bytes), bytes.len() as u64))
        .chain([(model::FILE.to_string(), ContentHash::of(table.as_bytes()), table.len() as u64), (files::PASS.to_string(), ContentHash::of(pass.as_bytes()), pass.len() as u64)])
        .collect();
    assert_eq!(pinned, bytes, "thirteen files on disk, the rendered table and the pass's instruction, each pinned by the hash of its bytes");
    assert_eq!(pinned.len(), 15);
}

/// The lead's line of 6 Dec: the pack ships the measured prompt v3 and no other. The shipped bytes' SHA-256 is the
/// digest of the file as measured, and its length the measured 12,497 bytes; the declaration pins those bytes; the
/// folder `prompts/` holds that one file; both positions' rows name it, the rendered table says so on each line, and
/// the definition holds every extraction question to the prompt its position's line names. A changed byte turns
/// the digest (shown on a copy, so the check is not blind).
#[test]
fn the_pack_ships_the_measured_extraction_prompt_byte_for_byte_and_both_positions_name_that_one_file() {
    use sha2::{Digest, Sha256};
    let sha256 = |bytes: &[u8]| Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let shipped = files::ALL.iter().find(|(path, _)| *path == files::EXTRACTION_PROMPT).expect("the prompt is a file of the pack").1;
    assert_eq!((sha256(shipped).as_str(), shipped.len()), (model::EXTRACTION_PROMPT_SHA256, 12_497), "the shipped prompt is the measured v3, byte for byte");
    let mut changed = shipped.to_vec();
    changed[0] ^= 1;
    assert_ne!(sha256(&changed), model::EXTRACTION_PROMPT_SHA256, "one changed byte turns the digest");
    let pinned = declaration().files.into_iter().find(|f| f.path == files::EXTRACTION_PROMPT).expect("the declaration pins the prompt");
    assert_eq!((pinned.hash, pinned.len), (ContentHash::of(shipped), 12_497));
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("prompts");
    let on_disk: Vec<String> = std::fs::read_dir(&folder).expect("the prompts folder reads").map(|e| e.expect("an entry").file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(on_disk, vec!["extraction_prompt.v3.json".to_string()], "one prompt in the pack's folder, no other");
    assert_eq!(files::ALL.iter().filter(|(path, _)| path.starts_with("prompts/")).count(), 1, "one prompt among the pinned files");
    assert!(TABLE.iter().all(|row| row.extraction_prompt == files::EXTRACTION_PROMPT), "every position names the one prompt");
    let text = model::table_text();
    for row in &TABLE {
        assert!(text.lines().any(|l| l.starts_with(&format!("{} | ", row.position)) && l.ends_with(&format!(" | {}", files::EXTRACTION_PROMPT))), "{text}");
    }
    let definition = one_line(texts().into_iter().find(|(path, _)| *path == files::DREAMER).expect("the definition").1);
    assert!(definition.contains("is asked with ONE prompt: the file of this pack that the line of the position in force names as its extraction prompt, the same file for every position."), "the definition follows the table");
    let prompt = std::str::from_utf8(shipped).expect("UTF-8");
    assert!(dotted_names(prompt).is_empty() && verbs_it_calls(prompt).is_empty() && !agent::CALLS.iter().any(|(verb, _, _)| prompt.contains(verb)), "the prompt names no verb: it is asked, never followed");
    assert_eq!(texts().len(), files::ALL.len() - 1, "every other pinned file is one the Dreamer follows");
}

/// The owner's word on the model: ONE key selects the position, the default is the first, and every position of the
/// key has exactly one row of the one table; the rendered file has one line for each.
#[test]
fn every_position_of_the_models_switch_has_one_row_of_the_table_and_the_default_is_the_first() {
    assert_eq!(TABLE.len(), model_switch::POSITIONS.len());
    for position in &model_switch::POSITIONS {
        assert_eq!(TABLE.iter().filter(|row| row.position == *position).count(), 1, "{position} has one row");
        assert_eq!(model::row(position).map(|row| &row.position), Some(position));
    }
    let d = declaration();
    let switches: Vec<_> = d.keys.iter().filter(|k| k.name == model_switch::KEY).collect();
    assert_eq!(switches.len(), 1, "one key selects the position");
    assert_eq!(switches[0].default, Value::Name(model_switch::FIRST), "the default is the first position");
    assert_eq!(model::row_in_force(&switches[0].default).position, model_switch::FIRST);
    assert_eq!(model::row_in_force(&Value::Name(model_switch::SECOND)).position, model_switch::SECOND);
    // `row_in_force` is the one reference of the rule and no run calls it: the Dreamer reads the same sentence.
    let definition = texts().into_iter().find(|(path, _)| *path == files::DREAMER).expect("the definition").1;
    assert!(one_line(definition).contains("A value that names no position reads as the first."), "the definition carries the rule of `model::row_in_force`");
    let text = model::table_text();
    for row in &TABLE {
        let lines: Vec<&str> = text.lines().filter(|line| line.starts_with(&format!("{} | ", row.position))).collect();
        assert_eq!(lines.len(), 1, "one line of the file for {}", row.position);
        assert!(lines[0].contains(&format!("| {} | {} | {} |", row.model, row.effort, row.thought_budget_tokens)), "{}", lines[0]);
    }
    // The first position as the owner's word gives it, and what a call may then ask for.
    let first = model::row(&model_switch::FIRST).expect("the first position has its row");
    assert_eq!((first.effort, first.schema_held), ("low", true));
    assert!(TABLE.iter().all(|row| ["low", "medium", "high"].contains(&row.effort) && !row.model.trim().is_empty() && row.model.len() <= 200), "an effort the hub takes, a name in the catalogue's bound");
    assert!(d.keys.iter().all(|k| k.name == model_switch::KEY || !k.name.as_str().starts_with("dreamer.model")), "no second key of the model: the effort is a field of the table");
}

/// The table as the measuring job's first version gives it (the chief's line of 6 Dec 02:21), every value exactly:
/// both positions hold the schema, the second through `answer_schema`, and the second runs ONE request in flight.
#[test]
fn the_table_holds_the_measured_values_and_the_second_position_runs_one_request_in_flight() {
    let first = model::row(&model_switch::FIRST).expect("the first row");
    let second = model::row(&model_switch::SECOND).expect("the second row");
    let sampler = |s: model::Sampler| (s.temperature, s.top_p, s.top_k, s.min_p, s.presence_penalty, s.frequency_penalty, s.repetition_penalty);
    assert_eq!((first.effort, first.thought_budget_tokens, first.schema_held, first.schema_held_through, first.requests_in_flight), ("low", 4_096, true, "response_format json_schema", None));
    assert_eq!(sampler(first.sampler), (1_000, 950, 20, 0, 0, 0, 1_000));
    assert_eq!((second.effort, second.thought_budget_tokens, second.schema_held, second.schema_held_through, second.requests_in_flight), ("medium", 4_096, true, "answer_schema", Some(1)));
    assert_eq!(sampler(second.sampler), (700, 800, 20, 0, 1_500, 0, 1_000));
    let text = model::table_text();
    assert!(!text.contains("no schema") && !text.contains("not held"), "both lines of the file say the schema is held: {text}");
    assert!(text.lines().any(|l| l.starts_with(&format!("{} | ", model_switch::SECOND)) && l.contains("| schema held (answer_schema) | 1 |")), "{text}");
}

/// Need DREAM-JOB-WAKE-FORM, proved on the two forms: a Setting's Int reaches a call as an `i64` (the core's firing
/// encodes it so and converts nothing), and `JobWake::planned_share` is a `u32`, so 400 thousandths of a line set in
/// a key would be read as 800. (The pin against `JobWake::recipe`, a `RowKey`, is a difference of types: the notes.)
#[test]
fn a_settings_int_read_as_the_u32_share_of_a_job_wake_is_another_number_need_dream_job_wake_form() {
    let as_the_firing_writes_it = postcard::to_allocvec(&400_i64).expect("an i64");
    let read: u32 = postcard::from_bytes(&as_the_firing_writes_it).expect("a u32 reads it");
    assert_ne!(read, 400, "the share would reach dispatch.wake as another number");
}

proptest! {
    /// A value of the switch that names no position, or is no name at all, reads as the default's row: the core takes
    /// no list of the values a key may hold.
    #[test]
    fn a_value_that_names_no_position_reads_as_the_first(word in "[a-z]{1,12}(\\.[a-z]{1,12}){0,3}", number in any::<i64>(), flag in any::<bool>()) {
        let named = Name::parse(&word).map(Value::Name).unwrap_or(Value::Text(word.clone()));
        let is_position = model_switch::POSITIONS.iter().any(|p| p.as_str() == word);
        prop_assume!(!is_position);
        for value in [named, Value::Text(word), Value::Int(number), Value::Bool(flag), Value::Absent] {
            prop_assert_eq!(&model::row_in_force(&value).position, &model_switch::FIRST);
        }
    }
}

/// The ten jobs kept ready are the brief's: eight at their cadence key and the weave at the period of its Int key
/// `dreamer.weave.longest_ms`, all nine on the home machine, taken again, late once then on from now; the
/// resident's per arming at its subject, declared and armed under `dispatch.wake`; each calls `dispatch.wake`; each has its
/// file; the keys they alone read are declared with them and not before.
#[test]
fn the_ten_jobs_kept_ready_fire_at_their_cadence_keys_on_the_home_machine_and_the_residents_is_armed_for_one_resident() {
    let (ready, their_keys) = jobs_when_a_job_names_its_verb();
    assert_eq!(ready.len(), 10);
    for job in &ready {
        assert!(files::of_job(&job.name).is_some_and(|path| files::ALL.iter().any(|(p, _)| *p == path)), "{} has its file", job.name);
        if job.name == jobs::RESIDENT {
            assert_eq!((job.when.clone(), job.arm_by.clone(), job.place.clone()), (When::PerArming, ArmBy::Power(jobs::CALLS), JobPlace::Subject));
            assert_eq!(job.power, Some(jobs::CALLS), "declared under the power its call is judged under, the one it is armed under");
            assert_ne!(job.runs_on, RunsOn::HomeMachine, "it fires on the machine where it was armed");
        } else {
            match &job.when {
                When::Setting(key) if job.name == jobs::WEAVE => {
                    let longest = declaration().keys.into_iter().find(|k| k.name == keys::WEAVE_LONGEST_MS).expect("the weave's longest wait is declared today");
                    assert_eq!((key.clone(), longest.default), (keys::WEAVE_LONGEST_MS, Value::Int(86_400_000)), "the weave's period is its Int key of milliseconds");
                }
                When::Setting(cadence) => assert!(their_keys.iter().any(|k| k.name == *cadence), "{cadence} is declared with its job"),
                other => panic!("{} fires at {other:?}", job.name),
            }
            assert_eq!((job.runs_on, job.may_be_taken_again, job.late.clone()), (RunsOn::HomeMachine, true, Late::Run), "{}", job.name);
        }
        assert!(!job.wakes_stopped_vault, "no job wakes a stopped vault");
        assert_eq!(job.verb_called(), &jobs::CALLS, "{} calls dispatch.wake", job.name);
    }
    assert_eq!(their_keys.len(), 11, "nine cadences and the two digest keys");
    assert!(their_keys.iter().all(|k| k.name != keys::WEAVE_LONGEST_MS), "the weave's longest wait is an Int declared today, not a cadence");
    let declared = declaration();
    assert!(their_keys.iter().all(|k| k.name.is_under(&PACK) && k.set_by.is_normal() && !declared.keys.iter().any(|d| d.name == k.name)), "not declared before G22");
    let mut with_jobs = declaration();
    with_jobs.keys.extend(their_keys);
    with_jobs.jobs = ready.clone();
    with_jobs.grant_asked.powers.insert(jobs::CALLS);
    let refusal = core_pack::validate(&with_jobs).expect_err("today's build refuses the Dreamer's jobs");
    assert_eq!(refusal.word, core_pack::words::JOB_CALL, "{refusal}");
    assert!(refusal.to_string().contains(agent::DREAMER.as_str()), "refused for the agent the pack does not bring (G30): {refusal}");
    // The resident's job alone names no agent of the pack's: the install takes it under dispatch.wake's power, and
    // refuses it armed under any other power (the chief's line: whoever arms it holds the power its call is judged under).
    let resident = ready.iter().find(|j| j.name == jobs::RESIDENT).expect("the resident's job").clone();
    let mut alone = declaration();
    alone.grant_asked.powers.insert(jobs::CALLS);
    alone.keys.extend(jobs_when_a_job_names_its_verb().1);
    alone.jobs = vec![resident.clone()];
    assert_eq!(core_pack::validate(&alone).map_err(|r| r.word), Ok(()), "the resident's job under dispatch.wake installs");
    alone.jobs = vec![resident.armed_under(jobs::RESIDENT)];
    assert_eq!(core_pack::validate(&alone).map_err(|r| r.word), Err(core_pack::words::JOB_CALL), "armed under the job's own name: refused");
    assert_eq!(jobs::CALLS.as_str(), "dispatch.wake");
}

/// The Dreamer kept ready for G30: its definition is the pinned file's text, so the digest an Owner taps is that
/// file's hash; its Grant is the powers of the verbs its files call; the declaration validates with it added.
#[test]
fn the_agent_kept_ready_is_the_pinned_definition_with_the_powers_of_the_verbs_its_files_call() {
    let brought = agent_when_a_bodyless_pack_brings_one();
    let pinned = declaration().files.into_iter().find(|f| f.path == files::DREAMER).expect("the definition is a pinned file");
    assert_eq!((brought.name.clone(), brought.digest()), (agent::DREAMER, pinned.hash));
    assert_eq!(brought.grant.powers, agent::CALLS.iter().map(|(_, power, _)| Name::new(power)).collect::<BTreeSet<_>>());
    let mut with_the_agent = declaration();
    with_the_agent.agents = vec![brought];
    assert_eq!(core_pack::validate(&with_the_agent), Ok(()));
}

/// The dotted names a text gives in backticks: `a.b`, `a.b.c` in lower case, digits and underscores; a file's name
/// (an old file a case cites) is none.
fn dotted_names(text: &str) -> Vec<&str> {
    let spans = text.split('`').skip(1).step_by(2);
    let a_file = |span: &str| span.ends_with(".rs") || span.ends_with(".md");
    spans.filter(|span| span.contains('.') && !span.starts_with('.') && !span.ends_with('.') && !a_file(span) && span.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')).collect()
}

/// The verbs a file lists under its heading `## Verbs`: the ones its steps call.
fn verbs_it_calls(text: &str) -> Vec<&str> {
    text.split_once("\n## Verbs\n").map(|(_, list)| dotted_names(list)).unwrap_or_default()
}

/// A text with every run of white space as one space: a sentence reads the same wherever its lines break.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The steps, cases and rules of a file, each as one line: a new one starts at a numbered line, at a heading and
/// after an empty line. The sections `## Verbs` and `## Waits` are left out: they list and call nothing.
fn items(text: &str) -> Vec<String> {
    let mut items: Vec<String> = vec![String::new()];
    let mut listed = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            listed = trimmed == "## Verbs" || trimmed == "## Waits";
        }
        let numbered = trimmed.split_once(". ").is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if trimmed.is_empty() || trimmed.starts_with('#') || numbered {
            items.push(String::new());
        }
        if !listed {
            let item = items.last_mut().expect("one at least");
            item.push(' ');
            item.push_str(trimmed);
        }
    }
    items.into_iter().map(|item| one_line(&item)).filter(|item| !item.is_empty()).collect()
}

/// The files the Dreamer follows, each with its text: every pinned file but the extraction prompt, which is the
/// question put to the model and no file of steps (its own test holds that it names no verb).
fn texts() -> Vec<(&'static str, &'static str)> {
    files::ALL.iter().filter(|(path, _)| *path != files::EXTRACTION_PROMPT).map(|(path, bytes)| (*path, std::str::from_utf8(bytes).expect("UTF-8"))).collect()
}

/// The keys and the kind of the care pack that the profile recipe reads.
// NAMES[companion-care]: copied from its published names.
const CARE_NAMES: [&str; 7] = ["care.profile", "care.profile.on", "care.profile.every", "care.profile.dense_at", "care.profile.size.compact", "care.profile.size.text", "care.profile.size.narrative"];

/// The sentence 6.9, its text half: "no recipe calls delete or erase" and "the stewardship recipe only drafts". Every
/// verb a file of the pack names is one the Dreamer may call (`agent::CALLS`) or one it names as the act of a
/// suggestion and never calls (`agent::NAMED_NEVER_CALLED`); no verb it may call, and no power of its Grant, deletes,
/// erases, redacts, sends or installs; a file's own list of the verbs it calls holds none of the named-only acts; and
/// the stewardship recipe names the send as a suggestion's act and lists no send among its calls.
#[test]
fn no_recipe_calls_delete_or_erase_and_the_stewardship_recipe_only_drafts() {
    let may_call: BTreeSet<&str> = agent::CALLS.iter().map(|(verb, _, _)| *verb).collect();
    let named_only: BTreeSet<&str> = agent::NAMED_NEVER_CALLED.into_iter().collect();
    let losing = |name: &str| ["delete", "erase", "redact", "send", "install"].iter().any(|word| name.contains(word));
    assert!(agent::CALLS.iter().all(|(verb, power, _)| !losing(verb) && !losing(power)), "the Dreamer's Grant holds no power to delete, erase, send or install");
    assert!(named_only.iter().all(|verb| !may_call.contains(verb) && !agent::powers().contains(&Name::parse(verb).expect("a name"))), "a named-only verb is none of the Dreamer's calls");
    // The scan sees verbs where the files give them: asserted first, so that the checks below are not blind.
    let cleanup = texts().into_iter().find(|(path, _)| *path == files::CLEANUP).expect("the cleanup program").1;
    assert!(dotted_names(cleanup).contains(&"memory.archive") && verbs_it_calls(cleanup).contains(&"memory.archive"), "the cleanup archives");
    for (path, text) in texts() {
        if path != files::DREAMER {
            assert!(!verbs_it_calls(text).is_empty(), "{path} lists the verbs it calls");
        }
        for name in dotted_names(text).into_iter().filter(|name| !name.starts_with("dreamer.") && !name.starts_with("care.")) {
            assert!(may_call.contains(name) || named_only.contains(name), "{path} names `{name}`, which the Dreamer may neither call nor name as a suggestion's act");
        }
        for verb in verbs_it_calls(text) {
            assert!(may_call.contains(verb) && !losing(verb), "{path} lists `{verb}` among its calls");
        }
        // A verb a step names is on the file's own list: no step calls what its list does not own.
        if path != files::DREAMER {
            for verb in dotted_names(text).into_iter().filter(|name| may_call.contains(name)) {
                assert!(verbs_it_calls(text).contains(&verb), "{path} names `{verb}` in a step and not in its list");
            }
        }
    }
    let stewardship = texts().into_iter().find(|(path, _)| *path == files::STEWARDSHIP).expect("the stewardship recipe").1;
    assert!(dotted_names(stewardship).contains(&"channels.send"), "it names the send as the act a yes would start");
    assert!(dotted_names(stewardship).contains(&"dreamer.suggestion"), "and writes the draft as a suggestion");
    assert!(!verbs_it_calls(stewardship).iter().any(|verb| verb.starts_with("channels.")), "it calls no verb of the channels");
    // Every call of the list is used by a file, so the Grant asks for no power that no step needs.
    for (verb, _, _) in agent::CALLS {
        assert!(texts().iter().any(|(_, text)| dotted_names(text).contains(&verb)), "`{verb}` is called by no file");
    }
}

/// The lead's rule of 5 Dec: a step that calls or reads what no verb serves is marked, and its job ships switched off.
/// A file has a section "Waits" exactly when its job is in `jobs::WAIT_FOR_A_VERB`; the job of the suggestions waits
/// for nothing, and every job has its line or its freedom said.
#[test]
fn a_job_whose_file_waits_for_a_verb_is_listed_to_ship_switched_off_and_no_other() {
    let (ready, _) = jobs_when_a_job_names_its_verb();
    let waiting: BTreeSet<Name> = jobs::WAIT_FOR_A_VERB.iter().map(|(job, _)| job.clone()).collect();
    assert_eq!(waiting.len(), jobs::WAIT_FOR_A_VERB.len(), "each job once");
    assert!(jobs::WAIT_FOR_A_VERB.iter().all(|(_, why)| !why.trim().is_empty()), "each with what it waits for");
    for job in &ready {
        let path = files::of_job(&job.name).expect("every job has its file");
        let text = texts().into_iter().find(|(p, _)| *p == path).expect("the file is pinned").1;
        assert_eq!(text.contains("\n## Waits\n"), waiting.contains(&job.name), "{path}: a section Waits exactly when {} ships switched off", job.name);
    }
    assert!(!waiting.contains(&jobs::SUGGEST) && waiting.len() == ready.len() - 1, "the suggestions' job alone waits for no verb but the wake");
}

/// Every name under the pack's own that a file gives is a name the pack declares (a key declared now or with its job,
/// a kind, a predicate, a value of a key, a job, a position, the agent), and every name of the care pack is one that
/// pack publishes: a text cannot send the Dreamer to a key or a kind that does not exist.
#[test]
fn every_name_of_the_packs_own_that_a_file_gives_is_declared() {
    let d = declaration();
    let (ready, their_keys) = jobs_when_a_job_names_its_verb();
    let mut declared: BTreeSet<String> = d.keys.iter().chain(&their_keys).map(|k| k.name.to_string()).collect();
    declared.extend(d.kinds.iter().map(|k| k.name.to_string()));
    declared.extend(ready.iter().map(|j| j.name.to_string()));
    let values = [line_when_empty::WAIT, line_when_empty::OWN_MACHINE, cleanup_modes::ACT_AND_REPORT, cleanup_modes::LIST_FIRST, resident_dreaming::OWN_MODEL, resident_dreaming::DREAMERS_MODEL, resident_dreaming::OFF, agent::DREAMER];
    declared.extend(values.iter().chain(&findings::ALL).chain(&model_switch::POSITIONS).map(|n| n.to_string()));
    assert!(declared.contains(keys::WAKE_WRAP_AFTER_MS.as_str()) && declared.contains(cadence_keys::NIGHT_EVERY.as_str()));
    let mut read_by_a_file: BTreeSet<&str> = BTreeSet::new();
    for (path, text) in texts() {
        for name in dotted_names(text) {
            if name.starts_with("dreamer.") {
                assert!(declared.contains(name), "{path} names `{name}`, which the pack does not declare");
                read_by_a_file.insert(name);
            } else if name.starts_with("care.") {
                assert!(CARE_NAMES.contains(&name), "{path} names `{name}`, which the care pack does not publish");
            }
        }
    }
    // Declare nothing that nothing reads: every key declared today is read by a file, or by the pass's body.
    for key in d.keys.iter().filter(|k| ![keys::PASS_ROWS_MAX, keys::PASS_BYTES_MAX].contains(&k.name)) {
        assert!(read_by_a_file.contains(key.name.as_str()), "{} is declared and no file reads it", key.name);
    }
}

/// The bound of the self-wake chain (the old admission's pacing): every step, case and rule of a file that names
/// `dispatch.wake` either holds the THREE conditions of a wake of the Dreamer's own beside it (this wake settled at
/// least one span, no craft call of it was refused, it did not stop at its wrap time) and says that otherwise no wake
/// is called, or is the one case that wakes ANOTHER agent, which says "never yourself" and that one cause is one wake.
/// The definition says the same of every wake, and that a wake which settled nothing asks for no next one.
#[test]
fn no_step_names_dispatch_wake_without_the_three_conditions_beside_it_or_the_once_of_another_agents_wake() {
    const THREE: [&str; 3] = ["this wake settled at least one span", "no craft call of this wake was refused", "did not stop at its wrap time"];
    let mut own = 0;
    let mut anothers = Vec::new();
    for (path, text) in texts() {
        for item in items(text).into_iter().filter(|item| item.contains("`dispatch.wake`")) {
            if item.contains("wake that agent") {
                assert!(item.contains("never yourself") && item.contains("One cause is one wake"), "{path}: a wake of another agent says its bound: {item}");
                anothers.push(path);
            } else {
                assert!(THREE.iter().all(|condition| item.contains(condition)) && item.contains("ONLY when all three hold"), "{path} names `dispatch.wake` without the three conditions beside it: {item}");
                assert!(item.contains("call no wake"), "{path}: in every other case no wake is called: {item}");
                own += 1;
            }
        }
    }
    assert_eq!((own, anothers), (3, vec![files::STEWARDSHIP]), "the definition's rule 3, the continuous wake and the night; stewardship alone wakes another agent");
    // The scan is not blind: it sees the verb where a file's list gives it, and leaves the lists out.
    let continuous = texts().into_iter().find(|(path, _)| *path == files::CONTINUOUS).expect("the continuous recipe").1;
    assert!(verbs_it_calls(continuous).contains(&"dispatch.wake") && items(continuous).iter().filter(|item| item.contains("`dispatch.wake`")).count() == 1);
    let definition = one_line(texts().into_iter().find(|(path, _)| *path == files::DREAMER).expect("the definition").1);
    assert!(definition.contains("the work is left to the cadence key, and the note says what is left") && definition.contains("A wake that settled nothing never asks for the next one."));
}

/// The Grant's `tasks.finish` is kept for ONE named step: the definition's rule that finishes a task GIVEN TO THE
/// DREAMER. No recipe and no program names the verb, and the same rule says that a person's task is never finished:
/// what would end it is a draft that waits for the owner.
#[test]
fn tasks_finish_is_named_only_by_the_rule_that_finishes_a_task_given_to_the_dreamer() {
    for (path, text) in texts() {
        let naming: Vec<String> = items(text).into_iter().filter(|item| item.contains("`tasks.finish`")).collect();
        if path == files::DREAMER {
            assert_eq!(naming.len(), 1, "one rule of the definition finishes a task");
            assert!(naming[0].contains("This is the only task you finish: one given to YOU.") && naming[0].contains("A task of a person's you never finish"), "{}", naming[0]);
            let (_, own_task) = text.split_once("\n## A task given to you\n").expect("the section of a task given to the Dreamer");
            assert!(own_task.split("\n## ").next().is_some_and(|section| section.contains("`tasks.finish`")), "and it stands in that section");
        } else {
            assert!(naming.is_empty() && !dotted_names(text).contains(&"tasks.finish"), "{path} finishes no task");
        }
    }
    assert!(!agent::CALLS.iter().any(|(verb, _, _)| ["tasks.cancel", "tasks.answer", "tasks.fail", "tasks.redo"].contains(verb)), "no other verb that ends a task is in the Grant");
}

/// The core reads an unreadable row of a key as the key's declared `strictest` (its promise, not proved again here):
/// this test reads the declared values. For the two keys whose default acts, `strictest` is the careful
/// value (list first and archive nothing; no dream and no paid call), and the defaults stay today's. The definition
/// reads a value that names none of the key's values the same way.
#[test]
fn the_strictest_of_the_cleanup_mode_is_list_first_and_of_a_residents_dreaming_is_off_and_the_defaults_stay() {
    let d = declaration();
    let key = |name: &Name| d.keys.iter().find(|k| k.name == *name).expect("declared");
    let (cleanup, dreaming) = (key(&keys::CLEANUP_MODE), key(&keys::RESIDENT_DREAMING));
    assert_eq!((&cleanup.default, &cleanup.strictest), (&Value::Name(cleanup_modes::ACT_AND_REPORT), &Value::Name(cleanup_modes::LIST_FIRST)));
    assert_eq!((&dreaming.default, &dreaming.strictest), (&Value::Name(resident_dreaming::DREAMERS_MODEL), &Value::Name(resident_dreaming::OFF)));
    // No other key of a name reads an unreadable row as a value that acts or pays: the empty line waits.
    assert_eq!(key(&keys::LINE_WHEN_EMPTY).strictest, Value::Name(line_when_empty::WAIT));
    assert_eq!(key(&keys::SUGGEST_ON).strictest, Value::Bool(false));
    let definition = one_line(texts().into_iter().find(|(path, _)| *path == files::DREAMER).expect("the definition").1);
    assert!(definition.contains("`dreamer.cleanup.mode` as `dreamer.cleanup.list_first`") && definition.contains("`dreamer.resident.dreaming` as `dreamer.resident.off`"), "the definition reads an unknown value of the two keys as the careful one");
    let text_of = |file: &str| one_line(texts().into_iter().find(|(path, _)| *path == file).expect("a pinned file").1);
    assert!(text_of(files::CLEANUP).contains("Any other value reads as `dreamer.cleanup.list_first`") && text_of(files::RESIDENT).contains("Any other value reads as `dreamer.resident.off`"), "and so do the two files that read the keys");
}

/// The weave's longest wait is the brief's name and type: an Int of milliseconds, a day by default, read by the
/// weave's recipe; it is no cadence map.
#[test]
fn the_weaves_longest_wait_is_an_int_of_milliseconds_that_the_weaves_recipe_reads() {
    let d = declaration();
    let longest = d.keys.iter().find(|k| k.name == keys::WEAVE_LONGEST_MS).expect("declared today");
    assert_eq!((longest.name.as_str(), &longest.default, &longest.strictest), ("dreamer.weave.longest_ms", &Value::Int(86_400_000), &Value::Int(86_400_000)));
    let weave = texts().into_iter().find(|(path, _)| *path == files::WEAVE).expect("the weave's recipe").1;
    assert!(dotted_names(weave).contains(&"dreamer.weave.longest_ms"));
}

/// The follow-up's floor is said in the key's own unit: below 1000 ms reads as the default.
#[test]
fn the_stewardship_recipe_reads_a_follow_up_interval_below_1000_ms_as_the_default() {
    let stewardship = one_line(texts().into_iter().find(|(path, _)| *path == files::STEWARDSHIP).expect("the stewardship recipe").1);
    assert!(stewardship.contains("An interval below 1000 ms reads as the key's default") && !stewardship.contains("at least one second"));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.5.0 a05a1ace9f7a2f9f3215412767e9d3279a3161a4aa01c001373ba27ee26eea9e");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
