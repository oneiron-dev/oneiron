//! The kinds of note: a kind is a row, not an enum arm. Six ship; every other is registered. Its three defaults
//! are the row's, and a Setting at the row replaces each.
// PORTED FROM crates/oneiron/src/note/kinds.rs, kind_contract.rs and overrides.rs (the rules; the side tables are rows).

use super::note::{EXTRACTIONS, LEVELS, SEALS, of_word};
use super::project_kind::{name_of_key, new_key, registration_for, registration_here};
use super::{Act, by_rule, read, wrote};
use crate::declaration::AS_THE_KIND_SAYS;
use crate::forms::{KindArgs, KindNamed, KindSeen};
use crate::note_kinds::{
    KindDefaults, KindRefusal, Retention, SHIPPED_KINDS, Seal, check_kind_registration,
    check_person_registration, kind_defaults, shipped_kind_defaults,
};
use crate::{keys, kinds, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft};
use core_pack_api::Answer;
use serde::{Deserialize, Serialize};

/// The stored row of a registered kind. A field added later is added with a default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindRow {
    pub name: String,
    pub defaults: KindDefaults,
    /// Archived: no new note is written of it; the notes of it stay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
}

fn refusal(why: KindRefusal) -> Refusal {
    by_rule(match why {
        KindRefusal::NameInvalid => "a kind's name is 1 to 128 bytes of lower-case letters, digits and ._/-",
        KindRefusal::NotUnderPack => "a pack registers a kind under its own name (<pack>/<tag>); a shipped kind only as it ships",
        KindRefusal::RetentionDaysMismatch => "days are named exactly with archive_after_days, and are positive",
    })
}

impl Act<'_> {
    fn kind_row(&self, kind: &str) -> Option<KindRow> {
        let (_, row) = registration_for(self.view, kind, &self.cx.place)?;
        row.read_in_form::<KindRow>().ok()
    }

    /// The defaults in force for a kind at `place` (a note's own, or the one a note is about to be written at): the
    /// shipped kind's own or those of the row that stands for that place; then each Setting that somebody set, at that
    /// row where one stands, else at the vault. `None`: the kind is not in force there (`notes.kind_unknown`).
    pub fn kind_in_force(&self, kind: &str, place: &Place) -> Option<KindDefaults> {
        let stands = registration_for(self.view, kind, place)
            .and_then(|(key, row)| Some((key, row.read_in_form::<KindRow>().ok()?)))
            .filter(|(_, row)| !row.archived);
        let registered = stands.as_ref().map(|(_, row)| row.defaults);
        let mut defaults = kind_defaults(kind, registered)?;
        let set = |key: Name| match &stands {
            Some((row_key, _)) => self.core.setting_at_row(&key, &kinds::KIND, row_key, None).ok(),
            None => self.cx.settings.get(&key).cloned(),
        };
        let word = |key: Name| set(key).and_then(|value: Value| value.as_text().filter(|word| *word != AS_THE_KIND_SAYS).map(str::to_owned));
        if let Some(extraction) = word(keys::KIND_EXTRACTION).and_then(|w| of_word(&EXTRACTIONS, &w)) {
            defaults.extraction = extraction;
        }
        if let Some(level) = word(keys::KIND_LEVEL).and_then(|w| of_word(&LEVELS, &w)) {
            defaults.level = level;
        }
        // Days set for a kind: it is archived after them. Unset: the kind's own time stands.
        if let Some(days) = set(keys::KIND_ARCHIVE_AFTER).and_then(|value| value.as_int()).and_then(|days| u32::try_from(days).ok()).filter(|days| *days > 0) {
            defaults.retention = Retention::ArchiveAfterDays;
            defaults.archive_after_days = Some(days);
        }
        if let Some(seal) = word(keys::KIND_SEAL).and_then(|w| of_word(&SEALS, &w)) {
            defaults.seal = seal;
        }
        Some(defaults)
    }
}

