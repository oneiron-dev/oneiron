//! A stand-in for the machine's model runtime behind `asr.runtime`. The brief has a HOST fill the port (need
//! ASR-N1); the core lets only a pack fill a port inside the vault today, so this pack stands where the host will.
//! It answers in the port's own forms: a decode is the text of the base, or of the base with the adapter it names.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version, read_input};
use pack_personal_asr::forms::names as form;
use pack_personal_asr::forms::{DecodeAsked, Decoded, RuntimeDescribed};
use pack_personal_asr::ports;

pub const PACK: Name = Name::new("runtime-stand-in");
pub const DECODE: Name = Name::new("runtime-stand-in.decode");
pub const DESCRIBE: Name = Name::new("runtime-stand-in.describe");

/// The one base this stand-in runs.
pub const BASE: &str = "stand-in-base-ja-en";
/// What it writes for any audio: with the stock base, and with an adapter.
pub const STOCK_WORDS: &str = "stock-words-41c2";
pub const TUNED_WORDS: &str = "tuned-words-8e07";
/// The adapters a test's trainer returns, and what the base writes with each: the first adds a word to what was
/// said, the second writes what was said, the third writes what the stock base writes and a word more.
pub const ADAPTER_ONE: &[u8] = b"adapter-bytes-one";
pub const ADAPTER_TWO: &[u8] = b"adapter-bytes-two";
pub const ADAPTER_THREE: &[u8] = b"adapter-bytes-three";
/// What the person said in every held-out clip of the tests, as they corrected it.
pub const SAID: &str = "termzq tuned-words-8e07";

fn decoded_with(adapter: Option<core_pack_api::rows::store::BlobHash>) -> String {
    use core_pack_api::rows::store::BlobHash;
    match adapter {
        None => STOCK_WORDS.to_string(),
        Some(hash) if hash == BlobHash::of(ADAPTER_ONE) => format!("{SAID} uh"),
        Some(hash) if hash == BlobHash::of(ADAPTER_TWO) => SAID.to_string(),
        Some(hash) if hash == BlobHash::of(ADAPTER_THREE) => format!("{STOCK_WORDS} uh"),
        Some(_) => TUNED_WORDS.to_string(),
    }
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![
        VerbDecl::read(DECODE, form::DECODE_ASKED, form::DECODED).filling(ports::RUNTIME, ports::RUNTIME_DECODE),
        VerbDecl::read(DESCRIBE, form::NOTHING, form::RUNTIME_DESCRIBED).filling(ports::RUNTIME, ports::RUNTIME_DESCRIBE),
    ];
    d.ports_filled = vec![ports::RUNTIME];
    d.grant_asked.powers = [DECODE, DESCRIBE].into_iter().collect();
    d.words.error_words = vec![Name::new("runtime-stand-in.unreadable")];
    d
}

pub struct Runtime {
    declaration: Declaration,
}

pub fn body() -> Runtime {
    Runtime { declaration: declaration() }
}

impl CompiledBody for Runtime {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("runtime-stand-in.unreadable"), "the request does not read as the port's form");
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name).ok_or_else(unreadable)?;
        let args = read_input(verb, &cx.place, input)?.args;
        let output = if name == &DESCRIBE {
            postcard::to_allocvec(&RuntimeDescribed { bases: vec![BASE.to_string()] })
        } else {
            let asked: DecodeAsked = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            if asked.base != BASE {
                return Err(unreadable());
            }
            postcard::to_allocvec(&Decoded { text: decoded_with(asked.adapter), took_ms: 1 })
        };
        Ok(Answer { output: output.expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(Name::new("runtime-stand-in.unreadable"), format!("{hook} is no hook")))
    }
}
