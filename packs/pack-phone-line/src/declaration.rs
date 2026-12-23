//! The declaration of `phone`: everything the core carries it by. Data only.

use crate::forms::{names as form, platform, provider};
use crate::{PACK, effects, entries, keys, kinds, port, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, ShownTo, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 4, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The verbs this pack calls of other packs (each in the Grant it asks for itself).
pub mod called {
    use super::Name;
    // NAMES[channel-identity]: `identity.read` (`ReadArgs::Address`), the line's address, its agent and provider.
    pub const IDENTITY_READ: Name = Name::new("identity.read");
    // NAMES[channel-identity]: `identity.read.own`, the answer's read of the agent's own line.
    pub const IDENTITY_READ_OWN: Name = Name::new("identity.read.own");
    // NAMES[voice]: `voice.session` (the page of bd81f25e), started by the answer.
    pub const VOICE_SESSION: Name = Name::new("voice.session");
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![call_kind()];
    d.effects = vec![EffectDecl { name: effects::CALL_ROWS, guarded: false }];
    d.verbs = [own_verbs(), port_entries()].concat();
    d.keys = line_keys();
    d.ports_offered = vec![bridge_port()];
    d.ports_filled = vec![platform::PORT, provider::PORT, port::BRIDGE];
    // The line's address and reach are read before the voice session starts.
    let own = [
        verbs::ARRIVE,
        verbs::ANSWER,
        called::IDENTITY_READ,
        called::IDENTITY_READ_OWN,
        powers::READ,
        called::VOICE_SESSION,
    ];
    let filled = [entries::PLATFORM_DESCRIBE, entries::PROVIDER_DESCRIBE, entries::PROVIDER_PROVISION, entries::PROVIDER_PROVE, entries::PROVIDER_RELEASE, entries::PROVIDER_SIGNALS];
    d.grant_asked = GrantAsked { powers: own.into_iter().chain(filled).collect() };
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        // The Owner switches the line, sets the reach, reviews and reads; no role is given them by default.
        role_presets: Vec::new(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// One row per call, keyed by the line's agent: it goes with that agent's erase (`people.person`).
fn call_kind() -> KindDecl {
    KindDecl::new(kinds::CALL, kinds::CALL, Shape::Table)
        .goes_with(&[Name::new("people.person")])
        .both_stand()
}

fn own_verbs() -> Vec<VerbDecl> {
    let rows = [effects::CALL_ROWS];
    // An arrival is never held (the lead's ruling on PHONE-ARRIVE-ASKS): the bridge's own report of what already
    // happened outside the vault; it sends nothing, spends nothing and reaches nobody outside. The entry of the pack's
    // own port, as `identity`'s own signal entry: a provider's own act reaches it as a fill, with no ask.
    let arrive = VerbDecl::write(verbs::ARRIVE, form::REPORT, form::CALL_CHANGED, REVERSIBLE_WORK, Undo::Unstated, &rows).filling(port::BRIDGE, port::ARRIVED);
    // What was said is not taken back; the call is ended through `voice`. It shows to the caller (a contact).
    // Its answer carries the session's state for the bridge: not kept (a repeat is told "done, not at hand").
    let answer = VerbDecl {
        losses: vec![Loss::SecretLeaving],
        shows_to: ShownTo::Input { people: false, contacts: true },
        answer_not_kept: true,
        ..VerbDecl::write(verbs::ANSWER, form::CALL_REF, form::ANSWERED, OUTBOUND_SEND, Undo::OneWay, &rows)
    };
    let review = VerbDecl::write(verbs::REVIEW, form::REVIEW_ARGS, form::REVIEW_ARGS, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::REVIEW }, &rows);
    vec![arrive, answer, review, VerbDecl::read(verbs::READ, form::READ_ARGS, form::CALLS)]
}

/// The pack's own port: one operation, answered inside the vault by `phone.arrive`.
fn bridge_port() -> PortDecl {
    PortDecl::new(port::BRIDGE, form::REPORT, form::CALL_CHANGED).with(PortOperation::new(port::ARRIVED, Reach::Inside, form::REPORT, form::CALL_CHANGED))
}

/// One entry per operation filled. Each sends nothing and writes nothing: reads (a write with no effect is refused
/// at the install). The make of a number refuses before anything is asked of the bridge (`phone.rent_has_no_hold`).
fn port_entries() -> Vec<VerbDecl> {
    let fill = |entry: Name, input: Name, output: Name, port: Name, operation: Name| VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::read(entry, input, output).filling(port, operation) };
    vec![
        fill(entries::PLATFORM_DESCRIBE, platform::NOTHING, platform::DESCRIBED, platform::PORT, platform::DESCRIBE),
        fill(entries::PROVIDER_DESCRIBE, provider::NOTHING, provider::DESCRIBED, provider::PORT, provider::DESCRIBE),
        fill(entries::PROVIDER_PROVISION, provider::PROVISION_REQUEST, provider::PROVISIONED, provider::PORT, provider::PROVISION),
        fill(entries::PROVIDER_PROVE, provider::PROVE_REQUEST, provider::PROVED, provider::PORT, provider::PROVE),
        fill(entries::PROVIDER_RELEASE, provider::RELEASE_REQUEST, provider::RELEASED, provider::PORT, provider::RELEASE),
        fill(entries::PROVIDER_SIGNALS, provider::SIGNALS_REQUEST, provider::SIGNALS_SEEN, provider::PORT, provider::SIGNALS),
    ]
}

/// The switch, reach and picked documents are risky; the recording announcement is normal.
/// Only the two reach keys also admit an item slot for each phone line's identity.
/// `phone.transcript` waits for a reader: `voice.session` has no "keep no turns" field
/// (NAMES-GAP[voice]; `voice` reads its own `voice.transcripts.keep`).
fn line_keys() -> Vec<KeyDecl> {
    let general = [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person];
    let places = [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person, PlaceKind::Item];
    let caller_history = Value::Name(crate::reach::CALLER_HISTORY);
    vec![
        KeyDecl::new(
            keys::LINE_ON,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&general)
        .risky(),
        KeyDecl::new(
            keys::REACH,
            caller_history.clone(),
            caller_history,
            CompareRule::NotComparable,
        )
        .at(&places)
        .risky(),
        KeyDecl::new(
            keys::REACH_DOCUMENTS,
            Value::List(Vec::new()),
            Value::List(Vec::new()),
            CompareRule::NotComparable,
        )
        .at(&places)
        .risky(),
        KeyDecl::new(
            keys::RECORDING,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::NotComparable,
        )
        .at(&general),
    ]
}
