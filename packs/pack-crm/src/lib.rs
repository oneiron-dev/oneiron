//! The **crm** pack: where the vault stands with a person outside, and the campaign that works that person.
//!
//! A host adds the pack with two calls: [`declaration`] (the data the core carries it by) and [`body`] (the compiled
//! body). Every name the pack declares is a constant of this file. The pure rules (values in, values out) are the
//! modules listed in `PORTED.md`; the body calls them and holds none of their rules again.
//!
//! What a person outside is to a campaign is a set of CLAIMS on that person (`crm.member`, `crm.stage`, `crm.fit`,
//! `crm.cadence`, `crm.last_contact`): a campaign keeps no list of people. A campaign, its program and each step are
//! Entities; a step's words are its document. A ladder is a Record.

pub mod arm_outcomes;
pub mod consultancy_ladder;
pub mod copy_review_rule;
pub mod fit_fold;
pub mod judgment_rows;
pub mod ladder;
pub mod member_fold;
pub mod opt_out_line;
pub mod stage_moves;
pub mod step_rules;
pub mod sticky_sender;
pub mod unsubscribe_link;

mod body;
mod declaration;
pub mod forms;

#[cfg(test)]
mod tests;
/// The body's pure conversions between a stored head and the fold's value, for the crate's own tests.
#[cfg(test)]
pub(crate) use body::for_tests as body_for_tests;

pub use body::CrmBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("crm");

/// Its kinds of row. A claim's kind is its predicate.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A campaign: an Entity. Its fields hold its ladder, its house guide, its brief and the two lines of its mail.
    pub const CAMPAIGN: Name = Name::new("crm.campaign");
    /// A campaign's program: an Entity. The saved query it draws from and its steps in order.
    pub const PROGRAM: Name = Name::new("crm.program");
    /// One step of a program: an Entity whose document is the words the step sends.
    pub const STEP: Name = Name::new("crm.step");
    /// A membership: a Claim on a person, one head for each source that holds it; a read folds the heads.
    pub const MEMBER: Name = Name::new("crm.member");
    /// A stage: a Claim on a person for one campaign, written from the rows that are its evidence.
    pub const STAGE: Name = Name::new("crm.stage");
    /// A human's fit or not-fit of a person for one profile: a Claim.
    pub const FIT: Name = Name::new("crm.fit");
    /// When the vault was last in contact with a person: a Claim written from the exchange.
    pub const LAST_CONTACT: Name = Name::new("crm.last_contact");
    /// How often the owner wants contact with a person: a Claim.
    pub const CADENCE: Name = Name::new("crm.cadence");
    /// A stage ladder: a Record. Stages in order, the evidence each move allows, the reply routes.
    pub const LADDER: Name = Name::new("crm.ladder");
    /// One send of one step to one member: a row of the pack's own table, written from the person and read by
    /// the person's readers. Ids, a state and moments; no word and no address.
    pub const ENTRY: Name = Name::new("crm.entry");
    pub const TABLE_ENTRY: Name = Name::new("crm.entry");
    /// A campaign's life: its state, its version, who launched it. A row of the pack's own table, written from
    /// the campaign and read by its readers, so that a pause or a launch never writes the campaign's entity again.
    pub const CAMPAIGN_LIFE: Name = Name::new("crm.campaign_life");
    pub const TABLE_CAMPAIGN_LIFE: Name = Name::new("crm.campaign_life");

    /// The claims on a person, in one list: what goes with the person's erase.
    pub const CLAIMS: &[Name] = &[MEMBER, STAGE, FIT, LAST_CONTACT, CADENCE];
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const CAMPAIGN_READ: Name = Name::new("crm.campaign.read");
    pub const MEMBERS: Name = Name::new("crm.members");
    pub const PIPELINE: Name = Name::new("crm.pipeline");
    pub const DOSSIER: Name = Name::new("crm.dossier");
    pub const CAMPAIGN_PUT: Name = Name::new("crm.campaign.put");
    pub const CAMPAIGN_PAUSE: Name = Name::new("crm.campaign.pause");
    pub const CAMPAIGN_RESUME: Name = Name::new("crm.campaign.resume");
    pub const CAMPAIGN_ARCHIVE: Name = Name::new("crm.campaign.archive");
    pub const CAMPAIGN_LAUNCH: Name = Name::new("crm.campaign.launch");
    pub const PROGRAM_PUT: Name = Name::new("crm.program.put");
    /// A person's review of steps' copy: an act apart from the writing, for the program's version that person read.
    pub const PROGRAM_REVIEW: Name = Name::new("crm.program.review");
    pub const LADDER_PUT: Name = Name::new("crm.ladder.put");
    pub const MEMBER_ENROLL: Name = Name::new("crm.member.enroll");
    pub const MEMBER_PAUSE: Name = Name::new("crm.member.pause");
    pub const MEMBER_EXIT: Name = Name::new("crm.member.exit");
    pub const MEMBER_SUPPRESS: Name = Name::new("crm.member.suppress");
    pub const STAGE_ADVANCE: Name = Name::new("crm.stage.advance");
    pub const STAGE_ATTEST: Name = Name::new("crm.stage.attest");
    pub const REPLY_ROUTE: Name = Name::new("crm.reply.route");
    pub const FIT_SET: Name = Name::new("crm.fit.set");
    pub const CADENCE_SET: Name = Name::new("crm.cadence.set");
    /// A person accepts a membership or a stage that waits for approval (what the pack's own job or an agent stated).
    pub const PROPOSAL_ACCEPT: Name = Name::new("crm.proposal.accept");
    /// The send of one step to one member, by a person who holds this power.
    pub const STEP_SEND: Name = Name::new("crm.step.send");
    /// The job armed for one entry: only the core calls it. It sends nothing (a job runs under the pack's own
    /// Grant, and no send leaves on that alone): at the due moment it marks the entry as waiting for a person's
    /// `crm.step.send`, and it reads what became of an entry a person's send handed to the sending pack.
    pub const STEP_DUE: Name = Name::new("crm.step.due");
    /// The entry that hears `savedquery.change`: only the core calls it.
    pub const ENROL: Name = Name::new("crm.enrol");
    /// The backstop of the hearing: a job on a cadence that reads the changes of every program's saved query
    /// through `saved-query`'s own read verb.
    pub const ENROL_SCAN: Name = Name::new("crm.enrol.scan");
    /// The job armed for one pause with a date: only the core calls it.
    pub const MEMBER_WAKE: Name = Name::new("crm.member.wake");
}

