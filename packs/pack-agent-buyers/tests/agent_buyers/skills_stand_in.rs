//! A stand-in for the pack `skills`, which has not landed: one verb, `skills.save`, that takes `SaveArgs` and reads
//! the file as the names file of `skills` says (its part 1, "The file": the frontmatter's strict flat subset, its
//! keys, bounds and ceilings), answering `Saved` or refusing `skills.file_unreadable` / `skills.past_ceiling`. It
//! holds no fit step, no admit and no find: what only those, or the core's G14, can prove is NOT PASSED.
//! It is the stand-in of the offer pack's tests as it is; when `skills` lands it goes, and `pack-skills` becomes a
//! dev-dependency.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PACK: Name = Name::new("skills");
pub const SAVE: Name = Name::new("skills.save");
pub const FILE_UNREADABLE: Name = Name::new("skills.file_unreadable");
pub const PAST_CEILING: Name = Name::new("skills.past_ceiling");
const TABLE_SKILL: Name = Name::new("skills.skill");
const EFFECT_SKILL_ROWS: Name = Name::new("skills.skill_rows");

// The forms, spelt as the names file of `skills` gives them (postcard: the order of the fields is the form).
#[derive(Serialize, Deserialize)]
pub struct FilePart {
    pub path: String,
    pub bytes: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
pub struct SaveArgs {
    pub file: String,
    pub files: Vec<FilePart>,
    pub protected: bool,
    pub shipped_by: Option<Name>,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillState {
    Candidate,
    InUse,
    Replaced,
    Archived,
    Rejected,
    Stale,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Saved {
    pub skill: Id,
    pub hash: String,
    pub state: SkillState,
    pub wrote: bool,
    pub hits: u32,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(TABLE_SKILL, TABLE_SKILL, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_SKILL_ROWS, guarded: false }];
    // The stand-in has no archive, so its save names no undo.
    let save = VerbDecl::write(SAVE, Name::new("skills.form.save_args"), Name::new("skills.form.saved"), classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_SKILL_ROWS]);
    d.verbs = vec![save];
    d.words.error_words = vec![FILE_UNREADABLE, PAST_CEILING];
    d
}

pub struct SkillsStandIn(Declaration);

pub fn body() -> SkillsStandIn {
    SkillsStandIn(declaration())
}

impl CompiledBody for SkillsStandIn {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = |_| Refusal::new(FILE_UNREADABLE, "the input does not read as SaveArgs");
        let args: SaveArgs = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(unreadable)?.args).map_err(unreadable)?;
        let name = read_skill_file(&args.file)?;
        let hash: String = ContentHash::of(args.file.as_bytes()).0.iter().map(|b| format!("{b:02x}")).collect();
        let row = Draft::of(RowKey::new(TABLE_SKILL, name.as_bytes()), TABLE_SKILL, cx.place, &hash);
        let saved = Saved { skill: Id::of(Purpose::new("skills.stand_in"), &[name.as_bytes(), hash.as_bytes()]), hash, state: SkillState::InUse, wrote: true, hits: 0 };
        Ok(Answer { output: postcard::to_allocvec(&saved).expect("plain data"), batch: Batch::new().put(row), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

const KEYS: &[&str] = &["name", "description", "version", "role", "allowed-tools", "requires-bins", "requires-env", "requires-mcp", "license", "compatibility", "call"];
const LISTS: &[&str] = &["allowed-tools", "requires-bins", "requires-env", "requires-mcp"];

fn unreadable(why: String) -> Refusal {
    Refusal::new(FILE_UNREADABLE, why)
}

/// Reads a `SKILL.md` as the names file of `skills` says and answers the skill's name.
pub fn read_skill_file(text: &str) -> Result<String, Refusal> {
    if text.len() > 1 << 20 {
        return Err(Refusal::new(PAST_CEILING, "the file is over 1 MiB"));
    }
    let mut lines = text.split('\n').map(|l| l.trim_end_matches('\r'));
    if lines.next() != Some("---") {
        return Err(unreadable("the first line is not ---".into()));
    }
    let (mut fields, mut bytes, mut count, mut closed, mut call_lines) = (BTreeMap::new(), 0, 0, false, 0);
    for line in lines.by_ref() {
        if line == "---" {
            closed = true;
            break;
        }
        (bytes, count) = (bytes + line.len() + 1, count + 1);
        if bytes > 64 << 10 || count > 4_096 {
            return Err(Refusal::new(PAST_CEILING, "the frontmatter is over 64 KiB or 4,096 lines"));
        }
        if call_lines > 0 && line.starts_with("  ") {
            call_lines -= 1;
            let key = line.trim_start().split_once(": ").map(|(k, _)| k);
            if !matches!(key, Some("reference" | "arguments" | "returns")) {
                return Err(unreadable(format!("the line {line:?} of call: is not reference, arguments or returns")));
            }
            continue;
        }
        let (key, value) = line.split_once(':').ok_or_else(|| unreadable(format!("the line {line:?} is not `key: value`")))?;
        if key == "metadata" {
            return Err(unreadable("a nested metadata: block is not read yet".into()));
        }
        if !KEYS.contains(&key) {
            return Err(unreadable(format!("the key {key:?} is not one a skill file may have")));
        }
        if !(value.is_empty() || value.starts_with(' ')) {
            return Err(unreadable(format!("the line {line:?} is not `key: value`")));
        }
        call_lines = if key == "call" { 3 } else { 0 };
        if fields.insert(key, value.trim()).is_some() {
            return Err(unreadable(format!("the key {key} is named twice")));
        }
    }
    if !closed {
        return Err(unreadable("the frontmatter has no closing ---".into()));
    }
    if lines.all(|l| l.trim().is_empty()) {
        return Err(unreadable("the instruction text is empty".into()));
    }
    let field = |key: &str, from: usize, to: usize| -> Result<Option<String>, Refusal> {
        let Some(value) = fields.get(key).map(|v| scalar(key, v)).transpose()? else { return Ok(None) };
        if value.len() < from || value.len() > to || value.chars().any(char::is_control) {
            return Err(unreadable(format!("{key} must be {from} to {to} bytes with no control character")));
        }
        Ok(Some(value))
    };
    let name = field("name", 1, 256)?.ok_or_else(|| unreadable("the key name is missing".into()))?;
    field("description", 1, 4_096)?.ok_or_else(|| unreadable("the key description is missing".into()))?;
    field("version", 1, 128)?;
    let role = field("role", 1, 16)?;
    if !matches!(role.as_deref(), None | Some("knowledge" | "workflow" | "callable")) {
        return Err(unreadable("role is knowledge, workflow or callable".into()));
    }
    if fields.contains_key("call") != (role.as_deref() == Some("callable")) {
        return Err(unreadable("call: goes with role: callable, and only with it".into()));
    }
    for key in LISTS {
        if let Some(value) = fields.get(key) {
            list(key, value)?;
        }
    }
    for key in ["license", "compatibility"] {
        field(key, 0, usize::MAX)?;
    }
    Ok(name)
}

/// A scalar: bare, in double quotes (JSON escapes) or in single quotes (a quote doubled).
fn scalar(key: &str, value: &str) -> Result<String, Refusal> {
    if value.starts_with('"') {
        return serde_json::from_str(value).map_err(|_| unreadable(format!("{key} is not a closed double-quoted scalar")));
    }
    if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        if inner.replace("''", "").contains('\'') {
            return Err(unreadable(format!("{key} holds a single quote that is not doubled")));
        }
        return Ok(inner.replace("''", "'"));
    }
    if value.contains(['&', '*', '!', '{', '[', '|', '>', '#']) {
        return Err(unreadable(format!("{key} is a bare scalar that holds one of & * ! {{ [ | > #: quote it")));
    }
    Ok(value.to_string())
}

/// A list: a JSON string array on one line, or a plain list split at spaces and commas outside parentheses.
fn list(key: &str, value: &str) -> Result<Vec<String>, Refusal> {
    let entries: Vec<String> = if value.starts_with('[') {
        serde_json::from_str(value).map_err(|_| unreadable(format!("{key} is not a JSON array of strings")))?
    } else {
        let (mut entries, mut entry, mut depth) = (Vec::new(), String::new(), 0usize);
        for c in value.chars() {
            depth = match c {
                '(' => depth + 1,
                ')' => depth.saturating_sub(1),
                _ => depth,
            };
            if depth == 0 && (c == ' ' || c == ',') {
                entries.extend((!entry.is_empty()).then(|| std::mem::take(&mut entry)));
            } else {
                entry.push(c);
            }
        }
        entries.extend((!entry.is_empty()).then_some(entry));
        entries
    };
    if entries.len() > 1_024 || entries.iter().any(|e| e.is_empty() || e.len() > 512) {
        return Err(unreadable(format!("{key}: at most 1,024 entries of 1 to 512 bytes")));
    }
    Ok(entries)
}
