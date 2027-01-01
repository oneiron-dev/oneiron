//! The declaration of the lens pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, HUB_TAKER, HUB_TAKER_TAKE, PACK, fills, keys, kinds, port, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, Loss, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, PlaceFrom, PortDecl, PortOperation, Reach,
    RolePreset, ShownTo, Undo, VerbDecl, VerbMark, Version, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 7, 0);

/// The text for models that says what the pack is for and describes the atom kit.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // The check of a tree and the binding are fixed code; code that writes a lens does not run here.
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.verb_marks = declared_verb_marks();
    d.keys = declared_keys();
    // The optional, shut power unmasks the native viewer's private style and cast.
    // It ships in no preset. The ordinary render power gives public tokens only.
    d.act_powers = vec![core_pack_api::ActPowerDecl::shut(verbs::RENDER, Loss::SecretLeaving)];
    // One offered port, filled inside the vault by the pack `lens.live.filler` names.
    d.ports_offered = vec![PortDecl::new(port::LIVE, form::LIVE_REQUEST, form::LIVE_ANSWER)
        .with(PortOperation::new(port::LIVE_VERSION, Reach::Inside, form::LIVE_REQUEST, form::LIVE_ANSWER))];
    d.words = Words {
        purposes: vec![Name::new("lens.ref"), Name::new("lens.fingerprint")],
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    // Only the core calls the fillers. Their powers belong to the pack, not the role presets.
    // Memory narrows both a fill and a render's nested reads by the pack's own Grant too.
    d.ports_filled = vec![ARTIFACTS_KIND, HUB_TAKER];
    let entries = fill_entries();
    d.grant_asked.powers = entries
        .iter()
        .map(|entry| entry.power.clone())
        .chain([core_pack_api::decls::grant::powers::READ])
        .collect();
    d.verbs.extend(entries);
    // The text for models, and every lens file the pack ships: a slot with no live version draws those bytes.
    d.files = std::iter::once(FileDecl::of("PACK.md", PACK_TEXT)).chain(crate::builtin::SHIPPED.iter().map(|file| FileDecl::of(file.path, file.bytes))).collect();
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // A frozen version is an entity of Memory's with a document: an erase reaches it with this body off.
    // CHOICE[text-document]: the document is the JSON text of the lens file, declared as a TEXT document: Memory's
    // moves write and read back a text document alone, and a `Tree` form has no move yet.
    let mut lens = KindDecl::new(kinds::LENS, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    lens.indexed = Indexed { words: false, vector: false, graph: false };
    lens.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // A card's rows name their turn as their source: its readers are the turn's, and they go with the turn.
    let card = KindDecl::new(kinds::CARD, kinds::TABLE_CARD, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    vec![lens, card]
}

const ARTIFACTS_KIND: Name = Name::new("artifacts.kind");

fn fill_entries() -> [VerbDecl; 7] {
    let fill = |entry, operation, input, output| {
        VerbDecl::read(entry, input, output).filling(ARTIFACTS_KIND, operation)
    };
    [
        fill(
            fills::VERSIONS,
            Name::new("artifacts.kind.versions"),
            form::ARTIFACT_ASKED,
            form::VERSIONS,
        ),
        fill(
            fills::UNITS,
            Name::new("artifacts.kind.units"),
            form::VERSION_ASKED,
            form::UNITS,
        ),
        fill(
            fills::CARRY,
            Name::new("artifacts.kind.carry"),
            form::CARRY_ASKED,
            form::CARRIED,
        ),
        fill(
            fills::FILE,
            Name::new("artifacts.kind.file"),
            form::VERSION_ASKED,
            form::FILE_MADE,
        ),
        fill(
            fills::PIN,
            Name::new("artifacts.kind.pin"),
            form::VERSION_ASKED,
            form::PINNED,
        ),
        fill(
            fills::ENTRY,
            Name::new("artifacts.kind.entry"),
            form::ENTRY_ASKED,
            form::ENTRY_MADE,
        ),
        // A hub's lens lands as a proposal does and is taken back the same way.
        VerbDecl::write(
            fills::TAKE_FETCHED,
            form::FETCHED,
            form::TAKEN,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::WITHDRAW,
            },
            &[EFFECT_ROWS],
        )
        .filling(HUB_TAKER, HUB_TAKER_TAKE),
    ]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &fx);
    // A lens is proposed where it is read, and a card is sent into its turn's room: the caller names that place in
    // the frame, and the Gate judges the act there.
    let at_input = |verb: VerbDecl| VerbDecl { place: PlaceFrom::Input, ..verb };
    // A card shows its tree to the people of its turn's room: the caller may name them in the frame, and the Gate
    // then narrows the act by what each of them may see.
    let to_people = |verb: VerbDecl| VerbDecl { shows_to: ShownTo::Input { people: true, contacts: false }, ..verb };
    // A tree may carry an address a host would fetch: the loss the risky key stands before.
    let may_leak = |mut verb: VerbDecl| {
        verb.losses = vec![Loss::SecretLeaving];
        verb
    };
    vec![
        VerbDecl::read(verbs::RENDER, form::RENDER_ARGS, form::RENDERED).calling(port::LIVE, port::LIVE_VERSION),
        VerbDecl::read(verbs::ACTION_RESOLVE, form::ACTION_ARGS, form::ACTION).calling(port::LIVE, port::LIVE_VERSION),
        VerbDecl::read(verbs::REF_MAKE, form::REF_MAKE_ARGS, form::REF),
        VerbDecl::read(verbs::REF_RESOLVE, form::REF, form::REF_RESOLVED),
        VerbDecl::read(verbs::CHECK, form::FILE, form::CHECKED),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::LISTED),
        VerbDecl {
            power: verbs::LIST,
            ..VerbDecl::read(verbs::SLOTS, form::SLOTS_ARGS, form::SLOTS)
        },
        VerbDecl::read(verbs::EXPORT, form::EXPORT_ARGS, form::EXPORTED),
        at_input(may_leak(write(verbs::PROPOSE, form::FILE, form::PROPOSED, Undo::ByVerb { verb: verbs::WITHDRAW }))),
        // Memory's restore brings an archived version back, and no verb of this pack calls it: the way back is not stated.
        write(verbs::WITHDRAW, form::VERSION_ARGS, form::WITHDRAWN, Undo::Unstated).calling(port::LIVE, port::LIVE_VERSION),
        to_people(at_input(may_leak(write(verbs::CARD_EMIT, form::CARD_EMIT_ARGS, form::CARD_STATE, Undo::ByVerb { verb: verbs::CARD_ARCHIVE })))),
        to_people(at_input(may_leak(write(verbs::CARD_PATCH, form::CARD_PATCH_ARGS, form::CARD_STATE, Undo::ByVerb { verb: verbs::CARD_ARCHIVE })))),
        at_input(write(verbs::CARD_RESPOND, form::CARD_RESPOND_ARGS, form::CARD_STATE, Undo::ByVerb { verb: verbs::CARD_ARCHIVE })),
        // An archived card is not opened again by any verb.
        at_input(write(verbs::CARD_ARCHIVE, form::CARD_ARGS, form::CARD_STATE, Undo::Unstated)),
        VerbDecl::read(verbs::CARD_READ, form::CARD_READ_ARGS, form::CARD_READ),
    ]
}

