//! The declaration of `nativemail`: everything the core carries it by. Data only.

use crate::forms::{port, wire_forms};
use crate::{PACK, effects, entries, keys, kinds, purposes, server_port, wire};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, STANDING_GRANT_WORK};
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The setup skill (the brief's section 2): the two keys, the kept login and its binding for each entry that sends.
pub const SETUP_SKILL: &[u8] = include_bytes!("../skills/setup/SKILL.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: effects::MAILBOX_MADE, guarded: false }, EffectDecl { name: effects::MAKE_OUTCOME_KEPT, guarded: false }];
    // The kind's table is the one its rows are written in (`make_row_key`), not its form's name.
    d.kinds = vec![KindDecl::new(kinds::MAKE, kinds::MAKE, Shape::Table)];
    d.verbs = declared_entries();
    d.keys = server_keys().to_vec();
    // The ONE port filled; the one port offered is the door the server's requests leave through (the base host fills it).
    d.ports_filled = vec![port::PROVIDER];
    d.ports_offered = vec![server_api()];
    // The inherited no-blind-retry rule (FIX 4747 of the old send) for the make: a make nobody can tell of is not sent
    // again by the core; its outcome entry hears a doubt and the offerer's `prove` reads the server back.
    d.never_sent_again = vec![(server_port::PORT, server_port::MAKE)];
    d.grant_asked = GrantAsked { powers: [entries::DESCRIBE, entries::PROVISION, entries::PROVE, entries::RELEASE, entries::SIGNALS, entries::MAKE_OUTCOME].into_iter().collect() };
    d.words = Words { purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(), error_words: vec![crate::body::OTHER_MAILBOX, crate::body::NAME_NOT_DERIVED], ..Words::default() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT), FileDecl::of("skills/setup/SKILL.md", SETUP_SKILL)];
    d.requests.shapes = server_requests();
    d
}

/// Every request this pack sends carries the server's kept login and goes to the host `nativemail.server` names,
/// known only while the vault runs: its rows stand at the bound login's destination (they need the Gate of c-gate-22;
/// a shape with no row is refused `gate.request_not_declared` and nothing of it leaves). Two shapes, as `wire` builds
/// them: the session resource (old `stalwart.rs` 141-155) and the interface's one path, `apiUrl` without its final
/// slash, as the server's release 0.16.0 answers it (`/jmap/`); a server whose `apiUrl` lies elsewhere is refused.
/// Both are Read: the reads go through the read door, which takes only a row sorted Read, and the make is a POST to
/// the same path with the method in its JSON body, so no row can sort it apart (G27). The make's own class is its
/// verb's (`outbound_send`, one-way) and its effect door; the row sorts it, it does not admit it.
fn server_requests() -> Vec<RequestShape> {
    vec![RequestShape::at_the_bound_logins_destination("GET", wire::SESSION_PATH, RequestClass::Read), RequestShape::at_the_bound_logins_destination("POST", wire::API_PATH, RequestClass::Read)]
}

/// Three keys, risky (ruling (a)), at the same places: the broker places the server's key into requests to the host
/// `nativemail.server` names; `nativemail.domain` binds the mail domain a mailbox is made on; `nativemail.login`
/// names the kept login whose value the broker places.
fn server_keys() -> [KeyDecl; 3] {
    let text = |key: Name| KeyDecl::new(key, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Machine]).risky();
    [text(keys::SERVER), text(keys::DOMAIN), text(keys::LOGIN)]
}