/// `notes.kind.register`. A pack's own act registers under the pack's name; a person registers any name, and only
/// a human: an agent cannot bless a kind or change its defaults. The first registration of a home (a project, or a
/// world outside every project) stands there: the same again writes nothing, an archived kind is taken back in,
/// another set of defaults for a kind in force is refused.
pub fn register(act: &Act, args: KindArgs) -> Result<Answer, Refusal> {
    let seal = shipped_kind_defaults(&args.kind).map_or(Seal::Writer, |s| s.seal);
    let defaults = KindDefaults {
        extraction: args.extraction,
        level: args.level,
        retention: args.retention,
        archive_after_days: args.archive_after_days,
        seal,
    };
    match act.core.calling_pack() {
        Some(pack) => check_kind_registration(pack.as_str(), &args.kind, &defaults).map_err(refusal)?,
        None => {
            if act.writer().class != WriterClass::Human {
                return Err(by_rule("a kind is registered by a person or by a pack under its own name"));
            }
            check_person_registration(&args.kind, &defaults).map_err(refusal)?;
        }
    }
    let named = KindNamed { kind: args.kind.clone() };
    let row = KindRow { name: args.name, defaults, archived: false };
    // The kind as it is registered at this act's own home. What a sibling company, the root or another world
    // registered is not in the way, and is not enough: this home gets a row of its own, so that whoever is let in
    // here alone is shown the kind where they write.
    let stands = registration_here(act.view, &args.kind, &act.cx.place);
    let read = stands.as_ref().and_then(|(_, row)| row.read_in_form::<KindRow>().ok());
    match &read {
        // The first registration stands: the same again writes nothing, wherever in its home it is asked.
        Some(stands) if stands.defaults == defaults && !stands.archived => return wrote(&named, Batch::new()),
        _ => {}
    }
    // An act stays where it was judged: a kind that stands at a place around this one is changed from there.
    if stands.as_ref().is_some_and(|(_, row)| !row.place.is_inside(&act.cx.place)) {
        return Err(by_rule("the kind is registered at a place around this one: change it from there"));
    }
    if read.as_ref().is_some_and(|stands| !stands.archived) {
        return Err(by_rule("the kind is registered with other defaults: archive it first, or set its Settings at its row"));
    }
    let (key, place) = match stands {
        Some((key, row)) => (key, row.place),
        None => (new_key(act.view, &args.kind, &act.cx.place), act.cx.place),
    };
    let draft = Draft::in_form(key, kinds::KIND, place, &row).map_err(|_| by_rule("the kind's row does not encode"))?;
    wrote(&named, Batch::new().put(draft))
}

/// `notes.kind.archive`: no new note is written of the kind; its notes stay. A shipped kind has no row to archive.
/// It archives the one registration that stands for the call's place: a sibling company's stays in force there.
pub fn archive(act: &Act, args: KindNamed) -> Result<Answer, Refusal> {
    let unknown = || Refusal::new(words::KIND_UNKNOWN, "no registered kind of that name is shown at this place");
    let (key, row) = registration_for(act.view, &args.kind, &act.cx.place).ok_or_else(unknown)?;
    let stands = row.read_in_form::<KindRow>().map_err(|_| unknown())?;
    if stands.archived {
        return wrote(&args, Batch::new());
    }
    if !row.place.is_inside(&act.cx.place) {
        return Err(unknown());
    }
    let draft = Draft::in_form(key, kinds::KIND, row.place, &KindRow { archived: true, ..stands }).map_err(|_| by_rule("the kind's row does not encode"))?;
    wrote(&args, Batch::new().put(draft))
}

/// `notes.kind.list`: every kind in force at the call's place that the caller is shown, by name.
pub fn list(act: &Act) -> Result<Answer, Refusal> {
    let mut seen: Vec<KindSeen> = SHIPPED_KINDS.iter().map(|(kind, _)| (kind.to_string(), kind.to_string(), true)).collect::<Vec<_>>().into_iter().chain(
        act.view.scan(&kinds::KIND, b"").into_iter().filter(|(_, row)| row.kind == kinds::KIND).filter_map(|(key, _)| name_of_key(&key))
            .collect::<std::collections::BTreeSet<_>>().into_iter().filter_map(|kind| {
                // a kind registered at several homes is listed once, as it stands for the act's place, or not at all
                let stored = act.kind_row(&kind)?;
                (!stored.archived && shipped_kind_defaults(&kind).is_none()).then_some((kind, stored.name, false))
            }),
    ).filter_map(|(kind, name, shipped)| {
        let d = act.kind_in_force(&kind, &act.cx.place)?;
        let key = registration_for(act.view, &kind, &act.cx.place)
            .filter(|(_, row)| row.read_in_form::<KindRow>().is_ok_and(|stored| !stored.archived))
            .map(|(key, _)| key);
        Some(KindSeen {
            kind,
            name,
            shipped,
            extraction: d.extraction,
            level: d.level,
            retention: d.retention,
            archive_after_days: d.archive_after_days,
            seal: d.seal,
            key,
        })
    }).collect();
    seen.sort_by(|a, b| a.kind.cmp(&b.kind));
    read(&seen)
}
