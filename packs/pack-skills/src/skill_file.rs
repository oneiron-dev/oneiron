// PORTED FROM crates/oneiron/src/store/skill_package/folder.rs @ fc850abbb26 (lines 11-21, 77-397, 410-436)
//! The form of a skill file: `SKILL.md`, a frontmatter between two `---` lines and the instruction text below it.
//! One reader for every birth: a save by hand, a file a pack ships, bytes taken from a hub. Complex YAML is
//! refused, not guessed. What the file says of itself is read here and decides nothing about its state: the file is
//! data from outside, and no text of it is followed as an instruction by this reader.
//!
//! The marketplaces' own shapes map here: a missing `version` falls back to `metadata.version`, then to a version
//! named by the content (`None` here); `allowed-tools` may be a plain list delimited by spaces or commas; the
//! precondition block `metadata.requires.{bins,anyBins,env,mcp}`, top-level or under one vendor key, joins the needs;
//! a coding agent's invocation hints are read as inert: accepted, and they steer nothing.
//!
//! Ceilings in code on what the file chooses: 1 MiB of file, 64 KiB of frontmatter, 4096 frontmatter lines, 1024
//! needs of one kind, 512 bytes a need, and JSON nested at most 128 levels (serde_json's own recursion limit).

use crate::fork_identity::{FrontmatterFault, source_frontmatter};
use crate::needs::CapabilitySurface;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Value as JsonValue};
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

/// A string in a stored call is always the original file reference. A verb is named
/// explicitly, never guessed from a path (both can be valid names).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CallTarget {
    Reference(String),
    Verb { verb: Name },
}

/// A bare path still compares as a file reference, not as a verb with the same spelling.
impl PartialEq<&str> for CallTarget {
    fn eq(&self, path: &&str) -> bool {
        matches!(self, Self::Reference(file) if file == *path)
    }
}

/// The target of a callable and the shapes of its arguments and its answer.
#[derive(Debug, Clone, PartialEq)]
pub struct CallContract {
    pub reference: CallTarget,
    pub arguments: JsonValue,
    pub returns: JsonValue,
}

/// A skill file as read.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillFile {
    pub name: String,
    pub description: String,
    /// Why the skill exists, and an optional goal (JSON row key and hex revision id).
    pub intent: Option<String>,
    pub goal_key: Option<RowKey>,
    pub goal_revision: Option<Id>,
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

/// One JSON value of the frontmatter; past serde_json's depth of 128 the refusal names that ceiling, else `why`.
fn json_value(value: &str, why: &'static str) -> Result<JsonValue, SkillFileFault> {
    serde_json::from_str(value).map_err(|error| {
        let deep = error.to_string().starts_with("recursion limit exceeded");
        SkillFileFault(if deep { "a JSON value of the frontmatter nests past the ceiling of 128 levels" } else { why })
    })
}

/// A JSON object of the frontmatter: `why` for anything else.
fn json_object(value: &str, why: &'static str) -> Result<JsonMap<String, JsonValue>, SkillFileFault> {
    match json_value(value, why)? {
        JsonValue::Object(object) => Ok(object),
        _ => fault(why),
    }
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
/// parentheses belongs to its entry, as in `Bash(git add:*)`. A plain list names at least one entry.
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
    if entries.is_empty() {
        return fault("empty capability list");
    }
    Ok(entries)
}

/// One need into its set: 1 to 512 bytes with no control character, at most 1024 of one kind. A need named twice by
/// the flat lists is refused (`refuse_twice`); a precondition block's need joins the set as it is.
fn add_need(set: &mut BTreeSet<String>, need: String, refuse_twice: bool) -> Result<(), SkillFileFault> {
    if need.is_empty() || need.len() > NEED_MAX_BYTES || need.chars().any(char::is_control) {
        return fault("a need is 1 to 512 bytes with no control character");
    }
    if !set.insert(need) && refuse_twice {
        return fault("duplicate capability");
    }
    if set.len() > NEEDS_PER_LIST_CEILING {
        return fault("a list of needs is past the ceiling of 1024 entries");
    }
    Ok(())
}

