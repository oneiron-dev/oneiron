//! A small test filler of a tree kind: the pack `trees` keeps trees (an Entity of its own kind) and fills the port
//! `artifacts.kind` for them, as `artifacts`'s own test filler does (its names spelled here, the forms the
//! offering pack's). A tree's versions are made from its label, split at [`THEN`]: version 1 is the part before
//! it, version 2 (when there is one) the part after; each holds the app's manifest at
//! `pack_app_runtime::MANIFEST_PATH`, naming [`HANDLER_PATH`], whose bytes are that part (the handler's code).

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::memory::{EntityBody, EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, BlobHash, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version};
use pack_artifacts::forms::{ArtifactAsked, CarryAsked, Carried, EntryAsked, EntryMade, FileMade, Pinned, TreeEntry, Unit, VersionAsked, VersionSeen};

pub const PACK: Name = Name::new("trees");
/// A tree: the kind the Owner names this pack as the filler of.
pub const TREE: Name = Name::new("trees.tree");
/// Draw a tree from a label (postcard `String`); the answer is its id.
pub const DRAW: Name = Name::new("trees.draw");
/// Where the manifest of every tree names its handler.
pub const HANDLER_PATH: &str = "server/handler.js";
/// What splits a label into the code of version 1 and of version 2.
pub const THEN: &str = "||";
/// A label that starts with this pins a manifest that names no handler.
pub const NO_HANDLER_NAMED: &str = "no handler named";
const EFFECT: Name = Name::new("trees.rows");
const FORM: Name = Name::new("trees.form.any");
const UNREADABLE: Name = Name::new("trees.unreadable");
const PORT: Name = Name::new("artifacts.kind");

/// The entries of the tree drawn from `label`, each path with its bytes, sorted by path.
pub fn tree_of(label: &str) -> Vec<(String, Vec<u8>)> {
    let handler = if label.starts_with(NO_HANDLER_NAMED) { "" } else { HANDLER_PATH };
    vec![(pack_app_runtime::MANIFEST_PATH.to_owned(), format!("{{\"handler\":\"{handler}\"}}").into_bytes()), (HANDLER_PATH.to_owned(), label.as_bytes().to_vec())]
}

/// The handler's code of `version` of the tree drawn from `label`, when the tree has that version.
pub fn code_at(label: &str, version: u64) -> Option<String> {
    let mut parts = label.split(THEN);
    let first = parts.next().map(str::to_owned);
    match version {
        1 => first,
        2 => parts.next().map(str::to_owned),
        _ => None,
    }
}

fn entries() -> Vec<(Name, Name, Name, Name)> {
    let form = |last: &str| Name::parse(&format!("artifacts.form.{last}")).expect("a form's name");
    let of = |last: &str, request: &str, answer: &str| {
        (Name::parse(&format!("trees.fill.{last}")).expect("an entry"), Name::parse(&format!("artifacts.kind.{last}")).expect("an operation"), form(request), form(answer))
    };
    vec![
        of("versions", "artifact_asked", "versions"),
        of("units", "version_asked", "units"),
        of("carry", "carry_asked", "carried"),
        of("file", "version_asked", "file_made"),
        of("pin", "version_asked", "pinned"),
        of("entry", "entry_asked", "entry_made"),
    ]
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(TREE, TABLE_ENTITY, Shape::Entity { document: None })];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    d.verbs = vec![VerbDecl::write(DRAW, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT])];
    d.verbs.extend(entries().into_iter().map(|(entry, operation, request, answer)| VerbDecl::read(entry, request, answer).filling(PORT, operation)));
    d.ports_filled = vec![PORT];
    d.grant_asked.powers = entries().into_iter().map(|(entry, ..)| entry).chain([core_pack_api::decls::grant::powers::READ]).collect();
    d.words.error_words = vec![UNREADABLE];
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: [DRAW].into_iter().collect() }];
    d
}

pub fn body() -> Trees {
    Trees(declaration())
}

pub fn key_of(tree: core_pack_api::base::fingerprint::Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, tree)
}

pub struct Trees(Declaration);

fn encode<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

impl CompiledBody for Trees {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the request of {name} does not read"));
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let done = |output: Vec<u8>| Ok(Answer { output, batch: Batch::new(), ..Answer::default() });
        if name == &DRAW {
            let label: String = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let writer = WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Human }), at: cx.at };
            let new = NewEntity { origin: cx.act.to_stored().to_vec(), place: cx.place, label, fields: Default::default(), level: level::PRIVATE, document: None, source: Source::UserStated, written_from: Vec::new() };
            let (EntityId(tree), batch) = core.memory().put_entity(view, &self.0.kinds[0], &writer, new)?;
            return Ok(Answer { output: encode(&tree), batch, ..Answer::default() });
        }
        let label_of = |artifact: &RowKey| view.get(artifact).filter(|row| row.kind == TREE).and_then(|row| row.read::<EntityBody>()).map(|tree| tree.label).ok_or_else(unreadable);
        let code_of = |artifact: &RowKey, version: u64| label_of(artifact).ok().and_then(|label| code_at(&label, version)).ok_or_else(unreadable);
        let version_asked = || postcard::from_bytes::<VersionAsked>(&args).map_err(|_| unreadable()).and_then(|asked| code_of(&asked.artifact, asked.version).map(|code| (asked, code)));
        match name.as_str().rsplit('.').next().unwrap_or_default() {
            "versions" => {
                let asked: ArtifactAsked = postcard::from_bytes(&args).map_err(|_| unreadable())?;
                let (label, row) = (label_of(&asked.artifact)?, view.get(&asked.artifact).ok_or_else(unreadable)?);
                let seen = |number: u64, code: String| VersionSeen { number, hash: BlobHash::of(code.as_bytes()), bytes: code.len() as u64, before: number.checked_sub(1).filter(|n| *n > 0), made_from: None, name: "tree.txt".into(), media_type: "text/plain".into(), archived: false, writer: row.stamp.who, written: row.stamp.when };
                done(encode(&(1..=2).filter_map(|number| code_at(&label, number).map(|code| seen(number, code))).collect::<Vec<_>>()))
            }
            "units" => done(encode(&Vec::<Unit>::new())),
            "carry" => {
                let _: CarryAsked = postcard::from_bytes(&args).map_err(|_| unreadable())?;
                done(encode(&Carried::Kept))
            }
            "file" => {
                let (_, code) = version_asked()?;
                done(encode(&FileMade { name: "tree.txt".into(), media_type: "text/plain".into(), bytes: code.into_bytes() }))
            }
            "pin" => {
                let (_, code) = version_asked()?;
                let entries = tree_of(&code).into_iter().map(|(path, bytes)| TreeEntry { path, hash: BlobHash::of(&bytes), bytes: bytes.len() as u64 }).collect();
                done(encode(&Pinned::Tree { entries }))
            }
            "entry" => {
                let asked: EntryAsked = postcard::from_bytes(&args).map_err(|_| unreadable())?;
                let bytes = tree_of(&code_of(&asked.artifact, asked.version)?).into_iter().find(|(path, _)| *path == asked.path).map(|(_, bytes)| bytes).ok_or_else(unreadable)?;
                done(encode(&EntryMade { bytes }))
            }
            _ => Err(unreadable()),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
