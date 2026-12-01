//! The body of the agent-voices pack: one entry per verb. It writes through Memory's move for a table with a reader
//! rule, so every row names the rows it hangs on (a captured pack its person; a target the packs it was made from).

use crate::bank::{self, ref_key, ref_prefix, target_key};
use crate::forms::*;
use crate::{PACK, declaration, intake, keys, kinds, port, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct AgentVoicesBody {
    declaration: Declaration,
}

impl AgentVoicesBody {
    pub fn new() -> AgentVoicesBody {
        AgentVoicesBody { declaration: declaration() }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }
}

impl Default for AgentVoicesBody {
    fn default() -> Self {
        Self::new()
    }
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::UNREADABLE, format!("{what} does not read as its form"))
}

fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(value), batch, ..Answer::default() })
}

fn writer(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at }
}

/// A row of a table of this pack, as this act's view gives it, cut to the call's place: a row out of reach is a row
/// that is not there.
fn shown(view: &dyn View, cx: &ActContext, key: &RowKey) -> Option<Row> {
    view.get(key).filter(|row| row.place.is_inside(&cx.place))
}

fn read_row<T: Serialize + DeserializeOwned>(row: &Row, what: &str) -> Result<T, Refusal> {
    row.read_in_form::<T>().map_err(|_| unreadable(what))
}

/// The packs of clips of `voice` this act is shown at the call's place, in key order (by register's fingerprint).
fn packs_of(view: &dyn View, cx: &ActContext, voice: &str) -> Vec<(RowKey, RefRow)> {
    view.scan(&kinds::REF, &ref_prefix(&cx.place, voice))
        .into_iter()
        .filter(|(_, row)| row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| row.read_in_form::<RefRow>().ok().map(|pack| (RowKey::new(kinds::REF, key), pack)))
        .filter(|(_, pack)| pack.voice == voice)
        .collect()
}

/// The rows a row made from these packs hangs on: each pack, and the person each captured pack was recorded from.
fn sources_of(packs: &[(RowKey, RefRow)]) -> Vec<RowKey> {
    let mut sources: Vec<RowKey> = packs.iter().map(|(key, _)| key.clone()).collect();
    sources.extend(packs.iter().filter_map(|(_, pack)| match pack.origin {
        Origin::Captured { person } => Some(RowKey::by_id(TABLE_ENTITY, person)),
        _ => None,
    }));
    sources.sort();
    sources.dedup();
    sources
}

impl AgentVoicesBody {
    fn ref_add(&self, cx: &ActContext, view: &dyn View, args: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let add: RefAdd = decode(args, "the pack of clips")?;
        bank::check_pack(&add)?;
        let key = ref_key(&cx.place, &add.voice, &add.register);
        if view.get(&key).is_some() {
            return Err(Refusal::new(words::REF_EXISTS, format!("this voice already holds a pack in this register: {} it first", verbs::REF_REMOVE)));
        }
        let rows = intake::in_force(cx.settings.get(&keys::REF_INTAKE));
        let added = intake::measure(&add, &rows);
        let sources: Vec<RowKey> = match add.origin {
            Origin::Captured { person } => vec![RowKey::by_id(TABLE_ENTITY, person)],
            Origin::Designed { .. } | Origin::Generated => Vec::new(),
        };
        let row = RefRow { voice: add.voice, register: add.register, origin: add.origin, clips: add.clips };
        let draft = Draft::in_form(key, kinds::REF, cx.place, &row).map_err(|_| unreadable("the pack row"))?;
        let batch = core.memory().put_table_row(view, self.kind(&kinds::REF), &writer(cx), draft, &sources)?;
        answer(&added, batch)
    }

    fn ref_remove(&self, cx: &ActContext, view: &dyn View, args: &[u8]) -> Result<Answer, Refusal> {
        let remove: RefRemove = decode(args, "the pack to remove")?;
        let key = ref_key(&cx.place, &remove.voice, &remove.register);
        let row = shown(view, cx, &key).ok_or_else(|| Refusal::new(words::NO_SUCH_REF, "no pack of clips for this voice and register here"))?;
        let pack: RefRow = read_row(&row, "the stored pack")?;
        answer(&RefRemoved { clips: pack.clips.len() as u32 }, Batch::new().delete(key))
    }

    fn target_make(&self, cx: &ActContext, view: &dyn View, args: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let make: TargetMake = decode(args, "the make")?;
        let key = target_key(&cx.place, &make.voice, &make.provider);
        if let Some(row) = shown(view, cx, &key) {
            // A pointer stands: one still making or awaiting is asked about at the provider, by the act that made it;
            // no second make is sent (CHOICE[WIRE-G1]: while the outcome of the filler's send does not reach this body).
            let target: TargetRow = read_row(&row, "the stored pointer")?;
            if target.state == TargetState::Verified {
                return Err(Refusal::new(words::TARGET_EXISTS, format!("the voice is made at this provider: {} it first", verbs::TARGET_DROP)));
            }
            return self.look(cx, view, core, key, target);
        }
        let packs = packs_of(view, cx, &make.voice);
        if packs.is_empty() {
            return Err(Refusal::new(words::NO_VOICE, "the voice holds no clips here"));
        }
        let clips = packs.iter().flat_map(|(_, pack)| pack.clips.iter().cloned()).collect();
        let request = CloneMake { act: cx.act, provider: make.provider.clone(), name: make.name, language: make.language, clips };
        let to = PortCall::new(port::CLONER, port::MAKE).filled_by(make.filler.clone());
        let made: CloneMade = match core.call_port(&to, &encode(&request), None) {
            PortAnswer::Answered(bytes) => decode(&bytes, "the filler's answer")?,
            PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            // The filler's act was applied before and its answer is not at hand: the provider is asked later.
            PortAnswer::DoneNotAtHand(_) => CloneMade { provider_voice_id: None, state: TargetState::Making },
            PortAnswer::Refused(refusal) => return Err(Refusal::new(words::MAKE_FAILED, format!("the filler refused the make: {}", refusal.word))),
            PortAnswer::Journalled(_) => return Err(unreadable("the filler's answer")),
        };
        let state = bank::settled(&made)?;
        let target = TargetRow { voice: make.voice, provider: make.provider, filler: make.filler, made_by_act: cx.act, provider_voice_id: made.provider_voice_id, state };
        let draft = Draft::in_form(key, kinds::TARGET, cx.place, &target).map_err(|_| unreadable("the pointer row"))?;
        let batch = core.memory().put_table_row(view, self.kind(&kinds::TARGET), &writer(cx), draft, &sources_of(&packs))?;
        answer(&TargetStateSeen { state }, batch)
    }