/// Pure read verbs without inner port calls or non-default receipt endings:
/// safe to execute concurrently on `Gate::recall_reads` worker threads today.
fn declared_verb_marks() -> Vec<(Name, VerbMark)> {
    [
        verbs::REF_MAKE,
        verbs::REF_RESOLVE,
        verbs::CHECK,
        verbs::LIST,
        verbs::SLOTS,
        verbs::EXPORT,
    ]
    .into_iter()
    .map(|verb| (verb, VerbMark::ReadBeside))
    .collect()
}

fn declared_keys() -> Vec<KeyDecl> {
    let cap = |name: Name, today: i64| KeyDecl::new(name, Value::Int(today), Value::Int(0), CompareRule::SmallerIsStricter);
    let limits = crate::wire::bounds::LensLimits::SEED;
    let seeded = |name, n: usize| cap(name, n as i64).absent(AbsentEnd::Loosest, ValueType::Int);
    let risky = |name, seed: &str, safe: &str| {
        KeyDecl::new(
            name,
            Value::Text(seed.into()),
            Value::Text(safe.into()),
            CompareRule::NotComparable,
        )
        .risky()
    };
    // A bound nobody set; a row that cannot be read stands at nought, the strictest.
    let not_set = |name: Name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    // One JSON specification holds the ordered deltas, not ten separately
    // winning whole-theme values. Only a trusted setter can bind renderers.
    let preference = |key, seed: Value| {
        use core_pack_api::decls::setting::PlaceKind::{Machine, Person, Project, Vault};
        KeyDecl::new(key, seed.clone(), seed, CompareRule::NotComparable)
            .at(&[Vault, Project, Person, Machine])
    };
    let text = |key, seed: &str| preference(key, Value::Text(seed.into()));
    vec![
        text(keys::THEME_WORN, "").risky(),
        text(keys::THEME_SEASONAL_MODE, "auto_calendar"),
        text(keys::THEME_SEASONAL_PIN, ""),
        text(keys::THEME_CALENDAR_LOCALE, "en-US"),
        text(keys::THEME_HEMISPHERE, "north"),
        text(keys::THEME_CONTRAST_PROFILE, "standard"),
        preference(keys::THEME_QUIET_FOCUS, Value::Bool(false)),
        preference(keys::THEME_REDUCED_MOTION, Value::Bool(false)),
        text(keys::THEME_SOUND_HAPTICS, "off"),
        preference(keys::THEME_ORNAMENTS, Value::Bool(true)),
        // The one guard: before a secret leaving. Only the Owner switches it off.
        KeyDecl::new(keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).risky(),
        not_set(keys::TEXT_MAX),
        seeded(keys::CARD_ROWS_MAX, limits.card_rows_max),
        seeded(keys::CARD_BYTES_MAX, limits.card_bytes_max),
        seeded(keys::FILE_BYTES_MAX, limits.file_bytes_max),
        seeded(keys::FILE_READS_MAX, limits.file_reads_max),
        seeded(keys::SURFACE_PRIMITIVES_MAX, limits.surface_primitives_max),
        seeded(keys::SURFACE_COMPONENTS_MAX, limits.surface_components_max),
        seeded(keys::STREAM_TEXT_BYTES_MAX, limits.stream_text_bytes_max),
        seeded(
            keys::PATCH_COPIED_VALUES_MAX,
            limits.patch_copied_values_max,
        ),
        seeded(keys::PATCH_OPS_MAX, limits.patch_ops_max),
        seeded(keys::DRAWING_NODES_MAX, limits.drawing_nodes_max),
        seeded(keys::DRAWING_PATH_BYTES_MAX, limits.drawing_path_bytes_max),
        seeded(keys::DRAWING_FILTERS_MAX, limits.drawing_filters_max),
        seeded(keys::EXPRESSION_WORK_MAX, limits.expression_work_max),
        risky(keys::ISLAND_NETWORK, "none", "none"),
        risky(
            keys::ISLAND_RUN_DEFAULT,
            "run_if_vault_authored_or_f05_installed",
            "run_button",
        ),
        risky(keys::TAINTED_ACTIONS, "confirm_in_s", "refuse"),
        not_set(keys::TOKEN_MAX),
        not_set(keys::PROP_EXPRESSION_DEPTH),
        cap(keys::LIST_PAGE_MAX, 200),
        cap(keys::SLOTS_PAGE_MAX, 200),
        not_set(keys::REF_SNIPPET_CHARS),
        cap(keys::DEFAULT_DOSSIER_LINES, 32),
        cap(keys::DEFAULT_DOSSIER_LINE_BYTES, 512),
        cap(keys::DEFAULT_EXCERPT_BYTES, 1_024),
        cap(keys::DEFAULT_READ_STEP, 64),
        // Which pack fills `lens.live`, by its name as text; empty: none, and a slot draws the file its pack shipped.
        // RISKY: the pack named here decides which version every viewer's slot draws, so it is the Owner's to name.
        KeyDecl::new(keys::LIVE_FILLER, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable).risky(),
    ]
}

fn role_presets() -> Vec<RolePreset> {
    let mut all = Vec::new();
    for verb in declared_verbs() {
        if !all.contains(&verb.power) {
            all.push(verb.power);
        }
    }
    // A Member and a Delegate read, propose and send cards. A withdrawal has no way back by a verb of this pack, so
    // it is the Admin's (and the Owner's): with no filler set no version is live, and any version could be withdrawn.
    let without_withdraw: Vec<Name> = all
        .iter()
        .filter(|power| **power != verbs::WITHDRAW)
        .cloned()
        .collect();
    vec![RolePreset { role: roles::ADMIN, powers: all }, RolePreset { role: roles::MEMBER, powers: without_withdraw.clone() }, RolePreset { role: roles::DELEGATE, powers: without_withdraw }]
}
