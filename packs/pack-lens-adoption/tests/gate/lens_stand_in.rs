//! A small pack in the place of `lens` (which has not landed), answering as lens' published names say: a version
//! is an entity of Memory's of the kind `lens.lens` whose text document is the JSON of a `LensFile`; `lens.export`
//! takes `ExportArgs`; `lens.render` takes `RenderArgs` and answers `Rendered`; the port `lens.live` is asked in
//! `LiveRequest` and answered in `LiveAnswer`. A tree is JSON text modelled on the old wire's `GeneratedLens`
//! (`kit_version`, `apps_contract_version`, `root`; a node's `atom` names its `kind`): this pack reads the kinds, the
//! handles and the two versions from it and validates nothing else of the wire. The fingerprint is over the reads,
//! the handles pointed at and the actions, each sorted, as lens publishes it; the structure over the atom kinds and
//! handles (no text, no node id). `lens.export` names the proposer: the writer of the version's row. It ships one file, for the slot the
//! tests use; `Rendered::render` is the drawn file's tree, and no read verb of a file is called (none is installed).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::memory::{EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, DocumentForm, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, PortCall, PortDecl, PortOperation, Reach, RolePreset,
    Undo, VerbDecl, Version, read_input,
};
use pack_lens_adoption::forms::{AtomCount, Checked, ExportArgs, Exported, LensFile, LiveAnswer, LiveRequest, Proposed, Slot};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("lens");
pub const CHECK: Name = Name::new("lens.check");
pub const PROPOSE: Name = Name::new("lens.propose");
pub const EXPORT: Name = Name::new("lens.export");
pub const RENDER: Name = Name::new("lens.render");
pub const KIND_LENS: Name = Name::new("lens.lens");
const WITHDRAW: Name = Name::new("lens.withdraw");
const LIVE_PORT: Name = Name::new("lens.live");
const LIVE_VERSION: Name = Name::new("lens.live.version");
const ROWS: Name = Name::new("lens.rows");
const UNKNOWN_ATOM: Name = Name::new("lens.unknown_atom");
const TREE_REFUSED: Name = Name::new("lens.tree_refused");
const NO_SUCH: Name = Name::new("lens.no_such");
const UNREADABLE: Name = Name::new("lens.input_unreadable");
const FINGERPRINT: Purpose = Purpose::new("lens.fingerprint");
/// The leaf text of a version this stand-in exports with no proposer.
pub const NO_PROPOSER: &str = "stored before a proposer was named";
pub const KIT_VERSION: u16 = 3;
pub const APPS_CONTRACT_VERSION: u16 = 1;
/// Atom kinds of the old wire's kit (`GENERATED_LENS_ATOM_KINDS`), the ones these tests draw with.
const KIT: [&str; 4] = ["sheet", "ledger_row", "slip", "text_block"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderWhat {
    Version(Id),
    Slot(Slot),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderArgs {
    pub what: RenderWhat,
    pub surface: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderSource {
    Named,
    Live,
    Shipped,
    Default,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadAnswer {
    pub handle: String,
    pub verb: Name,
    pub output: Option<Vec<u8>>,
    pub refused: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locator {
    Whole,
    TextSpan { from: u64, to: u64 },
    InForm { form: Name, bytes: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LensRef {
    pub row: RowKey,
    pub locator: Locator,
    pub pinned: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtomRef {
    pub atom: String,
    pub reference: LensRef,
}

/// What `lens.render` answers (lens' `lens.form.rendered`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rendered {
    pub source: RenderSource,
    pub version: Option<Id>,
    pub fingerprint: Id,
    pub render: String,
    pub reads: Vec<ReadAnswer>,
    pub withheld: u32,
    pub refs: Vec<AtomRef>,
    pub lowered: u32,
}

/// A tree as JSON text: a sheet whose children are the atoms named, each bound to `handle`, with `text` in a leaf.
pub fn tree_of(kit: u16, apps: u16, atoms: &[&str], handle: &str, text: &str) -> String {
    let children: Vec<serde_json::Value> =
        atoms.iter().enumerate().map(|(n, kind)| serde_json::json!({ "id": format!("n{n}"), "atom": { "kind": kind, "handle": handle, "text": text } })).collect();
    serde_json::json!({ "kit_version": kit, "apps_contract_version": apps, "root": { "id": "root", "atom": { "kind": "sheet" }, "children": children } }).to_string()
}

pub fn tree(atoms: &[&str], text: &str) -> String {
    tree_of(KIT_VERSION, APPS_CONTRACT_VERSION, atoms, "notes", text)
}

/// The file the pack `notes` ships for its view `inbox`, as this stand-in holds it.
pub fn shipped(slot: &Slot) -> Option<LensFile> {
    (slot.pack.as_str() == "notes" && slot.view == "inbox").then(|| LensFile { slot: slot.clone(), tree: tree(&["text_block"], "shipped"), reads: Vec::new(), actions: Vec::new(), intent: String::new() })
}

fn lens_kind() -> KindDecl {
    let mut kind = KindDecl::new(KIND_LENS, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    kind.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    kind
}

pub fn declaration() -> Declaration {
    let form = |name: &'static str| Name::new(name);
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![lens_kind()];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.ports_offered = vec![
        PortDecl::new(LIVE_PORT, form("lens.form.live_request"), form("lens.form.live_answer")).with(PortOperation::new(LIVE_VERSION, Reach::Inside, form("lens.form.live_request"), form("lens.form.live_answer"))),
    ];
    let propose = VerbDecl::write(PROPOSE, form("lens.form.file"), form("lens.form.proposed"), classes::REVERSIBLE_WORK, Undo::ByVerb { verb: WITHDRAW }, &[ROWS]);
    let withdraw = VerbDecl::write(WITHDRAW, form("lens.form.version_args"), form("lens.form.withdrawn"), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.verbs = vec![
        VerbDecl::read(CHECK, form("lens.form.file"), form("lens.form.checked")),
        VerbDecl { place: PlaceFrom::Input, ..propose },
        withdraw,
        VerbDecl::read(EXPORT, form("lens.form.export_args"), form("lens.form.exported")),
        VerbDecl::read(RENDER, form("lens.form.render_args"), form("lens.form.rendered")).calling(LIVE_PORT, LIVE_VERSION),
    ];
    d.words.error_words = vec![UNKNOWN_ATOM, TREE_REFUSED, NO_SUCH, UNREADABLE];
    let all = vec![CHECK, PROPOSE, WITHDRAW, EXPORT, RENDER];
    d.words.role_presets = [roles::ADMIN, roles::MEMBER, roles::DELEGATE].into_iter().map(|role| RolePreset { role, powers: all.clone() }).collect();
    d.grant_asked.powers.insert(core_pack_api::decls::grant::powers::READ);
    d
}

/// The atom kinds and the handles of a tree, in the tree's order.
fn atoms_of(node: &serde_json::Value, kinds: &mut Vec<String>, handles: &mut Vec<String>) {
    if let Some(kind) = node["atom"]["kind"].as_str() {
        kinds.push(kind.to_string());
    }
    if let Some(handle) = node["atom"]["handle"].as_str() {
        handles.push(handle.to_string());
    }
    for child in node["children"].as_array().into_iter().flatten() {
        atoms_of(child, kinds, handles);
    }
}

fn check(file: &LensFile) -> Result<Checked, Refusal> {
    let refused = || Refusal::new(TREE_REFUSED, "the tree does not read as a generated lens");
    let tree: serde_json::Value = serde_json::from_str(&file.tree).map_err(|_| refused())?;
    let version = |field: &str| tree[field].as_u64().and_then(|v| u16::try_from(v).ok()).ok_or_else(refused);
    let (kit_version, apps_contract_version) = (version("kit_version")?, version("apps_contract_version")?);
    let (mut kinds, mut handles) = (Vec::new(), Vec::new());
    atoms_of(&tree["root"], &mut kinds, &mut handles);
    if let Some(unknown) = kinds.iter().find(|kind| !KIT.contains(&kind.as_str())) {
        return Err(Refusal::new(UNKNOWN_ATOM, format!("the atom {unknown} is not of the kit")));
    }
    let mut reads = file.reads.clone();
    reads.sort();
    let mut referenced: Vec<String> = handles.iter().filter(|handle| reads.iter().any(|read| &read.handle == *handle)).cloned().collect();
    referenced.sort();
    referenced.dedup();
    let atoms = KIT.iter().map(|kind| AtomCount { primitive: kind.to_string(), count: kinds.iter().filter(|k| k == kind).count() as u32 }).filter(|count| count.count > 0).collect();
    let mut actions = file.actions.clone();
    actions.sort();
    let fingerprint = Id::of(FINGERPRINT, &[&bytes(&reads), &bytes(&referenced), &bytes(&actions)]);
    let structure = Id::of(FINGERPRINT, &[&bytes(&kinds), &bytes(&handles)]);
    Ok(Checked { fingerprint, structure, reads, referenced, atoms, kit_version, apps_contract_version })
}

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

pub struct LensStandIn(Declaration);

pub fn body() -> LensStandIn {
    LensStandIn(declaration())
}

fn read<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| Refusal::new(UNREADABLE, "the input does not read as its form"))
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(value).expect("plain data"), batch, ..Answer::default() })
}

/// A stored version as the caller's view gives it: the JSON document of its entity.
fn stored(view: &dyn View, core: &dyn CoreCalls, version: Id) -> Result<LensFile, Refusal> {
    let document = core.memory().read_document(view, EntityId(version)).ok_or_else(|| Refusal::new(NO_SUCH, "no such version here"))?;
    serde_json::from_str(&document).map_err(|_| Refusal::new(NO_SUCH, "the version's document is no lens file"))
}

impl CompiledBody for LensStandIn {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(NO_SUCH, "no such verb"))?;
        let args = read_input(verb, &cx.place, input)?.args;
        if name == &CHECK {
            return answer(&check(&read::<LensFile>(&args)?)?, Batch::new());
        }
        if name == &PROPOSE {
            let file: LensFile = read(&args)?;
            let checked = check(&file)?;
            let document = serde_json::to_string(&file).expect("plain data");
            let proved = core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Human });
            let source = match proved.class {
                WriterClass::Human => Source::UserStated,
                WriterClass::Agent => Source::Generated,
                _ => Source::ToolOutput,
            };
            let fields = [("slot.pack", file.slot.pack.to_string()), ("slot.view", file.slot.view.clone()), ("fingerprint", checked.fingerprint.to_hex())];
            let new = NewEntity {
                // One version for each act that proposes: an id is never made from the content.
                origin: [b"lens.lens/".as_slice(), cx.act.as_bytes()].concat(),
                place: cx.place,
                label: file.slot.view.clone(),
                fields: fields.into_iter().map(|(name, value)| (name.to_string(), value)).collect(),
                level: level::PRIVATE,
                document: Some(document),
                source,
                written_from: Vec::new(),
            };
            let (EntityId(version), batch) = core.memory().put_entity(view, &lens_kind(), &WriteContext { writer: proved, at: cx.at }, new)?;
            return answer(&Proposed { version, fingerprint: checked.fingerprint }, batch);
        }
        if name == &EXPORT {
            let ExportArgs { version, with_intent } = read(&args)?;
            let mut file = stored(view, core, version)?;
            let file_hash = Some(Id::of(FINGERPRINT, &[serde_json::to_string(&file).expect("plain data").as_bytes()]));
            if !with_intent {
                file.intent.clear();
            }
            // The proposer is the writer the Gate stamped on the version's row; a version whose words say it was
            // stored before lens named one has none.
            let proposer = view.get(&RowKey::by_id(TABLE_ENTITY, version)).map(|row| row.stamp.who).filter(|_| !file.tree.contains(NO_PROPOSER));
            return answer(&Exported { version, fingerprint: check(&file)?.fingerprint, file: Some(file), file_hash, proposer }, Batch::new());
        }
        if name == &RENDER {
            let RenderArgs { what, .. } = read(&args)?;
            let (source, version, file) = match what {
                RenderWhat::Version(version) => (RenderSource::Named, Some(version), Some(stored(view, core, version)?)),
                RenderWhat::Slot(slot) => {
                    // The filler is the value of lens' Setting `lens.live.filler`: here, the one filler.
                    let call = PortCall::new(LIVE_PORT, LIVE_VERSION).filled_by(Name::new("lensadopt"));
                    let live: LiveAnswer = read(&core.call_port(&call, &postcard::to_allocvec(&LiveRequest { slot: slot.clone() }).expect("plain data"), None).answered()?)?;
                    match live.version {
                        Some(version) => (RenderSource::Live, Some(version), Some(stored(view, core, version)?)),
                        None => shipped(&slot).map_or((RenderSource::Default, None, None), |file| (RenderSource::Shipped, None, Some(file))),
                    }
                }
            };
            let Some(file) = file else { return answer(&Rendered { source, version, fingerprint: Id::of(FINGERPRINT, &[]), render: String::new(), reads: Vec::new(), withheld: 0, refs: Vec::new(), lowered: 0 }, Batch::new()) };
            // No read verb of a file is installed in the tests' vault: each read is answered as refused.
            let reads: Vec<ReadAnswer> = file.reads.iter().map(|read| ReadAnswer { handle: read.handle.clone(), verb: read.verb.clone(), output: None, refused: Some(Name::new("gate.no_such_verb")) }).collect();
            let withheld = reads.len() as u32;
            return answer(&Rendered { source, version, fingerprint: check(&file)?.fingerprint, render: file.tree, reads, withheld, refs: Vec::new(), lowered: 0 }, Batch::new());
        }
        Err(Refusal::new(NO_SUCH, format!("the stand-in does not answer {name}")))
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