/// One entry per operation of `identity.provider`. The make changes the server: a write with its effect; the
/// session, the domain and the read-back are reads. `release` sends nothing: no close that keeps the mailbox is known
/// (old `stalwart.rs` has none), so it answers `identity.not_offered` (a read entry, where the port names a write).
fn declared_entries() -> Vec<VerbDecl> {
    let reads = |verb: VerbDecl| verb.calling(server_port::PORT, server_port::READ);
    // A mailbox made at the server has no way back today (no close, no delete is sent): one-way. Its class is the
    // core's for a request that leaves under a kept login and cannot be called back (the core's own `secret.use` is
    // `outbound_send`, one-way): never on the no-ask path of a standing Grant, and an agent's make waits for a person.
    let mut provision = VerbDecl::write(entries::PROVISION, port::PROVISION_REQUEST, port::PROVISIONED, OUTBOUND_SEND, Undo::OneWay, &[effects::MAILBOX_MADE]);
    // MED 7 of the third reading: the far side's answer to the make is read at an entry only the core calls, as an
    // act of the pack's own: it keeps the answer on the make's row and tells the offerer (`make_told`, a fill of the
    // offerer's own operation, asked of nobody). No guarded effect, never held.
    provision.on_outcome = Some(entries::MAKE_OUTCOME);
    let told = VerbDecl::write(entries::MAKE_OUTCOME, wire_forms::OUTCOME_TOLD, wire_forms::MAKE_READ, STANDING_GRANT_WORK, Undo::Unstated, &[effects::MAKE_OUTCOME_KEPT]).calling(port::PROVIDER, port::MAKE_TOLD);
    let make_outcome = VerbDecl { callers: Callers::CoreOnly, ..told };
    vec![
        VerbDecl::read(entries::DESCRIBE, port::NOTHING, port::DESCRIBED).filling(port::PROVIDER, port::DESCRIBE),
        reads(provision).calling(server_port::PORT, server_port::MAKE).filling(port::PROVIDER, port::PROVISION),
        reads(VerbDecl::read(entries::PROVE, port::PROVE_REQUEST, port::PROVED)).filling(port::PROVIDER, port::PROVE),
        // A write with no effect is refused at install (`pack.write_without_effect`): it sends nothing, so it is a read.
        VerbDecl::read(entries::RELEASE, port::RELEASE_REQUEST, port::RELEASED).filling(port::PROVIDER, port::RELEASE),
        reads(VerbDecl::read(entries::SIGNALS, port::SIGNALS_REQUEST, port::SIGNALS_SEEN)).filling(port::PROVIDER, port::SIGNALS),
        make_outcome,
    ]
}

/// The server's interface: reads sent inside the act; the make, an effect. The make declares NO look-up: the Gate's
/// look-up would read a far answer by its status, and no answer of this server proves a make by status alone
/// (NMAIL-LOOKUP-BODY). A lost make is settled by `prove` and by a `provision` asked again that finds the account.
fn server_api() -> PortDecl {
    let (frame, answer) = (wire_forms::REQUEST_FRAME, wire_forms::FAR_ANSWER);
    PortDecl::new(server_port::PORT, frame.clone(), answer.clone())
        .with(PortOperation::new(server_port::READ, Reach::ReadOutside, frame.clone(), answer.clone()))
        .with(PortOperation::new(server_port::MAKE, Reach::EffectOutside, frame, answer))
}

// CHOICE[nmail-2]: the four daily caps of the old engine (crates/oneiron-store/src/write_envelope/identity_reputation.rs, lines 36 to 55) are kept as one table and NOT brought as values: `values` names no place, so a row brought for `delivery.pace` would pace every mail address of the vault (the brief's NEW need, NEED-NOW in LEAD.md). Ruling (b): defaults with their reason; this pack refuses nothing for them.
// NAMES[delivery-policy]: the row form of `delivery.pace`.
/// The sends a day of an address of this provider by its standing: a new address, one that warms, one constrained,
/// one degraded.
pub const PACE_BY_STANDING: [(&str, i64); 4] = [("new", 25), ("warming", 100), ("constrained", 50), ("degraded", 10)];

/// The rows of `delivery.pace` this pack would bring, one per standing, in the row form of `delivery-policy`.
pub fn pace_rows() -> Vec<Value> {
    let reason = "other mail services block a new sending address that sends at volume; the owner may edit this row";
    PACE_BY_STANDING
        .iter()
        .map(|(standing, sends)| {
            let text = |t: &str| Value::Text(t.to_string());
            Value::Map([("platform", text("mail")), ("standing", text(standing)), ("sends", Value::Int(*sends)), ("period", Value::Int(86_400)), ("gap", Value::Int(0)), ("reason", text(reason))].into_iter().map(|(k, v)| (k.to_string(), v)).collect())
        })
        .collect()
}
