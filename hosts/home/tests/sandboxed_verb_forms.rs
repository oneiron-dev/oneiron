//! A live sandboxed verb at the JSON door and at the runner's import boundary.

use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::forms::FormWalker;
use core_pack_api::runner::IMPORT_NOT_NAMED;
use core_pack_api::{
    ActInput, BodyForm, ContentHash, Declaration, FieldDecl, FormDecl, FormShape, VerbDecl, Version,
};
use host_node::fenced_code::GUEST_TRAPPED;
use proofs_host::{Build, Vault, done, large_files::filing, log_place, refused};
use serde_json::{Value, json};

#[test]
fn up4_sandboxed_verb_catches_granted_refusal_keeps_trap_text_and_registers_forms() {
    const INSPECT: Name = Name::new("example.inspect");
    const INPUT: Name = Name::new("example.input");
    const OUTPUT: Name = Name::new("example.output");
    let source = r#"
        const { n } = JSON.parse(input);
        try {
            if (n === 0) await oneiron.call("filing.read", "example.ts");
            await oneiron.call("setting.read", "example.missing");
        } catch (e) {
            if (n === 1) throw new Error("boom-custom-detail");
            finish({ word: e.word, answer: n * 2 });
        }
    "#;
    let (files, body) = filing();
    let build = Build::default()
        .with_pack(files.clone(), body)
        .with_javascript(2_000_000_000);
    let mut vault = Vault::open(build);
    vault.install(&files);
    vault.file("example.ts", source.as_bytes(), log_place());
    let mut pack = Declaration::new(Name::new("example"), Version::new(1, 0, 0));
    pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(source.as_bytes()),
    };
    pack.grant_asked.powers.insert(powers::READ);
    pack.verbs.push(VerbDecl::read(INSPECT, INPUT, OUTPUT));
    let field = |name: &str, shape| FieldDecl {
        name: name.into(),
        shape,
    };
    pack.forms = vec![
        FormDecl {
            name: INPUT,
            shape: FormShape::Record(vec![field("n", FormShape::U32)]),
        },
        FormDecl {
            name: OUTPUT,
            shape: FormShape::Record(vec![
                field("word", FormShape::Text),
                field("answer", FormShape::U64),
            ]),
        },
    ];
    vault.install(&pack);
    let forms = vault.host().forms().clone();
    vault.host().forms().register_declaration(&pack);
    assert_eq!(forms.schema(&INPUT).unwrap()["required"], json!(["n"]));
    let bad = forms
        .args(&INSPECT, r#"{"n":"text"}"#, None)
        .unwrap()
        .unwrap_err();
    assert_eq!(bad.form, INPUT);
    let mut invoke = |n| {
        let args = forms
            .args(&INSPECT, &json!({"n":n}).to_string(), None)
            .unwrap()
            .unwrap();
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        vault.owner_frame(INSPECT, frame, log_place())
    };
    let (output, _) = done(invoke(21), &INSPECT);
    assert_eq!(
        forms.output(&INSPECT, &output),
        Some(json!({"answer":42, "word":"setting.unknown_key"}))
    );
    let trap = refused(invoke(1));
    assert_eq!(trap.word, GUEST_TRAPPED);
    assert!(trap.why.contains("boom-custom-detail"), "{trap:?}");
    let ungranted = refused(invoke(0));
    assert_eq!(ungranted.word, IMPORT_NOT_NAMED);
    assert!(!ungranted.why.contains("boom-custom-detail"));
}

