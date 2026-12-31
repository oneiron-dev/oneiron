//! Need G22, Pack's half: a pack with no body declares jobs that name the call they make, and only those; what a
//! job's call names is the pack's own, and it calls no entry only the core calls.

use super::*;
use core_decls::schedule::{ArgSource, JobDecl};
use core_pack_api::AgentBrought;

const WATCH: Name = Name::new("notes.watch");
const WAKE: Name = Name::new("dispatch.wake");
const ON: Name = Name::new("notes.watch.on");
const MODEL: Name = Name::new("notes.model");

fn bodyless_with(job: JobDecl) -> Declaration {
    let mut d = notes();
    d.keys.push(KeyDecl::new(ON, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter));
    d.keys.push(KeyDecl::new(MODEL, Value::Name(Name::new("notes.small")), Value::Name(Name::new("notes.small")), CompareRule::NotComparable));
    d.keys.push(KeyDecl::new(Name::new("notes.cap"), Value::Int(5), Value::Int(9), CompareRule::LargerIsStricter).risky());
    d.files.push(FileDecl::of("recipes/watch.md", b"watch the market"));
    d.agents.push(AgentBrought { name: Name::new("notes.watcher"), label: "The watcher".into(), definition: "watches".into(), grant: Default::default() });
    d.jobs = vec![job];
    d
}

fn declared(args: Vec<ArgSource>) -> JobDecl {
    JobDecl::new(WATCH, When::PerArming).calls(WAKE, args).switched_by(ON)
}

#[test]
fn a_pack_with_no_body_declares_a_job_that_names_its_call_and_its_sources_are_its_own() {
    let own = vec![ArgSource::Agent(Name::new("notes.watcher")), ArgSource::Literal(vec![0]), ArgSource::FilePin("recipes/watch.md".into()), ArgSource::Setting(MODEL), ArgSource::Subject, ArgSource::Place];
    assert_eq!(validate(&bodyless_with(declared(own))), Ok(()));
    // A job with no declared call is a body's entry: with no body nothing runs it.
    refused_with(validate(&bodyless_with(JobDecl::new(WATCH, When::PerArming))), words::NOTHING_RUNS_IT);
    for (why, job) in [
        ("a file it does not declare", declared(vec![ArgSource::FilePin("recipes/other.md".into())])),
        ("a key it does not declare", declared(vec![ArgSource::Setting(Name::new("mail.secret"))])),
        ("a risky key", declared(vec![ArgSource::Setting(Name::new("notes.cap"))])),
        ("an agent it does not bring", declared(vec![ArgSource::Agent(Name::new("notes.stranger"))])),
        ("a switch that is not a Bool key", JobDecl::new(WATCH, When::PerArming).calls(WAKE, vec![]).switched_by(MODEL)),
        ("a verb of its own it does not declare", JobDecl::new(WATCH, When::PerArming).calls(Name::new("notes.nothing"), vec![])),
        ("its own name", JobDecl::new(WATCH, When::PerArming).calls(WATCH, vec![])),
    ] {
        assert_eq!(validate(&bodyless_with(job)).map_err(|r| r.word), Err(words::JOB_CALL), "{why}");
    }
}

mod tests_job_call {
    use super::*;

    const RECIPE: Name = Name::new("notes.recipe");
    const FILE: &str = "recipes/watch.md";

    #[test]
    fn job_agent_b1_a_bodyless_job_may_name_its_work_file_and_normal_int_keys() {
        const WRAP: Name = Name::new("notes.wrap_ms");
        const SHARE: Name = Name::new("notes.share");
        let mut pack = bodyless_with(declared(vec![
            ArgSource::Agent(Name::new("notes.watcher")),
            ArgSource::FiringRow,
            ArgSource::FilePinRow { table: RECIPE, path: FILE.into() },
            ArgSource::FiringMomentPlusSetting(WRAP),
            ArgSource::SettingU32(SHARE),
        ]));
        for key in [WRAP, SHARE] {
            let rule = CompareRule::SmallerIsStricter;
            pack.keys.push(KeyDecl::new(key, Value::Int(5), Value::Int(0), rule));
        }
        assert_eq!(validate(&pack), Ok(()));
    }

    #[test]
    fn job_agent_b1_file_rows_require_a_declared_file_and_an_own_table() {
        for (table, path) in [
            (RECIPE, "recipes/other.md"),
            (Name::new("mail.recipe"), FILE),
            (Name::new("run.work"), FILE),
        ] {
            let arg = ArgSource::FilePinRow { table, path: path.into() };
            refused_with(validate(&bodyless_with(declared(vec![arg]))), words::JOB_CALL);
        }
    }

    #[test]
    fn job_agent_b1_wrap_and_share_refuse_foreign_risky_and_non_int_keys() {
        for key in [Name::new("mail.share"), Name::new("notes.cap"), MODEL] {
            for arg in [
                ArgSource::FiringMomentPlusSetting(key.clone()),
                ArgSource::SettingU32(key),
            ] {
                refused_with(validate(&bodyless_with(declared(vec![arg]))), words::JOB_CALL);
            }
        }
    }
}
