//! A pack delivered as a declaration and a file, with no linked Rust body.

use super::GUEST_TRAPPED;
use core_base::register::Name;
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::powers;
use core_pack_api::runner::{GuestStep, IMPORT_NOT_NAMED};
use core_pack_api::{ActInput, BodyForm, ContentHash, Declaration, VerbDecl, Version};
use core_vault::log::log_place;
use proofs_host::{Build, Vault, done, large_files::filing, refused};

const READ: Name = Name::new("example.inspect");

fn install_sandboxed(build: Build, pinned: &str, stored: &str) -> Vault {
    let (files, body) = filing();
    let mut vault = Vault::open(build.with_pack(files.clone(), body));
    vault.install(&files);
    vault.file("example.ts", stored.as_bytes(), log_place());
    let mut pack = Declaration::new(Name::new("example"), Version::new(1, 0, 0));
    pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(pinned.as_bytes()),
    };
    pack.verbs.push(VerbDecl::read(
        READ,
        Name::new("example.input"),
        Name::new("example.output"),
    ));
    pack.grant_asked.powers.insert(powers::READ);
    vault.install(&pack);
    vault
}

fn invoke(build: Build, pinned: &str, stored: &str) -> CallAnswer {
    let mut vault = install_sandboxed(build, pinned, stored);
    let frame = ActInput {
        args: br#"{"n":21}"#.to_vec(),
        ..ActInput::default()
    };
    vault.owner_frame(READ, frame, log_place())
}

fn javascript() -> Build {
    Build::default().with_javascript(core_machine::CODE_GUEST_BUDGET_DEFAULT as u64)
}

#[test]
fn a_pinned_typescript_verb_reads_the_vault_through_its_grant() {
    let source = r#"
        interface Listed { name: string; owner: string }
        const rows = await oneiron.call<Listed[]>("pack.list_verbs", null);
        const own = rows.find(row => row.name === verb);
        const { n }: { n: number } = JSON.parse(input);
        finish({ owner: own?.owner, answer: n * 2 });
    "#;
    let (output, _) = done(invoke(javascript(), source, source), &READ);
    let answer: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(answer["owner"], "example");
    assert_eq!(answer["answer"], 42);
}

#[test]
fn another_source_under_the_same_file_name_cannot_supply_a_missing_pin() {
    let answer = invoke(javascript(), "finish('pinned')", "finish('substituted')");
    assert_eq!(refused(answer).word, core_pack::words::FILE_BYTES_MISSING);
}

#[test]
fn a_pack_cannot_borrow_the_owners_ungranted_import() {
    let source = r#"try { await oneiron.call("filing.read", "example.ts"); } catch {} finish(1);"#;
    assert_eq!(
        refused(invoke(javascript(), source, source)).word,
        IMPORT_NOT_NAMED
    );
}

#[test]
fn malformed_source_is_a_refused_call() {
    let source = "const broken: number = ;";
    assert_eq!(
        refused(invoke(javascript(), source, source)).word,
        GUEST_TRAPPED
    );
}

#[test]
fn without_a_runner_an_installed_verb_is_not_here() {
    let source = "finish(1)";
    let answer = invoke(Build::default(), source, source);
    assert_eq!(refused(answer).word, core_gate::words::NOT_AVAILABLE_HERE);
}

#[test]
fn the_js_fence_also_accepts_a_typed_snippet() {
    let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
    let fence = proofs_host::javascript::fence(fuel);
    let source = b"const length: number = input.length; finish(length);";
    let mut guest = fence.load(source, b"hello", &mut fuel).unwrap();
    assert!(matches!(guest.step(None, &mut fuel), GuestStep::Done { output } if output == b"5"));
}

#[test]
fn sandboxed_ts_pack_verb_with_top_level_return_runs() {
    let source = r#"
        interface Args { n?: number }
        interface Listed { name: string; owner: string }
        const parsed: Args = JSON.parse(input);
        if (parsed.n === undefined) {
            finish({ early: true });
            return;
        }
        const rows = await oneiron.call<Listed[]>("pack.list_verbs", null);
        const own = rows.find(row => row.name === verb);
        finish({ early: false, owner: own?.owner, answer: parsed.n * 2 });
    "#;
    let mut vault = install_sandboxed(javascript(), source, source);

    let early_frame = ActInput {
        args: br#"{}"#.to_vec(),
        ..ActInput::default()
    };
    let (early_out, _) = done(vault.owner_frame(READ, early_frame, log_place()), &READ);
    let early_answer: serde_json::Value = serde_json::from_slice(&early_out).unwrap();
    assert_eq!(early_answer["early"], true);

    let fallthrough_frame = ActInput {
        args: br#"{"n":21}"#.to_vec(),
        ..ActInput::default()
    };
    let (fallthrough_out, _) = done(
        vault.owner_frame(READ, fallthrough_frame, log_place()),
        &READ,
    );
    let fallthrough_answer: serde_json::Value = serde_json::from_slice(&fallthrough_out).unwrap();
    assert_eq!(fallthrough_answer["early"], false);
    assert_eq!(fallthrough_answer["owner"], "example");
    assert_eq!(fallthrough_answer["answer"], 42);
}
