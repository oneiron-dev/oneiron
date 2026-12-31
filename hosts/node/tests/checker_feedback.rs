//! The native checker's word on a program, beside the run of its JavaScript.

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
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

/// The checker's feedback on `program`, whose JavaScript runs whatever the checker says.
fn feedback(checker: &FencedTsrs, mode: TypecheckMode, program: &str) -> TypecheckFeedback {
    let forms = "declare namespace notes { namespace note { function find(input: unknown): Promise<unknown>; } }
        declare const input: string; declare function finish(value: unknown): void;";
    let mut runner = fenced_runner().unwrap();
    let (feedback, step) = check_and_run_js(
        checker,
        mode,
        forms,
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

/// A mismatch and a fault of syntax are told at their line and column; a checker that is off or out of time tells nothing.
#[test]
fn native_checker_feedback() {
    let path = default_tsrs_path();
    if !path.is_file() && std::env::var_os(TSRS_BIN_ENV).is_none() {
        // The offline build box gives cargo a scratch HOME; its tools lie beside its .cargo. The variable is the whole
        // process's, so a child of this program is given it.
        let cargo = PathBuf::from(std::env::var_os("CARGO_HOME").unwrap());
        let test = concat!(module_path!(), "::native_checker_feedback")
            .split_once("::")
            .unwrap()
            .1;
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", test]).env(
            TSRS_BIN_ENV,
            cargo.parent().unwrap().join(DEFAULT_TSRS_REL_PATH),
        );
        assert!(child.status().unwrap().success());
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
        let checked = feedback(&native, TypecheckMode::Feedback, &program(kind));
        assert_eq!(checked.status, CheckerStatus::Checked);
        let first = checked
            .diagnostics
            .first()
            .map(|first| (first.line, first.column, first.code.as_str()));
        assert_eq!(first, told);
    }
    let off = feedback(&native, TypecheckMode::Off, &program("number "));
    assert!(off.status == CheckerStatus::Off && off.diagnostics.is_empty());
    let expired = FencedTsrs::with_binary(path, Duration::ZERO);
    assert_eq!(
        feedback(&expired, TypecheckMode::Feedback, "").status,
        CheckerStatus::TimedOut
    );
}

/// What the native checker tells of `program` beside `declarations`: the file, the place and the code of each fault, a
/// line to each.
fn faults(declarations: &str, program: &str) -> String {
    let mut path = default_tsrs_path();
    if !path.is_file() {
        // A scratch home has no tools; they lie beside Cargo's.
        let cargo = PathBuf::from(std::env::var_os("CARGO_HOME").unwrap());
        path = cargo.parent().unwrap().join(DEFAULT_TSRS_REL_PATH);
    }
    let checker = FencedTsrs::with_binary(path, Duration::from_secs(60));
    let checked = checker.check_typescript(TypecheckMode::Feedback, declarations, program);
    assert_eq!(checked.status, CheckerStatus::Checked);
    let faults = checked.diagnostics.iter();
    let faults = faults.map(|at| format!("{}({},{}): {}", at.file, at.line, at.column, at.code));
    faults.collect::<Vec<_>>().join("\n")
}

/// A program is the module that runs, with the SDK's globals in sight, also where its caller's surface declares some of
/// them itself.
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
        assert_eq!(faults(&declarations, program), "");
    }
}

/// The guide's own example and a whole call pass by the types of the verb's forms; a field that a form lacks is told
/// where it stands, in the call and in the answer.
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
        assert_eq!(faults(&notes, valid), "");
    }
    let wrong = r#"
await notes.find({ query: "plan" });
const [first] = await notes.find({ words: "plan" });
finish(first.title);"#;
    assert_eq!(
        faults(&notes, wrong),
        "program.ts(2,20): TS2353\nprogram.ts(4,14): TS2339"
    );
}

/// The shapes that the JSON of a form is made of, one inside itself among them.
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
    Shaped { deep: i32 },
}

/// The type of a form takes the JSON that serde writes of it, and that without a field it may leave out; each value of
/// another shape is told on its own line. A type inside itself is `unknown` there.
#[test]
fn cm4_real_ts_types_take_what_serde_writes_and_tell_each_wrong_value() {
    let shapes = |inside| Shapes {
        words: vec![Some("a".into()), None],
        count: Some(1),
        picks: vec![
            Pick::Plain,
            Pick::Named("n".into()),
            Pick::Pair(1, true),
            Pick::Shaped { deep: -1 },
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
    let wrong = wrong.map(|(at, value)| {
        let mut wrong = written.clone();
        *wrong.pointer_mut(at).unwrap() = value;
        wrong
    });
    let values = [vec![written, short], wrong.into()].concat();
    let calls = values
        .iter()
        .map(|value| format!("await test.shapes({value});\n"));
    let program: String = calls.collect();

    let form = Name::new("test.shapes");
    let mut forms = Forms::default();
    forms.form::<Shapes>(form.clone());
    assert!(ts_type_for_form(&forms, &form).contains("readonly inside: unknown[]"));
    let test = declarations_for_verbs(&forms, &[(form.clone(), form.clone(), form)]);
    let told = faults(&test, &program);
    let told = told.lines().map(|fault| fault.split(',').next().unwrap());
    let wrong = (3..=values.len()).map(|line| format!("program.ts({line}"));
    assert_eq!(told.collect::<Vec<_>>(), wrong.collect::<Vec<_>>());
}

/// Every verb of the core is declared by its forms, the reserved `memory.delete` too, and a verb below a verb by a
/// hyphenated name: a place is taken by its short reference, and a found row's body is read as its kind writes it. A
/// first segment that no program can bind is left out.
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
    assert_eq!(faults(&declared, program), "program.ts(5,21): TS2345");
}
