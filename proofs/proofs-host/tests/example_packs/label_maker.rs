//! The example of a filler that is asked by an entry that HEARS (needs G1 and G2 together): `label-maker` fills the
//! `labels` pack's port and makes a label from the length of a note's text. Its entry is a read: it never waits, so
//! the entry that hears, which is never held, can lean on it.

use super::labels::{Made, MakeRequest, port};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};

pub const PACK: Name = Name::new("label-maker");
/// The entry that fills `labels.maker_port.make`.
pub const MAKE: Name = Name::new("label-maker.make");
pub const SHORT: Name = Name::new("label-maker.short");
pub const LONG: Name = Name::new("label-maker.long");
const UNREADABLE: Name = Name::new("label-maker.unreadable");
const EFFECT_MADE: Name = Name::new("label-maker.made");

/// A text of this many bytes or more is long.
pub const LONG_FROM: u64 = 20;

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(MAKE, port::FORM_REQUEST, port::FORM_MADE).filling(port::MAKER, port::MAKE)];
    d.ports_filled = vec![port::MAKER];
    d.grant_asked.powers = [MAKE].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d
}

pub fn body() -> LabelMakerBody {
    LabelMakerBody(declaration())
}

/// The same pack with its entry declared as a WRITE of this class (it still writes no row): for the tests of what
/// an entry that hears may lean on. The body of such a declaration is [`body_of`] it.
pub fn declaration_with_an_entry_of(class: Name, undo: Undo) -> Declaration {
    let mut d = declaration();
    d.effects = vec![EffectDecl { name: EFFECT_MADE, guarded: false }];
    d.verbs = vec![VerbDecl::write(MAKE, port::FORM_REQUEST, port::FORM_MADE, class, undo, &[EFFECT_MADE]).filling(port::MAKER, port::MAKE)];
    d
}

pub fn body_of(declaration: Declaration) -> LabelMakerBody {
    LabelMakerBody(declaration)
}

/// The body keeps the declaration it was built with: its pin is that declaration's.
pub struct LabelMakerBody(Declaration);

impl CompiledBody for LabelMakerBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = |_| Refusal::new(UNREADABLE, "the request does not read as the port's form");
        let request: MakeRequest = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(unreadable)?.args).map_err(unreadable)?;
        let labels = request.bytes.iter().map(|bytes| if *bytes >= LONG_FROM { LONG } else { SHORT }).collect();
        Ok(Answer { output: postcard::to_allocvec(&Made { labels }).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
