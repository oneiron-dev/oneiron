//! The declaration of the mail pack: everything the core carries it by. Data only.

mod account_source;

use crate::forms::names as form;
use crate::parse::ParseBounds;
use crate::{JOB_FETCH, PACK, effects, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 5, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = [effects::ACCOUNT_ROWS, effects::MESSAGE_ROWS, effects::DRAFT_ROWS, effects::SEND, effects::SEARCH_LOG_ROWS].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![JobDecl::new(JOB_FETCH, When::Setting(keys::FETCH_EVERY)).on_the_home_machine().may_be_taken_again().under_power(JOB_FETCH)];
    d.ports_offered = vec![service_port()];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: Vec::new(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // The work no person starts: the fetch job, the entry at which the core tells the outcome of a send, and
    // Memory's delete of a copy the service deleted (asked for only while `mail.copy.forget_when_service_deletes`
    // is on).
    use core_pack_api::decls::grant::powers::{DELETE, READ};
    d.grant_asked = GrantAsked { powers: [JOB_FETCH, verbs::MESSAGE_OUTCOME, READ, DELETE].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.requests = crate::wire::gmail::requests();
    d
}

/// The kinds, each with what it is erased with.
fn declared_kinds() -> Vec<KindDecl> {
    let record = |name: Name, erased_with: Vec<Name>| KindDecl { indexed: Indexed { words: true, vector: false, graph: false }, erased_with, ..KindDecl::new(name, TABLE_RECORD, Shape::Record) };
    let table = |name: Name, table: Name| KindDecl::new(name, table, Shape::Table);
    vec![
        table(kinds::ACCOUNT, kinds::TABLE_ACCOUNT).both_stand(),
        table(kinds::CURSOR, kinds::TABLE_CURSOR),
        // A message is a record of Memory's: found by the core's search, reached by an erase with the body absent.
        // Everything of a message that is content sits in the record (the descriptions of its attachments too): as
        // built, no erase reaches a row of a pack's own table beside it. Its state rows hold no content and stay:
        // they are the fence that keeps an erased message erased when the account is copied again.
        record(kinds::MESSAGE, vec![KIND_LINEAGE, KIND_ARCHIVE_MARK]),
        table(kinds::MESSAGE_STATE, kinds::TABLE_MESSAGE_STATE),
        record(kinds::DRAFT, vec![KIND_LINEAGE, KIND_ARCHIVE_MARK]),
        // The parts of a draft stand once, in a row of the current revision keyed under the outgoing row's id: the
        // erase and the delete of the outgoing row take them, and so does the erase of the revision's record or of a
        // row a part was written from (their lineage).
        // An outgoing row is read by the readers of its sources: it is written from its account's row, so whoever
        // may read the account at the row's place may read the row, and a pack that hears the kind is told of its
        // changes (its send's end too) only where its own act may read it.
        KindDecl { erased_with: vec![kinds::DRAFT_PARTS], readers: ReaderRule::ReadersOfSources, ..table(kinds::OUTGOING, kinds::TABLE_OUTGOING).both_stand() },
        table(kinds::DRAFT_PARTS, kinds::TABLE_DRAFT_PARTS),
        table(kinds::IMPORT, kinds::TABLE_IMPORT),
        table(kinds::SEARCH_LOG, kinds::TABLE_SEARCH_LOG),
    ]
}

/// The port a request to the mail service leaves through. The listing and the reads are reads outside; the send
/// is an effect outside that the far side can be asked about.
fn service_port() -> PortDecl {
    let read = |name: Name| PortOperation::new(name, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER);
    let send = PortOperation { look_up: true, ..PortOperation::new(ports::SEND, Reach::EffectOutside, form::REQUEST_FRAME, form::FAR_ANSWER) };
    PortDecl::new(ports::SERVICE, form::REQUEST_FRAME, form::FAR_ANSWER).with(read(ports::ANCHOR)).with(read(ports::LIST)).with(read(ports::GET)).with(read(ports::HISTORY)).with(send)
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo, fx: &[Name]| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, fx);
    // A landed message is taken back by Memory's archive or erase, which a pack cannot name as an undo.
    let fetch = write(JOB_FETCH, form::NOTHING, form::FETCH_OUTPUT, Undo::Unstated, &[effects::MESSAGE_ROWS])
        .calling(ports::SERVICE, ports::ANCHOR)
        .calling(ports::SERVICE, ports::LIST)
        .calling(ports::SERVICE, ports::GET)
        .calling(ports::SERVICE, ports::HISTORY);
    // CHOICE[PQ6]: a send that left cannot be taken back by mail; the wait before it leaves is the core's one Setting for all channels.
    let mut send = VerbDecl::write(verbs::MESSAGE_SEND, form::SEND_ARGS, form::SEND_OUTPUT, OUTBOUND_SEND, Undo::OneWay, &[effects::SEND, effects::DRAFT_ROWS]).calling(ports::SERVICE, ports::ANCHOR).calling(ports::SERVICE, ports::SEND);
    send.reads_recipients = true;
    send.on_outcome = Some(verbs::MESSAGE_OUTCOME);
    // The entry that hears the send's outcome: only the core calls it (need G2's class). It settles the outgoing row
    // once and no verb takes a settlement back.
    let outcome = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::MESSAGE_OUTCOME, form::OUTCOME_TOLD, form::NOTHING, STANDING_GRANT_WORK, Undo::OneWay, &[effects::DRAFT_ROWS]) };
    // A search of the service lands what it finds: reads outside, then rows, like one step of the copy.
    let search = write(verbs::MESSAGE_SEARCH, form::SEARCH_ARGS, form::SEARCH_OUTPUT, Undo::Unstated, &[effects::MESSAGE_ROWS]).calling(ports::SERVICE, ports::ANCHOR).calling(ports::SERVICE, ports::LIST).calling(ports::SERVICE, ports::GET);
    // The search across every mailbox writes its log row with its answer; a log is not taken back. Its answer is
    // the words of mail and is not kept: the Gate keeps a write's answer for a repeat of the call, and a kept
    // answer is a row an erase of the message would leave behind.
    let across = VerbDecl { answer_not_kept: true, ..write(verbs::SEARCH_ORGANISATION, form::FIND_QUERY, form::FOUND, Undo::OneWay, &[effects::SEARCH_LOG_ROWS]) };
    // An attachment's bytes are read from the service when it is opened and handed to the caller; no row keeps
    // them, and the answer is not kept either.
    let attachment = VerbDecl { answer_not_kept: true, ..VerbDecl::read(verbs::ATTACHMENT_READ, form::ATTACHMENT_REF, form::ATTACHMENT_BYTES).calling(ports::SERVICE, ports::ANCHOR).calling(ports::SERVICE, ports::GET) };
    vec![
        attachment,
        across,
        search,
        // Neither undoes the other: a disconnect leaves what the connect copied, and a connect after it needs a
        // login again and starts the copy from the mailbox check. No verb of mail restores the state before.
        write(verbs::ACCOUNT_CONNECT, form::CONNECT_ARGS, form::ACCOUNT_SEEN, Undo::Unstated, &[effects::ACCOUNT_ROWS]),
        write(verbs::ACCOUNT_DISCONNECT, form::ACCOUNT_REF, form::ACCOUNT_SEEN, Undo::Unstated, &[effects::ACCOUNT_ROWS]),
        VerbDecl::read(verbs::ACCOUNT_LIST, form::NOTHING, form::ACCOUNTS),
        VerbDecl::read(verbs::THREAD_LIST, form::THREAD_QUERY, form::THREADS),
        VerbDecl::read(verbs::THREAD_READ, form::THREAD_REF, form::MESSAGES),
        VerbDecl::read(verbs::MESSAGE_FIND, form::FIND_QUERY, form::FOUND),
        // Neither undoes the other: a discard sets a draft aside and removes no revision, and a put after it
        // writes a new revision from the words it is handed, not the one that was discarded.
        write(verbs::DRAFT_PUT, form::DRAFT_ARGS, form::DRAFT_OUTPUT, Undo::Unstated, &[effects::DRAFT_ROWS]),
        VerbDecl::read(verbs::DRAFT_READ, form::OUTGOING_REF, form::DRAFT_VIEW),
        // The parts of a draft are a revision of their own: the next one, with the words of the one named.
        write(verbs::DRAFT_PUT_PARTS, form::DRAFT_PARTS, form::DRAFT_OUTPUT, Undo::Unstated, &[effects::DRAFT_ROWS]),
        VerbDecl::read(verbs::DRAFT_READ_PARTS, form::OUTGOING_REF, form::DRAFT_PARTS),
        write(verbs::DRAFT_DISCARD, form::OUTGOING_REF, form::DRAFT_OUTPUT, Undo::Unstated, &[effects::DRAFT_ROWS]),
        send,
        outcome,
        write(verbs::ARCHIVE_IMPORT, form::IMPORT_ARGS, form::IMPORT_OUTPUT, Undo::Unstated, &[effects::MESSAGE_ROWS]),
        fetch,
    ]
}

