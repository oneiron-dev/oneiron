//! The declaration of the meetings pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, calendar, effects, jobs, keys, kinds, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE};
use core_pack_api::decls::grant::{owner_open_key, powers};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_RECORD};
use core_pack_api::rows::store::{Indexed, KindDecl, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl,
    Version, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 3, 0);

/// Today's numbers, read from the old code.
pub mod defaults {
    /// `DEFAULT_PREP_LEAD_SECS` (`oneiron-records/src/calendar/prep/wake.rs`): 45 minutes.
    pub const BRIEF_LEAD_SECS: i64 = 45 * 60;
    /// `DEFAULT_PREP_MAX_WORDS` (`calendar/prep/pack.rs`): 250 words.
    pub const BRIEF_MAX_WORDS: i64 = 250;
    /// Off: every event that can be a meeting gets a brief. (Old `PrepPolicy::default().external_only` was on, and
    /// no Owner's word chose the narrower line.)
    pub const BRIEF_EXTERNAL_ONLY: bool = false;
    /// The manifest row `owner.calendar_outcome_grace_seconds`: 1,800 seconds.
    pub const OUTCOME_GRACE_SECS: i64 = 1_800;
    /// `CHECK_IN_CATCH_UP_SECS` (`calendar/inbox_card.rs`): 86,400 seconds.
    pub const OUTCOME_CATCH_UP_SECS: i64 = 86_400;
    /// `CHECK_IN_RE_ASK_LOCAL_HOUR` (`calendar/prep/wake.rs`): 9 in the morning.
    pub const OUTCOME_RE_ASK_LOCAL_HOUR: i64 = 9;
    /// How long the question rests open after the morning's re-ask before it rests `unknown`: one day, as the
    /// catch-up's (`calendar/inbox_card.rs` kept the rested card a day).
    pub const OUTCOME_RESTED_KEEP_SECS: i64 = 86_400;
}

/// The values a whole-number key may hold, as old `calendar/prep/setting_keys.rs` checked them (19 to 69): the
/// re-ask hour 0 to 23; the word cap at least 1 (a cap of 0 would deliver every brief empty) and at most `u32::MAX`;
/// the catch-up and the rested windows 1 to 2^53 - 1 seconds; the lead and the grace any number of seconds.
pub fn range_of(key: &Name) -> std::ops::RangeInclusive<u64> {
    const WINDOW_MOST: u64 = (1 << 53) - 1;
    match key {
        k if k == &keys::OUTCOME_RE_ASK_LOCAL_HOUR => 0..=23,
        k if k == &keys::BRIEF_MAX_WORDS => 1..=u64::from(u32::MAX),
        k if k == &keys::OUTCOME_CATCH_UP_SECS || k == &keys::OUTCOME_RESTED_KEEP_SECS => {
            1..=WINDOW_MOST
        }
        _ => 0..=u64::MAX,
    }
}

/// A whole-number Setting as the jobs read it: a key's declaration cannot say a range, so a value that is absent
/// or outside the key's range (the old code refused it) reads as the key's default; it never becomes a working
/// schedule of its own.
pub fn setting_secs(set: Option<i64>, default: i64, range: std::ops::RangeInclusive<u64>) -> u64 {
    let fits = |n: i64| u64::try_from(n).ok().filter(|n| range.contains(n));
    set.and_then(fits).or_else(|| fits(default)).unwrap_or(0)
}

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl {
        name: effects::ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = declared_jobs();
    // Every kind of `calendar` whose change can make or unmake a meeting: a new time arms the jobs again, an
    // attendee or a time kind changes the test, a cancel before the start writes `cancelled_pre_start` (G2: only
    // changes after the install are told).
    d.hears = vec![
        calendar::EVENT,
        calendar::ATTENDEE,
        calendar::TIME_KIND,
        calendar::STATUS,
    ];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant it asks for itself: its two jobs and its hearing, the read that shows them the rows, Memory's write
    // of a claim and a record, and `calendar.read`. Nothing that sends.
    d.grant_asked = GrantAsked {
        powers: [
            jobs::BRIEF_DELIVER,
            jobs::OUTCOME_ASK,
            jobs::HEARD,
            powers::READ,
            powers::WORK,
            calendar::READ,
            calendar::OCCURRENCES,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds. The two claims are about `calendar`'s event and go with its erase (a claim's key starts with its
/// subject); the two records are derived and erased with their sources; the two tables hold ids and states.
fn declared_kinds() -> Vec<KindDecl> {
    // CHOICE[MEET-2]: the outcome is `meetings.outcome`, not a claim of `calendar`.
    let claim = |name: Name| {
        let mut claim = KindDecl::new(name, TABLE_CLAIM, Shape::Claim);
        claim.indexed = Indexed {
            words: false,
            vector: false,
            graph: true,
        };
        claim
    };
    let derived = |name: Name, with: &[Name]| {
        let mut record = KindDecl::new(name, TABLE_RECORD, Shape::Record);
        record.erased_with = with
            .iter()
            .cloned()
            .chain([KIND_LINEAGE, KIND_ARCHIVE_MARK])
            .collect();
        record
    };
    vec![
        claim(kinds::OUTCOME),
        claim(kinds::OPT_IN),
        derived(kinds::BRIEF, &[]),
        // Keyed `<event stored id>/watch`: the erase and the delete of the event take it.
        KindDecl::new(kinds::WATCH, kinds::WATCH, Shape::Table).goes_with(&[calendar::EVENT]),
    ]
}

/// The verbs. Every write but the approve is reversible work at the call's place and reaches only the pack's rows.
fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [effects::ROWS];
    let write = |name, input, output, undo| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &fx)
    };
    vec![
        VerbDecl::read(verbs::IS_MEETING, form::EVENT_REF, form::MEETING_SEEN),
        VerbDecl::read(verbs::BRIEF_RENDER, form::EVENT_REF, form::BRIEF_SEEN),
        VerbDecl::read(verbs::OUTCOME_READ, form::EVENT_REF, form::OUTCOME_SEEN),
        // A machine's outcome has no true inverse: its evidence cannot be stated again (one claim per cited row) and
        // no input withdraws it, so its undo is unstated; the owner's answer is undone by a newer answer.
        write(
            verbs::OUTCOME_RECORD,
            form::OUTCOME_EVIDENCE,
            form::OUTCOME_STATED,
            Undo::Unstated,
        ),
        write(
            verbs::OUTCOME_ANSWER,
            form::OUTCOME_ANSWER,
            form::OUTCOME_STATED,
            Undo::ByVerb {
                verb: verbs::OUTCOME_ANSWER,
            },
        ),
        write(
            verbs::OPT_IN_SET,
            form::OPT_IN,
            form::OPT_IN_STATED,
            Undo::ByVerb {
                verb: verbs::OPT_IN_SET,
            },
        ),
        write(verbs::WATCH, form::EVENT_REF, form::WATCHED, Undo::Unstated),
        // The two armed jobs. An armed job's verb may not be core-only (its firing is refused, `gate.no_such_verb`:
        // MEET-N3); the body refuses any call but the pack's own firing first, `meetings.job_only`, before a lookup.
        write(
            jobs::BRIEF_DELIVER,
            form::CORE_FRAME,
            form::BRIEF_DELIVERED,
            Undo::Unstated,
        ),
        write(
            jobs::OUTCOME_ASK,
            form::CORE_FRAME,
            form::ASK_DONE,
            Undo::Unstated,
        ),
        // The entry that hears: only the core calls it.
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                jobs::HEARD,
                form::CORE_FRAME,
                form::COUNT,
                STANDING_GRANT_WORK,
                Undo::Unstated,
                &fx,
            )
        },
    ]
}

