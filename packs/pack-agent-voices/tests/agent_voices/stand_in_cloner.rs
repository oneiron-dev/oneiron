//! A small filler of `agentvoice.cloner` for the tests: a stand-in for a speech wire's clone rows (the filler is
//! `model-wire`'s and is not built yet). It keeps "the provider's" voices as rows of its own, keyed by the act id the
//! make names, so a test counts the makes at the provider and a look-up finds a voice by that id, as ElevenLabs'
//! `GET /v1/voices` and Cartesia's voice list let a wire find a voice it made (the old wire, `hosted_tts.rs`).
//! The forms are spelt here from `NAMES.md`, field by field, as a filler does. Like the real filler it sends only over
//! the route a request carries: a request whose route names no host or no login is refused, as the wire refuses
//! one it cannot carry. A request that "leaves after the commit" keeps a row of its end in a table of its own; the
//! stand-in's job hears that row and tells the end through `agentvoice.cloner.told` from an act of its own, as the
//! wire's outcome entry does.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HeardChanges, HookOutcome, HookPoint, Pin, PortCall, Undo, VerbDecl, Version};
use pack_agent_voices::forms::{CloneDelete, CloneDeleted, CloneLook, CloneMade, CloneMake, CloneSeen, CloneTold, ProviderRoute, TargetState, ToldOf};
use pack_agent_voices::port;

pub const STAND_IN: Name = Name::new("cloner-stand-in");
pub const TABLE_VOICES: Name = Name::new("cloner-stand-in.voices");
const MAKE: Name = Name::new("cloner-stand-in.make");
const LOOK: Name = Name::new("cloner-stand-in.look");
const DELETE: Name = Name::new("cloner-stand-in.delete");
/// The stand-in's own act that tells an end: its job hears a row of `TABLE_ENDS`.
const TELL: Name = Name::new("cloner-stand-in.tell");
/// The ends of requests that "left after the commit", each kept until it is told.
pub const TABLE_ENDS: Name = Name::new("cloner-stand-in.ends");
const ROWS: Name = Name::new("cloner-stand-in.voice_rows");
const UNREADABLE: Name = Name::new("cloner-stand-in.unreadable");
pub const REFUSED: Name = Name::new("cloner-stand-in.refused");
const NOT_CARRIED: Name = Name::new("cloner-stand-in.not_carried");

/// The account a route's login names: a request with no host or no login cannot be carried.
fn carried(route: &ProviderRoute) -> Result<Id, Refusal> {
    match (&route.host, &route.login) {
        (Some(host), Some(login)) if !host.is_empty() && !route.base_path.is_empty() => Ok(login.account),
        _ => Err(Refusal::new(NOT_CARRIED, "the request names no route or no login of the provider")),
    }
}

/// One voice "at the provider": the id it answers, how many clips it was made from, a fingerprint of their bytes,
/// and the account it was made in.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProviderVoice {
    pub provider_voice_id: String,
    pub clips: u32,
    pub clips_print: Id,
    pub account: Id,
}

