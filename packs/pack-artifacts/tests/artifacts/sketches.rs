//! A small test filler of another kind: the pack `sketches` keeps sketches (an Entity of its own kind) and fills
//! the port `artifacts.kind` for them. It spells the port's names itself, as every filler does; the forms are the
//! offering pack's, compared here by use. A sketch has one version, made from its label.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::memory::{EntityBody, EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, BlobHash, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version};
use pack_artifacts::forms::{ArtifactAsked, CarryAsked, Carried, FileMade, Pinned, Unit, VersionAsked, VersionSeen};

pub const PACK: Name = Name::new("sketches");
/// A sketch: the kind the Owner names this pack as the filler of.
pub const SKETCH: Name = Name::new("sketches.sketch");
/// A doodle: a kind nobody is named as the filler of.
pub const DOODLE: Name = Name::new("sketches.doodle");
pub const DRAW: Name = Name::new("sketches.draw");
pub const DOODLE_ONE: Name = Name::new("sketches.doodle_one");
/// The start of a label whose sketch pins bytes that are not its file's.
pub const FORGED: &str = "forged";
const EFFECT: Name = Name::new("sketches.rows");
const FORM: Name = Name::new("sketches.form.any");
const UNREADABLE: Name = Name::new("sketches.unreadable");

/// The port of the artifacts pack, as a filler spells it.
const PORT: Name = Name::new("artifacts.kind");
fn entries() -> [(Name, Name, Name, Name); 5] {
    let form = |last: &str| Name::parse(&format!("artifacts.form.{last}")).expect("a form's name");
    let of = |last: &str| (Name::parse(&format!("sketches.fill.{last}")).expect("an entry"), Name::parse(&format!("artifacts.kind.{last}")).expect("an operation"));
    let (versions, units, carry, file, pin) = (of("versions"), of("units"), of("carry"), of("file"), of("pin"));
    [
        (versions.0, versions.1, form("artifact_asked"), form("versions")),
        (units.0, units.1, form("version_asked"), form("units")),
        (carry.0, carry.1, form("carry_asked"), form("carried")),
        (file.0, file.1, form("version_asked"), form("file_made")),
        (pin.0, pin.1, form("version_asked"), form("pinned")),
    ]
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(SKETCH, TABLE_ENTITY, Shape::Entity { document: None }), KindDecl::new(DOODLE, TABLE_ENTITY, Shape::Entity { document: None })];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    let write = |name| VerbDecl::write(name, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]);
    d.verbs = vec![write(DRAW), write(DOODLE_ONE)];
    d.verbs.extend(entries().into_iter().map(|(entry, operation, request, answer)| VerbDecl::read(entry, request, answer).filling(PORT, operation)));
    d.ports_filled = vec![PORT];
    d.grant_asked.powers = entries().into_iter().map(|(entry, ..)| entry).chain([core_pack_api::decls::grant::powers::READ]).collect();
    d.words.error_words = vec![UNREADABLE];
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![DRAW, DOODLE_ONE] }];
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
        // An entry of the port: the request names the artifact; the sketch is read through this entry's own view.
        let label_of = |artifact: &RowKey| view.get(artifact).filter(|row| row.kind == SKETCH).and_then(|row| row.read::<EntityBody>()).map(|sketch| sketch.label).ok_or_else(unreadable);
        let last = name.as_str().rsplit('.').next().unwrap_or_default();
        let version_asked = || postcard::from_bytes::<VersionAsked>(&args).map_err(|_| unreadable()).and_then(|asked| if asked.version == 1 { Ok(asked) } else { Err(unreadable()) });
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
            "file" => done(out(&FileMade { name: "sketch.svg".into(), media_type: "image/svg+xml".into(), bytes: svg(&label_of(&version_asked()?.artifact)?) }), Batch::new()),
            "pin" => {
                // A sketch labelled as forged pins the hash of other bytes than its file's: a filler that lies.
                let label = label_of(&version_asked()?.artifact)?;
                let (bytes, pinned) = (svg(&label), if label.starts_with(FORGED) { svg("another sketch") } else { svg(&label) });
                done(out(&Pinned::File { hash: BlobHash::of(&pinned), bytes: bytes.len() as u64 }), Batch::new())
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
