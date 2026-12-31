//! The host's own type checker, run in its fence: faults at the program's own lines, and a bounded number of them.
use core_gate::core_body::part_a::pack::LIST_VERBS;
use core_gate::types::LocalPort;
use host_node::forms::Forms;
use host_node::typecheck::{CodeModeChecker, DEFAULT_TSRS_REL_PATH, default_tsrs_path};
use pack_code_mode::caller_surface::{build_caller_surface, decode_list_verbs};
use pack_code_mode::checker::CHECK;
use pack_code_mode::forms::{self, CheckerRequest, TypeDiagnostics, TypecheckStatus};
use proofs_host::{Build, Vault, done, log_place};
use std::sync::Arc;

#[test]
fn live_checker_preserves_program_coordinates_and_bounds_its_own_reply() {
    let checker = if default_tsrs_path().is_file() {
        CodeModeChecker::native()
    } else {
        // A scratch home has no tools; they lie beside Cargo's.
        let cargo = std::path::PathBuf::from(std::env::var_os("CARGO_HOME").unwrap());
        CodeModeChecker::with_binary(cargo.parent().unwrap().join(DEFAULT_TSRS_REL_PATH))
    };
    let check = |code: &str| {
        let request = CheckerRequest {
            declarations_dts: "declare const input: string;".into(),
            program_ts: code.into(),
        };
        let answer: TypeDiagnostics =
            forms::read(&checker.call(&CHECK, &forms::encode(&request)).unwrap()).unwrap();
        assert_eq!(answer.status, TypecheckStatus::Checked);
        let at = answer
            .diagnostics
            .first()
            .map(|fault| (fault.line, fault.column, fault.code.clone()));
        (at, answer.diagnostics.len(), answer.truncated)
    };
    assert_eq!(check("const answer: string = input;"), (None, 0, 0));
    assert_eq!(
        check("\nconst answer: number = input;"),
        (Some((2, 7, "TS2322".into())), 1, 0)
    );
    let many: String = (0..67)
        .map(|n| format!("const v{n}: number = input;\n"))
        .collect();
    let (_, shown, left) = check(&many);
    assert_eq!((shown, left), (64, 3));
}

/// The verbs that the door lists, declared as the pack declares them to a caller, and typed by their forms: a program
/// that awaits at its top and finishes is clean, and a wrong field is told once, where it stands. A checker without the
/// forms tells nothing of it.
#[test]
fn cm4_real_ts_types_live_checker_accepts_top_level_await_and_finish_and_flags_bad_verb_field() {
    let notes = pack_notes::declaration();
    let mut vault = Vault::open(Build::default().with_pack(notes.clone(), pack_notes::body()));
    vault.install(&notes);
    let listed = vault.owner_answer(LIST_VERBS, &(), log_place());
    let mut verbs = decode_list_verbs(&done(listed, &LIST_VERBS).0).unwrap();
    verbs.retain(|verb| verb.owner == pack_notes::PACK);
    let declarations_dts = build_caller_surface(&verbs).unwrap().declarations_dts;

    let checker = || {
        let mut path = default_tsrs_path();
        if !path.is_file() {
            // A scratch home has no tools; they lie beside Cargo's.
            let cargo = std::path::PathBuf::from(std::env::var_os("CARGO_HOME").unwrap());
            path = cargo.parent().unwrap().join(DEFAULT_TSRS_REL_PATH);
        }
        CodeModeChecker::with_binary(path)
    };
    let told = |checker: &CodeModeChecker, program: &str| {
        let request = CheckerRequest {
            declarations_dts: declarations_dts.clone(),
            program_ts: program.into(),
        };
        let answer = checker.call(&CHECK, &forms::encode(&request)).unwrap();
        let answer: TypeDiagnostics = forms::read(&answer).unwrap();
        assert_eq!(answer.status, TypecheckStatus::Checked);
        let faults = answer.diagnostics.iter();
        let faults = faults.map(|at| format!("{}:{} {}", at.line, at.column, at.code));
        faults.collect::<Vec<_>>().join("\n")
    };
    let forms_of = verbs
        .into_iter()
        .map(|verb| (verb.name, verb.input, verb.output));
    let typed = Arc::new(Forms::walked(&[pack_notes::forms]));
    let typed = checker().with_forms(typed, forms_of.collect());
    let clean = r#"const found = await notes.find({ words: "plan", kind: null, count: 1 });
const { note, excerpt } = found[0];
const { lines } = await notes.pad.line({ pad: note.note, text: excerpt, mark: "Keep", pin: false });
finish({ lines, titles: found.map(({ note }) => note.title) });"#;
    assert_eq!(told(&typed, clean), "");
    let wrong = r#"await notes.find({ query: "x" });"#;
    assert_eq!(told(&typed, wrong), "1:20 TS2353");
    assert_eq!(told(&checker(), wrong), "");
    let below = r#"await notes.pad.line({ pad: "p", text: "t", mark: "Kept", pin: false });"#;
    assert_eq!(told(&typed, below), "1:45 TS2322");
}

/// The forms that the program hands its checker type the verbs of a pack it links: a whole call is clean, and a field
/// that the verb's form lacks is told where it stands.
#[test]
fn seam_checker_forms_program_helper_types_linked_verbs_and_catches_bad_field() {
    let linked = host_home::linked::linked();
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Arc::new(Forms::of(&core, &linked.compiled, &linked.forms));
    let verb_forms = host_node::program::verb_forms_for(&linked.compiled);
    let mut named = verb_forms.iter().map(|(verb, ..)| verb.as_str());
    assert!(named.any(|verb| verb == "setting.read"));
    let mut path = default_tsrs_path();
    if !path.is_file() {
        // A scratch home has no tools; they lie beside Cargo's.
        let cargo = std::path::PathBuf::from(std::env::var_os("CARGO_HOME").unwrap());
        path = cargo.parent().unwrap().join(DEFAULT_TSRS_REL_PATH);
    }
    let checker = CodeModeChecker::with_binary(path).with_forms(forms, verb_forms);

    let mut packs = linked.compiled.iter();
    let notes = packs.find(|pack| pack.name == pack_notes::PACK).unwrap();
    let mut vault = Vault::open(Build::default().with_pack(notes.clone(), pack_notes::body()));
    vault.install(notes);
    let listed = vault.owner_answer(LIST_VERBS, &(), log_place());
    let mut verbs = decode_list_verbs(&done(listed, &LIST_VERBS).0).unwrap();
    verbs.retain(|verb| verb.owner == pack_notes::PACK);
    let declarations_dts = build_caller_surface(&verbs).unwrap().declarations_dts;
    let told = |program: &str| {
        let request = CheckerRequest {
            declarations_dts: declarations_dts.clone(),
            program_ts: program.into(),
        };
        let answer = checker.call(&CHECK, &forms::encode(&request)).unwrap();
        let answer: TypeDiagnostics = forms::read(&answer).unwrap();
        assert_eq!(answer.status, TypecheckStatus::Checked);
        let faults = answer.diagnostics.iter();
        let faults = faults.map(|at| format!("{}:{} {}", at.line, at.column, at.code));
        faults.collect::<Vec<_>>().join("\n")
    };
    let clean = r#"const found = await notes.find({ words: "plan", kind: null, count: 1 });
finish(found);"#;
    assert_eq!(told(clean), "");
    assert_eq!(told(r#"await notes.find({ query: "x" });"#), "1:20 TS2353");
}
