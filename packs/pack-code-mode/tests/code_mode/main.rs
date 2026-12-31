//! The code mode pack in a real, rooted vault through the base host and the Gate (`proofs-host`), with the base
//! host's in-program runner handed the test's own interpreter (HONEST MEASURE: the real interpreter is the pack
//! `sandbox-runner`'s). The program's imports are verbs of the test client pack (`proofs-test-client`). ONE binary.

mod caller_surface;
mod run_id_view;
mod stored_ends;
mod calls_read;
mod cm6;
mod gate;
mod mend;
mod mend_two;
mod mend_three;
mod owner_sovereign;
mod review_default;

use core_gate::types::{CallAnswer, Receipt};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use pack_code_mode::forms::{self, CodeSource, Execute, GuestInput, RunAnswer, RunNamed};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::verbs;
use proofs_host::{Build, Vault};
use proofs_test_client::forms::{FindArgs, ListArgs, NoteFound, NoteSeen, PutArgs, PutOutput};
use proofs_test_client::verbs as notes;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const TEST: Purpose = Purpose::new("codemode.gate_tests");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

/// The test's interpreter of a script of one call a line, run behind the contract's in-program fence:
/// `list` (notes.note.list), `find <words>` (notes.note.find), `put <text>` (notes.note.put), `call <verb>` (that
/// verb, empty args), `framed` (notes.note.list as a whole input frame that names the place `elsewhere()`), `zeros` (notes.note.list with
/// seven zero bytes as its args), `stop` (traps while `stopping` is set: the stand-in of a stop after the line before). Each
/// line asks its import in order and the next line runs on its answer; the output is one line per call, made from
/// what the answer decodes to, then the guest's input text.
#[derive(Default)]
pub struct Script {
    pub loaded: AtomicUsize,
    /// While set, a `stop` line traps.
    pub stopping: AtomicBool,
    /// While set, the program is the changed one: its second call is `list` whatever the second line says.
    pub changed: AtomicBool,
    /// The bytes of every answer the guests were handed, in order.
    pub handed: Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
}

struct ScriptGuest {
    lines: Vec<String>,
    next: usize,
    calls: usize,
    asked: Option<String>,
    out: Vec<String>,
    input: String,
    stopping: bool,
    changed: bool,
    handed: Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
}

impl InProgramFence for Script {
    fn load(&self, code: &[u8], input: &[u8], _fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        self.loaded.fetch_add(1, Ordering::SeqCst);
        let code = std::str::from_utf8(code).map_err(|_| Name::new("test.not_text"))?;
        let input = forms::read::<GuestInput>(input).ok_or(Name::new("test.not_a_guest_input"))?;
        Ok(Box::new(ScriptGuest {
            // A line may stand as a Python comment (`# list`): the handed programs of the doors are so written, so they
            // clear the screen; the stand-in reads its ops from them, and skips an interpreter line (`#!`) as Python does.
            lines: code.lines().filter(|l| !l.starts_with("#!")).map(|l| l.strip_prefix("# ").unwrap_or(l).to_owned()).filter(|l| !l.trim().is_empty()).collect(),
            next: 0,
            calls: 0,
            asked: None,
            out: Vec::new(),
            input: String::from_utf8_lossy(&input.input).into_owned(),
            stopping: self.stopping.load(Ordering::SeqCst),
            changed: self.changed.load(Ordering::SeqCst),
            handed: self.handed.clone(),
        }))
    }
}

