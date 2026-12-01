//! The declaration of the GCE pack: everything the core carries it by. Data only.

use super::forms::names as form;
use super::{PACK, effects, keys, kinds, ports, purposes, verbs, words};
use crate::rent_port as rent;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version, Words};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for, and GCE's own terms as defaults with their reasons.
pub const PACK_TEXT: &[u8] = include_bytes!("../../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(kinds::ACCOUNT, kinds::ACCOUNT, Shape::Table), KindDecl::new(kinds::BOX, kinds::BOX, Shape::Table)];
    d.effects = [effects::ACCOUNT_ROWS, effects::BOX_ROWS].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_offered = vec![compute_port()];
    // NAMES[gpu-jobs]: one entry per operation of `gpu.rent`, the port by its name, the entries' powers asked for the
    // pack itself; no role preset (people place orders through gpu-jobs).
    d.ports_filled = vec![rent::PORT];
    d.grant_asked = GrantAsked { powers: [verbs::QUOTE, verbs::UP, verbs::DOWN, verbs::LOOK_UP, verbs::BOX_OUTCOME].into_iter().collect() };
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: Vec::new(),
        error_words: words::ERROR_WORDS.iter().chain(words::STATE_WORDS.iter()).cloned().collect(),
        role_presets: Vec::new(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.requests = super::wire::requests();
    d
}

/// The port to GCE's compute interface. A get and a find are reads outside; the create and the delete are effects
/// outside that GCE can be asked about again by the box's name.
fn compute_port() -> PortDecl {
    let read = |name: Name| PortOperation::new(name, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER);
    let effect = |name: Name| PortOperation { look_up: true, ..PortOperation::new(name, Reach::EffectOutside, form::REQUEST_FRAME, form::FAR_ANSWER) };
    PortDecl::new(ports::COMPUTE, form::REQUEST_FRAME, form::FAR_ANSWER).with(read(ports::GET)).with(read(ports::FIND)).with(effect(ports::INSERT)).with(effect(ports::DELETE))
}

/// The verbs. The four entries of `gpu.rent` are `Callers::CoreOnly` by `.filling`.
fn declared_verbs() -> Vec<VerbDecl> {
    let quote = VerbDecl::read(verbs::QUOTE, rent::FORM_QUOTE_ASK, rent::FORM_TERMS).filling(rent::PORT, rent::QUOTE);
    // CHOICE[up-undo]: Down deletes the box Up made; the seconds it ran are paid under the hold gpu-jobs took before
    // it asked (the money's guards are gpu-jobs': `gpu.rent.accounts` and the line's cap).
    let mut up = VerbDecl::write(verbs::UP, rent::FORM_UP, rent::FORM_STATE, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::DOWN }, &[effects::BOX_ROWS])
        .calling(ports::COMPUTE, ports::GET)
        .calling(ports::COMPUTE, ports::FIND)
        .calling(ports::COMPUTE, ports::INSERT)
        .filling(rent::PORT, rent::UP);
    up.on_outcome = Some(verbs::BOX_OUTCOME);
    // CHOICE[down-class]: gpu-jobs sends Down only after the outputs are held elsewhere or the kept time passed
    // (GPU-12): the box is a copy with nothing left on it. No verb brings a deleted box back: the undo is not stated.
    let mut down = VerbDecl::write(verbs::DOWN, rent::FORM_DOWN, rent::FORM_STATE, REVERSIBLE_WORK, Undo::Unstated, &[effects::BOX_ROWS])
        .calling(ports::COMPUTE, ports::GET)
        .calling(ports::COMPUTE, ports::FIND)
        .calling(ports::COMPUTE, ports::DELETE)
        .filling(rent::PORT, rent::DOWN);
    down.on_outcome = Some(verbs::BOX_OUTCOME);
    let look_up = VerbDecl::read(verbs::LOOK_UP, rent::FORM_LOOK_UP, rent::FORM_STATE).calling(ports::COMPUTE, ports::GET).calling(ports::COMPUTE, ports::FIND).filling(rent::PORT, rent::LOOK_UP);
    // The outcome of a create or a delete: only the core calls it; it settles the box row once.
    let outcome = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::BOX_OUTCOME, form::OUTCOME_TOLD, form::NOTHING, STANDING_GRANT_WORK, Undo::Unstated, &[effects::BOX_ROWS]) };
    // A connect again replaces the login's handle; no verb takes the first connect back.
    let connect = VerbDecl::write(verbs::ACCOUNT_CONNECT, form::CONNECT_ARGS, form::ACCOUNT_SEEN, REVERSIBLE_WORK, Undo::Unstated, &[effects::ACCOUNT_ROWS]);
    let list = VerbDecl::read(verbs::ACCOUNT_LIST, form::NOTHING, form::ACCOUNTS);
    vec![quote, up, down, look_up, outcome, connect, list]
}

/// The Setting keys. CHOICE[price-rows]: the price is answered from rows of `rented.gce.classes`, not read from
/// GCE's price list in this build. Its default is today's value: no offer (the old `[gpu_jobs]` section posted none
/// by default, old `crates/oneiron-server/src/config/gpu_jobs.rs`, its head).
fn declared_keys() -> Vec<KeyDecl> {
    let empty = Value::Map(BTreeMap::new());
    let unset = Value::Text(String::new());
    vec![
        KeyDecl::new(keys::CLASSES, empty.clone(), empty, CompareRule::NotComparable),
        // RISKY (the owner's ruling of 1 Dec): the host on the image pairs and is then sent the vault's rows.
        KeyDecl::new(keys::BOOT_IMAGE, unset.clone(), unset, CompareRule::NotComparable).risky(),
    ]
}
