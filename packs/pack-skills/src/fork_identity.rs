// PORTED FROM crates/oneiron/src/skill_hub/fork_source.rs @ fc850abbb26 (lines 147-233)
// PORTED FROM crates/oneiron/src/store/skill_package/folder.rs @ fc850abbb26 (lines 577-591)
//! A fork copies the real files and changes the source identity before the tree is hashed: `SKILL.md`'s frontmatter
//! takes the fork's name and version and re-declares the needs the stored package has, so a later reader derives
//! the same needs without trusting an envelope. Everything after the frontmatter, and every other file, stays
//! byte-exact.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value as JsonValue;

use crate::needs::CapabilitySurface;

/// The longest frontmatter a `SKILL.md` may open with.
pub const FRONTMATTER_MAX_BYTES: usize = 64 * 1024;

/// Why a `SKILL.md`'s frontmatter does not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontmatterFault {
    /// The first line is a delimiter in another spelling than `---\n`.
    UnsupportedDelimiter,
    /// No closing `\n---\n`.
    Unclosed,
    /// Longer than [`FRONTMATTER_MAX_BYTES`].
    PastBound,
}

/// The frontmatter between an opening `---\n` and the next `\n---\n`; `None` when the text opens with none.
pub fn source_frontmatter(text: &str) -> Result<Option<&str>, FrontmatterFault> {
    let Some(front) = text.strip_prefix("---\n") else {
        if text.lines().next().is_some_and(|line| line.trim() == "---") {
            return Err(FrontmatterFault::UnsupportedDelimiter);
        }
        return Ok(None);
    };
    let end = front.find("\n---\n").ok_or(FrontmatterFault::Unclosed)?;
    if end > FRONTMATTER_MAX_BYTES {
        return Err(FrontmatterFault::PastBound);
    }
    Ok(Some(&front[..end]))
}

/// `SKILL.md`'s text below its frontmatter; the whole text when it has none.
pub fn instruction_body(text: &str) -> Result<&str, FrontmatterFault> {
    // The delimiters are the opening 4 bytes and the closing 5.
    Ok(source_frontmatter(text)?.map_or(text, |front| &text[4 + front.len() + 5..]))
}

/// The fork's `SKILL.md`: the parent's frontmatter without its `name`, `version` and need lines, then those lines
/// written again (JSON values, keys in byte order) for the fork's `name`, `version` and the parent's stored `needs`,
/// then the parent's body byte for byte.
pub fn fork_instruction_text(
    text: &str,
    name: &str,
    version: &str,
    needs: &CapabilitySurface,
) -> Result<String, FrontmatterFault> {
    let front = source_frontmatter(text)?;
    let in_metadata = front.map(crate::skill_file::metadata_needs).unwrap_or_default();
    let remaining = |all: &BTreeSet<String>, covered: &BTreeSet<String>| {
        JsonValue::from(all.difference(covered).cloned().collect::<Vec<_>>()).to_string()
    };
    let set = |values: &BTreeSet<String>| JsonValue::from(values.iter().cloned().collect::<Vec<_>>()).to_string();
    let replacements = BTreeMap::from([
        ("name", JsonValue::from(name).to_string()),
        ("version", JsonValue::from(version).to_string()),
        ("requires-bins", remaining(&needs.bins, &in_metadata.bins)),
        ("requires-env", remaining(&needs.env, &in_metadata.env)),
        ("requires-mcp", remaining(&needs.mcp, &in_metadata.mcp)),
        ("allowed-tools", set(&needs.allowed_tools)),
    ]);
    let mut changed = String::from("---\n");
    for line in front.unwrap_or_default().split_inclusive('\n') {
        if line.split_once(':').is_some_and(|(key, _)| replacements.contains_key(key)) {
            continue;
        }
        changed.push_str(line);
        if !line.ends_with('\n') {
            changed.push('\n');
        }
    }
    for (key, value) in replacements {
        changed.push_str(&format!("{key}: {value}\n"));
    }
    changed.push_str("---\n");
    changed.push_str(front.map_or(text, |front| &text[4 + front.len() + 5..]));
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fork_rewrites_its_identity_and_keeps_the_body_byte_for_byte() {
        let parent = "---\nname: parent\ndescription: Does a thing\nversion: 1.0.0\nrequires-env: [\"X\"]\n---\nBody: keep\n---\nmore\n";
        let needs = CapabilitySurface { env: ["TOKEN".to_owned()].into(), ..CapabilitySurface::default() };
        let forked = fork_instruction_text(parent, "child \"one\"", "2.0.0", &needs).unwrap();
        assert_eq!(
            forked,
            "---\ndescription: Does a thing\nallowed-tools: []\nname: \"child \\\"one\\\"\"\nrequires-bins: []\n\
             requires-env: [\"TOKEN\"]\nrequires-mcp: []\nversion: \"2.0.0\"\n---\nBody: keep\n---\nmore\n"
        );
        assert_eq!(instruction_body(&forked).unwrap(), "Body: keep\n---\nmore\n");
        let bare = fork_instruction_text("Just text\n", "a", "b", &CapabilitySurface::default()).unwrap();
        assert!(bare.ends_with("version: \"b\"\n---\nJust text\n"));
    }

    #[test]
    fn a_frontmatter_that_does_not_read_is_refused_by_its_reason() {
        assert_eq!(source_frontmatter("--- \nname: a\n---\n"), Err(FrontmatterFault::UnsupportedDelimiter));
        assert_eq!(source_frontmatter("---\nname: a\n"), Err(FrontmatterFault::Unclosed));
        let long = format!("---\n{}\n---\nbody", "a".repeat(FRONTMATTER_MAX_BYTES + 1));
        assert_eq!(source_frontmatter(&long), Err(FrontmatterFault::PastBound));
        let at_bound = format!("---\n{}\n---\nbody", "a".repeat(FRONTMATTER_MAX_BYTES));
        assert_eq!(instruction_body(&at_bound), Ok("body"));
        assert_eq!(source_frontmatter("no frontmatter"), Ok(None));
    }
}
