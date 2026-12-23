//! Two small test packs IN THE PLACE OF `talk` and `tagging`, which have not landed. `talk` keeps a turn as an entity
//! of Memory's of the kind `talk.turn` (NAMES[talk]: as tagging's names file spells it; a pack's body is shown
//! Memory's rows and its own, so a turn another pack reads is Memory's) and a person as an entity. `tag` keeps ONE
//! observation per turn as the published names of `tag` say: a derived RECORD of Memory's of the kind
//! `tag.observation`, written from its turn (so its readers are the turn's, and an erase of the turn takes it), with
//! the key of a turn's current observation in a table of its own, `tag.current`. It answers `tag.read` as that file
//! says: its place from the frame, one entry for each asked turn that has an observation the caller is shown, in
//! the order asked, in exactly the published form.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::memory::{EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewEntity, NewRecord, RecordBody, Source, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version, read_input};
use pack_affect::forms::Vad;
use pack_affect::tagging_forms::{Envelope, Freshness, MadeBy, Mood, Observation, ReadArgs, ReadOutput, Reading, TurnObserved};
use serde::{Deserialize, Serialize};

pub const TALK: Name = Name::new("talk");
pub const TURN: Name = Name::new("talk.turn");
pub const PERSON: Name = Name::new("talk.person");
pub const TURN_PUT: Name = Name::new("talk.turn.put");
pub const PERSON_PUT: Name = Name::new("talk.person.put");

pub const TAG: Name = Name::new("tag");
pub const OBSERVATION: Name = Name::new("tag.observation");
pub const TAG_READ: Name = Name::new("tag.read");
/// The pack's own table: the key of a turn's current observation.
const CURRENT: Name = Name::new("tag.current");
/// The stand-in's own way to land an observation (the real pack tags with a model, or lands held tags).
pub const TAG_LAND: Name = Name::new("tag.land_for_a_test");

const ROWS: Name = Name::new("talk.rows");
const TAG_ROWS: Name = Name::new("tag.rows");
const UNREADABLE: Name = Name::new("talk.unreadable");
const TAG_UNREADABLE: Name = Name::new("tag.input_unreadable");
const FORM: Name = Name::new("talk.form.any");
const TAG_FORM: Name = Name::new("tag.form.any");

/// A turn to put: the words are the turn's own (an erase must take them); a sealed turn is the Owner's alone.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TurnArgs {
    pub number: u32,
    pub words: String,
    pub sealed: bool,
}

/// An observation to land: the turn, its mood, and whether it is stale.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LandArgs {
    pub turn: RowKey,
    pub vad: Vad,
    pub stale: bool,
}

pub fn talk() -> Declaration {
    let mut d = Declaration::new(TALK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let entity = |kind: Name| KindDecl::new(kind, TABLE_ENTITY, Shape::Entity { document: None });
    d.kinds = vec![entity(TURN), entity(PERSON)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(TURN_PUT, FORM, FORM, REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::write(PERSON_PUT, FORM, FORM, REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
    ];
    d.words.error_words = vec![UNREADABLE];
    d
}

pub fn tag() -> Declaration {
    let mut d = Declaration::new(TAG, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut observation = KindDecl::new(OBSERVATION, TABLE_RECORD, Shape::Record);
    observation.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    d.kinds = vec![observation, KindDecl::new(CURRENT, CURRENT, Shape::Table).read_by(ReaderRule::ReadersOfSources)];
    d.effects = vec![EffectDecl { name: TAG_ROWS, guarded: false }];
    let read = VerbDecl { place: PlaceFrom::Input, ..VerbDecl::read(TAG_READ, TAG_FORM, TAG_FORM) };
    d.verbs = vec![read, VerbDecl::write(TAG_LAND, TAG_FORM, TAG_FORM, REVERSIBLE_WORK, Undo::Unstated, &[TAG_ROWS])];
    // A member reads observations (the names file gives no role presets; this is the stand-in's guess, one line for the lead).
    d.words.role_presets = vec![core_pack_api::RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: [TAG_READ].into_iter().collect() }];
    d.words.error_words = vec![TAG_UNREADABLE];
    d
}

pub struct StandIn(pub Declaration);

fn args<T: serde::de::DeserializeOwned>(decl: &Declaration, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
    let v = decl.verbs.iter().find(|v| v.name == *verb).expect("a verb of the stand-in");
    postcard::from_bytes(&read_input(v, &cx.place, input)?.args).map_err(|_| Refusal::new(decl.words.error_words[0].clone(), "args".to_string()))
}

fn answer<T: Serialize>(out: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(out).expect("plain data"), batch, ..Answer::default() })
}

fn observation(vad: Vad, observed_at: core_pack_api::rows::scope::Moment) -> Observation {
    let zero = Id::of(core_pack_api::base::fingerprint::Purpose::new("tag.stand_in"), &[b"none"]);
    Observation {
        envelope: Envelope { input_hash: zero, text_hash: None, reading: Reading::First, made_by: MadeBy::Held, model: "stand-in".into(), stack: None, labels_hash: zero },
        mentions: Vec::new(),
        relations: None,
        mood: Mood { whole: Some(vad), carried: false, parts: Vec::new() },
        context_links: Vec::new(),
        speaker_links: Vec::new(),
        observed_at,
        messages: Vec::new(),
    }
}

/// The stored observation and its freshness (the stand-in keeps the freshness beside the published form), as the
/// record's text: the hex of its postcard bytes.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Kept {
    stale: bool,
    observation: Observation,
}

