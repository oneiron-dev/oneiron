//! TypeScript feedback for code mode. Only the separately supplied JavaScript runs
//! in the local runner; the checker's answer never decides whether to start it.
//!
//! A program is checked as the ES module it is, beside the SDK of `contracts/sdk` and
//! the caller's own declarations. Handed the host's forms
//! ([`CodeModeChecker::with_forms`]), the checker also knows what each verb takes and
//! gives: its types are read off the forms the door reads.

#[cfg(not(target_os = "macos"))]
use crate::child::LANDLOCK_RUN_FENCE;
#[cfg(target_os = "macos")]
use crate::child::SEATBELT_RUN_FENCE;
use crate::child::{
    CHILD_OUT_OF_BUDGET, ChildBudget, ChildPolicy, ChildSpec, Fence, PinnedBuild, Supervisor,
};
use crate::forms::Forms;
use crate::ts_compile::compile_ts_to_js;
use crate::{fenced_code::PYTHON, sandbox_run, shape};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::types::LocalRunner;
use core_pack_api::runner::FENCE_JS_IN_PROGRAM;
use core_pack_api::{ContentHash, RunnerInstance, RunnerStart, RunnerStep};
use core_rows::scope::Place;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use std::{env, fmt, fs, io};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypecheckMode {
    Off,
    Feedback,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TypecheckConfigError;

impl fmt::Display for TypecheckConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected typecheck mode 'off' or 'feedback'")
    }
}

pub fn parse_typecheck_mode(raw: &str) -> Result<TypecheckMode, TypecheckConfigError> {
    match raw {
        "off" => Ok(TypecheckMode::Off),
        "feedback" => Ok(TypecheckMode::Feedback),
        _ => Err(TypecheckConfigError),
    }
}

pub const MAX_TYPECHECK_BYTES: usize = 4 << 20;
pub const TSRS_BIN_ENV: &str = "ONEIRON_TSRS_BIN";
pub const DEFAULT_TSRS_REL_PATH: &str = "tools/tsrs/7.1.0-rc.3/tsrs";

