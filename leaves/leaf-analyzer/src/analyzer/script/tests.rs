// COPIED FROM crates/oneiron-retrieval/src/analyzer/script/tests.rs @ fc850abbb26
use super::*;

/// The Japanese prolonged sound mark `ー` must not split a kana run.
/// Variants cover both hiragana and katakana host runs.
///
/// Variants:
/// - `katakana`: `"スーパー"` → single Katakana run.
/// - `hiragana`: `"らーめん"` → single Hiragana run.
#[test]
fn prolonged_mark_stays_in_preceding_script() {
    let cases: Vec<(&str, &str, ScriptClass)> = vec![
        ("katakana", "スーパー", ScriptClass::Katakana),
        ("hiragana", "らーめん", ScriptClass::Hiragana),
    ];

    for (case_name, text, expected_script) in cases {
        let runs = ScriptRunSplitter::new().runs(text);
        assert_eq!(
            runs.len(),
            1,
            "case {case_name}: expected single run, got {}",
            runs.len()
        );
        assert_eq!(
            runs[0].script, expected_script,
            "case {case_name}: unexpected script class"
        );
        assert_eq!(
            runs[0].as_slice(text),
            text,
            "case {case_name}: run slice did not cover full input"
        );
    }
}
