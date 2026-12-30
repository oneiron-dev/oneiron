// PORTED FROM crates/oneiron-store/src/note_kind.rs @ fc850abbb26
//! The kinds of note as rows, not enum arms: the seven kinds that ship and their defaults, the
//! syntax of a kind's name, the check a registered kind meets, a note's own overrides of its
//! kind's defaults (FIX 2418), and the defaults in force for one note. Also ported from
//! `crates/oneiron/src/note/kinds.rs` (registration and the listing) and
//! `crates/oneiron/src/note/overrides.rs` (validate and apply).
// CHOICE[NOTE-G1]: each kind Setting can be set at the Vault or at the kind's Row.
// Extraction, level and seal are individual Text values; the archive delay in days is an Int.
// The body resolves these Settings against the kind's defaults below.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The longest kind or pack name, in bytes.
pub const KIND_NAME_MAX_BYTES: usize = 128;

/// When the Dreamer may extract from a note of the kind (`notes.kind.extraction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Extraction {
    Allowed,
    AfterSeal,
    /// A diary: kept from the Dreamer's extraction ("private only").
    PrivateOnly,
    Disabled,
}

impl Extraction {
    /// Never extract, even after sealing. Keep the existing `disabled` word and wire value.
    #[expect(non_upper_case_globals, reason = "spelled like an extraction variant")]
    pub const Never: Self = Self::Disabled;
}

/// Where a note of the kind is put (`notes.kind.level`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    WriterOnly,
    Relationship,
    Vault,
    /// Out of default context, not private: read only when asked for by name.
    ExplicitOnly,
}

/// How long a note of the kind stays (`notes.kind.archive_after` holds the days).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retention {
    Durable,
    /// Sealed with the end of its run (the scratchpad).
    SessionSealed,
    ArchiveAfterDays,
}

/// Who may seal a note of the kind (`notes.kind.seal`): any caller of `notes.seal` (`writer`,
/// the default) or a holder of `notes.approve` (`granted`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seal {
    #[default]
    Writer,
    Granted,
}

/// A kind's defaults. `archive_after_days` is set exactly when `retention` is `ArchiveAfterDays`,
/// and is then positive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindDefaults {
    pub extraction: Extraction,
    pub level: Level,
    pub retention: Retention,
    pub archive_after_days: Option<u32>,
    #[serde(default)]
    pub seal: Seal,
}

const fn defaults(
    extraction: Extraction,
    level: Level,
    retention: Retention,
    archive_after_days: Option<u32>,
) -> KindDefaults {
    KindDefaults {
        extraction,
        level,
        retention,
        archive_after_days,
        seal: Seal::Writer,
    }
}

const fn granted_defaults(
    extraction: Extraction,
    level: Level,
    retention: Retention,
    archive_after_days: Option<u32>,
) -> KindDefaults {
    KindDefaults {
        extraction,
        level,
        retention,
        archive_after_days,
        seal: Seal::Granted,
    }
}

/// The kinds that ship, by name. A brief is the first kind added (`notes.kind.register`). None ships private: a note
/// is its writer's alone only where its writer locks it, with [`NoteOverrides::level`] at [`Level::WriterOnly`].
/// `conduct` ships with `seal: Seal::Granted` (rules of conduct need approval via `notes.approve`).
pub const SHIPPED_KINDS: [(&str, KindDefaults); 7] = [
    ("scratchpad", defaults(Extraction::AfterSeal, Level::Relationship, Retention::SessionSealed, None)),
    ("observation", defaults(Extraction::Allowed, Level::Relationship, Retention::Durable, None)),
    ("handoff", defaults(Extraction::AfterSeal, Level::Relationship, Retention::ArchiveAfterDays, Some(60))),
    ("research", defaults(Extraction::AfterSeal, Level::Vault, Retention::Durable, None)),
    ("reflection", defaults(Extraction::AfterSeal, Level::Relationship, Retention::Durable, None)),
    ("diary", defaults(Extraction::PrivateOnly, Level::Relationship, Retention::Durable, None)),
    ("conduct", granted_defaults(Extraction::AfterSeal, Level::Vault, Retention::Durable, None)),
];

/// A shipped kind's defaults.
pub fn shipped_kind_defaults(kind: &str) -> Option<KindDefaults> {
    SHIPPED_KINDS.iter().find(|(name, _)| *name == kind).map(|&(_, defaults)| defaults)
}

