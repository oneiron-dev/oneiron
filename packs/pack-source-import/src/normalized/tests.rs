// PORTED FROM crates/oneiron/src/ingest/tests.rs @ fc850abbb26
//! The meeting transcript's refusals, as the old ingest tests held them (through the registry there, through the
//! source itself here).

use super::*;

/// A dropped transcript becomes one session with turns, with its stated speakers and times; one with no turn in it
/// is a note; one with nothing in it is refused.
#[test]
fn a_dropped_transcript_is_turns_or_a_note() {
    let parsed = parse_file_drop_transcript("[1000] Chair: Shall we start?\n\n[4000] Keeper: Yes.\nno colon here\n").unwrap();
    let TranscriptParse::Turns(transcript) = parsed else { panic!("turns") };
    assert_eq!((transcript.claimed_started_ms, transcript.claimed_ended_ms), (Some(1000), Some(4000)));
    let speakers: Vec<_> = transcript.turns.iter().map(|turn| turn.speaker_label.as_deref()).collect();
    assert_eq!(speakers, [Some("Chair"), Some("Keeper"), None]);
    assert_eq!(
        parse_file_drop_transcript("Notes:\n").unwrap(),
        TranscriptParse::NoteFallback { text: "Notes:".into() }
    );
    assert!(matches!(parse_file_drop_transcript(" \n "), Err(IngestError::EmptyText { line: 1, .. })));
}

/// A set of documents lands with stable ids of its segments: the same unit names the same block on every import,
/// a repeated unit is told apart by its occurrence, and a unit past the bound is pieces that join back to it.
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

/// A page id held twice and a project id that is not an id are refused before anything lands.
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
fn file_drop_transcript_preserves_non_timestamp_bracket_prefix() {
    let input = "[note] hello\n[1000] Chair: On schedule\n[tag] Alice: check\n";
    let batch = FileDropTranscriptSource.normalize(input).expect("normalize");
    assert_eq!(batch.records.len(), 3);

    assert_eq!(batch.records[0].occurred_at, None);
    assert_eq!(batch.records[0].speaker, None);
    assert_eq!(batch.records[0].text, "[note] hello");

    assert_eq!(batch.records[1].occurred_at, Some(1000));
    assert_eq!(batch.records[1].speaker.as_deref(), Some("Chair"));
    assert_eq!(batch.records[1].text, "On schedule");

    assert_eq!(batch.records[2].occurred_at, None);
    assert_eq!(batch.records[2].speaker.as_deref(), Some("[tag] Alice"));
    assert_eq!(batch.records[2].text, "check");

    let TranscriptParse::Turns(parsed) = parse_file_drop_transcript(input).expect("turns") else {
        panic!("expected turns");
    };
    assert_eq!(parsed.turns[0].text, "[note] hello");
    assert_eq!(parsed.turns[0].claimed_start_ms, None);
    assert_eq!(parsed.turns[1].claimed_start_ms, Some(1000));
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
end Foo.Bar
example : True := trivial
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
        ("example", "example#1", 26, 26),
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
/- ignored -/ lemma real : True := trivial
end A"#);
        let parts = cut_lean_module("library", "A.lean", &source).unwrap();
        proptest::prop_assert_eq!(parts.len(), 2);
        proptest::prop_assert_eq!(&parts[0].qualified_name, "A.text");
        proptest::prop_assert!(parts[0].source_slice.ends_with("def hidden := 1\""));
        proptest::prop_assert_eq!(&parts[1].qualified_name, "A.real");
    }
}

