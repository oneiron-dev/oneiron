//! The declaration of the agent-definitions pack: everything the core carries it by. Data only.

use crate::body::BLOCKS;
use crate::forms::names as form;
use crate::{
    EFFECT_ROWS, HUB_TAKER, HUB_TAKER_TAKE, PACK, keys, kinds, powers, purposes, receipt_words,
    verbs, words,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers::INVITE;
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::layout::DocumentLayout;
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Declaration, DefinitionDecl, EffectDecl, FileDecl, RolePreset, ShownTo,
    Undo, VerbDecl, VerbMark, Version, Words, act_power_name,
};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 12, 0);

/// The seat a definition that names none runs on: our own loop.
pub const DEFAULT_SEAT: Name = Name::new("loop");

/// The text for models that says what the pack is for. The core stores and hashes it and does not read it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.definitions = vec![DefinitionDecl::new(kinds::DOCUMENT, &BLOCKS)];
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.act_powers = vec![ActPowerDecl::open(verbs::SAVE)];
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
    // The admit's nested `pack.admit_agent_of_act` is judged with this pack as a holder on the way, under
    // `people.invite`: the pack's Grant must reach it, as the core's own example pack's does. It is a ceiling on the
    // caller's act, never a power of the pack's own act (the core refuses the admission in an act the pack started).
    d.grant_asked.powers = [verbs::TAKE_FETCHED, INVITE].into_iter().collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.verb_marks = vec![
        (verbs::BIND, VerbMark::AsksLiveAgent),
        (verbs::FACET_SAVE, VerbMark::AsksLiveAgent),
    ];
    d
}

/// The kinds: a definition is one text entity of Memory's laid out as a tree, and each of its versions an entity that
/// stands for it, with a row beside it that goes with its erase; what a save calls its models is an entity too; the
/// rows of the saves, the state row and the `made` row are plain tables of the pack's own.
fn declared_kinds() -> Vec<KindDecl> {
    let words = |name, document| {
        let mut kind = KindDecl::new(name, TABLE_ENTITY, Shape::Entity { document });
        kind.indexed = Indexed {
            words: true,
            vector: false,
            graph: false,
        };
        kind.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
        kind
    };
    let text = Some(DocumentForm::Text);
    // Of a version saved before its definition had a document, the instructions are its own text: the shape stays.
    let mut definition = words(kinds::DEFINITION, text).both_stand();
    definition.erased_with.insert(0, kinds::FORM);
    let document = words(kinds::DOCUMENT, text).laid_out_as(DocumentLayout::Tree);
    let labels = words(kinds::MODEL_LABELS, None);
    // Beside a version: a row keyed by the version's stored id, so an erase of the version takes it. It holds no word
    // of content. It names the version as its source (`put_table_row_in_batch`, the core's page 14): its readers are
    // the version's.
    let form = KindDecl::new(kinds::FORM, kinds::FORM, Shape::Table).both_stand();
    // Ids, numbers, cuts and states only: no word of a definition. Cut to the call's place by the body.
    let version = KindDecl::new(kinds::VERSION, kinds::VERSION, Shape::Table);
    let state = KindDecl::new(kinds::STATE, kinds::STATE, Shape::Table).both_stand();
    let made = KindDecl::new(kinds::MADE, kinds::MADE, Shape::Table);
    let facet = KindDecl::new(kinds::FACET, kinds::FACET, Shape::Table);
    let tombstone = KindDecl::new(kinds::FACET_TOMBSTONE, kinds::FACET_TOMBSTONE, Shape::Table);
    vec![
        definition, document, labels, form, version, state, made, facet, tombstone,
    ]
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
    // The admit's own act writes the `made` row; the member add is the core's `pack.admit_agent_of_act` inside it,
    // judged under `people.invite` and asked with the version's digest, label and Grant. Declared as the outer
    // act's own work so a person is asked once, by the core's ask, not twice. Undone by People's put-out, not a verb
    // of this pack.
    let mut admit = VerbDecl::write(
        verbs::ADMIT,
        form::ADMIT_ARGS,
        form::ADMITTED,
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &fx,
    );
    admit.power = powers::ADMIT;
    // Called at the project it admits into: an act stays where it was judged (the chief's five rules, 4).
    admit.shows_to = ShownTo::Input {
        people: true,
        contacts: false,
    };
    // Associates a live invited resident with one saved version at the definition's own place, under
    // normal Gate authority (Owner by default; no role preset).
    let bind = work(
        verbs::BIND,
        form::BIND_ARGS,
        form::MADE_SEEN,
        Undo::Unstated,
        powers::BIND,
    );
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
    let facet_save = work(
        verbs::FACET_SAVE,
        form::FACET_SAVE_ARGS,
        form::FACET,
        Undo::ByVerb {
            verb: verbs::FACET_SAVE,
        },
        powers::FACET,
    );
    // A deleted or an erased facet does not come back.
    let one_way = |name, input, output| work(name, input, output, Undo::OneWay, powers::FACET);
    vec![
        save,
        fork,
        set_off,
        set_on,
        retire,
        admit,
        bind,
        read(verbs::GET, form::GET_ARGS, form::DEFINITION_SEEN),
        read(verbs::LIST, form::LIST_ARGS, form::LISTED),
        read(verbs::RESOLVE, form::RESOLVE_ASKED, form::RESOLVED),
        read(verbs::MADE_FROM, form::MADE_FROM_ARGS, form::MADE_SEEN),
        seat_of,
        take,
        facet_save,
        read(verbs::FACET_LIST, form::FACET_LIST_ARGS, form::FACETS),
        read(verbs::FACET_GET, form::FACET_GET_ARGS, form::FACET),
        read(
            verbs::FACET_RESOLVE,
            form::FACET_RESOLVE_ARGS,
            form::FACET_RESOLVED,
        ),
        one_way(
            verbs::FACET_SET_STATE,
            form::FACET_STATE_ARGS,
            form::FACET_STATE,
        ),
        one_way(
            verbs::FACET_ERASE_PERSON,
            form::FACET_ERASE_PERSON_ARGS,
            form::FACET_ERASED,
        ),
    ]
}

/// Default seat (normal, vault/project), skill limits and the save opening (risky, vault).
fn declared_keys() -> Vec<KeyDecl> {
    let seat = Value::Name(DEFAULT_SEAT);
    let empty = Value::Map(BTreeMap::new());
    let default_seat = KeyDecl::new(
        keys::DEFAULT_SEAT,
        seat.clone(),
        seat,
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Project]);
    let skill_limits = KeyDecl::new(
        keys::SKILL_LIMITS,
        empty.clone(),
        empty,
        CompareRule::NotComparable,
    )
    .risky();
    vec![default_seat, skill_limits]
}

/// Owner holds every power by his own proof (`agentdef.enable` included). Admin: save, read, seat_of, admit and facets. Member
/// and an agent's Grant (the delegate's row): save, read and seat_of.
fn role_presets() -> Vec<RolePreset> {
    let save_power = act_power_name(verbs::SAVE.as_str()).expect("agentdef.power.save");
    let save_and_read = vec![
        powers::SAVE,
        save_power.clone(),
        powers::READ,
        powers::SEAT_OF,
    ];
    vec![
        RolePreset {
            role: ADMIN,
            powers: vec![
                powers::SAVE,
                save_power,
                powers::READ,
                powers::SEAT_OF,
                powers::ADMIT,
                powers::FACET,
            ],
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
