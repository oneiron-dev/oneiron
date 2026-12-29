//! A small test filler of another kind: the pack `sketches` keeps sketches (an Entity of its own kind) and fills
//! the port `artifacts.kind` for them. It spells the port's names itself, as every filler does; the forms are the
//! offering pack's, compared here by use. A sketch has one version, made from its label. A sketch whose label holds
//! [`TREE`] pins a tree of two entries (a manifest and a handler) and fills the port's `entry` for it.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::memory::{EntityBody, EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, BlobHash, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, RolePreset, Undo, VerbDecl, Version};
use pack_artifacts::forms::{ArtifactAsked, CarryAsked, Carried, EntryAsked, EntryMade, FileMade, Pinned, TreeEntry, Unit, VersionAsked, VersionSeen};

pub const PACK: Name = Name::new("sketches");
/// A sketch: the kind the Owner names this pack as the filler of.
pub const SKETCH: Name = Name::new("sketches.sketch");
/// A doodle: a kind nobody is named as the filler of.
pub const DOODLE: Name = Name::new("sketches.doodle");
pub const DRAW: Name = Name::new("sketches.draw");
pub const DOODLE_ONE: Name = Name::new("sketches.doodle_one");
/// A read whose body asks `artifacts.admits` inside its caller's act, with the arguments it was given.
pub const ASK_ADMITS: Name = Name::new("sketches.ask_admits");
/// The start of a label whose sketch pins bytes that are not its file's.
pub const FORGED: &str = "forged";
/// A word in a label whose sketch pins a tree; a forged one's entry is not the bytes its tree names.
pub const TREE: &str = "tree";

/// Words in a label whose sketch has a version 2: it pins a file (the svg of the label and " v2"), or another tree
/// (the tree of the label and " v2"). Every other sketch has one version.
pub const THEN_A_FILE: &str = "then a file";
pub const THEN_ANOTHER_TREE: &str = "then another tree";
/// Words in a label whose tree holds one more entry, at a path of 4,096 bytes or of 4,097.
pub const PATH_AT_THE_BOUND: &str = "path at the bound";
pub const PATH_PAST_THE_BOUND: &str = "path past the bound";
/// Words in a label whose tree holds 300 more entries, named in an order that is not their paths' order.
pub const THREE_HUNDRED_ENTRIES: &str = "three hundred entries";
/// Words in a label whose tree names 100,001 entries in all: one past the ceiling of a pinned tree.
pub const PAST_THE_CEILING: &str = "past the ceiling";

/// The label a version of a sketch is made from.
pub fn label_at(label: &str, version: u64) -> String {
    if version == 2 { format!("{label} v2") } else { label.to_owned() }
}

/// Marker whose prefix goes into `manifest.json` while the full label goes into `src/handler.js`.
pub const HANDLER_ONLY: &str = " handler-only:";

/// The entries of a tree sketch, each path with its bytes: a manifest that names the handler, and the handler.
pub fn tree_of(label: &str) -> Vec<(String, Vec<u8>)> {
    let manifest_of = label.split_once(HANDLER_ONLY).map_or(label, |(head, _)| head);
    let manifest = format!("{{\"handler\":\"src/handler.js\",\"of\":\"{manifest_of}\"}}");
    let handler = format!("export default () => \"{label}\";");
    let mut entries: Vec<(String, Vec<u8>)> = vec![
        ("manifest.json".into(), manifest.into_bytes()),
        ("src/handler.js".into(), handler.into_bytes()),
    ];
    if let Some(bytes) = [(PATH_AT_THE_BOUND, 4096), (PATH_PAST_THE_BOUND, 4097)].into_iter().find(|(word, _)| label.contains(word)).map(|(_, bytes)| bytes) {
        entries.push(("p".repeat(bytes), b"an entry at a long path".to_vec()));
    }
    if label.contains(THREE_HUNDRED_ENTRIES) {
        // 7 and 300 share no factor: every path from e/000 to e/299 once, out of order.
        entries.extend((0..300).map(|n| (format!("e/{:03}", (n * 7) % 300), format!("entry {n}").into_bytes())));
    }
    if label.contains(PAST_THE_CEILING) {
        entries.extend((0..99_999).map(|n| (format!("c/{n}"), b"c".to_vec())));
    }
    entries
}
const EFFECT: Name = Name::new("sketches.rows");
const FORM: Name = Name::new("sketches.form.any");
const UNREADABLE: Name = Name::new("sketches.unreadable");