impl InProgramGuest for ScriptGuest {
    fn step(&mut self, answer: Option<ImportAnswer>, _fuel: &mut u64) -> GuestStep {
        if let (Some(answer), Some(asked)) = (answer, self.asked.take()) {
            if let ImportAnswer::Answered { output } = &answer {
                self.handed.lock().expect("the handed answers").push(output.clone());
            }
            self.out.push(match answer {
                ImportAnswer::Answered { output } => match asked.as_str() {
                    "list" => format!("list {}", decode::<Vec<NoteSeen>>(&output).map_or("unreadable".into(), |n| n.iter().map(|n| n.text.clone()).collect::<Vec<_>>().join("+"))),
                    "find" => format!("find {}", decode::<Vec<NoteFound>>(&output).map_or("unreadable".into(), |n| n.len().to_string())),
                    "put" => format!("put {}", decode::<PutOutput>(&output).map_or("unreadable".into(), |p| p.bytes.to_string())),
                    other => format!("{other} answered {} bytes", output.len()),
                },
                ImportAnswer::DoneNotAtHand { word } => format!("{asked} done, not at hand: {word}"),
                ImportAnswer::Refused { word } => format!("{asked} refused {word}"),
            });
        }
        while let Some(line) = self.lines.get(self.next).cloned() {
            self.next += 1;
            let (op, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
            if op == "fuel" {
                if self.stopping {
                    return GuestStep::OutOfFuel;
                }
                continue;
            }
            if op == "stop" {
                if self.stopping {
                    return GuestStep::Trapped { word: Name::new("test.stopped") };
                }
                continue;
            }
            self.calls += 1;
            let op = if self.changed && self.calls == 2 { "list" } else { op };
            let (import, args) = match op {
                "list" => (notes::LIST, encode(&ListArgs { count: None })),
                "find" => (notes::FIND, encode(&FindArgs { words: rest.into(), count: None })),
                "put" => (notes::PUT, encode(&PutArgs { text: rest.into() })),
                "call" => (Name::parse(rest).expect("a verb's name"), Vec::new()),
                // A whole input frame the program wrote itself: `notes.note.list` naming the place `elsewhere()`.
                "framed" => (notes::LIST, core_pack_api::ActInput { place: Some(elsewhere()), args: encode(&ListArgs { count: None }), ..Default::default() }.encode()),
                // Seven zero bytes: postcard reads them as an empty input frame, so a sniffing bridge would drop them.
                "zeros" => (notes::LIST, vec![0u8; 7]),
                _ => return GuestStep::Trapped { word: Name::new("test.no_such_line") },
            };
            self.asked = Some(op.to_owned());
            return GuestStep::Import { import, args };
        }
        self.out.push(format!("input {}", self.input));
        GuestStep::Done { output: self.out.join("\n").into_bytes() }
    }
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    postcard::from_bytes(bytes).ok()
}

fn encode<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// A rooted vault with the test client pack and this one, each installed with the core's verb and a tick, and the
/// host's in-program runner handed `script`. Nobody has set `codemode.outside_code.review`.
fn vault_with_the_key_never_set(script: &Arc<Script>) -> Vault {
    let build = Build::default()
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_in_program_runner(runner::FENCE_IN_PROGRAM, script.clone());
    let mut vault = Vault::open(build);
    vault.install(&proofs_test_client::declaration());
    vault.install(&pack_code_mode::declaration());
    vault
}

/// The Owner explicitly turns review off. Tests of review can turn it on again with [`review_on`].
pub fn vault_with(script: &Arc<Script>) -> Vault {
    let mut vault = vault_with_the_key_never_set(script);
    review(&mut vault, false);
    vault
}

fn review(vault: &mut Vault, on: bool) {
    let set = core_gate::core_body::part_a::setting::SET;
    proofs_host::done(vault.set(None, pack_code_mode::keys::OUTSIDE_CODE_REVIEW, core_pack_api::decls::setting::Value::Bool(on)), &set);
}

/// The Owner turns `codemode.outside_code.review` on (it is off by default) with the core's own `setting.set`.
pub fn review_on(vault: &mut Vault) {
    review(vault, true);
}

/// The Owner grants `powers` to the pack holder at `home()` with `grant.give` (CHOICE[CMODE-2]).
/// The Gate still judges nested calls under the caller's authority, not the pack's Grant.
pub fn give_the_pack(vault: &mut Vault, powers: &[Name]) {
    use core_pack_api::decls::grant::{Reach, pack_holder};
    vault.give(pack_holder(&pack_code_mode::PACK), None, powers, Reach::At(home()));
}

/// The arguments of `codemode.execute` for code handed in with the call (outside code, whatever its label), with
/// these imports. Each line is written as a Python comment, so the program clears the screen every outside program
/// passes (a Python program that does nothing); the test's interpreter reads its ops from the comments.
pub fn program(code: &str, imports: &[Name]) -> Execute {
    let code = code.lines().map(|line| format!("# {line}")).collect::<Vec<_>>().join("\n");
    Execute {
        code,
        input: b"marker-input-kestrel".to_vec(),
        imports: imports.to_vec(),
        source: CodeSource::Vault,
        framed: Vec::new(),
        language: ProgramLanguage::Python,
    }
}

pub fn reads_and_write() -> Vec<Name> {
    vec![notes::LIST, notes::FIND, notes::PUT]
}

pub fn run_named(run: Id) -> RunNamed {
    RunNamed { run }
}

pub fn answer_of(answer: CallAnswer) -> RunAnswer {
    let (bytes, _) = proofs_host::done(answer, &verbs::EXECUTE);
    proofs_host::decode(&bytes)
}

pub fn word(answer: CallAnswer) -> Name {
    proofs_host::refused(answer).word
}

/// Every receipt the vault holds.
pub fn receipts(vault: &mut Vault) -> Vec<Receipt> {
    let rows = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == core_gate::kinds::TABLE_RECEIPT)
        .filter_map(|(_, row)| row.read_in_form::<Receipt>().ok())
        .collect();
    vault.reopen();
    rows
}

pub fn text(answer: &RunAnswer) -> String {
    String::from_utf8_lossy(&answer.output).into_owned()
}
