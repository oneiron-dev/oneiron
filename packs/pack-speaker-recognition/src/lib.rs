//! The **speaker** pack: telling a speaker by voice. The vault keeps a print of a person's voice, on that person's
//! own yes, so that a speaker can be told in a call or a recording. A match is evidence: it names a speaker in a
//! transcript; it proves nobody and opens nothing.
//!
//! A host adds it with [`declaration`] and [`body`]. Every name it declares is a constant here.

mod body;
mod declaration;
pub mod forms;
mod match_work;
pub mod matching;
pub mod print;
pub mod roster;

#[cfg(test)]
mod tests;

pub use body::SpeakerBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("speaker");

/// Its kinds of row, each in a table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One subject's print: the sample vectors, their weighted centre, the space, a generation, when it must be gone.
    pub const PRINT: Name = Name::new("speaker.print");
    pub const TABLE_PRINT: Name = Name::new("speaker.print");
    /// One session's roster: who spoke when and how each was told; no vector and no score.
    pub const ROSTER: Name = Name::new("speaker.roster");
    pub const TABLE_ROSTER: Name = Name::new("speaker.roster");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const ENROLL: Name = Name::new("speaker.enroll");
    pub const MATCH: Name = Name::new("speaker.match");
    pub const ROSTER_PUT: Name = Name::new("speaker.roster.put");
    /// Which speakers entered a container, answered from the roster rows.
    pub const ROSTER_ENTERED: Name = Name::new("speaker.roster.entered");
    pub const FORGET: Name = Name::new("speaker.forget");
    /// The job's verb: deletes prints whose keeping time ran out.
    pub const EXPIRE: Name = Name::new("speaker.expire");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// On: no print without the subject's standing yes. Risky.
    pub const ENROLL_NEEDS_YES: Name = Name::new("speaker.enroll.needs_yes");
    /// Milliseconds a print stays after it was enrolled; absent: no clock drops a print.
    pub const PRINT_KEEP_AFTER_END: Name = Name::new("speaker.print.keep_after_end");
    /// Thousandths of cosine a voice must reach to be named (550 to 750; default 650).
    pub const MATCH_KNOWN: Name = Name::new("speaker.match.known");
    /// Thousandths of cosine two unknown voices must reach to be one unknown speaker (default 700).
    pub const CLUSTER_LINK: Name = Name::new("speaker.cluster.link");
    /// Distinct languages a print's samples must span to be called calibrated (default 2).
    pub const CALIBRATION_MIN_LANGUAGES: Name = Name::new("speaker.calibration.min_languages");
    /// The cadence of the expiry job (default one day).
    pub const EXPIRE_EVERY: Name = Name::new("speaker.expire.every");
}

/// The effects its writes reach. Unguarded.
pub const EFFECT_PRINT_ROWS: Name = Name::new("speaker.print_rows");
pub const EFFECT_ROSTER_ROWS: Name = Name::new("speaker.roster_rows");

/// The words a refusal or a notice of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// No standing yes of the subject (`speaker.enroll.needs_yes` lets an enrolment through without one).
    pub const NO_YES: Name = Name::new("speaker.no_yes");
    /// A print was forgotten (the notice to the member whose logged word an agent forgot).
    pub const FORGOTTEN: Name = Name::new("speaker.forgotten");
    /// A speaker nobody knows.
    pub const UNKNOWN: Name = Name::new("speaker.unknown");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("speaker.input_unreadable");
    /// The body was called with a name that is none of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("speaker.no_such_entry");
    /// An embedding space, a sample or a vector that does not hold together (empty, not finite, wrong dimension).
    pub const BAD_VECTORS: Name = Name::new("speaker.bad_vectors");
    /// The subject named is not the caller: enrolling or forgetting another person's print needs the core to judge
    /// that person's own-data Grant (need G116, G82).
    pub const SUBJECT_NOT_CALLER: Name = Name::new("speaker.subject_not_caller");
    /// The place's law asks a written release for a third party's voice and none is shown for this enrolment.
    pub const RELEASE_OWED: Name = Name::new("speaker.release_owed");
    /// A Setting's value is outside what the pack can read (`speaker.match.known` outside 550 to 750).
    pub const SETTING_OUT_OF_RANGE: Name = Name::new("speaker.setting_out_of_range");
    /// A segment of a roster is told by a print that is not the subject's print at that generation, in that space,
    /// for that purpose, now (withdrawn, erased or enrolled again while the match ran): the roster is not kept.
    pub const PRINT_CHANGED: Name = Name::new("speaker.print_changed");
    /// The print or the roster of that key sits at another place than the act's: it is replaced there.
    pub const ROW_ELSEWHERE: Name = Name::new("speaker.row_elsewhere");
    /// A roster's segments do not hold together (ids, spans, speaker keys).
    pub const BAD_ROSTER: Name = Name::new("speaker.bad_roster");

    pub const ALL: &[Name] = &[
        NO_YES, FORGOTTEN, UNKNOWN, INPUT_UNREADABLE, NO_SUCH_ENTRY, BAD_VECTORS, SUBJECT_NOT_CALLER,
        RELEASE_OWED, SETTING_OUT_OF_RANGE, PRINT_CHANGED, BAD_ROSTER, ROW_ELSEWHERE,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> SpeakerBody {
    SpeakerBody::new()
}