/// The normal Setting keys (each with today's number, at the vault alone because the jobs read them)
/// and the two independent risky Owner-opening keys for `meetings.outcome.answer` and `meetings.opt_in.set`.
fn declared_keys() -> Vec<KeyDecl> {
    let owner_open = |verb: Name| {
        let key = owner_open_key(verb.as_str()).expect("a meetings verb has an Owner opening key");
        KeyDecl::new(
            key,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky()
    };
    let int = |name, n: i64| {
        KeyDecl::new(
            name,
            Value::Int(n),
            Value::Int(n),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
    };
    vec![
        int(keys::BRIEF_LEAD_SECS, defaults::BRIEF_LEAD_SECS),
        int(keys::BRIEF_MAX_WORDS, defaults::BRIEF_MAX_WORDS),
        KeyDecl::new(
            keys::BRIEF_EXTERNAL_ONLY,
            Value::Bool(defaults::BRIEF_EXTERNAL_ONLY),
            Value::Bool(true),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault]),
        // CHOICE[MEET-3]: the grace is a Setting, not a row of a manifest.
        int(keys::OUTCOME_GRACE_SECS, defaults::OUTCOME_GRACE_SECS),
        int(keys::OUTCOME_CATCH_UP_SECS, defaults::OUTCOME_CATCH_UP_SECS),
        int(
            keys::OUTCOME_RE_ASK_LOCAL_HOUR,
            defaults::OUTCOME_RE_ASK_LOCAL_HOUR,
        ),
        int(
            keys::OUTCOME_RESTED_KEEP_SECS,
            defaults::OUTCOME_RESTED_KEEP_SECS,
        ),
        owner_open(verbs::OUTCOME_ANSWER),
        owner_open(verbs::OPT_IN_SET),
    ]
}

/// The jobs: two armed for one watched meeting each, at the row's place, on the home machine; and the entry that
/// hears. CHOICE[G81]: the arming the guide gives replaces the host's pass each minute.
fn declared_jobs() -> Vec<JobDecl> {
    let armed = |name: Name| {
        JobDecl::new(name.clone(), When::PerArming)
            .at_its_subject()
            .under_power(name)
            .on_the_home_machine()
            .may_be_taken_again()
    };
    vec![
        armed(jobs::BRIEF_DELIVER),
        armed(jobs::OUTCOME_ASK),
        JobDecl::hearing(jobs::HEARD).under_power(jobs::HEARD),
    ]
}

/// The Owner holds every power. An admin and an agent's Grant (`delegate`): the reads and the watch. A machine's
/// outcome recorded by hand counts only in an Owner's own hand (`machine_writer`; CLAIM-KIND-DOOR), so no preset
/// grants `meetings.outcome.record`. The owner's answer and the opt-in are the Owner's alone (the body refuses anyone
/// else: a Grant of them lets a call reach the body, never an answer stand). The follow-up's approve is not built.
fn role_presets() -> Vec<RolePreset> {
    let all = [
        verbs::IS_MEETING,
        verbs::BRIEF_RENDER,
        verbs::OUTCOME_READ,
        verbs::WATCH,
    ];
    [ADMIN, DELEGATE]
        .into_iter()
        .map(|role| RolePreset {
            role,
            powers: all.iter().cloned().collect(),
        })
        .collect()
}
