// PORTED FROM crates/oneiron/src/checkout/env_blueprint/blueprint.rs @ fc850abbb26
// (with crates/oneiron/src/checkout/env_blueprint/mod.rs: the module's contract, its first lines)
//! The blueprint of one repository: how an area is prepared (`init`), kept fresh (`maintenance`) and what a newcomer
//! should know (`knowledge`). It declares and validates only: it runs no step, resolves no secret and reads no
//! knowledge. The one validation pass is the containment check for a blueprint just written AND for one decoded
//! from a row, because the transparent typed texts do not parse when they are decoded.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::blueprint_values::{
    EnvKey, RepoRelativeGlob, RepoRelativePath, SecretName, StepId, ValueCheck, check_env_key,
    check_knowledge_source_id, check_repo_relative_glob, check_repo_relative_path, check_secret_name, check_step_id,
    invalid_value, is_env_key_byte,
};

/// Ceilings in code on what an author chooses (they keep the process alive; they are no policy).
pub const STEPS_CEILING: usize = 1_024;
pub const ARGV_CEILING: usize = 4_096;
pub const ENV_CEILING: usize = 1_024;
pub const KNOWLEDGE_SOURCES_CEILING: usize = 1_024;
pub const KNOWLEDGE_INPUTS_CEILING: usize = 1_024;
pub const TEXT_BYTES_CEILING: usize = 16 * 1024 * 1024;

/// The secret detector the caller hands in: `(location, value)` gives `Some(reason)` for secret-shaped bytes. The
/// location is a fixed label (`step:<id>:argv[1]`) and is the detector's opaque path argument. A refusal carries
/// the label and the reason, never the scanned bytes.
pub type SecretDetector<'a> = &'a dyn Fn(&str, &str) -> Option<String>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnvValue {
    /// Plain configuration. A NUL is refused without echo before the detector sees the rest.
    Literal(String),
    /// The name of a kept secret only; checked against the detector, never resolved here.
    SecretName(SecretName),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub id: StepId,
    /// The whole argv, the program at index 0. Never shell text.
    pub argv: Vec<String>,
    pub cwd: RepoRelativePath,
    pub timeout_secs: u64,
    /// The exact environment: the runner starts from an empty one and sets only these keys; nothing is inherited.
    pub env: BTreeMap<EnvKey, EnvValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KnowledgeInput {
    Path(RepoRelativePath),
    Glob(RepoRelativeGlob),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeSource {
    /// Not empty, no NUL or control byte; checked by grammar before the detector.
    pub id: String,
    pub inputs: Vec<KnowledgeInput>,
    /// A hint for the reader of knowledge where to file it, not an id made here.
    pub corpus_hint: Option<String>,
}

/// One repository's blueprint: the stored form of a `workspace.blueprint` row (the repository is the row's key).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Blueprint {
    #[serde(default)]
    pub init: Vec<Step>,
    #[serde(default)]
    pub maintenance: Vec<Step>,
    #[serde(default)]
    pub knowledge: Vec<KnowledgeSource>,
}

/// What the runner may be handed: the steps only. Knowledge has no field here, so it cannot be run through it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunPlan {
    pub init: Vec<Step>,
    pub maintenance: Vec<Step>,
}

/// Validates, then gives the steps to run. The only projection for a runner.
pub fn run_plan(blueprint: &Blueprint, detect: SecretDetector<'_>) -> BlueprintResult<RunPlan> {
    validate_blueprint(blueprint, detect)?;
    Ok(RunPlan { init: blueprint.init.clone(), maintenance: blueprint.maintenance.clone() })
}

/// The one deterministic validation pass, in the old order: the ceilings, the step ids over both stages, each
/// `init` step, each `maintenance` step, the knowledge.
pub fn validate_blueprint(blueprint: &Blueprint, detect: SecretDetector<'_>) -> BlueprintResult<()> {
    check_ceilings(blueprint)?;
    validate_step_ids(blueprint, detect)?;
    for step in blueprint.init.iter().chain(&blueprint.maintenance) {
        validate_step(step, detect)?;
    }
    validate_knowledge(&blueprint.knowledge, detect)
}

