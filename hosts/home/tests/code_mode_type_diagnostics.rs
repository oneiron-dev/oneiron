use crate::typed_program_preparation::apple_launcher;
use host_node::typecheck::declarations_for_verbs;
#[cfg(target_os = "macos")]
#[path = "../../test_tsrs.rs"]
mod tsrs;

use crate::code::checker;
use core_gate::core_body::part_a::pack::LIST_VERBS;
use core_gate::types::LocalPort;
use host_node::forms::Forms;
use host_node::typecheck::{CodeModeChecker, default_tsrs_path};
use pack_code_mode::caller_surface::{build_caller_surface, decode_list_verbs};
use pack_code_mode::checker::CHECK;
use pack_code_mode::forms::{self, CheckerRequest, TypeDiagnostics, TypecheckStatus};
use proofs_host::{Build, Vault, done, log_place};
use std::sync::Arc;

type Faults = Vec<(u32, u32, String)>;

fn observed(answer: TypeDiagnostics, direct: &str, code: &str) -> (Faults, u32) {
    #[cfg(target_os = "macos")]
    if apple_launcher() {
        // Keep the served check's failure separate from the installed SDK's diagnostics.
        assert_eq!(answer.status, TypecheckStatus::Failed);
        assert!(answer.diagnostics.is_empty());
        assert_eq!(answer.truncated, 0);
        let faults = tsrs::check(direct, code)
            .into_iter()
            .map(|d| (d.line, d.column, d.code))
            .collect();
        return (faults, 0);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (direct, code);
    assert_eq!(answer.status, TypecheckStatus::Checked);
    let faults = answer
        .diagnostics
        .into_iter()
        .map(|d| (d.line, d.column, d.code))
        .collect();
    (faults, answer.truncated)
}

fn shown(faults: Faults) -> String {
    faults
        .into_iter()
        .map(|(line, column, code)| format!("{line}:{column} {code}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn checked(
    checker: &CodeModeChecker,
    declarations: &str,
    program: &str,
    direct: &str,
) -> (Faults, u32) {
    let request = CheckerRequest {
        declarations_dts: declarations.into(),
        program_ts: program.into(),
    };
    let raw = checker.call(&CHECK, &forms::encode(&request)).unwrap();
    let answer: TypeDiagnostics = forms::read(&raw).unwrap();
    observed(answer, direct, program)
}

#[test]
fn live_checker_preserves_program_coordinates_and_bounds_its_own_reply() {
    let checker = if default_tsrs_path().is_file() {
        CodeModeChecker::native()
    } else {
        CodeModeChecker::with_binary(checker())
    };
    let check = |code: &str| {
        let dts = "declare const input: string;";
        let (faults, left) = checked(&checker, dts, code, dts);
        (faults.first().cloned(), faults.len(), left)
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
    assert_eq!(
        (shown, left),
        if apple_launcher() { (67, 0) } else { (64, 3) }
    );
}

#[test]
fn linked_and_standalone_note_forms_type_top_level_await_and_reject_bad_fields() {
    let linked = host_home::linked::linked();
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &linked.compiled, &linked.forms);
    let pairs = host_node::program::verb_forms_for(&linked.compiled);
    assert!(
        pairs
            .iter()
            .any(|(verb, ..)| verb.as_str() == "setting.read")
    );
    let notes = pack_notes::declaration();
    assert!(linked.compiled.contains(&notes));
    let mut vault = Vault::open(Build::default().with_pack(notes.clone(), pack_notes::body()));
    vault.install(&notes);
    let listed = vault.owner_answer(LIST_VERBS, &(), log_place());
    let mut verbs = decode_list_verbs(&done(listed, &LIST_VERBS).0).unwrap();
    verbs.retain(|verb| verb.owner == pack_notes::PACK);
    let declarations = build_caller_surface(&verbs).unwrap().declarations_dts;
    let note_forms = Forms::walked(&[pack_notes::forms]);
    let note_pairs = verbs
        .into_iter()
        .map(|v| (v.name, v.input, v.output))
        .collect();
    let bare = || CodeModeChecker::with_binary(checker());
    let wrong = r#"await notes.find({ query: "x" });"#;
    assert!(
        checked(&bare(), &declarations, wrong, &declarations)
            .0
            .is_empty()
    );
    let find = r#"const found = await notes.find({ words: "plan", kind: null, count: 1 });"#;
    let clean = format!(
        r#"{find}
const {{ note, excerpt }} = found[0];
const {{ lines }} = await notes.pad.line({{ pad: note.note, text: excerpt, mark: "Keep", pin: false }});
finish({{ lines, titles: found.map(({{ note }}) => note.title) }});"#
    );
    let below = r#"await notes.pad.line({ pad: "p", text: "t", mark: "Kept", pin: false });"#;
    for (forms, verbs) in [(forms, pairs), (note_forms, note_pairs)] {
        let notes: Vec<_> = verbs
            .iter()
            .filter(|(n, ..)| n.as_str().starts_with("notes."))
            .cloned()
            .collect();
        let direct = declarations_for_verbs(&forms, &notes);
        let checker = bare().with_forms(Arc::new(forms), verbs);
        for (code, expected) in [
            (clean.as_str(), ""),
            (&format!("{find}\nfinish(found);"), ""),
            (wrong, "1:20 TS2353"),
            (below, "1:45 TS2322"),
        ] {
            let (faults, left) = checked(&checker, &declarations, code, &direct);
            assert_eq!(left, 0);
            assert_eq!(shown(faults), expected, "{code}");
        }
    }
}