pub fn default_tsrs_path() -> PathBuf {
    let path = |key| {
        env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    path(TSRS_BIN_ENV)
        .or_else(|| path("HOME").map(|home| home.join(DEFAULT_TSRS_REL_PATH)))
        .unwrap_or_else(|| PathBuf::from("tsrs"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDiagnostic {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckerStatus {
    Off,
    Checked,
    Oversize { bytes: usize, max: usize },
    TimedOut,
    Unavailable { reason: String },
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypecheckFeedback {
    pub status: CheckerStatus,
    pub diagnostics: Vec<TypeDiagnostic>,
}

impl TypecheckFeedback {
    fn empty(status: CheckerStatus) -> Self {
        Self {
            status,
            diagnostics: Vec::new(),
        }
    }
}

fn failed(error: impl fmt::Display) -> CheckerStatus {
    CheckerStatus::Failed {
        reason: error.to_string(),
    }
}

fn unavailable(error: impl fmt::Display) -> CheckerStatus {
    CheckerStatus::Unavailable {
        reason: error.to_string(),
    }
}

/// Separate from both the guest deadline and the general-purpose checker's budget.
pub const CHECKER_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_TYPE_DIAGNOSTICS: usize = 64;

pub struct CodeModeChecker {
    checker: FencedTsrs,
    /// The host's forms, and the names of each verb's input and output form.
    forms: Option<(Arc<Forms>, VerbForms)>,
}

type VerbForms = BTreeMap<String, (Name, Name)>;

impl CodeModeChecker {
    pub fn native() -> Self {
        Self::with_binary(default_tsrs_path())
    }

    pub fn with_binary(path: impl Into<PathBuf>) -> Self {
        Self {
            checker: FencedTsrs::with_binary(path, CHECKER_TIMEOUT),
            forms: None,
        }
    }

    /// Checks a call of each of these verbs (its name, its input form, its output form) by the
    /// types of its forms. Without them a verb takes and gives what the request declares.
    pub fn with_forms(mut self, forms: Arc<Forms>, verb_forms: Vec<(Name, Name, Name)>) -> Self {
        let by_verb = verb_forms
            .into_iter()
            .map(|(verb, input, output)| (String::from(verb), (input, output)));
        self.forms = Some((forms, by_verb.collect()));
        self
    }

    /// Reads `sandbox.unproven_fence.disclaim_responsibility` from `speakers` (default OFF).
    pub fn with_speakers(mut self, speakers: crate::outside::Speakers) -> Self {
        self.checker.speakers = speakers;
        self
    }
}

// Postcard wire order of the code mode forms. The base host links no pack.
#[derive(serde::Deserialize)]
struct CheckerRequest<'a> {
    declarations_dts: &'a str,
    program_ts: &'a str,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum TypecheckStatus {
    Off,
    Checked,
    NotChecked,
    NotCheckedOnResume,
    Unavailable,
    TimedOut,
    Oversize,
    Failed,
}

#[derive(serde::Serialize)]
struct ProgramDiagnostic {
    line: u32,
    column: u32,
    code: String,
    message: String,
}

#[derive(serde::Serialize)]
struct TypeDiagnostics {
    status: TypecheckStatus,
    diagnostics: Vec<ProgramDiagnostic>,
    truncated: u32,
}

impl From<TypecheckFeedback> for TypeDiagnostics {
    fn from(feedback: TypecheckFeedback) -> Self {
        let status = match feedback.status {
            CheckerStatus::Off => TypecheckStatus::Off,
            CheckerStatus::Checked => TypecheckStatus::Checked,
            CheckerStatus::Unavailable { .. } => TypecheckStatus::Unavailable,
            CheckerStatus::TimedOut => TypecheckStatus::TimedOut,
            CheckerStatus::Oversize { .. } => TypecheckStatus::Oversize,
            CheckerStatus::Failed { .. } => TypecheckStatus::Failed,
        };
        // A position in the ambient declarations is not a position in the caller's text.
        let mut program = feedback
            .diagnostics
            .into_iter()
            .filter(|d| Path::new(&d.file).ends_with("program.ts"));
        let diagnostics = program
            .by_ref()
            .take(MAX_TYPE_DIAGNOSTICS)
            .map(|d| ProgramDiagnostic {
                line: d.line,
                column: d.column,
                code: d.code,
                message: d.message,
            })
            .collect();
        // Even the entire checker output is bounded by OUTPUT_BYTES.
        Self {
            status,
            diagnostics,
            truncated: program.count() as u32,
        }
    }
}

impl core_gate::host::LocalPort for CodeModeChecker {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        if operation.as_str() != "codemode.checker.check" {
            return Err(Refusal::new(
                core_gate::words::NOT_AVAILABLE_HERE,
                format!("the local checker has no operation {operation}"),
            ));
        }
        let Ok((request, [])) = postcard::take_from_bytes::<CheckerRequest>(request) else {
            return Err(Refusal::new(
                core_gate::words::INPUT_UNREADABLE,
                "the checker request does not read as its form",
            ));
        };
        let typed = self.forms.as_ref().map(|(forms, verbs)| {
            enrich_declarations_with_forms(request.declarations_dts, forms, verbs)
        });
        let feedback = self.checker.check_typescript(
            TypecheckMode::Feedback,
            typed.as_deref().unwrap_or(request.declarations_dts),
            request.program_ts,
        );
        Ok(postcard::to_allocvec(&TypeDiagnostics::from(feedback))
            .expect("the checker answer is plain data"))
    }
}

/// How a caller's surface declares a verb: the listing it is made of names the forms and does
/// not describe them.
const UNTYPED: &str = "(input: unknown): Promise<unknown>";

/// `declarations` with the types of its forms on each of `verbs` it declares, and all else as it
/// came. A verb is declared as a function inside the namespaces of its dotted name.
fn enrich_declarations_with_forms(declarations: &str, forms: &Forms, verbs: &VerbForms) -> String {
    let mut typed = String::new();
    // The open braces, each with the name of the namespace it opens.
    let mut inside: Vec<Option<&str>> = Vec::new();
    for part in declarations.split_inclusive(UNTYPED) {
        let Some(head) = part.strip_suffix(UNTYPED) else {
            typed += part;
            break;
        };
        for (at, brace) in head.match_indices(['{', '}']) {
            if brace == "}" {
                inside.pop();
                continue;
            }
            let mut before = head[..at].split_whitespace().rev();
            let name = before.next();
            inside.push(name.filter(|_| before.next() == Some("namespace")));
        }
        let function = head.split_whitespace().next_back();
        let path: Vec<&str> = inside.iter().flatten().copied().chain(function).collect();
        typed += head;
        match verbs.get(&path.join(".")) {
            Some((input, output)) => typed += &signature(forms, input, output),
            None => typed += UNTYPED,
        }
    }
    typed
}

/// How a verb of these forms is called. An input that may be null may be left out: the guest
/// hands it on as null.
fn signature(forms: &Forms, input: &Name, output: &Name) -> String {
    let [input, output] = [input, output].map(|form| ts_type_for_form(forms, form));
    let optional = if input.ends_with("null") { "?" } else { "" };
    format!("(input{optional}: {input}): Promise<{output}>")
}

/// One segment of dotted names: the call of the verb that ends at it, and the segments below it.
#[derive(Default)]
struct Segment<'a> {
    call: Option<String>,
    below: BTreeMap<&'a str, Segment<'a>>,
}

impl fmt::Display for Segment<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("{ ")?;
        if let Some(call) = &self.call {
            write!(f, "{call}; ")?;
        }
        for (name, segment) in &self.below {
            write!(f, "readonly {name:?}: {segment}; ")?;
        }
        f.write_str("}")
    }
}

/// The declarations of `verbs` (each its name, its input form, its output form) by the types of
/// their forms. Below the first segment of a name every segment is a quoted property, so
/// `memory.delete` is declared as any other is. A first segment that no program can bind
/// (`linux-scope`) is left out: no program reaches a verb by it.
pub fn declarations_for_verbs(forms: &Forms, verbs: &[(Name, Name, Name)]) -> String {
    let mut root = Segment::default();
    for (verb, input, output) in verbs {
        let segment = verb
            .as_str()
            .split('.')
            .fold(&mut root, |at, name| at.below.entry(name).or_default());
        segment.call = Some(signature(forms, input, output));
    }
    let binds = |name: &str| compile_ts_to_js(&format!("const {name} = 0;"), "name.ts").is_ok();
    let bound = root.below.iter().filter(|(name, _)| binds(name));
    bound
        .map(|(name, segment)| format!("declare const {name}: {segment};\n"))
        .collect()
}

/// More levels than any form has (24 on 31 Dec 2026): what lies deeper is `unknown`.
const MAX_TYPE_LEVELS: usize = 32;

/// A place as its form tells it. Where a form holds one, the door also takes and shows the short
/// reference a model knows it by, `sp2` ([`Forms::with_model_places`]).
static PLACE: LazyLock<Value> = LazyLock::new(shape::schema::<Place>);

/// The TypeScript type of the JSON of the form `form_name`, as a program hands it to a verb and
/// is handed it. What the form's schema does not tell is `unknown`: a form this host did not
/// walk, and a type that comes again inside itself.
pub fn ts_type_for_form(forms: &Forms, form_name: &Name) -> String {
    if let Some(schema) = forms.type_schema(form_name) {
        return ts_type(schema, MAX_TYPE_LEVELS);
    }
    // A form of bytes has no type of its own; its schema says how bytes are written.
    let bytes = forms.schema(form_name).unwrap_or_default();
    ts_type(&bytes, MAX_TYPE_LEVELS)
}

/// The type of what `schema` tells of, one of [`shape`]'s, at most `levels` deep.
fn ts_type(schema: &Value, levels: usize) -> String {
    let Some(levels) = levels.checked_sub(1) else {
        return "unknown".into();
    };
    let list = |word: &str| schema.get(word).and_then(Value::as_array);
    let joined = |schemas: &[Value], between: &str| {
        let types: Vec<_> = schemas.iter().map(|each| ts_type(each, levels)).collect();
        types.join(between)
    };
    if let Some(choices) = list("anyOf").or_else(|| list("oneOf")) {
        return joined(choices, " | ");
    }
    if let Some(words) = list("enum") {
        let words: Vec<_> = words.iter().map(Value::to_string).collect();
        return words.join(" | ");
    }
    match schema["type"].as_str() {
        Some(plain @ ("string" | "boolean" | "null")) => plain.into(),
        Some("integer" | "number") => "number".into(),
        Some("array") => match list("prefixItems") {
            Some(items) => format!("[{}]", joined(items, ", ")),
            None => match ts_type(&schema["items"], levels) {
                item if item.contains(" | ") => format!("({item})[]"),
                item => format!("{item}[]"),
            },
        },
        Some("object") => match schema["properties"].as_object() {
            Some(fields) => object_type(schema, fields, levels),
            None => {
                let value = ts_type(&schema["additionalProperties"], levels);
                format!("Record<string, {value}>")
            }
        },
        _ => "unknown".into(),
    }
}

/// The type of an object with these `fields`: one the form reads without may be left out.
fn object_type(schema: &Value, fields: &Map<String, Value>, levels: usize) -> String {
    if fields.is_empty() {
        return "Record<string, never>".into();
    }
    // The door writes a row's body in its kind's own form ([`Forms::output`]), and no schema
    // tells which that is: a program may read anything off it.
    let row = ["kind", "place", "stamp", "body"];
    let row = row.iter().all(|name| fields.contains_key(*name));
    let needed = schema["required"].as_array();
    let needed = |name: &String| needed.is_some_and(|names| names.iter().any(|own| own == name));
    let types = fields.iter().map(|(name, field)| {
        let optional = if needed(name) { "" } else { "?" };
        let field = match name.as_str() {
            "body" if row => "any".into(),
            _ => ts_type(field, levels),
        };
        format!("readonly {}{optional}: {field}", property(name))
    });
    let object = format!("{{ {} }}", types.collect::<Vec<_>>().join("; "));
    if *schema == *PLACE {
        object + " | string"
    } else {
        object
    }
}

/// The name of a field as a type writes it: quoted where it is no identifier.
fn property(name: &str) -> String {
    let plain = |c: char| c.is_ascii_alphabetic() || c == '_';
    if name.starts_with(plain) && name.chars().all(|c| plain(c) || c.is_ascii_digit()) {
        name.into()
    } else {
        json!(name).to_string()
    }
}

pub struct FencedTsrs {
    binary: PathBuf,
    timeout: Duration,
    speakers: crate::outside::Speakers,
}

impl FencedTsrs {
    pub fn default_native() -> Self {
        Self::with_binary(default_tsrs_path(), Duration::from_secs(10))
    }

    pub fn with_binary(path: impl Into<PathBuf>, timeout: Duration) -> Self {
        Self {
            binary: path.into(),
            timeout,
            speakers: crate::outside::Speakers::default(),
        }
    }

    pub fn check_typescript(
        &self,
        mode: TypecheckMode,
        declarations_dts: &str,
        program_ts: &str,
    ) -> TypecheckFeedback {
        if mode == TypecheckMode::Off {
            return TypecheckFeedback::empty(CheckerStatus::Off);
        }
        let bytes = declarations_dts.len().saturating_add(program_ts.len());
        if bytes > MAX_TYPECHECK_BYTES {
            return TypecheckFeedback::empty(CheckerStatus::Oversize {
                bytes,
                max: MAX_TYPECHECK_BYTES,
            });
        }
        match self.check(declarations_dts, program_ts) {
            Ok(diagnostics) => TypecheckFeedback {
                status: CheckerStatus::Checked,
                diagnostics,
            },
            Err(status) => TypecheckFeedback::empty(status),
        }
    }

    fn check(
        &self,
        declarations: &str,
        program: &str,
    ) -> Result<Vec<TypeDiagnostic>, CheckerStatus> {
        let binary = self.binary.canonicalize().map_err(unavailable)?;
        if !binary.is_file() {
            return Err(unavailable("tsrs is not a regular file"));
        }
        fs::File::open(&binary).map_err(unavailable)?;
        let run = new_directory().map_err(failed)?;
        let disclaim = self.speakers.disclaim_responsibility();
        let result = write_project(&run, declarations, program)
            .map_err(failed)
            .and_then(|()| run_checker(&binary, &run, self.timeout, disclaim));
        fs::remove_dir_all(&run).map_err(failed)?;
        result
    }
}

fn new_directory() -> io::Result<PathBuf> {
    let mut salt = [0; 16];
    getrandom::getrandom(&mut salt).map_err(|e| io::Error::other(e.to_string()))?;
    let name = format!("oneiron-typecheck-{:032x}", u128::from_ne_bytes(salt));
    let run = env::temp_dir().canonicalize()?.join(name);
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&run)?;
    Ok(run)
}

