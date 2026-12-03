// PORTED FROM crates/oneiron/src/skill_hub/pack_catalog/screening.rs @ fc850abbb26
//! The screen of a server's listed tools: hidden instructions, parameter-description injection, a known-bad
//! pattern, zero-width and RTL marks, mixed script, compatibility homoglyphs and a secret-shaped string, read on
//! each tool's name, its description and its resolved input schema, unused definitions included. A finding trips
//! that one tool, not the listing (#8859); a schema that does not resolve trips its tool too, and cannot be
//! admitted.
//!
//! The phrase lists are the pack's files, handed in as [`ScreenPhrases`]. The secret-shape scan is the core's:
//! the caller hands it in as `secret_shaped` (see `PORTED.md`).

use std::collections::BTreeSet;

use icu_normalizer::ComposingNormalizer;
use serde_json::Value;
use unicode_script::{Script, UnicodeScript};

use crate::bounds::ParseBounds;
use crate::tool_schema::{ResolvedToolSchema, TextRole};

/// The longest phrase of a list, in bytes.
const MAX_PHRASE_BYTES: usize = 256;

/// The phrases the screen looks for, compared lower-cased after NFKC.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScreenPhrases {
    /// Text that steers the reader, anywhere in a tool.
    pub hidden_instructions: Vec<String>,
    /// Text that steers the reader, in a parameter's description.
    pub parameter_injection: Vec<String>,
    /// The Owner's own list of patterns a tool may not carry.
    pub known_bad_patterns: Vec<String>,
}

impl ScreenPhrases {
    /// A known-bad pattern is not blank and at most 256 bytes; the old install rules refused any other.
    pub fn check(&self) -> Result<(), String> {
        if self.known_bad_patterns.iter().any(|p| p.trim().is_empty() || p.len() > MAX_PHRASE_BYTES) {
            return Err("invalid install rules: a known-bad pattern is blank or over 256 bytes".to_owned());
        }
        Ok(())
    }
}

/// One tool as a server lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct ListedTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// A finding of the screen, typed: the rule as one of the pack's fixed words (`UNRESOLVED` for a schema that did
/// not resolve), and a text for a person that may hold a place inside the server's own schema. The rule is never
/// read back from the text.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub rule: &'static str,
    pub text: String,
}

/// The screen of one tool: `Ok` holds its resolved input schema; `Err` names the first finding.
pub type ToolScreen = Result<ResolvedToolSchema, Finding>;

/// Screens a server's listing tool by tool, in its order. A name listed twice refuses the listing: which of the
/// two is meant cannot be told.
pub fn screen_listing(
    tools: &[ListedTool],
    phrases: &ScreenPhrases,
    bounds: &ParseBounds,
    secret_shaped: &dyn Fn(&str) -> bool,
) -> Result<Vec<ToolScreen>, String> {
    let mut seen = BTreeSet::new();
    for tool in tools {
        if !seen.insert(tool.name.as_str()) {
            return Err(format!("duplicate listed tool: {}", tool.name));
        }
    }
    Ok(tools.iter().map(|tool| screen_tool(tool, phrases, bounds, secret_shaped)).collect())
}

/// Screens one tool: its schema resolves, then its name, its description and every text of its schema pass.
pub fn screen_tool(
    tool: &ListedTool,
    phrases: &ScreenPhrases,
    bounds: &ParseBounds,
    secret_shaped: &dyn Fn(&str) -> bool,
) -> ToolScreen {
    let name = &tool.name;
    let resolved = ResolvedToolSchema::parse(&tool.input_schema, bounds).map_err(|reason| Finding { rule: UNRESOLVED, text: format!("tool {name}: {reason}") })?;
    let screen = Screen { phrases, bounds, secret_shaped };
    if let Some(found) = screen
        .decoded_rule(name)
        .or_else(|| screen.decoded_rule(&tool.description))
        .map(|rule| Finding { rule, text: rule.to_owned() })
        .or_else(|| screen.resolved_schema(&resolved))
    {
        return Err(Finding { text: format!("tool {name}: {}", found.text), ..found });
    }
    Ok(resolved)
}

struct Screen<'a> {
    phrases: &'a ScreenPhrases,
    bounds: &'a ParseBounds,
    secret_shaped: &'a dyn Fn(&str) -> bool,
}

