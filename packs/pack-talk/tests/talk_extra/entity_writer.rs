//! A stand-in for another pack that writes entities talk reads (`notes.note`, `tools.event_wake`): one entity kind,
//! which a caller writes by `<pack>.put` and the pack's own job writes for `<pack>.tell`. It declares what
//! talk names of the pack it stands for, the kinds talk hears and the powers talk asks for: a build that holds a pack and
//! not a name another pack uses of it is refused.

use crate::laboratory::{decode, raw};
use crate::publisher::{Act, Publisher};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, DocumentForm, Draft, KindDecl, RowKey, Shape};
use core_pack_api::{
    ActInput, Answer, BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version, armed_about,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One entity; the same origin is the same entity.
#[derive(Serialize, Deserialize)]
pub struct Entity {
    pub origin: Vec<u8>,
    pub label: String,
    pub fields: BTreeMap<String, String>,
}

pub(super) fn entities(pack: &str, kind: Name) -> Publisher {
    let name = |end: &str| Name::parse(&format!("{pack}.{end}")).unwrap();
    let mut d = Declaration::new(Name::parse(pack).unwrap(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let document = Some(DocumentForm::Text);
    d.kinds = vec![
        KindDecl::new(kind, TABLE_ENTITY, Shape::Entity { document }),
        KindDecl::new(name("told"), name("told"), Shape::Table),
    ];
    let own = format!("{pack}.");
    let talk = pack_talk::declaration();
    let named = |name: &Name| name.as_str().starts_with(&own);
    let heard = talk.hears.into_iter().filter(named);
    d.kinds
        .extend(heard.map(|heard| KindDecl::new(heard.clone(), heard, Shape::Table)));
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
    let asked = talk.grant_asked.powers.into_iter().filter(named);
    d.verbs
        .extend(asked.map(|power| VerbDecl::read(power, name("form"), name("form"))));
    d.grant_asked.powers = [name("job"), READ].into_iter().collect();
    Publisher::new(d, write_entity)
}

fn write_entity(act: Act<'_>) -> Result<Answer, Refusal> {
    let args = || decode::<ActInput>(act.input).args;
    let entity: Entity = match act.name.as_str().rsplit('.').next() {
        Some("job") => act
            .view
            .get(&armed_about(act.input)?)
            .unwrap()
            .read()
            .unwrap(),
        Some("tell") => {
            let told = act.declaration.kinds[1].name.clone();
            let key = RowKey::new(told.clone(), act.cx.act.to_stored());
            let batch = Batch::new().put(Draft::new(key.clone(), told, act.cx.place, args()));
            let job = act.declaration.jobs[0].name.clone();
            let answer = Answer {
                batch,
                ..Answer::default()
            };
            return Ok(answer.arming(job, key, act.cx.at));
        }
        Some("put") => decode(&args()),
        _ => panic!("unexpected entity verb {}", act.name),
    };
    let new = NewEntity {
        origin: entity.origin,
        place: act.cx.place,
        label: entity.label,
        fields: entity.fields,
        level: level::PRIVATE,
        document: Some(String::new()),
        source: Source::ToolOutput,
        written_from: Vec::new(),
    };
    let writer = act.core.memory().writer().unwrap_or(Writer {
        id: act.cx.actor.id,
        class: WriterClass::Outside,
    });
    let at = WriteContext {
        writer,
        at: act.cx.at,
    };
    let kind = &act.declaration.kinds[0];
    let (EntityId(id), batch) = act.core.memory().put_entity(act.view, kind, &at, new)?;
    Ok(Answer {
        output: raw(&id),
        batch,
        ..Answer::default()
    })
}
