//! The declaration of the maker-feedback pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::inbox_intake::{DEFAULT_FLOOD_ALL, DEFAULT_FLOOD_PER_SENDER};
use crate::near_duplicates::DEFAULT_NEAR_PER_MILLE;
use crate::verbatim_spans::{DEFAULT_LINE_WORDS, DEFAULT_SPAN_WORDS};
use crate::{JOB_EXPORT, PACK, effects, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, RolePreset, ShownTo, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
/// How the Coach reads one arrived item and proposes findings.
pub const TRIAGE_SKILL: &[u8] = include_bytes!("../skills/feedback-triage/SKILL.md");

/// The code host of the request table: the one host whose shapes the pack knows before a maker is bound.
pub const CODE_HOST: &str = "api.github.com";

/// The cadence of the automatic batch today: one hour (old `failure_signals/delivery.rs`, the delivery interval).
pub const EXPORT_EVERY_MS: u64 = 3_600_000;
/// Results and examples in one batch today (old `failure_signals/code_fix/queue.rs`).
pub const EXPORT_RECORDS: i64 = 64;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: effects::DELIVERY, guarded: false }, EffectDecl { name: effects::ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![
        JobDecl::new(JOB_EXPORT, When::Setting(keys::EXPORT_EVERY)).on_the_home_machine().may_be_taken_again().under_power(JOB_EXPORT),
        JobDecl::hearing(verbs::HEAR).under_power(verbs::HEAR),
    ];
    // NAMES[self-heal], NAMES[correction-record]: the kinds heard, as their names pages spell them.
    d.hears = vec![Name::new("heal.case"), Name::new("heal.issue"), Name::new("correction.record")];
    d.ports_offered = vec![PortDecl::new(ports::DELIVERY, form::REQUEST_FRAME, form::FAR_ANSWER).with(PortOperation::new(ports::POST, Reach::EffectOutside, form::REQUEST_FRAME, form::FAR_ANSWER))];
    // Nobody can ask a maker's host what became of a send: an unknown outcome stays "uncertain" and nothing
    // leaves again by itself (the brief's sentence 4).
    d.never_sent_again = vec![(ports::DELIVERY, ports::POST)];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // What no person starts: the batch job, the entry that hears and the entry at which the core tells the outcome
    // of a send; Memory's read for them; and the verbs of other packs the body calls from its own acts.
    use core_pack_api::decls::grant::powers::READ;
    d.grant_asked = GrantAsked {
        powers: [JOB_EXPORT, verbs::HEAR, verbs::SEND_SETTLE, READ]
            .into_iter()
            // NAMES[hubs], NAMES[self-heal], NAMES[correction-record], NAMES[agent-dispatch]
            .chain(["hubs.origin", "heal.issues.list", "heal.case.get", "heal.diagnostics.list", "correction.tally", "dispatch.wake"].map(Name::new))
            .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT), FileDecl::of("skills/feedback-triage/SKILL.md", TRIAGE_SKILL)];
    d.requests = declared_requests();
    d
}

/// The table of outside requests. A maker's own address is read from the row an Owner bound (a host known only
/// at run time): with the maker's token it leaves to the destination the token's binding names, and no row here
/// can name it. The code host's two shapes are known and declared (ruling (b): its terms are not policed).
fn declared_requests() -> RequestTable {
    let shape = |method: &str, class: RequestClass| RequestShape { host: CODE_HOST.into(), method: method.into(), path: "/repos/*/*/issues".into(), class };
    RequestTable { shapes: vec![shape("POST", RequestClass::Send), shape("GET", RequestClass::Read)] }
}

