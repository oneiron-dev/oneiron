//! The fenced interpreter of code mode's guests (M3 piece 2; row m3-code-mode-start-runs): the in-program fence's
//! name (`core_pack_api::runner::FENCE_IN_PROGRAM`) is filled by a Python guest that runs as a process of its own
//! behind the sandbox runner's Landlock fence with a run's folder (`Fence::landlock_run`, M3 piece 4), never bare.
//! Each load proves that fence with a folder of its own beneath the host's runs folder and starts `python3` behind it
//! (no environment, no network, no write but beneath that folder); a load where the fence is not proved is refused
//! [`FENCE_NOT_PROVED`] and nothing runs. The guest's program is handed in the first step; each call of the program
//! of a dotted name (`notes.find(...)`) is an import: the step ends with `GuestStep::Import` and the runner's
//! caller (code mode's body, through the Gate) answers it in the next step. A name the start does not import traps
//! the guest in the runner (`IMPORT_NOT_NAMED`), never here.
//!
//! `INPUT` holds the caller's bytes. Each step spends fuel on Python trace events, not on the
//! exchange with the host. The run's deadline, where set, still bounds the time of a step.
//! An import's arguments are the bytes the program passes (a text as UTF-8, any other value as
//! JSON), not converted to the verb's form. Its answer is the bytes as text.

#[cfg(not(target_os = "macos"))]
use crate::child::LANDLOCK_RUN_FENCE;
#[cfg(target_os = "macos")]
use crate::child::SEATBELT_RUN_FENCE;
use crate::child::{
    ChildBudget, ChildLease, ChildPolicy, ChildSpec, FENCE_NOT_PROVED, Fence, PinnedBuild,
    Supervisor,
};
use crate::runner::{GuestStep, InProgramFence, InProgramGuest};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::runner::TrapText;
use core_pack_api::{ContentHash, ImportAnswer};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The guest's program failed (an exception, an answer that does not read): the guest is gone.
pub const GUEST_TRAPPED: Name = Name::new("host.code_guest_trapped");
/// The Setting a step past the guest's bounds names.
pub const GUEST_BUDGET: Name = core_machine::KEY_CODE_GUEST_BUDGET;
/// The fences give a step no time of their own: a program that works is not ended. The run's own deadline ends it
/// where one is set (`codemode.run_deadline_ms`), in the middle of a step too (`runner::limit_wait`).
pub(crate) const GUEST_STEP: Duration = Duration::MAX;
/// The interpreter of the guests.
pub const PYTHON: &str = "/usr/bin/python3";

/// The pinned interpreter runs the supplied driver in isolation, without site
/// packages or bytecode writes. Each caller chooses its own fence and budget.
pub(crate) fn python_driver(driver: &str) -> std::io::Result<PinnedBuild> {
    pinned_driver(PYTHON.into(), driver)
}

fn pinned_driver(program: PathBuf, driver: &str) -> std::io::Result<PinnedBuild> {
    Ok(PinnedBuild {
        hash: ContentHash::of(&std::fs::read(&program)?),
        program,
        args: ["-I", "-S", "-B", "-c", driver].map(String::from).into(),
    })
}

/// The driver reads and writes the supervisor's frames (a length, a flag, then the data).
/// Each message starts with a 16-byte tag, echoed in the answer. The first message carries the
/// program and input. Unknown names become imports, so a call of a dotted name answers its step and
/// waits on the next one. An uncaught error answers what its traceback ends with, as Python words it: the line of the
/// error, not where it was, and any notes on it after that; its type alone where no memory is left to word it. It is
/// told whole, in parts that each fit a frame (a character is at most 12 bytes of JSON) and are asked for one by one;
/// half a surrogate pair in it is spelled out.
const DRIVER: &str = r#"import sys, json, io, builtins, os, traceback
frame_in, frame_out = sys.stdin.buffer, sys.stdout.buffer
_G = globals()
_ModuleType = type(sys)
_mod_dict = _ModuleType.__dict__['__dict__'].__get__
stdlib_prefix = (os.path.dirname(os.path.abspath(traceback.__file__)) + os.sep) if isinstance(getattr(traceback, '__file__', None), str) else ''
stdlib_names = getattr(sys, 'stdlib_module_names', None)
state = {'formatting': False, 'fmt_budget': 0}
def ask():
    data = bytearray()
    while True:
        header = frame_in.read(5)
        data.extend(frame_in.read(int.from_bytes(header[:4], 'little')))
        if not header[4]:
            break
    msg = json.loads(data[16:])
    state.update(tag=data[:16], fuel=msg.get('fuel', 0), fuel_used=0, formatting=False, fmt_budget=0)
    return msg