/// Its Setting keys, all NORMAL.
pub mod keys {
    use core_pack_api::base::register::Name;
    pub const REPLY_SNOOZE_SECS: Name = Name::new("crm.reply.snooze_secs");
    pub const COPY_REVIEW: Name = Name::new("crm.copy_review");
    /// The bounds of a step's channel name, arm label and mail subject, in bytes. Not set: no bound.
    pub const STEP_CHANNEL_MAX_BYTES: Name = Name::new("crm.step.channel_max_bytes");
    pub const STEP_ARM_MAX_BYTES: Name = Name::new("crm.step.arm_max_bytes");
    pub const STEP_SUBJECT_MAX_BYTES: Name = Name::new("crm.step.subject_max_bytes");
    /// The most looks at a send that has not ended; after the last of them it fails. Not set: the looks go on, and no
    /// send fails for their count.
    pub const STEP_LOOK_AGAIN_MOST: Name = Name::new("crm.step.look_again_most");
    pub const MEMBERS_PAGE_SIZE: Name = Name::new("crm.members.page_size");
    /// The cadence of the enrolment's backstop job.
    pub const ENROL_EVERY: Name = Name::new("crm.enrol.every");
}

/// Its effects: its rows change (unguarded); a step's words leave the vault by the sending pack's verb (guarded).
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("crm.rows");
    pub const SENT_OUTSIDE: Name = Name::new("crm.sent_outside");
}

/// The purposes of the pack's ids.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// One send of one step to one member: (campaign, person, epoch, step).
    pub const ENTRY: Purpose = Purpose::new("crm.entry");
    /// The origin of a campaign, a program, a step, a membership's head and the other claims.
    pub const ORIGIN: Purpose = Purpose::new("crm.origin");
    /// The campaign's own lines a review of a step's copy was given with: (its marking, its postal address).
    pub const REVIEWED_LINES: Purpose = Purpose::new("crm.reviewed_lines");
    pub const ALL: &[Purpose] = &[ENTRY, ORIGIN, REVIEWED_LINES];
}