/// One linear pass over every count and every text an author chose.
fn check_ceilings(blueprint: &Blueprint) -> BlueprintResult<()> {
    let over = |what, ceiling| Err(BlueprintError::OverCeiling { what, ceiling });
    if blueprint.init.len() + blueprint.maintenance.len() > STEPS_CEILING {
        return over("steps", STEPS_CEILING);
    }
    if blueprint.knowledge.len() > KNOWLEDGE_SOURCES_CEILING {
        return over("knowledge sources", KNOWLEDGE_SOURCES_CEILING);
    }
    let mut text_bytes = 0usize;
    for step in blueprint.init.iter().chain(&blueprint.maintenance) {
        if step.argv.len() > ARGV_CEILING {
            return over("argv", ARGV_CEILING);
        }
        if step.env.len() > ENV_CEILING {
            return over("env", ENV_CEILING);
        }
        text_bytes += step.id.0.len() + step.cwd.0.len();
        text_bytes += step.argv.iter().map(String::len).sum::<usize>();
        for (key, value) in &step.env {
            text_bytes += key.0.len()
                + match value {
                    EnvValue::Literal(literal) => literal.len(),
                    EnvValue::SecretName(name) => name.0.len(),
                };
        }
    }
    for source in &blueprint.knowledge {
        if source.inputs.len() > KNOWLEDGE_INPUTS_CEILING {
            return over("knowledge inputs", KNOWLEDGE_INPUTS_CEILING);
        }
        text_bytes += source.id.len() + source.corpus_hint.as_ref().map_or(0, String::len);
        for input in &source.inputs {
            text_bytes += knowledge_input_text(input).0.len();
        }
    }
    if text_bytes > TEXT_BYTES_CEILING {
        return over("text bytes", TEXT_BYTES_CEILING);
    }
    Ok(())
}

fn scan_value(detect: SecretDetector<'_>, location: &str, value: &str) -> BlueprintResult<()> {
    match detect(location, value) {
        Some(reason) => Err(BlueprintError::SecretShapedBytes { location: location.to_owned(), reason }),
        None => Ok(()),
    }
}

/// Step ids: grammar, then the detector, then unique over `init` and `maintenance` together, so moving a step
/// between stages makes no second identity that can run.
fn validate_step_ids(blueprint: &Blueprint, detect: SecretDetector<'_>) -> BlueprintResult<()> {
    let mut seen = BTreeSet::new();
    for (stage, steps) in [("init", &blueprint.init), ("maintenance", &blueprint.maintenance)] {
        for (index, step) in steps.iter().enumerate() {
            let id = step.id.as_str();
            check_step_id(id).map_err(invalid_value("step_id"))?;
            scan_value(detect, &format!("step_id:{stage}[{index}]"), id)?;
            if !seen.insert(id) {
                return Err(BlueprintError::DuplicateStepId { id: id.to_owned() });
            }
        }
    }
    Ok(())
}

fn validate_step(step: &Step, detect: SecretDetector<'_>) -> BlueprintResult<()> {
    let step_id = step.id.as_str();
    validate_argv(step_id, &step.argv, detect)?;
    validate_cwd(step_id, &step.cwd, detect)?;
    validate_env(step_id, &step.env, detect)
}

fn validate_argv(step_id: &str, argv: &[String], detect: SecretDetector<'_>) -> BlueprintResult<()> {
    let refuse = |reason| Err(BlueprintError::InvalidArgv { step_id: step_id.to_owned(), reason });
    let Some(executable) = argv.first() else {
        return Err(BlueprintError::EmptyArgv { step_id: step_id.to_owned() });
    };
    if executable.trim().is_empty() {
        return refuse("argv[0] must not be blank");
    }
    if argv.iter().any(|argument| argument.contains('\0')) {
        return refuse("argv must not contain a NUL byte");
    }
    if argv.len() == 1 && is_shell_string(executable) {
        return Err(BlueprintError::ShellStringCommand { step_id: step_id.to_owned() });
    }
    if uses_command_string_interpreter(argv) {
        return Err(BlueprintError::ShellInterpreterCommand { step_id: step_id.to_owned() });
    }
    for (index, argument) in argv.iter().enumerate() {
        scan_value(detect, &format!("step:{step_id}:argv[{index}]"), argument)?;
    }
    Ok(())
}

/// Control syntax that means something only to a shell. One argv element with whitespace and one of these is a
/// smuggled shell string, not a program with arguments.
pub const SHELL_CONTROL_TOKENS: [&str; 9] = ["&&", "||", ";", "|", ">", "<", "\n", "`", "$("];

