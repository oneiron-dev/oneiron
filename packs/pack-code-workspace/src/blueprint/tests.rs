// The cases of crates/oneiron/src/checkout/env_blueprint/tests.rs @ fc850abbb26 that need no store.
use super::*;

/// A made-up secret and a stand-in detector that flags it, as the core's detector would flag a real one.
const SECRET: &str = "stand-in-secret-0001";

fn detect(_location: &str, value: &str) -> Option<String> {
    value.contains(SECRET).then(|| "stand-in detector: secret-shaped".to_owned())
}

fn validate(blueprint: &Blueprint) -> BlueprintResult<()> {
    validate_blueprint(blueprint, &detect)
}

fn step(id: &str, argv: &[&str]) -> Step {
    Step {
        id: StepId(id.to_owned()),
        argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: RepoRelativePath::root(),
        timeout_secs: 60,
        env: BTreeMap::new(),
    }
}

fn with_env(mut step: Step, key: &str, value: EnvValue) -> Step {
    step.env.insert(EnvKey(key.to_owned()), value);
    step
}

fn init(steps: Vec<Step>) -> Blueprint {
    Blueprint { init: steps, ..Blueprint::default() }
}

fn source(id: &str, inputs: Vec<KnowledgeInput>) -> KnowledgeSource {
    KnowledgeSource { id: id.to_owned(), inputs, corpus_hint: None }
}

fn knowledge(sources: Vec<KnowledgeSource>) -> Blueprint {
    Blueprint { knowledge: sources, ..Blueprint::default() }
}

fn docs() -> KnowledgeInput {
    KnowledgeInput::Path(RepoRelativePath::parse("docs/design.md").unwrap())
}

fn argv_verdict(argv: &[&str]) -> BlueprintResult<()> {
    let argv: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
    validate_argv("setup", &argv, &detect)
}

fn expect_secret_shaped(error: BlueprintError, expected_location: &str) {
    assert!(!format!("{error}").contains(SECRET), "no echo");
    match error {
        BlueprintError::SecretShapedBytes { location, reason } => {
            assert_eq!(location, expected_location);
            assert!(!location.contains(SECRET) && !reason.contains(SECRET));
        }
        other => panic!("expected SecretShapedBytes at {expected_location}, got {other:?}"),
    }
}

#[test]
fn a_full_blueprint_validates_and_round_trips_through_postcard() {
    let mut fetch = with_env(
        step("fetch", &["git", "fetch"]),
        "TOKEN",
        EnvValue::SecretName(SecretName::parse("ci-token").unwrap()),
    );
    fetch.cwd = RepoRelativePath::parse("src").unwrap();
    let mut docs_source =
        source("docs", vec![docs(), KnowledgeInput::Glob(RepoRelativeGlob::parse("**/*.md").unwrap())]);
    docs_source.corpus_hint = Some("design".to_owned());
    let blueprint = Blueprint {
        init: vec![with_env(step("setup", &["cargo", "fetch"]), "RUST_LOG", EnvValue::Literal("info".to_owned()))],
        maintenance: vec![fetch],
        knowledge: vec![docs_source],
    };
    assert_eq!(validate(&blueprint), Ok(()));
    let bytes = postcard::to_allocvec(&blueprint).unwrap();
    assert_eq!(postcard::from_bytes::<Blueprint>(&bytes).unwrap(), blueprint);
}

#[test]
fn hand_forged_knowledge_inputs_fail_containment_after_decode() {
    for forged in [
        KnowledgeInput::Path(RepoRelativePath("../etc/passwd".to_owned())),
        KnowledgeInput::Glob(RepoRelativeGlob("../**/*.md".to_owned())),
    ] {
        let bytes = postcard::to_allocvec(&knowledge(vec![source("docs", vec![forged])])).unwrap();
        let decoded: Blueprint = postcard::from_bytes(&bytes).expect("transparent texts decode unparsed");
        assert!(matches!(validate(&decoded), Err(BlueprintError::InvalidKnowledgeSource { .. })));
    }
}