#[test]
fn up4_fix_hold_end_to_end_sandboxed_verb_walked_forms_and_bare_map() {
    const ANSWER: Name = Name::new("example.answer");
    const TALLY: Name = Name::new("example.tally");
    const WALKED_UNIT: Name = Name::new("vault.nothing");
    const WALKED_U64: Name = Name::new("example.walked_u64");
    const COLOR: Name = Name::new("example.color");
    const COUNTS: Name = Name::new("example.counts");

    let source = r#"
        if (verb === "example.answer") {
            const parsed = JSON.parse(input);
            if (parsed !== null) throw new Error("expected null unit input");
            finish(42);
            return;
        }
        if (verb === "example.tally") {
            const counts = JSON.parse(input);
            finish({ Red: (counts.Red ?? 0) + 1, Blue: (counts.Blue ?? 0) + 2 });
            return;
        }
        throw new Error("unexpected verb: " + verb);
    "#;

    let (files, body) = filing();
    let build = Build::default()
        .with_pack(files.clone(), body)
        .with_javascript(2_000_000_000)
        .opening_with(|opening| {
            opening.forms.push(|forms| forms.form::<u64>(WALKED_U64));
        });
    let mut vault = Vault::open(build);
    vault.install(&files);
    vault.file("walked_and_map.ts", source.as_bytes(), log_place());

    let field = |name: &str, shape| FieldDecl {
        name: name.into(),
        shape,
    };
    let mut pack = Declaration::new(Name::new("example"), Version::new(1, 0, 0));
    pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(source.as_bytes()),
    };
    pack.verbs
        .push(VerbDecl::read(ANSWER, WALKED_UNIT, WALKED_U64));
    pack.verbs.push(VerbDecl::read(TALLY, COUNTS, COUNTS));
    pack.forms = vec![
        FormDecl {
            name: COLOR,
            shape: FormShape::OneOf(vec![
                field("Red", FormShape::Nothing),
                field("Blue", FormShape::Nothing),
            ]),
        },
        FormDecl {
            name: COUNTS,
            shape: FormShape::Map {
                key: Box::new(FormShape::Form(COLOR)),
                value: Box::new(FormShape::U32),
            },
        },
    ];
    vault.install(&pack);
    let forms = vault.host().forms().clone();
    vault.host().forms().register_declaration(&pack);

    // 1. Walked unit input -> UTF-8 JSON "null", walked u64 output -> JSON 42 (never 52).
    let unit_args = forms.args(&ANSWER, "null", None).unwrap().unwrap();
    assert_eq!(unit_args, b"null");
    assert_eq!(
        forms.rpc_request_bytes(&ANSWER, Value::Null),
        Some(Ok(b"null".to_vec()))
    );
    let (answer_out, _) = done(
        vault.owner_frame(
            ANSWER,
            ActInput {
                args: unit_args,
                ..ActInput::default()
            },
            log_place(),
        ),
        &ANSWER,
    );
    assert_eq!(answer_out, b"42");
    assert_eq!(forms.output(&ANSWER, &answer_out), Some(json!(42)));
    assert_eq!(forms.model_output(&ANSWER, &answer_out), Some(json!(42)));
    assert_eq!(
        forms.rpc_result_value(&ANSWER, &answer_out),
        Some(json!(42))
    );

    // 2. Declared bare-OneOf-keyed map: plain keys pass end-to-end, bad keys fail, schema names keys.
    assert_eq!(
        forms.schema(&COUNTS).unwrap()["propertyNames"]["enum"],
        json!(["Red", "Blue"])
    );
    for bad in [r#"{"Green":1}"#, r#"{"\"Red\"":1}"#] {
        let err = forms.args(&TALLY, bad, None).unwrap().unwrap_err();
        assert_eq!((err.verb, err.form), (TALLY, COUNTS));
    }
    let tally_args = forms
        .args(&TALLY, r#"{"Red":1,"Blue":2}"#, None)
        .unwrap()
        .unwrap();
    let (tally_out, _) = done(
        vault.owner_frame(
            TALLY,
            ActInput {
                args: tally_args,
                ..ActInput::default()
            },
            log_place(),
        ),
        &TALLY,
    );
    assert_eq!(
        forms.output(&TALLY, &tally_out),
        Some(json!({"Red": 2, "Blue": 4}))
    );
    assert_eq!(
        forms.rpc_result_value(&TALLY, &tally_out),
        Some(json!({"Red": 2, "Blue": 4}))
    );
}