/// The `requires` block of a metadata map, top-level or under one vendor key (as `openclaw: {"requires": ...}`).
fn metadata_requirements(metadata: &JsonMap<String, JsonValue>, needs: &mut CapabilitySurface) -> Result<(), SkillFileFault> {
    let vendors = metadata.values().filter_map(|value| value.as_object()?.get("requires"));
    for block in metadata.get("requires").into_iter().chain(vendors) {
        let JsonValue::Object(block) = block else { return fault("metadata requires must be a map") };
        for (kind, entries) in block {
            add_requirement(kind, entries, needs)?;
        }
    }
    Ok(())
}

/// One kind of a precondition block. Any-of programs count as all of them, the wider reading; an OS filter or a
/// config key asks for nothing the needs track. Any other kind is normalized before import.
fn add_requirement(kind: &str, entries: &JsonValue, needs: &mut CapabilitySurface) -> Result<(), SkillFileFault> {
    let set = match kind {
        "bins" | "anyBins" => &mut needs.bins,
        "env" => &mut needs.env,
        "mcp" => &mut needs.mcp,
        "os" | "config" => return Ok(()),
        _ => return fault("unknown requirement kind; normalize before import"),
    };
    let JsonValue::Array(entries) = entries else { return fault("requirements must be a string array") };
    for entry in entries {
        match entry {
            JsonValue::String(entry) if !entry.is_empty() => add_need(set, entry.clone(), false)?,
            _ => return fault("requirements must be a string array"),
        }
    }
    Ok(())
}

/// A nested field of `call:`: a JSON value, else the bare text, which is neither empty nor holds a `#`.
fn call_field_value(value: &str) -> Result<JsonValue, SkillFileFault> {
    if let Ok(parsed) = serde_json::from_str(value) {
        return Ok(parsed);
    }
    if value.is_empty() || value.contains(['#', '\n', '\r']) {
        return fault("invalid call field");
    }
    Ok(JsonValue::String(value.to_owned()))
}

fn call_contract(mut fields: JsonMap<String, JsonValue>) -> Result<CallContract, SkillFileFault> {
    let incomplete = "call requires reference, arguments and returns only";
    let reference = match (fields.remove("reference"), fields.remove("verb")) {
        (Some(JsonValue::String(path)), None) => CallTarget::Reference(path),
        (None, Some(JsonValue::String(name))) => CallTarget::Verb {
            verb: Name::parse(&name).map_err(|_| SkillFileFault("invalid call verb name"))?,
        },
        (Some(_), Some(_)) => return fault("call names either reference or verb, not both"),
        (None, Some(_)) => return fault("invalid call verb name"),
        _ => return fault(incomplete),
    };
    match (fields.remove("arguments"), fields.remove("returns")) {
        (Some(arguments), Some(returns)) if fields.is_empty() => Ok(CallContract {
            reference,
            arguments,
            returns,
        }),
        _ => fault(incomplete),
    }
}

fn bounded(value: String, max: usize, why: &'static str) -> Result<String, SkillFileFault> {
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) { fault(why) } else { Ok(value) }
}

fn metadata_require_line(line: &str, needs: &mut CapabilitySurface) -> bool {
    let Some(req) = line.strip_prefix("    ").filter(|s| !s.starts_with(char::is_whitespace))
    else {
        return false;
    };
    if let Some((kind, value)) = req.split_once(':')
        && let Ok(entries) = capability_list(value.trim())
    {
        let array = JsonValue::Array(entries.into_iter().map(JsonValue::String).collect());
        let _ = add_requirement(kind, &array, needs);
    }
    true
}

fn metadata_nested_line(line: &str, needs: &mut CapabilitySurface) -> bool {
    let Some(nested) = line.strip_prefix("  ").filter(|s| !s.starts_with(char::is_whitespace))
    else {
        return false;
    };
    let Some((key, value)) = nested.split_once(':') else { return false };
    let value = value.trim();
    if key == "requires" && value.is_empty() {
        return true;
    }
    if value.starts_with('{')
        && let Ok(vendor) = json_object(value, "metadata map requires a JSON object")
    {
        let map = JsonMap::from_iter([(key.to_owned(), JsonValue::Object(vendor))]);
        let _ = metadata_requirements(&map, needs);
    }
    false
}

