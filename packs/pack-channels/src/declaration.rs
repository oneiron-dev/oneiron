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
use core_pack_api::Citation;

pub const VERSION: Version = Version::new(0, 3, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values of the numbers the old code held as constants.
pub mod defaults {
    /// Old `crates/oneiron/src/outbound/send_lookup.rs`, `UNCERTAIN_SEND_LOOKUP_DELAY_SECS` (60 seconds): how long
    /// a send that came back with no answer waits before its look-up, so that a service whose sent messages can
    /// be found only a moment after it takes one shows it.
    pub const LOOKUP_AFTER_MS: i64 = 60_000;
    /// The same file, `UNCERTAIN_SEND_ANSWER_POLL_SECS` (300 seconds): how often a send held for the Owner's answer
    /// is read again. His answer may come from any machine; nothing is gained by asking the platform sooner.
    pub const LOOKUP_HELD_AFTER_MS: i64 = 300_000;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = [effects::SEND, effects::DELIVERY_ROWS, effects::THREAD_ROWS].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![JobDecl::new(verbs::LOOK_UP, When::PerArming).at_its_subject().under_power(verbs::LOOK_UP)];
    d.ports_offered = vec![platform_port()];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: vec![words::DELIVERED_TO_CHANNEL],
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // The work no person starts: the look-up of one send, which reads the delivery through Memory. And the one verb
    // of another pack a send calls: who speaks in a thread is `identity.select`'s answer.
    d.grant_asked = GrantAsked { powers: [verbs::LOOK_UP, core_pack_api::decls::grant::powers::READ, crate::identity::SELECT].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    // A channel's transport handle: it holds no words and no field, only its binding hangs on it.
    d.cited = vec![(kinds::THREAD, Citation::NotAThing)];
    d
}

/// The kinds, each with what it is erased with.
fn declared_kinds() -> Vec<KindDecl> {
    vec![
        // A thread is a record of Memory's. Its binding row (the conversation's id and the addresses of that
        // destination's contacts), which sits under the thread's stored id, goes with its erase.
        KindDecl { erased_with: vec![kinds::BINDING, KIND_LINEAGE, KIND_ARCHIVE_MARK], ..KindDecl::new(kinds::THREAD, TABLE_RECORD, Shape::Record) },
        // A binding is a destination and its contacts' addresses; the body gives it only beside its thread's record,
        // which Memory narrows.
        KindDecl::new(kinds::BINDING, kinds::TABLE_BINDING, Shape::Table).both_stand(),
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
    // CHOICE[chan-one-send]: one send verb for every identity. CHOICE[chan-4]: its undo is declared as it is today,
    // one-way: a word that left cannot be taken back, and nothing waits in a row of this pack to be released. A
    // send that waited in the pack's own row and was released by the pack's own act would leave without the
    // sender's admission, his audience and the approved revision of its source: that wait is the core's one
    // undo-send window (request CHAN-R2), and until it stands a send leaves in its own act or is held by the Gate.
    let mut send = VerbDecl::write(verbs::SEND, form::SEND_ARGS, form::SENT, OUTBOUND_SEND, Undo::OneWay, &[effects::SEND, effects::DELIVERY_ROWS])
        .calling(port::PLATFORM, port::DESCRIBE)
        .calling(port::PLATFORM, port::ENCODE);
    send.place = PlaceFrom::Input;
    // The frame names who the send reaches; the body refuses a frame that is not exactly the thread's contacts.
    send.reads_recipients = true;
    send.losses = vec![Loss::SecretLeaving];
    // The look-up job, declared as what it is (not the brief's `channels.settle`, an entry only the core calls,
    // which is not built: request CHAN-R7). It writes what the platform answered; no verb takes that back, and it
    // names no undo so that the pack's own job runs with no ask.
    let look_up = work(verbs::LOOK_UP, form::NOTHING, form::SENT, Undo::Unstated, &[effects::DELIVERY_ROWS]).calling(port::PLATFORM, port::LOOKUP);
    // A thread's binding is a row that changes in place: a bind is taken back by a bind again, or by a bind to
    // nothing.
    let bind = work(verbs::THREAD_BIND, form::BIND_ARGS, form::BOUND, Undo::ByVerb { verb: verbs::THREAD_BIND }, &[effects::THREAD_ROWS]);
    let read = VerbDecl::read(verbs::READ, form::READ_ARGS, form::READ_ANSWER).calling(port::PLATFORM, port::DESCRIBE);
    vec![send, look_up, bind, read]
}

/// The Setting keys, each with its default. NORMAL. (No undo window of the pack's own: no code would read it.)
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    vec![int(keys::LOOKUP_AFTER_MS, defaults::LOOKUP_AFTER_MS), int(keys::LOOKUP_HELD_AFTER_MS, defaults::LOOKUP_HELD_AFTER_MS)]
}

/// Who may do what by default: a member reads and sends in the places they are in; a send still meets the mode of
/// its class.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    let member = vec![verbs::READ, verbs::SEND];
    let admin: Vec<Name> = member.iter().cloned().chain([verbs::THREAD_BIND]).collect();
    vec![RolePreset { role: ADMIN, powers: admin }, RolePreset { role: MEMBER, powers: member }]
}
