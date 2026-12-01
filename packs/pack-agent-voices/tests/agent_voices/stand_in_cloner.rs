//! A small filler of `agentvoice.cloner` for the tests: a stand-in for a speech wire's clone rows (the filler is
//! `model-wire`'s and is not built yet). It keeps "the provider's" voices as rows of its own, keyed by the act id the
//! make names, so a test counts the makes at the provider and a look-up finds a voice by that id, as ElevenLabs'
//! `GET /v1/voices` and Cartesia's voice list let a wire find a voice it made (the old wire, `hosted_tts.rs`).
//! The forms are spelt here from `NAMES.md`, field by field, as a filler does.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_agent_voices::forms::{CloneDelete, CloneDeleted, CloneLook, CloneMade, CloneMake, CloneSeen, TargetState};
use pack_agent_voices::port;

pub const STAND_IN: Name = Name::new("cloner-stand-in");
pub const TABLE_VOICES: Name = Name::new("cloner-stand-in.voices");
const MAKE: Name = Name::new("cloner-stand-in.make");
const LOOK: Name = Name::new("cloner-stand-in.look");
const DELETE: Name = Name::new("cloner-stand-in.delete");
const ROWS: Name = Name::new("cloner-stand-in.voice_rows");
const UNREADABLE: Name = Name::new("cloner-stand-in.unreadable");

/// One voice "at the provider": the id it answers and how many clips it was made from.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProviderVoice {
    pub provider_voice_id: String,
    pub clips: u32,
}

/// How the stand-in answers a make: at once with the voice (verified or awaiting the provider's own verification),
/// or as a wire whose request has not left yet (making, no id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answers {
    AtOnce(TargetState),
    NotYet,
}

pub struct StandIn {
    declaration: Declaration,
    answers: Answers,
}

pub fn stand_in(answers: Answers) -> (Declaration, StandIn) {
    let mut d = Declaration::new(STAND_IN, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(TABLE_VOICES, TABLE_VOICES, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(MAKE, port::FORM_MAKE_REQUEST, port::FORM_MADE, classes::OUTBOUND_SEND, Undo::OneWay, &[ROWS]).filling(port::CLONER, port::MAKE),
        VerbDecl::read(LOOK, port::FORM_LOOK_REQUEST, port::FORM_SEEN).filling(port::CLONER, port::LOOK),
        VerbDecl::write(DELETE, port::FORM_DELETE_REQUEST, port::FORM_DELETED, classes::OUTBOUND_SEND, Undo::OneWay, &[ROWS]).filling(port::CLONER, port::DELETE),
    ];
    d.ports_filled = vec![port::CLONER];
    d.grant_asked.powers = [MAKE, LOOK, DELETE].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), StandIn { declaration: d, answers })
}

fn voice_key(act: Id) -> RowKey {
    RowKey::by_id(TABLE_VOICES, act)
}

fn provider_id(act: Id) -> String {
    format!("stand-in-voice-{}", act.short())
}

impl CompiledBody for StandIn {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the request does not read as the port's form");
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let out = |value: &dyn erased::Encode, batch: Batch| Ok(Answer { output: value.encode(), batch, ..Answer::default() });
        if name == &MAKE {
            let make: CloneMake = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            let voice = ProviderVoice { provider_voice_id: provider_id(make.act), clips: make.clips.len() as u32 };
            let batch = Batch::new().put(Draft::of(voice_key(make.act), TABLE_VOICES, cx.place, &voice));
            let made = match self.answers {
                Answers::AtOnce(state) => CloneMade { provider_voice_id: Some(voice.provider_voice_id), state },
                Answers::NotYet => CloneMade { provider_voice_id: None, state: TargetState::Making },
            };
            return out(&made, batch);
        }
        if name == &LOOK {
            let look: CloneLook = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            let seen = match view.get(&voice_key(look.act)).and_then(|row| row.read::<ProviderVoice>()) {
                Some(voice) => CloneSeen::Made { provider_voice_id: voice.provider_voice_id, state: TargetState::Verified },
                None => CloneSeen::CannotTell,
            };
            return out(&seen, Batch::new());
        }
        let delete: CloneDelete = postcard::from_bytes(&request).map_err(|_| unreadable())?;
        let found = view.scan(&TABLE_VOICES, b"").into_iter().find(|(_, row)| row.read::<ProviderVoice>().is_some_and(|voice| voice.provider_voice_id == delete.provider_voice_id));
        let batch = found.as_ref().map_or(Batch::new(), |(key, _)| Batch::new().delete(RowKey::new(TABLE_VOICES, key.clone())));
        out(&CloneDeleted { deleted: found.is_some() }, batch)
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

mod erased {
    pub trait Encode {
        fn encode(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Encode for T {
        fn encode(&self) -> Vec<u8> {
            postcard::to_allocvec(self).expect("plain data")
        }
    }
}