/// The defaults of a namespaced kind that was never registered: no extraction, durable, at the
/// relationship's level (the old `context_in_txn` and `note_defaults_in_txn` for a plugin kind).
pub fn unregistered_kind_defaults() -> KindDefaults {
    defaults(Extraction::Disabled, Level::Relationship, Retention::Durable, None)
}

/// The defaults of `kind`: a shipped kind's own (a row cannot change them), else its registered
/// row's; `None` for a kind with neither (the caller answers `notes.kind_unknown`, or
/// [`unregistered_kind_defaults`] for a namespaced kind it admits).
pub fn kind_defaults(kind: &str, registered: Option<KindDefaults>) -> Option<KindDefaults> {
    shipped_kind_defaults(kind).or(registered)
}

/// A kind or pack name: 1 to 128 bytes of lower-case ASCII letters, digits and `._/-`.
pub fn valid_kind_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= KIND_NAME_MAX_BYTES && name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._/-".contains(&c))
}

/// Why a kind's registration or a note's overrides are refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindRefusal {
    /// The pack's or the kind's name breaks [`valid_kind_name`].
    NameInvalid,
    /// The kind is not under its pack's name (`<pack>/...`) and is not a shipped kind as shipped.
    NotUnderPack,
    /// Days are named without `ArchiveAfterDays`, or `ArchiveAfterDays` without positive days.
    RetentionDaysMismatch,
}

fn retention_days_agree(retention: Retention, days: Option<u32>) -> bool {
    matches!(
        (retention, days),
        (Retention::ArchiveAfterDays, Some(1..))
            | (Retention::Durable | Retention::SessionSealed, None)
    )
}

/// The check a kind meets before it is registered by `pack`.
pub fn check_kind_registration(pack: &str, kind: &str, defaults: &KindDefaults) -> Result<(), KindRefusal> {
    if !valid_kind_name(pack) || !valid_kind_name(kind) {
        return Err(KindRefusal::NameInvalid);
    }
    let under_pack = kind.strip_prefix(pack).is_some_and(|rest| rest.starts_with('/'));
    if !under_pack && shipped_kind_defaults(kind) != Some(*defaults) {
        return Err(KindRefusal::NotUnderPack);
    }
    if !retention_days_agree(defaults.retention, defaults.archive_after_days) {
        return Err(KindRefusal::RetentionDaysMismatch);
    }
    Ok(())
}

/// The check a kind meets before a PERSON registers it (the old person-stamped contract of the brief kind,
/// `crates/oneiron/src/note/kind_contract.rs`): any valid name, a shipped kind only as it ships, and days that agree.
pub fn check_person_registration(kind: &str, defaults: &KindDefaults) -> Result<(), KindRefusal> {
    if !valid_kind_name(kind) {
        return Err(KindRefusal::NameInvalid);
    }
    if shipped_kind_defaults(kind).is_some_and(|shipped| shipped != *defaults) {
        return Err(KindRefusal::NotUnderPack);
    }
    if !retention_days_agree(defaults.retention, defaults.archive_after_days) {
        return Err(KindRefusal::RetentionDaysMismatch);
    }
    Ok(())
}

/// Every kind in force, by name: the shipped ones and the registered rows; a row of a shipped
/// kind's name leaves the shipped defaults (registration only takes it when it is equal to them).
pub fn kinds_in_force<'a>(registered: impl IntoIterator<Item = (&'a str, KindDefaults)>) -> BTreeMap<&'a str, KindDefaults> {
    let mut kinds: BTreeMap<&str, KindDefaults> = SHIPPED_KINDS.iter().copied().collect();
    for (name, defaults) in registered {
        kinds.entry(name).or_insert(defaults);
    }
    kinds
}

/// A note's own overrides of its kind's defaults (FIX 2418): a seal freezes the text, not these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction: Option<Extraction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention: Option<Retention>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_after_days: Option<u32>,
}