fn is_shell_string(command: &str) -> bool {
    command.chars().any(char::is_whitespace) && SHELL_CONTROL_TOKENS.iter().any(|token| command.contains(*token))
}

/// The closed set of interpreters that take a command string. A lint against obvious smuggling, not a fence: what
/// stays (`python -c`) is the fence's (the runner's) to hold.
fn is_command_string_interpreter(basename: &str) -> bool {
    matches!(basename, "sh" | "dash" | "ksh" | "bash" | "zsh" | "fish" | "cmd" | "powershell" | "pwsh")
}

fn uses_command_string_interpreter(argv: &[String]) -> bool {
    let rest = match argv.split_first() {
        Some((first, tail)) if executable_basename(first) == "env" => tail,
        _ => argv,
    };
    let Some(candidate) = rest.iter().position(|arg| is_candidate_executable(arg)) else {
        return false;
    };
    is_command_string_interpreter(&executable_basename(&rest[candidate]))
        && rest[candidate + 1..].iter().any(|arg| is_command_string_option(arg))
}

/// The program is the first element that is neither a leading `KEY=value` nor an option such as `env`'s `-i`.
fn is_candidate_executable(argument: &str) -> bool {
    !argument.starts_with('-') && !is_env_assignment(argument)
}

/// The last part of the path, ASCII lower case, one trailing `.exe` taken off.
fn executable_basename(argument: &str) -> String {
    let component = argument.rsplit(['/', '\\']).next().unwrap_or(argument);
    let lowered = component.to_ascii_lowercase();
    match lowered.strip_suffix(".exe") {
        Some(stripped) => stripped.to_owned(),
        None => lowered,
    }
}

fn is_env_assignment(argument: &str) -> bool {
    let Some((key, _)) = argument.split_once('=') else {
        return false;
    };
    !key.is_empty() && key.bytes().all(is_env_key_byte)
}

fn is_command_string_option(argument: &str) -> bool {
    if argument == "-c" || argument == "/c" || argument == "/C" {
        return true;
    }
    // `-Command` / `-EncodedCommand`, ASCII case folded.
    if argument.eq_ignore_ascii_case("-command") || argument.eq_ignore_ascii_case("-encodedcommand") {
        return true;
    }
    let Some(cluster) = argument.strip_prefix('-') else {
        return false;
    };
    !cluster.is_empty()
        && cluster.bytes().all(|byte| byte.is_ascii_alphabetic())
        && cluster.bytes().any(|byte| byte.eq_ignore_ascii_case(&b'c'))
}

/// The detector's verdict comes before the `InvalidCwd` that carries the value, so a secret-shaped cwd is never
/// echoed through a grammar error.
fn validate_cwd(step_id: &str, cwd: &RepoRelativePath, detect: SecretDetector<'_>) -> BlueprintResult<()> {
    scan_value(detect, &format!("step:{step_id}:cwd"), cwd.as_str())?;
    check_repo_relative_path(cwd.as_str())
        .map_err(|_| BlueprintError::InvalidCwd { step_id: step_id.to_owned(), cwd: cwd.as_str().to_owned() })
}

fn validate_env(step_id: &str, env: &BTreeMap<EnvKey, EnvValue>, detect: SecretDetector<'_>) -> BlueprintResult<()> {
    for (index, (key, value)) in env.iter().enumerate() {
        let key = key.as_str();
        scan_value(detect, &format!("step:{step_id}:env_key[{index}]"), key)?;
        check_env_key(key)
            .map_err(|_| BlueprintError::InvalidEnvKey { step_id: step_id.to_owned(), key: key.to_owned() })?;
        validate_env_value(step_id, key, value, detect)?;
    }
    Ok(())
}

fn validate_env_value(step_id: &str, key: &str, value: &EnvValue, detect: SecretDetector<'_>) -> BlueprintResult<()> {
    match value {
        EnvValue::Literal(literal) => {
            if literal.contains('\0') {
                return Err(BlueprintError::InvalidValue { kind: "env_value", reason: "must not contain a NUL byte" });
            }
            scan_value(detect, &format!("step:{step_id}:env:{key}"), literal)
        }
        EnvValue::SecretName(secret) => {
            let name = secret.as_str();
            if name.is_empty() {
                return Err(BlueprintError::EmptySecretName { step_id: step_id.to_owned(), key: key.to_owned() });
            }
            check_secret_name(name).map_err(invalid_value("secret_name"))?;
            scan_value(detect, &format!("step:{step_id}:secret_name:{key}"), name)
        }
    }
}

