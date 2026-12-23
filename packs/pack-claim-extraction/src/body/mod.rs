//! The compiled body of the extract pack. Every entry is called by the Gate with one context, a view the Gate
//! narrowed and the input's frame, and answers output bytes and a `Batch`. The power was judged before it runs.

mod candidates;
mod hints;
pub(crate) mod imported;
mod model_reading;
pub(crate) mod owed;
pub(crate) mod reads;

use crate::declaration::declaration;
use crate::forms::Speaker;
use crate::{hooks, kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{KindDecl, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub use model_reading::{EXTRACTOR_FILE, EXTRACTOR_TEXT};

/// The compiled body. It holds its own declaration, so the defaults of its keys are read from the one source.
#[derive(Clone, Debug)]
pub struct ExtractBody {
    declaration: Declaration,
    pin: Pin,
}

impl ExtractBody {
    pub fn new() -> ExtractBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ExtractBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the declaration this body is made from holds its kinds")
    }

    /// The verb's own form: the frame read as the verb's declaration says, then its `args`, read exactly (bytes
    /// after the form are refused: no text or value of the caller's own rides along).
    fn args_of<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        let unreadable = || Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form"));
        match postcard::take_from_bytes::<T>(&frame.args) {
            Ok((value, [])) => Ok(value),
            _ => Err(unreadable()),
        }
    }

    /// A Setting in force, as the Gate handed it; a key not handed reads as its default, a value of another type as
    /// its strictest.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key).expect("a key the body reads is declared");
        match cx.settings.get(key) {
            Some(v) if std::mem::discriminant(v) == std::mem::discriminant(&decl.default) => v.clone(),
            Some(_) => decl.strictest.clone(),
            None => decl.default.clone(),
        }
    }

    fn setting_int(&self, cx: &ActContext, key: &Name) -> i64 {
        self.setting(cx, key).as_int().unwrap_or(0)
    }

    /// The speakers `extract.speakers` admits; not set, every one of them.
    fn admitted(&self, cx: &ActContext) -> Vec<Speaker> {
        match cx.settings.get(&crate::keys::SPEAKERS) {
            None | Some(Value::Absent) => imported::EVERY_SPEAKER.to_vec(),
            Some(Value::List(items)) => {
                let words = items.iter().filter_map(Value::as_text);
                words.filter_map(Speaker::from_word).collect()
            }
            Some(_) => Vec::new(),
        }
    }
}

impl Default for ExtractBody {
    fn default() -> ExtractBody {
        ExtractBody::new()
    }
}

impl CompiledBody for ExtractBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
        vec![(EXTRACTOR_FILE, EXTRACTOR_TEXT.as_bytes())]
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::SCREEN {
            self.screen(cx, self.args_of(name, cx, input)?)
        } else if name == &verbs::PHRASE_READ {
            self.phrase_read(cx, self.args_of(name, cx, input)?)
        } else if name == &verbs::CANDIDATES {
            self.candidates(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::OWED_PAGE {
            self.owed_page(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::OWED_DONE {
            self.owed_mark(cx, view, core, self.args_of(name, cx, input)?, true)
        } else if name == &verbs::OWED_REOPEN {
            self.owed_mark(cx, view, core, self.args_of(name, cx, input)?, false)
        } else if name == &verbs::HINT_PUT {
            self.hint_put(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::HINT_DROP {
            self.hint_drop(cx, view, core, self.args_of(name, cx, input)?)
        } else if name == &verbs::SWEEP {
            self.sweep(cx, view, core, input)
        } else {
            Err(no_such_entry(name))
        }
    }

    /// The Gate asks before it holds an act: a frame whose `args` do not read EXACTLY as the verb's input form is
    /// refused, never frozen in an ask (the same reading as `args_of`, bytes past the form refused).
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        fn exact<T: DeserializeOwned>(args: &[u8]) -> bool {
            matches!(postcard::take_from_bytes::<T>(args), Ok((_, [])))
        }
        let Ok(frame) = postcard::from_bytes::<core_pack_api::ActInput>(input) else { return false };
        let args = frame.args.as_slice();
        if verb == &verbs::CANDIDATES {
            exact::<crate::forms::CandidatesAsked>(args)
        } else if verb == &verbs::OWED_DONE || verb == &verbs::OWED_REOPEN {
            exact::<crate::forms::SpansNamed>(args)
        } else if verb == &verbs::HINT_PUT {
            exact::<crate::forms::HintsAsked>(args)
        } else if verb == &verbs::HINT_DROP {
            exact::<crate::forms::HintNamed>(args)
        } else {
            true
        }
    }

    /// The two hooks after `consolidate.settle` enqueue nothing yet: that pack has published no answer form to read
    /// the landed claims and held candidates from (NAMES[memory-consolidation]); see NOTES.md, sentence 5.
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook == &hooks::HINTS_AFTER_SETTLE || hook == &hooks::READ_AFTER_SETTLE {
            Ok(Vec::new())
        } else {
            Err(no_such_entry(hook))
        }
    }
}

impl Speaker {
    /// The word of this speaker in `extract.speakers`.
    pub const fn word(self) -> &'static str {
        match self {
            Speaker::Person => "person",
            Speaker::Agent => "agent",
            Speaker::Counterparty => "counterparty",
            Speaker::System => "system",
            Speaker::Tool => "tool",
            Speaker::Injected => "injected",
            Speaker::Unknown => "unknown",
        }
    }

    pub fn from_word(word: &str) -> Option<Speaker> {
        [Speaker::Person, Speaker::Agent, Speaker::Counterparty, Speaker::System, Speaker::Tool, Speaker::Injected, Speaker::Unknown]
            .into_iter()
            .find(|s| s.word() == word)
    }
}

/// What Memory's moves are told of the writer: the proved writer when the Gate names it, else the actor as outside
/// (no person is claimed).
fn write_context(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at }
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

fn done<T: Serialize>(output: &T) -> Answer {
    Answer { output: encode(output), ..Answer::default() }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the extract pack has no verb, job or hook {name}"))
}

fn not_eligible(what: impl std::fmt::Display) -> Refusal {
    Refusal::new(words::NOT_ELIGIBLE, format!("{what}"))
}

/// The kinds it keeps, by name, for the modules.
fn owed_kind(body: &ExtractBody) -> &KindDecl {
    body.kind(&kinds::OWED)
}

fn turn_of_kind(body: &ExtractBody) -> &KindDecl {
    body.kind(&kinds::TURN_OF)
}

fn recheck_at_kind(body: &ExtractBody) -> &KindDecl {
    body.kind(&kinds::RECHECK_AT)
}

fn hint_kind(body: &ExtractBody) -> &KindDecl {
    body.kind(&kinds::HINT)
}