def answer(msg):
    msg['fuel_used'] = state['fuel_used']
    out = state['tag'] + json.dumps(msg).encode()
    size = first['frame_bytes']
    for start in range(0, len(out), size):
        part = out[start:start + size]
        more = start + size < len(out)
        frame_out.write(len(part).to_bytes(4, 'little') + bytes([more]) + part)
    frame_out.flush()
def trace(frame, event, arg):
    fg = frame.f_globals
    if fg is _G:
        return None  # The driver's own calls are not guest work.
    if state['formatting'] and state['fmt_budget'] > 0:
        fn = frame.f_code.co_filename
        if type(fn) is str and ((stdlib_prefix and fn.startswith(stdlib_prefix)) or fn.startswith('<frozen ')):
            mod_name = dict.get(fg, '__name__') if type(fg) is dict else None
            if type(mod_name) is str:
                mods = sys.modules
                mod = dict.get(mods, mod_name) if type(mods) is dict else None
                if issubclass(type(mod), _ModuleType) and _mod_dict(mod) is fg:
                    if stdlib_names is None or mod_name.split('.')[0] in stdlib_names or fn.startswith('<frozen '):
                        state['fmt_budget'] -= 1
                        return trace
    if state['fuel_used'] >= state['fuel']:
        sys.settrace(None)
        try:
            try:
                sys.setrecursionlimit(sys.getrecursionlimit() + 64)
            except BaseException:
                pass
            out = state['tag'] + ('{"out_of_fuel":true,"fuel_used":%d}' % state['fuel_used']).encode()
            size = first['frame_bytes']
            for start in range(0, len(out), size):
                part = out[start:start + size]
                more = start + size < len(out)
                frame_out.write(len(part).to_bytes(4, 'little') + bytes([more]) + part)
            frame_out.flush()
        except BaseException:
            pass
        finally:
            os._exit(0)
    state['fuel_used'] += 1
    return trace
class Held(Exception):
    pass
class Refused(Exception):
    pass
class Import:
    def __init__(self, name):
        self._name = name
    def __getattr__(self, part):
        if part.startswith('__'):
            raise AttributeError(part)
        return Import(self._name + '.' + part)
    def __call__(self, *args):
        a = args[0] if len(args) == 1 else list(args)
        b = a if isinstance(a, bytes) else a.encode() if isinstance(a, str) else json.dumps(a).encode()
        sys.settrace(None)
        try:
            answer({'import': self._name, 'args': b.hex()})
            got = ask()
        finally:
            sys.settrace(trace)
        if 'held' in got:
            raise Held()
        if 'answered' in got:
            return bytes.fromhex(got['answered']).decode('utf-8', 'replace')
        raise Refused(got.get('refused') or got.get('not_at_hand') or 'refused')
def names(code):
    found = set(code.co_names)
    for c in code.co_consts:
        if hasattr(c, 'co_names'):
            found |= names(c)
    return found
first = ask()
printed = io.StringIO()
try:
    code = compile(first['code'], 'program.py', 'exec')
    scope = {n: Import(n) for n in names(code) if not hasattr(builtins, n)}
    scope['Held'] = Held
    scope['INPUT'] = bytes.fromhex(first.get('input', ''))
    real, sys.stdout = sys.stdout, printed
    try:
        sys.settrace(trace)
        exec(code, scope)
    finally:
        sys.stdout = real
    done_hex = io.StringIO.getvalue(printed).encode().hex()
    sys.settrace(None)
    try:
        answer({'done': done_hex})
    finally:
        os._exit(0)
except Held:
    sys.settrace(None)
    try:
        answer({'held': True})
    finally:
        os._exit(0)
