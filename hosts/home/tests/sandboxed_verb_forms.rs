//! A live sandboxed verb at the JSON door and at the runner's import boundary.

use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::runner::IMPORT_NOT_NAMED;
use core_pack_api::{
    ActInput, BodyForm, ContentHash, Declaration, FieldDecl, FormDecl, FormShape, VerbDecl, Version,
};
use host_node::fenced_code::GUEST_TRAPPED;
use proofs_host::{Build, Vault, done, large_files::filing, log_place, refused};
use serde_json::json;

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
