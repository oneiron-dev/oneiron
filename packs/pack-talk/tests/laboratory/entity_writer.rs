//! A stand-in for another pack that writes entities talk reads (`notes.note`, `tools.event_wake`): one entity kind,
//! which a caller writes by `<pack>.put` and the pack's own job writes for `<pack>.tell`.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, DocumentForm, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, armed_about,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One entity; the same origin is the same entity.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Entity {
    pub origin: Vec<u8>,
    pub label: String,
    pub text: String,
    pub fields: BTreeMap<String, String>,
}

pub struct EntityWriter(pub Declaration);

impl EntityWriter {
    /// The pack `pack` with the entity kind `kind`.
    pub fn of(pack: &str, kind: Name) -> EntityWriter {
        let name = |end: &str| Name::parse(&format!("{pack}.{end}")).unwrap();
        let mut d = Declaration::new(Name::parse(pack).unwrap(), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        let document = Some(DocumentForm::Text);
        d.kinds = vec![
            KindDecl::new(kind, TABLE_ENTITY, Shape::Entity { document }),
            KindDecl::new(name("told"), name("told"), Shape::Table),
        ];
        d.effects = vec![EffectDecl {
            name: name("rows"),
            guarded: false,
        }];
        d.jobs = vec![
            JobDecl::new(name("job"), When::PerArming)
                .at_its_subject()
                .under_power(name("job")),
        ];
        let write = |end| {
            let (form, rows) = (name("form"), [name("rows")]);
            VerbDecl::write(
                name(end),
                form.clone(),
                form,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &rows,
            )
        };
        d.verbs = vec![write("put"), write("tell"), write("job")];
        d.grant_asked.powers = [name("job"), READ].into_iter().collect();
        EntityWriter(d)
    }
}

impl CompiledBody for EntityWriter {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = || postcard::from_bytes::<ActInput>(input).unwrap().args;
        let entity: Entity = match name.as_str().rsplit('.').next() {
            Some("job") => view.get(&armed_about(input)?).unwrap().read().unwrap(),
            Some("tell") => {
                let told = self.0.kinds[1].name.clone();
                let key = RowKey::new(told.clone(), cx.act.to_stored());
                let batch = Batch::new().put(Draft::new(key.clone(), told, cx.place, args()));
                let job = self.0.jobs[0].name.clone();
                let answer = Answer {
                    batch,
                    ..Answer::default()
                };
                return Ok(answer.arming(job, key, cx.at));
            }
            _ => postcard::from_bytes(&args()).unwrap(),
        };
        let new = NewEntity {
            origin: entity.origin,
            place: cx.place,
            label: entity.label,
            fields: entity.fields,
            level: level::PRIVATE,
            document: Some(entity.text),
            source: Source::ToolOutput,
            written_from: Vec::new(),
        };
        let writer = core.memory().writer().unwrap_or(Writer {
            id: cx.actor.id,
            class: WriterClass::Outside,
        });
        let at = WriteContext { writer, at: cx.at };
        let kind = &self.0.kinds[0];
        let (EntityId(id), batch) = core.memory().put_entity(view, kind, &at, new)?;
        let output = postcard::to_allocvec::<Id>(&id).unwrap();
        Ok(Answer {
            output,
            batch,
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