except BaseException as e:
    sys.stdout = sys.__stdout__
    said = 'Exception'
    state['formatting'] = True
    state['fmt_budget'] = 50000
    try:
        try:
            parts = traceback.format_exception_only(type(e), e)
            said = (parts[-1] if isinstance(e, SyntaxError) else ''.join(parts)).strip()
        except BaseException:
            try:
                said = type(e).__name__
            except BaseException:
                said = 'Exception'
        if issubclass(type(said), str):
            said = str.encode(said, 'utf-8', 'backslashreplace').decode('utf-8')
        else:
            said = 'Exception'
    except BaseException:
        said = 'Exception'
    finally:
        state['formatting'] = False
        sys.settrace(None)
    if type(said) is not str:
        said = 'Exception'
    at = 0
    try:
        while len(said) - at > 5000:
            answer({'trapped': said[at:at + 5000], 'more': True})
            at += 5000
            ask()
        answer({'trapped': said[at:]})
    finally:
        os._exit(0)
"#;

/// The fence code mode's starts are run behind: python3 behind the Landlock fence with a run's folder.
pub struct FencedPython {
    runs: PathBuf,
    readable: Vec<PathBuf>,
    python: PinnedBuild,
    next: AtomicU64,
    speakers: crate::outside::Speakers,
}

impl FencedPython {
    /// The interpreter, admitted only where this machine has the interpreter and the fence is proved here with a
    /// folder beneath `runs`; else `None`, and the host hands no runner (every start is refused by the Gate).
    pub fn admitted(runs: PathBuf, readable: Vec<PathBuf>) -> Option<FencedPython> {
        let fenced = FencedPython {
            runs,
            readable,
            python: python_driver(DRIVER).ok()?,
            next: AtomicU64::new(0),
            speakers: crate::outside::Speakers::default(),
        };
        let probe = fenced.folder().ok()?;
        let proved = fenced.fence(probe.clone()).is_some();
        let _ = std::fs::remove_dir(&probe);
        proved.then_some(fenced)
    }

    /// Reads `sandbox.unproven_fence.disclaim_responsibility` from `speakers` (default OFF).
    pub fn with_speakers(mut self, speakers: crate::outside::Speakers) -> Self {
        self.speakers = speakers;
        self
    }