/// The kinds, each with what it is erased with.
fn declared_kinds() -> Vec<KindDecl> {
    let record = |name: Name, erased_with: Vec<Name>| KindDecl { erased_with, ..KindDecl::new(name, TABLE_RECORD, Shape::Record) };
    let side = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let with_delivery = || vec![kinds::DELIVERY, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    vec![
        record(kinds::COUNT, side.clone()).stays_on_one_machine("a count is of the diagnostics its home machine holds"),
        record(kinds::RESULT, side.clone()),
        record(kinds::EXAMPLE, side.clone()).stays_on_one_machine("an invented example stays where its case was read until it is sent"),
        record(kinds::SIGNATURE, side.clone()),
        // A bundle, a batch and a digest keep the exact bytes of a send; the state of the send is a row of the
        // pack's own keyed under the record, which the record's erase takes.
        record(kinds::BUNDLE, with_delivery()).stays_on_one_machine("a bundle stays on the machine that holds its send"),
        record(kinds::BATCH, with_delivery()).stays_on_one_machine("a batch is frozen and sent by the home machine"),
        KindDecl { erased_with: with_delivery(), ..KindDecl::new(kinds::INTERVIEW, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }) },
        KindDecl { indexed: Indexed { words: true, vector: false, graph: false }, ..record(kinds::ARRIVED, side.clone()) },
        KindDecl::new(kinds::DELIVERY, kinds::TABLE_DELIVERY, Shape::Table),
        KindDecl { erased_with: side, ..KindDecl::new(kinds::MAKER, TABLE_ENTITY, Shape::Entity { document: None }) },
        KindDecl::new(kinds::FLOOD, kinds::TABLE_FLOOD, Shape::Table).stays_on_one_machine("the flood window counts what this machine took in"),
    ]
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let work = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[effects::ROWS]);
    let by = |verb: Name| Undo::ByVerb { verb };
    // A send to a maker: one request through the one port; a secret leaving; shown to the maker, a contact the
    // frame names; its outcome settles the pack's own row.
    let sending = |name: Name, input: Name, output: Name| {
        let mut verb = VerbDecl::write(name, input, output, OUTBOUND_SEND, Undo::OneWay, &[effects::DELIVERY, effects::ROWS]).calling(ports::DELIVERY, ports::POST);
        verb.losses = vec![Loss::SecretLeaving];
        verb.shows_to = ShownTo::Input { people: false, contacts: true };
        verb.on_outcome = Some(verbs::SEND_SETTLE);
        verb
    };
    let core_only = |name: Name, input: Name, output: Name| VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(name, input, output, STANDING_GRANT_WORK, Undo::Unstated, &[effects::ROWS]) };
    vec![
        VerbDecl::read(verbs::ROUTE, form::ISSUE_REF, form::ROUTED),
        // A preview keeps the bundle; a drop closes it; a preview after a drop keeps a new one.
        work(verbs::PREVIEW, form::PREVIEW_ARGS, form::PREVIEWED, by(verbs::BUNDLE_DROP)),
        // The bytes of a bundle are the words of the report: a read answers them, and a read's answer is not kept.
        VerbDecl::read(verbs::BUNDLE_READ, form::BUNDLE_REF, form::BUNDLE_SEEN),
        work(verbs::BUNDLE_DROP, form::BUNDLE_REF, form::DELIVERY_MOVED, by(verbs::PREVIEW)),
        sending(verbs::SEND, form::SEND_ARGS, form::DELIVERY_MOVED),
        sending(JOB_EXPORT, form::NOTHING, form::EXPORTED),
        sending(verbs::RETRY, form::RETRY_ARGS, form::DELIVERY_MOVED),
        core_only(verbs::SEND_SETTLE, form::OUTCOME_TOLD, form::NOTHING),
        work(verbs::INTERVIEW_OPEN, form::INTERVIEW_OPEN, form::INTERVIEW_MOVED, by(verbs::INTERVIEW_CLOSE)),
        work(verbs::INTERVIEW_SUBMIT, form::INTERVIEW_SUBMIT, form::INTERVIEW_MOVED, by(verbs::INTERVIEW_CLOSE)),
        sending(verbs::INTERVIEW_SETTLE, form::INTERVIEW_SETTLE, form::DELIVERY_MOVED),
        work(verbs::INTERVIEW_CLOSE, form::INTERVIEW_REF, form::INTERVIEW_MOVED, by(verbs::INTERVIEW_OPEN)),
        work(verbs::MAKER_BIND, form::MAKER_BIND, form::MAKER_MOVED, by(verbs::MAKER_UNBIND)),
        work(verbs::MAKER_UNBIND, form::MAKER_REF, form::MAKER_MOVED, by(verbs::MAKER_BIND)),
        // What landed is taken back by Memory's archive or erase, which a pack cannot name as an undo.
        work(verbs::TAKE, form::TAKE_ARGS, form::TAKEN, Undo::Unstated),
        VerbDecl::read(verbs::ARRIVED_LIST, form::LIST_ARGS, form::ARRIVED),
        VerbDecl::read(verbs::SENT_LIST, form::LIST_ARGS, form::SENT),
        core_only(verbs::HEAR, form::HEARD, form::NOTHING),
    ]
}