/// How the stand-in answers a make: at once with the voice (verified or awaiting the provider's own verification),
/// as a wire whose request has not left yet (making, no id), as one whose make the provider lost (its look answers
/// that it holds none) or cannot tell of, or with a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answers {
    AtOnce(TargetState),
    NotYet,
    NotYetThenNotThere,
    NotYetThenCannotTell,
    Refuses,
    /// The make leaves after the commit and the provider refuses it: the end is told not made, with its word.
    ToldNotMade,
    /// The make leaves after the commit; an end is told under another act id than the make's.
    ToldOtherAct,
    /// The make leaves after the commit and is made: the end is told done with the provider's id. A look is refused,
    /// so a pointer settled without a request to the provider shows it was settled from the told end.
    ToldMade,
    /// The make is verified at once; the delete leaves after the commit (answered "not known") and its end is told
    /// done (`Some(true)`), not done (`Some(false)`), or never (`None`).
    DeleteTold(Option<bool>),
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
        VerbDecl::write(DELETE, port::FORM_DELETE_REQUEST, port::FORM_DELETED, classes::DELETE_ITEMS, Undo::OneWay, &[ROWS]).filling(port::CLONER, port::DELETE),
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(TELL, TELL, TELL, classes::STANDING_GRANT_WORK, Undo::Unstated, &[ROWS]).calling(port::CLONER, port::TOLD) },
    ];
    d.kinds.push(KindDecl::new(TABLE_ENDS, TABLE_ENDS, Shape::Table));
    d.hears = vec![TABLE_ENDS];
    d.jobs = vec![JobDecl::hearing(TELL).under_power(powers::WORK)];
    d.ports_filled = vec![port::CLONER];
    d.grant_asked.powers = [MAKE, LOOK, DELETE, powers::WORK, powers::READ].into_iter().collect();
    d.words.error_words = vec![UNREADABLE, REFUSED, NOT_CARRIED];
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

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the request does not read as the port's form");
        if name == &TELL {
            // The stand-in's own act: each end kept is told to the offerer and then goes.
            let mut batch = Batch::new();
            for change in &HeardChanges::read(input)?.changes {
                let Some(row) = view.get(&change.key) else { continue };
                let Some(told) = row.read::<CloneTold>() else { continue };
                // Told at the place its make or delete was judged at (where the end was kept): the pointer is there.
                let to = PortCall::new(port::CLONER, port::TOLD).filled_by(pack_agent_voices::PACK).at(row.place);
                core.call_port(&to, &postcard::to_allocvec(&told).expect("plain data"), None).answered()?;
                batch = batch.delete(change.key.clone());
            }
            return Ok(Answer { output: Vec::new(), batch, ..Answer::default() });
        }
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let out = |value: &dyn erased::Encode, batch: Batch| Ok(Answer { output: value.encode(), batch, ..Answer::default() });
        if name == &MAKE {
            let make: CloneMake = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            let account = carried(&make.route)?;
            let print = Id::of(Purpose::new("cloner-stand-in.clips"), &[&postcard::to_allocvec(&make.clips).expect("plain data")]);
            let voice = ProviderVoice { provider_voice_id: provider_id(make.act), clips: make.clips.len() as u32, clips_print: print, account };
            let kept = Batch::new().put(Draft::of(voice_key(make.act), TABLE_VOICES, cx.place, &voice));
            let not_yet = CloneMade { provider_voice_id: None, state: TargetState::Making };
            let end = |act: Id| {
                let told = match self.answers {
                    Answers::ToldMade => CloneTold { act, what: ToldOf::Made, done: true, provider_voice_id: Some(provider_id(act)), word: String::new() },
                    _ => CloneTold { act, what: ToldOf::Made, done: false, provider_voice_id: None, word: "login_ended".into() },
                };
                Batch::new().put(Draft::of(RowKey::by_id(TABLE_ENDS, act), TABLE_ENDS, cx.place, &told))
            };
            return match self.answers {
                Answers::AtOnce(state) => out(&CloneMade { provider_voice_id: Some(voice.provider_voice_id), state }, kept),
                Answers::DeleteTold(_) => out(&CloneMade { provider_voice_id: Some(voice.provider_voice_id), state: TargetState::Verified }, kept),
                Answers::ToldNotMade | Answers::ToldMade => out(&not_yet, end(make.act)),
                Answers::ToldOtherAct => out(&not_yet, end(Id::of(Purpose::new("cloner-stand-in.other"), &[b"another act"]))),
                Answers::NotYet => out(&not_yet, kept),
                Answers::NotYetThenNotThere | Answers::NotYetThenCannotTell => out(&not_yet, Batch::new()),
                Answers::Refuses => Err(Refusal::new(REFUSED, "the provider refused the make")),
            };
        }
        if name == &LOOK {
            let look: CloneLook = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            carried(&look.route)?;
            if self.answers == Answers::ToldMade {
                return Err(Refusal::new(REFUSED, "this stand-in is asked no look"));
            }
            let seen = match view.get(&voice_key(look.act)).and_then(|row| row.read::<ProviderVoice>()) {
                Some(voice) => CloneSeen::Made { provider_voice_id: voice.provider_voice_id, state: TargetState::Verified },
                None if self.answers == Answers::NotYetThenNotThere => CloneSeen::NotThere,
                None => CloneSeen::CannotTell,
            };
            return out(&seen, Batch::new());
        }
        let delete: CloneDelete = postcard::from_bytes(&request).map_err(|_| unreadable())?;
        carried(&delete.route)?;
        let found = view.scan(&TABLE_VOICES, b"").into_iter().find(|(_, row)| row.read::<ProviderVoice>().is_some_and(|voice| voice.provider_voice_id == delete.provider_voice_id));
        let batch = found.as_ref().map_or(Batch::new(), |(key, _)| Batch::new().delete(RowKey::new(TABLE_VOICES, key.clone())));
        if let Answers::DeleteTold(end) = self.answers {
            // The delete leaves after the commit: "not known" now, its end kept to be told (or never).
            let told = end.map(|done| CloneTold { act: delete.act, what: ToldOf::Deleted, done, provider_voice_id: None, word: if done { String::new() } else { "voice_in_use".into() } });
            let batch = told.map_or(Batch::new(), |told| Batch::new().put(Draft::of(RowKey::by_id(TABLE_ENDS, delete.act), TABLE_ENDS, cx.place, &told)));
            return out(&CloneDeleted { deleted: false }, batch);
        }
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