#[test]
fn env_step_argv_rejects_shell_strings_and_command_string_interpreters() {
    assert!(matches!(argv_verdict(&[]), Err(BlueprintError::EmptyArgv { .. })));
    assert!(matches!(argv_verdict(&["  "]), Err(BlueprintError::InvalidArgv { .. })));
    assert!(matches!(argv_verdict(&["git", "sta\0tus"]), Err(BlueprintError::InvalidArgv { .. })));
    assert!(matches!(argv_verdict(&["cargo build && rm -rf /"]), Err(BlueprintError::ShellStringCommand { .. })));
    for smuggled in [
        vec!["/bin/sh", "-c", "echo hi"],
        vec!["bash", "-lc", "echo hi"],
        vec!["powershell", "-Command", "echo hi"],
        vec!["/usr/bin/env", "-i", "bash", "-c", "echo hi"],
        vec!["C:\\Windows\\System32\\cmd.exe", "/C", "dir"],
        vec!["env", "FOO=bar", "zsh", "-xc", "echo hi"],
        vec!["/usr/local/bin/pwsh", "-EncodedCommand", "ZQBjAGgAbwA="],
    ] {
        assert!(
            matches!(argv_verdict(&smuggled), Err(BlueprintError::ShellInterpreterCommand { .. })),
            "argv must reject {smuggled:?}"
        );
    }
    for allowed in [
        vec!["git", "status"],
        vec!["/usr/bin/make", "build"],
        vec!["python", "script.py", "a;b"],
        vec!["env", "FOO=bar", "git", "status"],
        vec!["bash", "scripts/setup.sh"],
        vec!["single-word;"],
    ] {
        assert_eq!(argv_verdict(&allowed), Ok(()), "{allowed:?}");
    }
}

#[test]
fn env_step_cwd_and_keys_are_grammar_checked_on_every_validation() {
    for cwd in ["/etc", "../outside"] {
        let mut bad = step("setup", &["git", "status"]);
        bad.cwd = RepoRelativePath(cwd.to_owned());
        assert!(matches!(validate(&init(vec![bad])), Err(BlueprintError::InvalidCwd { .. })), "{cwd:?}");
    }
    for bad_key in ["1BAD", "BAD-KEY", ""] {
        let bad = with_env(step("setup", &["git", "status"]), bad_key, EnvValue::Literal("value".to_owned()));
        assert!(
            matches!(validate(&init(vec![bad])), Err(BlueprintError::InvalidEnvKey { .. })),
            "env key must reject {bad_key:?}"
        );
    }
}

#[test]
fn detector_verdict_wins_over_contextual_cwd_and_env_key_errors() {
    let mut secret_cwd = step("setup", &["git", "status"]);
    secret_cwd.cwd = RepoRelativePath(format!("/{SECRET}"));
    expect_secret_shaped(validate(&init(vec![secret_cwd])).unwrap_err(), "step:setup:cwd");

    let secret_key =
        with_env(step("setup", &["git", "status"]), &format!("-{SECRET}"), EnvValue::Literal("v".to_owned()));
    expect_secret_shaped(validate(&init(vec![secret_key])).unwrap_err(), "step:setup:env_key[0]");
}

#[test]
fn detector_covers_literal_argv_and_corpus_hint_payloads() {
    let literal = with_env(step("setup", &["git", "status"]), "TOKEN", EnvValue::Literal(SECRET.to_owned()));
    expect_secret_shaped(validate(&init(vec![literal])).unwrap_err(), "step:setup:env:TOKEN");

    expect_secret_shaped(validate(&init(vec![step("setup", &["echo", SECRET])])).unwrap_err(), "step:setup:argv[1]");

    let mut hinted = source("docs", vec![docs()]);
    hinted.corpus_hint = Some(SECRET.to_owned());
    expect_secret_shaped(validate(&knowledge(vec![hinted])).unwrap_err(), "knowledge:docs:corpus_hint");
}