/// What a program has beside its verbs, as the contract tells pack authors too.
const ONEIRON_SDK_DTS: &str = include_str!("../../../contracts/sdk/oneiron.d.ts");

/// The SDK less each global of one line that `declarations` declares itself. TypeScript refuses a
/// second `const` of a name even where the types agree, and of a function declared twice it no
/// longer tells what is wrong with a call.
fn sdk_beside(declarations: &str) -> String {
    let own: BTreeSet<&str> = globals(declarations).collect();
    let kept =
        |line: &&str| !line.ends_with(";\n") || !globals(line).any(|name| own.contains(name));
    ONEIRON_SDK_DTS.split_inclusive('\n').filter(kept).collect()
}

/// The names that `declarations` declares for the whole project.
fn globals(declarations: &str) -> impl Iterator<Item = &str> {
    declarations.split("declare ").skip(1).filter_map(|rest| {
        let (_kind, name) = rest.split_once(' ')?;
        name.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()
    })
}

fn write_project(run: &Path, declarations: &str, program: &str) -> io::Result<()> {
    // As a module a program may await at its top, and its own names are not the globals'.
    let config = r#"{
        "compilerOptions": {
            "target":"ES2022", "module":"ES2022", "moduleDetection":"force", "types":[]
        },
        "files": ["oneiron-sdk.d.ts", "code-mode.d.ts", "program.ts"]
    }"#;
    fs::write(run.join("tsconfig.json"), config)?;
    fs::write(run.join("oneiron-sdk.d.ts"), sdk_beside(declarations))?;
    fs::write(run.join("code-mode.d.ts"), declarations)?;
    fs::write(run.join("program.ts"), program)
}

