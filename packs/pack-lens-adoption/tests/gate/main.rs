//! The pack in a real, rooted vault through the base host and the Gate (the set-up of `proofs-host`): one test per
//! sentence of its gate, named as the sentence, and one per rule a second reading asked for. The REAL pack `lens`
//! is installed beside it (`lens_files.rs` writes its trees); the generator is a test filler, installed under three
//! names.

mod catalogue_heard;
mod generator;
mod lens_files;
mod rules;
mod sentences;

use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_lens::forms::{RenderArgs, RenderWhat, Rendered};
use pack_lens_adoption::forms::{GeneratorArgs, IntentArgs, IntentSaved, LensFile, Live, Offers, Proposed, RegenArgs, Regenerated, SelectArgs, Slot, SlotArgs, SlotWritten};
use pack_lens_adoption::{keys, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("lensadopt.tests"), &[b"home"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("lensadopt.tests"), &[b"elsewhere"]))
}

pub fn slot() -> Slot {
    Slot { pack: Name::new("notes"), view: "inbox".into() }
}

const GENERATORS: [Name; 3] = [generator::PACK, generator::OTHER_PACK, generator::SENDING_PACK];

fn packs() -> Vec<core_pack_api::Declaration> {
    [pack_lens::declaration(), pack_lens_adoption::declaration()].into_iter().chain(GENERATORS.map(generator::declaration)).collect()
}

pub fn build() -> Build {
    let build = Build::default().with_pack(pack_lens::declaration(), pack_lens::body()).with_pack(pack_lens_adoption::declaration(), pack_lens_adoption::body());
    GENERATORS.into_iter().fold(build, |build, pack| build.with_pack(generator::declaration(pack.clone()), generator::body(pack)))
}

/// A rooted vault with the five packs installed by the core's verb and a tick.
pub fn vault() -> Vault {
    let mut vault = Vault::open(build());
    for declaration in packs() {
        vault.install(&declaration);
    }
    vault
}

pub fn set(vault: &mut Vault, key: Name, value: Value) {
    done(vault.set(None, key, value), &Name::new("setting.set"));
}

/// The frame of a call whose place is read from the input.
pub fn at_place<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

pub fn at<T: Serialize>(args: &T) -> ActInput {
    at_place(args, home())
}

/// An Owner's write at the slot's place, done.
pub fn owner_at<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    decode(&done(vault.owner_frame(verb.clone(), at(args), home()), &verb).0)
}

pub fn render(vault: &mut Vault) -> Rendered {
    let Slot { pack, view } = slot();
    render_of(vault, RenderWhat::Slot(pack_lens::forms::Slot { pack, view }))
}

pub fn render_of(vault: &mut Vault, what: RenderWhat) -> Rendered {
    vault.owner(pack_lens::verbs::RENDER, &RenderArgs { what, surface: String::new() }, home())
}

pub fn live(vault: &mut Vault) -> Live {
    vault.owner(verbs::LIVE, &SlotArgs { slot: slot() }, home())
}

pub fn offers(vault: &mut Vault) -> Offers {
    vault.owner(verbs::OFFERS, &SlotArgs { slot: slot() }, home())
}

/// A file with one read of notes.
pub fn file(tree: String) -> LensFile {
    LensFile { slot: slot(), tree, reads: vec![generator::notes("a")], actions: Vec::new(), intent: String::new() }
}

/// A version of `leaf` words proposed to `lens` by the Owner directly (no regeneration: lens names the Owner as its
/// proposer, in `Exported.proposer`).
pub fn proposed(vault: &mut Vault, leaf: &str) -> Proposed {
    owner_at(vault, pack_lens::verbs::PROPOSE, &file(lens_files::tree(leaf, false)))
}

pub fn select_args(version: &Proposed, replaces: Option<Id>) -> SelectArgs {
    SelectArgs { slot: slot(), version: version.version, fingerprint: version.fingerprint, replaces }
}

