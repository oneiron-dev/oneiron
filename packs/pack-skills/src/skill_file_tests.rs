//! The rules of `skill_file.rs`, one named test or property each, as the old reader
//! (crates/oneiron/src/store/skill_package/folder.rs) held them. The old file carries no numbered fix comment.

use super::*;
use proptest::prelude::*;

/// A skill file with `name`, `description`, then `front` (lines ending in a newline), then a body.
fn read(front: &str) -> Result<SkillFile, SkillFileFault> {
    read_skill_file(&format!("---\nname: n\ndescription: d\n{front}---\nBody.\n"))
}

fn refused(front: &str) -> &'static str {
    read(front).expect_err(front).0
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn comment_and_blank_lines_are_skipped_and_an_indented_comment_is_not() {
    assert!(read("").is_ok(), "the file the comparisons stand against reads");
    assert_eq!(read("# a comment: with a colon\n\n   \n"), read(""));
    assert_eq!(refused("  # indented\n"), "invalid nested frontmatter field");
}

#[test]
fn invocation_hints_are_read_as_inert() {
    let hints = "homepage: https://example.org\nmodel: some-model\nargument-hint: [file] {x}\nuser-invocable: true\ndisable-model-invocation: false\n";
    assert!(read("").is_ok(), "the file the comparison stands against reads");
    assert_eq!(read(hints), read(""), "a hint changes no field: no need, no role, no call, no version");
    assert_eq!(refused("homepage: a\nhomepage: b\n"), "duplicate frontmatter field");
}

#[test]
fn a_nested_metadata_block_gives_its_version_and_its_requires() {
    let file = read(
        "metadata:\n  version: 2.1.0\n  author: someone\n  requires:\n    bins: git, curl\n    anyBins: [\"rg\"]\n    env: API_TOKEN\n    os: linux\n    config: x.y\n  homepage-url: x\nlicense: MIT\n",
    )
    .expect("the block reads");
    assert_eq!(file.version.as_deref(), Some("2.1.0"));
    assert_eq!(file.needs.bins, set(&["git", "curl", "rg"]), "any-of programs count as all of them");
    assert_eq!(file.needs.env, set(&["API_TOKEN"]));
    assert!(file.needs.mcp.is_empty() && file.needs.allowed_tools.is_empty(), "an OS filter and a config key add nothing");
}

#[test]
fn a_vendor_key_and_a_one_line_metadata_map_join_their_requires() {
    let nested = read("metadata:\n  openclaw: {\"requires\": {\"bins\": [\"jq\"], \"env\": [\"HOME_DIR\"]}, \"emoji\": \"x\"}\n").expect("a vendor map reads");
    assert_eq!((nested.needs.bins, nested.needs.env), (set(&["jq"]), set(&["HOME_DIR"])));
    let one_line = read("metadata: {\"version\": \"3\", \"openclaw\": {\"requires\": {\"mcp\": [\"files\"]}}, \"requires\": {\"bins\": [\"git\"]}}\n")
        .expect("a one-line map reads");
    assert_eq!((one_line.version.as_deref(), one_line.needs.bins, one_line.needs.mcp), (Some("3"), set(&["git"]), set(&["files"])));
    let deep = "metadata: {\"other\": {\"deeper\": {\"requires\": {\"bins\": [\"x\"]}}}}\n";
    assert!(read(deep).expect("two levels down is data").needs.bins.is_empty(), "only one vendor level is read");
}

#[test]
fn the_files_version_wins_over_metadata_and_with_neither_the_content_names_it() {
    assert_eq!(read("version: 1.0.0\nmetadata:\n  version: 9.9.9\n").unwrap().version.as_deref(), Some("1.0.0"));
    assert_eq!(read("metadata:\n  version: 9.9.9\nversion: 1.0.0\n").unwrap().version.as_deref(), Some("1.0.0"));
    assert_eq!(read("metadata: {\"version\": \"9.9.9\"}\n").unwrap().version.as_deref(), Some("9.9.9"));
    assert_eq!(read("metadata: {\"author\": \"a\"}\n").unwrap().version, None);
    assert_eq!(read(&format!("metadata:\n  version: {}\n", "v".repeat(129))).unwrap_err().0, "version is 1 to 128 bytes");
}

