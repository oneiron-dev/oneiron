//! The declaration of the channels pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, effects, keys, kinds, port, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, PlaceFrom, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values of the numbers the old code held as constants.
pub mod defaults {
    /// Old `crates/oneiron/src/outbound/send_lookup.rs`, `UNCERTAIN_SEND_LOOKUP_DELAY_SECS` (60 seconds): how long
    /// a send that came back with no answer waits before its look-up, so that a service whose sent messages can
    /// be found only a moment after it takes one shows it.
    pub const LOOKUP_AFTER_MS: i64 = 60_000;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = [effects::SEND, effects::DELIVERY_ROWS, effects::THREAD_ROWS].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![
        JobDecl::new(verbs::SETTLE, When::PerArming).at_its_subject().under_power(verbs::SETTLE),
        JobDecl::new(verbs::RELEASE, When::PerArming).at_its_subject().under_power(verbs::RELEASE),
    ];
    d.ports_offered = vec![platform_port()];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: Vec::new(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // The work no person starts: the look-up of one send and the release of one waiting send, each of which reads
    // the delivery's turn and thread through Memory.
    d.grant_asked = GrantAsked { powers: [verbs::SETTLE, verbs::RELEASE, core_pack_api::decls::grant::powers::READ].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds, each with what it is erased with.
fn declared_kinds() -> Vec<KindDecl> {
    vec![
        // A thread is a record of Memory's: the conversation's id and the identity's address go with its erase.
        KindDecl { erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK], ..KindDecl::new(kinds::THREAD, TABLE_RECORD, Shape::Record) },
        // A delivery names its turn as a source: the turn's readers read it, and the turn's erase takes it.
        KindDecl::new(kinds::DELIVERY, kinds::TABLE_DELIVERY, Shape::Table).read_by(ReaderRule::ReadersOfSources),
    ]
}

/// The port a platform pack fills. Every operation answers inside the vault: the platform pack owns its wire.
fn platform_port() -> PortDecl {
    let inside = |name: Name, request: Name, answer: Name| PortOperation::new(name, Reach::Inside, request, answer);
    PortDecl::new(port::PLATFORM, form::ENCODE_REQUEST, form::ENCODED)
        .with(inside(port::DESCRIBE, form::NOTHING, form::DESCRIBED))
        .with(inside(port::ENCODE, form::ENCODE_REQUEST, form::ENCODED))
        .with(inside(port::DECODE, form::DECODE_REQUEST, form::DECODED))
        .with(inside(port::SENDER_CHECK, form::SENDER_CHECK_REQUEST, form::SENDER_CHECKED))
        .with(inside(port::PULL_PLAN, form::PULL_REQUEST, form::PULLED))
        .with(inside(port::LOOKUP, form::LOOKUP_REQUEST, form::LOOKED_UP))
}

fn declared_verbs() -> Vec<VerbDecl> {
    let work = |name: Name, input: Name, output: Name, undo: Undo, fx: &[Name]| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, fx);
    // CHOICE[chan-one-send]: one send verb for every identity. CHOICE[chan-4]: its undo is the cancel while the
    // delivery waits inside the undo window; with the window at 0 the word leaves in the act and is one-way, and
    // the Gate judges it so (it reads the value of the window the verb names). The window is the pack's own key
    // because a body is handed only the keys its own pack declared: the core's one undo-send window cannot be
    // read here, and naming a window the body cannot apply would be an untrue undo (request CHAN-R2).
    let mut send = VerbDecl::write(verbs::SEND, form::SEND_ARGS, form::SENT, OUTBOUND_SEND, Undo::ByVerbWithin { verb: verbs::CANCEL, window: keys::UNDO_WINDOW }, &[effects::SEND, effects::DELIVERY_ROWS])
        .calling(port::PLATFORM, port::DESCRIBE)
        .calling(port::PLATFORM, port::ENCODE);
    send.place = PlaceFrom::Input;
    send.losses = vec![Loss::SecretLeaving];
    // No verb of the pack makes a cancelled send wait again: a new send is a new act.
    let cancel = work(verbs::CANCEL, form::DELIVERY_REF, form::SENT, Undo::Unstated, &[effects::DELIVERY_ROWS]);
    // A settlement records what the platform answered: no verb takes it back.
    let settle = work(verbs::SETTLE, form::NOTHING, form::SENT, Undo::Unstated, &[effects::DELIVERY_ROWS]).calling(port::PLATFORM, port::LOOKUP);
    let release = VerbDecl::write(verbs::RELEASE, form::NOTHING, form::SENT, OUTBOUND_SEND, Undo::OneWay, &[effects::SEND, effects::DELIVERY_ROWS]).calling(port::PLATFORM, port::ENCODE);
    // A thread's row is a record: it is not bound again in place, and Memory's archive or erase takes it back.
    let bind = work(verbs::THREAD_BIND, form::BIND_ARGS, form::BOUND, Undo::Unstated, &[effects::THREAD_ROWS]);
    let read = VerbDecl::read(verbs::READ, form::READ_ARGS, form::READ_ANSWER).calling(port::PLATFORM, port::DESCRIBE);
    vec![send, cancel, settle, release, bind, read]
}

/// The Setting keys, each with its default. Both are NORMAL.
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    vec![int(keys::UNDO_WINDOW, 0), int(keys::LOOKUP_AFTER_MS, defaults::LOOKUP_AFTER_MS)]
}

/// Who may do what by default: a member reads and sends in the places they are in; a send still meets the mode of
/// its class.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    let member = vec![verbs::READ, verbs::SEND, verbs::CANCEL];
    let admin: Vec<Name> = member.iter().cloned().chain([verbs::THREAD_BIND]).collect();
    vec![RolePreset { role: ADMIN, powers: admin }, RolePreset { role: MEMBER, powers: member }]
}
