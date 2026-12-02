//! Another filler of the hub's slot: it writes the same words for any audio and counts, in a row of its own keyed by
//! the model asked for, every request it was handed. It stands for whatever else the vault transcribes with (when
//! this pack's offer is not ready for the caller), and for a teacher model, here or outside.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{CallKind, Finish, ModelHere, Part, SlotAnswer, SlotDescribed, SlotRequest, Terminal};
use pack_model_routing::port;

pub const PACK: Name = Name::new("other-asr");
const SERVE: Name = Name::new("other-asr.serve");
const DESCRIBE: Name = Name::new("other-asr.describe");
pub const MODEL: &str = "other-asr-model";
/// The teacher's model when its provider runs on this machine; one with a host is asked as `MODEL`.
pub const TEACHER_HERE: &str = "teacher-here-model";
pub const WORDS: &str = "other-offer-words-27aa";
/// The table of its counts: key = the model asked for, body = how many requests.
pub const ASKED: Name = Name::new("other-asr.asked");
const ROWS: Name = Name::new("other-asr.rows");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(ASKED, ASKED, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let mut serve = VerbDecl::write(SERVE, form::SLOT_REQUEST, form::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[ROWS]).filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![
        serve,
        VerbDecl::read(DESCRIBE, form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE),
    ];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [SERVE, DESCRIBE].into_iter().collect();
    d.words.error_words = vec![Name::new("other-asr.unreadable")];
    d
}

pub struct Other(Declaration);

pub fn body() -> Other {
    Other(declaration())
}

impl CompiledBody for Other {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &DESCRIBE {
            let models = [MODEL, TEACHER_HERE].map(|model| ModelHere { model: model.into(), ready: true, kinds: vec![CallKind::Transcribe] }).to_vec();
            let output = postcard::to_allocvec(&SlotDescribed { models, serve_keeps_no_answer: true }).expect("plain data");
            return Ok(Answer { output, ..Answer::default() });
        }
        let unreadable = || Refusal::new(Name::new("other-asr.unreadable"), "the request does not read as the slot's form");
        let verb = self.0.verbs.iter().find(|v| &v.name == name).ok_or_else(unreadable)?;
        let request: SlotRequest = postcard::from_bytes(&read_input(verb, &cx.place, input)?.args).map_err(|_| unreadable())?;
        let key = RowKey::new(ASKED, request.model.into_bytes());
        let count = view.get(&key).and_then(|row| row.read::<u64>()).unwrap_or(0) + 1;
        let terminal = Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None };
        let output = postcard::to_allocvec(&SlotAnswer::Served { parts: vec![Part::Text { text: WORDS.into(), signature: None }], terminal }).expect("plain data");
        Ok(Answer { output, batch: Batch::new().put(Draft::of(key, ASKED, cx.place, &count)), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