#[test]
fn a_metadata_block_refuses_in_the_old_words() {
    for (front, why) in [
        ("metadata: [1]\n", "metadata requires a JSON object"),
        ("metadata: {oops\n", "metadata requires a JSON object"),
        ("metadata: {\"version\": 3}\n", "metadata version must be a string"),
        ("metadata: {\"version\": \"\"}\n", "metadata version must be a string"),
        ("metadata: {\"requires\": [\"git\"]}\n", "metadata requires must be a map"),
        ("metadata: {\"v\": {\"requires\": 1}}\n", "metadata requires must be a map"),
        ("metadata: {\"requires\": {\"bins\": \"git\"}}\n", "requirements must be a string array"),
        ("metadata: {\"requires\": {\"bins\": [\"\"]}}\n", "requirements must be a string array"),
        ("metadata: {\"requires\": {\"bins\": [1]}}\n", "requirements must be a string array"),
        ("metadata: {\"requires\": {\"net\": [\"x\"]}}\n", "unknown requirement kind; normalize before import"),
        ("metadata:\n  openclaw: {oops}\n", "metadata map requires a JSON object"),
        ("metadata:\n  openclaw: {}\n  openclaw: {}\n", "unsupported metadata scalar"),
        ("metadata:\n  requires:\n  requires:\n", "unsupported metadata scalar"),
        ("metadata:\n  author: a\n  author: b\n", "unsupported metadata scalar"),
        ("metadata:\n  bad.key: a\n", "unsupported metadata scalar"),
        ("metadata:\n  tags: [a]\n", "unsupported metadata scalar"),
        ("metadata:\n  tags: |\n", "unsupported metadata scalar"),
        ("metadata:\n  empty:\n", "unsupported metadata scalar"),
        ("metadata:\n  version: *ref\n", "unsupported YAML scalar"),
        ("metadata:\n  requires:\n    bins\n", "invalid metadata requirement"),
        ("metadata:\n  requires:\n    net: x\n", "unknown requirement kind; normalize before import"),
        ("metadata:\n  requires:\n    bins:\n", "empty capability list"),
        ("metadata:\n  requires:\n      bins: x\n", "unsupported nested YAML frontmatter"),
        ("metadata:\n  no colon\n", "invalid nested frontmatter field"),
        ("metadata:\nlicense: MIT\n  author: a\n", "nested YAML requires call or metadata block"),
        ("metadata: {}\n  author: a\n", "nested YAML requires call or metadata block"),
    ] {
        assert_eq!(refused(front), why, "{front}");
    }
}

#[test]
fn a_requires_block_ends_at_the_first_line_that_is_not_four_spaces_in() {
    let file = read("metadata:\n  requires:\n    bins: git\n  author: a\nlicense: MIT\n").expect("the block reads");
    assert_eq!(file.needs.bins, set(&["git"]));
    assert_eq!(refused("metadata:\n  requires:\n    bins: git\nlicense: MIT\n    env: X\n"), "unsupported nested YAML frontmatter");
}

#[test]
fn a_nested_line_is_exactly_two_spaces_in() {
    for front in ["\tlicense: MIT\n", "   license: MIT\n", "metadata:\n \tauthor: a\n"] {
        assert_eq!(refused(front), "unsupported nested YAML frontmatter", "{front:?}");
    }
    assert_eq!(refused("license: MIT\n  author: a\n"), "nested YAML requires call or metadata block");
    assert_eq!(refused("no colon\n"), "invalid frontmatter field");
}

const CALLABLE: &str = "role: callable\ncall:\n  reference: run.js\n  arguments: {\"type\":\"object\"}\n  returns: {\"type\":\"number\"}\n";

#[test]
fn a_call_reads_three_nested_fields_or_one_json_flow_map() {
    let nested = read(CALLABLE).expect("nested").call.expect("a call");
    let flow = read("role: callable\ncall: {\"reference\": \"run.js\", \"arguments\": {\"type\":\"object\"}, \"returns\": {\"type\":\"number\"}}\n")
        .expect("a flow map")
        .call
        .expect("a call");
    assert_eq!(nested, flow);
    // A nested field is JSON, else its bare text: single quotes are text, not a quoting.
    let bare = read("role: callable\ncall:\n  reference: 'run.js'\n  arguments: object\n  returns: null\n").unwrap().call.unwrap();
    assert_eq!((bare.reference.as_str(), bare.arguments, bare.returns), ("'run.js'", JsonValue::from("object"), JsonValue::Null));
}

