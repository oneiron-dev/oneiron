use crate::test_model;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::STANDING_GRANT_WORK;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape};
use core_pack_api::{
    Answer, BodyForm, Callers, CompiledBody, Declaration, EffectDecl, HeardChanges, HeardHow,
    InnerCall, Undo, VerbDecl, Version,
};
use pack_model_routing::forms::{CallKind, Part};
use pack_model_routing::verbs;
use pack_tagging::forms::{ReadArgs, ReadOutput};
use proofs_host::{
    Vault, calling_pack, decode,
    openings::{at, overlaid},
};

pub const ANSWER: Name = Name::new("tagger.answer");
pub const CALLS: Name = Name::new("tagger.calls");
const MODEL: &str = "stand-in/tagger-v1";

pub fn tagger() -> test_model::Slot {
    let mut slot = test_model::slot(
        "tagger",
        CallKind::Tag,
        &[MODEL],
        false,
        |cx, _, request| {
            let [Part::Text { text, .. }] = request.messages[0].parts.as_slice() else {
                panic!("expected tag input")
            };
            let key = RowKey::new(CALLS, cx.act.to_stored());
            let batch = Batch::new().put(Draft::of(key, CALLS, cx.place, text));
            let answer = cx.settings.get(&ANSWER).and_then(Value::as_text).unwrap();
            (test_model::served(answer, None), batch)
        },
    );
    slot.declaration
        .kinds
        .push(KindDecl::new(CALLS, CALLS, Shape::Table));
    let empty = Value::Text(String::new());
    slot.declaration.keys.push(KeyDecl::new(
        ANSWER,
        empty.clone(),
        empty,
        CompareRule::NotComparable,
    ));
    slot
}

pub fn bind(vault: &mut Vault, place: Place) {
    let mut provider = test_model::provider("tagger", Some("tagger.example.com"));
    provider.codecs = [(CallKind::Tag, "stand-in.tag".into())].into();
    let model = test_model::model(MODEL, CallKind::Tag);
    let offer = test_model::offer("offer-stand-in-tagger-v1", "tagger", &model, MODEL);
    test_model::put(vault, place, verbs::PROVIDER_PUT, &provider);
    test_model::put(vault, place, verbs::MODEL_PUT, &model);
    test_model::put(vault, place, verbs::OFFER_PUT, &offer);
    test_model::bind(vault, place, "extraction_encoder", vec![offer.name]);
}

pub const TOLD: Name = Name::new("listener.told");

pub fn listener() -> (Declaration, impl CompiledBody) {
    const HEARD: Name = Name::new("listener.heard");
    const FORM: Name = Name::new("listener.form.any");
    const ROWS: Name = Name::new("listener.rows");
    let mut d = Declaration::new(Name::new("listener"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds.push(KindDecl::new(TOLD, TOLD, Shape::Table));
    d.effects.push(EffectDecl {
        name: ROWS,
        guarded: false,
    });
    d.hears.push(pack_tagging::kinds::OBSERVATION);
    d.jobs
        .push(JobDecl::hearing(HEARD).under_power(powers::WORK));
    let mut heard = VerbDecl::write(
        HEARD,
        FORM,
        FORM,
        STANDING_GRANT_WORK,
        Undo::Unstated,
        &[ROWS],
    );
    heard.callers = Callers::CoreOnly;
    d.verbs.push(heard);
    d.grant_asked
        .powers
        .extend([powers::WORK, powers::READ, pack_tagging::verbs::READ]);
    let (_, body) = calling_pack::calling_any([]);
    let listener = overlaid(&d, body, |_, _, _, view, input, core| {
        let mut batch = Batch::new();
        for change in HeardChanges::read(input).unwrap().changes {
            if change.how != HeardHow::Written {
                continue;
            }
            let place = view.get(&change.key).expect("heard row").place;
            let asked = at(
                place,
                &ReadArgs {
                    turns: vec![change.key],
                },
            );
            let InnerCall::Done(bytes) =
                core.call_verb(&pack_tagging::verbs::READ, &asked.encode())
            else {
                panic!("listener could not read observation")
            };
            let answered: ReadOutput = decode(&bytes);
            for observed in answered.turns {
                let key = RowKey::new(TOLD, observed.turn.key);
                let count = observed.observation.mentions.len() as u32;
                batch = batch.put(Draft::of(key, TOLD, place, &count));
            }
        }
        Some(Ok(Answer {
            batch,
            ..Answer::default()
        }))
    });
    (d, listener)
}