impl CompiledBody for StandIn {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
        let entity = |label: String, level: u8| NewEntity { origin: cx.act.to_stored().to_vec(), place: cx.place, label, fields: Default::default(), level, document: None, source: Source::UserStated, written_from: Vec::new() };
        if *name == TURN_PUT {
            let a: TurnArgs = args(&self.0, name, cx, input)?;
            let new = entity(a.words, if a.sealed { level::SEALED } else { level::PRIVATE });
            let (EntityId(id), batch) = core.memory().put_entity(view, &self.0.kinds[0], &writer, new)?;
            answer(&RowKey::by_id(TABLE_ENTITY, id), batch)
        } else if *name == PERSON_PUT {
            let label: String = args(&self.0, name, cx, input)?;
            let (EntityId(id), batch) = core.memory().put_entity(view, &self.0.kinds[1], &writer, entity(label, level::PRIVATE))?;
            answer(&id, batch)
        } else if *name == TAG_LAND {
            let a: LandArgs = args(&self.0, name, cx, input)?;
            let place = view.get(&a.turn).expect("the turn is shown").place;
            let kept = Kept { stale: a.stale, observation: observation(a.vad, cx.at) };
            let text = postcard::to_allocvec(&kept).expect("plain data").iter().map(|b| format!("{b:02x}")).collect();
            // As the names of `tag` say: the record's field `turn` is the turn's key bytes in lowercase hex.
            let fields = [("turn".to_string(), a.turn.key.iter().map(|b| format!("{b:02x}")).collect::<String>())].into_iter().collect();
            let new = NewRecord {
                place,
                text,
                fields,
                source: Source::Observed,
                level: level::PRIVATE,
                written_from: vec![a.turn.clone()],
                origin: cx.act.to_stored().to_vec(),
                occurred: None,
            };
            let (id, batch) = core.memory().put_record(view, &self.0.kinds[0], &writer, new)?;
            let current = Draft::of(RowKey::new(CURRENT, a.turn.key.clone()), CURRENT, place, &record_key(id));
            answer(&(), batch.and(core.memory().put_table_row(view, &self.0.kinds[1], &writer, current, std::slice::from_ref(&a.turn))?))
        } else if *name == TAG_READ {
            let a: ReadArgs = args(&self.0, name, cx, input)?;
            let turns = a
                .turns
                .into_iter()
                .filter_map(|turn| {
                    let record: RowKey = view.get(&RowKey::new(CURRENT, turn.key.clone()))?.read()?;
                    let text = core.memory().read_row(view, &record)?.read::<RecordBody>()?.text;
                    let bytes: Vec<u8> = text.as_bytes().chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect::<Option<_>>()?;
                    let kept: Kept = postcard::from_bytes(&bytes).ok()?;
                    Some(TurnObserved { turn, state: if kept.stale { Freshness::Stale } else { Freshness::Current }, observation: kept.observation })
                })
                .collect();
            answer(&ReadOutput { turns, labels: Default::default(), relations: Default::default() }, Batch::new())
        } else {
            Err(Refusal::new(self.0.words.error_words[0].clone(), format!("{name}")))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(self.0.words.error_words[0].clone(), format!("{hook}")))
    }
}
