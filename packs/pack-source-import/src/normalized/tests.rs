// PORTED FROM crates/oneiron/src/ingest/tests.rs @ fc850abbb26

use super::*;

#[test]
fn file_drop_transcript_preserves_non_timestamp_bracket_prefix() {
    let input =
        "[note] hello\n[1000] Chair: On schedule\n\n[tag] Alice: check\n[4000] Keeper: Yes.";
    let TranscriptParse::Turns(parsed) = parse_file_drop_transcript(input).unwrap() else {
        panic!("expected turns");
    };
    assert_eq!(
        (parsed.claimed_started_ms, parsed.claimed_ended_ms),
        (Some(1000), Some(4000))
    );
    let turns: Vec<_> = parsed
        .turns
        .iter()
        .map(|t| {
            (
                t.claimed_start_ms,
                t.speaker_label.as_deref(),
                t.text.as_str(),
            )
        })
        .collect();
    assert_eq!(
        turns,
        [
            (None, None, "[note] hello"),
            (Some(1000), Some("Chair"), "On schedule"),
            (None, Some("[tag] Alice"), "check"),
            (Some(4000), Some("Keeper"), "Yes."),
        ]
    );
    assert_eq!(
        parse_file_drop_transcript("Notes:\n").unwrap(),
        TranscriptParse::NoteFallback {
            text: "Notes:".into()
        }
    );
    assert!(matches!(
        parse_file_drop_transcript(" \n "),
        Err(IngestError::EmptyText { line: 1, .. })
    ));
}

#[test]
fn a_documents_segments_have_stable_ids() {
    let text = "# One\n\nSame words.\n\nSame words.";
    let first = docs_semantic_segments(text);
    assert_eq!(first, docs_semantic_segments(&format!("\u{feff}{}", text.replace('\n', "\r\n"))));
    assert_eq!(first.len(), 3);
    assert_eq!(first[1].block.split(':').nth(1), Some("0"));
    assert_eq!(first[2].block.split(':').nth(1), Some("1"));
    assert_eq!(first[1].block.split(':').next(), first[2].block.split(':').next());
    let long = "word ".repeat(DOCS_SEGMENT_MAX_BYTES / 4);
    let pieces = docs_semantic_segments(&long);
    assert!(pieces.len() > 1 && pieces.iter().all(|piece| piece.text.len() <= DOCS_SEGMENT_MAX_BYTES));
    assert_eq!(pieces.iter().map(|piece| piece.text.as_str()).collect::<String>(), long);
}

#[test]
fn a_documents_export_with_a_page_twice_is_refused() {
    let export = |project: &str| {
        format!(
            r#"{{"corpus_id": "c", "project_id": "{project}", "registry": {{}},
              "pages": [{{"page_id": "p", "path": "a.md", "text": "A"}}, {{"page_id": "p", "path": "b.md", "text": "B"}}]}}"#
        )
    };
    assert_eq!(
        DocsExportSource.normalize(&export(&"ab".repeat(16))),
        Err(IngestError::DuplicateId { source_id: DOCS_EXPORT_SOURCE_ID, kind: "page", id: "p".into() })
    );
    assert!(matches!(
        DocsExportSource.normalize(&export("not-an-id")),
        Err(IngestError::InvalidDocumentField { ref path, .. }) if path == "project_id"
    ));
}

