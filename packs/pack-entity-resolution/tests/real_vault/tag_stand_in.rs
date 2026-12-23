//! A small pack in the place of `tag` (not landed): it keeps one observation per turn in EXACTLY the form `tag`
//! publishes (`pack_entity_resolution::tag_forms`, from the crate `forms-tag`), in the table `tag.observation`, and
//! answers `tag.read` as that names file says (one entry per asked turn that has an observation the caller is shown,
//! in the order asked). It also writes, for the tests, a turn of one message as `tag` reads talk (NAMES[talk]: a turn
//! entity whose field `messages` holds its messages' keys in hex; a message entity whose document is its text), and
//! a person (an entity whose label is the name).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::memory::{EntityId, Filter, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewEntity, NewRecord, RecordBody, RecordId, Source, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Indexed, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version, read_input};
use pack_entity_resolution::tag_forms::{Freshness, Observation, ReadArgs, ReadOutput, TurnObserved};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PACK: Name = Name::new("tag");
pub const OBSERVATION: Name = Name::new("tag.observation");
pub const TURN: Name = Name::new("tag.test_turn");
pub const MESSAGE: Name = Name::new("tag.test_message");
pub const PERSON: Name = Name::new("tag.test_person");
pub const READ: Name = Name::new("tag.read");
pub const PUT_TURN: Name = Name::new("tag.test_put_turn");
pub const PUT_PERSON: Name = Name::new("tag.test_put_person");
pub const PLACE: Name = Name::new("tag.test_place");
pub const PUT_PLACE: Name = Name::new("tag.test_put_place");
pub const PUT_TURN_BY: Name = Name::new("tag.test_put_turn_by");
pub const OBSERVE: Name = Name::new("tag.test_observe");
const ROWS: Name = Name::new("tag.rows");
const UNREADABLE: Name = Name::new("tag.input_unreadable");

/// `tag.test_put_turn`: the turn's one message. `tag.test_put_person`: the label, and a public description.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Text(pub String);

/// `tag.test_put_turn_by`: the turn's one message and the turn's author (NAMES[talk]: a turn holds its author).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TextBy(pub String, pub Id);

