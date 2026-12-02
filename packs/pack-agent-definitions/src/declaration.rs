//! The declaration of the agent-definitions pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{
    EFFECT_ROWS, HUB_TAKER, HUB_TAKER_TAKE, PACK, keys, kinds, powers, purposes, receipt_words,
    verbs, words,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, ShownTo, Undo, VerbDecl, Version,
    Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The seat a definition that names none runs on: our own loop.
pub const DEFAULT_SEAT: Name = Name::new("loop");

/// The text for models that says what the pack is for. The core stores and hashes it and does not read it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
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
    let mut definition = KindDecl::new(
        kinds::DEFINITION,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    definition.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    definition.erased_with = vec![kinds::FORM, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // The version's references: a row keyed by the version's stored id, so an erase of the version takes it. It
    // holds no word of content (that is the entity's label, fields and document). It will name the version as its
    // source with `put_table_row_in_batch` when the Gate opens that door (the core's page 14); until then only this
    // body reads it, and only when the view shows the version.
    let form = KindDecl::new(kinds::FORM, kinds::FORM, Shape::Table);
    // Ids, numbers and states only: no word of a definition. Cut to the call's place by the body.
    let state = KindDecl::new(kinds::STATE, kinds::STATE, Shape::Table);
    let made = KindDecl::new(kinds::MADE, kinds::MADE, Shape::Table);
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
    // A save makes a new version; saving the fields of the version before undoes its content (the brief's undo).
    // A first save has no version before, and a widening save's switch-off is undone by `set_on` alone: a line for
    // the lead (an undo `Unstated` would hold an agent's save for an ask the brief does not name).
    let save = work(
        verbs::SAVE,
        form::SAVE_ARGS,
        form::SAVED,
        Undo::ByVerb { verb: verbs::SAVE },
        powers::SAVE,
    );
    let fork = work(
        verbs::FORK,
        form::FORK_ARGS,
        form::SAVED,
        Undo::ByVerb {
            verb: verbs::RETIRE,
        },
        powers::SAVE,
    );
    let set_off = work(
        verbs::SET_OFF,
        form::SWITCH_ARGS,
        form::SWITCHED,
        Undo::ByVerb {
            verb: verbs::SET_ON,
        },
        powers::SAVE,
    );
    let set_on = work(
        verbs::SET_ON,
        form::SWITCH_ARGS,
        form::SWITCHED,
        Undo::ByVerb {
            verb: verbs::SET_OFF,
        },
        powers::ENABLE,
    );
    // One-way: nothing brings a retired definition back (old `agent_def/doors.rs` has no un-retire; Memory's restore
    // of an archive brings the versions back, not the state row's mark), so save and set_on refuse it for ever.
    let retire = work(
        verbs::RETIRE,
        form::SWITCH_ARGS,
        form::SWITCHED,
        Undo::OneWay,
        powers::SAVE,
    );
    // People's invitation of an agent: withdrawn before the accept, removed after it; neither is a verb of this pack.
    let mut admit = VerbDecl::write(
        verbs::ADMIT,
        form::ADMIT_ARGS,
        form::ADMITTED,
        classes::MEMBER_ADD,
        Undo::Unstated,
        &fx,
    );
    admit.power = powers::ADMIT;
    // Called at the project it admits into: an act stays where it was judged (the chief's five rules, 4).
    admit.shows_to = ShownTo::Input {
        people: true,
        contacts: false,
    };
    // Asked by `agent-dispatch` (its names page): a read by the agent's id, under its own name as its power.
    let mut seat_of = VerbDecl::read(verbs::SEAT_OF, form::SEAT_OF_ARGS, form::SEAT_OF);
    seat_of.power = powers::SEAT_OF;
    // NAMES[hubs]: the filler's entry of `hubs.taker`; fetched bytes land as a saved version that is off.
    let take = VerbDecl::write(
        verbs::TAKE_FETCHED,
        form::FETCHED,
        form::TAKEN,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: verbs::RETIRE,
        },
        &fx,
    )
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
        seat_of,
        take,
    ]
}

/// The one Setting key, the default seat: NORMAL, at the vault and a project; it refuses nothing.
fn declared_keys() -> Vec<KeyDecl> {
    let seat = Value::Name(DEFAULT_SEAT);
    vec![
        KeyDecl::new(
            keys::DEFAULT_SEAT,
            seat.clone(),
            seat,
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
    ]
}

/// Owner holds every power by his own proof (`agentdef.enable` included). Admin: save, read, seat_of and admit. Member
/// and an agent's Grant (the delegate's row): save, read and seat_of.
fn role_presets() -> Vec<RolePreset> {
    let save_and_read = vec![powers::SAVE, powers::READ, powers::SEAT_OF];
    vec![
        RolePreset {
            role: ADMIN,
            powers: vec![powers::SAVE, powers::READ, powers::SEAT_OF, powers::ADMIT],
        },
        RolePreset {
            role: MEMBER,
            powers: save_and_read.clone(),
        },
        RolePreset {
            role: DELEGATE,
            powers: save_and_read,
        },
    ]
}