#[test]
fn a_call_refuses_in_the_old_words() {
    for (front, why) in [
        ("role: callable\ncall: [1]\n", "call must be a map"),
        ("role: callable\ncall: {oops\n", "call requires a JSON flow-map or three nested fields"),
        ("role: callable\ncall:\n  reference: a.js\n  reference: b.js\n", "call must have unique reference, arguments and returns fields"),
        ("role: callable\ncall:\n  runner: node\n", "call must have unique reference, arguments and returns fields"),
        ("role: callable\ncall:\n  arguments: # none\n", "invalid call field"),
        ("role: callable\ncall:\n  reference:\n", "invalid call field"),
        ("role: callable\ncall:\n  reference: 5\n  arguments: {}\n  returns: {}\n", "call requires reference, arguments and returns only"),
        ("role: callable\ncall:\n  reference: run.js\n  arguments: {}\n", "call requires reference, arguments and returns only"),
        ("role: callable\ncall: {\"reference\": \"r\", \"arguments\": 1, \"returns\": 2, \"runner\": 3}\n", "call requires reference, arguments and returns only"),
        ("role: callable\ncall: {\"reference\": \"r\", \"arguments\": 1, \"returns\": 2}\n  arguments: 1\n", "nested YAML requires call or metadata block"),
        ("call: {\"reference\": \"r\", \"arguments\": 1, \"returns\": 2}\n", "a callable names its call, and only a callable does"),
        ("role: callable\n", "a callable names its call, and only a callable does"),
    ] {
        assert_eq!(refused(front), why, "{front}");
    }
}

#[test]
fn a_need_named_twice_by_a_flat_list_is_refused_in_the_old_order() {
    assert_eq!(refused("requires-bins: git git\n"), "duplicate capability");
    assert_eq!(refused("allowed-tools: [\"read\", \"read\"]\n"), "duplicate capability");
    // A precondition block before the flat list: the list names it again.
    assert_eq!(refused("metadata: {\"requires\": {\"bins\": [\"git\"]}}\nrequires-bins: git\n"), "duplicate capability");
    // The flat list first: the block's need joins the set as it is.
    let file = read("requires-bins: git\nmetadata: {\"requires\": {\"bins\": [\"git\", \"jq\"], \"anyBins\": [\"jq\"]}}\n").expect("reads");
    assert_eq!(file.needs.bins, set(&["git", "jq"]));
    assert_eq!(read("requires-mcp: []\n").unwrap().needs.mcp, BTreeSet::new(), "an empty JSON array is no need");
}

#[test]
fn a_capability_list_is_a_json_array_or_a_delimited_list() {
    assert_eq!(capability_list("Bash(git add:*), Read\tWrite").unwrap(), ["Bash(git add:*)", "Read", "Write"]);
    assert_eq!(capability_list("'a b'").unwrap(), ["a", "b"]);
    assert_eq!(capability_list("[\"x y\"]").unwrap(), ["x y"]);
    assert_eq!(capability_list("[]").unwrap(), Vec::<String>::new());
    for (value, why) in [
        ("", "empty capability list"),
        ("\" , \"", "empty capability list"),
        ("a)", "unbalanced capability list"),
        ("(a", "unbalanced capability list"),
        ("[1]", "capabilities require a JSON string array"),
        ("'a", "unterminated single-quoted frontmatter scalar"),
    ] {
        assert_eq!(capability_list(value), Err(SkillFileFault(why)), "{value}");
    }
}

#[test]
fn a_scalar_is_bare_or_in_double_or_in_single_quotes() {
    assert_eq!(frontmatter_scalar("plain words: here").unwrap(), "plain words: here");
    assert_eq!(frontmatter_scalar("\"a\\nb\"").unwrap(), "a\nb");
    assert_eq!(frontmatter_scalar("'it''s'").unwrap(), "it's");
    for (value, why) in [
        ("'it's'", "single quote must be doubled in a quoted scalar"),
        ("'open", "unterminated single-quoted frontmatter scalar"),
        ("''", "empty frontmatter scalar"),
        ("\"open", "invalid quoted frontmatter scalar"),
        ("", "unsupported YAML scalar"),
        ("*alias", "unsupported YAML scalar"),
        ("a # comment", "unsupported YAML scalar"),
        ("[a]", "unsupported YAML scalar"),
    ] {
        assert_eq!(frontmatter_scalar(value), Err(SkillFileFault(why)), "{value}");
    }
}

