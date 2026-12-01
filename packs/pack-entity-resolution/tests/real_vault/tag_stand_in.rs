//! A small pack in the place of `tag` (not landed): it keeps one observation per turn in EXACTLY the form `tag`
//! publishes (`pack_entity_resolution::tag_forms`, spelt from its names file), in the table `tag.observation`, and
//! answers `tag.read` as that names file says (one entry per asked turn that has an observation the caller is shown,
//! in the order asked). It also writes, for the tests, the turn (an entity of Memory whose document is its one
//! message, NAMES[talk]) and a person (an entity whose label is the name).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, Indexed, KindDecl, ReaderRule, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};
use pack_entity_resolution::tag_forms::{Freshness, Observation, ReadArgs, ReadOutput, TurnObserved};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("tag");
pub const OBSERVATION: Name = Name::new("tag.observation");
pub const TURN: Name = Name::new("tag.test_turn");
pub const PERSON: Name = Name::new("tag.test_person");
pub const READ: Name = Name::new("tag.read");
pub const PUT_TURN: Name = Name::new("tag.test_put_turn");
pub const PUT_PERSON: Name = Name::new("tag.test_put_person");
pub const OBSERVE: Name = Name::new("tag.test_observe");
const ROWS: Name = Name::new("tag.rows");
const UNREADABLE: Name = Name::new("tag.input_unreadable");

/// `tag.test_put_turn`: the turn's one message. `tag.test_put_person`: the label, and a public description.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Text(pub String);

/// `tag.test_observe`: the turn and its observation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Observe {
    pub turn: RowKey,
    pub observation: Observation,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let observation = KindDecl::new(OBSERVATION, OBSERVATION, Shape::Table).read_by(ReaderRule::ReadersOfSources).stays_on_one_machine("a tagger's reading");
    let mut turn = KindDecl::new(TURN, TABLE_ENTITY, Shape::Entity { document: Some(core_pack_api::rows::store::DocumentForm::Text) });
    turn.indexed = Indexed { words: true, vector: false, graph: false };
    let mut person = KindDecl::new(PERSON, TABLE_ENTITY, Shape::Entity { document: None });
    person.indexed = Indexed { words: true, vector: false, graph: false };
    d.kinds = vec![observation, turn, person];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let form = |s: &'static str| Name::new(s);
    d.verbs = vec![
        VerbDecl::read(READ, form("tag.form.read_args"), form("tag.form.read_output")),
        VerbDecl::write(PUT_TURN, form("tag.form.test_text"), form("tag.form.test_id"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::write(PUT_PERSON, form("tag.form.test_text"), form("tag.form.test_id"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::write(OBSERVE, form("tag.form.test_observe"), form("tag.form.test_id"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
    ];
    d.grant_asked.powers = [powers::READ].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d.words.role_presets = vec![core_pack_api::RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![READ] }];
    d
}

pub struct TagStandIn(Declaration);

pub fn body() -> TagStandIn {
    TagStandIn(declaration())
}

fn writer(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at }
}

fn done<T: Serialize>(out: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(out).expect("plain data"), batch, ..Answer::default() })
}

impl TagStandIn {
    fn kind(&self, name: &Name) -> &KindDecl {
        self.0.kinds.iter().find(|kind| &kind.name == name).expect("declared")
    }
    fn args<T: serde::de::DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).expect("declared");
        postcard::from_bytes(&read_input(verb, &cx.place, input)?.args).map_err(|_| Refusal::new(UNREADABLE, "args"))
    }
    fn entity(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, kind: &Name, label: String, document: Option<String>) -> Result<Answer, Refusal> {
        let new = NewEntity { origin: cx.act.to_stored().to_vec(), place: cx.place, label, fields: Default::default(), level: 0, document, source: Source::UserStated, written_from: Vec::new() };
        let (EntityId(id), batch) = core.memory().put_entity(view, self.kind(kind), &writer(cx), new)?;
        done(&id, batch)
    }
}

impl CompiledBody for TagStandIn {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &READ {
            let args: ReadArgs = self.args(name, cx, input)?;
            let mut turns = Vec::new();
            for turn in args.turns {
                let key = RowKey::new(OBSERVATION, turn.key.clone());
                if let Some(observation) = view.get(&key).and_then(|row| row.read_in_form::<Observation>().ok()) {
                    turns.push(TurnObserved { turn, state: Freshness::Current, observation });
                }
            }
            done(&ReadOutput { turns }, Batch::new())
        } else if name == &PUT_TURN {
            let Text(text) = self.args(name, cx, input)?;
            self.entity(cx, view, core, &TURN, "a turn".into(), Some(text))
        } else if name == &PUT_PERSON {
            let Text(label) = self.args(name, cx, input)?;
            self.entity(cx, view, core, &PERSON, label, None)
        } else if name == &OBSERVE {
            let observe: Observe = self.args(name, cx, input)?;
            let key = RowKey::new(OBSERVATION, observe.turn.key.clone());
            let _over = view.get(&key);
            let draft = Draft::in_form(key, OBSERVATION, cx.place, &observe.observation).map_err(|_| Refusal::new(UNREADABLE, "observation"))?;
            let batch = core.memory().put_table_row(view, self.kind(&OBSERVATION), &writer(cx), draft, &[observe.turn])?;
            done(&Id::of(core_pack_api::base::fingerprint::Purpose::new("tag.test"), &[b"observed"]), batch)
        } else {
            Err(Refusal::new(UNREADABLE, "no such entry"))
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
