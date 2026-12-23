//! The declaration of the calendar pack: everything the core carries it by. Data only.

mod account_source;

use crate::forms::names as form;
use crate::{PACK, effects, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, WorkDecl, Words};

pub const VERSION: Version = Version::new(0, 4, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values of the numbers the old code held as constants.
pub mod defaults {
    /// Old `crates/oneiron/src/calendar/setting_keys.rs`: a pull every ten to fifteen minutes.
    pub const PULL_EVERY_SECS_MIN: i64 = 600;
    pub const PULL_EVERY_SECS_MAX: i64 = 900;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    // The rows of the pack, and the read of a far calendar through the port (the pull's): neither is guarded.
    // A text handed to a connector to write at the service is a send: guarded.
    // The hand-over of an approved push by a try of the pack's work is not guarded a second time: the send was
    // judged at `calendar.push`, and the connector's own entry is judged by itself when the try calls it.
    d.effects = vec![EffectDecl { name: effects::ROWS, guarded: false }, EffectDecl { name: effects::WIRE_READ, guarded: false }, EffectDecl { name: effects::SENT_OUTSIDE, guarded: true }, EffectDecl { name: effects::WIRE_HANDED, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // One pull for each attached account, armed by the attach and armed again by each pull (need G81).
    // One look-up for each push whose outcome is not known, armed by the push for its own row.
    d.jobs = vec![JobDecl::new(verbs::PULL, When::PerArming).at_its_subject().under_power(verbs::PULL), JobDecl::new(verbs::PUSH_SETTLE, When::PerArming).at_its_subject().under_power(verbs::PUSH_SETTLE)];
    // The write of one committed push: one piece of work for each approved push. A try that finds the connector's
    // entry held for an ask cannot wait; it ends in the Gate's word and the next try finds that same held entry.
    // And the settle of what an account's pull landed waiting, on Memory's verdict: one piece for each such act.
    d.work = vec![WorkDecl::new(verbs::PUSH_WRITE).may_be_taken_again(&[Name::new("gate.work_entry_guarded")]), WorkDecl::new(verbs::PULL_SETTLE)];
    d.ports_offered = vec![wire_port()];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // The work no person starts: the pull of an attached account, the look-up of a push. Nothing that sends.
    // And mail's verbs that an invitation calls from inside its own act: the Gate asks every holder on the way of
    // a nested call for the verb's power, the pack among them. They give the pack's own jobs nothing: none calls them.
    use crate::forms::mail;
    let of_mail = [mail::ACCOUNT_LIST, mail::DRAFT_PUT, mail::DRAFT_PUT_PARTS, mail::DRAFT_READ, mail::DRAFT_DISCARD, mail::MESSAGE_SEND];
    d.grant_asked = GrantAsked { powers: [verbs::PULL, verbs::PUSH_SETTLE, verbs::PUSH_WRITE, verbs::PULL_SETTLE, core_pack_api::decls::grant::powers::READ].into_iter().chain(of_mail).collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds. An event is an Entity with a document; each fact of it is a Claim whose kind is its predicate. The
/// event's erase takes its claims, its kept calendar text, its lineage and its archive mark. A kept calendar text
/// is a row of the pack's own table that is READ BY THE READERS OF ITS SOURCES: every put of it is Memory's move
/// that writes it FROM its event, so a reader who is not shown the event is not given its text. The account's
/// table carries no reader rule and no word of an event: only this body reads it, cut to the call's place.
fn declared_kinds() -> Vec<KindDecl> {
    let mut event = KindDecl::new(kinds::EVENT, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    event.indexed.words = true;
    event.erased_with = kinds::CLAIMS.iter().cloned().chain([kinds::SOURCE_TEXT, kinds::PUSH_STATE, kinds::INVITE_STATE, KIND_LINEAGE, KIND_ARCHIVE_MARK]).collect();
    // What is stated of an event stands beside what another machine stated; its origin and its passports are the
    // import's own upkeep.
    let claim = |name: &Name| {
        let claim = KindDecl::new(name.clone(), TABLE_CLAIM, Shape::Claim);
        if [kinds::ORIGIN, kinds::PASSPORT].contains(name) { claim } else { claim.both_stand() }
    };
    let table = |name: Name| KindDecl::new(name.clone(), name, Shape::Table);
    let from_its_event = |name: Name| table(name).read_by(ReaderRule::ReadersOfSources);
    std::iter::once(event.both_stand()).chain(kinds::CLAIMS.iter().map(claim)).chain([from_its_event(kinds::SOURCE_TEXT), from_its_event(kinds::PUSH_STATE), from_its_event(kinds::INVITE_STATE), table(kinds::ACCOUNT).both_stand()]).collect()
}

/// The port a connector pack fills. Every member answers inside the vault, while the caller's body runs; the
/// connector's own entry is what leaves (its declared requests, its login). `list`, `fetch`, `discover` and
/// `look_up` read; `put` and `remove` change the service.
fn wire_port() -> PortDecl {
    let member = |name: Name, request: Name, answer: Name| PortOperation::new(name, Reach::Inside, request, answer);
    PortDecl::new(ports::WIRE, form::WIRE_LIST, form::WIRE_LISTING)
        .with(member(ports::DISCOVER, form::WIRE_DISCOVER, form::WIRE_CALENDARS))
        .with(member(ports::LIST, form::WIRE_LIST, form::WIRE_LISTING))
        .with(member(ports::FETCH, form::WIRE_FETCH, form::WIRE_FETCHED))
        .with(member(ports::PUT, form::WIRE_PUT, form::WIRE_PUT_ANSWER))
        .with(member(ports::REMOVE, form::WIRE_REMOVE, form::WIRE_REMOVED))
        .with(member(ports::LOOK_UP, form::WIRE_LOOK_UP, form::WIRE_LOOKED_UP))
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[effects::ROWS]);
    vec![
        VerbDecl::read(verbs::READ, form::EVENT_REF, form::EVENT_SEEN),
        VerbDecl::read(verbs::PASSPORT_READ, form::EVENT_REF, form::PASSPORTS_SEEN),
        VerbDecl::read(verbs::OCCURRENCES, form::OCCURRENCES_QUERY, form::OCCURRENCES),
        VerbDecl::read(verbs::BUSY, form::BUSY_QUERY, form::BUSY),
        VerbDecl::read(verbs::TITLES, form::OCCURRENCES_QUERY, form::TITLES),
        VerbDecl::read(verbs::REVIEW_LIST, form::REVIEW_REF, form::REVIEW_LIST),
        // No true inverse is declared: a FIRST put has no put before it to write back, and a put over an event
        // writes back only what its caller still holds of the revision before. The undo is not stated.
        write(verbs::EVENT_PUT, form::EVENT_PUT, form::EVENT_PUT_OUTPUT, Undo::Unstated),
        // A cancel is a status claim and the row stays: a put writes the event confirmed again.
        write(verbs::EVENT_CANCEL, form::EVENT_REF, form::EVENT_PUT_OUTPUT, Undo::ByVerb { verb: verbs::EVENT_PUT }),
        // No verb takes an import back yet: the undo is not stated.
        write(verbs::IMPORT, form::IMPORT_ARGS, form::IMPORT_OUTPUT, Undo::Unstated),
        write(verbs::REVIEW_SETTLE, form::SETTLE_ARGS, form::SETTLE_OUTPUT, Undo::OneWay),
        write(verbs::ACCOUNT_ATTACH, form::ACCOUNT_ARGS, form::ACCOUNT_SEEN, Undo::ByVerb { verb: verbs::ACCOUNT_DETACH }),
        // A detach writes the row detached and DROPS ITS CURSOR; an attach after it writes the row attached again
        // and cannot bring the cursor back (the next pull lists the calendar whole). The undo is not stated.
        write(verbs::ACCOUNT_DETACH, form::ACCOUNT_REF, form::ACCOUNT_SEEN, Undo::Unstated),
        // A pause writes the row paused and disarms its pull; the attach of the same account takes it up again.
        write(verbs::ACCOUNT_PAUSE, form::ACCOUNT_REF, form::ACCOUNT_SEEN, Undo::ByVerb { verb: verbs::ACCOUNT_ATTACH }),
        // The pull writes rows and reads the far calendar through the port's `list` and `fetch`.
        VerbDecl::write(verbs::PULL, form::ACCOUNT_REF, form::PULL_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::ROWS, effects::WIRE_READ]).calling(ports::WIRE, ports::LIST).calling(ports::WIRE, ports::FETCH),
        // A push is a send: the event's text is written to a calendar that people outside read. It asks the wire
        // what the service holds and commits the push with the condition "unchanged since it was read"; the text
        // is handed over by the pack's work. ONE-WAY: what was sent is not taken back; a correcting push is a
        // fresh act with its own approval.
        VerbDecl::write(verbs::PUSH, form::PUSH_ARGS, form::PUSH_OUTPUT, OUTBOUND_SEND, Undo::OneWay, &[effects::ROWS, effects::SENT_OUTSIDE]).calling(ports::WIRE, ports::LOOK_UP),
        // The entry of the pack's work that hands one committed push to the connector: only the core calls it.
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::PUSH_WRITE, form::WORK_TRY, form::NOTHING, STANDING_GRANT_WORK, Undo::Unstated, &[effects::ROWS, effects::WIRE_HANDED]).calling(ports::WIRE, ports::PUT) },
        // The entry of the pack's work that settles what an account's pull landed waiting, on Memory's verdict: it
        // writes rows and nothing leaves with it. Only the core calls it.
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::PULL_SETTLE, form::WORK_TRY, form::NOTHING, STANDING_GRANT_WORK, Undo::Unstated, &[effects::ROWS]) },
        // An invitation is a send to people outside, and it is not taken back (a later cancel is a new send). The
        // verb writes a draft of mail's and a row of its own; what leaves, leaves by mail's own send, a nested
        // call that mail asks its person about. The recipients are in the frame.
        VerbDecl { reads_recipients: true, ..VerbDecl::write(verbs::INVITE_SEND, form::INVITE_ARGS, form::INVITE_OUTPUT, OUTBOUND_SEND, Undo::OneWay, &[effects::ROWS, effects::SENT_OUTSIDE]) },
        // The look-up of a push: it reads the far calendar and writes rows. Nothing leaves with it.
        VerbDecl::write(verbs::PUSH_SETTLE, form::PUSH_REF, form::PUSH_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::ROWS, effects::WIRE_READ]).calling(ports::WIRE, ports::LOOK_UP),
    ]
}

