//! The declaration of the pack `hubs`: data only. The core installs it, shows its verbs and judges every call
//! from it. It declares what this build's code ends in; `NOTES.md` lists the verbs, the job and the keys of the
//! brief that a later run adds.

use crate::forms::names as form;
use crate::{ADVISORY_HOST, ADVISORY_PATH, PACK, effects, keys, kinds, ports, purposes, receipt_words, verbs, words};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Indexed, KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, PlaceFrom, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The defaults of the keys: today's numbers, from the old fetcher, the old archive reader and the old scanners.
pub mod defaults {
    pub const PACKAGE_MAX_BYTES: i64 = 32 * 1024 * 1024;
    pub const PACKAGE_FILE_MAX_BYTES: i64 = 16 * 1024 * 1024;
    pub const PACKAGE_EXPANDED_MAX_BYTES: i64 = 40 * 1024 * 1024;
    /// The old reader refuses no package for its count of files (its fix 10100: "No source-file count refuses a
    /// package"; its test keeps the package one file past the earlier cap of 4096). The bytes bound a package:
    /// a file takes at least its two four-byte lengths in an encoded package, so the default is the count the
    /// expanded bound already allows, 5,242,880. An Owner's lower value refuses as before.
    pub const PACKAGE_MAX_FILES: i64 = PACKAGE_EXPANDED_MAX_BYTES / 8;
    pub const INDEX_MAX_BYTES: i64 = 2 * 1024 * 1024;
    pub const SCAN_ADVISORY_BATCH: i64 = 256;
    pub const SCAN_ADVISORY_ANSWER_MAX_BYTES: i64 = 1024 * 1024;
    pub const SIGNAL_FUTURE_SKEW_SECONDS: i64 = 300;
    /// Today no clock looks for updates. A cadence key that is not set arms nothing only once the core has it
    /// (need G193): until then a period of a hundred years stands in, first due at the end of the year 9999, so
    /// that the default fires neither at the install nor later. An Owner's value takes its place.
    pub const UPDATE_EVERY_MS: u64 = 100 * 365 * 86_400_000;
    pub const UPDATE_FIRST_DUE_MS: u64 = 253_402_300_800_000;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![
        EffectDecl { name: effects::ROWS, guarded: false },
        EffectDecl { name: effects::HUB_REQUEST, guarded: false },
        EffectDecl { name: effects::ADVISORY_REQUEST, guarded: true },
        EffectDecl { name: effects::SEARCH_REQUEST, guarded: true },
    ];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![JobDecl::new(verbs::JOB_UPDATE, When::Setting(keys::UPDATE_EVERY)).on_the_home_machine().may_be_taken_again().under_power(verbs::JOB_UPDATE)];
    d.ports_offered = declared_ports();
    d.ports_filled = vec![ports::SCANNER];
    // The table of outside requests (D10). The advisory lookup is the one host the pack names itself. A hub's own
    // host comes from a row an Owner writes, and no row of this table can name it yet (need G19).
    d.requests = RequestTable { shapes: vec![RequestShape { host: ADVISORY_HOST.into(), method: "POST".into(), path: ADVISORY_PATH.into(), class: RequestClass::Read }] };
    d.words = Words { purposes: purposes::ALL.to_vec(), receipt_words: receipt_words::ALL.to_vec(), error_words: words::ALL.to_vec(), role_presets: role_presets() };
    // The entry that fills its own port runs under a power the pack asks for itself, as every filler's does.
    // The job runs under the pack's own Grant: its own name, and Memory's read for the hubs' rows it walks.
    d.grant_asked.powers = [verbs::STATIC_SCAN, verbs::JOB_UPDATE, core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // A hub is an Entity of Memory's with no document: its label is the name an Owner gave it, found by words. Its
    // refs, their update rows and the packages fetched from it and not taken are keyed under its stored id, so its
    // erase and its delete take them (a package's large bytes go with the last row that uses them).
    let mut hub = KindDecl::new(kinds::HUB, TABLE_ENTITY, Shape::Entity { document: None });
    hub.indexed = Indexed { words: true, vector: false, graph: false };
    hub.erased_with = vec![kinds::REF, kinds::UPDATE, kinds::PACKAGE, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    vec![
        hub,
        KindDecl::new(kinds::REF, kinds::REF, Shape::Table),
        KindDecl::new(kinds::UPDATE, kinds::UPDATE, Shape::Table),
        KindDecl::new(kinds::ORIGIN, kinds::ORIGIN, Shape::Table),
        KindDecl::new(kinds::SIGNAL, kinds::SIGNAL, Shape::Table),
        KindDecl::new(kinds::PACKAGE, kinds::PACKAGE, Shape::Table).stays_on_one_machine("fetched bytes wait on the machine that fetched them until they are taken or dropped"),
    ]
}

fn declared_ports() -> Vec<PortDecl> {
    vec![
        PortDecl::new(ports::TRANSPORT, form::FETCH_REQUEST, form::FETCHED_PACKAGE)
            .with(PortOperation::new(ports::TRANSPORT_GET, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER))
            .with(PortOperation::new(ports::TRANSPORT_LIST, Reach::Inside, form::LIST_REQUEST, form::LISTING))
            .with(PortOperation::new(ports::TRANSPORT_FETCH, Reach::Inside, form::FETCH_REQUEST, form::FETCHED_PACKAGE)),
        PortDecl::new(ports::SCANNER, form::SCAN_REQUEST, form::SIGNAL)
            .with(PortOperation::new(ports::SCANNER_SCAN, Reach::Inside, form::SCAN_REQUEST, form::SIGNAL))
            .with(PortOperation::new(ports::SCANNER_ADVISORY, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER)),
        PortDecl::new(ports::TAKER, form::FETCHED, form::TAKEN).with(PortOperation::new(ports::TAKER_TAKE, Reach::Inside, form::FETCHED, form::TAKEN)),
    ]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let rows = [effects::ROWS];
    let hub_rows = [effects::ROWS, effects::HUB_REQUEST];
    let write = |name, input, output, undo, fx: &[_]| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, fx);
    // A take writes where its caller says: the taker's rows land at the place of the call (a project, a person).
    // Its undo is the taker's own verb, which this pack cannot name: not stated.
    let mut take = write(verbs::TAKE, form::PACKAGE_OF_REF, form::TAKE_DONE, Undo::Unstated, &rows).calling(ports::TAKER, ports::TAKER_TAKE);
    take.place = PlaceFrom::Input;
    // The first filler of `hubs.scanner`: the static pass. A read: it keeps nothing and may run twice.
    let mut static_scan = VerbDecl::read(verbs::STATIC_SCAN, form::SCAN_REQUEST, form::SIGNAL).filling(ports::SCANNER, ports::SCANNER_SCAN);
    static_scan.callers = Callers::CoreOnly;
    // A signal is a record of what a scanner said: no verb takes it back. The lookup sends the names and versions
    // of the package's dependencies to the advisory service: a secret leaving, under a guarded effect.
    let mut scan = write(verbs::SCAN, form::PACKAGE_OF_REF, form::SCANNED, Undo::Unstated, &[effects::ROWS, effects::ADVISORY_REQUEST]).calling(ports::SCANNER, ports::SCANNER_ADVISORY);
    scan.losses = vec![Loss::SecretLeaving];
    // A search hands the words a person typed to the hub's transport, which asks a hub outside: a secret leaving,
    // under a guarded effect, and its listing is answered once and kept nowhere. No verb takes sent words back.
    let mut search = write(verbs::SEARCH, form::DISCOVER, form::LISTING, Undo::Unstated, &[effects::HUB_REQUEST, effects::SEARCH_REQUEST]).calling(ports::TRANSPORT, ports::TRANSPORT_GET).calling(ports::TRANSPORT, ports::TRANSPORT_LIST);
    search.losses = vec![Loss::SecretLeaving];
    search.answer_not_kept = true;
    vec![
        write(verbs::PUT, form::HUB_PUT, form::HUB_DONE, Undo::ByVerb { verb: verbs::REMOVE }, &rows),
        // A removed hub is put again by `hubs.put`, as a new hub: the refs are followed again by hand.
        write(verbs::REMOVE, form::HUB_ARGS, form::HUB_DONE, Undo::Unstated, &rows),
        // The same verb with the earlier value takes a change back.
        write(verbs::REF_SET, form::REF_SET, form::HUB_DONE, Undo::ByVerb { verb: verbs::REF_SET }, &rows),
        // A drop takes a fetched package away, and does not give the ref back what it had seen before: not stated.
        write(verbs::FETCH, form::REF_ARGS, form::PACKAGE_DONE, Undo::Unstated, &hub_rows)
            .calling(ports::TRANSPORT, ports::TRANSPORT_GET)
            .calling(ports::TRANSPORT, ports::TRANSPORT_FETCH),
        // A fetch again may bring other bytes than the ones dropped: not stated.
        write(verbs::DROP, form::PACKAGE_OF_REF, form::PACKAGE_DONE, Undo::Unstated, &rows),
        scan,
        take,
        // A look for updates fetches as `hubs.fetch` does and writes at most one proposal; it takes nothing.
        write(verbs::UPDATE_CHECK, form::REF_ARGS, form::UPDATES_CHECKED, Undo::Unstated, &hub_rows).calling(ports::TRANSPORT, ports::TRANSPORT_GET).calling(ports::TRANSPORT, ports::TRANSPORT_FETCH),
        // The job's verb: the same look, for every followed ref the act may see.
        write(verbs::JOB_UPDATE, form::NOTHING, form::UPDATES_CHECKED, Undo::Unstated, &hub_rows).calling(ports::TRANSPORT, ports::TRANSPORT_GET).calling(ports::TRANSPORT, ports::TRANSPORT_FETCH),
        // The other answer takes a decline back, but a taken update is undone by its taker's own verb, which this
        // pack cannot name: not stated.
        write(verbs::UPDATE_SETTLE, form::UPDATE_SETTLE, form::UPDATE_SETTLED, Undo::Unstated, &rows).calling(ports::TAKER, ports::TAKER_TAKE),
        // A listing is answered and not kept: a read. Its words sift the listing here and are sent nowhere.
        VerbDecl::read(verbs::DISCOVER, form::DISCOVER, form::LISTING).calling(ports::TRANSPORT, ports::TRANSPORT_GET).calling(ports::TRANSPORT, ports::TRANSPORT_LIST),
        search,
        VerbDecl::read(verbs::UPDATES, form::HUB_ARGS, form::UPDATES),
        VerbDecl::read(verbs::LIST, form::NOTHING, form::HUBS),
        VerbDecl::read(verbs::ORIGIN, form::PACKAGE_ARGS, form::ORIGINS),
        VerbDecl::read(verbs::SIGNALS, form::PACKAGE_ARGS, form::SIGNALS),
        static_scan,
    ]
}

/// Every key is NORMAL and sits at the vault: none stands before one of the four losses (the brief's ruling a).
fn declared_keys() -> Vec<KeyDecl> {
    let cap = |name, default: i64| KeyDecl::new(name, Value::Int(default), Value::Int(1), CompareRule::SmallerIsStricter);
    let never = Trigger::Every { period_ms: defaults::UPDATE_EVERY_MS, first: Some(Moment(defaults::UPDATE_FIRST_DUE_MS)) }.to_value();
    vec![
        KeyDecl::new(keys::UPDATE_EVERY, never.clone(), never, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![verbs::JOB_UPDATE], waits_cleared: Vec::new() }),
        cap(keys::PACKAGE_MAX_BYTES, defaults::PACKAGE_MAX_BYTES),
        cap(keys::PACKAGE_FILE_MAX_BYTES, defaults::PACKAGE_FILE_MAX_BYTES),
        cap(keys::PACKAGE_EXPANDED_MAX_BYTES, defaults::PACKAGE_EXPANDED_MAX_BYTES),
        cap(keys::PACKAGE_MAX_FILES, defaults::PACKAGE_MAX_FILES),
        cap(keys::INDEX_MAX_BYTES, defaults::INDEX_MAX_BYTES),
        // Scan before a take; a signal is shown and holds nothing. Off: no scan and no lookup outside.
        KeyDecl::new(keys::SCAN_ON_TAKE, Value::Bool(true), Value::Bool(true), CompareRule::NotComparable),
        cap(keys::SCAN_ADVISORY_BATCH, defaults::SCAN_ADVISORY_BATCH),
        cap(keys::SCAN_ADVISORY_ANSWER_MAX_BYTES, defaults::SCAN_ADVISORY_ANSWER_MAX_BYTES),
        KeyDecl::new(keys::SIGNAL_FUTURE_SKEW_SECONDS, Value::Int(defaults::SIGNAL_FUTURE_SKEW_SECONDS), Value::Int(0), CompareRule::SmallerIsStricter),
    ]
}

/// A Member reads hubs, origins and signals (the brief's three); an Admin (and the Owner, by his own proof) holds
/// the rest. `hubs.scan` and `hubs.search` reach a guarded effect: no role gives such a power, so neither is
/// listed, and a person who is not the Owner needs a Grant that names the verb.
fn role_presets() -> Vec<RolePreset> {
    let reads = [verbs::LIST, verbs::ORIGIN, verbs::SIGNALS];
    let admin = [verbs::PUT, verbs::REMOVE, verbs::REF_SET, verbs::FETCH, verbs::DROP, verbs::TAKE, verbs::DISCOVER, verbs::UPDATES, verbs::UPDATE_CHECK, verbs::UPDATE_SETTLE, verbs::JOB_UPDATE];
    vec![RolePreset { role: roles::ADMIN, powers: admin.into_iter().chain(reads.clone()).collect() }, RolePreset { role: roles::MEMBER, powers: reads.to_vec() }]
}