#[test]
fn lean_declarations_keep_exact_names_and_source_ranges() {
    let source = r#"import Mathlib
namespace Foo.Bar
section Baz
section
/-- The real value. -/
@[simp]
private noncomputable def value₁ (α : ℝ) : ℝ := α

protected theorem ok (n : ℕ) : n ≤ n := by
  exact le_rfl
lemma same (α : Type) (x : α) : x = x := rfl
structure Pair where
  left : ℕ
  right : ℕ
inductive Choice where
  | yes | no
class Mark (α : Type) where
  test : α → Bool
scoped instance natMark : Mark ℕ := ⟨fun _ => true⟩
axiom β : ℝ
end
end Baz
abbrev Answer := ℕ
opaque result : Answer
class inductive Flag where
  | mk
end Foo.Bar
example : True := trivial
def isQuote (c : Char) : Bool := c == '"'
def f' := 1
def x'' := ['\"', '\\', '\'', '\n', '\x41', '\u03BB', 'λ']
theorem t : True := trivial
"#;
    let parts = cut_lean_module("library", "Foo/Bar.lean", source).unwrap();
    let expected = [
        ("def", "Foo.Bar.value₁", 5, 7),
        ("theorem", "Foo.Bar.ok", 9, 10),
        ("lemma", "Foo.Bar.same", 11, 11),
        ("structure", "Foo.Bar.Pair", 12, 14),
        ("inductive", "Foo.Bar.Choice", 15, 16),
        ("class", "Foo.Bar.Mark", 17, 18),
        ("instance", "Foo.Bar.natMark", 19, 19),
        ("axiom", "Foo.Bar.β", 20, 20),
        ("abbrev", "Foo.Bar.Answer", 23, 23),
        ("opaque", "Foo.Bar.result", 24, 24),
        ("class", "Foo.Bar.Flag", 25, 26),
        ("example", "example#1", 28, 28),
        ("def", "isQuote", 29, 29),
        ("def", "f'", 30, 30),
        ("def", "x''", 31, 31),
        ("theorem", "t", 32, 32),
    ];
    assert_eq!(parts.len(), expected.len());
    assert_eq!(parts[0].doc_comment.as_deref(), Some("The real value."));
    assert!(parts[1].doc_comment.is_none());
    let lines: Vec<_> = source.split_inclusive('\n').collect();
    for (part, (kind, name, first, last)) in parts.iter().zip(expected) {
        assert_eq!((part.kind, part.qualified_name.as_str()), (kind, name));
        assert_eq!((part.line_start, part.line_end), (first, last));
        let start = lines[..first - 1].concat().len();
        let end = lines[..last].concat().len() - 1;
        assert_eq!((part.byte_start, part.byte_end), (start, end));
        assert_eq!(part.source_slice, &source[start..end]);
        let bytes = &source.as_bytes()[start..end];
        assert_eq!(part.content_hash, core_pack_api::ContentHash::of(bytes));
    }
}