fn validate_knowledge(sources: &[KnowledgeSource], detect: SecretDetector<'_>) -> BlueprintResult<()> {
    let mut seen = BTreeSet::new();
    for (index, source) in sources.iter().enumerate() {
        let source_id = source.id.as_str();
        let refuse = |reason| Err(BlueprintError::InvalidKnowledgeSource { id: source_id.to_owned(), reason });
        check_knowledge_source_id(source_id).map_err(invalid_value("knowledge_source_id"))?;
        scan_value(detect, &format!("knowledge_id:{index}"), source_id)?;
        if !seen.insert(source_id) {
            return Err(BlueprintError::DuplicateKnowledgeSourceId { id: source_id.to_owned() });
        }
        if source.inputs.is_empty() {
            return refuse("must declare at least one repository-relative path or glob");
        }
        for (input_index, input) in source.inputs.iter().enumerate() {
            let (value, check) = knowledge_input_text(input);
            scan_value(detect, &format!("knowledge:{source_id}:input[{input_index}]"), value)?;
            // A decoded `../` input is refused here: the typed texts do not parse when decoded.
            check(value)
                .map_err(|reason| BlueprintError::InvalidKnowledgeSource { id: source_id.to_owned(), reason })?;
        }
        if let Some(hint) = &source.corpus_hint {
            scan_value(detect, &format!("knowledge:{source_id}:corpus_hint"), hint)?;
            if hint.trim().is_empty() {
                return refuse("corpus hint must not be blank");
            }
        }
    }
    Ok(())
}

fn knowledge_input_text(input: &KnowledgeInput) -> (&str, ValueCheck) {
    match input {
        KnowledgeInput::Path(path) => (path.as_str(), check_repo_relative_path),
        KnowledgeInput::Glob(glob) => (glob.as_str(), check_repo_relative_glob),
    }
}

pub type BlueprintResult<T> = Result<T, BlueprintError>;

/// Every refusal of a blueprint. Its text never carries a scanned or refused value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlueprintError {
    OverCeiling { what: &'static str, ceiling: usize },
    InvalidValue { kind: &'static str, reason: &'static str },
    DuplicateStepId { id: String },
    EmptyArgv { step_id: String },
    InvalidArgv { step_id: String, reason: &'static str },
    ShellStringCommand { step_id: String },
    ShellInterpreterCommand { step_id: String },
    InvalidCwd { step_id: String, cwd: String },
    InvalidEnvKey { step_id: String, key: String },
    EmptySecretName { step_id: String, key: String },
    SecretShapedBytes { location: String, reason: String },
    DuplicateKnowledgeSourceId { id: String },
    InvalidKnowledgeSource { id: String, reason: &'static str },
}

impl fmt::Display for BlueprintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::OverCeiling { what, ceiling } => return write!(f, "environment blueprint has over {ceiling} {what}"),
            Self::InvalidValue { kind, reason } => return write!(f, "invalid {kind}: {reason}"),
            Self::DuplicateStepId { .. } => "environment step id is duplicated",
            Self::EmptyArgv { .. } => "environment step argv is empty",
            Self::InvalidArgv { .. } => "environment step argv is invalid",
            Self::ShellStringCommand { .. } => "environment step uses a shell-string command",
            Self::ShellInterpreterCommand { .. } => "environment step uses a command-string interpreter",
            Self::InvalidCwd { .. } => "environment step cwd is invalid",
            Self::InvalidEnvKey { .. } => "environment key is invalid",
            Self::EmptySecretName { .. } => "environment secret reference is empty",
            Self::SecretShapedBytes { .. } => "environment blueprint contains secret-shaped bytes",
            Self::DuplicateKnowledgeSourceId { .. } => "knowledge source id is duplicated",
            Self::InvalidKnowledgeSource { .. } => "knowledge source is invalid",
        };
        f.write_str(text)
    }
}

impl std::error::Error for BlueprintError {}

#[cfg(test)]
mod tests;
