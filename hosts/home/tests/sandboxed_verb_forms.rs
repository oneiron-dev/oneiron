use crate::sandbox::{field, pack, record};
use core_pack_api::FormShape::{Form, Map, Nothing, OneOf, Text, U32, U64};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::forms::FormWalker;
use core_pack_api::runner::IMPORT_NOT_NAMED;
use core_pack_api::{ActInput, FormDecl, VerbDecl};
use host_node::fenced_code::GUEST_TRAPPED;
use proofs_host::{Build, Vault, done, large_files::filing, log_place, refused};
use serde_json::{Value, json};

const WALKED_U64: Name = Name::new("example.walked_u64");

fn guest(name: &str, source: &str) -> Vault {
    let (files, body) = filing();
    let build = Build::default()
        .with_pack(files.clone(), body)
        .with_javascript(2_000_000_000)
        .opening_with(|opening| opening.forms.push(|forms| forms.form::<u64>(WALKED_U64)));
    let mut vault = Vault::open(build);
    vault.install(&files);
    vault.file(name, source.as_bytes(), log_place());
    vault
}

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
    let mut vault = guest("example.ts", source);
    let mut pack = pack(
        Name::new("example"),
        source.as_bytes(),
        vec![VerbDecl::read(INSPECT, INPUT, OUTPUT)],
        vec![
            record(INPUT, vec![field("n", U32)]),
            record(OUTPUT, vec![field("word", Text), field("answer", U64)]),
        ],
    );
    pack.grant_asked.powers.insert(powers::READ);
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

    let mut vault = guest("walked_and_map.ts", source);
    let color = OneOf(vec![field("Red", Nothing), field("Blue", Nothing)]);
    let counts = Map {
        key: Box::new(Form(COLOR)),
        value: Box::new(U32),
    };
    let pack = pack(
        Name::new("example"),
        source.as_bytes(),
        vec![
            VerbDecl::read(ANSWER, WALKED_UNIT, WALKED_U64),
            VerbDecl::read(TALLY, COUNTS, COUNTS),
        ],
        vec![
            FormDecl {
                name: COLOR,
                shape: color,
            },
            FormDecl {
                name: COUNTS,
                shape: counts,
            },
        ],
    );
    vault.install(&pack);
    let forms = vault.host().forms().clone();
    forms.register_declaration(&pack);
    assert_eq!(
        forms.schema(&COUNTS).unwrap()["propertyNames"]["enum"],
        json!(["Red", "Blue"])
    );
    for bad in [r#"{"Green":1}"#, r#"{"\"Red\"":1}"#] {
        let err = forms.args(&TALLY, bad, None).unwrap().unwrap_err();
        assert_eq!((err.verb, err.form), (TALLY, COUNTS));
    }

    for (verb, input, want) in [
        (ANSWER, Value::Null, json!(42)),
        (TALLY, json!({"Red":1,"Blue":2}), json!({"Red":2,"Blue":4})),
    ] {
        let args = forms
            .args(&verb, &input.to_string(), None)
            .unwrap()
            .unwrap();
        assert_eq!(
            forms.rpc_request_bytes(&verb, input.clone()),
            Some(Ok(args.clone()))
        );
        if verb == ANSWER {
            assert_eq!(args, b"null");
        }
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        let (raw, _) = done(vault.owner_frame(verb.clone(), frame, log_place()), &verb);
        if verb == ANSWER {
            assert_eq!(raw, b"42");
        }
        assert_eq!(forms.output(&verb, &raw), Some(want.clone()));
        assert_eq!(forms.model_output(&verb, &raw), Some(want.clone()));
        assert_eq!(forms.rpc_result_value(&verb, &raw), Some(want));
    }
}
