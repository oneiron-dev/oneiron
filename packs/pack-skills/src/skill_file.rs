// PORTED FROM crates/oneiron/src/store/skill_package/folder.rs @ fc850abbb26 (lines 11-116, 118-345: the flat subset)
//! The form of a skill file: `SKILL.md`, a frontmatter between two `---` lines and the instruction text below it.
//! One reader for every birth: a save by hand, a file a pack ships, bytes taken from a hub. Complex YAML is
//! refused, not guessed. What the file says of itself is read here and decides nothing about its state.
//!
//! Read so far: the top-level scalars `name`, `description`, `version`, `role`, `license`, `compatibility`; the four
//! lists of needs; the block `call:` of a callable. NOT READ YET (the old reader's lines 118-440, left for the port
//! of the whole reader): the nested `metadata:` block with its `version` and `requires` (refused here by name).

use crate::fork_identity::{FrontmatterFault, instruction_body, source_frontmatter};
use crate::needs::CapabilitySurface;
use serde_json::Value as JsonValue;
use std::collections::{BTreeMap, BTreeSet};

/// The bounds of the form: a parser's bounds, constants as the old code had them.
pub const NAME_MAX_BYTES: usize = 256;
pub const VERSION_MAX_BYTES: usize = 128;
pub const DESCRIPTION_MAX_BYTES: usize = 4096;
pub const NEED_MAX_BYTES: usize = 512;
/// The longest `SKILL.md`, in bytes.
pub const FILE_MAX_BYTES: usize = 1024 * 1024;
/// Ceilings in code on what a caller or the outside chose: they keep the process alive and are no policy.
pub const NEEDS_PER_LIST_CEILING: usize = 1024;
pub const FRONTMATTER_LINES_CEILING: usize = 4096;

/// What a skill is for. A workflow's tree is a file of the skill; it is not run here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileRole {
    Knowledge,
    Workflow,
    Callable,
}

/// The contract of a callable: the file that holds its program, and the shapes of its arguments and its answer.
#[derive(Debug, Clone, PartialEq)]
pub struct CallContract {
    pub reference: String,
    pub arguments: JsonValue,
    pub returns: JsonValue,
}

/// A skill file as read.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillFile {
    pub name: String,
    pub description: String,
    /// `None`: the file names no version, and the version is named by the content.
    pub version: Option<String>,
    pub role: FileRole,
    pub needs: CapabilitySurface,
    pub call: Option<CallContract>,
}

/// Why a skill file does not read: the field or the bound, in words a receipt can carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillFileFault(pub &'static str);

fn fault<T>(why: &'static str) -> Result<T, SkillFileFault> {
    Err(SkillFileFault(why))
}

/// A scalar of the frontmatter: bare, in double quotes (JSON) or in single quotes (a quote is doubled).
pub fn frontmatter_scalar(value: &str) -> Result<String, SkillFileFault> {
    if value.starts_with('"') {
        return serde_json::from_str(value).or(fault("invalid quoted frontmatter scalar"));
    }
    if let Some(quoted) = value.strip_prefix('\'') {
        let Some(inner) = quoted.strip_suffix('\'') else { return fault("unterminated single-quoted frontmatter scalar") };
        let mut decoded = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\'' && chars.next() != Some('\'') {
                return fault("single quote must be doubled in a quoted scalar");
            }
            decoded.push(c);
        }
        return if decoded.is_empty() { fault("empty frontmatter scalar") } else { Ok(decoded) };
    }
    if value.is_empty() || value.chars().any(|c| matches!(c, '&' | '*' | '!' | '{' | '[' | '|' | '>' | '#')) {
        return fault("unsupported YAML scalar");
    }
    Ok(value.to_owned())
}

/// A list of needs: a JSON string array, or the plain list delimited by spaces or commas. A separator inside
/// parentheses belongs to its entry, as in `Bash(git add:*)`.
pub fn capability_list(value: &str) -> Result<Vec<String>, SkillFileFault> {
    if value.starts_with('[') {
        return serde_json::from_str(value).or(fault("capabilities require a JSON string array"));
    }
    let value = if value.starts_with(['"', '\'']) { frontmatter_scalar(value)? } else { value.to_owned() };
    let (mut entries, mut entry, mut depth) = (Vec::new(), String::new(), 0usize);
    for c in value.chars() {
        match c {
            ',' | ' ' | '\t' if depth == 0 => {
                if !entry.is_empty() {
                    entries.push(std::mem::take(&mut entry));
                }
            }
            '(' => {
                depth += 1;
                entry.push(c);
            }
            ')' => {
                let Some(less) = depth.checked_sub(1) else { return fault("unbalanced capability list") };
                depth = less;
                entry.push(c);
            }
            _ => entry.push(c),
        }
    }
    if depth != 0 {
        return fault("unbalanced capability list");
    }
    if !entry.is_empty() {
        entries.push(entry);
    }
    Ok(entries)
}