/// A second person: a member of the slot's place whom the Owner makes an admin there (the admin's preset of this
/// pack names `lensadopt.select`).
pub fn selector(vault: &mut Vault) -> LetIn {
    let other = vault.let_in("selector", Some(home()));
    vault.give(core_grant::Holder::person(other.person), Some(core_pack_api::decls::grant::roles::ADMIN), &[], core_grant::Reach::At(home()));
    other
}

/// A line of the Owner's in the unit a regeneration is quoted in, issued by this machine.
pub fn line(vault: &mut Vault) -> LineId {
    let payer = vault.owner_person().0;
    let issuer = Some(core_machine::MachineId(vault.host().gate().machine()));
    let spec = LineSpec { payer, unit: Unit::new(UnitClass::Credit, pack_lens_adoption::UNIT_MODEL_CREDIT), place: home(), issuer };
    vault.owner(Name::new("line.open"), &spec, core_vault::log::log_place())
}

/// The read verbs a regeneration of these tests allows its lens to name.
pub fn allowed() -> Vec<Name> {
    vec![generator::NOTES_FIND, generator::TASKS_LIST]
}

/// The frame of a regeneration of `slot` that holds `amount` on `line`.
pub fn paid_for(slot: Slot, line: Option<LineId>, amount: Option<u64>) -> ActInput {
    ActInput { payer: line.map(|line| line.0), amount, ..at(&RegenArgs { slot, read_verbs: allowed() }) }
}

pub fn paid(line: Option<LineId>, amount: Option<u64>) -> ActInput {
    paid_for(slot(), line, amount)
}

/// The Owner saves the intent of a slot.
pub fn intent(vault: &mut Vault, slot: Slot, text: &str) -> Id {
    let saved: IntentSaved = owner_at(vault, verbs::INTENT_SAVE, &IntentArgs { slot, text: text.into() });
    saved.intent
}

/// The Owner names the pack that fills the generator for a slot.
pub fn generator_set(vault: &mut Vault, slot: Slot, generator: Option<Name>) {
    let _: SlotWritten = owner_at(vault, verbs::GENERATOR_SET, &GeneratorArgs { slot, generator });
}

/// The Owner names the first generator, saves an intent and regenerates with `verb`, paying from `line`.
pub fn regen_with(vault: &mut Vault, verb: Name, line: LineId, text: &str) -> Regenerated {
    generator_set(vault, slot(), Some(generator::PACK));
    intent(vault, slot(), text);
    decode(&done(vault.owner_frame(verb.clone(), paid(Some(line), Some(100)), home()), &verb).0)
}

pub fn regen(vault: &mut Vault, line: LineId, text: &str) -> Regenerated {
    regen_with(vault, verbs::REGEN, line, text)
}

/// The second person selects a version at the slot's place, done.
pub fn selected_by(vault: &mut Vault, who: &LetIn, version: &Proposed, replaces: Option<Id>) {
    done(vault.call(Some(who.key.clone()), verbs::SELECT, at(&select_args(version, replaces)), home()), &verbs::SELECT);
}

/// The version a regeneration offered, as `lensadopt.select` names it.
pub fn offered(vault: &mut Vault, version: Id) -> Proposed {
    let fingerprint = offers(vault).offers.iter().find(|offer| offer.version == version).expect("an open offer").fingerprint;
    Proposed { version, fingerprint }
}

/// How many rows of one table the store holds after a close; the vault is opened again.
pub fn stored(vault: &mut Vault, table: &Name) -> usize {
    let count = vault.stored_rows().iter().filter(|(key, _)| &key.table == table).count();
    vault.reopen();
    count
}

/// The rows of one table as they are stored, each read as its form; the vault is opened again.
pub fn rows<T: DeserializeOwned>(vault: &mut Vault, table: &Name) -> Vec<T> {
    let rows = vault.rows_of(table);
    vault.reopen();
    rows
}

/// How many versions `lens` keeps (entities of its kind), counted in the stored rows.
pub fn versions_in_lens(vault: &mut Vault) -> usize {
    let count = vault.stored_rows().iter().filter(|(_, row)| row.kind == pack_lens::kinds::LENS).count();
    vault.reopen();
    count
}