#[test]
fn every_size_depth_and_count_the_file_chooses_has_a_ceiling_named_in_its_refusal() {
    assert_eq!(refused(&"#\n".repeat(FRONTMATTER_LINES_CEILING)), "SKILL.md frontmatter is past the ceiling of 4096 lines");
    let entries = |prefix: &str, count: usize| (0..count).map(|i| format!("{prefix}{i}")).collect::<Vec<_>>();
    assert_eq!(refused(&format!("requires-env: {}\n", entries("E", 1025).join(" "))), "a list of needs is past the ceiling of 1024 entries");
    assert!(read(&format!("requires-env: {}\n", entries("E", 1024).join(" "))).is_ok());
    // The ceiling holds for one kind across every place that names it.
    let block = JsonValue::from(entries("B", 600)).to_string();
    let across = format!("requires-bins: {}\nmetadata: {{\"requires\": {{\"bins\": {block}}}}}\n", entries("A", 600).join(","));
    assert_eq!(refused(&across), "a list of needs is past the ceiling of 1024 entries");
    let long = "x".repeat(NEED_MAX_BYTES + 1);
    assert_eq!(refused(&format!("requires-bins: {long}\n")), "a need is 1 to 512 bytes with no control character");
    assert_eq!(refused(&format!("metadata: {{\"requires\": {{\"env\": [\"{long}\"]}}}}\n")), "a need is 1 to 512 bytes with no control character");
    assert_eq!(refused("allowed-tools: [\"a\\u0007\"]\n"), "a need is 1 to 512 bytes with no control character");
    let deep = format!("metadata: {}1{}\n", "{\"a\":".repeat(200), "}".repeat(200));
    assert_eq!(refused(&deep), "a JSON value of the frontmatter nests past the ceiling of 128 levels");
    assert_eq!(read(&format!("metadata: {}1{}\n", "{\"a\":".repeat(100), "}".repeat(100))).map(|file| file.version), Ok(None));
    let big_front = format!("---\nname: n\ndescription: d\nlicense: {}\n---\nBody.\n", "x".repeat(64 * 1024));
    assert_eq!(read_skill_file(&big_front), Err(SkillFileFault("SKILL.md frontmatter is past 64 KiB")));
    let big_file = format!("---\nname: n\ndescription: d\n---\n{}", "x".repeat(FILE_MAX_BYTES));
    assert_eq!(read_skill_file(&big_file), Err(SkillFileFault("SKILL.md is past 1 MiB")));
}

#[test]
fn the_refusals_after_the_lines_come_in_the_old_order() {
    let text = |front: &str| format!("---\n{front}---\nBody.\n");
    // Role before call, call before version, version before name, name before description.
    let all = "role: other\ncall:\n  reference: r\nversion: *v\n";
    assert_eq!(read_skill_file(&text(all)), Err(SkillFileFault("role must be knowledge|workflow|callable")));
    let no_role = "call:\n  reference: r\nversion: *v\n";
    assert_eq!(read_skill_file(&text(no_role)), Err(SkillFileFault("call requires reference, arguments and returns only")));
    assert_eq!(read_skill_file(&text("version: *v\n")), Err(SkillFileFault("unsupported YAML scalar")));
    assert_eq!(read_skill_file(&text("license: MIT\n")), Err(SkillFileFault("missing required frontmatter scalar name")));
    assert_eq!(read_skill_file(&text("name: n\n")), Err(SkillFileFault("missing required frontmatter scalar description")));
    assert_eq!(read_skill_file("---\nname: n\ndescription: d\n---\n \n"), Err(SkillFileFault("SKILL.md has no instruction text below its frontmatter")));
}

fn token() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,11}"
}

proptest! {
    /// The same programs read the same whether a nested block, a vendor's map or a one-line map names them.
    #[test]
    fn metadata_requires_read_the_same_in_every_spelling(bins in prop::collection::btree_set(token(), 1..20)) {
        let list: Vec<_> = bins.iter().cloned().collect();
        let json = JsonValue::from(list.clone()).to_string();
        let nested = read(&format!("metadata:\n  requires:\n    bins: {}\n", list.join(", "))).unwrap();
        let vendor = read(&format!("metadata:\n  openclaw: {{\"requires\": {{\"anyBins\": {json}}}}}\n")).unwrap();
        let one_line = read(&format!("metadata: {{\"requires\": {{\"bins\": {json}}}}}\n")).unwrap();
        prop_assert_eq!(&nested.needs.bins, &bins);
        prop_assert_eq!(&vendor, &nested);
        prop_assert_eq!(&one_line, &nested);
    }

    /// Whatever a hint says, the file reads as it does without it: the hint steers nothing.
    #[test]
    fn an_invocation_hint_steers_nothing(
        key in prop::sample::select(vec!["homepage", "model", "argument-hint", "user-invocable", "disable-model-invocation"]),
        value in "[^\n\r]{0,80}",
    ) {
        prop_assert_eq!(read(&format!("{key}: {value}\n")), read(""));
    }

    /// Any frontmatter from outside is read or refused, never a panic.
    #[test]
    fn any_frontmatter_is_read_or_refused(front in "([ \t#:a-z{}\\[\\]\"',()-]{0,24}\n){0,12}") {
        let _ = read(&front);
    }
}