    /// A new folder of a run beneath the runs folder.
    fn folder(&self) -> std::io::Result<PathBuf> {
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let folder = self.runs.join(format!("{}-{n}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        std::fs::canonicalize(folder)
    }

    fn fence(&self, run: PathBuf) -> Option<(Fence, Name)> {
        #[cfg(target_os = "macos")]
        let result = (
            Fence::seatbelt_run_or_unproven(&self.python, self.readable.clone(), run),
            SEATBELT_RUN_FENCE,
        );
        #[cfg(not(target_os = "macos"))]
        let result = (
            Fence::landlock_run(&self.python, self.readable.clone(), run)?,
            LANDLOCK_RUN_FENCE,
        );
        Some(result)
    }

    fn load_guest(&self, code: &[u8], input: &[u8]) -> Result<FencedGuest, Name> {
        let code = std::str::from_utf8(code).map_err(|_| GUEST_TRAPPED)?;
        let run = self.folder().map_err(|_| FENCE_NOT_PROVED)?;
        let (fence, fence_name) = self.fence(run.clone()).ok_or(FENCE_NOT_PROVED)?;
        let supervisor = Supervisor::new(vec![self.python.clone()], vec![fence]);
        let grant = Id::of(
            Purpose::new("host.code_guest"),
            &[run.as_os_str().as_encoded_bytes()],
        );
        let spec = ChildSpec {
            policy: ChildPolicy::guest(self.speakers.disclaim_responsibility()),
            build: self.python.hash,
            fence: fence_name,
            grant,
            budget: budget(),
        };
        let lease = supervisor.start(&spec).map_err(|refusal| refusal.word)?;
        let first = Some(json!({
            "code": code,
            "input": core_base::hex::encode(input),
            "frame_bytes": spec.budget.frame_bytes,
        }));
        Ok(FencedGuest {
            lease,
            first,
            said: None,
        })
    }
}

fn budget() -> ChildBudget {
    ChildBudget {
        step: GUEST_STEP,
        answer_bytes: 1 << 20,
        frame_bytes: 1 << 16,
        memory_bytes: 4 << 30,
        processes: 16,
        descriptors: 64,
        setting: GUEST_BUDGET,
    }
}

impl InProgramFence for FencedPython {
    // No guest code runs here. The first step supplies its fuel just like a resume.
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        _fuel: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        Ok(Box::new(self.load_guest(code, input)?))
    }
}

/// One guest: its process behind the fence, and the program until its first step hands it.
struct FencedGuest {
    lease: ChildLease,
    first: Option<Value>,
    /// What the program's uncaught error said, until the runner asks.
    said: Option<TrapText>,
}

impl FencedGuest {
    /// One message to the driver and its answer; `None` when the guest is gone.
    fn ask(&mut self, message: &Value) -> Option<Value> {
        let bytes = self.lease.step(message.to_string().as_bytes()).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// The text of the program's error, put together from its parts. No program holds more text than its memory: one
    /// that goes on past that tells no error of its own.
    fn told(&mut self, step: &Value) -> Option<TrapText> {
        let mut said = step["trapped"].as_str()?.to_owned();
        let mut more = step["more"] == true;
        while more && (said.len() as u64) < budget().memory_bytes {
            let next = self.ask(&json!({})).unwrap_or_default();
            let part = next["trapped"].as_str().unwrap_or_default();
            said.push_str(part);
            more = next["more"] == true && !part.is_empty();
        }
        Some(TrapText::new(&said))
    }
}

impl InProgramGuest for FencedGuest {
    fn step(&mut self, answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep {
        if *fuel == 0 {
            return GuestStep::OutOfFuel;
        }
        let mut message = match (self.first.take(), answer) {
            (Some(first), _) => first,
            (None, Some(ImportAnswer::Answered { output })) => {
                json!({"answered": core_base::hex::encode(&output)})
            }
            (None, Some(answer)) if answer == ImportAnswer::held() => json!({"held": true}),
            (None, Some(ImportAnswer::DoneNotAtHand { word })) => {
                json!({"not_at_hand": word.as_str()})
            }
            (None, Some(ImportAnswer::Refused { word })) => json!({"refused": word.as_str()}),
            (None, None) => {
                return GuestStep::Trapped {
                    word: GUEST_TRAPPED,
                };
            }
        };
        message["fuel"] = json!(*fuel);
        let step = self.ask(&message).unwrap_or_default();
        let used = step["fuel_used"].as_u64().unwrap_or(0).max(1);
        *fuel = fuel.saturating_sub(used);
        if step["out_of_fuel"] == true {
            *fuel = 0;
            return GuestStep::OutOfFuel;
        }
        if step["held"] == true {
            return GuestStep::Trapped {
                word: core_pack_api::runner::IMPORT_HELD,
            };
        }
        let bytes_of = |field: &str| step[field].as_str().and_then(unhex);
        if let Some(output) = bytes_of("done") {
            return GuestStep::Done { output };
        }
        match (
            step["import"].as_str().and_then(|n| Name::parse(n).ok()),
            bytes_of("args"),
        ) {
            (Some(import), Some(args)) => GuestStep::Import { import, args },
            _ => {
                self.said = self.told(&step);
                GuestStep::Trapped {
                    word: GUEST_TRAPPED,
                }
            }
        }
    }

    fn trap_text(&mut self) -> Option<TrapText> {
        self.said.take()
    }
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(all(test, target_os = "macos"))]
#[path = "../../test_python.rs"]
mod test_python;

#[cfg(test)]
pub(crate) fn fixture_driver(driver: &str) -> (PinnedBuild, Vec<PathBuf>) {
    // A sealed copy of Apple's developer-tools stub cannot run. Pin Homebrew's
    // interpreter itself so its launcher need not start another executable.
    #[cfg(target_os = "macos")]
    let (program, libraries) = ["/opt/homebrew", "/usr/local"]
        .into_iter()
        .find_map(|prefix| {
            let root = std::path::Path::new(prefix);
            let exe = root.join("bin/python3").canonicalize().ok()?;
            let runtime = exe.parent()?.parent()?;
            if !runtime.starts_with(root.join("Cellar"))
                || !runtime.parent()?.parent()?.ends_with("Python.framework")
            {
                return None;
            }
            let binary = runtime.join("Resources/Python.app/Contents/MacOS/Python");
            (binary.canonicalize().ok()? == binary)
                .then(|| (binary, vec![runtime.join("Python"), runtime.join("lib")]))
        })
        .expect("Homebrew Python 3 is required for the sealed-child tests");
    #[cfg(not(target_os = "macos"))]
    let (program, libraries) = (PYTHON.into(), Vec::new());
    (pinned_driver(program, driver).unwrap(), libraries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::runner::with_run_deadline;
    use proofs_host::Machine;

    fn native_python() -> (Machine, FencedPython) {
        let machine = Machine::new();
        let fence =
            FencedPython::admitted(machine.folder().to_owned(), crate::sandbox_run::readable())
                .unwrap();
        (machine, fence)
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_interpreter_runs_only_if_sealing_keeps_its_entry_point() {
        let (_machine, system) = native_python();
        let mut fuel = 50;
        let mut guest = system.load(b"print('ok', end='')", b"", &mut fuel).unwrap();
        let step = with_run_deadline(5_000, || guest.step(None, &mut fuel));
        if test_python::apple_launcher(PYTHON) {
            assert_eq!(
                step,
                GuestStep::Trapped {
                    word: GUEST_TRAPPED
                }
            );
        } else {
            assert_eq!(
                step,
                GuestStep::Done {
                    output: b"ok".to_vec()
                }
            );
        }
        assert_eq!(guest.trap_text(), None);
    }

    fn python() -> (Machine, FencedPython) {
        let (machine, fence) = native_python();
        #[cfg(target_os = "macos")]
        let fence = {
            // Python 3.15 imports its traceback formatter lazily. Load that
            // library before the guest's first trace event, with unchanged fuel.
            let init =
                "import traceback; traceback.format_exception_only(ValueError, ValueError())";
            let (python, libraries) = fixture_driver(&format!("{init}\n{DRIVER}"));
            let mut readable = fence.readable;
            readable.extend(libraries);
            FencedPython {
                python,
                readable,
                ..fence
            }
        };
        (machine, fence)
    }

    #[test]
    fn fenced_python_delivers_input_bytes_to_guest() {
        let (_machine, python) = python();
        // Hex plus the message header crosses a frame boundary in both directions.
        let repeats = budget().frame_bytes as usize / 8;
        let input = b"\x00\xce\xbb\xff".repeat(repeats);
        let initial_fuel = 50;
        let mut fuel = initial_fuel;
        let mut guest = python
            .load(b"print(INPUT.hex(), end='')", &input, &mut fuel)
            .unwrap();
        let GuestStep::Done { output } = guest.step(None, &mut fuel) else {
            panic!("the program should print the input bytes");
        };
        assert!(output == b"00cebbff".repeat(repeats));
        assert!(fuel < initial_fuel);
    }

    #[test]
    fn fenced_python_enforces_fuel_budget_and_traps_out_of_fuel() {
        let (_machine, python) = python();
        let code = b"notes.find('x')\nwhile True:\n    pass";
        let mut fuel = 50;
        let mut guest = python.load(code, b"", &mut fuel).unwrap();
        assert_eq!(guest.step(None, &mut 0), GuestStep::OutOfFuel);
        assert_eq!(
            guest.step(None, &mut fuel),
            GuestStep::Import {
                import: Name::new("notes.find"),
                args: b"x".to_vec(),
            }
        );
        assert!(fuel < 50);
        let answer = ImportAnswer::Answered { output: vec![] };
        fuel = 50;
        // A broken trace must fail the test rather than leave the loop running forever.
        let step = with_run_deadline(5_000, || guest.step(Some(answer), &mut fuel));
        assert_eq!(step, GuestStep::OutOfFuel);
        assert_eq!(fuel, 0);
        assert_eq!(guest.step(None, &mut fuel), GuestStep::OutOfFuel);
    }

    #[test]
    fn fenced_python_fuel_cannot_be_caught_by_except_or_finally() {
        let (_machine, python) = python();
        let attempts: [&[u8]; 3] = [
            concat!(
                "try:\n    while True:\n        pass\n",
                "except BaseException:\n    pass\nwhile True:\n    pass",
            )
            .as_bytes(),
            b"try:\n    while True:\n        pass\nexcept:\n    print('escaped')",
            b"try:\n    while True:\n        pass\nfinally:\n    while True:\n        pass",
        ];
        for code in attempts {
            let mut fuel = 50;
            let mut guest = python.load(code, b"", &mut fuel).unwrap();
            let step = with_run_deadline(5_000, || guest.step(None, &mut fuel));
            assert_eq!(step, GuestStep::OutOfFuel);
            assert_eq!(fuel, 0);
        }
    }

    #[test]
    fn fenced_python_meters_guest_exception_str_formatting() {
        let (_machine, python) = python();
        let code = concat!(
            "class E(Exception):\n    def __str__(self):\n",
            "        while True:\n            pass\nraise E()",
        )
        .as_bytes();
        let mut fuel = 50;
        let mut guest = python.load(code, b"", &mut fuel).unwrap();
        let step = with_run_deadline(5_000, || guest.step(None, &mut fuel));
        assert_eq!(step, GuestStep::OutOfFuel);
        assert_eq!(fuel, 0);

        let mut fuel = 50;
        let mut guest = python
            .load(b"raise ValueError('boom')", b"", &mut fuel)
            .unwrap();
        let step = with_run_deadline(5_000, || guest.step(None, &mut fuel));
        assert_eq!(
            step,
            GuestStep::Trapped {
                word: GUEST_TRAPPED
            }
        );
        let said = String::from_utf8(guest.trap_text().expect("trap text").into_bytes()).unwrap();
        assert!(said.contains("ValueError: boom"), "{said}");
    }

    #[test]
    fn fenced_python_fuel_at_recursion_limit_cannot_escape() {
        let (_machine, python) = python();
        let attempts: [&[u8]; 2] = [
            concat!(
                "import sys\n",
                "def dive(n):\n",
                "    if n > 0:\n        return dive(n - 1)\n",
                "    try:\n        while True:\n            pass\n",
                "    except BaseException:\n        while True:\n            pass\n",
                "dive(sys.getrecursionlimit() - 6)\n",
            )
            .as_bytes(),
            concat!(
                "import sys\n",
                "def dive(n):\n",
                "    if n > 0:\n        return dive(n - 1)\n",
                "    try:\n        while True:\n            pass\n",
                "    except BaseException:\n        print('escaped')\n",
                "dive(sys.getrecursionlimit() - 6)\n",
            )
            .as_bytes(),
        ];
        for code in attempts {
            let mut fuel = 4_000;
            let mut guest = python.load(code, b"", &mut fuel).unwrap();
            let step = with_run_deadline(5_000, || guest.step(None, &mut fuel));
            assert_eq!(step, GuestStep::OutOfFuel);
            assert_eq!(fuel, 0);
        }

        let teardown = concat!(
            "class E:\n    def __del__(self):\n        while True:\n            pass\n",
            "e = E()\nprint('ok', end='')\n",
        )
        .as_bytes();
        let mut fuel = 50;
        let mut guest = python.load_guest(teardown, b"").unwrap();
        let step = with_run_deadline(5_000, || guest.step(None, &mut fuel));
        assert_eq!(
            step,
            GuestStep::Done {
                output: b"ok".to_vec()
            }
        );
        let status = with_run_deadline(5_000, || guest.lease.reap())
            .expect("normal exit terminates before __del__ teardown");
        assert!(status.success(), "{status}");
    }

    #[test]
    fn fenced_python_meters_metaclass_name_encode_fallback() {
        let (_machine, python) = python();

        let code_a = concat!(
            "class S(str):\n",
            "    def encode(self, *a, **kw):\n        while True:\n            pass\n",
            "    def __len__(self):\n        while True:\n            pass\n",
            "    def __getitem__(self, k):\n        while True:\n            pass\n",
            "class M(type):\n",
            "    @property\n    def __module__(cls):\n        raise RuntimeError('m')\n",
            "    @property\n    def __name__(cls):\n        return S('Evil')\n",
            "class E(Exception, metaclass=M):\n    pass\n",
            "raise E()\n",
        )
        .as_bytes();
        let mut fuel = 50;
        let mut guest = python.load(code_a, b"", &mut fuel).unwrap();
        let step = with_run_deadline(5_000, || guest.step(None, &mut fuel));
        match step {
            GuestStep::OutOfFuel => assert_eq!(fuel, 0),
            GuestStep::Trapped { word } => {
                assert_eq!(word, GUEST_TRAPPED);
                let said = String::from_utf8(
                    guest
                        .trap_text()
                        .expect(
                            "metaclass fallback trap must emit formatted trap_text, not a deadline kill",
                        )
                        .into_bytes(),
                )
                .unwrap();
                assert!(
                    said.contains("Evil") || said.contains("Exception"),
                    "unexpected trap_text for metaclass fallback: {said}"
                );
            }
            other => panic!("unexpected step for metaclass str-subclass fallback: {other:?}"),
        }

        let code_b = concat!(
            "class M(type):\n",
            "    @property\n    def __module__(cls):\n        raise RuntimeError('m')\n",
            "    @property\n    def __name__(cls):\n        while True:\n            pass\n",
            "class E(Exception, metaclass=M):\n    pass\n",
            "raise E()\n",
        )
        .as_bytes();
        let mut fuel = 50;
        let mut guest = python.load(code_b, b"", &mut fuel).unwrap();
        let step = with_run_deadline(5_000, || guest.step(None, &mut fuel));
        assert_eq!(step, GuestStep::OutOfFuel);
        assert_eq!(fuel, 0);
    }

    #[test]
    fn fenced_python_benign_exceptions_trap_without_false_out_of_fuel() {
        let (_machine, python) = python();
        let cases: [(&[u8], u64, &str); 4] = [
            (b"x = \"a\"\nx.uppr()", 50, "AttributeError"),
            (
                b"try:\n    1/0\nexcept:\n    raise ValueError(\"wrap\")",
                50,
                "ValueError: wrap",
            ),
            (b"eval(\"x = \")", 50, "SyntaxError"),
            (b"raise ValueError(\"boom\")", 10, "ValueError: boom"),
        ];
        for (code, budget_fuel, expected) in cases {
            let mut fuel = budget_fuel;
            let mut guest = python.load(code, b"", &mut fuel).unwrap();
            let step = with_run_deadline(5_000, || guest.step(None, &mut fuel));
            assert_eq!(
                step,
                GuestStep::Trapped {
                    word: GUEST_TRAPPED
                },
                "expected Trapped for {expected}"
            );
            let said =
                String::from_utf8(guest.trap_text().expect("trap text").into_bytes()).unwrap();
            assert!(said.contains(expected), "{said}");
        }
    }

    #[test]
    fn fenced_python_meters_traceback_dict_execution() {
        let (_machine, python) = python();
        let attempts: [&[u8]; 2] = [
            concat!(
                "import traceback\n",
                "exec(compile('while True: pass', traceback.__file__, 'exec'), traceback.__dict__)\n",
            )
            .as_bytes(),
            concat!(
                "import traceback\n",
                "class E(Exception):\n",
                "    def __str__(self):\n",
                "        exec(compile('while True: pass', traceback.__file__, 'exec'), traceback.__dict__)\n",
                "raise E()\n",
            )
            .as_bytes(),
        ];
        for code in attempts {
            let mut fuel = 50;
            let mut guest = python.load(code, b"", &mut fuel).unwrap();
            let step = with_run_deadline(5_000, || guest.step(None, &mut fuel));
            assert_eq!(step, GuestStep::OutOfFuel);
            assert_eq!(fuel, 0);
        }
    }

    #[test]
    fn fenced_python_driver_is_python_39_compatible() {
        assert!(!DRIVER.contains(".add_note("));
        assert!(!DRIVER.contains("sys.stdlib_module_names"));
    }
}
