//! Serve the current observation of each visible turn in tag.read order.
//! Records exercise the same listener as production tagging.

use super::support::{Call, answer, probe};
use core_pack_api::base::hex::{decode_vec as unhex, encode as hex};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::memory::{
    EntityBody, EntityId, Filter, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewEntity, NewRecord, RecordBody,
    RecordId, Source, TABLE_ENTITY, TABLE_RECORD, WriteContext,
};
use core_pack_api::rows::store::{Indexed, KindDecl, RowKey, Shape};
use core_pack_api::{
    Answer, BodyForm, CompiledBody, Declaration, EffectDecl, PlaceFrom, Undo, VerbDecl, Version, read_input,
};
use pack_entity_resolution::tag_forms::{Freshness, Observation, ReadArgs, ReadOutput, TurnObserved};
use proofs_host::{decode, models::encode};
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
pub const OBSERVE: Name = Name::new("tag.test_observe");
const ROWS: Name = Name::new("tag.rows");
const UNREADABLE: Name = Name::new("tag.input_unreadable");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    // The listener reads the turn key and encoded observation from a Memory record.
    let mut observation =
        KindDecl::new(OBSERVATION, TABLE_RECORD, Shape::Record).stays_on_one_machine("a tagger's reading");
    observation.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let turn = KindDecl::new(TURN, TABLE_ENTITY, Shape::Entity { document: None });
    let indexed = |kind, document| {
        let mut entry = KindDecl::new(kind, TABLE_ENTITY, Shape::Entity { document });
        entry.indexed = Indexed { words: true, vector: false, graph: false };
        entry
    };
    let message = indexed(MESSAGE, Some(core_pack_api::rows::store::DocumentForm::Text));
    d.kinds = vec![observation, turn, message, indexed(PERSON, None), indexed(PLACE, None)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let write = |verb, form| {
        VerbDecl::write(verb, form, Name::new("tag.form.test_id"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS])
    };
    let text = Name::new("tag.form.test_text");
    let read = VerbDecl::read(READ, Name::new("tag.form.read_args"), Name::new("tag.form.read_output"));
    d.verbs = vec![
        VerbDecl { place: PlaceFrom::Input, ..read },
        write(PUT_TURN, text.clone()),
        write(PUT_PERSON, text),
        write(OBSERVE, Name::new("tag.form.test_observe")),
    ];
    d.grant_asked.powers = [powers::READ].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d.words.role_presets = vec![core_pack_api::RolePreset {
        role: core_pack_api::decls::grant::roles::MEMBER,
        powers: vec![READ],
    }];
    d
}

pub fn body() -> impl CompiledBody {
    body_naming(&[("person", PERSON), ("place", PLACE)])
}

fn read<T: serde::de::DeserializeOwned>(args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|_| Refusal::new(UNREADABLE, "args"))
}

pub fn body_naming(labels: &[(&str, Name)]) -> impl CompiledBody + use<> {
    let labels: BTreeMap<_, _> =
        labels.iter().map(|(label, kind)| (label.to_string(), kind.to_string())).collect();
    let declared = declaration();
    let verbs = declared.verbs.clone();
    let kinds = declared.kinds.clone();
    probe(&declared, move |call| {
        let Call { name, cx, view, input, core } = call;
        let verb = verbs.iter().find(|v| &v.name == name).expect("declared verb");
        let args = read_input(verb, &cx.place, input)?.args;
        if name == &READ {
            let ReadArgs { turns } = read(&args)?;
            let turns = current(&call, turns);
            return Ok(answer(&ReadOutput { turns, labels: labels.clone(), ..ReadOutput::default() }));
        }
        let kind = |name: &Name| kinds.iter().find(|k| &k.name == name).expect("declared kind");
        let memory = core.memory();
        let writer = WriteContext { writer: memory.writer().expect("a proved writer"), at: cx.at };
        let entity = |name: Name, label, document, fields| {
            let origin = [cx.act.to_stored().as_slice(), name.as_str().as_bytes()].concat();
            let new = NewEntity {
                origin,
                place: cx.place,
                label,
                fields,
                level: 0,
                document,
                source: Source::UserStated,
                written_from: vec![],
            };
            memory.put_entity(view, kind(&name), &writer, new)
        };
        if name == &PUT_PERSON {
            let (EntityId(id), batch) = entity(PERSON, read(&args)?, None, BTreeMap::new())?;
            return Ok(Answer { batch, ..answer(&id) });
        }
        if name == &PUT_TURN {
            let text = Some(read(&args)?);
            let (EntityId(message), first) = entity(MESSAGE, "a message".into(), text, BTreeMap::new())?;
            let fields =
                BTreeMap::from([("messages".into(), hex(&RowKey::by_id(TABLE_ENTITY, message).key))]);
            let (EntityId(turn), second) = entity(TURN, "a turn".into(), None, fields)?;
            return Ok(Answer { batch: first.and(second), ..answer(&(turn, message)) });
        }
        assert_eq!(name, &OBSERVE);
        let (turn, mut observation): (RowKey, Observation) = read(&args)?;
        let entity = view.get(&turn).unwrap().read::<EntityBody>().unwrap();
        observation.messages = entity.fields["messages"]
            .split(' ')
            .map(|key| RowKey::new(TABLE_ENTITY, unhex(key).unwrap()))
            .collect();
        let fields = BTreeMap::from([
            ("turn".into(), hex(&turn.key)),
            ("observation".into(), hex(&encode(&observation))),
        ]);
        let at = observation.observed_at.0.to_be_bytes();
        let origin = [b"tag.observation/".as_slice(), &turn.key, &at].concat();
        let record = NewRecord {
            place: cx.place,
            text: "an observation".into(),
            fields,
            source: Source::Observed,
            level: 0,
            written_from: vec![turn],
            origin,
            occurred: None,
        };
        let (RecordId(id), batch) = memory.put_record(view, kind(&OBSERVATION), &writer, record)?;
        Ok(Answer { batch, ..answer(&id) })
    })
}

fn current(call: &Call<'_>, asked: Vec<RowKey>) -> Vec<TurnObserved> {
    let filter = Filter { kinds: vec![OBSERVATION], ..Filter::default() };
    let seen = call.core.memory().read_rows(call.view, &TABLE_RECORD, &filter, 0);
    let mut turns = BTreeMap::new();
    let mut newest = BTreeMap::<RowKey, Observation>::new();
    for visible in seen {
        let record = visible.row.read::<RecordBody>().unwrap();
        let turn = RowKey::new(TABLE_ENTITY, unhex(&record.fields["turn"]).unwrap());
        let reading: Observation = decode(&unhex(&record.fields["observation"]).unwrap());
        turns.insert(visible.key, turn.clone());
        if newest.get(&turn).is_none_or(|old| old.observed_at <= reading.observed_at) {
            newest.insert(turn, reading);
        }
    }
    // A listener gets the observation key. A direct read names the turn.
    asked
        .into_iter()
        .filter_map(|key| {
            let turn = turns.get(&key).unwrap_or(&key);
            let observation = newest.get(turn)?.clone();
            Some(TurnObserved { turn: turn.clone(), state: Freshness::Current, observation })
        })
        .collect()
}
