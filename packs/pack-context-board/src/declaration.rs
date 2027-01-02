//! The declaration of the context board: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::body::legacy_shape::shipped_value;
use crate::{PACK, effects, keys, kinds, outside, port, presets, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{
    AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType,
};
use core_pack_api::layout::DocumentLayout;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{DocumentForm, KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BlockKind, BodyForm, Declaration, DefinitionDecl, EffectDecl, FileDecl, PortDecl,
    PortOperation, Reach, RolePreset, ShownTo, Undo, VerbDecl, Version,
};

pub const VERSION: Version = Version::new(0, 14, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The kinds of block a view of the board is made of: all there are.
pub(crate) const VIEW_BLOCKS: [BlockKind; 4] = [
    BlockKind::Program,
    BlockKind::Query,
    BlockKind::Reference,
    BlockKind::Text,
];

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // Frames and pins go with their sources. Personal rows also go with the reader,
    // and shared pins with the room.
    let shown_to_readers_of_sources = |kind: Name| {
        KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources)
    };
    let person = [Name::new("people.person")];
    d.kinds = vec![
        shown_to_readers_of_sources(kinds::FRAME).goes_with(&person),
        KindDecl::new(kinds::LAYOUT, kinds::LAYOUT, Shape::Table)
            .goes_with(&person)
            .both_stand(),
        shown_to_readers_of_sources(kinds::PIN)
            .goes_with(&person)
            .both_stand(),
        shown_to_readers_of_sources(kinds::ROOM_PIN)
            .goes_with(&[Name::new("scope.room_roster")])
            .both_stand(),
        KindDecl::new(kinds::ROOM_PIN_POLICY, kinds::ROOM_PIN_POLICY, Shape::Table)
            .goes_with(&[Name::new("scope.room_roster")])
            .both_stand(),
        view_kind(kinds::TURN_VIEW).both_stand(),
        view_kind(kinds::START_VIEW).both_stand(),
    ];
    d.definitions = [
        (kinds::TURN_VIEW, presets::TURN_PATH),
        (kinds::START_VIEW, presets::START_PATH),
    ]
    .into_iter()
    .map(|(kind, preset)| DefinitionDecl {
        presets: vec![preset.to_owned()],
        ..DefinitionDecl::new(kind, &VIEW_BLOCKS)
    })
    .collect();
    d.effects = [effects::FRAME_ROWS, effects::LAYOUT_ROWS, effects::PIN_ROWS].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.ports_offered = vec![PortDecl::new(port::SECTION, form::SECTION_REQUEST, form::SECTION_ANSWER).with(PortOperation::new(port::FILL, Reach::Inside, form::SECTION_REQUEST, form::SECTION_ANSWER))];
    d.verbs = declared_verbs();
    // A view may hold a program: these three read it, and a read of a frame reads what a step recorded.
    d.runs_caller_program = vec![verbs::FRAME_BUILD, verbs::FRAME_PEEK, verbs::FRAME_READ];
    d.keys = declared_keys();
    d.retired_keys = retired_keys();
    d.words.receipt_words = vec![words::NONE];
    d.words.error_words = words::ERRORS.to_vec();
    // A member and a delegate (the resident agent's role) hold every verb but the fold, which only the pack that folds
    // the log calls under its own Grant.
    let board_powers: Vec<Name> = d.verbs.iter().map(|verb| verb.name.clone()).filter(|name| name != &verbs::FRAME_FOLD).collect();
    d.words.role_presets = [roles::MEMBER, roles::DELEGATE].map(|role| RolePreset { role, powers: board_powers.clone() }).to_vec();
    // The Grant it asks for itself: the core's read power, and Code Mode's read of a program. A filler's entry reads
    // under the stricter of every holder on the way, and the board is one of them: without the first its fillers are
    // shown no row of Memory's, and without the second a recall asked there runs no plan that holds a program.
    let read = core_pack_api::decls::grant::powers::READ;
    d.grant_asked.powers = [read, outside::CODEMODE_VIEW].into_iter().collect();
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of(presets::TURN_PATH, presets::TURN),
        FileDecl::of(presets::START_PATH, presets::START),
    ];
    d
}

/// A view: a text entity whose blocks stand in a tree beside its words.
fn view_kind(kind: Name) -> KindDecl {
    let shape = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    KindDecl::new(kind, TABLE_ENTITY, shape).laid_out_as(DocumentLayout::Tree)
}

