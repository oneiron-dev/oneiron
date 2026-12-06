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

/// The lead's line: an armed job whose verb only the core calls is refused at the install, not at its firing.
#[test]
fn a_job_whose_entry_only_the_core_calls_is_refused_at_the_install() {
    let mut d = notes_with_code();
    d.effects.push(EffectDecl { name: n("notes.keep"), guarded: false });
    let mut entry = VerbDecl::write(WATCH, n("notes.query"), n("notes.list"), core_decls::checkin::classes::REVERSIBLE_WORK, Undo::Unstated, &[n("notes.keep")]);
    entry.callers = Callers::CoreOnly;
    d.verbs.push(entry);
    d.jobs = vec![JobDecl::new(WATCH, When::PerArming)];
    refused_with(validate(&d), words::JOB_CALL);
}

/// Need G22, "a firing acts with no more than its armer could": a call a person arms is declared under the power it is
/// armed under, so the firing (which refuses a declared power that is not its target's own) never runs it under a
/// stronger one; a target of the pack's own is checked here against its power.
#[test]
fn a_call_a_person_arms_is_declared_under_its_arming_power() {
    let armed = |job: JobDecl| validate(&bodyless_with(job)).map_err(|r| r.word);
    assert_eq!(armed(declared(vec![]).under_power(WAKE).armed_under(WAKE)), Ok(()), "armed under the power it declares");
    assert_eq!(armed(declared(vec![]).armed_under(n("memory.write"))), Err(words::JOB_CALL), "no declared power: the target's is not known here");
    assert_eq!(armed(declared(vec![]).under_power(WAKE).armed_under(n("memory.write"))), Err(words::JOB_CALL), "armed under another power");
    let mut d = notes_with_code();
    d.effects.push(EffectDecl { name: n("notes.keep"), guarded: false });
    d.verbs.push(VerbDecl::write(n("notes.ping"), n("notes.query"), n("notes.list"), core_decls::checkin::classes::REVERSIBLE_WORK, Undo::Unstated, &[n("notes.keep")]));
    d.jobs = vec![JobDecl::new(WATCH, When::PerArming).under_power(WAKE).armed_under(WAKE).calls(n("notes.ping"), vec![])];
    refused_with(validate(&d), words::JOB_CALL);
}