/// The Setting keys, each with its default and its mark.
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    // One value for the vault and one for each account, at the account's own row: such a value is kept on the
    // machine it was set on, which is the machine that pulls the account.
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Row]).rows_of(&[kinds::ACCOUNT]).sync(Sync::Install);
    // The two keys the pull reads and the one the invitation reads. The keys of what is not built yet (the
    // review's switch, the screen, the search's page) are not declared: no code reads them. The level of an account
    // as a source is read outside this pack, at the account's row, where the lineage of what it brought leads.
    // Guards outbound calendar invitations (an act in the world): RISKY. On is the stricter.
    let agreement = KeyDecl::new(
        keys::INVITE_REQUIRES_AGREEMENT,
        Value::Bool(true),
        Value::Bool(true),
        CompareRule::TrueIsStricter,
    )
    .sync(Sync::Install)
    .risky();
    // The import Setting, declared exactly as the core's helper does (any other shape admits nothing): one risky
    // value at each account's row, off by default, that only the Owner's own act sets.
    let import_settles = core_pack_api::decls::setting::import_settles_key(keys::IMPORT_SETTLES, &[kinds::ACCOUNT]);
    vec![int(keys::PULL_EVERY_SECS_MIN, PULL_EVERY_SECS_MIN), int(keys::PULL_EVERY_SECS_MAX, PULL_EVERY_SECS_MAX), agreement, import_settles, account_source::key()]
}

/// Who may do what by default: a member reads, puts, cancels and imports; an admin also holds the accounts, the
/// pull by hand and the review.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    use verbs::*;
    let member = vec![READ, PASSPORT_READ, OCCURRENCES, BUSY, TITLES, EVENT_PUT, EVENT_CANCEL, IMPORT];
    // `calendar.push` and `calendar.invite.send` are in no preset: a send is held by a Grant that names it.
    let admin: Vec<Name> = member.iter().cloned().chain([REVIEW_LIST, REVIEW_SETTLE, ACCOUNT_ATTACH, ACCOUNT_DETACH, ACCOUNT_PAUSE, PULL, PUSH_SETTLE]).collect();
    vec![RolePreset { role: ADMIN, powers: admin }, RolePreset { role: MEMBER, powers: member }]
}
