//! NAMES[skills]: a fixture of the test set-up's kind for the pack `skills`, which is not on the branch. It spells
//! ONLY what `shared/names/skills.md` publishes: the kind `skills.load` (a Record of Memory's whose one field `load`
//! is the JSON of `LoadSeen` in lower-case hex), the port `skills.rank` with its one operation and forms, and a
//! find that calls the filler it names. Its own verbs are a fixture's (`skills.fixture.*`), not the pack's.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{NewRecord, RecordId, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint, Pin, PortCall, PortDecl,
    PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words, read_input,
};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("skills");
pub const LOAD_KIND: Name = Name::new("skills.load");
pub const SHOW: Name = Name::new("skills.fixture.show");
pub const FIND: Name = Name::new("skills.fixture.find");
const RANK: Name = Name::new("skills.rank");
const RANK_SCORE: Name = Name::new("skills.rank.score");
const RANK_REQUEST: Name = Name::new("skills.form.rank_request");
const RANK_ANSWER: Name = Name::new("skills.form.rank_answer");
const EFFECT_ROWS: Name = Name::new("skills.rows");

/// The published `LoadSeen`, by field name.
#[derive(Serialize, Deserialize)]
pub struct LoadSeen {
    pub run: Id,
    pub skill: Id,
    pub hash: String,
    pub whole: bool,
    pub at: Moment,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(LOAD_KIND, TABLE_RECORD, Shape::Record)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.ports_offered = vec![PortDecl::new(RANK, RANK_REQUEST, RANK_ANSWER).with(PortOperation::new(RANK_SCORE, Reach::Inside, RANK_REQUEST, RANK_ANSWER))];
    d.verbs = vec![
        VerbDecl::write(SHOW, Name::new("skills.fixture.form.load"), Name::new("skills.fixture.form.shown"), classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]),
        VerbDecl::read(FIND, RANK_REQUEST, RANK_ANSWER).calling(RANK, RANK_SCORE),
    ];
    d.words = Words { role_presets: vec![RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![SHOW, FIND] }], ..Words::default() };
    d.grant_asked = GrantAsked { powers: [core_pack_api::decls::grant::powers::READ].into_iter().collect() };
    d
}

#[derive(Clone, Debug)]
pub struct SkillsFixture {
    declaration: Declaration,
    pin: Pin,
}

impl SkillsFixture {
    pub fn new() -> SkillsFixture {
        let declaration = declaration();
        let pin = declaration.pin();
        SkillsFixture { declaration, pin }
    }
}

impl CompiledBody for SkillsFixture {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).expect("a declared verb");
        let frame = read_input(verb, &cx.place, input)?;
        if name == &SHOW {
            // A run was shown a version: the record of the published form.
            let load: LoadSeen = postcard::from_bytes(&frame.args).expect("the fixture's own form");
            let json = serde_json::to_vec(&load).expect("plain data");
            let hex: String = json.iter().map(|byte| format!("{byte:02x}")).collect();
            let new = NewRecord {
                place: cx.place,
                text: String::new(),
                fields: [("load".to_string(), hex)].into_iter().collect(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: cx.act.to_stored().to_vec(),
            };
            let writer = WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Agent }), at: cx.at };
            let (RecordId(id), batch) = core.memory().put_record(view, &self.declaration.kinds[0], &writer, new)?;
            let key: RowKey = record_key(RecordId(id));
            return Ok(Answer { output: postcard::to_allocvec(&key).expect("plain data"), batch, ..Answer::default() });
        }
        // The find: the filler named, the request handed as it is.
        let to = PortCall::new(RANK, RANK_SCORE).filled_by(Name::new("attribution"));
        Ok(Answer { output: core.call_port(&to, &frame.args, None).answered()?, ..Answer::default() })
    }

    fn hook(&self, hook: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(Name::new("skills.no_such_entry"), format!("{hook}")))
    }
}