/// The port of the artifacts pack, as a filler spells it.
const PORT: Name = Name::new("artifacts.kind");
fn entries() -> [(Name, Name, Name, Name); 6] {
    let form = |last: &str| Name::parse(&format!("artifacts.form.{last}")).expect("a form's name");
    let of = |last: &str| (Name::parse(&format!("sketches.fill.{last}")).expect("an entry"), Name::parse(&format!("artifacts.kind.{last}")).expect("an operation"));
    let (versions, units, carry, file, pin, entry) = (of("versions"), of("units"), of("carry"), of("file"), of("pin"), of("entry"));
    [
        (versions.0, versions.1, form("artifact_asked"), form("versions")),
        (units.0, units.1, form("version_asked"), form("units")),
        (carry.0, carry.1, form("carry_asked"), form("carried")),
        (file.0, file.1, form("version_asked"), form("file_made")),
        (pin.0, pin.1, form("version_asked"), form("pinned")),
        (entry.0, entry.1, form("entry_asked"), form("entry_made")),
    ]
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(SKETCH, TABLE_ENTITY, Shape::Entity { document: None }), KindDecl::new(DOODLE, TABLE_ENTITY, Shape::Entity { document: None })];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    let write = |name| VerbDecl::write(name, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]);
    d.verbs = vec![write(DRAW), write(DOODLE_ONE), VerbDecl::read(ASK_ADMITS, FORM, FORM)];
    d.verbs.extend(entries().into_iter().map(|(entry, operation, request, answer)| VerbDecl::read(entry, request, answer).filling(PORT, operation)));
    d.ports_filled = vec![PORT];
    d.grant_asked.powers = entries().into_iter().map(|(entry, ..)| entry).chain([core_pack_api::decls::grant::powers::READ, pack_artifacts::verbs::ADMITS]).collect();
    d.words.error_words = vec![UNREADABLE];
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![DRAW, DOODLE_ONE, ASK_ADMITS] }];
    d
}

pub fn body() -> Sketches {
    Sketches(declaration())
}

pub struct Sketches(Declaration);

/// The file a sketch is exported as.
pub fn svg(label: &str) -> Vec<u8> {
    format!("<svg><title>{label}</title></svg>").into_bytes()
}

pub fn key_of(sketch: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, sketch)
}

