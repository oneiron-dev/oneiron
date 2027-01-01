//! The declaration of the pack `loop`: data only. One kind, six verbs of its own (the read of steps, the window, four moments), six keys, the port
//! `dispatch.seat` filled by three entries.

use crate::forms::names as form;
use crate::{PACK, effects, keys, kinds, outside, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers::{READ, WORK};
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Callers, CarryDecl, CarryLive, Declaration, EffectDecl, FileDecl, GrantAsked,
    RolePreset, Undo, VerbDecl, VerbPattern, Version, Words, WorkDecl,
};

pub const VERSION: Version = Version::new(0, 8, 0);

/// The text that tells a model what this seat is and how to write its program. The core stores and hashes it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values (the brief's section 2; old `engine_executor.checkpoint_read.max_limit` for the page's most).
pub const LANGUAGE_DEFAULT: &str = "typescript";
pub const RETRY_WAITS_MS: [i64; 3] = [250, 1000, 4000];
pub const STEPS_PAGE_DEFAULT: i64 = 32;
pub const STEPS_PAGE_MAX: i64 = 128;

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // CHOICE[S1-Q3]: the body is compiled; it is on the path of every turn of our own agents.
    d.body = BodyForm::Compiled;
    // A step is read by whoever may read its place and the row it was made from (the message that woke the run),
    // and the erase of that row takes the step with the reply it kept (sentence 7).
    d.kinds = vec![
        KindDecl::new(kinds::STEP, kinds::STEP, Shape::Table).read_by(ReaderRule::ReadersOfSources),
    ];
    d.effects = vec![
        EffectDecl {
            name: effects::STEP_ROWS,
            guarded: false,
        },
        EffectDecl {
            name: effects::MOMENT,
            guarded: false,
        },
    ];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_filled = vec![outside::DISPATCH_SEAT];
    d.hears = vec![outside::NOTES_EDIT_DELIVERY];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: vec![RolePreset {
            role: roles::MEMBER,
            powers: vec![verbs::STEPS, verbs::TRY],
        }],
    };
    // On a native advance the agent, dispatcher and seat all narrow the guest's calls. Name the
    // note operations and the speech post, not a blanket power. READ also serves the window.
    d.grant_asked = GrantAsked {
        powers: [
            verbs::SEAT_DESCRIBE,
            verbs::SEAT_RUN,
            verbs::SEAT_NOTE,
            verbs::MOMENT_WAKE,
            verbs::MOMENT_GENERATE,
            verbs::MOMENT_REPLY,
            verbs::MOMENT_REST,
            READ,
        ]
        .into_iter()
        .chain(outside::MODEL_CALL_POWERS)
        .chain([
            outside::MODEL_HEAL_REPORT,
            outside::RECALL_ASK,
            outside::CODEMODE_VIEW,
            outside::CODEMODE_EXECUTE,
            outside::CODEMODE_RESUME,
            outside::NOTES_CREATE,
            outside::NOTES_LIST,
            outside::NOTES_BRIEF_VIEW,
            outside::NOTES_EDIT_REQUEST_ANSWER,
            outside::NOTES_SUGGEST,
            outside::NOTES_EDIT,
            outside::TALK_TURN_POST,
            outside::AGENTDEF_GET,
            outside::AGENTDEF_SEAT_OF,
            outside::FOLD_WINDOW,
            outside::BOARD_FRAME_PEEK,
            outside::TALK_READ_ROOM,
            outside::TALK_READ_TURN,
            outside::TALK_READ_SPAN,
            verbs::TRY,
            verbs::CARRY,
            WORK,
        ])
        .collect(),
    };
    // ONE TRY AT THE DOOR (`body::one_try`): `loop.try` is the agent's own call; each call of its reply's program is
    // one work of `loop.carry`, carried as the agent's own act (the core's carried call, one session per work).
    d.work = vec![WorkDecl::new(verbs::CARRY)];
    // The carry itself is declared by `declaration_at_the_door`: its targets must be packs in force at the install.
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The declaration a host links where notes and talk are installed before the loop (host-home): the same, with the
/// carry of one try at the door, `loop.try`, whose targets are the verbs of notes and talk (the core admits a carry
/// only over packs in force at the install, `pack.carry_not_admitted`).
pub fn declaration_at_the_door() -> Declaration {
    let mut d = declaration();
    d.carries = vec![CarryDecl {
        entry: verbs::TRY,
        targets: vec![
            VerbPattern::Under(Name::new("notes")),
            VerbPattern::Under(Name::new("talk")),
        ],
        reads_only: false,
        live: CarryLive::Run,
    }];
    d
}

