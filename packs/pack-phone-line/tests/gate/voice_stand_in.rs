//! A stand-in of `voice` (not landed), built from its names page (`shared/names/voice.md` as of bd81f25e) and from
//! nothing else: `voice.session` is a write of class reversible work, undo one-way, effect
//! `voice.sound_handed_out` (unguarded), its answer not kept, shown to the frame's audience; a `Start` with no
//! state answers `SessionParts { state, parts: [] }` (the state is the stand-in's own bytes: the call's act id). It
//! keeps the audience it was handed in a row, so a test can see who the run was shown to. A part that is not a
//! `Start` with no state is refused `voice.not_started`, as the page says.
// NAMES[voice]: the sentences that need the real `voice` stay NOT PASSED ("waits for voice's landing").

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, Audience, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, ShownTo, Undo, VerbDecl, Version, read_input};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("voice");
pub const SESSION: Name = Name::new("voice.session");
pub const STARTED: Name = Name::new("voice.started");
const SOUND: Name = Name::new("voice.sound_handed_out");
const NOT_STARTED: Name = Name::new("voice.not_started");

/// The page's `SessionParts`, with `parts` empty (its `PartOut` is not spelt: no part is handed out at a start).
#[derive(Serialize)]
struct SessionParts {
    state: Vec<u8>,
    parts: Vec<()>,
}

/// What the stand-in keeps of a start: who the run was shown to, and the rate it was asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub audience: Vec<Audience>,
    pub sample_rate: u32,
}

pub struct Voice(Declaration);

pub fn voice() -> (Declaration, Voice) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(STARTED, STARTED, Shape::Table)];
    d.effects = vec![EffectDecl { name: SOUND, guarded: false }];
    let session = VerbDecl::write(SESSION, Name::new("voice.form.session_part"), Name::new("voice.form.session_parts"), REVERSIBLE_WORK, Undo::OneWay, &[SOUND]);
    d.verbs = vec![VerbDecl { answer_not_kept: true, shows_to: ShownTo::Input { people: true, contacts: true }, ..session }];
    d.words.error_words = vec![NOT_STARTED];
    (d.clone(), Voice(d))
}

impl CompiledBody for Voice {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame = read_input(&self.0.verbs[0], &cx.place, input)?;
        // `SessionPart { state: None, at_ms, part: Start(CallStart { sample_rate, .. }) }`: 0, a varint, 0, then the rate.
        let (state, rest) = postcard::take_from_bytes::<Option<Vec<u8>>>(&frame.args).map_err(|_| Refusal::new(NOT_STARTED, "no part"))?;
        let (_at_ms, rest) = postcard::take_from_bytes::<u64>(rest).map_err(|_| Refusal::new(NOT_STARTED, "no part"))?;
        let (variant, rest) = postcard::take_from_bytes::<u32>(rest).map_err(|_| Refusal::new(NOT_STARTED, "no part"))?;
        if state.is_some() || variant != 0 {
            return Err(Refusal::new(NOT_STARTED, "a part with no state that is not Start, or a Start with a state"));
        }
        let (sample_rate, _) = postcard::take_from_bytes::<u32>(rest).map_err(|_| Refusal::new(NOT_STARTED, "no start"))?;
        let kept = Started { audience: frame.audience, sample_rate };
        let row = Draft::of(RowKey::by_id(STARTED, cx.act), STARTED, cx.place, &kept);
        let parts = SessionParts { state: cx.act.as_bytes().to_vec(), parts: Vec::new() };
        Ok(Answer { output: postcard::to_allocvec(&parts).expect("plain data"), batch: Batch::new().put(row), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
