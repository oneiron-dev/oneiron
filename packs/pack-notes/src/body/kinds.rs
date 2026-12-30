//! The kinds of note: a kind is a row, not an enum arm. Six ship; every other is registered. Its three defaults
//! are the row's, and a Setting at the row replaces each.
// PORTED FROM crates/oneiron/src/note/kinds.rs, kind_contract.rs and overrides.rs (the rules; the side tables are rows).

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

impl Act<'_> {
    fn kind_row(&self, kind: &str) -> Option<KindRow> {
        let (_, row) = registration_for(self.view, kind, &self.cx.place)?;
        row.read_in_form::<KindRow>().ok()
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

    /// The defaults in force for a kind at `place` (a note's own, or the one a note is about to be written at): the
    /// shipped kind's own or those of the row that stands for that place; then each Setting that somebody set, at that
    /// row where one stands (for a shipped kind, walking broader rows past the unset sentinel),
    /// else at
    /// the vault. `None`: the kind is not in force there (`notes.kind_unknown`).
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
        let stands = rows.first();
        let registered = stands
            .filter(|(_, row)| !row.archived)
            .map(|(_, row)| row.defaults);
        let Some(mut defaults) = kind_defaults(kind, registered) else {
            return Ok(None);
        };
        if let Some(extraction) = self.kind_setting(shipped, &rows, keys::KIND_EXTRACTION, |v| {
            v.as_text()
                .filter(|w| *w != AS_THE_KIND_SAYS)
                .and_then(|w| of_word(&EXTRACTIONS, w))
        })? {
            defaults.extraction = extraction;
        }
        if let Some(level) = self.kind_setting(shipped, &rows, keys::KIND_LEVEL, |v| {
            v.as_text()
                .filter(|w| *w != AS_THE_KIND_SAYS)
                .and_then(|w| of_word(&LEVELS, w))
        })? {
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
        if let Some(seal) = self.kind_setting(shipped, &rows, keys::KIND_SEAL, |v| {
            v.as_text()
                .filter(|w| *w != AS_THE_KIND_SAYS)
                .and_then(|w| of_word(&SEALS, w))
        })? {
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
    let shipped = SHIPPED_KINDS
        .iter()
        .map(|(kind, _)| (kind.to_string(), kind.to_string(), true));
    // A kind registered at several homes is listed once, as it stands for the act's place.
    let custom = act
        .view
        .scan(&kinds::KIND, b"")
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::KIND)
        .filter_map(|(key, _)| name_of_key(&key))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter(|kind| shipped_kind_defaults(kind).is_none())
        .filter_map(|kind| {
            let stored = act.kind_row(&kind)?;
            (!stored.archived).then_some((kind, stored.name, false))
        });
    let mut seen = Vec::new();
    for (kind, name, shipped) in shipped.chain(custom) {
        let Some(d) = act.read_kind_in_force(&kind, &act.cx.place)? else {
            continue;
        };
        let key = registration_for(act.view, &kind, &act.cx.place)
            .filter(|(_, row)| {
                shipped
                    || row
                        .read_in_form::<KindRow>()
                        .is_ok_and(|stored| !stored.archived)
            })
            .map(|(key, _)| key);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::NotesBody;
    use crate::forms::{CreateArgs, Overrides};
    use crate::note_kinds::{Extraction, Level};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::form;
    use core_pack_api::rows::memory::{
        EntityBody, EntityId, Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, Source,
        WriteContext, entity_draft,
    };
    use core_pack_api::rows::scope::{Axis, Moment, ScopeValue};
    use core_pack_api::rows::store::{BlobHash, ByteRange, KindDecl, Row, Stamp, View};
    use core_pack_api::{
        ActContext, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall, SettingsInForce,
    };
    use std::collections::BTreeMap;

    const PURPOSE: Purpose = Purpose::new("notes.kinds_test");

    fn id(tag: &[u8]) -> Id {
        Id::of(PURPOSE, &[tag])
    }

    #[derive(Default)]
    struct Rows(BTreeMap<RowKey, Row>);

    impl View for Rows {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(key).cloned()
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.0
                .iter()
                .filter(|(k, _)| &k.table == table && k.key.starts_with(prefix))
                .map(|(k, row)| (k.key.clone(), row.clone()))
                .collect()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    #[derive(Default)]
    struct RowSettingsCore {
        settings: BTreeMap<(RowKey, Name), Value>,
        worker: bool,
    }

    impl CoreCalls for RowSettingsCore {
        fn call_verb(&self, verb: &Name, _input: &[u8]) -> InnerCall {
            InnerCall::Refused(by_rule(&format!("no core verb {verb}")))
        }
        fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
            Err(by_rule("no blob staging"))
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            Err(by_rule("no blob reading"))
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(by_rule(&format!("no port {}", call.port)))
        }
        fn memory(&self) -> &dyn MemoryCalls {
            self
        }
        fn setting_at_row(
            &self,
            key: &Name,
            kind: &Name,
            row: &RowKey,
            _person: Option<Id>,
        ) -> Result<Value, Refusal> {
            if kind != &kinds::KIND {
                return Err(by_rule("unexpected kind"));
            }
            if self.worker {
                return Err(Refusal::new(
                    core_pack_api::words::NO_SETTING_AT_ROW,
                    "no row Settings on this reader",
                ));
            }
            if let Some(value) = self.settings.get(&(row.clone(), key.clone())) {
                return Ok(value.clone());
            }
            if key == &keys::KIND_ARCHIVE_AFTER {
                Ok(Value::Absent)
            } else {
                Ok(Value::Text(AS_THE_KIND_SAYS.into()))
            }
        }
    }

    impl MemoryCalls for RowSettingsCore {
        fn writer(&self) -> Option<core_pack_api::rows::memory::Writer> {
            None
        }

        fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
            assert!(self.worker, "kind resolution reads no entity");
            view.get(key)
        }

        fn read_rows(
            &self,
            view: &dyn View,
            table: &Name,
            filter: &Filter,
            limit: usize,
        ) -> Vec<Seen> {
            assert!(self.worker, "kind resolution scans no entities");
            view.scan(table, b"")
                .into_iter()
                .filter(|(_, row)| filter.selects(row))
                .take(if limit == 0 { usize::MAX } else { limit })
                .map(|(key, row)| Seen {
                    key: RowKey::new(table.clone(), key),
                    row,
                })
                .collect()
        }

        fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
            unreachable!()
        }

        fn put_record(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            _: NewRecord,
        ) -> Result<(RecordId, Batch), Refusal> {
            unreachable!()
        }

        fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
            unreachable!()
        }
    }

    fn put_kind_row(
        rows: &mut Rows,
        place: Place,
        kind: &str,
        defaults: KindDefaults,
        archived: bool,
    ) -> RowKey {
        let key = new_key(rows, kind, &place);
        let stamp = Stamp {
            who: id(b"owner"),
            when: Moment(1),
            basis: id(b"act"),
            machine: id(b"machine"),
        };
        let body = form::encode(&KindRow {
            name: kind.into(),
            defaults,
            archived,
        })
        .expect("KindRow encodes");
        rows.0
            .insert(key.clone(), Row::new(kinds::KIND, place, stamp, body));
        key
    }

    #[test]
    fn pack_notes_read_verbs_propagate_no_setting_at_row_instead_of_swallowing() {
        use crate::body::{note, reads};
        use crate::forms::ReviewNextArgs;
        use core_pack_api::words::NO_SETTING_AT_ROW;
        use proofs_host::models::{call_of_a_person, stamp};

        let place = Place::whole_world(id(b"world"));
        let cx = call_of_a_person(place, 10, SettingsInForce::new());
        let mut rows = Rows::default();
        let defaults = shipped_kind_defaults("observation").unwrap();
        put_kind_row(&mut rows, place, "memo", defaults, false);
        let note_id = id(b"note");
        let entity = EntityBody::new(kinds::NOTE, "Depth").with(note::field::KIND, "memo");
        let draft = entity_draft(EntityId(note_id), place, &entity);
        let (key, row) = draft.stamped(&stamp("note"));
        rows.0.insert(key, row);
        let act = Act {
            body: &NotesBody::new(),
            cx: &cx,
            view: &rows,
            core: &RowSettingsCore {
                worker: true,
                ..Default::default()
            },
            kind_cache: Default::default(),
        };

        assert_eq!(list(&act).unwrap_err().word, NO_SETTING_AT_ROW);
        let refusal = act.note_read_by(note_id, cx.actor.id).err().unwrap();
        assert_eq!(refusal.word, NO_SETTING_AT_ROW);
        let refusal = reads::review_next(&act, ReviewNextArgs::default()).unwrap_err();
        assert_eq!(refusal.word, NO_SETTING_AT_ROW);
    }

    /// Legacy on-disk case: a shipped kind row marked `archived: true` in storage still carries its
    /// row Settings through `kind_in_force` and keeps `key: Some(...)` in `notes.kind.list`, while
    /// an archived non-shipped custom kind still resolves to `None` / `notes.kind_unknown` and
    /// stays absent from `notes.kind.list`.
    #[test]
    fn archived_shipped_kind_row_still_keeps_row_settings_while_custom_archived_kind_is_unknown() {
        let world = id(b"world");
        let project = Place {
            project: Axis::One(id(b"project")),
            ..Place::whole_world(world)
        };
        let mut rows = Rows::default();
        let obs_key = put_kind_row(
            &mut rows,
            project,
            "observation",
            shipped_kind_defaults("observation").unwrap(),
            true,
        );
        let conduct_key = put_kind_row(
            &mut rows,
            project,
            "conduct",
            shipped_kind_defaults("conduct").unwrap(),
            true,
        );
        let custom_defaults = KindDefaults {
            extraction: Extraction::AfterSeal,
            level: Level::Vault,
            retention: Retention::Durable,
            archive_after_days: None,
            seal: Seal::Writer,
        };
        let brief_key = put_kind_row(&mut rows, project, "brief", custom_defaults, true);
        let memo_key = put_kind_row(&mut rows, project, "memo", custom_defaults, false);

        let mut core = RowSettingsCore::default();
        core.settings.insert(
            (obs_key.clone(), keys::KIND_SEAL),
            Value::Text("granted".into()),
        );
        core.settings.insert(
            (obs_key.clone(), keys::KIND_LEVEL),
            Value::Text("explicit_only".into()),
        );
        core.settings
            .insert((obs_key.clone(), keys::KIND_ARCHIVE_AFTER), Value::Int(30));
        core.settings.insert(
            (conduct_key.clone(), keys::KIND_SEAL),
            Value::Text("writer".into()),
        );
        core.settings
            .insert((brief_key, keys::KIND_SEAL), Value::Text("granted".into()));

        let body = NotesBody::new();
        let actor = Holder::person(id(b"owner"));
        let cx = ActContext {
            actor,
            for_whom: actor,
            place: project,
            settings: SettingsInForce::new(),
            at: Moment(10),
            act: id(b"this-act"),
            scope: ScopeValue::nothing(actor.id, Moment(10)),
        };
        let act = Act {
            body: &body,
            cx: &cx,
            view: &rows,
            core: &core,
            kind_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
        };

        // Shipped kinds with legacy `archived: true` rows still apply `setting_at_row`.
        let obs = act
            .kind_in_force("observation", &project)
            .expect("shipped observation stays in force");
        assert_eq!(obs.seal, Seal::Granted);
        assert_eq!(obs.level, Level::ExplicitOnly);
        assert_eq!(obs.retention, Retention::ArchiveAfterDays);
        assert_eq!(obs.archive_after_days, Some(30));

        let conduct = act
            .kind_in_force("conduct", &project)
            .expect("shipped conduct stays in force");
        assert_eq!(conduct.seal, Seal::Writer);

        // Archived non-shipped custom kind is `None` and refused `notes.kind_unknown`.
        assert_eq!(act.kind_in_force("brief", &project), None);
        let create_brief = super::super::writes::create(
            &act,
            CreateArgs {
                kind: "brief".into(),
                title: "t".into(),
                text: "body".into(),
                tags: Vec::new(),
                about: Vec::new(),
                overrides: Overrides::default(),
                source: Source::UserStated,
                written_from: Vec::new(),
                origin: None,
            },
        );
        assert_eq!(create_brief.unwrap_err().word, words::KIND_UNKNOWN);

        // Active custom kind stays in force.
        assert_eq!(act.kind_in_force("memo", &project), Some(custom_defaults));

        // `notes.kind.list` keeps `key: Some(...)` and row Settings for archived shipped rows,
        // omits the archived custom kind, and keeps the active custom kind.
        let answer = list(&act).expect("notes.kind.list succeeds");
        let listed: Vec<KindSeen> =
            postcard::from_bytes(&answer.output).expect("KindSeen list decodes");
        let obs_seen = listed
            .iter()
            .find(|k| k.kind == "observation")
            .expect("observation listed");
        assert!(obs_seen.shipped);
        assert_eq!(obs_seen.seal, Seal::Granted);
        assert_eq!(obs_seen.level, Level::ExplicitOnly);
        assert_eq!(obs_seen.retention, Retention::ArchiveAfterDays);
        assert_eq!(obs_seen.archive_after_days, Some(30));
        assert_eq!(obs_seen.key.as_ref(), Some(&obs_key));

        let conduct_seen = listed
            .iter()
            .find(|k| k.kind == "conduct")
            .expect("conduct listed");
        assert!(conduct_seen.shipped);
        assert_eq!(conduct_seen.seal, Seal::Writer);
        assert_eq!(conduct_seen.key.as_ref(), Some(&conduct_key));

        assert!(
            !listed.iter().any(|k| k.kind == "brief"),
            "archived custom kind stays absent from notes.kind.list"
        );
        let memo_seen = listed
            .iter()
            .find(|k| k.kind == "memo")
            .expect("active custom kind listed");
        assert!(!memo_seen.shipped);
        assert_eq!(memo_seen.key.as_ref(), Some(&memo_key));

        // Archiving any shipped kind is refused by rule, whether or not a row exists.
        for kind in ["observation", "conduct", "diary"] {
            let err = archive(&act, KindNamed { kind: kind.into() }).unwrap_err();
            assert_eq!(err.word, words::REFUSED_BY_RULE, "archive {kind}");
        }
    }
}
