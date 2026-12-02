//! A stand-in for the pack `skills`, which has not landed: its verb `skills.save` with the input and output forms
//! its names file publishes (field order is the form), reading a `SKILL.md` by the rules that file states. It
//! answers as the names file says for a file of the form this pack ships; it is not the `skills` pack.
//!
//! What it reads: the frontmatter between a first line `---` and the next `---`, one `key: value` per line, the keys
//! `name`, `description`, `version`, `role`, `license`, `compatibility`; a key named twice, an unknown key, a nested
//! block, an empty instruction text and the ceilings (1 MiB a file, 64 KiB and 4,096 lines of frontmatter, the
//! bounds of each value) are refused `skills.file_unreadable` or `skills.past_ceiling`. NOT READ by the stand-in:
//! the list keys (`allowed-tools`, `requires-*`) and the `call:` block; it refuses them by name, and no file of this
//! pack names them.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("skills");
pub const SAVE: Name = Name::new("skills.save");
const STATE: Name = Name::new("skills.state");
const ROWS: Name = Name::new("skills.rows");
pub const FILE_UNREADABLE: Name = Name::new("skills.file_unreadable");
pub const PAST_CEILING: Name = Name::new("skills.past_ceiling");

/// The published forms (the names file of `skills`, part 3, `skills.save`).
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

/// The stand-in's declaration: one write verb and the table it keeps its hashes in.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(STATE, STATE, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let (input, output) = (Name::new("skills.form.save_args"), Name::new("skills.form.saved"));
    d.verbs = vec![VerbDecl::write(SAVE, input, output, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS])];
    d.words.error_words = vec![FILE_UNREADABLE, PAST_CEILING];
    d
}

pub struct StandInBody(Declaration);

pub fn body() -> StandInBody {
    StandInBody(declaration())
}

/// The 64 hex digits of a content hash, as `skills` records a skill's hash.
pub fn hex(hash: &ContentHash) -> String {
    hash.0.iter().map(|b| format!("{b:02x}")).collect()
}

const FILE_MOST: usize = 1 << 20;
const FRONTMATTER_MOST: usize = 64 << 10;
const FRONTMATTER_LINES_MOST: usize = 4_096;

fn unreadable(why: String) -> Refusal {
    Refusal::new(FILE_UNREADABLE, why)
}

/// One scalar: bare, in double quotes, or in single quotes (a quote doubled). A bare scalar holding a sign of
/// complex YAML is refused: quote it. A backslash in double quotes is not read by the stand-in.
fn scalar(key: &str, raw: &str) -> Result<String, Refusal> {
    if let Some(inner) = raw.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        if inner.contains('\\') || inner.contains('"') {
            return Err(unreadable(format!("{key}: an escape in double quotes is not read by this stand-in")));
        }
        return Ok(inner.to_string());
    }
    if let Some(inner) = raw.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
        return Ok(inner.replace("''", "'"));
    }
    match raw.chars().find(|c| "&*!{[|>#".contains(*c)) {
        Some(sign) => Err(unreadable(format!("{key}: a bare value holds {sign:?}; quote it"))),
        None => Ok(raw.to_string()),
    }
}

fn bounded(key: &str, value: &str, most: usize) -> Result<(), Refusal> {
    if value.is_empty() || value.len() > most || value.chars().any(char::is_control) {
        return Err(unreadable(format!("{key} is 1 to {most} bytes with no control character")));
    }
    Ok(())
}

/// Reads a `SKILL.md` by the published rules: its frontmatter as (key, value) in file order, or the refusal.
pub fn read_skill_file(file: &str) -> Result<Vec<(String, String)>, Refusal> {
    if file.len() > FILE_MOST {
        return Err(Refusal::new(PAST_CEILING, format!("a skill file is at most {FILE_MOST} bytes")));
    }
    let mut lines = file.split('\n');
    if lines.next() != Some("---") {
        return Err(unreadable("the first line is not ---".into()));
    }
    let (mut fields, mut bytes) = (Vec::<(String, String)>::new(), 0usize);
    loop {
        let Some(line) = lines.next() else { return Err(unreadable("the frontmatter is not closed by ---".into())) };
        if line == "---" {
            break;
        }
        bytes += line.len() + 1;
        if bytes > FRONTMATTER_MOST || fields.len() >= FRONTMATTER_LINES_MOST {
            return Err(Refusal::new(PAST_CEILING, format!("the frontmatter is at most {FRONTMATTER_MOST} bytes and {FRONTMATTER_LINES_MOST} lines")));
        }
        let Some((key, raw)) = line.split_once(':') else { return Err(unreadable(format!("not a `key: value` line: {line:?}"))) };
        let raw = raw.strip_prefix(' ').unwrap_or(raw);
        if fields.iter().any(|(named, _)| named == key) {
            return Err(unreadable(format!("the key {key} is named twice")));
        }
        let value = match key {
            "name" => scalar(key, raw).and_then(|v| bounded(key, &v, 256).map(|()| v))?,
            "description" => scalar(key, raw).and_then(|v| bounded(key, &v, 4_096).map(|()| v))?,
            "version" => scalar(key, raw).and_then(|v| bounded(key, &v, 128).map(|()| v))?,
            "role" => match scalar(key, raw)?.as_str() {
                role @ ("knowledge" | "workflow" | "callable") => role.to_string(),
                other => return Err(unreadable(format!("role {other:?} is none of knowledge, workflow, callable"))),
            },
            "license" | "compatibility" => scalar(key, raw)?,
            "allowed-tools" | "requires-bins" | "requires-env" | "requires-mcp" | "call" | "metadata" => {
                return Err(unreadable(format!("the key {key} is not read by this stand-in")));
            }
            other => return Err(unreadable(format!("the key {other:?} is not one a skill file may name"))),
        };
        fields.push((key.to_string(), value));
    }
    for must in ["name", "description"] {
        if !fields.iter().any(|(key, _)| key == must) {
            return Err(unreadable(format!("the key {must} is missing")));
        }
    }
    if lines.all(|line| line.trim().is_empty()) {
        return Err(unreadable("the instruction text is empty".into()));
    }
    Ok(fields)
}

fn args<T: serde::de::DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let refuse = || unreadable("the arguments do not read as `skills.form.save_args`".into());
    postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| refuse())?.args).map_err(|_| refuse())
}

impl CompiledBody for StandInBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name != &SAVE {
            return Err(unreadable(format!("the stand-in has no verb {name}")));
        }
        let save: SaveArgs = args(input)?;
        let fields = read_skill_file(&save.file)?;
        let skill_name = &fields.iter().find(|(key, _)| key == "name").expect("read above").1;
        let hash = hex(&ContentHash::of(save.file.as_bytes()));
        let key = RowKey::new(STATE, skill_name.as_bytes().to_vec());
        let held = view.get(&key).filter(|row| row.place == cx.place).and_then(|row| row.read::<String>());
        let skill = Id::of(Purpose::new("skills.stand_in_version"), &[skill_name.as_bytes(), hash.as_bytes()]);
        let wrote = held.as_deref() != Some(hash.as_str());
        let batch = if wrote { Batch::new().put(Draft::of(key, STATE, cx.place, &hash)) } else { Batch::new() };
        let saved = Saved { skill, hash, state: SkillState::InUse, wrote, hits: 0 };
        Ok(Answer { output: postcard::to_allocvec(&saved).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