/// Today's values of the numbers the old code held as constants (old `crates/oneiron-server/src/mail_host.rs`,
/// `crates/oneiron/src/mail_pack/gmail.rs`, `mime.rs`, and the pacing of the open pull requests 7782, 7973, 7974).
pub mod defaults {
    pub const FETCH_EVERY_MS: u64 = 300_000;
    pub const PAGE_SIZE: i64 = 100;
    pub const RECENT_DAYS: i64 = 90;
    pub const UNITS_A_MINUTE: i64 = 6_000;
    pub const COPY_UNITS_A_MINUTE: i64 = 4_500;
    pub const MEGABYTES_A_DAY: i64 = 2_500;
    pub const UNITS_A_DAY: i64 = 6_480_000;
    pub const REST_AFTER_RATE_LIMIT_MS: i64 = 60_000;
    pub const LIST_COUNT: i64 = 20;
    pub const REPLY_MAX_RECIPIENTS: i64 = 50;
    /// What one request of each sort costs of the service's quota, in its units: the provider's own table as the
    /// old pull request 7973 counts it (a whole message read is 60, its labels alone 5). The one table: the
    /// default of `mail.pace.request_units`, and what the pace counts for an entry a set value does not name.
    pub const REQUEST_UNITS: [(&str, usize); 5] = [("profile", 1), ("list", 5), ("message", 60), ("history", 2), ("labels", 5)];
    /// What the three maps of bounds read as when their stored row cannot be read: the old code's numbers. By default
    /// a map names no bound but the nesting's, and what a map in force does not name is no bound.
    pub const PARSE_UNREADABLE: [(&str, usize); 3] =
        [("depth", 32), ("parts", 1_024), ("fields", 1_024)];
    pub const SEND_UNREADABLE: [(&str, usize); 3] =
        [("subject", 900), ("body", 64 * 1024), ("references", 50)];
    pub const IMPORT_UNREADABLE: [(&str, usize); 2] =
        [("message", 64 * 1024 * 1024), ("line", 1024 * 1024)];
}

