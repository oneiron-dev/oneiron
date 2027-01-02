//! The declaration of the pack `hubs`: data only. The core installs it, shows its verbs and judges every call
//! from it. It declares what this build's code ends in; `NOTES.md` lists the verbs, the job and the keys of the
//! brief that a later run adds.

use crate::forms::names as form;
use crate::{ADVISORY_HOST, ADVISORY_PATH, PACK, effects, keys, kinds, ports, purposes, receipt_words, verbs, words};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{
    AbsentEnd, ChangeHook, CompareRule, KeyDecl, Loss, Value, ValueType,
};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Indexed, KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, PlaceFrom, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 7, 0);

/// The text for models that says what the pack is for.
const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The defaults of the keys that hold one: today's numbers, from the old scanners. The sizes of a package, of an index
/// and of an advisory answer have none: nothing is refused for its size until the Owner sets a bound.
pub mod defaults {
    pub const SCAN_ADVISORY_BATCH: i64 = 256;
    pub const SIGNAL_FUTURE_SKEW_SECONDS: i64 = 300;
    /// Today no clock looks for updates. A cadence key that is not set arms nothing only once the core has it
    /// (need G193): until then a period of a hundred years stands in, first due at the end of the year 9999, so
    /// that the default fires neither at the install nor later. An Owner's value takes its place.
    pub const UPDATE_EVERY_MS: u64 = 100 * 365 * 86_400_000;
    pub const UPDATE_FIRST_DUE_MS: u64 = 253_402_300_800_000;
}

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
        KindDecl::new(kinds::UPDATE, kinds::UPDATE, Shape::Table).both_stand(),
        KindDecl::new(kinds::ORIGIN, kinds::ORIGIN, Shape::Table),
        KindDecl::new(kinds::SIGNAL, kinds::SIGNAL, Shape::Table),
        KindDecl::new(kinds::PACKAGE, kinds::PACKAGE, Shape::Table).stays_on_one_machine("fetched bytes wait on the machine that fetched them until they are taken or dropped"),
        KindDecl::new(kinds::BUNDLE, kinds::BUNDLE, Shape::Table),
        KindDecl::new(kinds::BUNDLE_OWNER, kinds::BUNDLE_OWNER, Shape::Table),
        KindDecl::new(kinds::REPO, kinds::REPO, Shape::Table),
        KindDecl::new(kinds::REPO_BUNDLE, kinds::REPO_BUNDLE, Shape::Table),
        KindDecl::new(kinds::BUNDLE_APPROVAL, kinds::BUNDLE_APPROVAL, Shape::Table),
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
    let take = |name, input| {
        let mut verb = write(name, input, form::TAKE_DONE, Undo::Unstated, &rows)
            .calling(ports::TAKER, ports::TAKER_TAKE);
        verb.place = PlaceFrom::Input;
        verb
    };
    // The first filler of `hubs.scanner`: the static pass. A read: it keeps nothing and may run twice.
    let mut static_scan = VerbDecl::read(verbs::STATIC_SCAN, form::SCAN_REQUEST, form::SIGNAL).filling(ports::SCANNER, ports::SCANNER_SCAN);
    static_scan.callers = Callers::CoreOnly;
    // A signal is a record of what a scanner said: no verb takes it back. The lookup sends the names and versions
    // of the package's dependencies to the advisory service: a secret leaving, under a guarded effect.
    let mut scan = write(
        verbs::SCAN,
        form::PACKAGE_OF_REF,
        form::SCANNED,
        Undo::Unstated,
        &[effects::ROWS, effects::ADVISORY_REQUEST],
    )
    .calling(ports::SCANNER, ports::SCANNER_SCAN)
    .calling(ports::SCANNER, ports::SCANNER_ADVISORY);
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
        take(verbs::TAKE, form::PACKAGE_OF_REF),
        take(verbs::TAKE_SHIPPED, form::SHIPPED_MEMBER_TAKE),
        // Both looks fetch a ref and may hand its update to the taker in the same act.
        write(verbs::UPDATE_CHECK, form::REF_ARGS, form::UPDATES_CHECKED, Undo::Unstated, &hub_rows)
            .calling(ports::TRANSPORT, ports::TRANSPORT_GET)
            .calling(ports::TRANSPORT, ports::TRANSPORT_FETCH)
            .calling(ports::TAKER, ports::TAKER_TAKE),
        write(verbs::JOB_UPDATE, form::NOTHING, form::UPDATES_CHECKED, Undo::Unstated, &hub_rows)
            .calling(ports::TRANSPORT, ports::TRANSPORT_GET)
            .calling(ports::TRANSPORT, ports::TRANSPORT_FETCH)
            .calling(ports::TAKER, ports::TAKER_TAKE),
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
        write(verbs::REPO_ADD, form::REPO_ADD, form::REPO_SEEN, Undo::ByVerb { verb: verbs::REPO_REMOVE }, &rows),
        // A link made again has nothing staged until its next sync: not stated.
        write(verbs::REPO_REMOVE, form::REPO_REMOVE, form::REPO_REMOVED, Undo::Unstated, &rows),
        // What an earlier sync staged is not kept beside the later one: not stated.
        write(verbs::REPO_SYNC, form::REPO_SYNC, form::REPO_SYNCED, Undo::Unstated, &rows),
        // A removal takes a first install back, and not an upgrade: not stated.
        write(verbs::BUNDLE_INSTALL, form::BUNDLE_INSTALL, form::BUNDLE_INSTALLED, Undo::Unstated, &rows),
        write(verbs::BUNDLE_SET_ENABLED, form::BUNDLE_ENABLE, form::BUNDLE_ENABLED, Undo::ByVerb { verb: verbs::BUNDLE_SET_ENABLED }, &rows),
        // An install may need an approval again, or the repository may be gone: not stated.
        write(verbs::BUNDLE_REMOVE, form::BUNDLE_REMOVE, form::BUNDLE_REMOVED, Undo::Unstated, &rows),
        write(verbs::BUNDLE_PIN_PACK, form::PACK_PIN, form::PACK_PINNED, Undo::ByVerb { verb: verbs::BUNDLE_UNPIN_PACK }, &rows),
        write(verbs::BUNDLE_UNPIN_PACK, form::PACK_PIN, form::PACK_PINNED, Undo::ByVerb { verb: verbs::BUNDLE_PIN_PACK }, &rows),
        VerbDecl::read(verbs::REPO_LIST, form::NOTHING, form::REPO_LIST),
        VerbDecl::read(verbs::BUNDLE_LIST, form::BUNDLE_LIST_ARGS, form::BUNDLE_LIST),
        VerbDecl::read(verbs::BUNDLE_PREVIEW, form::BUNDLE_PREVIEW, form::BUNDLE_PLAN),
    ]
}

