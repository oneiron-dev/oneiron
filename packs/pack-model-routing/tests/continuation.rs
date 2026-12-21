//! The by-value operation coexists with the two ordinary slot operations.

use core_pack_api::base::register::Name;
use core_pack_api::body::EFFECT_A_MODEL_ANSWERS;
use core_pack_api::rows::store::BlobHash;
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, PortCall, PortOperation, Reach, VerbDecl, Version,
};
use pack_model_routing::continuation::{
    Branch, BranchFinish, ContinuationReply, ContinuationRequest,
};
use pack_model_routing::forms::{
    CallKind, Finish, Message, ModelHere, ModelLimits, Part, Role, Route, SlotAnswer,
    SlotDescribed, SlotRequest, Terminal, names as form,
};
use pack_model_routing::{declaration, port, verbs};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{from_value, json, to_value};

#[test]
fn only_continue_is_reserved_for_the_host() {
    let mut core = core_pack::declaration_part();
    core.effects.push(EffectDecl {
        name: EFFECT_A_MODEL_ANSWERS,
        guarded: false,
    });
    let routing = declaration();
    let tables = core_pack::put_together(&core, std::slice::from_ref(&routing)).unwrap();
    let slot = tables.ports.get(&port::SLOT).unwrap();
    assert_eq!(slot.input, form::SLOT_REQUEST);
    assert_eq!(slot.output, form::SLOT_ANSWER);
    let serve = PortOperation::new(
        port::SERVE,
        Reach::Inside,
        form::SLOT_REQUEST,
        form::SLOT_ANSWER,
    );
    let describe = PortOperation::new(
        port::DESCRIBE,
        Reach::Inside,
        form::NOTHING,
        form::SLOT_DESCRIBED,
    );
    let continuation = PortOperation::new(
        port::CONTINUE,
        Reach::Inside,
        form::CONTINUATION,
        form::CONTINUATIONS,
    )
    .host_filled();
    assert_eq!(slot.operation(&port::SERVE), Some(&serve));
    assert_eq!(slot.operation(&port::DESCRIBE), Some(&describe));
    assert_eq!(slot.operations.last(), Some(&continuation));
    for attempt in verbs::ATTEMPTS {
        assert_eq!(
            tables.verbs.get(&attempt).unwrap().decl.ports,
            [PortCall::new(port::SLOT, port::SERVE)]
        );
    }

    let mut filler = Declaration::new(Name::new("sample"), Version::new(0, 1, 0));
    filler.body = BodyForm::Compiled;
    filler.ports_filled.push(port::SLOT);
    let entry = |name, op: PortOperation| {
        VerbDecl::read(Name::new(name), op.request, op.answer).filling(port::SLOT, op.name)
    };
    filler.verbs = vec![
        entry("sample.serve", serve),
        entry("sample.describe", describe),
    ];
    core_pack::check_install(&tables, &filler).unwrap();
    let installed = core_pack::put_together(&core, &[routing, filler.clone()]).unwrap();
    for verb in &filler.verbs {
        assert_eq!(installed.verbs.get(&verb.name).unwrap().decl, *verb);
    }
    filler.verbs.push(entry("sample.continue", continuation));
    let refusal = core_pack::check_install(&tables, &filler).unwrap_err();
    assert_eq!(refusal.word, core_pack::words::FILLER_ENTRY);
}

fn exact<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Some(value),
        _ => None,
    }
}

fn check_bytes<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(
    value: &T,
    wire: &[u8],
) {
    assert_eq!(postcard::to_allocvec(value).unwrap(), wire);
    assert_eq!(exact::<T>(wire).as_ref(), Some(value));
    assert!(exact::<T>(&[wire, &[0]].concat()).is_none());
}