    /// Ask the provider what became of the make of a pointer that is not verified, and settle the row by it.
    fn look(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: RowKey, target: TargetRow) -> Result<Answer, Refusal> {
        let to = PortCall::new(port::CLONER, port::LOOK).filled_by(target.filler.clone());
        let request = CloneLook { act: target.made_by_act, provider: target.provider.clone() };
        let seen: CloneSeen = decode(&core.call_port(&to, &encode(&request), None).answered()?, "the filler's look")?;
        let state = match seen {
            CloneSeen::Made { provider_voice_id, state } => {
                let made = CloneMade { provider_voice_id: Some(provider_voice_id), state };
                let state = bank::settled(&made)?;
                let packs = packs_of(view, cx, &target.voice);
                let target = TargetRow { provider_voice_id: made.provider_voice_id, state, ..target };
                let draft = Draft::in_form(key, kinds::TARGET, cx.place, &target).map_err(|_| unreadable("the pointer row"))?;
                let batch = core.memory().put_table_row(view, self.kind(&kinds::TARGET), &writer(cx), draft, &sources_of(&packs))?;
                return answer(&TargetStateSeen { state }, batch);
            }
            // The provider documents it holds none: the make failed, the pointer goes.
            CloneSeen::NotThere => return Err(Refusal::new(words::MAKE_FAILED, "the provider holds no voice made by this pointer's act")),
            CloneSeen::CannotTell => target.state,
        };
        answer(&TargetStateSeen { state }, Batch::new())
    }

    fn target_drop(&self, cx: &ActContext, view: &dyn View, args: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let drop: TargetDrop = decode(args, "the pointer to drop")?;
        let key = target_key(&cx.place, &drop.voice, &drop.provider);
        let row = shown(view, cx, &key).ok_or_else(|| Refusal::new(words::NO_SUCH_TARGET, "no pointer for this voice at this provider here"))?;
        let target: TargetRow = read_row(&row, "the stored pointer")?;
        let Some(provider_voice_id) = target.provider_voice_id else {
            return answer(&TargetDropped { asked_provider: false }, Batch::new().delete(key));
        };
        let to = PortCall::new(port::CLONER, port::DELETE).filled_by(target.filler);
        match core.call_port(&to, &encode(&CloneDelete { provider: target.provider, provider_voice_id }), None) {
            PortAnswer::Answered(bytes) => {
                let _: CloneDeleted = decode(&bytes, "the filler's answer")?;
            }
            PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            PortAnswer::DoneNotAtHand(_) => {}
            other => return Err(other.answered().err().unwrap_or_else(|| unreadable("the filler's answer"))),
        }
        answer(&TargetDropped { asked_provider: true }, Batch::new().delete(key))
    }

    fn voice_for(&self, cx: &ActContext, view: &dyn View, args: &[u8]) -> Result<Answer, Refusal> {
        let asked: VoiceFor = decode(args, "the call to speak")?;
        let fallback = cx.settings.get(&keys::FALLBACK_VOICE).and_then(|value| value.as_text()).filter(|voice| !voice.is_empty());
        // The voice asked for first, then the fallback the Owner named; a voice this act is not shown is no voice.
        // NOT BUILT (need G35): the route of a clip to the provider is not asked before the attempt.
        for voice in std::iter::once(asked.voice.as_str()).chain(fallback) {
            if !asked.clip_each_call {
                let made = shown(view, cx, &target_key(&cx.place, voice, &asked.provider)).and_then(|row| row.read_in_form::<TargetRow>().ok());
                if let Some(TargetRow { state: TargetState::Verified, provider_voice_id: Some(provider_voice_id), .. }) = made {
                    return answer(&VoiceGiven::Target { provider_voice_id }, Batch::new());
                }
                continue;
            }
            let packs = packs_of(view, cx, voice);
            let chosen = match &asked.register {
                Some(register) => packs.into_iter().find(|(_, pack)| &pack.register == register),
                None => packs.into_iter().next(),
            };
            if let Some((_, pack)) = chosen {
                return answer(&VoiceGiven::Clips { voice: pack.voice, register: pack.register, clips: pack.clips }, Batch::new());
            }
        }
        Err(Refusal::new(words::NO_VOICE, format!("no voice this call may use; {} names none that stands", keys::FALLBACK_VOICE)))
    }
}

impl CompiledBody for AgentVoicesBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("the {PACK} pack has no entry {name}")))?;
        let args = read_input(verb, &cx.place, input)?.args;
        match name {
            n if n == &verbs::REF_ADD => self.ref_add(cx, view, &args, core),
            n if n == &verbs::REF_REMOVE => self.ref_remove(cx, view, &args),
            n if n == &verbs::TARGET_MAKE => self.target_make(cx, view, &args, core),
            n if n == &verbs::TARGET_DROP => self.target_drop(cx, view, &args, core),
            _ => self.voice_for(cx, view, &args),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
