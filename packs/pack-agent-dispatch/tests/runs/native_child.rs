//! Follow one native child through the real model router and a scripted slot.

use super::*;
use crate::wire;
use pack_agent_loop::forms::{Projection, StepEnd, StepShown, StepsAsked, StepsShown};
use pack_agent_loop::steps::{Half, step_key};
use pack_agent_loop::{verbs as loop_verbs, words as loop_words};
use pack_model_routing::forms::{CallKind, ModelAbility, Part, RowsChanged};
use pack_model_routing::verbs as route;
use proofs_host::openings::overlaid;

const WIRE: Name = Name::new("wirefill.serve");
const CALLS: [Name; 4] = [
    route::GENERATE_UNKEPT,
    route::BIND,
    route::ATTEMPT_FREE_UNKEPT,
    WIRE,
];
const MODEL: &str = "family/test-slot-model";
const WIRE_MODEL: &str = "test-slot-model";
const OFFER: &str = "wirefill-chat";
const PROMPT: &str = "Answer directly in plain text.";
const REPLY: &str = "Plain text child reply from model slot.";

#[derive(Default)]
struct Trace {
    offers: usize,
    calls: Vec<Name>,
}

fn native(trace: Arc<Mutex<Trace>>) -> Vault {
    let mut model = pack_model_routing::declaration();
    // Neither starter nor child gets model powers. The seat's published
    // grant includes BIND, which this fixture also uses for offer lookup.
    model.words.role_presets.clear();
    model
        .verbs
        .iter_mut()
        .find(|verb| verb.name == route::OFFERS)
        .unwrap()
        .power = route::BIND;
    let log = trace.clone();
    let router = overlaid(
        &model,
        pack_model_routing::body(),
        move |_, name, _, _, _, _| {
            if name == &route::OFFERS {
                log.lock().unwrap().offers += 1;
            } else if CALLS.contains(name) {
                log.lock().unwrap().calls.push(name.clone());
            }
            None
        },
    );
    let kind = CallKind::Generate;
    let slot = wire::slot(
        "wirefill",
        kind,
        &[WIRE_MODEL],
        false,
        move |_, _, request| {
            trace.lock().unwrap().calls.push(WIRE);
            let mut parts = request.messages.into_iter().flat_map(|m| m.parts);
            assert!(parts.any(|p| matches!(p, Part::Text {text,..} if text.contains(PROMPT))));
            (wire::served(format!("rest()\n{REPLY}"), None), Batch::new())
        },
    );
    let build = Build::default()
        .with_pack(
            pack_agent_definitions::declaration(),
            pack_agent_definitions::body(),
        )
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(model, router)
        .with_pack(slot.declaration.clone(), slot)
        .with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        )
        .with_pack(pack_agent_loop::declaration(), pack_agent_loop::body());
    let mut v = installed(build);
    let mut model = wire::model(MODEL, kind);
    model.context_tokens = 32_768;
    model.abilities.push(ModelAbility::ToolCalling);
    let provider = wire::provider("wirefill", None);
    let offer = wire::offer(OFFER, "wirefill", &model, WIRE_MODEL);
    wire::put(&mut v, home(), route::PROVIDER_PUT, &provider);
    wire::put(&mut v, home(), route::MODEL_PUT, &model);
    wire::put(&mut v, home(), route::OFFER_PUT, &offer);
    wire::bind(&mut v, home(), "chat", vec![offer.name]);
    let _: RowsChanged = v.owner(route::HERE_REPORT, &(), home());
    v
}