// The supervisor speaks tagged frames, not a command-line protocol. As in fenced_code,
// a pinned Python guest handles one request. Only paths cross the pipe; the native
// checker inherits the guest's fence and gets neither the pipe nor its environment.
const DRIVER: &str = r#"import subprocess, sys
pipe = sys.stdin.buffer
size = int.from_bytes(pipe.read(5)[:4], 'little')
request = pipe.read(size)
binary, run = request[16:].split(b'\0')
limit = int(sys.argv[1])
try:
    child = subprocess.Popen([binary, '--noEmit', '--pretty', 'false', '--strict'],
        cwd=run, env={}, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    output = child.stdout.read(limit + 1)
    if len(output) > limit:
        child.kill()
        reply = b'failed\nchecker output too large'
    else:
        reply = str(child.wait()).encode() + b'\n' + output
except (FileNotFoundError, PermissionError) as error:
    reply = b'unavailable\n' + str(error).encode()
except OSError as error:
    reply = b'failed\n' + str(error).encode()
answer = request[:16] + reply
sys.stdout.buffer.write(len(answer).to_bytes(4, 'little') + b'\0' + answer)
"#;

const OUTPUT_BYTES: u32 = 8 << 20;

fn driver() -> Result<PinnedBuild, CheckerStatus> {
    let hash = ContentHash::of(&fs::read(PYTHON).map_err(failed)?);
    Ok(PinnedBuild {
        hash,
        program: PYTHON.into(),
        args: vec![
            "-I".into(),
            "-S".into(),
            "-B".into(),
            "-c".into(),
            DRIVER.into(),
            OUTPUT_BYTES.to_string(),
        ],
    })
}

fn run_checker(
    binary: &Path,
    run: &Path,
    timeout: Duration,
    disclaim_responsibility: bool,
) -> Result<Vec<TypeDiagnostic>, CheckerStatus> {
    let guest = driver()?;
    let mut reads = sandbox_run::readable();
    reads.push(
        binary
            .parent()
            .ok_or_else(|| unavailable("no tsrs directory"))?
            .to_owned(),
    );
    #[cfg(target_os = "macos")]
    let (fence, fence_name) = (
        Fence::seatbelt_run_admitting_or_unproven(
            &guest,
            reads,
            run.to_owned(),
            vec![],
            false,
            None,
        ),
        SEATBELT_RUN_FENCE,
    );
    #[cfg(not(target_os = "macos"))]
    let (fence, fence_name) = (
        Fence::landlock_run_admitting(&guest, reads, run.to_owned(), vec![], false, None)
            .ok_or_else(|| failed("could not prove the Landlock run fence"))?,
        LANDLOCK_RUN_FENCE,
    );
    let grant = Id::of(
        Purpose::new("host.typecheck"),
        &[run.as_os_str().as_encoded_bytes()],
    );
    let spec = ChildSpec {
        policy: ChildPolicy::guest(disclaim_responsibility),
        build: guest.hash,
        fence: fence_name,
        grant,
        budget: ChildBudget {
            step: timeout,
            answer_bytes: u64::from(OUTPUT_BYTES) + 32,
            frame_bytes: OUTPUT_BYTES + 64,
            // Go reserves a large virtual arena; this is address space, not resident memory.
            memory_bytes: 256 << 30,
            processes: 256,
            descriptors: 256,
            setting: sandbox_run::RUN_BUDGET,
        },
    };
    let supervisor = Supervisor::new(vec![guest], vec![fence]);
    let mut lease = supervisor.start(&spec).map_err(|e| failed(e.why))?;
    let request = [
        binary.as_os_str().as_encoded_bytes(),
        b"\0",
        run.as_os_str().as_encoded_bytes(),
    ]
    .concat();
    let answer = lease.step(&request).map_err(|e| {
        if e.word == CHILD_OUT_OF_BUDGET {
            CheckerStatus::TimedOut
        } else {
            failed(e.why)
        }
    })?;
    parse_answer(&String::from_utf8_lossy(&answer))
}

fn parse_answer(answer: &str) -> Result<Vec<TypeDiagnostic>, CheckerStatus> {
    let (exit, output) = answer
        .split_once('\n')
        .ok_or_else(|| failed("missing checker exit"))?;
    let diagnostics: Vec<_> = output.lines().filter_map(diagnostic).collect();
    match exit {
        "0" => Ok(diagnostics),
        // TypeScript's diagnostic exits, with emit skipped or completed.
        "1" | "2" if !diagnostics.is_empty() => Ok(diagnostics),
        "unavailable" => Err(unavailable(output)),
        _ => Err(failed(format!("tsrs exit {exit}: {output}"))),
    }
}

fn diagnostic(text: &str) -> Option<TypeDiagnostic> {
    let (location, error) = text.split_once("): error ")?;
    let (file, position) = location.rsplit_once('(')?;
    let (line, column) = position.split_once(',')?;
    let (code, message) = error.split_once(": ")?;
    code.strip_prefix("TS")?.parse::<u32>().ok()?;
    Some(TypeDiagnostic {
        file: file.into(),
        line: line.parse::<NonZeroU32>().ok()?.get(),
        column: column.parse::<NonZeroU32>().ok()?.get(),
        code: code.into(),
        message: message.into(),
    })
}

/// One import-free JS start. The runner's answer is returned unchanged.
pub fn check_and_run_js(
    checker: &FencedTsrs,
    mode: TypecheckMode,
    declarations_dts: &str,
    program_ts: &str,
    runnable_js: &str,
    input: &[u8],
    runner: &mut dyn LocalRunner,
) -> (TypecheckFeedback, RunnerStep) {
    let feedback = checker.check_typescript(mode, declarations_dts, program_ts);
    let code = runnable_js.as_bytes();
    let guest = ContentHash::of(code);
    let request = RunnerStart::new(guest, input.to_vec(), FENCE_JS_IN_PROGRAM, vec![]);
    let id = Id::of(Purpose::new("host.typecheck.js"), &[&guest.0, input]);
    let step = runner.start(guest.0, RunnerInstance::new(*id.as_bytes()), &request, code);
    (feedback, step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_off_and_feedback() {
        assert_eq!(parse_typecheck_mode("off"), Ok(TypecheckMode::Off));
        assert_eq!(
            parse_typecheck_mode("feedback"),
            Ok(TypecheckMode::Feedback)
        );
        for other in [
            "error",
            "strict",
            "block",
            "on",
            "warn",
            "",
            "OFF",
            "feedback ",
        ] {
            assert_eq!(parse_typecheck_mode(other), Err(TypecheckConfigError));
        }
    }

    #[test]
    fn off_precedes_the_inclusive_byte_limit_and_binary_lookup() {
        let missing = FencedTsrs::with_binary("/nonexistent/tsrs", Duration::ZERO);
        let program = " ".repeat(MAX_TYPECHECK_BYTES - 2);
        let check = |mode, dts| missing.check_typescript(mode, dts, &program).status;
        assert_eq!(check(TypecheckMode::Off, "雪"), CheckerStatus::Off);
        assert!(matches!(
            check(TypecheckMode::Feedback, "é"),
            CheckerStatus::Unavailable { .. }
        ));
        assert_eq!(
            check(TypecheckMode::Feedback, "雪"),
            CheckerStatus::Oversize {
                bytes: MAX_TYPECHECK_BYTES + 1,
                max: MAX_TYPECHECK_BYTES,
            }
        );
    }

    #[test]
    fn diagnostic_preserves_the_location_code_and_message() {
        let output = "2\ncode-mode.d.ts(12,34): error TS2304: Cannot find name: 'x'.\r\n";
        assert_eq!(
            parse_answer(output).unwrap(),
            [TypeDiagnostic {
                file: "code-mode.d.ts".into(),
                line: 12,
                column: 34,
                code: "TS2304".into(),
                message: "Cannot find name: 'x'.".into(),
            }]
        );
        assert!(diagnostic("program.ts(0,1): error TS1234: bad position").is_none());
        assert!(matches!(
            parse_answer("1\nchecker crashed"),
            Err(CheckerStatus::Failed { .. })
        ));
    }

    #[test]
    fn cm4_real_ts_types_cut_a_schema_deeper_than_any_form() {
        let deep = (0..100).fold(
            json!({"type": "string"}),
            |item, _| json!({"type": "array", "items": item}),
        );
        let cut = format!("unknown{}", "[]".repeat(MAX_TYPE_LEVELS));
        assert_eq!(ts_type(&deep, MAX_TYPE_LEVELS), cut);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn landlock_allows_only_the_run_to_be_written_and_the_run_is_removed() {
        use std::os::unix::fs::PermissionsExt;

        // Stand in for tsrs to observe the actual rights and working directory of the child.
        let tools = tempfile::tempdir().unwrap();
        let probe = tools.path().join("probe");
        let script = r#"#!/usr/bin/python3 -I
import errno, os, pathlib, socket, sys
here = pathlib.Path.cwd()
assert 'HOME' not in os.environ and 'PATH' not in os.environ
assert sys.argv[1:] == ['--noEmit', '--pretty', 'false', '--strict']
assert (here / 'tsconfig.json').is_file()
assert (here / 'program.ts').read_text() == 'program'
assert (here / 'code-mode.d.ts').read_text() == 'declarations'
(here / 'scratch').write_text('ok')
assert pathlib.Path(__file__).read_text()
try:
    pathlib.Path(__file__).with_name('outside').write_text('not allowed')
    sys.exit('wrote outside run')
except PermissionError:
    pass
try:
    socket.socket()
    sys.exit('socket was allowed')
except OSError as error:
    assert error.errno == errno.ENOSYS
print(f'program.ts(1,1): error TS2322: {here}')
sys.exit(1)
"#;
        fs::write(&probe, script).unwrap();
        fs::set_permissions(&probe, fs::Permissions::from_mode(0o700)).unwrap();
        // A failsafe patience bound for a host under load, not a timing bar: past it a hung probe
        // fails the test instead of blocking it.
        let checker = FencedTsrs::with_binary(probe, Duration::from_secs(60));
        let feedback = checker.check_typescript(TypecheckMode::Feedback, "declarations", "program");
        assert_eq!(feedback.status, CheckerStatus::Checked);
        let run = Path::new(&feedback.diagnostics[0].message);
        assert!(run.is_absolute());
        assert!(!run.try_exists().unwrap());
        assert!(!tools.path().join("outside").exists());
    }
}
