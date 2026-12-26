//! TypeScript feedback for code mode. Only the separately supplied JavaScript runs
//! in the local runner; the checker's answer never decides whether to start it.

#[cfg(not(target_os = "macos"))]
use crate::child::LANDLOCK_RUN_FENCE;
#[cfg(target_os = "macos")]
use crate::child::SEATBELT_RUN_FENCE;
use crate::child::{
    CHILD_OUT_OF_BUDGET, ChildBudget, ChildPolicy, ChildSpec, Fence, PinnedBuild, Supervisor,
};
use crate::{fenced_code::PYTHON, sandbox_run};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::types::LocalRunner;
use core_pack_api::runner::FENCE_JS_IN_PROGRAM;
use core_pack_api::{ContentHash, RunnerInstance, RunnerStart, RunnerStep};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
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
}

impl CodeModeChecker {
    pub fn native() -> Self {
        Self::with_binary(default_tsrs_path())
    }

    pub fn with_binary(path: impl Into<PathBuf>) -> Self {
        Self {
            checker: FencedTsrs::with_binary(path, CHECKER_TIMEOUT),
        }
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
        let feedback = self.checker.check_typescript(
            TypecheckMode::Feedback,
            request.declarations_dts,
            request.program_ts,
        );
        Ok(postcard::to_allocvec(&TypeDiagnostics::from(feedback))
            .expect("the checker answer is plain data"))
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

fn write_project(run: &Path, declarations: &str, program: &str) -> io::Result<()> {
    let config = r#"{
        "compilerOptions": {"target":"ES2022", "types":[]},
        "files": ["code-mode.d.ts", "program.ts"]
    }"#;
    fs::write(run.join("tsconfig.json"), config)?;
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