proptest::proptest! {
    #[test]
    fn lean_comments_and_quoted_text_cannot_end_or_split_a_declaration(
        payload in proptest::prelude::any::<String>()
    ) {
        let payload = payload.replace('\\', "\\\\").replace('"', "\\\"");
        let source = format!(r#"namespace A
-- def notHere
/- outer
/- theorem hidden -/
end A
lemma notHere : False
-/
@[test ["def", "]"]]
def text := "{payload}\" -- /-
theorem hidden
end A
def hidden := 1"
/- ignored
   -/ lemma real : True := trivial
end A"#);
        let parts = cut_lean_module("library", "A.lean", &source).unwrap();
        proptest::prop_assert_eq!(parts.len(), 2);
        proptest::prop_assert_eq!(&parts[0].qualified_name, "A.text");
        proptest::prop_assert!(parts[0].source_slice.ends_with("def hidden := 1\""));
        proptest::prop_assert_eq!(&parts[1].qualified_name, "A.real");
        proptest::prop_assert_eq!(&parts[1].source_slice, "lemma real : True := trivial");
    }
}

proptest::proptest! {
    #[test]
    fn lean_raw_strings_hide_commands_until_the_matching_delimiter(n in 2usize..=32) {
        let hashes = "#".repeat(n);
        let short = "#".repeat(n - 1);
        let raw = format!("def raw := r{hashes}\"a \"{short}\nend A\ndef hidden := 0\n\"{hashes}");
        let source = format!(r##"namespace A
def slash := r"\"
def quote := r#"a " b"#
{raw}
def plain := "abc"
theorem t : True := trivial
end A
def outside := r#"unfinished "
def stillHidden := 1"##);
        let parts = cut_lean_module("math", "Raw.lean", &source).unwrap();
        let names: Vec<_> = parts.iter().map(|p| p.qualified_name.as_str()).collect();
        proptest::prop_assert_eq!(
            names,
            ["A.slash", "A.quote", "A.raw", "A.plain", "A.t", "outside"]
        );
        proptest::prop_assert_eq!(&parts[0].source_slice, r#"def slash := r"\""#);
        proptest::prop_assert_eq!(&parts[1].source_slice, r##"def quote := r#"a " b"#"##);
        proptest::prop_assert_eq!(&parts[2].source_slice, &raw);
        proptest::prop_assert_eq!((parts[2].line_start, parts[2].line_end), (4, 7));
        proptest::prop_assert_eq!(parts[5].byte_end, source.len());
    }
}

#[test]
fn lean_inline_scopes_start_a_new_declaration_at_the_command() {
    let previous = "def before := 0";
    for (command, name) in [
        ("open Foo in theorem t : True := trivial", "t"),
        ("set_option pp.all true in def f := 1", "f"),
        ("variable (n : Nat) in theorem u : True := trivial", "u"),
        ("attribute [simp] before in def g := 2", "g"),
        ("universe u in def U := Type u", "U"),
        ("universes u v in def V := Type v", "V"),
        ("include h in theorem th : True := h", "th"),
        ("omit h in @[simp] theorem ok : True := trivial", "ok"),
        (r#"local notation "num" => 1 in def x := num"#, "x"),
        (r#"scoped notation "num" => 2 in def y := num"#, "y"),
    ] {
        let source = format!("{previous}\n{command}");
        let parts = cut_lean_module("math", "Scoped.lean", &source).unwrap();
        assert_eq!(parts.len(), 2, "{command}");
        assert_eq!(parts[0].source_slice, previous);
        assert_eq!(parts[1].qualified_name, name);
        assert_eq!(parts[1].source_slice, command);
        assert_eq!(parts[1].byte_start, previous.len() + 1);
    }
}

#[test]
fn lean_changing_a_following_command_preserves_the_theorem_span_and_id() {
    let theorem = "theorem a : True := trivial";
    let original = cut_lean_module("math", "Commands.lean", theorem).unwrap();
    assert_eq!(original.len(), 1);
    assert_eq!(original[0].source_slice, theorem);
    for command in [
        r#"prefix:max "√" => f"#,
        r#"postfix:max "!" => f"#,
        "macro_rules | `($x) => pure x",
        r#"elab "foo" : term => pure e"#,
        "elab_rules : term | `(foo) => pure e",
        "alias b := a",
        "initialize n : Nat ← pure 1",
        "builtin_initialize m : Nat ← pure 2",
        "declare_syntax_cat foo",
        "local attribute [simp] a",
        r#"scoped notation "one" => 1"#,
        "unif_hint (x : Nat) where x =?= x",
        "gen_injective_theorems Foo",
    ] {
        let source = format!("{theorem}\n{command}");
        let parts = cut_lean_module("math", "Commands.lean", &source).unwrap();
        assert_eq!(parts, original, "{command}");
    }
}

#[test]
fn lean_mutual_blocks_do_not_close_the_enclosing_namespace() {
    let source = r#"namespace A
namespace B
mutual
  partial def even (n : Nat) := odd n
  partial def odd (n : Nat) := even n
end
mutual
  inductive Tree where
    | node : Forest → Tree
  inductive Forest where
    | leaf : Tree → Forest
end
unsafe def next := 3
end A.B
def outside := 4"#;
    let parts = cut_lean_module("math", "Mutual.lean", source).unwrap();
    let names: Vec<_> = parts.iter().map(|p| p.qualified_name.as_str()).collect();
    assert_eq!(
        names,
        [
            "A.B.even",
            "A.B.odd",
            "A.B.Tree",
            "A.B.Forest",
            "A.B.next",
            "outside"
        ]
    );
    assert_eq!(parts[1].source_slice, "partial def odd (n : Nat) := even n");
}

#[test]
fn lean_anonymous_instance_ordinals_are_local_to_a_module_and_namespace() {
    let source = r#"namespace A
local instance : Inhabited Nat := ⟨0⟩
instance (priority := low) named : Inhabited Nat := ⟨1⟩
end A
namespace B
instance (priority := high) : Inhabited Nat := ⟨2⟩
end B
namespace A
instance {α : Type} : Inhabited (Option α) := ⟨none⟩
end A"#;
    for path in ["One.lean", "Two.lean"] {
        let parts = cut_lean_module("math", path, source).unwrap();
        let names: Vec<_> = parts.iter().map(|p| p.qualified_name.as_str()).collect();
        assert_eq!(
            names,
            ["A.instance#1", "A.named", "B.instance#1", "A.instance#2"]
        );
    }
}

#[test]
fn lean_tree_order_and_declaration_ids_depend_on_their_own_inputs() {
    let mut files = [
        ("Z.lean".into(), "axiom x : Nat".into()),
        ("Blank.lean".into(), String::new()),
        ("Comment.lean".into(), "-- theorem\n/- def -/".into()),
        ("README.md".into(), "def notLean := 1".into()),
        ("A.lean".into(), "def α := 3\r\ndef b := 2\r\n".into()),
    ];
    let project = "ab".repeat(16);
    let normalize =
        |files: &[(String, String)]| normalize_lean_corpus_tree("math", &project, files).unwrap();
    let original = normalize(&files);
    files.reverse();
    assert_eq!(original, normalize(&files));
    assert_eq!(original.total_modules, 2);
    assert_eq!(original.total_declarations, 3);
    assert_eq!(original.skipped_files, 3);
    let docs = &original.documents;
    assert_eq!(docs[0].module_path, "A.lean");
    assert_eq!(docs[0].project_id, project);
    assert_eq!(docs[0].text, files[0].1);
    let mut framed = Vec::new();
    for field in ["lean-decl:v1", "math", "A.lean", "α", "def α := 3"] {
        framed.extend_from_slice(&(field.len() as u64).to_be_bytes());
        framed.extend_from_slice(field.as_bytes());
    }
    let id = &docs[0].segments[0].decl_id;
    assert_eq!(id, &proofs_host::kit::sha256(&framed));
    files[0].1 = "def α := 5\r\ndef b := 2\r\n".into();
    let changed = normalize(&files).documents;
    assert_ne!(id, &changed[0].segments[0].decl_id);
    assert_eq!(docs[0].segments[1].decl_id, changed[0].segments[1].decl_id);
    assert_eq!(docs[1], changed[1]);

    let id = docs[0].segments[1].decl_id.clone();
    let normalized = NormalizedIngestBatch::from(original);
    assert_eq!(normalized.records.len(), 3);
    assert_eq!(normalized.records[1].source_record_id, id);
    assert_eq!(normalized.records[1].text, "def b := 2");
    assert_eq!(normalized.records[1].thread_id.as_deref(), Some("A.lean"));
    assert_eq!(normalized.entities.len(), 5);
    assert!(normalized.claims.is_empty());
}

#[test]
fn lean_tree_refuses_invalid_identity_even_without_declarations() {
    let project = "ab".repeat(16);
    for (corpus, id, field) in [
        (" ", project.as_str(), "corpus_id"),
        ("math", "", "project_id"),
        ("math", "not-hex", "project_id"),
    ] {
        assert!(matches!(
            normalize_lean_corpus_tree(corpus, id, &[]),
            Err(IngestError::InvalidDocumentField { path, .. }) if path == field
        ));
    }
    let file: (String, String) = ("A.lean".into(), "def x := 0".into());
    assert!(matches!(
        normalize_lean_corpus_tree("math", &project, &[file.clone(), file]),
        Err(IngestError::DuplicateId { .. })
    ));
}