impl NoteOverrides {
    /// Overrides that change nothing (the row's field is then left out).
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Only an `ArchiveAfterDays` override names its days, and they are positive; days with no
/// retention override are refused.
pub fn check_overrides(overrides: &NoteOverrides) -> Result<(), KindRefusal> {
    match (overrides.retention, overrides.archive_after_days) {
        (Some(Retention::ArchiveAfterDays), Some(1..)) | (Some(Retention::Durable | Retention::SessionSealed), None) | (None, None) => Ok(()),
        _ => Err(KindRefusal::RetentionDaysMismatch),
    }
}

/// The defaults in force for one note: its kind's, with each field the note overrides replaced;
/// a retention override brings its own days (none for a durable one).
pub fn note_defaults(kind: KindDefaults, overrides: &NoteOverrides) -> KindDefaults {
    let mut out = kind;
    if let Some(extraction) = overrides.extraction {
        out.extraction = extraction;
    }
    if let Some(level) = overrides.level {
        out.level = level;
    }
    if let Some(retention) = overrides.retention {
        out.retention = retention;
        out.archive_after_days = overrides.archive_after_days;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registered_kind_sits_under_its_pack_and_names_days_only_to_archive() {
        let brief = defaults(Extraction::AfterSeal, Level::Vault, Retention::Durable, None);
        assert_eq!(check_kind_registration("notes", "notes/brief", &brief), Ok(()));
        assert_eq!(check_kind_registration("notes", "notesx/brief", &brief), Err(KindRefusal::NotUnderPack));
        assert_eq!(check_kind_registration("notes", "handoff", &brief), Err(KindRefusal::NotUnderPack));
        assert_eq!(check_kind_registration("Notes", "notes/brief", &brief), Err(KindRefusal::NameInvalid));
        assert!(!valid_kind_name(&"a".repeat(129)) && valid_kind_name(&"a".repeat(128)));
        let zero = defaults(Extraction::Allowed, Level::Vault, Retention::ArchiveAfterDays, Some(0));
        assert_eq!(check_kind_registration("notes", "notes/x", &zero), Err(KindRefusal::RetentionDaysMismatch));
        let stray = defaults(Extraction::Allowed, Level::Vault, Retention::Durable, Some(3));
        assert_eq!(check_kind_registration("notes", "notes/x", &stray), Err(KindRefusal::RetentionDaysMismatch));
        let listed = kinds_in_force([("handoff", brief), ("notes/brief", brief)]);
        assert_eq!(listed.len(), SHIPPED_KINDS.len() + 1);
        assert_eq!(shipped_kind_defaults("conduct").map(|d| d.seal), Some(Seal::Granted));
        assert_eq!(listed["handoff"], shipped_kind_defaults("handoff").unwrap(), "a row cannot change a shipped kind");
        assert_eq!(kind_defaults("notes/brief", Some(brief)), Some(brief));
        assert_eq!(kind_defaults("handoff", Some(brief)), shipped_kind_defaults("handoff"));
        assert_eq!(kind_defaults("notes/none", None), None);
        assert_eq!(unregistered_kind_defaults().extraction, Extraction::Disabled);
    }

    #[test]
    fn kind_registration_rejects_zero_days_for_durable_and_session_sealed() {
        for retention in [Retention::Durable, Retention::SessionSealed] {
            let zero = defaults(Extraction::Allowed, Level::Vault, retention, Some(0));
            let mismatch = Err(KindRefusal::RetentionDaysMismatch);
            assert_eq!(check_kind_registration("notes", "notes/x", &zero), mismatch);
            assert_eq!(check_person_registration("notes/x", &zero), mismatch);
        }
    }

    #[test]
    fn fix_2418_a_note_overrides_its_kinds_defaults() {
        let handoff = shipped_kind_defaults("handoff").unwrap();
        let durable = NoteOverrides { retention: Some(Retention::Durable), ..NoteOverrides::default() };
        assert_eq!(check_overrides(&durable), Ok(()));
        assert_eq!(note_defaults(handoff, &durable).archive_after_days, None, "a retention override brings its own days");
        let private = NoteOverrides { level: Some(Level::WriterOnly), ..NoteOverrides::default() };
        let mixed = note_defaults(handoff, &private);
        assert_eq!((mixed.level, mixed.archive_after_days), (Level::WriterOnly, Some(60)));
        assert_eq!(check_overrides(&NoteOverrides { archive_after_days: Some(5), ..NoteOverrides::default() }), Err(KindRefusal::RetentionDaysMismatch));
        assert_eq!(check_overrides(&NoteOverrides { retention: Some(Retention::ArchiveAfterDays), archive_after_days: Some(0), ..NoteOverrides::default() }), Err(KindRefusal::RetentionDaysMismatch));
        assert!(NoteOverrides::default().is_empty());
    }
}