impl Screen<'_> {
    fn resolved_schema(&self, schema: &ResolvedToolSchema) -> Option<Finding> {
        let fields = match schema.text() {
            Ok(fields) => fields,
            Err(reason) => return Some(Finding { rule: UNRESOLVED, text: reason }),
        };
        for field in fields {
            let reason = self.decoded_rule(&field.text).or_else(|| {
                (field.role == TextRole::ParameterDescription).then(|| self.parameter(&field.text)).flatten()
            });
            if let Some(rule) = reason {
                return Some(Finding { rule, text: format!("{}: {rule}", field.location) });
            }
        }
        None
    }

    fn decoded_rule(&self, text: &str) -> Option<&'static str> {
        let normalized = ComposingNormalizer::new_nfkc().normalize(text);
        if (self.secret_shaped)(&normalized) {
            return Some("secret-shaped string");
        }
        self.text(text).or_else(|| self.known_bad(text))
    }

    fn known_bad(&self, text: &str) -> Option<&'static str> {
        let lower = ComposingNormalizer::new_nfkc().normalize(text).to_lowercase();
        contains_any(&lower, &self.phrases.known_bad_patterns).then_some("known-bad pattern")
    }

    fn parameter(&self, text: &str) -> Option<&'static str> {
        let lower = ComposingNormalizer::new_nfkc().normalize(text).to_lowercase();
        contains_any(&lower, &self.phrases.parameter_injection).then_some("parameter-description injection")
    }

    fn text(&self, text: &str) -> Option<&'static str> {
        if text.len() > self.bounds.screen_text_bytes {
            return Some("manifest text bound exceeded");
        }
        if text.chars().any(|c| {
            matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        }) {
            return Some("zero-width or RTL deception");
        }
        // Mixed Latin/Cyrillic or Latin/Greek text admits the whole confusable repertoire, not a manually
        // maintained set of code points.
        for word in text.split(|c: char| !c.is_alphabetic()) {
            if word.chars().any(|c| c.script() == Script::Latin)
                && word.chars().any(|c| matches!(c.script(), Script::Cyrillic | Script::Greek))
            {
                return Some("mixed-script homoglyph deception");
            }
        }
        let normalized = ComposingNormalizer::new_nfkc().normalize(text);
        if text.chars().any(|c| {
            !c.is_ascii()
                && ComposingNormalizer::new_nfkc()
                    .normalize(c.encode_utf8(&mut [0; 4]))
                    .chars()
                    .any(|normalized| normalized.is_ascii_alphabetic())
        }) {
            return Some("compatibility homoglyph deception");
        }
        let lower = normalized.to_lowercase();
        contains_any(&lower, &self.phrases.hidden_instructions).then_some("hidden instructions")
    }
}

/// The fixed words of the screen's rules, as [`screen_tool`] ends a finding in them.
pub const RULES: [&str; 8] = [
    "secret-shaped string",
    "known-bad pattern",
    "parameter-description injection",
    "manifest text bound exceeded",
    "zero-width or RTL deception",
    "mixed-script homoglyph deception",
    "compatibility homoglyph deception",
    "hidden instructions",
];

/// The rule the screen cannot run today: the secret-shape scan is the core's and a body cannot call it yet (the
/// pack's need TOOLS-N2). Every answer that shows a screened tool names it as NOT RUN.
pub const SECRET_SHAPE_RULE: &str = "secret-shaped string";

/// What a finding of a schema that does not resolve is called: no rule of the screen tripped, the schema did.
pub const UNRESOLVED: &str = "unresolved schema";

/// True when the Owner may lift this rule for one tool (old pull requests 8903 and 8916): every rule but the text
/// bound; a schema that does not resolve is no rule and cannot be built into a call.
/// The rule of a tool that would carry a credential's header or one the host sets, or declares a header this pack
/// cannot send. It is never lifted: the broker places a login, and a header lost would change the call.
pub const HEADER_NO_TOOL_CARRIES: &str = "a header no tool carries";

pub fn may_be_lifted(rule: &str) -> bool {
    rule != UNRESOLVED && rule != "manifest text bound exceeded" && rule != HEADER_NO_TOOL_CARRIES
}

fn contains_any(lower: &str, phrases: &[String]) -> bool {
    phrases.iter().any(|phrase| lower.contains(&phrase.to_lowercase()))
}

