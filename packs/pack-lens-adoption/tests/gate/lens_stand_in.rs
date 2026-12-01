//! A small pack in the place of `lens` (which has not landed): it offers the port `lens.live` and calls this pack's
//! filler in exactly the published forms (`LiveRequest`, `LiveAnswer`), and answers `lens.check`, `lens.propose` and
//! `lens.export` in theirs. Its tree is a test's: atom names split by spaces, of a kit of four atoms; its fingerprint
//! is over the reads alone and its structure over the atoms and the reads, as lens' names say. `lens.render` answers
//! where it drew from and which version: the rest of lens' `Rendered` is lens' own and not what these tests prove.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, PortCall, PortDecl, PortOperation, Reach, RolePreset,
    Undo, VerbDecl, Version, read_input,
};
use pack_lens_adoption::forms::{AtomCount, Checked, Exported, LensFile, LiveAnswer, LiveRequest, Proposed, ReadDecl, Slot, VersionArgs};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("lens");
pub const CHECK: Name = Name::new("lens.check");
pub const PROPOSE: Name = Name::new("lens.propose");
pub const EXPORT: Name = Name::new("lens.export");
pub const RENDER: Name = Name::new("lens.render");
const WITHDRAW: Name = Name::new("lens.withdraw");
const LIVE_PORT: Name = Name::new("lens.live");
const LIVE_VERSION: Name = Name::new("lens.live.version");
const VERSION_TABLE: Name = Name::new("lens.version");
const ROWS: Name = Name::new("lens.rows");
const UNKNOWN_ATOM: Name = Name::new("lens.unknown_atom");
const NO_SUCH: Name = Name::new("lens.no_such");
const UNREADABLE: Name = Name::new("lens.input_unreadable");
pub const KIT_VERSION: u16 = 3;
const KIT: [&str; 4] = ["list", "card", "table", "chart"];

/// What the stand-in's render answers: where it drew from, and the version it drew.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Drawn {
    Live(Id),
    Shipped,
}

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

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(VERSION_TABLE, VERSION_TABLE, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.ports_offered = vec![PortDecl::new(LIVE_PORT, Name::new("lens.form.live_request"), Name::new("lens.form.live_answer")).with(PortOperation::new(
        LIVE_VERSION,
        Reach::Inside,
        Name::new("lens.form.live_request"),
        Name::new("lens.form.live_answer"),
    ))];
    let propose = VerbDecl::write(PROPOSE, Name::new("lens.form.file"), Name::new("lens.form.proposed"), classes::REVERSIBLE_WORK, Undo::ByVerb { verb: WITHDRAW }, &[ROWS]);
    let withdraw = VerbDecl::write(WITHDRAW, Name::new("lens.form.version_args"), Name::new("lens.form.withdrawn"), classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.verbs = vec![
        VerbDecl::read(CHECK, Name::new("lens.form.file"), Name::new("lens.form.checked")),
        VerbDecl { place: PlaceFrom::Input, ..propose },
        withdraw,
        VerbDecl::read(EXPORT, Name::new("lens.form.version_args"), Name::new("lens.form.exported")),
        VerbDecl::read(RENDER, Name::new("lens.form.render_args"), Name::new("lens.form.rendered")).calling(LIVE_PORT, LIVE_VERSION),
    ];
    d.words.error_words = vec![UNKNOWN_ATOM, NO_SUCH, UNREADABLE];
    let all = vec![CHECK, PROPOSE, WITHDRAW, EXPORT, RENDER];
    d.words.role_presets = [roles::ADMIN, roles::MEMBER, roles::DELEGATE].into_iter().map(|role| RolePreset { role, powers: all.clone() }).collect();
    d.grant_asked.powers.insert(core_pack_api::decls::grant::powers::READ);
    d
}

pub fn fingerprint(reads: &[ReadDecl]) -> Id {
    let mut sorted = reads.to_vec();
    sorted.sort();
    Id::of(Purpose::new("lens.fingerprint"), &[&postcard::to_allocvec(&sorted).expect("plain data")])
}

fn check(file: &LensFile) -> Result<Checked, Refusal> {
    let atoms: Vec<&str> = file.tree.split_whitespace().collect();
    if let Some(unknown) = atoms.iter().find(|atom| !KIT.contains(atom)) {
        return Err(Refusal::new(UNKNOWN_ATOM, format!("the atom {unknown} is not of the kit")));
    }
    let mut reads = file.reads.clone();
    reads.sort();
    let referenced: Vec<String> = reads.iter().map(|read| read.handle.clone()).collect();
    let mut counts: Vec<AtomCount> = Vec::new();
    for atom in KIT {
        let count = atoms.iter().filter(|a| **a == atom).count() as u32;
        if count > 0 {
            counts.push(AtomCount { primitive: atom.to_string(), count });
        }
    }
    let structure = Id::of(Purpose::new("lens.fingerprint"), &[file.tree.as_bytes(), &postcard::to_allocvec(&reads).expect("plain data")]);
    Ok(Checked { fingerprint: fingerprint(&reads), structure, reads, referenced, atoms: counts, kit_version: KIT_VERSION, apps_contract_version: 1 })
}

pub fn version_of(file: &LensFile) -> Id {
    Id::of(Purpose::new("lens.version"), &[&postcard::to_allocvec(file).expect("plain data")])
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
            let version = version_of(&file);
            let row = Draft::in_form(RowKey::by_id(VERSION_TABLE, version), VERSION_TABLE, cx.place, &file).expect("a row");
            return answer(&Proposed { version, fingerprint: checked.fingerprint }, Batch::new().put(row));
        }
        if name == &EXPORT {
            let VersionArgs { version } = read(&args)?;
            let row = view.get(&RowKey::by_id(VERSION_TABLE, version)).filter(|row| row.place.is_inside(&cx.place) || cx.place.is_inside(&row.place));
            let Some(file) = row.and_then(|row| row.read_in_form::<LensFile>().ok()) else { return Err(Refusal::new(NO_SUCH, "no such version here")) };
            let fingerprint = check(&file)?.fingerprint;
            return answer(&Exported { version, fingerprint, file: Some(file), file_hash: None }, Batch::new());
        }
        if name == &RENDER {
            let RenderArgs { what, .. } = read(&args)?;
            let slot = match what {
                RenderWhat::Version(version) => return answer(&Drawn::Live(version), Batch::new()),
                RenderWhat::Slot(slot) => slot,
            };
            // The filler is the value of lens' Setting `lens.live.filler`: here, the one filler.
            let call = PortCall::new(LIVE_PORT, LIVE_VERSION).filled_by(Name::new("lensadopt"));
            let live: LiveAnswer = read(&core.call_port(&call, &postcard::to_allocvec(&LiveRequest { slot }).expect("plain data"), None).answered()?)?;
            return answer(&live.version.map_or(Drawn::Shipped, Drawn::Live), Batch::new());
        }
        Err(Refusal::new(NO_SUCH, format!("the stand-in does not answer {name}")))
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