impl CompiledBody for Sketches {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the request of {name} does not read"));
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let done = |output: Vec<u8>, batch: Batch| Ok(Answer { output, batch, ..Answer::default() });
        let out = |value: &dyn erased::Encode| value.encode();
        if name == &DRAW || name == &DOODLE_ONE {
            let label: String = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let kind = self.0.kinds.iter().find(|kind| kind.name == if name == &DRAW { SKETCH } else { DOODLE }).expect("declared");
            let writer = WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Human }), at: cx.at };
            let new = NewEntity { origin: cx.act.to_stored().to_vec(), place: cx.place, label, fields: Default::default(), level: level::PRIVATE, document: None, source: Source::UserStated, written_from: Vec::new() };
            let (EntityId(sketch), batch) = core.memory().put_entity(view, kind, &writer, new)?;
            return done(out(&sketch), batch);
        }
        if name == &ASK_ADMITS {
            // The inner act acts at the call's place with the caller's own arguments; its actor is the Gate's to prove.
            let inner = ActInput { args, ..ActInput::default() };
            return match core.call_verb(&pack_artifacts::verbs::ADMITS, &inner.encode()) {
                InnerCall::Done(output) => done(output, Batch::new()),
                InnerCall::Refused(refusal) => Err(refusal),
                _ => Err(unreadable()),
            };
        }
        // An entry of the port: the request names the artifact; the sketch is read through this entry's own view.
        let label_of = |artifact: &RowKey| view.get(artifact).filter(|row| row.kind == SKETCH).and_then(|row| row.read::<EntityBody>()).map(|sketch| sketch.label).ok_or_else(unreadable);
        let last = name.as_str().rsplit('.').next().unwrap_or_default();
        let second = |artifact: &RowKey| label_of(artifact).is_ok_and(|label| label.contains(THEN_A_FILE) || label.contains(THEN_ANOTHER_TREE));
        let version_asked = || postcard::from_bytes::<VersionAsked>(&args).map_err(|_| unreadable()).and_then(|asked| if asked.version == 1 || (asked.version == 2 && second(&asked.artifact)) { Ok(asked) } else { Err(unreadable()) });
        match last {
            "versions" => {
                let asked: ArtifactAsked = postcard::from_bytes(&args).map_err(|_| unreadable())?;
                let (label, row) = (label_of(&asked.artifact)?, view.get(&asked.artifact).ok_or_else(unreadable)?);
                // A forged sketch's version names the hash of other bytes than its file's, as its pin does.
                let (bytes, named) = (svg(&label), if label.starts_with(FORGED) { svg("another sketch") } else { svg(&label) });
                let one = VersionSeen { number: 1, hash: BlobHash::of(&named), bytes: bytes.len() as u64, before: None, made_from: None, name: "sketch.svg".into(), media_type: "image/svg+xml".into(), archived: false, writer: row.stamp.who, written: row.stamp.when };
                done(out(&vec![one]), Batch::new())
            }
            "units" => done(out(&Vec::<Unit>::new()), Batch::new()),
            "carry" => {
                let _: CarryAsked = postcard::from_bytes(&args).map_err(|_| unreadable())?;
                done(out(&Carried::Kept), Batch::new())
            }
            "file" => {
                let asked = version_asked()?;
                done(out(&FileMade { name: "sketch.svg".into(), media_type: "image/svg+xml".into(), bytes: svg(&label_at(&label_of(&asked.artifact)?, asked.version)) }), Batch::new())
            }
            "pin" => {
                // A sketch labelled as forged pins the hash of other bytes than its file's: a filler that lies.
                let asked = version_asked()?;
                let first = label_of(&asked.artifact)?;
                let label = label_at(&first, asked.version);
                if label.contains(TREE) && !(asked.version == 2 && first.contains(THEN_A_FILE)) {
                    let entries = tree_of(&label).into_iter().map(|(path, bytes)| TreeEntry { path, hash: BlobHash::of(&bytes), bytes: bytes.len() as u64 }).collect();
                    return done(out(&Pinned::Tree { entries }), Batch::new());
                }
                let (bytes, pinned) = (svg(&label), if label.starts_with(FORGED) { svg("another sketch") } else { svg(&label) });
                done(out(&Pinned::File { hash: BlobHash::of(&pinned), bytes: bytes.len() as u64 }), Batch::new())
            }
            "entry" => {
                // A forged tree's entry is other bytes than the ones its tree names: a filler that lies. A tree past
                // the ceiling has no entry this filler answers: an entry asked of it is refused.
                let asked: EntryAsked = postcard::from_bytes(&args).map_err(|_| unreadable())?;
                if label_of(&asked.artifact).is_ok_and(|label| label.contains(PAST_THE_CEILING)) {
                    return Err(unreadable());
                }
                let label = label_of(&asked.artifact).ok().filter(|label| label.contains(TREE) && (asked.version == 1 || label.contains(THEN_ANOTHER_TREE))).map(|label| label_at(&label, asked.version)).ok_or_else(unreadable)?;
                let bytes = tree_of(&label).into_iter().find(|(path, _)| *path == asked.path).map(|(_, bytes)| bytes).ok_or_else(unreadable)?;
                done(out(&EntryMade { bytes: if label.starts_with(FORGED) { b"another handler".to_vec() } else { bytes } }), Batch::new())
            }
            _ => Err(unreadable()),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Postcard for a value behind a reference to a trait object, so one closure encodes every answer.
mod erased {
    pub trait Encode {
        fn encode(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Encode for T {
        fn encode(&self) -> Vec<u8> {
            postcard::to_allocvec(self).expect("plain data")
        }
    }
}
