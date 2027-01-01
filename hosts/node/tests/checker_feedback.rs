//! The native checker's word on a program, beside the run of its JavaScript.

#[path = "checker/diagnostics.rs"]
mod diagnostics;
use diagnostics::check;

use core_base::register::Name;
use core_pack_api::{FormWalker, RunnerStep};
use host_node::code_mode_guide;
use host_node::forms::Forms;
use host_node::program::fenced_runner;
use host_node::typecheck::*;
use pack_notes::forms::names;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::process::Command;
use std::time::Duration;

const FORMS: &str = concat!(
    "declare namespace notes { namespace note { ",
    "function find(input: unknown): Promise<unknown>; } }\n",
    "declare const input: string; declare function finish(value: unknown): void;"
);

fn feedback(checker: &FencedTsrs, mode: TypecheckMode, program: &str) -> TypecheckFeedback {
    let mut runner = fenced_runner().unwrap();
    let (feedback, step) = check_and_run_js(
        checker,
        mode,
        FORMS,
        program,
        "finish(input)",
        b"ran",
        runner.as_mut(),
    );
    assert_eq!(
        step,
        RunnerStep::Done {
            output: b"ran".to_vec()
        }
    );
    feedback
}

#[test]
fn native_checker_feedback() {
    let path = diagnostics::binary();
    if path != default_tsrs_path() {
        // Only the re-executed child may override the process-wide checker setting.
        let test = concat!(module_path!(), "::native_checker_feedback")
            .split_once("::")
            .unwrap()
            .1;
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", test]).env(TSRS_BIN_ENV, path);
        assert!(proofs_host::program::said(child.output().unwrap()).contains("1 passed"));
        return;
    }
    let native = FencedTsrs::default_native();
    let program = |kind: &str| {
        format!(
            "type Find = typeof notes.note.find;\nconst answer: {kind}= input;\nfinish(answer);"
        )
    };
    for (kind, told) in [
        ("string ", None),
        ("number ", Some((2, 7, "TS2322"))),
        ("", Some((2, 15, "TS1110"))),
    ] {
        let source = program(kind);
        let result = feedback(&native, TypecheckMode::Feedback, &source);
        let found = diagnostics::checked(FORMS, &source, result);
        assert_eq!(positions(&found), told.as_slice());
    }
    let off = feedback(&native, TypecheckMode::Off, &program("number "));
    assert!(off.status == CheckerStatus::Off && off.diagnostics.is_empty());
    let expired = FencedTsrs::with_binary(path, Duration::ZERO);
    assert_eq!(
        feedback(&expired, TypecheckMode::Feedback, "").status,
        CheckerStatus::TimedOut
    );
}

fn positions(diagnostics: &[TypeDiagnostic]) -> Vec<(u32, u32, &str)> {
    diagnostics
        .iter()
        .map(|d| (d.line, d.column, d.code.as_str()))
        .collect()
}

#[test]
fn cm4_real_ts_types_module_top_level_await_and_sdk_globals_produce_zero_diagnostics() {
    let verbs = "declare namespace notes { function find(input: unknown): Promise<unknown>; }\n";
    let own = [
        "declare const input: string;\n",
        "declare function help(asked?: string | { path?: string; search?: string }): Promise<string>;\n",
    ];
    let program = r#"const asked: string = input;
try {
    const about = [await help(), await help("notes.find"), await help({ search: "note" })];
    const found = await notes.find({ words: asked });
    finish({ about, found, at: oneiron.clock.now_unix_ms() });
} catch (e) {
    if (!(e instanceof Denied || e instanceof Held)) throw e;
    finish(`${e.name} ${e.word}: ${e.message}`);
}"#;
    for declarations in [verbs.to_owned(), own.concat() + verbs] {
        assert!(check(&declarations, program).is_empty());
    }
}

#[test]
fn cm4_real_ts_types_generated_forms_catch_wrong_field_and_pass_valid_call() {
    let forms = Forms::walked(&[pack_notes::forms]);
    let find = (pack_notes::verbs::FIND, names::FIND_ARGS, names::FOUND);
    let notes = declarations_for_verbs(&forms, &[find]);
    let guide = code_mode_guide::lines().join("\n");
    let (_, example) = guide.split_once("```js\n").unwrap();
    let (example, _) = example.split_once("\n```").unwrap();
    let whole = r#"const found = await notes.find({ words: "plan", kind: null, count: 1 });
finish(found);"#;
    for valid in [example, whole] {
        assert!(check(&notes, valid).is_empty());
    }
    let wrong = r#"
await notes.find({ query: "plan" });
const [first] = await notes.find({ words: "plan" });
finish(first.title);"#;
    assert_eq!(
        positions(&check(&notes, wrong)),
        [(2, 20, "TS2353"), (4, 14, "TS2339")]
    );
}

