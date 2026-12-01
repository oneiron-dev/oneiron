//! The body of the agent-voices pack: one entry per verb. It writes through Memory's move for a table with a reader
//! rule, so every row names the rows it hangs on (a captured pack its person; a target the packs it was made from).

use crate::bank::{self, ref_key, ref_prefix, table_of, target_key};
use crate::forms::*;
use crate::{PACK, declaration, intake, keys, kinds, port, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, View};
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
    let prefix = ref_prefix(&cx.place, voice);
    kinds::REF_TABLES
        .iter()
        .flat_map(|table| view.scan(table, &prefix).into_iter().map(move |(key, row)| (RowKey::new(table.clone(), key), row)))
        .filter(|(_, row)| row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| row.read_in_form::<RefRow>().ok().map(|pack| (key, pack)))
        .filter(|(_, pack)| pack.voice == voice)
        .collect()
}

/// The persons the captured packs among these were recorded from, once each.
fn persons_of(packs: &[(RowKey, RefRow)]) -> Vec<Id> {
    let mut persons: Vec<Id> = packs
        .iter()
        .filter_map(|(_, pack)| match pack.origin {
            Origin::Captured { person } => Some(person),
            _ => None,
        })
        .collect();
    persons.sort();
    persons.dedup();
    persons
}

/// The pointer of `voice` at `provider` this act is shown at the call's place, in either table of pointers.
fn target_of(view: &dyn View, cx: &ActContext, voice: &str, provider: &Name) -> Option<(RowKey, Row)> {
    kinds::TARGET_TABLES.iter().map(|table| target_key(table, &cx.place, voice, provider)).find_map(|key| shown(view, cx, &key).map(|row| (key, row)))
}

impl AgentVoicesBody {
    /// The batch that puts a pointer: in the table of a voice made from captured packs when it names a person. It
    /// expects the row as this act read it (`over`: none, or that row), so two acts that make the same pointer at
    /// once cannot both commit: one make per pointer.
    fn put_target(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, target: &TargetRow, over: Option<&Row>) -> Result<Batch, Refusal> {
        let sources: Vec<RowKey> = target.persons.iter().map(|person| RowKey::by_id(TABLE_ENTITY, *person)).collect();
        let table = if sources.is_empty() { kinds::DESIGNED_TARGET } else { kinds::TARGET };
        let key = target_key(&table, &cx.place, &target.voice, &target.provider);
        let draft = Draft::in_form(key.clone(), table.clone(), cx.place, target).map_err(|_| unreadable("the pointer row"))?;
        let expected = over.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        Ok(core.memory().put_table_row(view, self.kind(&table), &writer(cx), draft, &sources)?.expect(key, expected))
    }

    fn ref_add(&self, cx: &ActContext, view: &dyn View, args: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let add: RefAdd = decode(args, "the pack of clips")?;
        bank::check_pack(&add)?;
        // One pack per voice and register, whichever table holds it (old: a register no other clip of the pack holds).
        if kinds::REF_TABLES.iter().any(|table| view.get(&ref_key(table, &cx.place, &add.voice, &add.register)).is_some()) {
            return Err(Refusal::new(words::REF_EXISTS, format!("this voice already holds a pack in this register: {} it first", verbs::REF_REMOVE)));
        }
        let rows = intake::in_force(cx.settings.get(&keys::REF_INTAKE));
        let added = intake::measure(&add, &rows);
        let sources: Vec<RowKey> = match add.origin {
            Origin::Captured { person } => vec![RowKey::by_id(TABLE_ENTITY, person)],
            Origin::Designed { .. } | Origin::Generated => Vec::new(),
        };
        let table = table_of(&add.origin);
        let key = ref_key(&table, &cx.place, &add.voice, &add.register);
        let row = RefRow { voice: add.voice, register: add.register, origin: add.origin, clips: add.clips };
        let draft = Draft::in_form(key, table.clone(), cx.place, &row).map_err(|_| unreadable("the pack row"))?;
        let batch = core.memory().put_table_row(view, self.kind(&table), &writer(cx), draft, &sources)?;
        answer(&added, batch)
    }

