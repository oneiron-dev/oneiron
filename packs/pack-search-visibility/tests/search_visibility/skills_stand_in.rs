//! A STAND-IN of the pack `skills`, which has not landed: small, and answering as its published names say (the
//! fan-out's names file of `skills`, part 1 "The form of a skill file" and the verb `skills.save`). Its one verb
//! reads a `SKILL.md` by the published form and refuses one that does not read with `skills.file_unreadable`, the
//! reason naming what failed; it keeps one row per file, keyed by the file's hash, and answers `Saved` with that
//! hash. NOT here: its find, its fit step, its states (it answers `Candidate`), a callable's `call:` block (refused
//! by name), the files beside `SKILL.md`. When `skills` lands, the test names it instead.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("skills");
pub const SAVE: Name = Name::new("skills.save");
pub const FILE_UNREADABLE: Name = Name::new("skills.file_unreadable");
const KIND_SAVED: Name = Name::new("skills.saved");
const EFFECT_SKILL_ROWS: Name = Name::new("skills.skill_rows");
const STAND_IN: Purpose = Purpose::new("skills.stand_in");

/// The published forms, field by field in the published order (postcard: the order is the form).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FilePart {
    pub path: String,
    pub bytes: Vec<u8>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SaveArgs {
    pub file: String,
    pub files: Vec<FilePart>,
    pub protected: bool,
    pub shipped_by: Option<Name>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillState {
    Candidate,
    InUse,
    Replaced,
    Archived,
    Rejected,
    Stale,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Saved {
    pub skill: Id,
    pub hash: String,
    pub state: SkillState,
    pub wrote: bool,
    pub hits: u32,
}

/// The published ceilings of a `SKILL.md`.
const MOST_FILE_BYTES: usize = 1 << 20;
const MOST_FRONTMATTER_BYTES: usize = 64 << 10;
const MOST_FRONTMATTER_LINES: usize = 4_096;
const LIST_KEYS: [&str; 4] = ["allowed-tools", "requires-bins", "requires-env", "requires-mcp"];
const SCALAR_KEYS: [&str; 6] = ["name", "description", "version", "role", "license", "compatibility"];

/// The skill's name, when `text` reads by the published form; else what failed.
pub fn read_skill_file(text: &str) -> Result<String, String> {
    if text.len() > MOST_FILE_BYTES {
        return Err("the file is over 1 MiB".into());
    }
    let mut lines = text.split('\n');
    if lines.next() != Some("---") {
        return Err("the first line is not ---".into());
    }
    let (mut fields, mut bytes, mut closed) = (std::collections::BTreeMap::<&str, String>::new(), 0, false);
    for line in lines.by_ref() {
        if line == "---" {
            closed = true;
            break;
        }
        bytes += line.len() + 1;
        if bytes > MOST_FRONTMATTER_BYTES || fields.len() >= MOST_FRONTMATTER_LINES {
            return Err("the frontmatter is past its ceiling".into());
        }
        let (key, raw) = line.split_once(':').ok_or_else(|| format!("the line {line:?} is not key: value"))?;
        let value = if LIST_KEYS.contains(&key) {
            read_list(raw.trim())?
        } else if SCALAR_KEYS.contains(&key) {
            read_scalar(raw.trim())?
        } else {
            return Err(format!("the key {key:?} is not read"));
        };
        if fields.insert(key, value).is_some() {
            return Err(format!("the key {key:?} is named twice"));
        }
    }
    if !closed || lines.collect::<Vec<_>>().join("\n").trim().is_empty() {
        return Err("no closing --- or no instruction text".into());
    }
    let name = fields.get("name").ok_or("no name")?;
    let ok = |key: &str, most: usize| fields.get(key).is_none_or(|v| !v.is_empty() && v.len() <= most && !v.chars().any(char::is_control));
    if name.is_empty() || !ok("name", 256) || !fields.contains_key("description") || !ok("description", 4_096) || !ok("version", 128) {
        return Err("a name, a description or a version is out of its bounds".into());
    }
    if fields.get("role").is_some_and(|r| !["knowledge", "workflow", "callable"].contains(&r.as_str())) {
        return Err("the role is not knowledge, workflow or callable".into());
    }
    Ok(name.clone())
}

/// A scalar: bare, in double quotes or in single quotes; a bare one holding a sign of complex YAML is refused.
fn read_scalar(raw: &str) -> Result<String, String> {
    if let Some(inner) = raw.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        return Ok(inner.to_string());
    }
    if let Some(inner) = raw.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
        return Ok(inner.replace("''", "'"));
    }
    match raw.chars().find(|c| "&*!{[|>#".contains(*c)) {
        Some(sign) => Err(format!("a bare scalar holds {sign:?}: quote it")),
        None => Ok(raw.to_string()),
    }
}

/// A list: a JSON array of strings on one line, or a plain list split at spaces and commas.
fn read_list(raw: &str) -> Result<String, String> {
    let entries: Vec<String> = match raw.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        Some(inner) => inner
            .split(',')
            .map(|e| e.trim().strip_prefix('"').and_then(|e| e.strip_suffix('"')).map(str::to_string).ok_or(format!("the entry {e:?} is not a JSON string")))
            .collect::<Result<_, _>>()?,
        None => raw.split([' ', ',']).filter(|e| !e.is_empty()).map(str::to_string).collect(),
    };
    if entries.len() > 1_024 || entries.iter().any(|e| e.is_empty() || e.len() > 512) {
        return Err("a list is past its bounds".into());
    }
    Ok(entries.join(","))
}

pub struct SkillsStandIn {
    declaration: Declaration,
}

/// The stand-in's declaration and body: hand both to `Build::with_pack`, and the declaration to `Vault::install`.
pub fn skills_stand_in() -> (Declaration, SkillsStandIn) {
    let mut d = Declaration::new(PACK, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_SAVED, KIND_SAVED, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_SKILL_ROWS, guarded: false }];
    d.verbs = vec![VerbDecl::write(SAVE, Name::new("skills.form.save_args"), Name::new("skills.form.saved"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[EFFECT_SKILL_ROWS])];
    d.words.error_words.push(FILE_UNREADABLE);
    (d.clone(), SkillsStandIn { declaration: d })
}

impl CompiledBody for SkillsStandIn {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input).ok().and_then(|frame| postcard::from_bytes::<SaveArgs>(&frame.args).ok());
        let args = args.ok_or_else(|| Refusal::new(FILE_UNREADABLE, "the input is not skills.form.save_args"))?;
        let name = read_skill_file(&args.file).map_err(|why| Refusal::new(FILE_UNREADABLE, why))?;
        let hash = ContentHash::of(args.file.as_bytes());
        let hex = core_pack_api::base::hex::encode(&hash.0);
        let key = RowKey::new(KIND_SAVED, hash.0.to_vec());
        let wrote = view.get(&key).is_none();
        let batch = if wrote { Batch::new().put(Draft::of(key, KIND_SAVED, cx.place, &name)) } else { Batch::new() };
        let saved = Saved { skill: Id::of(STAND_IN, &[name.as_bytes(), &hash.0]), hash: hex, state: SkillState::Candidate, wrote, hits: 0 };
        Ok(Answer { output: postcard::to_allocvec(&saved).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