/// The Setting keys, each with its default and its mark. What is copied, how far back, how often and at what pace
/// are NORMAL; the two keys that widen who may read a mailbox start RISKY.
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let own = [PlaceKind::Vault, PlaceKind::Person];
    let int = |name: Name, value: i64, rule: CompareRule| KeyDecl::new(name, Value::Int(value), Value::Int(value), rule);
    let every = Trigger::Every { period_ms: FETCH_EVERY_MS, first: None }.to_value();
    let keep = Value::Text("all".into());
    let skip = Value::List(vec![Value::Text("SPAM".into()), Value::Text("TRASH".into())]);
    let map = |entries: &[(&str, usize)]| Value::Map(entries.iter().map(|(name, n)| (name.to_string(), Value::Int(*n as i64))).collect::<BTreeMap<_, _>>());
    let bounds = |name: Name, entries: &[(&str, usize)], unreadable: &[(&str, usize)]| {
        KeyDecl::new(
            name,
            map(entries),
            map(unreadable),
            CompareRule::NotComparable,
        )
    };
    let off = |name: Name| KeyDecl::new(name, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter);
    vec![
        KeyDecl::new(keys::FETCH_EVERY, every.clone(), every, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![JOB_FETCH], waits_cleared: Vec::new() }),
        // The four keys of what is copied are offered at the vault alone until a Setting can be set at an account:
        // a person's value was applied to that person's calls by hand and NOT by the one fetch job (it reads
        // them from its own act's context for every account), so one account was copied by two rules.
        KeyDecl::new(keys::COPY_KEEP, keep.clone(), keep, CompareRule::NotComparable),
        int(keys::COPY_RECENT_DAYS, RECENT_DAYS, CompareRule::NotComparable),
        KeyDecl::new(keys::COPY_SKIP_LABELS, skip.clone(), skip, CompareRule::NotComparable),
        int(keys::COPY_PAGE_SIZE, PAGE_SIZE, CompareRule::NotComparable),
        off(keys::COPY_FORGET_WHEN_SERVICE_DELETES).risky(),
        int(keys::PACE_UNITS_A_MINUTE, UNITS_A_MINUTE, CompareRule::NotComparable),
        int(keys::PACE_COPY_UNITS_A_MINUTE, COPY_UNITS_A_MINUTE, CompareRule::NotComparable),
        int(keys::PACE_MEGABYTES_A_DAY, MEGABYTES_A_DAY, CompareRule::NotComparable),
        int(keys::PACE_UNITS_A_DAY, UNITS_A_DAY, CompareRule::NotComparable),
        int(keys::PACE_REST_AFTER_RATE_LIMIT_MS, REST_AFTER_RATE_LIMIT_MS, CompareRule::NotComparable),
        int(keys::LIST_DEFAULT_COUNT, LIST_COUNT, CompareRule::NotComparable).at(&own),
        bounds(keys::PACE_REQUEST_UNITS, &REQUEST_UNITS, &REQUEST_UNITS),
        bounds(
            keys::PARSE_BOUNDS,
            &[("depth", ParseBounds::DEFAULT.depth)],
            &PARSE_UNREADABLE,
        ),
        bounds(keys::SEND_BOUNDS, &[], &SEND_UNREADABLE),
        bounds(keys::IMPORT_BOUNDS, &[], &IMPORT_UNREADABLE),
        // The old key's order: fewer is stricter, down to a reply to one (old `mail_pack/setting_keys.rs`).
        KeyDecl::new(keys::REPLY_MAX_RECIPIENTS, Value::Int(REPLY_MAX_RECIPIENTS), Value::Int(1), CompareRule::SmallerIsStricter),
        off(keys::EXPORT_MEMBERS_MAILBOXES).risky(),
        off(keys::SEARCH_ORGANISATION_WIDE).risky(),
        account_source::key(),
    ]
}

/// Who may do what by default: a delegate drafts and does not send.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
    use verbs::*;
    let drafting = vec![ACCOUNT_LIST, THREAD_LIST, THREAD_READ, MESSAGE_FIND, ATTACHMENT_READ, DRAFT_READ, DRAFT_PUT, DRAFT_DISCARD, DRAFT_PUT_PARTS, DRAFT_READ_PARTS];
    let member: Vec<Name> = drafting.iter().cloned().chain([MESSAGE_SEND, MESSAGE_SEARCH, ARCHIVE_IMPORT]).collect();
    let admin: Vec<Name> = member.iter().cloned().chain([ACCOUNT_CONNECT, ACCOUNT_DISCONNECT, SEARCH_ORGANISATION]).collect();
    vec![RolePreset { role: ADMIN, powers: admin }, RolePreset { role: MEMBER, powers: member }, RolePreset { role: DELEGATE, powers: drafting }]
}