#[test]
fn native_loop_child_persists_steps_calls_model_slot_and_completes_plain_text_reply() {
    let trace = Arc::new(Mutex::new(Trace::default()));
    let mut vault = native(trace.clone());
    let at = home();
    let prompt = create_note(&mut vault, "Native child", PROMPT, at);
    let fields = definition_fields("native", vec![notes::LIST], Some(pack_agent_loop::PACK));
    let (saved, _) = save_and_admit(&mut vault, fields, at);
    let starter = vault.let_in("Starter", Some(at));
    vault.give(
        Holder::person(starter.person),
        None,
        &[
            verbs::SPAWN,
            defs::GET,
            defs::SEAT_OF,
            powers::READ,
            notes::LIST,
        ],
        Reach::At(at),
    );
    let viewer = vault.let_in("Viewer", Some(at));
    vault.give(
        Holder::person(viewer.person),
        None,
        &[loop_verbs::STEPS, powers::READ],
        Reach::At(at),
    );
    let outsider = vault.let_in("Outsider", Some(elsewhere()));
    vault.give(
        Holder::person(outsider.person),
        None,
        &[loop_verbs::STEPS],
        Reach::Vault,
    );
    vault.give(
        Holder::person(outsider.person),
        None,
        &[powers::READ],
        Reach::At(elsewhere()),
    );

    let args = SpawnArgs {
        id: None,
        ..spawn(
            &saved,
            &prompt,
            Name::new("native.child.reply"),
            &[notes::LIST],
        )
    };
    let child = start_child(&mut vault, Some(starter), &args, at).child;
    let opened = step_key(&child, 0, Half::Opened);
    let closed = step_key(&child, 0, Half::Closed);
    vault.tick_after(100);
    let rows = vault.rows_and_reopen();
    assert!(rows.iter().any(|(key, _)| *key == opened));
    assert!(!rows.iter().any(|(key, _)| *key == closed));
    assert!(
        rows.iter()
            .any(|(key, _)| key.table.as_str() == "memory.lineage")
    );
    assert!(trace.lock().unwrap().calls.is_empty());

    vault.tick_reports(6);
    {
        let t = trace.lock().unwrap();
        assert!(t.offers >= 1);
        assert_eq!(t.calls, CALLS);
    }
    let rows = vault.stored_rows();
    for part in [&opened, &closed] {
        assert!(rows.iter().any(|(key, _)| key == part));
    }
    assert!(
        rows.iter()
            .any(|(key, row)| key.table == pack_model_routing::kinds::FILL && row.place == at)
    );
    let effects = Receipts::read(&rows);
    effects.expect(None, route::PROVIDER_PUT, 1, &[]); // Provisioned once before the child started.
    for verb in CALLS {
        effects.expect(None, verb, 1, &[]);
    }
    let runs = effects.get(&loop_verbs::SEAT_RUN);
    assert!(runs.iter().all(|r| r.end == ReceiptEnd::Applied));
    for word in [loop_words::STEP_OPENED, loop_words::RESTED] {
        assert!(runs.iter().any(|r| r.word.as_ref() == Some(&word)));
    }
    let steps = effects.get(&verbs::STEP);
    assert!(steps.len() >= 2 && steps.iter().all(|r| r.end == ReceiptEnd::Applied));
    vault.reopen();

    let asked = StepsAsked {
        run: child,
        from: 0,
        size: None,
        projection: Projection::Whole,
    };
    let read = |vault: &mut Vault, who: proofs_host::LetIn, place| -> StepsShown {
        vault.done_by(Some(who.key), loop_verbs::STEPS, &asked, place)
    };
    let shown = read(&mut vault, viewer, at);
    assert_eq!(shown.count, 1);
    let step = match shown.steps.as_slice() {
        [
            StepShown::Whole {
                step: 0,
                opened: Some(_),
                closed: Some(c),
            },
        ]
        | [
            StepShown::InContext {
                step: 0,
                opened: Some(_),
                closed: Some(c),
                ..
            },
        ] => c,
        other => panic!("expected one complete step, got {other:?}"),
    };
    assert_eq!(step.end, StepEnd::Rested);
    let reply = step.replied.as_ref().unwrap();
    assert_eq!(reply.program, None);
    assert_eq!(reply.reply, REPLY);
    assert_eq!(reply.model, MODEL);

    let hidden = |steps: StepsShown| {
        assert_eq!(steps.count, 0);
        assert!(steps.steps.is_empty());
    };
    for query_place in [elsewhere(), at] {
        hidden(read(&mut vault, outsider, query_place));
    }
    vault.erase(&prompt, at);
    hidden(read(&mut vault, viewer, at));
    assert!(
        !vault
            .stored_rows()
            .iter()
            .any(|(key, _)| *key == opened || *key == closed)
    );
}