    fn ref_remove(&self, cx: &ActContext, view: &dyn View, args: &[u8]) -> Result<Answer, Refusal> {
        let remove: RefRemove = decode(args, "the pack to remove")?;
        let (key, row) = kinds::REF_TABLES
            .iter()
            .map(|table| ref_key(table, &cx.place, &remove.voice, &remove.register))
            .find_map(|key| shown(view, cx, &key).map(|row| (key, row)))
            .ok_or_else(|| Refusal::new(words::NO_SUCH_REF, "no pack of clips for this voice and register here"))?;
        let pack: RefRow = read_row(&row, "the stored pack")?;
        answer(&RefRemoved { clips: pack.clips.len() as u32 }, Batch::new().delete(key))
    }

    fn target_make(&self, cx: &ActContext, view: &dyn View, args: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let make: TargetMake = decode(args, "the make")?;
        bank::check_label(&make.name, "the voice's name at the provider")?;
        bank::check_label(&make.language, "the language")?;
        if let Some((_, row)) = target_of(view, cx, &make.voice, &make.provider) {
            // A pointer stands: one still making or awaiting is asked about at the provider, by the act that made it;
            // no second make is sent (CHOICE[WIRE-G1]: while the outcome of the filler's send does not reach this body).
            let target: TargetRow = read_row(&row, "the stored pointer")?;
            if target.state == TargetState::Verified {
                return Err(Refusal::new(words::TARGET_EXISTS, format!("the voice is made at this provider: {} it first", verbs::TARGET_DROP)));
            }
            return self.look(cx, view, core, target, &row);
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
        let target = TargetRow { voice: make.voice, provider: make.provider, filler: make.filler, made_by_act: cx.act, provider_voice_id: made.provider_voice_id, state, persons: persons_of(&packs) };
        answer(&TargetStateSeen { state }, self.put_target(cx, view, core, &target, None)?)
    }

    /// What the provider says became of the make of a pointer, asked by the act that made it.
    fn seen_at_provider(&self, core: &dyn CoreCalls, target: &TargetRow) -> Result<CloneSeen, Refusal> {
        let to = PortCall::new(port::CLONER, port::LOOK).filled_by(target.filler.clone());
        let request = CloneLook { act: target.made_by_act, provider: target.provider.clone() };
        decode(&core.call_port(&to, &encode(&request), None).answered()?, "the filler's look")
    }

    /// Ask the provider what became of the make of a pointer that is not verified, and settle the row by it.
    fn look(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, target: TargetRow, over: &Row) -> Result<Answer, Refusal> {
        let state = match self.seen_at_provider(core, &target)? {
            CloneSeen::Made { provider_voice_id, state } => {
                let made = CloneMade { provider_voice_id: Some(provider_voice_id), state };
                let state = bank::settled(&made)?;
                let target = TargetRow { provider_voice_id: made.provider_voice_id, state, ..target };
                return answer(&TargetStateSeen { state }, self.put_target(cx, view, core, &target, Some(over))?);
            }
            // The provider documents it holds none: the make failed, the pointer goes.
            CloneSeen::NotThere => return Err(Refusal::new(words::MAKE_FAILED, "the provider holds no voice made by this pointer's act")),
            CloneSeen::CannotTell => target.state,
        };
        answer(&TargetStateSeen { state }, Batch::new())
    }

    fn target_drop(&self, cx: &ActContext, view: &dyn View, args: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let drop: TargetDrop = decode(args, "the pointer to drop")?;
        let (key, row) = target_of(view, cx, &drop.voice, &drop.provider).ok_or_else(|| Refusal::new(words::NO_SUCH_TARGET, "no pointer for this voice at this provider here"))?;
        let target: TargetRow = read_row(&row, "the stored pointer")?;
        // A pointer still making names no id yet: the provider is asked by the make's act id first, so a copy it made
        // is deleted too; one it does not tell of leaves nothing to delete by id.
        let known = match &target.provider_voice_id {
            Some(id) => Some(id.clone()),
            None => match self.seen_at_provider(core, &target)? {
                CloneSeen::Made { provider_voice_id, .. } => Some(provider_voice_id),
                CloneSeen::NotThere | CloneSeen::CannotTell => None,
            },
        };
        let Some(provider_voice_id) = known else {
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
                let made = target_of(view, cx, voice, &asked.provider).and_then(|(_, row)| row.read_in_form::<TargetRow>().ok());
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
