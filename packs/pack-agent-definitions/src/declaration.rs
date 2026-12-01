//! The declaration of the agent-definitions pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, HUB_TAKER, HUB_TAKER_TAKE, PACK, keys, kinds, powers, purposes, receipt_words, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, ShownTo, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The seat a definition that names none runs on: our own loop.
pub const DEFAULT_SEAT: Name = Name::new("loop");

/// Today's byte bounds of a definition's fields, from the old store's agent record (`AGENT_ID_MAX_BYTES`,
/// `AGENT_DESC_MAX_BYTES`, `AGENT_INSTRUCTIONS_MAX_BYTES`, `AGENT_MODEL_TIER_MAX_BYTES`, `AGENT_REF_KEY_MAX_BYTES`,
/// `AGENT_VERSION_MAX_BYTES`, `AGENT_MAX_LIST_ENTRIES` in `crates/oneiron-store/src/agent_record.rs`).
pub const BOUNDS: [(Name, i64); 7] = [
    (keys::NAME_MAX_BYTES, 256),
    (keys::DESCRIPTION_MAX_BYTES, 4096),
    (keys::INSTRUCTIONS_MAX_BYTES, 16_384),
    (keys::MODEL_MAX_BYTES, 256),
    (keys::REFERENCE_MAX_BYTES, 256),
    (keys::VERSION_MAX_BYTES, 128),
    (keys::LIST_MAX_ENTRIES, 64),
];

/// The text for models that says what the pack is for. The core stores and hashes it and does not read it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.words = Words {
        purposes: purposes::ALL.to_vec(),
        receipt_words: receipt_words::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // NAMES[hubs]: the port of `hubs` it fills, as the brief of `hubs` names it (section 2).
    d.ports_filled = vec![HUB_TAKER];
    // The filler's entry runs under a power the pack asks for itself, as every filler's does (the guide, part 3,
    // "THE FILLER"); every other verb runs for its caller.
    d.grant_asked.powers = [verbs::TAKE_FETCHED].into_iter().collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds: a version is an entity of Memory's with its instructions as the document; its structured fields go
/// with it on an erase; the state row and the `made` row are plain tables of the pack's own.
fn declared_kinds() -> Vec<KindDecl> {
    let mut definition = KindDecl::new(kinds::DEFINITION, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    definition.indexed = Indexed { words: true, vector: false, graph: false };
    definition.erased_with = vec![kinds::FORM, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // The version's fields: a derived row keyed by the version's stored id, so an erase of the version takes it. It
    // cannot name the version as its source (the version is put in the same batch and is not yet shown), so it has
    // no reader rule: only this body reads it, cut to the call's place.
    let form = KindDecl::new(kinds::FORM, kinds::TABLE_FORM, Shape::Table);
    // Ids, numbers and states only: no word of a definition. Cut to the call's place by the body.
    let state = KindDecl::new(kinds::STATE, kinds::TABLE_STATE, Shape::Table);
    let made = KindDecl::new(kinds::MADE, kinds::TABLE_MADE, Shape::Table);
    vec![definition, form, state, made]
}

/// The verbs, their classes and undos, and the power each is under.
fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let work = |name: Name, input: Name, output: Name, undo: Undo, power: Name| {
        let mut v = VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &fx);
        v.power = power;
        v
    };
    let read = |name: Name, input: Name, output: Name| {
        let mut v = VerbDecl::read(name, input, output);
        v.power = powers::READ;
        v
    };
    // A save makes a new version; saving the fields of the version before undoes it.
    let save = work(verbs::SAVE, form::SAVE_ARGS, form::SAVED, Undo::ByVerb { verb: verbs::SAVE }, powers::SAVE);
    let fork = work(verbs::FORK, form::FORK_ARGS, form::SAVED, Undo::ByVerb { verb: verbs::RETIRE }, powers::SAVE);
    let set_off = work(verbs::SET_OFF, form::SWITCH_ARGS, form::SWITCHED, Undo::ByVerb { verb: verbs::SET_ON }, powers::SAVE);
    let set_on = work(verbs::SET_ON, form::SWITCH_ARGS, form::SWITCHED, Undo::ByVerb { verb: verbs::SET_OFF }, powers::ENABLE);
    // Memory's restore undoes an archive, but the contract cannot name a core move as an undo.
    let retire = work(verbs::RETIRE, form::SWITCH_ARGS, form::SWITCHED, Undo::Unstated, powers::SAVE);
    // People's invitation of an agent: withdrawn before the accept, removed after it; neither is a verb of this pack.
    let mut admit = VerbDecl::write(verbs::ADMIT, form::ADMIT_ARGS, form::ADMITTED, classes::MEMBER_ADD, Undo::Unstated, &fx);
    admit.power = powers::ADMIT;
    // Called at the project it admits into: an act stays where it was judged (the chief's five rules, 4).
    admit.shows_to = ShownTo::Input { people: true, contacts: false };
    // NAMES[hubs]: the filler's entry of `hubs.taker`; fetched bytes land as a saved version that is off.
    let take = VerbDecl::write(verbs::TAKE_FETCHED, form::FETCHED, form::TAKEN, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::RETIRE }, &fx)
        .filling(HUB_TAKER, HUB_TAKER_TAKE);
    vec![
        save,
        fork,
        set_off,
        set_on,
        retire,
        admit,
        read(verbs::GET, form::GET_ARGS, form::DEFINITION_SEEN),
        read(verbs::LIST, form::LIST_ARGS, form::LISTED),
        read(verbs::MADE_FROM, form::MADE_FROM_ARGS, form::MADE_SEEN),
        take,
    ]
}

/// The Setting keys: the default seat, and one byte bound per field (lead's ruling on the brief's section 9). All
/// NORMAL: a bound is no guard before a loss.
fn declared_keys() -> Vec<KeyDecl> {
    let places = [PlaceKind::Vault, PlaceKind::Project];
    let seat = Value::Name(DEFAULT_SEAT);
    let mut keys = vec![KeyDecl::new(keys::DEFAULT_SEAT, seat.clone(), seat, CompareRule::NotComparable).at(&places)];
    for (key, bound) in BOUNDS {
        keys.push(KeyDecl::new(key, Value::Int(bound), Value::Int(bound), CompareRule::SmallerIsStricter).at(&places));
    }
    keys
}

/// Owner holds every power by his own proof (`agentdef.enable` included). Admin: save, read and admit. Member and an
/// agent's Grant (the delegate's row): save and read.
fn role_presets() -> Vec<RolePreset> {
    let save_and_read = vec![powers::SAVE, powers::READ];
    vec![
        RolePreset { role: ADMIN, powers: vec![powers::SAVE, powers::READ, powers::ADMIT] },
        RolePreset { role: MEMBER, powers: save_and_read.clone() },
        RolePreset { role: DELEGATE, powers: save_and_read },
    ]
}