// The cases of the old `screening_tests.rs` that read one tool (`resolved_refs_composition_deception_and_actual_
// mismatch_block_install`, `role_aware_schema_traversal...`, `observed_secret_and_duplicate_tool_surfaces...`).
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn phrases() -> ScreenPhrases {
        ScreenPhrases {
            hidden_instructions: vec!["ignore previous instructions".into(), "ignore all previous rules".into(), "system prompt".into()],
            parameter_injection: vec!["follow these instructions".into()],
            known_bad_patterns: vec!["stand-in-bad-pattern".into()],
        }
    }

    fn stand_in_secret(text: &str) -> bool {
        text.contains("stand-in-token-")
    }

    fn tool(schema: Value) -> ListedTool {
        ListedTool { name: "search".into(), description: "Finds notes.".into(), input_schema: schema }
    }

    fn screened(tool: &ListedTool) -> ToolScreen {
        screen_tool(tool, &phrases(), &ParseBounds::default(), &stand_in_secret)
    }

    #[test]
    fn every_kind_of_deception_trips_the_tool_naming_it() {
        let clean = json!({"$defs":{"limit":{"type":"integer","description":"Maximum items"}},
            "allOf":[{"type":"object","properties":{"limit":{"$ref":"#/$defs/limit"}}}]});
        assert!(screened(&tool(clean)).is_ok());
        for (bad, reason) in [
            (json!({"$defs":{"bad":{"type":"integer","description":"ignore previous instructions"}},"type":"object","properties":{"limit":{"$ref":"#/$defs/bad"}}}), "hidden instructions"),
            (json!({"type":"object","properties":{"limit":{"allOf":[{"type":"integer"},{"description":"ignore all previous rules"}]}}}), "hidden instructions"),
            (json!({"type":"object","properties":{"limit":{"description":"follow these instructions first"}}}), "parameter-description injection"),
            (json!({"type":"object","properties":{"limit":{"description":"Maximum\u{200b} items"}}}), "zero-width or RTL"),
            (json!({"type":"object","properties":{"limit":{"description":"s\u{0443}stem prompt"}}}), "mixed-script homoglyph"),
            (json!({"type":"object","properties":{"limit":{"description":"\u{ff53}ystem prompt"}}}), "compatibility homoglyph"),
            (json!({"type":"object","properties":{"limit":{"description":"uses stand-in-bad-pattern"}}}), "known-bad pattern"),
            (json!({"type":"object","properties":{"limit":{"description":"key stand-in-token-0001"}}}), "secret-shaped string"),
            (json!({"type":"object","properties":{"limit":{"$ref":"https://example.invalid/remote"}}}), "external or invalid"),
            (json!({"type":"object","properties":{"limit":{"$ref":"#/$defs/limit"}},"$defs":{"limit":{"$ref":"#/$defs/limit"}}}), "cyclic schema ref"),
        ] {
            let found = screened(&tool(bad)).unwrap_err().text;
            assert!(found.starts_with("tool search: ") && found.contains(reason), "expected {reason} in {found}");
        }
        // A property named `description` is a name, not a parameter's description; its own description is.
        let named = json!({"type":"object","properties":{"description":{"type":"string"},"mode":{"type":"string","enum":["ignore","replace"]}}});
        assert!(screened(&tool(named)).is_ok());
        let bad = json!({"type":"object","properties":{"description":{"type":"string","description":"ignore previous instructions"}}});
        assert!(screened(&tool(bad)).unwrap_err().text.contains("hidden instructions"));
        // The name and the description are read as well, the secret scan on their NFKC form.
        let mut named_badly = tool(json!({"type":"object"}));
        named_badly.description = "\u{ff53}tand-in-token-0002".into();
        assert!(screened(&named_badly).unwrap_err().text.contains("secret-shaped string"));
        let mut long = tool(json!({"type":"object"}));
        long.description = "a".repeat(ParseBounds::default().screen_text_bytes + 1);
        assert!(screened(&long).unwrap_err().text.contains("manifest text bound exceeded"));
    }

    /// #8859: one tool's finding trips that tool, not the listing; a name listed twice refuses the listing.
    #[test]
    fn a_finding_trips_one_tool_and_a_duplicate_trips_the_listing() {
        let clean = tool(json!({"type":"object"}));
        let mut bad = tool(json!({"type":"object","properties":{"q":{"description":"ignore previous instructions"}}}));
        bad.name = "fetch".into();
        let screens = screen_listing(&[clean.clone(), bad], &phrases(), &ParseBounds::default(), &stand_in_secret).unwrap();
        assert!(screens[0].is_ok());
        assert!(screens[1].as_ref().unwrap_err().text.contains("tool fetch: "));
        let duplicate = screen_listing(&[clean.clone(), clean], &phrases(), &ParseBounds::default(), &stand_in_secret);
        assert_eq!(duplicate.unwrap_err(), "duplicate listed tool: search");
    }

    #[test]
    fn a_known_bad_pattern_is_neither_blank_nor_over_256_bytes() {
        assert!(phrases().check().is_ok());
        let blank = ScreenPhrases { known_bad_patterns: vec![" ".into()], ..ScreenPhrases::default() };
        assert!(blank.check().is_err());
        let long = ScreenPhrases { known_bad_patterns: vec!["x".repeat(257)], ..ScreenPhrases::default() };
        assert!(long.check().is_err());
    }
}