#[test]
fn ordinary_filler_frames_keep_their_positional_bytes() {
    let text = |s: &str| Part::Text {
        text: s.into(),
        signature: None,
    };
    let request = SlotRequest {
        kind: CallKind::Embed,
        model: "m".into(),
        route: Route {
            provider: "p".into(),
            codec: "c".into(),
            host: None,
            base_path: "/".into(),
            login: None,
        },
        messages: vec![Message {
            role: Role::User,
            parts: vec![text("x")],
        }],
        tools: vec![],
        params: [("k".into(), "v".into())].into(),
        provider_options: Default::default(),
        schema: Some("s".into()),
        deadline: None,
        limits: ModelLimits {
            streaming: true,
            context_tokens: 100,
            max_output_tokens: 9,
            ..Default::default()
        },
        voice: None,
        raw_controls: vec!["r".into()],
    };
    let answer = SlotAnswer::Served {
        parts: vec![text("y")],
        terminal: Terminal {
            finish: Finish::Length,
            usage: None,
            model_answered: Some("m".into()),
            partial: None,
        },
    };
    let described = SlotDescribed {
        models: vec![ModelHere {
            model: "m".into(),
            ready: true,
            kinds: vec![CallKind::Embed],
        }],
        serve_keeps_no_answer: true,
    };
    check_bytes(
        &request,
        b"\x01\x01m\x01p\x01c\0\x01/\0\
        \x01\x01\x01\0\x01x\0\
        \0\x01\x01k\x01v\0\x01\x01s\0\
        \x01\0\0\0\0\0\0\x64\x09\0\0\0\
        \0\x01\x01r",
    );
    check_bytes(&answer, b"\0\x01\0\x01y\0\x01\0\x01\x01m\0");
    check_bytes(&described, b"\x01\x01m\x01\x01\x01\x01");
}

#[test]
fn continuation_forms_are_exact_in_postcard_and_json() {
    let bytes = b"GGUF\x03\0\0\0\xff";
    let hash = BlobHash::of(bytes);
    let seed = u32::MAX - 1;
    for text in ["", " \t\n"] {
        let request = ContinuationRequest {
            hash,
            size: 9,
            bytes: bytes.to_vec(),
            text: text.into(),
            temperature: 1.5,
            top_k: 7,
            top_p: 0.75,
            max_output_tokens: 139,
            seed,
            n: 2,
        };
        let positional = (
            hash,
            9_u64,
            bytes.as_slice(),
            text,
            1.5_f32,
            7_u32,
            0.75_f32,
            139_u32,
            seed,
            2_u32,
        );
        check_bytes(&request, &postcard::to_allocvec(&positional).unwrap());
        let mut object = json!({
            "hash":hash.to_hex(), "size":9, "bytes":bytes, "text":text,
            "temperature":1.5, "top_k":7, "top_p":0.75, "max_output_tokens":139, "seed":seed, "n":2
        });
        assert_eq!(to_value(&request).unwrap(), object);
        assert_eq!(
            from_value::<ContinuationRequest>(object.clone()).unwrap(),
            request
        );
        object["other"] = json!(true);
        assert!(from_value::<ContinuationRequest>(object).is_err());
    }

    let reply = ContinuationReply {
        hash,
        branches: vec![
            Branch {
                seed,
                text: "".into(),
                finish: BranchFinish::Stop,
            },
            Branch {
                seed: 0,
                text: " \n".into(),
                finish: BranchFinish::Length,
            },
        ],
    };
    let positional = (hash, vec![(seed, "", 0_u32), (0, " \n", 1_u32)]);
    check_bytes(&reply, &postcard::to_allocvec(&positional).unwrap());
    let object = json!({"hash":hash.to_hex(),"branches":[
        {"seed":seed, "text":"", "finish":"stop"},
        {"seed":0, "text":" \n", "finish":"length"}
    ]});
    assert_eq!(to_value(&reply).unwrap(), object);
    assert_eq!(
        from_value::<ContinuationReply>(object.clone()).unwrap(),
        reply
    );
    for (pointer, bad) in [
        ("/hash", json!("A".repeat(64))),
        ("/hash", json!("ab")),
        ("/branches/0/finish", json!("Stop")),
    ] {
        let mut changed = object.clone();
        *changed.pointer_mut(pointer).unwrap() = bad;
        assert!(from_value::<ContinuationReply>(changed).is_err());
    }
    for pointer in ["", "/branches/1"] {
        let mut changed = object.clone();
        changed.pointer_mut(pointer).unwrap()["extra"] = json!(0);
        assert!(from_value::<ContinuationReply>(changed).is_err());
    }
}