/// The Setting keys, each with its default and its mark. Five stand before a secret leaving and are RISKY (the
/// brief's ruling (a)): the two switches, the plain connection and the two bounds of the check on an example.
fn declared_keys() -> Vec<KeyDecl> {
    let off = |name: Name| KeyDecl::new(name, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter);
    let int = |name: Name, value: i64, strictest: i64, rule: CompareRule| KeyDecl::new(name, Value::Int(value), Value::Int(strictest), rule);
    let every = Trigger::Every { period_ms: EXPORT_EVERY_MS, first: None }.to_value();
    vec![
        off(keys::IMPROVE).risky(),
        off(keys::SIGNATURES).risky(),
        // Intent 8613: the Owner may relax the encrypted connection; off and unreadable keep it required.
        KeyDecl::new(keys::SEND_PLAIN_HTTP, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter).risky(),
        int(keys::EXAMPLE_SPAN_WORDS, DEFAULT_SPAN_WORDS as i64, 1, CompareRule::SmallerIsStricter).risky(),
        int(keys::EXAMPLE_LINE_WORDS, DEFAULT_LINE_WORDS as i64, 1, CompareRule::SmallerIsStricter).risky(),
        KeyDecl::new(keys::EXPORT_EVERY, every.clone(), every, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![JOB_EXPORT], waits_cleared: Vec::new() }),
        int(keys::EXPORT_RECORDS, EXPORT_RECORDS, EXPORT_RECORDS, CompareRule::NotComparable),
        off(keys::INBOX_OPEN),
        int(keys::INBOX_FLOOD_PER_SENDER, i64::from(DEFAULT_FLOOD_PER_SENDER), 0, CompareRule::SmallerIsStricter),
        int(keys::INBOX_FLOOD_ALL, i64::from(DEFAULT_FLOOD_ALL), 0, CompareRule::SmallerIsStricter),
        int(keys::DUPLICATE_NEAR, i64::from(DEFAULT_NEAR_PER_MILLE), i64::from(DEFAULT_NEAR_PER_MILLE), CompareRule::NotComparable),
    ]
}

/// Who may do what by default: a Member and a Guest preview and drop; an Admin sends, binds and retries (the
/// Owner holds every power). A power under a send is given by no role where the Gate keeps it from a preset.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, GUEST, MEMBER};
    use verbs::*;
    let previewing = vec![ROUTE, PREVIEW, BUNDLE_READ, BUNDLE_DROP, INTERVIEW_OPEN, INTERVIEW_SUBMIT, INTERVIEW_CLOSE];
    let admin: Vec<Name> = previewing.iter().cloned().chain([SEND, RETRY, INTERVIEW_SETTLE, MAKER_BIND, MAKER_UNBIND, ARRIVED_LIST, SENT_LIST, TAKE]).collect();
    vec![RolePreset { role: ADMIN, powers: admin }, RolePreset { role: MEMBER, powers: previewing.clone() }, RolePreset { role: GUEST, powers: previewing }]
}
