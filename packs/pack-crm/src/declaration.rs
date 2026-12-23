//! The declaration of the crm pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, effects, keys, kinds, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{
    AbsentEnd, ChangeHook, CompareRule, KeyDecl, Value, ValueType,
};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{DocumentForm, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 3, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values of the numbers the old code held as constants (old `crates/oneiron/src/campaign/`).
pub mod defaults {
    /// `presets/setting_keys.rs`: a "later" pauses a member for 60 days.
    pub const REPLY_SNOOZE_SECS: i64 = 5_184_000;
    /// `judgments.rs`: the rows of one page of a read over claims.
    pub const MEMBERS_PAGE_SIZE: i64 = 256;
    /// The brief's `crm.enrol.every_secs`: the backstop cadence of the enrolment job, 30 seconds.
    pub const ENROL_EVERY_MS: u64 = 30_000;
    /// How the job looks again at an entry whose send has not ended at the sending pack: the waits of the old held
    /// send (`crates/oneiron-server/src/campaign_enrollment.rs` lines 40 to 49), 30 seconds, doubling to 15 minutes.
    /// How many looks there are is the Setting `crm.step.look_again_most`.
    pub const LOOK_AGAIN_FIRST_SECS: u64 = 30;
    pub const LOOK_AGAIN_CAP_SECS: u64 = 900;
}

/// The names of the packs' verbs and kinds this pack calls or hears, as their own pages publish them.
pub mod leans {
    use core_pack_api::base::register::Name;
    /// `saved-query`'s change record: an Entered or a Left of one entity for one query.
    pub use forms_saved_query::kinds::CHANGE as SAVEDQUERY_CHANGE;
    /// `compliance`'s read verb: one verdict for each receiver.
    /// `saved-query`'s read of a query's changes, in key order (by entity, then by epoch).
    pub const SAVEDQUERY_CHANGES: Name = Name::new("savedquery.changes");
    pub const COMPLIANCE_JUDGE: Name = Name::new("compliance.judge");
    pub const MAIL_ACCOUNT_LIST: Name = Name::new("mail.account.list");
    pub const MAIL_DRAFT_PUT: Name = Name::new("mail.draft.put");
    pub const MAIL_DRAFT_READ: Name = Name::new("mail.draft.read");
    pub const MAIL_MESSAGE_SEND: Name = Name::new("mail.message.send");
    /// mail's outgoing row: heard, so an entry in mail's hands settles when mail's row ends.
    pub const MAIL_OUTGOING: Name = Name::new("mail.outgoing");
    /// The kinds a class of evidence names as its source: a message of mail's, an event of calendar's, and the
    /// outcome of a meeting (a claim about its event whose value begins with the outcome's word).
    pub const MAIL_MESSAGE: Name = Name::new("mail.message");
    pub use forms_calendar::kinds::EVENT as CALENDAR_EVENT;
    pub const MEETINGS_OUTCOME: Name = Name::new("meetings.outcome");
    /// The kind of a note of the notes pack: what a campaign's house guide names.
    pub const NOTES_NOTE: Name = Name::new("notes.note");
    /// The core's kind of a party outside the vault: what a membership is about.
    pub const CONTACT: Name = Name::new("memory.contact");
    /// The core's predicate of the claim that an address reaches a contact: where a member's address is read.
    pub const CONTACT_ADDRESS: Name = Name::new("memory.contact.address");
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    // The rows of the pack: not guarded. A step's words leaving the vault (by the sending pack's verb, inside a
    // person's `crm.step.send`): guarded. No job of the pack reaches the second.
    d.effects = vec![EffectDecl { name: effects::ROWS, guarded: false }, EffectDecl { name: effects::SENT_OUTSIDE, guarded: true }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // The entry that hears saved-query's changes; one firing for each entry (a member and a step) at its due
    // moment; one firing for each pause with a date.
    d.hears = vec![leans::SAVEDQUERY_CHANGE, leans::MAIL_OUTGOING];
    d.jobs = vec![
        JobDecl::hearing(verbs::ENROL).under_power(verbs::ENROL),
        JobDecl::new(verbs::ENROL_SCAN, When::Setting(keys::ENROL_EVERY)).on_the_home_machine().may_be_taken_again(),
        JobDecl::new(verbs::STEP_DUE, When::PerArming).at_its_subject().under_power(verbs::STEP_DUE),
        JobDecl::new(verbs::MEMBER_WAKE, When::PerArming).at_its_subject().under_power(verbs::MEMBER_WAKE),
    ];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // The work no person starts: the hearing, the wake of a pause, the firing of a due entry. And the verbs of
    // other packs its body calls: the Gate asks every pack on the way of a nested call for the called verb's
    // power, so a PERSON's own `crm.step.send` reaches `mail.draft.put` and `mail.message.send` only when the
    // pack holds them too, under the stricter of that person's Grant and this one. NO JOB OF THE PACK USES THE
    // TWO: `crm.step.due` calls no verb that drafts or sends (the need CRM-N6: a job that acts under the power
    // of the person who armed it), so no message leaves on the pack's own Grant alone.
    let of_others = [leans::SAVEDQUERY_CHANGES, leans::COMPLIANCE_JUDGE, leans::MAIL_ACCOUNT_LIST, leans::MAIL_DRAFT_PUT, leans::MAIL_DRAFT_READ, leans::MAIL_MESSAGE_SEND];
    d.grant_asked = GrantAsked { powers: [verbs::ENROL, verbs::ENROL_SCAN, verbs::MEMBER_WAKE, verbs::STEP_DUE, core_pack_api::decls::grant::powers::READ].into_iter().chain(of_others).collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds. A campaign, its program and a step are Entities (a step's words are its document); a program and a
/// step are written FROM their campaign, so the campaign's erase takes them. What the pack knows of a person is a
/// Claim on that person: the person's erase takes it. An entry is a row of the pack's own table, written from the
/// person and read by the person's readers; a campaign's life is one, written from the campaign.
fn declared_kinds() -> Vec<KindDecl> {
    let entity = |name: Name, document: Option<DocumentForm>| {
        let mut kind = KindDecl::new(name, TABLE_ENTITY, Shape::Entity { document });
        kind.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
        kind
    };
    let mut campaign = entity(kinds::CAMPAIGN, None);
    campaign.indexed.words = true;
    let claim = |name: &Name| {
        let mut kind = KindDecl::new(name.clone(), TABLE_CLAIM, Shape::Claim);
        kind.indexed.graph = true;
        // The moment of the last contact is upkeep; every other claim is what a person or an agent stated.
        if *name == kinds::LAST_CONTACT { kind } else { kind.both_stand() }
    };
    let mut ladder = KindDecl::new(kinds::LADDER, TABLE_RECORD, Shape::Record);
    ladder.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let from_its_source = |name: Name, table: Name| KindDecl::new(name, table, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let (entry, life) = (from_its_source(kinds::ENTRY, kinds::TABLE_ENTRY), from_its_source(kinds::CAMPAIGN_LIFE, kinds::TABLE_CAMPAIGN_LIFE));
    [
        campaign.both_stand(),
        entity(kinds::PROGRAM, None).both_stand(),
        entity(kinds::STEP, Some(DocumentForm::Text)).both_stand(),
    ]
    .into_iter()
    .chain(kinds::CLAIMS.iter().map(claim))
    .chain([ladder, entry, life.both_stand()])
    .collect()
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[effects::ROWS]);
    let core_only = |name: Name| VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(name, form::CORE_FRAME, form::NOTHING, STANDING_GRANT_WORK, Undo::Unstated, &[effects::ROWS]) };
    vec![
        VerbDecl::read(verbs::CAMPAIGN_READ, form::CAMPAIGN_ID, form::CAMPAIGN_VIEW),
        VerbDecl::read(verbs::MEMBERS, form::MEMBERS_ARGS, form::MEMBERS),
        VerbDecl::read(verbs::PIPELINE, form::CAMPAIGN_ID, form::PIPELINE),
        VerbDecl::read(verbs::DOSSIER, form::PERSON_REF, form::DOSSIER),
        // A put over a campaign writes its next version; the version before is put again by the same verb.
        write(verbs::CAMPAIGN_PUT, form::CAMPAIGN_PUT, form::CAMPAIGN_ANSWER, Undo::ByVerb { verb: verbs::CAMPAIGN_PUT }),
        write(verbs::CAMPAIGN_PAUSE, form::CAMPAIGN_REF, form::CAMPAIGN_ANSWER, Undo::ByVerb { verb: verbs::CAMPAIGN_RESUME }),
        write(verbs::CAMPAIGN_RESUME, form::CAMPAIGN_REF, form::CAMPAIGN_ANSWER, Undo::ByVerb { verb: verbs::CAMPAIGN_PAUSE }),
        write(verbs::CAMPAIGN_ARCHIVE, form::CAMPAIGN_REF, form::CAMPAIGN_ANSWER, Undo::OneWay),
        // From the launch on the campaign's steps send: an outbound send, taken back by a pause.
        VerbDecl::write(verbs::CAMPAIGN_LAUNCH, form::CAMPAIGN_REF, form::CAMPAIGN_ANSWER, OUTBOUND_SEND, Undo::ByVerb { verb: verbs::CAMPAIGN_PAUSE }, &[effects::ROWS]),
        write(verbs::PROGRAM_PUT, form::PROGRAM_PUT, form::PROGRAM_ANSWER, Undo::ByVerb { verb: verbs::PROGRAM_PUT }),
        // A review names no undo: a put of the same words and subject keeps it, so a put that puts the program
        // back as it was leaves the step reviewed; only a put that changes the words clears it.
        write(verbs::PROGRAM_REVIEW, form::PROGRAM_REVIEW, form::PROGRAM_ANSWER, Undo::Unstated),
        // A record's content is not replaced: a changed ladder is a new record, and no verb takes one back.
        write(verbs::LADDER_PUT, form::LADDER_PUT, form::LADDER_ANSWER, Undo::Unstated),
        // An intake by hand changes nothing of a paused or exited membership but its channels (the old rule of
        // `reconcile_intake`): an exit would take back more than such an enrol did, and no verb of this pack
        // takes a pause or an exit back. The undo of the three is not stated.
        write(verbs::MEMBER_ENROLL, form::ENROLL_ARGS, form::MEMBER_ANSWER, Undo::Unstated),
        write(verbs::MEMBER_PAUSE, form::MEMBER_PAUSE, form::MEMBER_ANSWER, Undo::Unstated),
        write(verbs::MEMBER_EXIT, form::MEMBER_REF, form::MEMBER_ANSWER, Undo::Unstated),
        // A stop holds: no verb of this pack lifts it.
        write(verbs::MEMBER_SUPPRESS, form::PERSON_REF, form::SUPPRESSED, Undo::OneWay),
        // A stage does not go back.
        write(verbs::STAGE_ADVANCE, form::ADVANCE_ARGS, form::STAGE_ANSWER, Undo::OneWay),
        write(verbs::STAGE_ATTEST, form::ADVANCE_ARGS, form::STAGE_ANSWER, Undo::OneWay),
        // A coded reply may exit or suppress: what it did is not taken back by one verb.
        write(verbs::REPLY_ROUTE, form::REPLY_ARGS, form::ROUTED, Undo::Unstated),
        write(verbs::FIT_SET, form::FIT_ARGS, form::CLAIMED, Undo::ByVerb { verb: verbs::FIT_SET }),
        write(verbs::CADENCE_SET, form::CADENCE_ARGS, form::CLAIMED, Undo::ByVerb { verb: verbs::CADENCE_SET }),
        // An accepted claim is believed from the act's moment; a later exit or a later stage is another act.
        write(verbs::PROPOSAL_ACCEPT, form::PROPOSAL_REF, form::CLAIMED, Undo::Unstated),
        // One step to one member: a send to a person outside, never taken back. What leaves, leaves by the
        // sending pack's own verb, a nested call. The recipient is in the frame.
        VerbDecl { reads_recipients: true, ..VerbDecl::write(verbs::STEP_SEND, form::STEP_SEND_ARGS, form::STEP_SENT, OUTBOUND_SEND, Undo::OneWay, &[effects::ROWS, effects::SENT_OUTSIDE]) },
        // The firing of an armed entry writes rows of the pack and sends NOTHING: at the due moment it marks the
        // entry as waiting for a person's `crm.step.send`; for an entry a person's send handed over it reads the
        // sending pack's row. Its body calls no verb that drafts or sends.
        // An armed job's verb is not declared core-only (the Gate fires it as a verb): the body itself answers
        // only the pack's own firing (`cx.is_own_act_of`), and no role's preset holds the power.
        VerbDecl::write(verbs::STEP_DUE, form::CORE_FRAME, form::STEP_SENT, REVERSIBLE_WORK, Undo::Unstated, &[effects::ROWS]),
        core_only(verbs::ENROL),
        // The backstop's job: it reads saved-query's changes and writes memberships and entries. Nothing leaves.
        VerbDecl::write(verbs::ENROL_SCAN, form::CORE_FRAME, form::NOTHING, REVERSIBLE_WORK, Undo::Unstated, &[effects::ROWS]),
        // The wake of a dated pause: the same, by the pack's own firing alone.
        VerbDecl::write(verbs::MEMBER_WAKE, form::CORE_FRAME, form::NOTHING, REVERSIBLE_WORK, Undo::Unstated, &[effects::ROWS]),
    ]
}

/// The Setting keys, all NORMAL (the brief's ruling (a): a send to a person outside is guarded by the caller's
/// live power, `compliance`'s verdict, the stop and Check-in's mode, none of them a key of this pack).
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    // A cap nobody has set is no cap; one that is set binds.
    let not_set = |name: Name, strictest: i64| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(strictest),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    vec![
        int(keys::REPLY_SNOOZE_SECS, REPLY_SNOOZE_SECS),
        not_set(keys::STEP_CHANNEL_MAX_BYTES, 0),
        not_set(keys::STEP_ARM_MAX_BYTES, 0),
        not_set(keys::STEP_SUBJECT_MAX_BYTES, 0),
        not_set(keys::STEP_LOOK_AGAIN_MOST, 1),
        int(keys::MEMBERS_PAGE_SIZE, MEMBERS_PAGE_SIZE),
        {
            let every = Trigger::Every { period_ms: ENROL_EVERY_MS, first: None }.to_value();
            KeyDecl::new(keys::ENROL_EVERY, every.clone(), every, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![verbs::ENROL_SCAN], waits_cleared: Vec::new() })
        },
        // On, a step's copy is reviewed by a person before its first send (an act in the world).
        KeyDecl::new(keys::COPY_REVIEW, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).risky(),
    ]
}

/// Who may do what by default. An Admin holds every verb a person calls that a role can give (the brief: "Owner
/// and Admin all"), the launch and the review of copy among them. `crm.step.send` is in no preset: it reaches a
/// guarded effect, and the core gives no such verb by a role (a send is held by a Grant that names it).
// CHOICE[CRM-7]: the brief names no preset for a Member. Built: a Member reads and works campaigns and people,
// a stop and a stage with them (to honour a "stop" and to move a stage on evidence is a salesperson's daily
// work), and holds no launch, no review of copy, no send and no archive: what makes words leave is an Admin's.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    use verbs::*;
    let member = vec![
        CAMPAIGN_READ, MEMBERS, PIPELINE, DOSSIER, CAMPAIGN_PUT, CAMPAIGN_PAUSE, CAMPAIGN_RESUME, PROGRAM_PUT, LADDER_PUT, MEMBER_ENROLL, MEMBER_PAUSE,
        MEMBER_EXIT, MEMBER_SUPPRESS, STAGE_ADVANCE, STAGE_ATTEST, REPLY_ROUTE, FIT_SET, CADENCE_SET, PROPOSAL_ACCEPT,
    ];
    let admin: Vec<Name> = member.iter().cloned().chain([CAMPAIGN_ARCHIVE, CAMPAIGN_LAUNCH, PROGRAM_REVIEW]).collect();
    vec![RolePreset { role: ADMIN, powers: admin }, RolePreset { role: MEMBER, powers: member }]
}
