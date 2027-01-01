//! Settings override kind defaults at the registration key, independently for each field.

use super::note::{EXTRACTIONS, LEVELS, SEALS, of_word};
use super::project_kind::{
    name_of_key, new_key, registration_for, registration_here, registrations_for,
};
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
use core_pack_api::rows::store::{Batch, Draft, RowKey};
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

fn choice<T: Copy>(value: &Value, choices: &[(&'static str, T)]) -> Option<T> {
    let word = value.as_text().filter(|word| *word != AS_THE_KIND_SAYS)?;
    of_word(choices, word)
}

impl Act<'_> {
    // The scan supplies names only. Registrations are resolved again at the call's place.
    pub(super) fn kind_names(&self) -> impl Iterator<Item = String> {
        let shipped = SHIPPED_KINDS.map(|(name, _)| name.to_owned());
        let custom = self.view.scan(&kinds::KIND, b"")
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::KIND)
            .filter_map(|(key, _)| name_of_key(&key))
            .filter(|name| shipped_kind_defaults(name).is_none())
            .collect::<std::collections::BTreeSet<_>>();
        shipped.into_iter().chain(custom)
    }

    /// Resolves one `notes.kind.*` Setting from the standing registration rows (nearest first for
    /// a shipped kind, walking broader rows past the unset sentinel before falling back to
    /// `self.cx.settings`; only the single standing row for a custom kind).
    fn kind_setting<T>(
        &self,
        shipped: bool,
        rows: &[(RowKey, KindRow)],
        key: Name,
        parse: impl Fn(&Value) -> Option<T>,
    ) -> Result<Option<T>, Refusal> {
        for (row, _) in rows {
            let at = self.core.setting_at_row(&key, &kinds::KIND, row, None);
            match at {
                // A recall worker has no row Settings. Do not mistake that for an unset
                // writer-only level or extraction policy on a registered kind.
                Err(e) if e.word == core_pack_api::words::NO_SETTING_AT_ROW => return Err(e),
                Ok(value) => {
                    if let Some(set) = parse(&value) {
                        return Ok(Some(set));
                    }
                }
                Err(_) => {}
            }
            if !shipped {
                return Ok(None);
            }
        }
        Ok(self.cx.settings.get(&key).and_then(parse))
    }

    /// Writes treat an unavailable kind as unknown. Reads propagate missing row settings.
    pub fn kind_in_force(&self, kind: &str, place: &Place) -> Option<KindDefaults> {
        self.read_kind_in_force(kind, place).ok().flatten()
    }

    pub(super) fn read_kind_in_force(
        &self,
        kind: &str,
        place: &Place,
    ) -> Result<Option<KindDefaults>, Refusal> {
        let cache_key = (kind.to_owned(), place.world, place.project);
        if let Some(&cached) = self.kind_cache.borrow().get(&cache_key) {
            return Ok(cached);
        }
        let resolved = self.resolve_kind_in_force(kind, place)?;
        self.kind_cache.borrow_mut().insert(cache_key, resolved);
        Ok(resolved)
    }

    fn resolve_kind_in_force(
        &self,
        kind: &str,
        place: &Place,
    ) -> Result<Option<KindDefaults>, Refusal> {
        let shipped = shipped_kind_defaults(kind).is_some();
        let rows: Vec<(RowKey, KindRow)> = if shipped {
            registrations_for(self.view, kind, place)
                .into_iter()
                .filter_map(|(key, row)| Some((key, row.read_in_form::<KindRow>().ok()?)))
                .collect()
        } else {
            registration_for(self.view, kind, place)
                .and_then(|(key, row)| Some((key, row.read_in_form::<KindRow>().ok()?)))
                .into_iter()
                .collect()
        };
        let registered = rows.first()
            .filter(|(_, row)| !row.archived)
            .map(|(_, row)| row.defaults);
        let Some(mut defaults) = kind_defaults(kind, registered) else {
            return Ok(None);
        };
        if let Some(extraction) = self.kind_setting(shipped, &rows, keys::KIND_EXTRACTION, |v| choice(v, &EXTRACTIONS))? {
            defaults.extraction = extraction;
        }
        if let Some(level) = self.kind_setting(shipped, &rows, keys::KIND_LEVEL, |v| choice(v, &LEVELS))? {
            defaults.level = level;
        }
        // Days set for a kind: it is archived after them. Unset: the kind's own time stands.
        if let Some(days) = self.kind_setting(shipped, &rows, keys::KIND_ARCHIVE_AFTER, |v| {
            v.as_int()
                .and_then(|days| u32::try_from(days).ok())
                .filter(|days| *days > 0)
        })? {
            defaults.retention = Retention::ArchiveAfterDays;
            defaults.archive_after_days = Some(days);
        }
        if let Some(seal) = self.kind_setting(shipped, &rows, keys::KIND_SEAL, |v| choice(v, &SEALS))? {
            defaults.seal = seal;
        }
        Ok(Some(defaults))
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

/// `notes.kind.archive`: no new note is written of the kind; its notes stay.
/// A shipped kind cannot be archived.
/// It archives the one registration that stands for the call's place: a sibling company's stays in force there.
pub fn archive(act: &Act, args: KindNamed) -> Result<Answer, Refusal> {
    if shipped_kind_defaults(&args.kind).is_some() {
        return Err(by_rule("a shipped kind cannot be archived"));
    }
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
    let mut seen = Vec::new();
    for kind in act.kind_names() {
        let Some(d) = act.read_kind_in_force(&kind, &act.cx.place)? else {
            continue;
        };
        let shipped = shipped_kind_defaults(&kind).is_some();
        let row = registration_for(act.view, &kind, &act.cx.place);
        let name = if shipped {
            kind.clone()
        } else {
            let Some(stored) = row.as_ref().and_then(|(_, row)| row.read_in_form::<KindRow>().ok()) else {
                continue;
            };
            stored.name
        };
        let key = row.map(|(key, _)| key);
        seen.push(KindSeen {
            kind,
            name,
            shipped,
            extraction: d.extraction,
            level: d.level,
            retention: d.retention,
            archive_after_days: d.archive_after_days,
            seal: d.seal,
            key,
        });
    }
    seen.sort_by(|a, b| a.kind.cmp(&b.kind));
    read(&seen)
}