/// A moment is a verb that writes nothing: other packs bind hooks before and after it (the brief, REWRITE row 3).
/// Its one effect is the moment itself, reached by nothing guarded.
fn moment(name: Name) -> VerbDecl {
    VerbDecl::write(
        name,
        form::MOMENT,
        form::NOTHING,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::MOMENT],
    )
}

fn declared_verbs() -> Vec<VerbDecl> {
    // The run entry writes the step rows; it is done once per try and its answer (the try's end) holds no word.
    let run = VerbDecl::write(
        verbs::SEAT_RUN,
        form::SEAT_RUN,
        form::SEAT_ENDED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::STEP_ROWS],
    )
    .filling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    // A note is taken by no run between tries yet (need G162): the entry writes nothing and takes nothing, so it is
    // declared as the read it is (a write must reach an effect), as seat-endpoint declares its own.
    let note = VerbDecl::read(verbs::SEAT_NOTE, form::SEAT_NOTE, form::SEAT_NOTED)
        .filling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_NOTE);
    vec![
        VerbDecl::read(verbs::STEPS, form::STEPS_ASKED, form::STEPS_SHOWN),
        VerbDecl::read(verbs::WINDOW, form::WINDOW_ASKED, form::WINDOW),
        moment(verbs::MOMENT_WAKE),
        moment(verbs::MOMENT_GENERATE),
        moment(verbs::MOMENT_REPLY),
        moment(verbs::MOMENT_REST),
        VerbDecl::read(
            verbs::SEAT_DESCRIBE,
            form::SEAT_NOTHING,
            form::SEAT_DESCRIBED,
        )
        .filling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_DESCRIBE),
        run,
        note,
        VerbDecl::write(
            verbs::TRY,
            form::TRY_ASKED,
            form::TRY_DONE,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::STEP_ROWS],
        ),
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                verbs::CARRY,
                form::CARRIED,
                form::NOTHING,
                STANDING_GRANT_WORK,
                Undo::Unstated,
                &[effects::STEP_ROWS],
            )
        },
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64, rule: CompareRule| {
        KeyDecl::new(name, Value::Int(value), Value::Int(value), rule)
    };
    let waits = Value::List(RETRY_WAITS_MS.iter().map(|ms| Value::Int(*ms)).collect());
    let language = Value::Text(LANGUAGE_DEFAULT.to_owned());
    vec![
        // The other value is `javascript`; a person's own choice for their agents.
        KeyDecl::new(
            keys::LANGUAGE,
            language.clone(),
            language,
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Person]),
        // The waits before a model call is tried again; after the last the try parks. The pack holds the values only.
        KeyDecl::new(
            keys::RETRY_WAITS,
            waits.clone(),
            waits,
            CompareRule::NotComparable,
        ),
        int(
            keys::STEPS_PAGE_DEFAULT,
            STEPS_PAGE_DEFAULT,
            CompareRule::NotComparable,
        ),
        // Smaller is stricter; a stored 0 reads as 1.
        int(
            keys::STEPS_PAGE_MAX,
            STEPS_PAGE_MAX,
            CompareRule::SmallerIsStricter,
        ),
        // Not set: a page shows a step's reply and console whole, and a try's model call has no deadline.
        not_set(keys::REPLY_KEPT_BYTES_MAX),
        not_set(keys::CONSOLE_INLINE_BYTES),
        not_set(keys::TRY_WRAP_AFTER_MS),
    ]
}

/// A limit nobody set: `Absent`, the loosest. A smaller number is stricter, and 0 the strictest.
fn not_set(name: Name) -> KeyDecl {
    KeyDecl::new(
        name,
        Value::Absent,
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )
    .absent(AbsentEnd::Loosest, ValueType::Int)
}