fn declared_verbs() -> Vec<VerbDecl> {
    let frame_rows = [effects::FRAME_ROWS];
    let pin_rows = [effects::PIN_ROWS];
    // A build answers the frame's text: content, so its answer is not kept; a repeat reads the kept frame row.
    // It also makes the reader's waiting layout edits the layout in force, at the first build of a next turn. Its
    // undo is the drop of its frame: the row goes, and the edits that build applied wait again.
    let mut build = VerbDecl::write(verbs::FRAME_BUILD, form::BUILD_ARGS, form::FRAME, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::FRAME_DROP }, &[effects::FRAME_ROWS, effects::LAYOUT_ROWS]).calling(port::SECTION, port::FILL);
    build.answer_not_kept = true;
    // A turn that is spoken shows its frame to an audience: the caller names the people and contacts in the frame of
    // the call, and the Gate narrows what the build reads to what every one of them may see.
    let spoken = ShownTo::Input { people: true, contacts: true };
    build.shows_to = spoken;
    let mut peek = VerbDecl::read(verbs::FRAME_PEEK, form::BUILD_ARGS, form::FRAME).calling(port::SECTION, port::FILL);
    peek.shows_to = spoken;
    vec![
        build,
        peek,
        VerbDecl::read(verbs::FRAME_READ, form::FRAME_REF, form::FRAME),
        VerbDecl::write(verbs::FRAME_FOLD, form::FOLD_ARGS, form::FOLDED, classes::REVERSIBLE_WORK, Undo::OneWay, &frame_rows),
        VerbDecl::write(verbs::FRAME_DROP, form::FRAME_REF, form::DROPPED, classes::REVERSIBLE_WORK, Undo::OneWay, &[effects::FRAME_ROWS, effects::LAYOUT_ROWS]),
        VerbDecl::read(verbs::EXPAND, form::EXPAND_ARGS, form::EXPANDED),
        VerbDecl::write(verbs::LAYOUT_SET, form::LAYOUT_EDITS, form::LAYOUT_STAGED, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::LAYOUT_SET }, &[effects::LAYOUT_ROWS]),
        VerbDecl::write(verbs::PIN_PUT, form::PIN_ARGS, form::PINNED, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::PIN_DROP }, &pin_rows),
        VerbDecl::write(verbs::PIN_DROP, form::PIN_REF, form::PINNED, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::PIN_PUT }, &pin_rows),
        VerbDecl::write(
            verbs::ROOM_PIN_PUT,
            form::ROOM_PIN_PUT_ARGS,
            form::ROOM_PIN,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::ROOM_PIN_DROP,
            },
            &pin_rows,
        ),
        VerbDecl::write(
            verbs::ROOM_PIN_DROP,
            form::ROOM_PIN_DROP_ARGS,
            form::ROOM_PIN_DROPPED,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::ROOM_PIN_PUT,
            },
            &pin_rows,
        ),
        VerbDecl::read(verbs::ROOM_PIN_READ, form::ROOM_PIN_READ_ARGS, form::ROOM_PINS),
        VerbDecl::write(
            verbs::ROOM_PIN_POLICY_SET,
            form::ROOM_PIN_POLICY_SET_ARGS,
            form::ROOM_PIN_POLICY,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::ROOM_PIN_POLICY_SET,
            },
            &pin_rows,
        ),
        VerbDecl::read(
            verbs::ROOM_PIN_POLICY_READ,
            form::ROOM_PIN_POLICY_READ_ARGS,
            form::ROOM_PIN_POLICY,
        ),
    ]
}

const PEOPLE_PLACES: [PlaceKind; 3] = [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person];

fn smaller(name: Name, default: Value, strictest: i64) -> KeyDecl {
    let rule = CompareRule::SmallerIsStricter;
    KeyDecl::new(name, default, Value::Int(strictest), rule).at(&PEOPLE_PLACES)
}

fn declared_keys() -> Vec<KeyDecl> {
    vec![
        KeyDecl::new(
            keys::RECALL_PUSH_FLOOR,
            Value::Int(250),
            Value::Int(1000),
            CompareRule::LargerIsStricter,
        )
        .at(&PEOPLE_PLACES),
        smaller(keys::START_DEADLINE_MS, Value::Int(10000), 1),
        // The ranking budget of a start: 5000 ms (good defaults B8, 28 Dec 2026). At 250 ms every start on a real vault
        // timed out with no recall; the outer `board.start.deadline_ms` still caps the start, and a fast rank answers sooner.
        smaller(keys::START_RANK_MS, Value::Int(5000), 1),
        KeyDecl::new(
            keys::START_JUDGE,
            Value::Text("off".into()),
            Value::Text("off".into()),
            CompareRule::NotComparable,
        )
        .risky(),
        // RISKY: outside text steering an agent. True is the stricter value.
        KeyDecl::new(
            keys::OUTSIDE_TEXT_FENCED_AS_DATA,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
        // The one limit on what a view may take. Nobody has set it: then nothing is cut for it.
        smaller(keys::CONTEXT_CEILING, Value::Absent, 0).absent(AbsentEnd::Loosest, ValueType::Int),
        // How much of a pinned row a pin's line carries. Nobody has set it: then the whole.
        smaller(keys::PINS_TEXT_BYTES, Value::Absent, 0).absent(AbsentEnd::Loosest, ValueType::Int),
    ]
}

/// The keys that shaped the board before its views did, as they were declared: who may set one, and what a value
/// of it is, are judged as ever. Their defaults are what the presets say.
fn retired_keys() -> Vec<KeyDecl> {
    let one_of_its_own = |name: Name| {
        let shipped = shipped_value(&name);
        KeyDecl::new(name, shipped.clone(), shipped, CompareRule::NotComparable)
    };
    let shipped = |name: Name, strictest| smaller(name.clone(), shipped_value(&name), strictest);
    vec![
        shipped(keys::START_COUNT, 0),
        shipped(keys::START_BYTES, 1),
        one_of_its_own(keys::START_FIT).at(&PEOPLE_PLACES),
        KeyDecl::new(
            keys::START_LABELS_MIN,
            shipped_value(&keys::START_LABELS_MIN),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .at(&PEOPLE_PLACES),
        one_of_its_own(keys::START_RANKING).at(&PEOPLE_PLACES),
        shipped(keys::BUDGET_TOTAL, 1200),
        one_of_its_own(keys::BUDGET_SECTION).at(&PEOPLE_PLACES),
        one_of_its_own(keys::ROWS_SECTION).at(&PEOPLE_PLACES),
        one_of_its_own(keys::COLLAPSE_ORDER),
        one_of_its_own(keys::LAYOUT_DEFAULT).at(&[PlaceKind::Vault, PlaceKind::Project]),
        one_of_its_own(keys::LAYOUT_OVERRIDE).at(&PEOPLE_PLACES),
        one_of_its_own(keys::FOLD_ATTENTION_ROWS),
    ]
}