/// The words its receipts and refusals end in.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const ENROLLED: Name = Name::new("crm.enrolled");
    pub const PAUSED: Name = Name::new("crm.paused");
    pub const EXITED: Name = Name::new("crm.exited");
    pub const SUPPRESSED: Name = Name::new("crm.suppressed");
    pub const ADVANCED: Name = Name::new("crm.advanced");
    pub const PROPOSED: Name = Name::new("crm.proposed");
    pub const SENT: Name = Name::new("crm.sent");
    /// The firing of a due entry sent nothing: the entry waits for a person who holds the send's power.
    pub const AWAITS_SENDER: Name = Name::new("crm.awaits_a_persons_send");
    /// The sending pack's row had not ended at the last look `crm.step.look_again_most` allows: the send failed.
    pub const NOT_ENDED_AFTER_LAST_LOOK: Name = Name::new("crm.send_not_ended_at_the_last_look");
    pub const RECEIPT_WORDS: &[Name] = &[ENROLLED, PAUSED, EXITED, SUPPRESSED, ADVANCED, PROPOSED, SENT, AWAITS_SENDER, NOT_ENDED_AFTER_LAST_LOOK];

    /// The arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("crm.input_unreadable");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("crm.no_such_entry");
    /// No campaign with that id at the call's place (or one the caller is not shown).
    pub const NO_SUCH_CAMPAIGN: Name = Name::new("crm.no_such_campaign");
    /// No person, step, ladder or membership with that id that the caller is shown.
    pub const NO_SUCH_ROW: Name = Name::new("crm.no_such_row");
    /// The version the caller read is not the one that stands.
    pub const STALE_VERSION: Name = Name::new("crm.stale_version");
    /// A campaign name, a program or a step breaks a rule of `step_rules`; the reason says which.
    pub const STEP_INVALID: Name = Name::new("crm.step_invalid");
    /// A ladder breaks a rule of `ladder`; the reason says which.
    pub const LADDER_INVALID: Name = Name::new("crm.ladder_invalid");
    /// A stage move names no evidence row the act is shown.
    pub const NO_EVIDENCE: Name = Name::new("crm.no_evidence");
    /// The ladder allows no such move from the stage that stands (a stage does not go back).
    pub const MOVE_NOT_ALLOWED: Name = Name::new("crm.move_not_allowed");
    /// A send was asked for a campaign that is not launched (a draft, paused or archived).
    pub const NOT_LAUNCHED: Name = Name::new("crm.not_launched");
    /// The member is suppressed, exited or paused, or the entry was sent already: nothing is sent.
    pub const MEMBER_NOT_DUE: Name = Name::new("crm.member_not_due");
    /// `compliance.judge` asks: the receiver's verdict did not pass; the reason names the asks.
    pub const COMPLIANCE_ASKS: Name = Name::new("crm.compliance_asks");
    /// The step's copy was not reviewed, and `crm.copy_review` is on.
    pub const COPY_NOT_REVIEWED: Name = Name::new("crm.copy_not_reviewed");
    /// A send's frame names no recipient, more than one, or one that is not the member's address.
    pub const RECIPIENT_MISMATCH: Name = Name::new("crm.recipient_mismatch");
    /// An answer of another pack's verb does not read as its published form.
    pub const ANSWER_UNREADABLE: Name = Name::new("crm.answer_unreadable");
    /// A verb of another pack that a step's send calls was refused; the reason names its word.
    pub const SENDER_REFUSED: Name = Name::new("crm.sender_refused");
    pub const ERROR_WORDS: &[Name] = &[
        INPUT_UNREADABLE, NO_SUCH_ENTRY, NO_SUCH_CAMPAIGN, NO_SUCH_ROW, STALE_VERSION, STEP_INVALID, LADDER_INVALID, NO_EVIDENCE,
        MOVE_NOT_ALLOWED, NOT_LAUNCHED, MEMBER_NOT_DUE, COMPLIANCE_ASKS, COPY_NOT_REVIEWED, RECIPIENT_MISMATCH, ANSWER_UNREADABLE, SENDER_REFUSED,
    ];
}

/// The purpose of an id this pack makes from ids (never from content).
pub(crate) const ORIGIN: Purpose = purposes::ORIGIN;

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> CrmBody {
    CrmBody::new()
}