/// Every key is NORMAL and sits at the vault: none stands before one of the four losses (the brief's ruling a).
fn declared_keys() -> Vec<KeyDecl> {
    let cap = |name, default: i64| KeyDecl::new(name, Value::Int(default), Value::Int(1), CompareRule::SmallerIsStricter);
    // A cap nobody has set is no cap; one that is set binds.
    let not_set = |name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let never = Trigger::Every { period_ms: defaults::UPDATE_EVERY_MS, first: Some(Moment(defaults::UPDATE_FIRST_DUE_MS)) }.to_value();
    vec![
        KeyDecl::new(keys::UPDATE_EVERY, never.clone(), never, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![verbs::JOB_UPDATE], waits_cleared: Vec::new() }),
        not_set(keys::PACKAGE_MAX_BYTES),
        not_set(keys::PACKAGE_FILE_MAX_BYTES),
        not_set(keys::PACKAGE_EXPANDED_MAX_BYTES),
        not_set(keys::PACKAGE_MAX_FILES),
        not_set(keys::INDEX_MAX_BYTES),
        // Scan before a take; a signal is shown and holds nothing. Off: no scan and no lookup outside.
        KeyDecl::new(keys::SCAN_ON_TAKE, Value::Bool(true), Value::Bool(true), CompareRule::NotComparable),
        cap(keys::SCAN_ADVISORY_BATCH, defaults::SCAN_ADVISORY_BATCH),
        not_set(keys::SCAN_ADVISORY_ANSWER_MAX_BYTES),
        KeyDecl::new(keys::SIGNAL_FUTURE_SKEW_SECONDS, Value::Int(defaults::SIGNAL_FUTURE_SKEW_SECONDS), Value::Int(0), CompareRule::SmallerIsStricter),
    ]
}

/// A Member reads hubs, origins and signals (the brief's three), and the repositories, the bundles and the plan of a
/// bundle; an Admin (and the Owner, by his own proof) holds
/// the rest. `hubs.scan` and `hubs.search` reach a guarded effect: no role gives such a power, so neither is
/// listed, and a person who is not the Owner needs a Grant that names the verb.
fn role_presets() -> Vec<RolePreset> {
    let reads = [
        verbs::LIST,
        verbs::ORIGIN,
        verbs::SIGNALS,
        verbs::REPO_LIST,
        verbs::BUNDLE_LIST,
        verbs::BUNDLE_PREVIEW,
    ];
    let admin = [
        verbs::PUT, verbs::REMOVE, verbs::REF_SET, verbs::FETCH, verbs::DROP, verbs::TAKE,
        verbs::TAKE_SHIPPED, verbs::DISCOVER, verbs::UPDATES, verbs::UPDATE_CHECK,
        verbs::UPDATE_SETTLE, verbs::JOB_UPDATE, verbs::REPO_ADD, verbs::REPO_REMOVE, verbs::REPO_SYNC,
        verbs::BUNDLE_INSTALL, verbs::BUNDLE_SET_ENABLED, verbs::BUNDLE_REMOVE, verbs::BUNDLE_PIN_PACK,
        verbs::BUNDLE_UNPIN_PACK,
    ];
    vec![RolePreset { role: roles::ADMIN, powers: admin.into_iter().chain(reads.clone()).collect() }, RolePreset { role: roles::MEMBER, powers: reads.to_vec() }]
}