#[test]
fn detector_covers_step_ids_knowledge_ids_and_secret_names() {
    expect_secret_shaped(validate(&init(vec![step(SECRET, &["git", "status"])])).unwrap_err(), "step_id:init[0]");

    let maintenance = Blueprint {
        init: vec![step("setup", &["git", "status"])],
        maintenance: vec![step(SECRET, &["git", "fetch"])],
        knowledge: Vec::new(),
    };
    expect_secret_shaped(validate(&maintenance).unwrap_err(), "step_id:maintenance[0]");

    expect_secret_shaped(validate(&knowledge(vec![source(SECRET, vec![docs()])])).unwrap_err(), "knowledge_id:0");

    let named =
        with_env(step("setup", &["git", "status"]), "TOKEN", EnvValue::SecretName(SecretName(SECRET.to_owned())));
    expect_secret_shaped(validate(&init(vec![named])).unwrap_err(), "step:setup:secret_name:TOKEN");
}

#[test]
fn a_step_id_is_one_identity_over_both_stages_and_a_knowledge_id_is_unique() {
    let moved = Blueprint {
        init: vec![step("setup", &["git", "status"])],
        maintenance: vec![step("setup", &["git", "fetch"])],
        knowledge: Vec::new(),
    };
    assert_eq!(validate(&moved), Err(BlueprintError::DuplicateStepId { id: "setup".to_owned() }));
    let twice = knowledge(vec![source("docs", vec![docs()]), source("docs", vec![docs()])]);
    assert_eq!(validate(&twice), Err(BlueprintError::DuplicateKnowledgeSourceId { id: "docs".to_owned() }));
}

#[test]
fn a_knowledge_source_needs_an_input_and_a_hint_that_is_not_blank() {
    assert!(matches!(
        validate(&knowledge(vec![source("docs", vec![])])),
        Err(BlueprintError::InvalidKnowledgeSource { .. })
    ));
    let mut blank = source("docs", vec![docs()]);
    blank.corpus_hint = Some("  ".to_owned());
    assert!(matches!(validate(&knowledge(vec![blank])), Err(BlueprintError::InvalidKnowledgeSource { .. })));
}

#[test]
fn a_decoded_empty_secret_name_or_nul_literal_is_refused_without_echo() {
    let empty = with_env(step("setup", &["git"]), "TOKEN", EnvValue::SecretName(SecretName(String::new())));
    assert!(matches!(validate(&init(vec![empty])), Err(BlueprintError::EmptySecretName { .. })));
    let nul = with_env(step("setup", &["git"]), "TOKEN", EnvValue::Literal("a\0b".to_owned()));
    assert_eq!(
        validate(&init(vec![nul])),
        Err(BlueprintError::InvalidValue { kind: "env_value", reason: "must not contain a NUL byte" })
    );
}

#[test]
fn a_blueprint_over_a_ceiling_is_refused_and_the_refusal_names_the_ceiling() {
    let steps = (0..=STEPS_CEILING).map(|index| step(&format!("s{index}"), &["git"])).collect();
    assert_eq!(validate(&init(steps)), Err(BlueprintError::OverCeiling { what: "steps", ceiling: STEPS_CEILING }));
    let long = vec!["x"; ARGV_CEILING + 1];
    assert_eq!(
        validate(&init(vec![step("setup", &long)])),
        Err(BlueprintError::OverCeiling { what: "argv", ceiling: ARGV_CEILING })
    );
    let huge = "x".repeat(TEXT_BYTES_CEILING + 1);
    assert!(matches!(
        validate(&init(vec![step("setup", &["echo", &huge])])),
        Err(BlueprintError::OverCeiling { what: "text bytes", .. })
    ));
}

#[test]
fn run_plan_gives_the_steps_only_and_only_after_validation() {
    let mut blueprint = init(vec![step("setup", &["cargo", "fetch"])]);
    blueprint.maintenance = vec![step("refresh", &["git", "fetch"])];
    blueprint.knowledge = vec![source("docs", vec![docs()])];
    let plan = run_plan(&blueprint, &detect).unwrap();
    assert_eq!((plan.init, plan.maintenance), (blueprint.init.clone(), blueprint.maintenance.clone()));
    blueprint.init.push(step("bad", &["sh", "-c", "echo"]));
    assert!(matches!(run_plan(&blueprint, &detect), Err(BlueprintError::ShellInterpreterCommand { .. })));
}
