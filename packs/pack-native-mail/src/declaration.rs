//! The declaration of `nativemail`: everything the core carries it by. Data only.

use crate::forms::{port, wire_forms};
use crate::{PACK, effects, entries, keys, purposes, server_port};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.effects = [effects::MAILBOX_MADE, effects::MAILBOX_CLOSED].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_entries();
    d.keys = vec![server_key()];
    // The ONE port filled; the one port offered is the door the server's requests leave through (the base host fills it).
    d.ports_filled = vec![port::PROVIDER];
    d.ports_offered = vec![server_api()];
    d.grant_asked = GrantAsked { powers: [entries::DESCRIBE, entries::PROVISION, entries::PROVE, entries::RELEASE, entries::SIGNALS].into_iter().collect() };
    d.words = Words { purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(), ..Words::default() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    // G19: the table of outside requests names a host, and this pack's host is the value of `nativemail.server`,
    // known only while the vault runs. No row is written for a host the declaration cannot know (the brief, section
    // 5; the lead's line for this run): a request leaves only once the core takes a host from a declared key.
    // G27: every request is one path (the JMAP interface's `apiUrl`) whose method is a field of its JSON body; once
    // a row can be written, it is classed with the strictest method used, a write (`wire::STRICTEST_CLASS`).
    d
}

/// One key, risky (ruling (a)): the broker places the server's key into requests to the host it names.
fn server_key() -> KeyDecl {
    KeyDecl::new(keys::SERVER, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Machine]).risky()
}

/// One entry per operation of `identity.provider`. The make and the close change the server: writes, each with its
/// effect; the session, the domain, the read-back and the signals are reads.
fn declared_entries() -> Vec<VerbDecl> {
    let reads = |verb: VerbDecl| verb.calling(server_port::PORT, server_port::READ);
    // A mailbox made is closed by `release`, which keeps its mail: the mailbox is not taken back to "never made".
    let provision = VerbDecl::write(entries::PROVISION, port::PROVISION_REQUEST, port::PROVISIONED, REVERSIBLE_WORK, Undo::Unstated, &[effects::MAILBOX_MADE]);
    // A closed mailbox keeps its mail and can be opened again by the server's administrator: no verb here does it.
    let release = VerbDecl::write(entries::RELEASE, port::RELEASE_REQUEST, port::RELEASED, REVERSIBLE_WORK, Undo::Unstated, &[effects::MAILBOX_CLOSED]);
    vec![
        VerbDecl::read(entries::DESCRIBE, port::NOTHING, port::DESCRIBED).filling(port::PROVIDER, port::DESCRIBE),
        reads(provision).calling(server_port::PORT, server_port::MAKE).filling(port::PROVIDER, port::PROVISION),
        reads(VerbDecl::read(entries::PROVE, port::PROVE_REQUEST, port::PROVED)).filling(port::PROVIDER, port::PROVE),
        reads(release).calling(server_port::PORT, server_port::CLOSE).filling(port::PROVIDER, port::RELEASE),
        reads(VerbDecl::read(entries::SIGNALS, port::SIGNALS_REQUEST, port::SIGNALS_SEEN)).filling(port::PROVIDER, port::SIGNALS),
    ]
}

/// The server's interface: reads sent inside the act; the make, an effect the read-back can ask about; the close.
fn server_api() -> PortDecl {
    let (frame, answer) = (wire_forms::REQUEST_FRAME, wire_forms::FAR_ANSWER);
    let make = PortOperation { look_up: true, ..PortOperation::new(server_port::MAKE, Reach::EffectOutside, frame.clone(), answer.clone()) };
    PortDecl::new(server_port::PORT, frame.clone(), answer.clone())
        .with(PortOperation::new(server_port::READ, Reach::ReadOutside, frame.clone(), answer.clone()))
        .with(make)
        .with(PortOperation::new(server_port::CLOSE, Reach::EffectOutside, frame, answer))
}