#[test]
fn lean_character_literals_and_primes_preserve_both_declarations() {
    let theorem = "theorem t : True := trivial";
    for (name, definition) in [
        ("isQuote", r#"def isQuote (c : Char) : Bool := c == '"'"#),
        ("f'", "def f' := 1"),
        (
            "x''",
            r#"def x'' := ['\"', '\\', '\'', '\n', '\x41', '\u03BB', 'λ']"#,
        ),
    ] {
        let source = format!("{definition}\n{theorem}");
        let parts = cut_lean_module("math", "Chars.lean", &source).unwrap();
        assert_eq!(parts.len(), 2, "{definition}");
        for (part, name, text, byte, line) in [
            (&parts[0], name, definition, 0, 1),
            (&parts[1], "t", theorem, definition.len() + 1, 2),
        ] {
            assert_eq!(part.qualified_name, name);
            assert_eq!(part.source_slice, text);
            assert_eq!((part.byte_start, part.byte_end), (byte, byte + text.len()));
            assert_eq!((part.line_start, part.line_end), (line, line));
            assert_eq!(
                part.content_hash,
                core_pack_api::ContentHash::of(text.as_bytes())
            );
            let mut framed = Vec::new();
            for field in ["lean-decl:v1", "math", "Chars.lean", name, text] {
                framed.extend_from_slice(&(field.len() as u64).to_be_bytes());
                framed.extend_from_slice(field.as_bytes());
            }
            assert_eq!(part.decl_id, proofs_host::kit::sha256(&framed));
        }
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
fn lean_class_inductive_uses_the_class_name_in_its_namespace() {
    let source = "namespace A\nclass inductive Foo where\n  | mk\nend A";
    let parts = cut_lean_module("math", "Class.lean", source).unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].kind, "class");
    assert_eq!(parts[0].qualified_name, "A.Foo");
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
fn lean_multiline_comment_indentation_does_not_nest_the_following_declaration() {
    let source = "def before := 0\n/- a\n   b -/ def x := 1";
    let parts = cut_lean_module("math", "Comments.lean", source).unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].source_slice, "def before := 0");
    assert_eq!(parts[1].qualified_name, "x");
    assert_eq!(parts[1].source_slice, "def x := 1");
    assert_eq!(parts[1].line_start, 3);
}

#[test]
fn lean_changing_a_following_command_preserves_the_theorem_span_and_id() {
    let theorem = "theorem a : True := trivial";
    let original = cut_lean_module("math", "Commands.lean", theorem).unwrap();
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
        assert_eq!(parts.len(), 1, "{command}");
        let a = &parts[0];
        assert_eq!((a.byte_start, a.byte_end), (0, theorem.len()), "{command}");
        assert_eq!((a.line_start, a.line_end), (1, 1));
        assert_eq!(a.decl_id, original[0].decl_id, "{command}");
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
        ("Z.lean".into(), "def z := 2".into()),
        ("A.lean".into(), "def α := 3\ndef b := 4".into()),
    ];
    let project = "ab".repeat(16);
    let normalize =
        |files: &[(String, String)]| normalize_lean_corpus_tree("math", &project, files).unwrap();
    let original = normalize(&files);
    files.reverse();
    assert_eq!(original, normalize(&files));
    let docs = &original.documents;
    assert_eq!(docs[0].module_path, "A.lean");
    let mut framed = Vec::new();
    for field in ["lean-decl:v1", "math", "A.lean", "α", "def α := 3"] {
        framed.extend_from_slice(&(field.len() as u64).to_be_bytes());
        framed.extend_from_slice(field.as_bytes());
    }
    let id = &docs[0].segments[0].decl_id;
    assert_eq!(id, &proofs_host::kit::sha256(&framed));
    files[0].1 = "def α := 5\ndef b := 4".into();
    let changed = normalize(&files).documents;
    assert_ne!(id, &changed[0].segments[0].decl_id);
    assert_eq!(docs[0].segments[1].decl_id, changed[0].segments[1].decl_id);
    assert_eq!(docs[1], changed[1]);
}

#[test]
fn lean_tree_counts_documents_and_converts_each_declaration_to_an_ingest_record() {
    let project = "ba".repeat(16);
    let files = [
        ("Blank.lean".into(), String::new()),
        ("Comment.lean".into(), "-- theorem\n/- def -/".into()),
        ("README.md".into(), "def notLean := 1".into()),
        ("One.lean".into(), "def a := 1\r\ndef b := 2\r\n".into()),
        ("Two.lean".into(), "axiom x : Nat".into()),
    ];
    let batch = normalize_lean_corpus_tree("math", &project, &files).unwrap();
    assert_eq!(batch.total_modules, 2);
    assert_eq!(batch.total_declarations, 3);
    assert_eq!(batch.skipped_files, 3);
    let one = &batch.documents[0];
    assert_eq!(one.project_id, project);
    assert_eq!(one.text, files[3].1);
    let id = one.segments[1].decl_id.clone();
    let normalized = NormalizedIngestBatch::from(batch);
    assert_eq!(normalized.records.len(), 3);
    assert_eq!(normalized.records[1].source_record_id, id);
    assert_eq!(normalized.records[1].text, "def b := 2");
    assert_eq!(normalized.records[1].thread_id.as_deref(), Some("One.lean"));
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
