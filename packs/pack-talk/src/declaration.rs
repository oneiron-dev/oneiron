//! The declaration of the pack `talk`: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, board_section, effects, keys, kinds, powers, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, Shape, Travel};
use core_pack_api::{BodyForm, Declaration, EffectDecl, PlaceFrom, RolePreset, Undo, VerbDecl, Version};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's values of the seven keys (the old constants; the design's part 5).
pub const SESSION_IDLE_AFTER_S: i64 = 1200;
pub const STREAM_IDLE_AFTER_S: i64 = 30;
pub const MESSAGE_SPLIT_AT_BYTES: i64 = 1_048_576;
pub const THREAD_FRESH_FOR_S: i64 = 604_800;
pub const REPLY_STRIPS_PAGE_MAX: i64 = 256;
pub const READ_TURN_MODELS_MAX: i64 = 256;
/// The two values of `talk.stream.default`.
pub const STREAM_WHOLE: Name = Name::new("whole");
/// The other value: a caller may also ask for parts on one call, by calling `talk.stream.begin`.
pub const STREAM_PARTS: Name = Name::new("parts");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: effects::ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // One deadline for each open stream, armed at the begin and again at each append; it fires once, as the pack's
    // own act, on the machine that holds the stream's row (the row stays on one machine).
    d.jobs = vec![JobDecl::new(verbs::STREAM_END_IDLE, When::PerArming).at_its_subject().under_power(verbs::STREAM_END_IDLE)];
    d.ports_filled = vec![board_section::PORT];
    d.grant_asked.powers = [verbs::STREAM_END_IDLE, verbs::BOARD_SECTION, core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d.words.receipt_words = receipts::ALL.to_vec();
    d.words.error_words = words::ALL.to_vec();
    // Every role that can be in a room posts and reads; WHERE each may is the room's roster, which is Scope's.
    d.words.role_presets = [roles::DEPUTY, roles::ADMIN, roles::STEWARD, roles::MEMBER, roles::DELEGATE, roles::GUEST]
        .into_iter()
        .map(|role| RolePreset { role, powers: vec![powers::POST, powers::READ] })
        .collect();
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    let one_machine = |why: &str| Travel::StaysOnOneMachine { reason: why.into() };
    // NEED[G50]: `talk.head` (one machine's own choice of the main line, CHOICE[TALK-Q1] A) and `talk.line` (derived,
    // made again from the turns) are declared with the code that writes them, in the keeper's run: both are written
    // only in the commit of a turn or of a head move, and a kind no code writes is not declared.
    // A stream's row and its saved parts are keyed under the person whose turn arrives and go with an erase of that
    // person; they are dropped in the commit that writes the turn.
    let person = [Name::new("people.person")];
    let stream = |kind: Name| KindDecl { travel: one_machine("a turn that arrives is held, one copy, by the machine that takes it"), ..KindDecl::new(kind.clone(), kind, Shape::Table) }.goes_with(&person);
    vec![stream(kinds::STREAM), stream(kinds::STREAM_PART)]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo, power: Name| VerbDecl { power, ..VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[effects::ROWS]) };
    // The room is read from the input: the act is judged at the room's place.
    let at_the_room = |verb: VerbDecl| VerbDecl { place: PlaceFrom::Input, ..verb };
    let read = |name: Name, input: Name, output: Name| VerbDecl { power: powers::READ, ..VerbDecl::read(name, input, output) };
    // NO verb declares a loss. A secret pasted into a turn or a part meets the core's scan at every put of the
    // pack's; the loss `SecretLeaving` is read by the Gate as "this verb hands a kept value over" and holds such a
    // verb back on a copy that has not joined, where a post, a write inside the Store, must go on.
    vec![
        // No verb of this pack takes a post back: Memory's delete by reason is the core's verb. So no undo is stated.
        at_the_room(write(verbs::TURN_POST, form::POST_ARGS, form::POSTED, Undo::Unstated, powers::POST)),
        // It posts a request turn and calls nobody: the author's seat hears the turn and answers in an act of its
        // own. The paid run is that act's, judged there with its own quote and hold: this verb declares no money
        // (a verb that can make money leave names a quote and a payer, and this one takes no hold).
        at_the_room(write(verbs::TURN_ASK_AGAIN, form::ASK_AGAIN_ARGS, form::POSTED, Undo::Unstated, powers::POST)),
        at_the_room(write(verbs::STREAM_BEGIN, form::STREAM_BEGIN_ARGS, form::STREAM_SEEN, Undo::Unstated, powers::POST)),
        write(verbs::STREAM_APPEND, form::STREAM_APPEND_ARGS, form::STREAM_SEEN, Undo::Unstated, powers::POST),
        write(verbs::STREAM_FINISH, form::STREAM_END_ARGS, form::STREAM_ENDED, Undo::Unstated, powers::POST),
        write(verbs::STREAM_CANCEL, form::STREAM_END_ARGS, form::STREAM_ENDED, Undo::Unstated, powers::POST),
        // The job's firing, and nothing else: a person ends a stream with `finish` or `cancel`.
        write(verbs::STREAM_END_IDLE, form::ARMED, form::STREAM_ENDED, Undo::Unstated, verbs::STREAM_END_IDLE),
        write(verbs::HEAD_MOVE, form::HEAD_MOVE_ARGS, form::HEAD_MOVED, Undo::ByVerb { verb: verbs::HEAD_MOVE }, powers::READ),
        // The next turn opens a new session: nothing brings the closed one back.
        write(verbs::SESSION_CLOSE, form::SESSION_CLOSE_ARGS, form::SESSION_CLOSED, Undo::Unstated, powers::POST),
        at_the_room(write(verbs::ROOM_LINK_ORIGIN, form::LINK_ORIGIN_ARGS, form::LINKED, Undo::Unstated, powers::POST)),
        read(verbs::READ_ROOM, form::READ_ROOM_ARGS, form::ROOM_PAGE),
        read(verbs::READ_THREAD, form::READ_THREAD_ARGS, form::THREAD_PAGE),
        read(verbs::READ_REPLIES, form::READ_REPLIES_ARGS, form::REPLIES_PAGE),
        read(verbs::READ_TURN, form::READ_TURN_ARGS, form::TURN_READ),
        read(verbs::READ_SPAN, form::READ_SPAN_ARGS, form::SPAN_READ),
        read(verbs::READ_TURN_MODELS, form::READ_TURN_MODELS_ARGS, form::TURN_MODELS),
        VerbDecl::read(verbs::BOARD_SECTION, form::SECTION_REQUEST, form::SECTION_ANSWER).filling(board_section::PORT, board_section::FILL),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    vec![
        int(keys::SESSION_IDLE_AFTER, SESSION_IDLE_AFTER_S).at(&[PlaceKind::Vault, PlaceKind::Project]),
        // NORMAL (the lead's ruling): with `parts` a part is shown to the room's live readers before the scan, but
        // nothing is stored before the scan and the readers are the room's roster.
        KeyDecl::new(keys::STREAM_DEFAULT, Value::Name(STREAM_WHOLE), Value::Name(STREAM_WHOLE), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Person]),
        int(keys::STREAM_IDLE_AFTER, STREAM_IDLE_AFTER_S).at(&[PlaceKind::Vault, PlaceKind::Person]),
        int(keys::MESSAGE_SPLIT_AT, MESSAGE_SPLIT_AT_BYTES).at(&[PlaceKind::Vault]),
        int(keys::THREAD_FRESH_FOR, THREAD_FRESH_FOR_S).at(&[PlaceKind::Vault, PlaceKind::Project]),
        // Today's `conversation_dag.reply_strips.max_page`: smaller is stricter, and a stored 0 reads as 1.
        KeyDecl::new(keys::REPLY_STRIPS_PAGE_MAX, Value::Int(REPLY_STRIPS_PAGE_MAX), Value::Int(1), CompareRule::SmallerIsStricter).at(&[PlaceKind::Vault]),
        int(keys::READ_TURN_MODELS_MAX, READ_TURN_MODELS_MAX).at(&[PlaceKind::Vault]),
    ]
}
