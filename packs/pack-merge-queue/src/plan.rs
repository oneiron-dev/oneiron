// PORTED FROM crates/oneiron/src/merge_queue/plan.rs @ fc850abbb26
//! The plan of checks of a repository: a checked-in file read from the BASE commit, never from the tree it checks,
//! so a change cannot edit its own checks.
//! Rules over values: no row, no view, no clock and no Setting inside.

use crate::check_inputs::CheckCommand;
use crate::contract_oracle::ContractSpec;
use crate::forms::CheckPhase;
use core_pack_api::base::fingerprint::file_hash;
use std::collections::BTreeMap;

/// The path of the plan in a repository's tree, as the old records name it.
pub const PLAN_PATH: &str = ".oneiron/checks.json";
/// The one schema version a plan may name.
pub const PLAN_SCHEMA: u8 = 1;

/// A repository's declared checks: the ordered fast and slow commands, and the shared contract-output commands
/// both phases also run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckPlan {
    pub schema_version: u8,
    pub fast: Vec<CheckCommand>,
    pub slow: Vec<CheckCommand>,
    /// Contract name to the command whose output is that contract's observation: exactly `contracts.outputs`.
    pub contract_outputs: BTreeMap<String, CheckCommand>,
    pub contracts: ContractSpec,
}

/// Decodes plan bytes (JSON; an unknown field is refused). A plan that does not decode is a configuration need
/// (`CheckOutcome::CouldNotRun`), never a red verdict. The error names the line and the column.
pub fn decode(bytes: &[u8]) -> Result<CheckPlan, String> {
    let file: PlanFile = serde_json::from_slice(bytes)
        .map_err(|error| format!("{PLAN_PATH} is not a check plan: line {} column {}", error.line(), error.column()))?;
    let contracts = ContractSpec {
        rust_crates: file.contracts.rust_crates,
        js_modules: file.contracts.js_modules,
        schemas: file.contracts.schemas,
        outputs: file.contracts.outputs,
    };
    Ok(CheckPlan {
        schema_version: file.schema_version,
        fast: file.fast.into_iter().map(CommandFile::into_command).collect(),
        slow: file.slow.into_iter().map(CommandFile::into_command).collect(),
        contract_outputs: file.contract_outputs.into_iter().map(|(name, command)| (name, command.into_command())).collect(),
        contracts,
    })
}

/// The plan file as the old records spell it; every level refuses an unknown field.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanFile {
    schema_version: u8,
    fast: Vec<CommandFile>,
    slow: Vec<CommandFile>,
    #[serde(default)]
    contract_outputs: BTreeMap<String, CommandFile>,
    #[serde(default)]
    contracts: ContractsFile,
}

/// The old command form (`CodeBuildSpec`). `class` is read and not kept: the limits of a guest are the fence's and
/// the class of a cached step is the build cache's; a change of it still changes the frozen plan's digest, which
/// every check's inputs carry.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandFile {
    argv: Vec<String>,
    env_allowlist: BTreeMap<String, String>,
    platform: BTreeMap<String, String>,
    declared_outputs: Vec<String>,
    secret_taint_refs: Vec<SecretFile>,
    #[serde(rename = "class")]
    _class: ClassFile,
}