#[derive(Serialize, Deserialize)]
struct Shapes {
    words: Vec<Option<String>>,
    count: Option<u32>,
    picks: Vec<Pick>,
    by_name: BTreeMap<String, f64>,
    pair: (String, bool),
    #[serde(rename = "in-full")]
    whole: bool,
    inside: Vec<Shapes>,
}

#[derive(Serialize, Deserialize)]
enum Pick {
    Plain,
    Named(String),
    Pair(u8, bool),
    Shaped {
        deep: i32,
        inner: Option<Box<Shapes>>,
    },
}

#[test]
fn cm4_real_ts_types_take_what_serde_writes_and_tell_each_wrong_value() {
    let shapes = |inside| Shapes {
        words: vec![Some("a".into()), None],
        count: Some(1),
        picks: vec![
            Pick::Plain,
            Pick::Named("n".into()),
            Pick::Pair(1, true),
            Pick::Shaped {
                deep: -1,
                inner: None,
            },
        ],
        by_name: [("x".into(), 0.5)].into(),
        pair: ("p".into(), true),
        whole: true,
        inside,
    };
    let written = json!(shapes(vec![shapes(vec![])]));
    let mut short = written.clone();
    short.as_object_mut().unwrap().remove("count");
    let wrong = [
        ("/words/0", json!(1)),
        ("/count", json!("1")),
        ("/picks/0", json!("plain")),
        ("/picks/1", json!({ "Name": "n" })),
        ("/picks/2/Pair/1", json!(1)),
        ("/picks/3/Shaped", json!({})),
        ("/by_name/x", json!("0.5")),
        ("/pair/1", json!("p")),
        ("/in-full", json!(null)),
    ];
    let mut program = format!("await test.shapes({written});\nawait test.shapes({short});\n");
    for (at, value) in &wrong {
        let mut bad = written.clone();
        *bad.pointer_mut(at).unwrap() = value.clone();
        program.push_str(&format!("await test.shapes({bad});\n"));
    }

    let form = Name::new("test.shapes");
    let mut forms = Forms::default();
    forms.form::<Shapes>(form.clone());
    let fields = &forms.type_schema(&form).unwrap()["properties"];
    let choices = &fields["picks"]["items"]["oneOf"];
    assert_eq!(choices[0], json!({"type":"string","enum":["Plain"]}));
    assert_eq!(
        choices[1],
        json!({"type":"object","properties":{"Named":{"type":"string"}},"required":["Named"]})
    );
    assert_eq!(
        choices[2]["properties"]["Pair"]["prefixItems"],
        json!([{"type":"integer","minimum":0},{"type":"boolean"}])
    );
    let record = &choices[3]["properties"]["Shaped"];
    assert_eq!(record["required"], json!(["deep"]));
    for recursive in [
        &fields["inside"]["items"],
        &record["properties"]["inner"]["anyOf"][0],
    ] {
        assert!(
            recursive["description"]
                .as_str()
                .unwrap()
                .contains("Shapes")
        );
    }
    assert!(ts_type_for_form(&forms, &form).contains("readonly inside: unknown[]"));
    let test = declarations_for_verbs(&forms, &[(form.clone(), form.clone(), form)]);
    let faults = check(&test, &program);
    let lines: Vec<_> = faults.iter().map(|d| d.line).collect();
    assert_eq!(
        lines,
        (3..3 + wrong.len() as u32).collect::<Vec<_>>(),
        "{faults:?}"
    );
}

// The declarations must quote reserved segments and reject invalid top-level names.
#[test]
fn cm4_real_ts_types_declare_every_core_verb_and_quote_reserved_segments() {
    let core = core_gate::tables::core_decl().unwrap();
    let key = Name::new("memory.row_key");
    let added = ["memory.search.re-read", "linux-scope.read"];
    let added = added.map(|verb| (Name::new(verb), key.clone(), key.clone()));
    let own = core.verbs.into_iter();
    let own = own.map(|verb| (verb.name, verb.input, verb.output));
    let verbs: Vec<_> = own.chain(added).collect();
    let program = r#"const asked = { words: "plan", tables: [], limit: 1, inside: ["sp1"] };
const [hit] = await memory.search(asked);
finish(hit.row.body.label);
await memory.delete(await memory.search["re-read"](hit.key));
await memory.delete("plan");"#;
    let declared = declarations_for_verbs(&Forms::walked(&[]), &verbs);
    assert_eq!(positions(&check(&declared, program)), [(5, 21, "TS2345")]);
}