/// `tag.test_observe`: the turn and its observation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Observe {
    pub turn: RowKey,
    pub observation: Observation,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    // The lead's answer of 2 Dec: the observation as a derived Record of Memory's (which a hearer is told of), naming
    // its turn in the field `turn` (hex) and holding the published form, encoded, in the field `observation`.
    let mut observation = KindDecl::new(OBSERVATION, TABLE_RECORD, Shape::Record).stays_on_one_machine("a tagger's reading");
    observation.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let turn = KindDecl::new(TURN, TABLE_ENTITY, Shape::Entity { document: None });
    let mut message = KindDecl::new(MESSAGE, TABLE_ENTITY, Shape::Entity { document: Some(core_pack_api::rows::store::DocumentForm::Text) });
    message.indexed = Indexed { words: true, vector: false, graph: false };
    let mut person = KindDecl::new(PERSON, TABLE_ENTITY, Shape::Entity { document: None });
    person.indexed = Indexed { words: true, vector: false, graph: false };
    let mut place = KindDecl::new(PLACE, TABLE_ENTITY, Shape::Entity { document: None });
    place.indexed = Indexed { words: true, vector: false, graph: false };
    d.kinds = vec![observation, turn, message, person, place];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let form = |s: &'static str| Name::new(s);
    d.verbs = vec![
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::read(READ, form("tag.form.read_args"), form("tag.form.read_output")) },
        VerbDecl::write(PUT_TURN, form("tag.form.test_text"), form("tag.form.test_id"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::write(PUT_PERSON, form("tag.form.test_text"), form("tag.form.test_id"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::write(PUT_PLACE, form("tag.form.test_text"), form("tag.form.test_id"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::write(PUT_TURN_BY, form("tag.form.test_text_by"), form("tag.form.test_id"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::write(OBSERVE, form("tag.form.test_observe"), form("tag.form.test_id"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
    ];
    d.grant_asked.powers = [powers::READ].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d.words.role_presets = vec![core_pack_api::RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![READ] }];
    d
}

/// The stand-in and the label map its `tag.read` answers: a label -> the kind of thing it names.
pub struct TagStandIn(Declaration, BTreeMap<String, String>);

pub fn body() -> TagStandIn {
    body_naming(&[("person", PERSON), ("place", PLACE)])
}

/// The stand-in with another label map in force, as an Owner's `tag.labels` may name any kind.
pub fn body_naming(labels: &[(&str, Name)]) -> TagStandIn {
    let named = |(label, kind): &(&str, Name)| (label.to_string(), kind.as_str().to_string());
    TagStandIn(declaration(), labels.iter().map(named).collect())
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
    fn entity(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, kind: &Name, label: String, document: Option<String>, fields: Vec<(String, String)>) -> Result<(Id, Batch), Refusal> {
        let origin = [cx.act.to_stored().as_slice(), kind.as_str().as_bytes()].concat();
        let new = NewEntity { origin, place: cx.place, label, fields: fields.into_iter().collect(), level: 0, document, source: Source::UserStated, written_from: Vec::new() };
        let (EntityId(id), batch) = core.memory().put_entity(view, self.kind(kind), &writer(cx), new)?;
        Ok((id, batch))
    }
}

impl CompiledBody for TagStandIn {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &READ {
            let args: ReadArgs = self.args(name, cx, input)?;
            let kept: Vec<RecordBody> = core.memory().read_rows(view, &TABLE_RECORD, &Filter { kinds: vec![OBSERVATION], ..Filter::default() }, 0).into_iter().filter_map(|seen| seen.row.read::<RecordBody>()).collect();
            let mut turns = Vec::new();
            for asked in args.turns {
                // A turn's key, or an observation's key as heard (its field `turn` names the turn).
                let turn = match view.get(&asked).filter(|row| row.kind == OBSERVATION).and_then(|row| row.read::<RecordBody>()) {
                    Some(body) => match body.fields.get("turn").and_then(|hex| unhex(hex)) {
                        Some(bytes) => RowKey::new(TABLE_ENTITY, bytes),
                        None => continue,
                    },
                    None => asked,
                };
                // The current observation of the turn: its newest reading.
                let of_turn = kept.iter().filter(|body| body.fields.get("turn") == Some(&hex(&turn.key)));
                let read = of_turn.filter_map(|body| unhex(body.fields.get("observation")?)).filter_map(|bytes| postcard::from_bytes::<Observation>(&bytes).ok());
                if let Some(observation) = read.max_by_key(|observation| observation.observed_at) {
                    turns.push(TurnObserved { turn, state: Freshness::Current, observation });
                }
            }
            // The label map: label -> the kind of thing it names (here the name of an entity kind); no other label
            // names an entity (a pronoun's label stays out).
            let labels = self.1.clone();
            done(&ReadOutput { turns, labels, relations: Default::default() }, Batch::new())
        } else if name == &PUT_TURN || name == &PUT_TURN_BY {
            let (text, author) = if name == &PUT_TURN {
                let Text(text) = self.args(name, cx, input)?;
                (text, None)
            } else {
                let TextBy(text, author) = self.args(name, cx, input)?;
                (text, Some(author))
            };
            let (message, first) = self.entity(cx, view, core, &MESSAGE, "a message".into(), Some(text), Vec::new())?;
            let mut fields = vec![("messages".to_string(), hex(&RowKey::by_id(TABLE_ENTITY, message).key))];
            fields.extend(author.map(|author| ("author".to_string(), hex(&author.to_stored()))));
            let (turn, second) = self.entity(cx, view, core, &TURN, "a turn".into(), None, fields)?;
            done(&(turn, message), first.and(second))
        } else if name == &PUT_PERSON || name == &PUT_PLACE {
            let Text(label) = self.args(name, cx, input)?;
            let kind = if name == &PUT_PERSON { PERSON } else { PLACE };
            let (id, batch) = self.entity(cx, view, core, &kind, label, None, Vec::new())?;
            done(&id, batch)
        } else if name == &OBSERVE {
            let mut observe: Observe = self.args(name, cx, input)?;
            // The messages the tagger read: the turn's, as `tag` reads talk (its field `messages`, keys in hex).
            let named = view.get(&observe.turn).and_then(|row| row.read::<core_pack_api::rows::memory::EntityBody>()).and_then(|body| body.fields.get("messages").cloned()).unwrap_or_default();
            observe.observation.messages = named.split(' ').filter_map(unhex).map(|bytes| RowKey::new(TABLE_ENTITY, bytes)).collect();
            let fields = [("turn".to_string(), hex(&observe.turn.key)), ("observation".to_string(), hex(&postcard::to_allocvec(&observe.observation).expect("plain data")))];
            let new = NewRecord {
                place: cx.place,
                text: "an observation".into(),
                fields: fields.into_iter().collect(),
                source: Source::Observed,
                level: 0,
                written_from: vec![observe.turn.clone()],
                origin: [
                    b"tag.observation/".as_slice(),
                    &observe.turn.key,
                    &observe.observation.observed_at.0.to_be_bytes(),
                ]
                .concat(),
                occurred: None,
            };
            let (RecordId(id), batch) = core.memory().put_record(view, self.kind(&OBSERVATION), &writer(cx), new)?;
            done(&id, batch)
        } else {
            Err(Refusal::new(UNREADABLE, "no such entry"))
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(hex: &str) -> Option<Vec<u8>> {
    let digit = |byte: u8| (byte as char).to_digit(16).map(|d| d as u8);
    hex.as_bytes().chunks(2).map(|pair| Some(digit(pair[0])? << 4 | digit(*pair.get(1)?)?)).collect()
}