impl CommandFile {
    fn into_command(self) -> CheckCommand {
        let secrets = self.secret_taint_refs.into_iter().map(|secret| secret.secret_ref).collect();
        CheckCommand { argv: self.argv, env: self.env_allowlist, platform: self.platform, declared_outputs: self.declared_outputs, secrets }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SecretFile {
    secret_ref: String,
    #[serde(rename = "rotation_generation")]
    _rotation_generation: u32,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum ClassFile {
    Build,
    Verify,
}

/// The old `ContractSpec` form: inside `contracts`, every field is named.
#[derive(Default, serde::Deserialize)]
struct ContractsFile {
    rust_crates: BTreeMap<String, String>,
    js_modules: BTreeMap<String, String>,
    schemas: BTreeMap<String, String>,
    outputs: std::collections::BTreeSet<String>,
}

/// The plan's shape rules, the first broken one as a configuration reason: schema 1; a nonempty fast and slow
/// list (an empty list is a configuration need, never an implicit pass); a command for all and only the declared
/// contract outputs; a program in every argv; no NUL in an argv or environment entry, no empty name and no `=` in
/// a name; every declared output a safe relative path, none under git administration; no secret named.
pub fn validate(plan: &CheckPlan) -> Result<(), String> {
    if plan.schema_version != PLAN_SCHEMA {
        return Err(format!("{PLAN_PATH} schema_version must be {PLAN_SCHEMA}"));
    }
    if plan.fast.is_empty() {
        return Err(format!("{PLAN_PATH} declares no fast command"));
    }
    if plan.slow.is_empty() {
        return Err(format!("{PLAN_PATH} declares no slow command"));
    }
    if !plan.contract_outputs.keys().eq(plan.contracts.outputs.iter()) {
        return Err(format!("{PLAN_PATH} contract_outputs must name all and only contracts.outputs"));
    }
    plan.fast.iter().chain(&plan.slow).chain(plan.contract_outputs.values()).try_for_each(validate_command)
}

/// One command's rules, in the old order: a program; an argv and environment the checker can pass; safe declared
/// outputs, none under git administration; no secret.
fn validate_command(command: &CheckCommand) -> Result<(), String> {
    if command.argv.first().is_none_or(String::is_empty) {
        return Err(format!("{PLAN_PATH} has a command with no program"));
    }
    let nul = command.argv.iter().chain(command.env.keys()).chain(command.env.values()).any(|text| text.contains('\0'));
    if nul || command.env.keys().any(|name| name.is_empty() || name.contains('=')) {
        return Err(format!("{PLAN_PATH} has an argv or environment entry the checker cannot pass"));
    }
    for output in &command.declared_outputs {
        if !safe_output_path(output) {
            return Err(format!("{PLAN_PATH} declares an unsafe output path {output:?}"));
        }
        if output.split('/').any(|part| part.eq_ignore_ascii_case(".git")) {
            return Err(format!("{PLAN_PATH} declares an output under git administration"));
        }
    }
    // The checker injects no secret: a plan that names one needs a door this checker does not have.
    if !command.secrets.is_empty() {
        return Err(format!("{PLAN_PATH} names a secret; the queue checker injects none"));
    }
    Ok(())
}

/// The old declared-output rule (`build_cache::DeclaredOutputPath::parse`): no NUL and no backslash, no `:` in the
/// first part (no drive or scheme), and no empty, `.` or `..` part (so no absolute path and no way up).
fn safe_output_path(path: &str) -> bool {
    !path.contains(['\0', '\\'])
        && !path.split('/').next().is_some_and(|first| first.contains(':'))
        && !path.split('/').any(|part| matches!(part, "" | "." | ".."))
}

/// The ordered commands of one phase.
pub fn phase(plan: &CheckPlan, phase: CheckPhase) -> &[CheckCommand] {
    match phase {
        CheckPhase::Fast => &plan.fast,
        CheckPhase::Slow => &plan.slow,
    }
}

/// The plan as it was frozen: the exact bytes read from the base commit, and their digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrozenPlan {
    pub bytes: Vec<u8>,
    pub digest: [u8; 32],
}

/// Freezes exact plan bytes (the digest is the core's `fingerprint::file_hash`).
pub fn freeze(bytes: Vec<u8>) -> FrozenPlan {
    let digest = file_hash(&bytes);
    FrozenPlan { bytes, digest }
}

/// The frozen plan, decoded and validated, after its bytes are checked against the frozen digest.
pub fn thaw(frozen: &FrozenPlan) -> Result<CheckPlan, String> {
    if file_hash(&frozen.bytes) != frozen.digest {
        return Err("the frozen check plan no longer matches its digest".to_owned());
    }
    let plan = decode(&frozen.bytes)?;
    validate(&plan)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(program: &str) -> CheckCommand {
        CheckCommand { argv: vec![program.to_owned()], env: BTreeMap::new(), platform: BTreeMap::new(), declared_outputs: Vec::new(), secrets: Vec::new() }
    }

    fn plan() -> CheckPlan {
        let mut contracts = ContractSpec::default();
        contracts.outputs.insert("api".to_owned());
        CheckPlan {
            schema_version: PLAN_SCHEMA,
            fast: vec![command("fast")],
            slow: vec![command("slow")],
            contract_outputs: BTreeMap::from([("api".to_owned(), command("print-api"))]),
            contracts,
        }
    }

    fn refused(change: impl FnOnce(&mut CheckPlan)) -> String {
        let mut plan = plan();
        change(&mut plan);
        validate(&plan).expect_err("the plan breaks a rule")
    }

    /// FIX 6868: the plan's shape rules refuse in the old order, each as a configuration reason, never a red; an
    /// empty list is a need, never an implicit pass.
    #[test]
    fn the_plan_rules_refuse_in_the_old_order() {
        assert_eq!(validate(&plan()), Ok(()));
        assert!(refused(|p| p.schema_version = 2).contains("schema_version must be 1"));
        assert!(refused(|p| {
            p.schema_version = 2;
            p.fast.clear();
        })
        .contains("schema_version"));
        assert!(refused(|p| p.fast.clear()).contains("no fast command"));
        assert!(refused(|p| p.slow.clear()).contains("no slow command"));
        assert!(refused(|p| {
            p.fast.clear();
            p.slow.clear();
        })
        .contains("no fast command"));
        assert!(refused(|p| {
            p.contract_outputs.clear();
        })
        .contains("all and only"));
        assert!(refused(|p| {
            p.contract_outputs.insert("extra".to_owned(), command("x"));
        })
        .contains("all and only"));
    }

    /// Every command of the fast, slow and contract-output lists: a program; no NUL, no empty name and no `=` in a
    /// name; every declared output a safe relative path, none under `.git` in any letter case; no secret named.
    #[test]
    fn a_command_the_checker_cannot_pass_refuses_the_plan() {
        let with = |change: fn(&mut CheckCommand)| {
            let mut bad = command("tool");
            change(&mut bad);
            for place in 0..3 {
                let mut plan = plan();
                match place {
                    0 => plan.fast.push(bad.clone()),
                    1 => plan.slow.push(bad.clone()),
                    _ => {
                        plan.contract_outputs.insert("api".to_owned(), bad.clone());
                    }
                }
                assert!(validate(&plan).is_err(), "refused in list {place}: {bad:?}");
            }
        };
        with(|c| c.argv.clear());
        with(|c| c.argv[0].clear());
        with(|c| c.argv.push("a\0b".to_owned()));
        with(|c| drop(c.env.insert("NAME".to_owned(), "v\0".to_owned())));
        with(|c| drop(c.env.insert(String::new(), "v".to_owned())));
        with(|c| drop(c.env.insert("A=B".to_owned(), "v".to_owned())));
        for path in ["/abs", "a//b", "./a", "a/../b", "..", "a\\b", "c:/x", "x:y/z", "a\0", "out/"] {
            let mut plan = plan();
            plan.fast[0].declared_outputs.push(path.to_owned());
            assert!(validate(&plan).expect_err(path).contains("unsafe output path"), "{path}");
        }
        for path in [".git/x", "out/.GIT/hooks", "a/.Git"] {
            let mut plan = plan();
            plan.slow[0].declared_outputs.push(path.to_owned());
            assert!(validate(&plan).expect_err(path).contains("git administration"), "{path}");
        }
        let mut plan = plan();
        plan.fast[0].declared_outputs = vec!["target/out.txt".to_owned(), "z/x:y".to_owned(), ".gitignore".to_owned()];
        assert_eq!(validate(&plan), Ok(()));
        plan.fast[0].secrets.push("stand-in-secret".to_owned());
        assert!(validate(&plan).expect_err("a secret").contains("names a secret"));
    }

    #[test]
    fn a_phase_is_its_own_ordered_list() {
        let plan = plan();
        assert_eq!(phase(&plan, CheckPhase::Fast), &plan.fast[..]);
        assert_eq!(phase(&plan, CheckPhase::Slow), &plan.slow[..]);
    }

    /// FIX 6868: the plan is decoded from the frozen bytes only; bytes that no longer match their digest refuse
    /// before any decoding.
    #[test]
    fn frozen_bytes_that_no_longer_match_their_digest_refuse() {
        let frozen = freeze(b"{}".to_vec());
        assert_eq!(frozen.digest, core_pack_api::base::fingerprint::file_hash(b"{}"));
        let mut changed = frozen.clone();
        changed.bytes.push(b' ');
        assert_eq!(thaw(&changed), Err("the frozen check plan no longer matches its digest".to_owned()));
        assert!(thaw(&frozen).expect_err("no lists").contains("is not a check plan: line 1 column 2"));
    }

    const COMMAND: &str = r#"{"argv":["cargo","test"],"env_allowlist":{"CI":"1"},"platform":{"rust":"1.90"},"declared_outputs":["out/report.txt"],"secret_taint_refs":[],"class":"verify"}"#;

    /// FIX 6868: the plan is decoded from the frozen bytes in the old file form, unknown fields refused at every
    /// level, then validated; a plan that does not decode or validate is a configuration need.
    #[test]
    fn a_frozen_plan_in_the_old_form_thaws_and_an_unknown_field_refuses() {
        let text = format!(r#"{{"schema_version":1,"fast":[{COMMAND}],"slow":[{COMMAND}],"contract_outputs":{{"api":{COMMAND}}},"contracts":{{"rust_crates":{{}},"js_modules":{{}},"schemas":{{}},"outputs":["api"]}}}}"#);
        let plan = thaw(&freeze(text.clone().into_bytes())).expect("the old form thaws");
        assert_eq!(plan.fast[0].argv, vec!["cargo", "test"]);
        assert_eq!(plan.fast[0].env, BTreeMap::from([("CI".to_owned(), "1".to_owned())]));
        assert_eq!(plan.slow[0].declared_outputs, vec!["out/report.txt"]);
        assert_eq!(phase(&plan, CheckPhase::Slow).len(), 1);
        for (from, to) in [
            (r#""schema_version":1"#, r#""schema_version":1,"extra":0"#),
            (r#""class":"verify""#, r#""class":"verify","shell":"sh""#),
            (r#""class":"verify""#, r#""class":"deploy""#),
            (r#""secret_taint_refs":[]"#, r#""secret_taint_refs":[{"secret_ref":"s","rotation_generation":1,"x":1}]"#),
        ] {
            let changed = text.replacen(from, to, 1);
            assert_ne!(changed, text);
            assert!(decode(changed.as_bytes()).expect_err(to).contains("is not a check plan"), "{to}");
        }
        let secret = text.replacen(r#""secret_taint_refs":[]"#, r#""secret_taint_refs":[{"secret_ref":"stand-in-secret","rotation_generation":1}]"#, 1);
        assert!(thaw(&freeze(secret.into_bytes())).expect_err("a secret").contains("names a secret"));
        let no_slow = text.replacen(&format!(r#""slow":[{COMMAND}]"#), r#""slow":[]"#, 1);
        assert!(thaw(&freeze(no_slow.into_bytes())).expect_err("no slow").contains("no slow command"));
    }
}
