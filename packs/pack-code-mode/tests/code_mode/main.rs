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
use proofs_host::{Build, Vault, decode};
use proofs_host::models::encode;
use proofs_test_client::forms::{FindArgs, ListArgs, NoteFound, NoteSeen, PutArgs, PutOutput};
use proofs_test_client::verbs as notes;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const TEST: Purpose = Purpose::new("codemode.gate_tests");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

// Tests pass Python comments through the real screen. The fence interprets
// those comments as a fixed list of imports, never as Python.
#[derive(Default)]
struct Script {
    loaded: AtomicUsize,
    stopping: AtomicBool,
    changed: AtomicBool,
    handed: Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
}

struct ScriptGuest {
    steps: std::vec::IntoIter<(&'static str, GuestStep)>,
    asked: &'static str,
    input: Vec<u8>,
    out: Vec<String>,
    handed: Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
}

impl InProgramFence for Script {
    fn load(&self, code: &[u8], input: &[u8], _: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        self.loaded.fetch_add(1, Ordering::SeqCst);
        let stopping = self.stopping.load(Ordering::SeqCst);
        let changed = self.changed.load(Ordering::SeqCst);
        let mut steps = Vec::new();
        for line in std::str::from_utf8(code).unwrap().lines() {
            let line = line.strip_prefix("# ").unwrap_or(line);
            let (op, rest) = line.split_once(' ').unwrap_or((line, ""));
            let op = if changed && steps.len() == 1 { "list" } else { op };
            let call = |import, args| GuestStep::Import { import, args };
            steps.push(match op {
                "" => continue,
                "stop" | "fuel" if !stopping => continue,
                "stop" => ("stop", GuestStep::Trapped { word: Name::new("test.stopped") }),
                "fuel" => ("fuel", GuestStep::OutOfFuel),
                "list" => ("list", call(notes::LIST, encode(&ListArgs { count: None }))),
                "find" => ("find", call(notes::FIND, encode(&FindArgs { words: rest.into(), count: None }))),
                "put" => ("put", call(notes::PUT, encode(&PutArgs { text: rest.into() }))),
                "call" => ("call", call(Name::parse(rest).unwrap(), vec![])),
                _ => panic!("unknown script line {line}"),
            });
        }
        let guest: GuestInput = forms::read(input).unwrap();
        Ok(Box::new(ScriptGuest {
            steps: steps.into_iter(), input: guest.input, asked: "", out: vec![],
            handed: self.handed.clone(),
        }))
    }
}

impl InProgramGuest for ScriptGuest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        let asked = self.asked;
        if let Some(answer) = answer {
            let value = match answer {
                ImportAnswer::Answered { output } => {
                    let value = match asked {
                        "list" => {
                            let rows: Vec<NoteSeen> = decode(&output);
                            rows.into_iter().map(|n| n.text).collect::<Vec<_>>().join("+")
                        }
                        "find" => decode::<Vec<NoteFound>>(&output).len().to_string(),
                        "put" => decode::<PutOutput>(&output).bytes.to_string(),
                        _ => panic!("unexpected answer to {asked}"),
                    };
                    self.handed.lock().unwrap().push(output);
                    value
                }
                ImportAnswer::Refused { word } => format!("refused {word}"),
                ImportAnswer::DoneNotAtHand { word } => panic!("missing answer to {asked}: {word}"),
            };
            self.out.push(format!("{asked} {value}"));
        }
        if let Some((asked, step)) = self.steps.next() {
            self.asked = asked;
            return step;
        }
        self.out.push(format!("input {}", std::str::from_utf8(&self.input).unwrap()));
        GuestStep::Done { output: self.out.join("\n").into_bytes() }
    }
}

fn vault_with_the_key_never_set(script: Arc<dyn InProgramFence>) -> Vault {
    let build = Build::default()
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_in_program_runner(runner::FENCE_IN_PROGRAM, script.clone())
        .with_in_program_runner(runner::FENCE_JS_IN_PROGRAM, script);
    let mut vault = Vault::open(build);
    vault.install(&proofs_test_client::declaration());
    vault.install(&pack_code_mode::declaration());
    vault
}

fn vault_with<F: InProgramFence + 'static>(script: &Arc<F>) -> Vault {
    let mut vault = vault_with_the_key_never_set(script.clone());
    set_review(&mut vault, false);
    vault
}

fn set_review(vault: &mut Vault, on: bool) {
    let set = core_gate::core_body::part_a::setting::SET;
    use core_pack_api::decls::setting::Value;
    let answer = vault.set(None, pack_code_mode::keys::OUTSIDE_CODE_REVIEW, Value::Bool(on));
    proofs_host::done(answer, &set);
}

fn scripted() -> (Vault, Arc<Script>) {
    let script = Arc::new(Script::default());
    (vault_with(&script), script)
}

fn runner_with(vault: &mut Vault, powers: &[Name]) -> proofs_host::LetIn {
    use core_pack_api::decls::grant::{Holder, Reach};
    let member = vault.let_in("runner", None);
    vault.give(Holder::person(member.person), None, powers, Reach::At(home()));
    member
}

fn give_the_pack(vault: &mut Vault, powers: &[Name]) {
    use core_pack_api::decls::grant::{Reach, pack_holder};
    vault.give(pack_holder(&pack_code_mode::PACK), None, powers, Reach::At(home()));
}

fn program(code: &str, imports: &[Name]) -> Execute {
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

fn reads_and_write() -> Vec<Name> {
    vec![notes::LIST, notes::FIND, notes::PUT]
}

fn run_named(run: Id) -> RunNamed {
    RunNamed { run }
}

fn word(answer: CallAnswer) -> Name {
    proofs_host::refused(answer).word
}

fn receipts(vault: &mut Vault) -> Vec<Receipt> {
    vault.rows_and_reopen()
        .into_iter()
        .filter(|(k, _)| k.table == core_gate::kinds::TABLE_RECEIPT)
        .map(|(_, row)| row.read_in_form::<Receipt>().unwrap())
        .collect()
}

fn text(answer: &RunAnswer) -> String {
    String::from_utf8_lossy(&answer.output).into_owned()
}

fn from_record(key: &core_pack_api::rows::store::RowKey) -> Execute {
    let record = Id::from_stored(&key.key).unwrap();
    Execute { source: CodeSource::Record { record }, ..program("", &[notes::LIST]) }
}
