//! The kinds of note: a kind is a row, not an enum arm. Six ship; every other is registered. Its three defaults
//! are the row's, and a Setting at the row replaces each.
// PORTED FROM crates/oneiron/src/note/kinds.rs, kind_contract.rs and overrides.rs (the rules; the side tables are rows).

use super::note::{EXTRACTIONS, LEVELS, of_word};
use super::{Act, by_rule, read, wrote};
use crate::declaration::AS_THE_KIND_SAYS;
use crate::forms::{KindArgs, KindNamed, KindSeen};
use crate::note_kinds::{KindDefaults, KindRefusal, Retention, SHIPPED_KINDS, check_kind_registration, check_person_registration, kind_defaults, shipped_kind_defaults};
use crate::{keys, kinds, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::WriterClass;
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

pub fn kind_key(kind: &str) -> RowKey {
    RowKey::new(kinds::KIND, kind.as_bytes().to_vec())
}

/// The key of a kind registered in a world apart from the one its first registration stands in (another company's
/// place, a builder's own place): the name, a zero byte (never in a kind's name), the world. The first registration
/// keeps the name alone, so a kind registered once is keyed as it always was.
pub fn kind_key_in(kind: &str, world: &core_pack_api::rows::scope::Place) -> RowKey {
    RowKey::new(kinds::KIND, [kind.as_bytes(), &[0], &world.world.to_stored()].concat())
}

/// The kind's name in a key of the kinds table (either form).
fn name_of_key(key: &[u8]) -> Option<String> {
    String::from_utf8(key.split(|b| *b == 0).next()?.to_vec()).ok()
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
        self.kind_stands(kind).and_then(|(_, row)| row.read_in_form::<KindRow>().ok())
    }

    /// The row of a registered kind as this act reads it, with its key: the one registered in the act's own world,
    /// else the first registration, else one registered in another world the caller is shown.
    fn kind_stands(&self, kind: &str) -> Option<(RowKey, core_pack_api::rows::store::Row)> {
        let of_kind = |row: &core_pack_api::rows::store::Row| row.kind == kinds::KIND;
        let at = |key: RowKey| self.view.get(&key).filter(of_kind).map(|row| (key, row));
        at(kind_key_in(kind, &self.cx.place)).or_else(|| at(kind_key(kind))).or_else(|| {
            let prefix = [kind.as_bytes(), &[0]].concat();
            self.view.scan(&kinds::KIND, &prefix).into_iter().find(|(_, row)| of_kind(row)).map(|(key, row)| (RowKey::new(kinds::KIND, key), row))
        })
    }

    /// The defaults in force for a kind: the shipped kind's own or its row's; then each Setting that somebody set,
    /// at the kind's row where one stands, else at the vault. `None`: the kind is not in force (`notes.kind_unknown`).
    pub fn kind_in_force(&self, kind: &str) -> Option<KindDefaults> {
        let stands = self.kind_stands(kind).and_then(|(key, row)| Some((key, row.read_in_form::<KindRow>().ok()?)));
        let registered = stands.as_ref().filter(|(_, row)| !row.archived).map(|(_, row)| row.defaults);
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
        Some(defaults)
    }
}

/// `notes.kind.register`. A pack's own act registers under the pack's name; a person registers any name, and only
/// a human: an agent cannot bless a kind or change its defaults. The first registration stands: the same again
/// writes nothing, an archived kind is taken back in, another set of defaults for a kind in force is refused.
pub fn register(act: &Act, args: KindArgs) -> Result<Answer, Refusal> {
    let defaults = KindDefaults { extraction: args.extraction, level: args.level, retention: args.retention, archive_after_days: args.archive_after_days };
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
    // The kind as it stands for this act: in this world, else its first registration. In ANOTHER world (a second
    // company's place, a builder's own place) it is registered again there, a row of its own: the readers of that
    // world are shown the kind where they write.
    let (own, first) = (kind_key_in(&args.kind, &act.cx.place), kind_key(&args.kind));
    let first_row = act.view.get(&first).filter(|row| row.kind == kinds::KIND);
    let elsewhere = first_row.as_ref().is_some_and(|row| row.place.world != act.cx.place.world);
    let stands = act.view.get(&own).filter(|row| row.kind == kinds::KIND).map(|row| (own.clone(), row))
        .or_else(|| first_row.filter(|_| !elsewhere).map(|row| (first.clone(), row)));
    let read = stands.as_ref().and_then(|(_, row)| row.read_in_form::<KindRow>().ok());
    match &read {
        // The first registration stands: the same again writes nothing, wherever in its world it is asked.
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
        None if elsewhere => (own, act.cx.place),
        None => (first, act.cx.place),
    };
    let draft = Draft::in_form(key, kinds::KIND, place, &row).map_err(|_| by_rule("the kind's row does not encode"))?;
    wrote(&named, Batch::new().put(draft))
}

/// `notes.kind.archive`: no new note is written of the kind; its notes stay. A shipped kind has no row to archive.
pub fn archive(act: &Act, args: KindNamed) -> Result<Answer, Refusal> {
    let unknown = || Refusal::new(words::KIND_UNKNOWN, "no registered kind of that name is shown at this place");
    let (key, row) = act.kind_stands(&args.kind).ok_or_else(unknown)?;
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

/// `notes.kind.list`: every kind in force the caller is shown, by name.
pub fn list(act: &Act) -> Result<Answer, Refusal> {
    let mut seen: Vec<KindSeen> = SHIPPED_KINDS.iter().map(|(kind, _)| (kind.to_string(), kind.to_string(), true)).collect::<Vec<_>>().into_iter().chain(
        act.view.scan(&kinds::KIND, b"").into_iter().filter(|(_, row)| row.kind == kinds::KIND).filter_map(|(key, _)| name_of_key(&key))
            .collect::<std::collections::BTreeSet<_>>().into_iter().filter_map(|kind| {
                // a kind registered in several worlds is listed once, as it stands for this act
                let stored = act.kind_row(&kind)?;
                (!stored.archived && shipped_kind_defaults(&kind).is_none()).then_some((kind, stored.name, false))
            }),
    ).filter_map(|(kind, name, shipped)| {
        let d = act.kind_in_force(&kind)?;
        Some(KindSeen { kind, name, shipped, extraction: d.extraction, level: d.level, retention: d.retention, archive_after_days: d.archive_after_days })
    }).collect();
    seen.sort_by(|a, b| a.kind.cmp(&b.kind));
    read(&seen)
}