fn needs_of(value: &str) -> Result<BTreeSet<String>, SkillFileFault> {
    let entries = capability_list(value)?;
    if entries.len() > NEEDS_PER_LIST_CEILING {
        return fault("a list of needs is past the ceiling of 1024 entries");
    }
    if entries.iter().any(|entry| entry.is_empty() || entry.len() > NEED_MAX_BYTES || entry.chars().any(char::is_control)) {
        return fault("a need is 1 to 512 bytes with no control character");
    }
    Ok(entries.into_iter().collect())
}

fn bounded(value: String, max: usize, why: &'static str) -> Result<String, SkillFileFault> {
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) { fault(why) } else { Ok(value) }
}

/// Reads a `SKILL.md`: its frontmatter is required, its fields are bounded, a field named twice or a field this
/// reader does not know is refused.
pub fn read_skill_file(text: &str) -> Result<SkillFile, SkillFileFault> {
    if text.len() > FILE_MAX_BYTES {
        return fault("SKILL.md is past 1 MiB");
    }
    let front = match source_frontmatter(text) {
        Ok(Some(front)) => front,
        Ok(None) => return fault("SKILL.md needs frontmatter"),
        Err(FrontmatterFault::UnsupportedDelimiter) => return fault("unsupported SKILL.md frontmatter delimiter"),
        Err(FrontmatterFault::Unclosed) => return fault("unclosed SKILL.md frontmatter"),
        Err(FrontmatterFault::PastBound) => return fault("SKILL.md frontmatter is past 64 KiB"),
    };
    let mut fields: BTreeMap<&str, &str> = BTreeMap::new();
    let mut call_fields = serde_json::Map::new();
    let mut needs = CapabilitySurface::default();
    let mut in_call = false;
    for (number, line) in front.lines().enumerate() {
        if number >= FRONTMATTER_LINES_CEILING {
            return fault("SKILL.md frontmatter is past the ceiling of 4096 lines");
        }
        if line.trim().is_empty() {
            continue;
        }
        if let Some(nested) = line.strip_prefix("  ") {
            if !in_call {
                return fault("unsupported nested YAML frontmatter");
            }
            let Some((key, value)) = nested.split_once(':') else { return fault("invalid nested frontmatter field") };
            let value = value.trim();
            let read = match key {
                "reference" => JsonValue::from(frontmatter_scalar(value)?),
                "arguments" | "returns" => serde_json::from_str(value).or(fault("a call's arguments and returns are JSON on one line"))?,
                _ => return fault("call requires reference, arguments and returns only"),
            };
            if call_fields.insert(key.to_owned(), read).is_some() {
                return fault("duplicate frontmatter field");
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else { return fault("invalid frontmatter field") };
        let value = value.trim();
        in_call = key == "call";
        if fields.insert(key, value).is_some() {
            return fault("duplicate frontmatter field");
        }
        match key {
            "name" | "description" | "version" | "license" | "compatibility" | "role" => {}
            "call" if value.is_empty() => {}
            "allowed-tools" => needs.allowed_tools = needs_of(value)?,
            "requires-bins" => needs.bins = needs_of(value)?,
            "requires-env" => needs.env = needs_of(value)?,
            "requires-mcp" => needs.mcp = needs_of(value)?,
            _ => return fault("unsupported frontmatter field; normalize before import"),
        }
    }
    let scalar = |key: &str| fields.get(key).map(|value| frontmatter_scalar(value)).transpose();
    let Some(name) = scalar("name")? else { return fault("missing required frontmatter scalar name") };
    let Some(description) = scalar("description")? else { return fault("missing required frontmatter scalar description") };
    let role = match scalar("role")?.as_deref() {
        None | Some("knowledge") => FileRole::Knowledge,
        Some("workflow") => FileRole::Workflow,
        Some("callable") => FileRole::Callable,
        Some(_) => return fault("role must be knowledge|workflow|callable"),
    };
    let call = if fields.contains_key("call") {
        let reference = call_fields.remove("reference").and_then(|value| value.as_str().map(str::to_owned));
        match (reference, call_fields.remove("arguments"), call_fields.remove("returns")) {
            (Some(reference), Some(arguments), Some(returns)) => Some(CallContract { reference, arguments, returns }),
            _ => return fault("call requires reference, arguments and returns only"),
        }
    } else {
        None
    };
    if (role == FileRole::Callable) != call.is_some() {
        return fault("a callable names its call, and only a callable does");
    }
    if instruction_body(text).is_ok_and(|body| body.trim().is_empty()) {
        return fault("SKILL.md has no instruction text below its frontmatter");
    }
    Ok(SkillFile {
        name: bounded(name, NAME_MAX_BYTES, "name is 1 to 256 bytes with no control character")?,
        description: bounded(description, DESCRIPTION_MAX_BYTES, "description is one line of 1 to 4096 bytes")?,
        version: scalar("version")?.map(|version| bounded(version, VERSION_MAX_BYTES, "version is 1 to 128 bytes")).transpose()?,
        role,
        needs,
        call,
    })
}
