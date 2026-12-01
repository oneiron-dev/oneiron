//! The example of a filler that is asked by an entry that HEARS (needs G1 and G2 together): `label-maker` fills the
//! `labels` pack's port and makes a label from the length of a note's text. Its entry is a read: it never waits, so
//! the entry that hears, which is never held, can lean on it.

use super::labels::{Made, MakeRequest, port};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version};

pub const PACK: Name = Name::new("label-maker");
/// The entry that fills `labels.maker_port.make`.
pub const MAKE: Name = Name::new("label-maker.make");
pub const SHORT: Name = Name::new("label-maker.short");
pub const LONG: Name = Name::new("label-maker.long");
const UNREADABLE: Name = Name::new("label-maker.unreadable");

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
    LabelMakerBody
}

pub struct LabelMakerBody;

impl CompiledBody for LabelMakerBody {
    fn pin(&self) -> Pin {
        declaration().pin()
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