/// The needs already declared by preserved `metadata` blocks in `front`, read by the same rules as
/// [`read_skill_file`]. Malformed lines or blocks are skipped so the full reader still reports
/// their exact fault.
pub(crate) fn metadata_needs(front: &str) -> CapabilitySurface {
    let mut needs = CapabilitySurface::default();
    let (mut metadata_block, mut requires_block) = (false, false);
    for line in front.lines().take(FRONTMATTER_LINES_CEILING) {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if requires_block && metadata_require_line(line, &mut needs) {
            continue;
        }
        requires_block = false;
        if line.starts_with(char::is_whitespace) {
            requires_block = metadata_block && metadata_nested_line(line, &mut needs);
            continue;
        }
        metadata_block = false;
        let Some(("metadata", value)) = line.split_once(':') else { continue };
        let value = value.trim();
        metadata_block = value.is_empty();
        if !metadata_block
            && let Ok(metadata) = json_object(value, "metadata requires a JSON object")
        {
            let _ = metadata_requirements(&metadata, &mut needs);
        }
    }
    needs
}

/// Reads a `SKILL.md`: its frontmatter is required, its fields are bounded, a field named twice or a field this
/// reader does not know is refused. The refusals come in the old reader's order: the lines top to bottom, then the
/// role, the call, the version, the name and the description.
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
    let mut needs = CapabilitySurface::default();
    let mut call_fields = JsonMap::new();
    let (mut in_call, mut metadata_block, mut requires_block) = (false, false, false);
    let mut metadata_version = None;
    let mut metadata_keys = BTreeSet::new();
    for (number, line) in front.lines().enumerate() {
        if number >= FRONTMATTER_LINES_CEILING {
            return fault("SKILL.md frontmatter is past the ceiling of 4096 lines");
        }
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        // A line of `metadata:`'s `requires:` block: exactly four spaces in.
        if requires_block && let Some(requirement) = line.strip_prefix("    ").filter(|rest| !rest.starts_with(char::is_whitespace)) {
            let Some((kind, value)) = requirement.split_once(':') else { return fault("invalid metadata requirement") };
            let entries = capability_list(value.trim())?.into_iter().map(JsonValue::String).collect();
            add_requirement(kind, &JsonValue::Array(entries), &mut needs)?;
            continue;
        }
        requires_block = false;
        if line.starts_with(char::is_whitespace) {
            let Some(nested) = line.strip_prefix("  ").filter(|rest| !rest.starts_with(char::is_whitespace)) else {
                return fault("unsupported nested YAML frontmatter");
            };
            let Some((key, value)) = nested.split_once(':') else { return fault("invalid nested frontmatter field") };
            let value = value.trim();
            if in_call {
                if !matches!(key, "reference" | "verb" | "arguments" | "returns")
                    || call_fields.insert(key.to_owned(), call_field_value(value)?).is_some()
                {
                    return fault("call must have unique reference, arguments and returns fields");
                }
            } else if metadata_block && key == "requires" && value.is_empty() {
                if !metadata_keys.insert(key) {
                    return fault("unsupported metadata scalar");
                }
                requires_block = true;
            } else if metadata_block && value.starts_with('{') {
                // A vendor's map is read only for its precondition block.
                let vendor = json_object(value, "metadata map requires a JSON object")?;
                if !metadata_keys.insert(key) {
                    return fault("unsupported metadata scalar");
                }
                metadata_requirements(&JsonMap::from_iter([(key.to_owned(), JsonValue::Object(vendor))]), &mut needs)?;
            } else if metadata_block {
                if key == "version" {
                    metadata_version = Some(frontmatter_scalar(value)?);
                }
                // Any other scalar of the block is inert: its key and the first character of its value are checked.
                if key.is_empty()
                    || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                    || value.is_empty()
                    || value.starts_with(['[', '{', '!', '&', '*', '|', '>'])
                    || !metadata_keys.insert(key)
                {
                    return fault("unsupported metadata scalar");
                }
            } else {
                return fault("nested YAML requires call or metadata block");
            }
            continue;
        }
        (in_call, metadata_block) = (false, false);
        let Some((key, value)) = line.split_once(':') else { return fault("invalid frontmatter field") };
        let value = value.trim();
        if fields.insert(key, value).is_some() {
            return fault("duplicate frontmatter field");
        }
        match key {
            "name" | "description" | "version" | "license" | "compatibility" | "role" => {}
            "intent" | "goal_key" | "goal_revision" => {}
            // A coding agent's invocation hints: read as inert, never a need and never a step.
            "homepage" | "model" | "argument-hint" | "user-invocable" | "disable-model-invocation" => {}
            "call" if value.is_empty() => in_call = true,
            "call" => {
                let parsed = json_value(value, "call requires a JSON flow-map or three nested fields")?;
                let JsonValue::Object(object) = parsed else { return fault("call must be a map") };
                call_fields = object;
            }
            "metadata" if value.is_empty() => metadata_block = true,
            "metadata" => {
                let metadata = json_object(value, "metadata requires a JSON object")?;
                metadata_version = match metadata.get("version") {
                    None => None,
                    Some(JsonValue::String(version)) if !version.is_empty() => Some(version.clone()),
                    Some(_) => return fault("metadata version must be a string"),
                };
                metadata_requirements(&metadata, &mut needs)?;
            }
            // A JSON array (no expansion, aliases or tags) or a plain delimited list.
            "allowed-tools" | "requires-bins" | "requires-env" | "requires-mcp" => {
                let set = match key {
                    "allowed-tools" => &mut needs.allowed_tools,
                    "requires-bins" => &mut needs.bins,
                    "requires-env" => &mut needs.env,
                    _ => &mut needs.mcp,
                };
                for entry in capability_list(value)? {
                    add_need(set, entry, true)?;
                }
            }
            _ => return fault("unsupported frontmatter field; normalize before import"),
        }
    }
    let scalar = |key: &str| fields.get(key).map(|value| frontmatter_scalar(value)).transpose();
    let role = match scalar("role")?.as_deref() {
        None | Some("knowledge") => FileRole::Knowledge,
        Some("workflow") => FileRole::Workflow,
        Some("callable") => FileRole::Callable,
        Some(_) => return fault("role must be knowledge|workflow|callable"),
    };
    let call = fields
        .contains_key("call")
        .then(|| call_contract(call_fields))
        .transpose()?;
    // The version the file names wins over `metadata.version`; with neither, the content names it.
    let version = match scalar("version")? {
        Some(version) => Some(version),
        None => metadata_version,
    };
    let Some(name) = scalar("name")? else { return fault("missing required frontmatter scalar name") };
    let Some(description) = scalar("description")? else { return fault("missing required frontmatter scalar description") };
    if (role == FileRole::Callable) != call.is_some() {
        return fault("a callable names its call, and only a callable does");
    }
    if text[4 + front.len() + 5..].trim().is_empty() {
        return fault("SKILL.md has no instruction text below its frontmatter");
    }
    let intent = scalar("intent")?
        .map(|why| {
            if why.trim().is_empty() {
                return fault("intent must not be blank");
            }
            bounded(why, DESCRIPTION_MAX_BYTES, "intent is one line of 1 to 4096 bytes")
        })
        .transpose()?;
    let goal_key = fields
        .get("goal_key")
        .map(|key| serde_json::from_str(key).map_err(|_| SkillFileFault("invalid goal_key")))
        .transpose()?;
    let goal_revision = scalar("goal_revision")?
        .map(|revision| {
            serde_json::from_value(JsonValue::String(revision))
                .map_err(|_| SkillFileFault("invalid goal_revision"))
        })
        .transpose()?;
    Ok(SkillFile {
        intent,
        goal_key,
        goal_revision,
        name: bounded(name, NAME_MAX_BYTES, "name is 1 to 256 bytes with no control character")?,
        description: bounded(description, DESCRIPTION_MAX_BYTES, "description is one line of 1 to 4096 bytes")?,
        version: version.map(|version| bounded(version, VERSION_MAX_BYTES, "version is 1 to 128 bytes")).transpose()?,
        role,
        needs,
        call,
    })
}

#[cfg(test)]
#[path = "skill_file_tests.rs"]
mod tests;
