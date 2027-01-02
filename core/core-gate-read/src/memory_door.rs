//! The door to Memory a pack's body is handed for ONE act (`core_pack_api::CoreCalls::memory`).
//!
//! Every move that writes (a record, an archive, an Entity with a document, a Claim, a row of a plain table) is
//! Memory's own (`core_memory::put_record`, `archive`, `put_entity_with_claims`, `state_claim_from_shown`,
//! `put_table_row`), called over the view the Gate made for the act: whether a row is "shown" is asked of that view, with every reader it was narrowed for,
//! and NEVER of the view the body hands in. A plain row's mark and lineage are read through the act's whole shown
//! view (`core_memory::SideRows`), of which the body is answered one word and no byte. The kind of each move is the
//! register's declaration of that name, and it must be the calling pack's own.
//! The WRITER of every move is the act's proved actor (`NarrowedView::written_by`; persona's need W1): its id
//! always, and its class wherever the body wrote "a human" for an act no human of the vault made. So an agent's
//! call of a pack's verb writes as an agent and accepts no claim held for a person. A class a body wrote that is
//! NOT "a human" stands: a person's act may land a model's output as an agent's, or fetched content as outside's.
//! It can NOT reach: a row the act's view does not give, a kind of another pack, a table of Memory's by a draft.
//! The branches a vault keeps of a text a pack ships are read and written in [`shipped`].

mod shipped;

use crate::view::{BodyOf, HeldFor, NarrowedView};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_memory::read::{Filter, Found, HitRead, HowFar, Seen, read_back, row_of_hit};
use core_memory::{SideRows, narrowed, words};
use core_rows::document::{DocumentId, DocumentRead, TextChange, Version};
use core_rows::layout::{CutWritten, DocumentCut, DocumentEdits};
use core_rows::memory::{
    ByClocks, ClaimId, EntityId, Hit, LayoutOn, MemoryCalls, NewClaim, NewEdge, NewEntity,
    NewRecord, Query, RecordId, Source, SourcesOf, SourcesSeen, WordCorpusStats, WriteContext,
    Writer, WriterClass,
};
use core_rows::scope::Place;
use core_rows::shipped::{ShippedBranch, ShippedRef, ShippedText};
use core_rows::store::{Batch, Draft, KindDecl, ReaderRule, Row, RowKey, View};
use core_rows::time::ReadKind;

/// Memory's moves for the body of one act, over the view the Gate made for it, with what the Gate read of the act
/// to judge an import admission ([`ImportFacts`]; none: every imported claim is held, as by default).
pub struct ActMemory<'a>(&'a NarrowedView, Option<ImportFacts>);

/// What the door is handed of the act to judge the Owner's import admission (need CAL-N1): the machine the act
/// runs on, and the vault's Owners who are in, as the fold this act was judged on reads them; and (need DOCED-KIND)
/// the power the act was judged on, for a kind's `writer_admission`.
pub struct ImportFacts {
    pub machine: core_base::fingerprint::Id,
    pub owners: Vec<core_base::fingerprint::Id>,
    pub judged: Name,
    /// Another body called this act while it ran, with words of its own choosing.
    pub by_a_body: bool,
    /// The act's actor holds `pack.power.accept_upgrade` (`core_pack::verbs::ACCEPT_UPGRADE_POWER`) now: the Grant power
    /// that decides the texts a pack keeps for the Owners. Every Owner holds it; so does anyone an Owner gave it to.
    pub decides_owners_texts: bool,
}

impl NarrowedView {
    /// The door to Memory for the body this view was made for; it admits no import.
    pub fn memory(&self) -> ActMemory<'_> {
        ActMemory(self, None)
    }

    /// [`Self::memory`] with what an import admission is judged on.
    pub fn memory_admitting(&self, facts: ImportFacts) -> ActMemory<'_> {
        ActMemory(self, Some(facts))
    }
}

impl ActMemory<'_> {
    /// Need C-7: Memory's supersede of a claim of the calling pack's own claim kind (`CoreCalls::supersede_own_claim`),
    /// over the act's own view and the act's proved writer.
    pub fn supersede_own_claim(
        &self,
        kind: &KindDecl,
        cx: &WriteContext,
        old: &RowKey,
        new: NewClaim,
    ) -> Result<(ClaimId, Batch), Refusal> {
        self.kept(
            core_memory::supersede_claim_shown_holding_outside(
                self.0,
                &|key| self.shown(key),
                self.own_kind(kind)?,
                &self.proved(cx),
                old,
                new,
                self.hold_outside_claims(),
            ),
            |(_, batch)| batch,
        )
    }
    /// Need TASK-DEL: [`MemoryCalls::delete_own_kind`] of an entity whose kind names its parent in `field` (the calling
    /// pack's `Declaration::parent_fields`), with the caller's pick for its children. It can NOT reach more than
    /// `delete_own_kind` can: every row a cascade takes and every child a promote writes again is judged as that row.
    pub fn delete_own_kind_picked(
        &self,
        cx: &WriteContext,
        key: &RowKey,
        field: &str,
        pick: Option<core_memory::ChildPick>,
    ) -> Result<Batch, Refusal> {
        if self.shown(key) {
            self.owner_text_row_writable(key)?;
        }
        let deleted = core_memory::delete_of_own_kind_with_children(
            SideRows(&self.0.whole()),
            &|key| self.shown(key),
            &|kind| self.own_kind_named(kind),
            &self.0.tables().kinds,
            &self.proved(cx),
            key,
            field,
            pick,
        )
        .and_then(|batch| {
            self.owner_text_batch_writable(&batch)?;
            Ok(batch)
        });
        self.kept(deleted, |batch| batch)
    }
    /// Need TASK-ABOUT-READ: an erase-only bind of an entity or a Record of the calling pack's own kind to rows the
    /// act's readers are shown (`core_memory::bind_goes_with`). It can NOT narrow or widen a reader, nor name a row
    /// the act's view does not give.
    pub fn bind_goes_with(&self, entity: &RowKey, rows: &[RowKey]) -> Result<Batch, Refusal> {
        let bound = core_memory::bind_goes_with(
            SideRows(&self.0.whole()),
            &|key| self.shown(key),
            &|kind| self.own_kind_named(kind),
            entity,
            rows,
        );
        self.kept(bound, |batch| batch)
    }
    /// The view the Gate made for the act: for the Gate's own reads on the body's behalf, never handed to the body
    /// under another type than the one it already holds.
    pub fn act_view(&self) -> &NarrowedView {
        self.0
    }

    /// The register's declaration of the kind a body names, when the calling pack declared it. The kind the body
    /// hands in is read for its name alone: a declaration of the body's own making changes no rule.
    fn own_kind(&self, handed: &KindDecl) -> Result<&KindDecl, Refusal> {
        let pack = match self.0.body() {
            BodyOf::Pack(pack) => pack,
            BodyOf::Core => {
                return Err(Refusal::new(
                    words::WRONG_SHAPE,
                    "this door is a pack's body's",
                ));
            }
        };
        let kinds = &self.0.tables().kinds;
        kinds
            .get(&handed.name)
            .filter(|_| kinds.owner_of(&handed.name) == Some(pack))
            .ok_or_else(|| {
                Refusal::new(
                    words::WRONG_SHAPE,
                    format!(
                        "the kind {} is not a kind the pack {pack} declares",
                        handed.name
                    ),
                )
            })
    }

    /// The kinds a move that reads its sources from the body's batch (`put_table_row_in_batch` and its kin) takes a
    /// source of: a kind the calling pack declared, never one read by its subject and the Owner (a source's reading
    /// carries no subject, so a row written from it would be read more widely); and need G45, a text operation, so a
    /// row cites the revision this act's edit, fork or import just wrote in the same batch. Such an operation is of an
    /// entity whose document this door lets the act write ([`Self::ops_writable`]), and the commit takes it only as
    /// Memory's move made it in this act (`MadeByMemory::only_by_a_move`), with the handed batch whole.
    fn source_kind_in_batch(&self, name: &Name) -> bool {
        let kinds = &self.0.tables().kinds;
        (self.own_kind_named(name)
            && kinds
                .get(name)
                .is_some_and(|kind| kind.readers != ReaderRule::SubjectAndOwner))
            || *name == core_memory::text_ops::KIND_DOCUMENT_OP
    }

    /// Need DOCED-KIND: [`Self::own_kind`], or a kind of ANOTHER pack whose `writer_admission` admits the power this
    /// act was judged on (`KindDecl::admits_writer`), for the moves that write a text document or a record. A door
    /// made with no facts of its act admits no other pack's kind.
    fn writable_kind(&self, handed: &KindDecl) -> Result<&KindDecl, Refusal> {
        let (BodyOf::Pack(pack), Some(facts)) = (self.0.body(), &self.1) else {
            return self.own_kind(handed);
        };
        match self.0.tables().kinds.get(&handed.name) {
            Some(kind) if kind.admits_writer(pack, &facts.judged) => Ok(kind),
            _ => self.own_kind(handed),
        }
    }

    /// Need G45 (the third run, reading 2's LOW): every text operation `batch` puts, which a move reading its sources
    /// from the batch may take as a source ([`Self::source_kind_in_batch`]), is one of an entity whose document this
    /// door lets the act write: the entity's kind, as the batch puts it or as it stands, is the calling pack's own or
    /// admits the act ([`Self::writable_kind`]). The door asks it itself and does not rest on the commit's rule alone.
    fn ops_writable(&self, batch: &Batch) -> Result<(), Refusal> {
        let kinds = &self.0.tables().kinds;
        let kind_of = |entity: EntityId| {
            let key = core_memory::entity_key(entity);
            let put = batch.wants.iter().rev().find_map(|want| match want {
                core_rows::store::Want::Put(d) if d.key == key => Some(d.kind.clone()),
                _ => None,
            });
            put.or_else(|| self.0.whole().get(&key).map(|row| row.kind))
        };
        let writable = |draft: &Draft| {
            core_memory::text_ops::op_of_key(&draft.key).is_none_or(|(entity, _)| {
                kind_of(entity)
                    .and_then(|name| kinds.get(&name))
                    .is_some_and(|kind| self.writable_kind(kind).is_ok())
            })
        };
        if batch
            .wants
            .iter()
            .all(|want| !matches!(want, core_rows::store::Want::Put(d) if !writable(d)))
        {
            return Ok(());
        }
        Err(Refusal::new(
            words::SOURCE_NOT_SHOWN,
            "a text operation of the batch is of a document this act does not write",
        ))
    }

    /// True when the calling pack declared the kind of this name.
    fn own_kind_named(&self, kind: &Name) -> bool {
        matches!(self.0.body(), BodyOf::Pack(pack) if self.0.tables().kinds.owner_of(kind) == Some(pack))
    }

    /// Need CAL-N1 (the Owner's ruling of 2 Dec 2026 on a connected calendar): true when the Owner, in his own act,
    /// set the calling pack's import Setting `<pack>.import.settles` (declared by that pack exactly as
    /// `core_decls::setting::import_settles_key` declares it) to `true` at the row `source`, a row the act's view
    /// gives, the slot stands settled, and that value is in force there on this machine.
    /// It can NOT admit by a declared default, by a key declared in any other shape or by another pack, by a value
    /// set under a Grant or by anyone but an Owner, by a pack's own write (a `setting.*` row is the core's alone), by
    /// a value written inside an act a body carries (the core's Setting verbs refuse a body's call at such a key, so
    /// a value there was written by its stamp's actor directly), by a slot that waits or conflicts, or for a row the
    /// act is not shown.
    fn import_admitted(&self, source: &RowKey) -> bool {
        let (BodyOf::Pack(pack), Some(facts)) = (self.0.body(), &self.1) else {
            return false;
        };
        let Ok(key) = Name::parse(&format!("{pack}.{}", core_decls::setting::IMPORT_SETTLES))
        else {
            return false;
        };
        let keys = &self.0.tables().keys;
        let declared_as_admission = keys.owner_of(&key) == Some(pack)
            && keys
                .require(&key)
                .is_ok_and(core_decls::setting::is_import_settles_key);
        let Some(row) = self.0.get(source).filter(|_| declared_as_admission) else {
            return false;
        };
        let Ok((_, slot)) =
            core_setting::slot_at_row(keys, &key, &row.kind, source, Some(&row), None, None)
        else {
            return false;
        };
        let set_by_an_owner = self
            .0
            .whole()
            .get(&core_setting::value_row_key(&key, &slot))
            .is_some_and(|set| {
                let read = set.read::<core_setting::ValueRow>();
                facts.owners.contains(&set.stamp.who)
                    && read.is_some_and(|v| {
                        v.key == key
                            && v.place == slot
                            && v.value
                                == core_setting::RowValue::Set(core_setting::Value::Bool(true))
                            && v.standing == core_decls::setting::SlotStanding::Settled
                    })
            });
        set_by_an_owner
            && crate::judge::setting_at_row(
                self.0,
                facts.machine,
                pack,
                &key,
                &row.kind,
                source,
                None,
                &|_, _| Ok(()),
            ) == Ok(core_setting::Value::Bool(true))
    }

    /// Whether `memory.hold_outside_claims` is on at the vault: false by default (absent key in minimal tables),
    /// fail-closed true when declared and unreadable.
    fn hold_outside_claims(&self) -> bool {
        let keys = &self.0.tables().keys;
        if keys.get(&core_memory::KEY_HOLD_OUTSIDE_CLAIMS).is_none() {
            return false;
        }
        match core_setting::value_in_force(
            &self.0.whole(),
            keys,
            &core_memory::KEY_HOLD_OUTSIDE_CLAIMS,
            &core_setting::ReadAt::vault(),
        ) {
            Ok(in_force) => in_force.value.as_bool().unwrap_or(true),
            Err(_) => true,
        }
    }

    /// The erase's word at a key an erase closed is told only for a row of the calling pack's own kind that every
    /// reader of the act could have been shown (`view::erase_word_seen`); else the one word.
    fn erase_word_seen(&self, kind: Option<&Name>, place: &core_rows::scope::Place) -> bool {
        matches!(self.0.body(), BodyOf::Pack(pack) if kind.is_some_and(|kind| self.own_kind_named(kind)) && self.0.erase_word_seen(pack, kind, place))
    }

    /// True when the act's own view gives the row at `key`. Asking serves the row: it counts among what the act
    /// was shown.
    fn shown(&self, key: &RowKey) -> bool {
        self.0.get(key).is_some()
    }

    /// The ARCHIVED row at `key` of the calling pack's own kind that EVERY reader of the act
    /// would be given but for its archive, each with that reader's own value
    /// (`core_memory::read::read_row_ignoring_archive`, with `HeldFor::Caller` and
    /// `HeldFor::OwnJob` as for live rows), read from the whole view: the
    /// act's view gives no archived row (needs ENTRES-N5, LENS-N5).
    fn archived_of_own_kind(
        &self,
        key: &RowKey,
    ) -> Option<(Row, Vec<core_rows::scope::ScopeValue>)> {
        let whole = &self.0.whole();
        let row = whole.get(key)?;
        let own_archived = core_memory::is_archived(whole, key)
            && self.own_kind_named(&row.kind)
            && self.0.run_sight_admits_archived(key, &row);
        if !own_archived {
            return None;
        }
        let values = self.0.values_for_row(key, &row);
        let given = !values.is_empty()
            && values.iter().enumerate().all(|(at, scope)| {
                let row = match self.0.own_kind_held_for(at) {
                    HeldFor::Caller => core_memory::read::read_row_ignoring_archive_for_its_caller(
                        whole, scope, &values[0], key,
                    ),
                    HeldFor::OwnJob => {
                        core_memory::read::read_row_ignoring_archive_acting_for_its_holder(
                            whole, scope, key,
                        )
                    }
                    HeldFor::Itself => {
                        core_memory::read::read_row_ignoring_archive(whole, scope, key)
                    }
                };
                row.is_some()
            });
        given.then(|| self.0.record_given(key, &row));
        given.then_some((row, values))
    }

    /// What a move of Memory's answered, kept by the act's view before the body is handed it
    /// (`view::MadeByMemory`): the commit check takes the move's own expectations and its claim and edge rows
    /// from there, never from the body's word. Every move of this door that answers with a batch passes through it.
    fn kept<T>(
        &self,
        answered: Result<T, Refusal>,
        batch: impl Fn(&T) -> &Batch,
    ) -> Result<T, Refusal> {
        if let Ok(answer) = &answered {
            self.0.keep_made(batch(answer));
        }
        answered
    }

    /// [`Self::kept`], and need DOCED-KIND: where `kind` is ANOTHER pack's (admitted by [`Self::writable_kind`]), the
    /// move's batch is kept as admitted too (`view::MadeByMemory::admitted`): the commit takes a step naming that
    /// pack's row only as a step of such a move, held whole.
    fn kept_for<T>(
        &self,
        kind: &Name,
        answered: Result<T, Refusal>,
        batch: impl Fn(&T) -> &Batch,
    ) -> Result<T, Refusal> {
        if let Ok(answer) = &answered {
            if !self.own_kind_named(kind) {
                self.0.keep_admitted(batch(answer));
            }
        }
        self.kept(answered, batch)
    }

    /// [`Self::kept`], for `put_entity`, which puts an entity (or writes it again) at the key Memory makes from its kind
    /// and an origin: kept as admitted too (`view::MadeByMemory::admitted`). A row of another kind put by hand at such a
    /// key is replaced by the move of the kind the key was made from, and by nothing else: no other kind's move makes
    /// that key. A record needs no such keep: Memory puts one only where nothing stands. An edit is not kept so: it
    /// names an entity, it keys none.
    fn kept_keyed<T>(
        &self,
        answered: Result<T, Refusal>,
        batch: impl Fn(&T) -> &Batch,
    ) -> Result<T, Refusal> {
        if let Ok(answer) = &answered {
            self.0.keep_admitted(batch(answer));
        }
        self.kept(answered, batch)
    }

    /// The context a move of Memory's is called with: the moment the body names, and the writer by ONE rule. The door
    /// writes the proved actor's id always. A body may say that what it writes is an agent's, the outside's or
    /// generated (it claims no person), and it may never say `Human` for an act no human made: there the proved
    /// class is written. A body that writes `Human` in a person's own act keeps `Human`.
    /// A view made for no act (a bench of this crate's own tests) has no proved writer: the context passes as handed.
    // CHOICE[writer-class]: built as the lead ruled (option A); option B, the proved class always whatever the body wrote, is in NOTES.md under "Not built as designed" (fo-gate4-1).
    fn proved(&self, cx: &WriteContext) -> WriteContext {
        let Some(proved) = self.0.writer() else {
            return *cx;
        };
        let claims_a_person =
            cx.writer.class == WriterClass::Human && proved.class != WriterClass::Human;
        WriteContext {
            writer: Writer {
                id: proved.id,
                class: if claims_a_person {
                    proved.class
                } else {
                    cx.writer.class
                },
            },
            at: cx.at,
        }
    }

    /// The act's view gives every edit of a document or none, so through it a document its readers are not shown
    /// reads as empty: a body replaces a document whole, and must not write over one it is not shown.
    fn document_shown(&self, kind: &KindDecl, new: &NewEntity) -> Result<(), Refusal> {
        if new.document.is_none() {
            return Ok(());
        }
        let entity = core_memory::entity_id(&kind.name, &new.origin);
        let (rows, whole) = self.0.document_rows_and_count(entity);
        if whole == rows.len() {
            return Ok(());
        }
        Err(Refusal::new(
            words::NOT_SHOWN,
            "the document has an edit this reader is not shown, and a body replaces a document whole",
        ))
    }

    fn plain_head(&self, entity: EntityId) -> Option<core_memory::index::DocumentHeadSummary> {
        use core_memory::index::{DocumentHeadSummary, TABLE_DOC_HEAD, doc_head_key};
        let key = core_memory::entity_key(entity);
        if !self.shown(&key) {
            return None;
        }
        let stored = self.0.whole().get(&doc_head_key(entity))?;
        let head = stored.read::<DocumentHeadSummary>()?;
        if stored.kind != TABLE_DOC_HEAD
            || !head.uniform_plain
            || head.of.row != key
            || head.version.is_none()
        {
            return None;
        }
        let (row, body) = narrowed::read_entity_seen(self.0, entity)?;
        (head.of.place == row.place
            && stored.place == row.place
            && head.of.level == body.level
            && head.of.written == row.stamp.when
            && self.0.document_head_admitted(entity, &head))
        .then_some(head)
    }

    /// Need G37: [`Self::document_given`], returning the `memory.document` rows scanned during the check when the
    /// judgement ran here rather than hitting the per-act cache (`None`: withheld; `Some(None)`: given from cache;
    /// `Some(Some(rows))`: given and already scanned through `self.0`).
    fn document_given_rows(&self, entity: EntityId) -> Option<Option<Vec<(Vec<u8>, Row)>>> {
        let mut scanned = None;
        let given = self.0.document_given_once(entity, || {
            if !self.shown(&core_memory::entity_key(entity)) {
                return false;
            }
            let (rows, whole) = self.0.document_rows_and_count(entity);
            // A caller that holds the document by its binding alone is given the rows of its own cuts, and those whole.
            let given = if self.0.own_definition_restricts_document(entity) {
                self.0.own_definition_gives_all(entity, &rows)
            } else {
                whole == rows.len()
            };
            scanned = Some(rows);
            given
        });
        given.then_some(scanned)
    }

    /// Need G37: true only if the entity and EVERY row of its document are given; of a document the caller holds by its
    /// binding alone, every row of the cuts it is bound at, which are then all a read below finds.
    fn document_given(&self, entity: EntityId) -> bool {
        self.document_given_rows(entity).is_some()
    }

    /// Need G37: [`Self::document_given`] for a write, with the one word; and every source the write names is a row
    /// the act's view gives (one not given and one not there answer the same).
    fn document_writable(&self, entity: EntityId, written_from: &[RowKey]) -> Result<(), Refusal> {
        if !self.0.own_definition_restricts_document(entity)
            && self.document_given(entity)
            && written_from.iter().all(|key| self.shown(key))
        {
            return Ok(());
        }
        Err(Refusal::new(
            words::NOT_SHOWN,
            "no document this reader is given whole, or a source this reader is not shown",
        ))
    }
}

/// Archiving uses the act's view for the row and its marks. A row with `readers` can still have
/// an index list and a vector in the store, though neither is given even to its readers. Only
/// removal of this admitted row needs their actual versions, not an expectation of absence.
struct ArchiveView<'a> {
    act: &'a NarrowedView,
    restricted: &'a RowKey,
}

impl View for ArchiveView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        use core_memory::index::{TABLE_ROW, TABLE_VECTOR, encode_row_key, entry_of};
        self.act.get(key).or_else(|| {
            if (key.table != TABLE_ROW && key.table != TABLE_VECTOR)
                || key.key != encode_row_key(self.restricted)
            {
                return None;
            }
            let entry = self.act.base_ref().get(key)?;
            (entry_of(key, &entry)?.row == *self.restricted).then_some(entry)
        })
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.act.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.act.seq()
    }
}

impl MemoryCalls for ActMemory<'_> {
    fn put_record(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        self.kept_for(
            &kind.name,
            core_memory::put_record(self.0, kind, &self.proved(cx), new),
            |(_, batch)| batch,
        )
    }
    fn archive(
        &self,
        _handed: &dyn View,
        cx: &WriteContext,
        key: &RowKey,
    ) -> Result<Batch, Refusal> {
        let shown = self.0.get(key);
        if shown.is_some() {
            self.owner_text_row_writable(key)?;
        }
        let cx = self.proved(cx);
        let result = if shown.is_some_and(|row| row.readers.is_some()) {
            let view = ArchiveView { act: self.0, restricted: key };
            core_memory::archive(&view, &cx, key)
        } else {
            core_memory::archive(self.0, &cx, key)
        };
        self.kept(result, |batch| batch)
    }
    fn put_entity(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewEntity,
    ) -> Result<(EntityId, Batch), Refusal> {
        self.put_entity_with_claims(_handed, kind, cx, new, Vec::new())
            .map(|(id, _, batch)| (id, batch))
    }
    /// At an entity's key an erase closed: the erase's word only where [`Self::erase_word_seen`] holds, else the one word.
    fn put_entity_with_claims(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewEntity,
        claims: Vec<(&KindDecl, NewClaim)>,
    ) -> Result<(EntityId, Vec<ClaimId>, Batch), Refusal> {
        let kind = self.own_kind(kind)?;
        self.puts_no_base(&kind.name)?;
        self.document_shown(kind, &new)?;
        let claims = claims
            .into_iter()
            .map(|(kind, claim)| Ok((self.own_kind(kind)?, claim)))
            .collect::<Result<Vec<_>, Refusal>>()?;
        // A source in the pack's own plain table is taken as `put_table_row_in_batch` takes one that stands (need
        // SI-ENTITY-FROM-OWN-ROW), never of a kind read by its subject and the Owner.
        let kinds = &self.0.tables().kinds;
        let own = |name: &Name| {
            self.own_kind_named(name)
                && kinds
                    .get(name)
                    .is_some_and(|kind| kind.readers != ReaderRule::SubjectAndOwner)
        };
        let sees_reading =
            |place: &core_rows::scope::Place, at, band| self.0.sees_reading(place, at, band);
        let hold_outside = self.hold_outside_claims();
        self.kept_keyed(
            core_memory::put_entity_with_claims_from_own_rows_holding_outside(
                self.0,
                SideRows(&self.0.whole()),
                &|key| self.shown(key),
                &|kind, place| self.erase_word_seen(kind, place),
                &sees_reading,
                &own,
                &|key| self.import_admitted(key),
                hold_outside,
                kind,
                &self.proved(cx),
                new,
                claims,
            ),
            |(_, _, batch)| batch,
        )
    }
    fn state_claim(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewClaim,
    ) -> Result<(ClaimId, Batch), Refusal> {
        let hold_outside = self.hold_outside_claims();
        self.kept(
            core_memory::state_claim_from_shown_for_holding_outside(
                self.0,
                SideRows(&self.0.whole()),
                &|key| self.shown(key),
                &|kind, place| self.erase_word_seen(kind, place),
                &|key| self.import_admitted(key),
                hold_outside,
                self.own_kind(kind)?,
                &self.proved(cx),
                new,
            ),
            |(_, batch)| batch,
        )
    }
    /// Need CHAN-R3: over the act's own view, read as `state_claim` reads it; a record the act's reader is not shown
    /// answers the one word.
    fn state_claim_about_record(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        record: &RowKey,
        new: NewClaim,
    ) -> Result<(ClaimId, Batch), Refusal> {
        let hold_outside = self.hold_outside_claims();
        self.kept(
            core_memory::state_claim_about_record_holding_outside(
                self.0,
                SideRows(&self.0.whole()),
                &|key| self.shown(key),
                &|kind, place| self.erase_word_seen(kind, place),
                &|key| self.import_admitted(key),
                hold_outside,
                self.own_kind(kind)?,
                &self.proved(cx),
                record,
                new,
            ),
            |(_, batch)| batch,
        )
    }
    /// At a key an erase closed: the erase's word only for a row of the pack's own kind that every reader of the act
    /// could have been shown ([`Self::erase_word_seen`]), else the one word.
    fn put_table_row(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        row: Draft,
        written_from: &[RowKey],
    ) -> Result<Batch, Refusal> {
        self.kept(
            core_memory::put_table_row_for(
                self.0,
                SideRows(&self.0.whole()),
                &|key| self.shown(key),
                &|kind, place| self.erase_word_seen(kind, place),
                self.own_kind(kind)?,
                &self.proved(cx),
                row,
                written_from,
            ),
            |batch| batch,
        )
    }
    /// Over the act's own view. A source the batch puts, and one in a plain table, is taken only of a kind the calling
    /// pack declared, and never of a kind read by its subject and the Owner: a source's reading carries no subject,
    /// so the row written from it would be read more widely than its source. The handed batch is kept beside the
    /// answer: the commit takes the act's batch only where it holds the handed one as the move read it, and reads
    /// every source the batch puts at the moment the Gate stamps (`core_memory::sources_read_as_the_batch_writes`).
    fn put_table_row_in_batch(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        row: Draft,
        written_from: &[RowKey],
        batch: &Batch,
    ) -> Result<Batch, Refusal> {
        self.ops_writable(batch)?;
        let own = |name: &Name| self.source_kind_in_batch(name);
        // An older reading of a source written again in place since is handed only to readers shown it as written.
        let sees_reading =
            |place: &core_rows::scope::Place, at, band| self.0.sees_reading(place, at, band);
        let answered = core_memory::put_table_row_in_batch_judged(
            self.0,
            SideRows(&self.0.whole()),
            &|key| self.shown(key),
            &|_| true,
            &|kind, place| self.erase_word_seen(kind, place),
            &sees_reading,
            &own,
            self.own_kind(kind)?,
            &self.proved(cx),
            row,
            written_from,
            batch,
        );
        if answered.is_ok() {
            self.0.keep_handed(batch);
        }
        self.kept(answered, |batch| batch)
    }
    /// Over the act's own view, with the sources read as [`Self::put_table_row_in_batch`] reads them; the handed batch
    /// is kept beside the answer the same way.
    fn put_record_in_batch(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewRecord,
        batch: &Batch,
    ) -> Result<(RecordId, Batch), Refusal> {
        self.ops_writable(batch)?;
        let own = |name: &Name| self.source_kind_in_batch(name);
        let sees_reading =
            |place: &core_rows::scope::Place, at, band| self.0.sees_reading(place, at, band);
        let answered = core_memory::put_record_in_batch(
            self.0,
            SideRows(&self.0.whole()),
            &|key| self.shown(key),
            &sees_reading,
            &own,
            self.own_kind(kind)?,
            &self.proved(cx),
            new,
            batch,
        );
        if answered.is_ok() {
            self.0.keep_handed(batch);
        }
        self.kept(answered, |(_, batch)| batch)
    }
    /// Over the act's own view, with the sources read as [`Self::put_table_row_in_batch`] reads them; the handed batch
    /// is kept beside the answer the same way, and the entity as [`Self::put_entity`] keeps one.
    fn put_entity_in_batch(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewEntity,
        batch: &Batch,
    ) -> Result<(EntityId, Batch), Refusal> {
        let kind = self.own_kind(kind)?;
        self.puts_no_base(&kind.name)?;
        self.document_shown(kind, &new)?;
        self.ops_writable(batch)?;
        let answered = core_memory::put_entity_in_batch(
            self.0,
            SideRows(&self.0.whole()),
            &|key| self.shown(key),
            &|kind, place| self.erase_word_seen(kind, place),
            &|place, at, band| self.0.sees_reading(place, at, band),
            &|name| self.source_kind_in_batch(name),
            kind,
            &self.proved(cx),
            new,
            batch,
        );
        if answered.is_ok() {
            self.0.keep_handed(batch);
        }
        self.kept_keyed(answered, |(_, batch)| batch)
    }
    /// Need SI-EDGE: over the act's own view, the ends read as [`Self::put_table_row_in_batch`] reads a source; the
    /// handed batch is kept beside the answer the same way.
    fn put_edge_in_batch(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewEdge,
        batch: &Batch,
    ) -> Result<Batch, Refusal> {
        self.ops_writable(batch)?;
        let own = |name: &Name| self.source_kind_in_batch(name);
        let sees_reading =
            |place: &core_rows::scope::Place, at, band| self.0.sees_reading(place, at, band);
        let answered = core_memory::put_edge_in_batch(
            self.0,
            SideRows(&self.0.whole()),
            &|key| self.shown(key),
            &sees_reading,
            &own,
            self.own_kind(kind)?,
            &self.proved(cx),
            new,
            batch,
        );
        if answered.is_ok() {
            self.0.keep_handed(batch);
        }
        self.kept(answered, |batch| batch)
    }
    /// Over the whole view, for a row of the calling pack's kinds that the act's own view gives, whoever wrote it.
    fn delete_own_kind(
        &self,
        _handed: &dyn View,
        cx: &WriteContext,
        key: &RowKey,
    ) -> Result<Batch, Refusal> {
        if self.shown(key) {
            self.owner_text_row_writable(key)?;
        }
        let deleted = core_memory::delete_of_own_kind(
            SideRows(&self.0.whole()),
            &|key| self.shown(key),
            &|kind| self.own_kind_named(kind),
            &self.0.tables().kinds,
            &self.proved(cx),
            key,
        )
        .and_then(|batch| {
            self.owner_text_batch_writable(&batch)?;
            Ok(batch)
        });
        self.kept(deleted, |batch| batch)
    }
    /// Over the act's own view, never the view handed in. That view gives every edit of a document or none, so a
    /// document with an edit its readers are not shown is answered `None`, not as an empty text. So is one the caller
    /// holds by its binding alone, here and in every read below of a document as it stands
    /// ([`NarrowedView::own_definition_restricts_document`]).
    fn read_document(&self, _handed: &dyn View, entity: EntityId) -> Option<String> {
        if self.0.own_definition_restricts_document(entity) {
            return None;
        }
        let scanned = self.document_given_rows(entity)?;
        narrowed::read_document_scanned(self.0, entity, scanned)
    }
    /// Over the act's own view, and for a kind the calling pack declared. Memory's rule "a person accepts" reads a
    /// class no body can raise to a person's ([`Self::proved`]): an agent's act accepts nothing, whatever its body wrote.
    fn accept_claim(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        subject: EntityId,
        id: ClaimId,
    ) -> Result<Batch, Refusal> {
        self.kept(
            core_memory::accept_claim_shown(
                self.0,
                &|key| self.shown(key),
                self.own_kind(kind)?,
                &self.proved(cx),
                subject,
                id,
            ),
            |batch| batch,
        )
    }
    /// Over the act's own view; a claim of a kind the calling pack did not declare answers as one that is not shown.
    fn withdraw_claim(
        &self,
        _handed: &dyn View,
        cx: &WriteContext,
        key: &RowKey,
    ) -> Result<Batch, Refusal> {
        let own = |key: &RowKey| {
            self.shown(key)
                && self
                    .0
                    .get(key)
                    .is_some_and(|claim| self.own_kind_named(&claim.kind))
        };
        self.kept(
            core_memory::withdraw_claim_shown(self.0, &own, &self.proved(cx), key),
            |batch| batch,
        )
    }
    /// The act's proved actor, with the class the Gate read for it from People's part: never a word of the body's.
    fn writer(&self) -> Option<Writer> {
        self.0.writer()
    }
    /// For a row of a kind the calling pack declared whose own place admits every reader of the act, read through
    /// the act's whole shown view: three counts.
    fn sources_seen(&self, _handed: &dyn View, row: &RowKey) -> Option<SourcesSeen> {
        let stands = self.0.whole().get(row).filter(|stands| {
            self.own_kind_named(&stands.kind) && self.0.run_sight_admits_row(row, stands)
        })?;
        core_memory::sources_seen(
            SideRows(&self.0.whole()),
            &|key| self.shown(key),
            &self.0.values_for_own_row(row, &stands),
            row,
        )
    }
    /// The mark is read from the act's whole view: a view gives a body no mark of a plain table's row. The kind is the
    /// one the mark keeps, so an erase whose mark kept none is not told.
    fn erase_recorded(&self, _handed: &dyn View, key: &RowKey, stood_at: Option<Place>) -> bool {
        let BodyOf::Pack(pack) = self.0.body() else {
            return false;
        };
        let Some(mark) = self.0.whole().get(&core_memory::mark_key_of(key)) else {
            return false;
        };
        let Some(core_memory::Mark::Erased {
            kind: Some(kind), ..
        }) = mark.read::<core_memory::Mark>()
        else {
            return false;
        };
        if stood_at.is_some_and(|p| !p.is_inside(&mark.place)) {
            return false;
        }
        let heard = self.0.tables().hears.get(pack);
        heard.is_some_and(|kinds| kinds.contains(&kind))
            && !key.table.is_under(&core_rows::memory::MEMORY)
            && self
                .0
                .run_sight_admits_place(&stood_at.unwrap_or(mark.place))
    }
    /// The sources of a row the act's own view gives, read through the act's whole shown view: each by its key
    /// where the act's view gives it, counted where not.
    fn sources_of(&self, _handed: &dyn View, row: &RowKey) -> Option<SourcesOf> {
        if !self.shown(row) {
            return None;
        }
        let named = core_memory::lineage_of(&*self.0.base_ref(), row)?.written_from;
        if named.is_empty() {
            return None;
        }
        let total = named.len();
        let shown: Vec<_> = named.into_iter().filter(|key| self.shown(key)).collect();
        Some(SourcesOf {
            not_shown: total - shown.len(),
            shown,
        })
    }
    /// The rows of a kind the calling pack declared that the act's own view gives and that were
    /// written from a source it gives (or from an archived row of the calling pack's own kind
    /// that every reader of the act is shown).
    fn rows_written_from(&self, _handed: &dyn View, source: &RowKey) -> Vec<RowKey> {
        core_memory::rows_written_from(
            SideRows(&self.0.whole()),
            &|key| self.shown(key) || (key == source && self.archived_of_own_kind(key).is_some()),
            &|kind| self.own_kind_named(kind),
            source,
        )
    }
    fn restore(
        &self,
        _handed: &dyn View,
        _cx: &WriteContext,
        key: &RowKey,
    ) -> Result<Batch, Refusal> {
        self.archived_of_own_kind(key).ok_or_else(|| Refusal::new(words::NOT_SHOWN, "no archived row of this pack's kind that this act's readers are shown stands at this key"))?;
        self.owner_text_row_writable(key)?;
        self.kept(core_memory::restore(&self.0.whole(), key), |batch| batch)
    }
    fn read_archived_row(&self, _handed: &dyn View, key: &RowKey) -> Option<Row> {
        self.archived_of_own_kind(key).map(|(row, _)| row)
    }
    fn read_archived_document(&self, _handed: &dyn View, entity: EntityId) -> Option<String> {
        if !self.0.run_sight_admits_archived_document(entity) {
            return None;
        }
        self.archived_of_own_kind(&core_memory::entity_key(entity))?;
        let values = self.0.values_for_document(entity);
        let whole = &self.0.whole();
        // As `read_document`: every reader of the act reads the same text, or the act is answered none.
        let texts = values
            .iter()
            .enumerate()
            .map(|(at, scope)| match self.0.own_kind_held_for(at) {
                HeldFor::Caller => {
                    core_memory::read::read_document_ignoring_archive_for_its_caller(
                        whole,
                        scope,
                        &values[0],
                        entity,
                    )
                }
                HeldFor::OwnJob => {
                    core_memory::read::read_document_ignoring_archive_acting_for_its_holder(
                        whole, scope, entity,
                    )
                }
                HeldFor::Itself => {
                    core_memory::read::read_document_ignoring_archive(whole, scope, entity)
                }
            })
            .collect::<Option<Vec<String>>>()?;
        texts
            .windows(2)
            .all(|pair| pair[0] == pair[1])
            .then(|| texts.into_iter().next())
            .flatten()
    }
    /// Need G37: over the act's own view, never the view handed in, and only where it gives the document whole
    /// ([`Self::document_given`]); a version with an operation that is erased, not of this entity or not here is
    /// missing (`core_memory::text_ops::read_at`).
    fn read_at(
        &self,
        _handed: &dyn View,
        document: DocumentId,
        at: Option<&Version>,
    ) -> Option<DocumentRead> {
        if !self.0.own_definition_admits_text_cut(document, at) {
            return None;
        }
        let scanned = self.document_given_rows(document.entity)?;
        narrowed::read_at_scanned(self.0, document, at, scanned)
    }
    /// Row hole-list-by-edit: over the act's own view, only where it gives the document whole, as [`Self::read_at`]
    /// is (no fold: a list asks it of every note).
    fn document_edited(
        &self,
        _handed: &dyn View,
        entity: EntityId,
    ) -> Option<(core_rows::scope::Moment, core_base::fingerprint::Id)> {
        if self.0.own_definition_restricts_document(entity) {
            return None;
        }
        if let Some(head) = self.plain_head(entity) {
            return head.edited;
        }
        let scanned = self.document_given_rows(entity)?;
        core_memory::text_ops::document_edited_scanned(self.0, entity, scanned)
    }
    /// Child 2 §8.6, phase 2: over the act's own view, only where it gives the document whole, as [`Self::read_at`]
    /// is. The rows prove the writer's id and the label (`core_memory::text_ops::document_authorship_scanned`); the
    /// CLASS is proved here, from the vault's People as the act was judged on them: a row whose body names a class
    /// that person does not hold (a forged `Human`, or an agent's words a person's act landed) answers `None`, so no
    /// word of a stored body makes a person's statement of what a person did not write.
    fn document_authorship(&self, _handed: &dyn View, entity: EntityId) -> Option<(Writer, Source)> {
        if self.0.own_definition_restricts_document(entity) {
            return None;
        }
        let scanned = self.document_given_rows(entity)?;
        let (writer, source) =
            core_memory::text_ops::document_authorship_scanned(self.0, entity, scanned)?;
        (self.0.class_of_person(writer.id) == writer.class).then_some((writer, source))
    }
    /// Row m3-notes-reads-flat-in-old-vault (q111): [`Self::read_at`]'s version of the head and
    /// [`Self::document_edited`], judged as they are and over one scan of the document's rows.
    fn head_edited(
        &self,
        _handed: &dyn View,
        entity: EntityId,
    ) -> (
        Option<Version>,
        Option<(core_rows::scope::Moment, core_base::fingerprint::Id)>,
    ) {
        if self.0.own_definition_restricts_document(entity) {
            return (None, None);
        }
        if let Some(head) = self.plain_head(entity) {
            return (head.version, head.edited);
        }
        let Some(scanned) = self.document_given_rows(entity) else {
            return (None, None);
        };
        let (version, edited) = core_memory::text_ops::head_edited_scanned(self.0, entity, scanned);
        (
            version.filter(|_| core_memory::narrowed::read_entity_seen(self.0, entity).is_some()),
            edited,
        )
    }
    /// Over the act's own view: the ids of the operations it gives and of those `batch` puts.
    fn version_written(
        &self,
        _handed: &dyn View,
        batch: &Batch,
        entity: EntityId,
    ) -> Option<Version> {
        if self.0.own_definition_restricts_document(entity) {
            return None;
        }
        core_memory::text_ops::version_written(self.0, batch, entity)
    }
    /// Need G37: every read through the ONE view of the act (a pin of many files of one moment).
    fn read_many_at(
        &self,
        handed: &dyn View,
        at: &[(DocumentId, Option<Version>)],
    ) -> Vec<Option<DocumentRead>> {
        at.iter()
            .map(|(document, version)| self.read_at(handed, *document, version.as_ref()))
            .collect()
    }
    /// Need G37: Memory's `edit_text` over the act's own view, for a kind the calling pack declared, on a document the
    /// view gives whole, with the act's proved writer; its batch kept for the commit (an operation row enters only as
    /// a move of Memory's made it in this act).
    #[allow(clippy::too_many_arguments)]
    fn edit(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        document: DocumentId,
        at: &Version,
        changes: Vec<TextChange>,
        source: Source,
        written_from: &[RowKey],
    ) -> Result<(Version, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        self.document_writable(document.entity, written_from)?;
        self.line_writable(&kind.name, document)?;
        self.kept_for(
            &kind.name,
            core_memory::edit_text(
                self.0,
                kind,
                &self.proved(cx),
                document,
                at,
                changes,
                source,
                written_from,
            ),
            |(_, batch)| batch,
        )
    }
    /// Need G37: Memory's `fork_document`, judged as [`Self::edit`] is: a fork never starts at a version the act's
    /// readers could not read.
    fn fork_at(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        document: DocumentId,
        at: &Version,
    ) -> Result<(DocumentId, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        self.document_writable(document.entity, &[])?;
        self.kept_for(
            &kind.name,
            core_memory::fork_document(self.0, kind, &self.proved(cx), document, at),
            |(_, batch)| batch,
        )
    }
    /// Need DOCED-FORK-TEXT: Memory's `fork_and_edit` (a fork opened with its first changes in ONE batch), judged as
    /// [`Self::edit`] is: a kind the calling pack declared or one whose `writer_admission` admits the act, a document
    /// the view gives whole, every source shown; its batch kept for the commit. It can NOT open a fork at a version
    /// the act's readers could not read, nor reach another entity's line.
    #[allow(clippy::too_many_arguments)]
    fn fork_at_and_edit(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        document: DocumentId,
        at: &Version,
        changes: Vec<TextChange>,
        source: Source,
        written_from: &[RowKey],
    ) -> Result<(DocumentId, Version, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        self.document_writable(document.entity, written_from)?;
        self.kept_for(
            &kind.name,
            core_memory::fork_and_edit(
                self.0,
                kind,
                &self.proved(cx),
                document,
                at,
                changes,
                source,
                written_from,
            ),
            |(_, _, batch)| batch,
        )
    }
    /// Need G48: Memory's `read_layout` over the act's own view, under the layout the REGISTERED kind declares (never
    /// the one a body hands in), only where the view gives the document whole (one withheld row withholds it all).
    /// Memory's read refuses an entity stored as another kind (`memory.layout_mismatch`).
    fn read_layout(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        document: DocumentId,
        at: Option<&Version>,
        text_at: Option<&Version>,
    ) -> Result<core_rows::layout::LayoutRead, Refusal> {
        let at_a_bound_cut = self
            .0
            .own_definition_admits_layout_cut(document, at, text_at);
        let registered = self
            .0
            .tables()
            .kinds
            .get(&kind.name)
            .filter(|_| at_a_bound_cut && self.document_given(document.entity));
        let registered = registered.ok_or_else(|| {
            Refusal::new(words::NOT_SHOWN, "no document this reader is given whole")
        })?;
        core_memory::layout_ops::read_layout(self.0, registered, document, at, text_at)
    }
    /// Need G48: Memory's `edit_layout` over the act's own view, under the REGISTERED kind's layout, for a kind the
    /// calling pack declared or one whose `writer_admission` admits the act, as [`Self::edit`] judges the text (row
    /// document-fork-keeps-the-tree: the layout is of the same document), on a document the view gives whole, every
    /// source shown, by the proved writer; its batch kept for the commit (a layout operation enters only as Memory's
    /// move made it in this act).
    #[allow(clippy::too_many_arguments)]
    fn edit_layout(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        document: DocumentId,
        at: &Version,
        changes: Vec<core_rows::layout::LayoutChange>,
        source: Source,
        written_from: &[RowKey],
    ) -> Result<(Version, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        self.document_writable(document.entity, written_from)?;
        self.line_writable(&kind.name, document)?;
        self.kept_for(
            &kind.name,
            core_memory::layout_ops::edit_layout(
                self.0,
                kind,
                &self.proved(cx),
                document,
                at,
                changes,
                source,
                written_from,
            ),
            |(_, batch)| batch,
        )
    }
    /// Memory's `edit_layout_in_batch` over the act's own view, for a kind the calling pack declared: a line that
    /// stands, only on a document the view gives whole; the sources read as [`Self::put_table_row_in_batch`] reads
    /// them, by the proved writer. The handed batch is kept beside the answer the same way, and a new entity is kept as
    /// [`Self::put_entity`] keeps one: nothing the body made itself is taken for a move's.
    #[allow(clippy::too_many_arguments)]
    fn edit_layout_in_batch(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        on: LayoutOn,
        changes: Vec<core_rows::layout::LayoutChange>,
        source: Source,
        written_from: &[RowKey],
        batch: &Batch,
    ) -> Result<(DocumentId, Version, Batch), Refusal> {
        let kind = self.own_kind(kind)?;
        self.ops_writable(batch)?;
        let new = matches!(on, LayoutOn::New(_));
        match &on {
            LayoutOn::New(_) => self.puts_no_base(&kind.name)?,
            LayoutOn::Line(document, _) => {
                self.document_writable(document.entity, &[])?;
                self.line_writable(&kind.name, *document)?;
            }
        }
        let answered = core_memory::layout_ops::edit_layout_in_batch(
            self.0,
            &core_memory::layout_ops::InBatch {
                side: SideRows(&self.0.whole()),
                shown: &|key| self.shown(key),
                could_see: &|kind, place| self.erase_word_seen(kind, place),
                sees_reading: &|place, at, band| self.0.sees_reading(place, at, band),
                own_kind: &|name| self.source_kind_in_batch(name),
            },
            kind,
            &self.proved(cx),
            on,
            changes,
            source,
            written_from,
            batch,
        );
        if answered.is_ok() {
            self.0.keep_handed(batch);
        }
        if new {
            self.kept_keyed(answered, |(_, _, batch)| batch)
        } else {
            self.kept(answered, |(_, _, batch)| batch)
        }
    }
    /// The entity as [`Self::put_entity`] judges and keeps it, and the layout beside it: one batch, kept whole.
    fn put_entity_laid_out(
        &self,
        handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewEntity,
        laid: &dyn Fn(core_rows::layout::ContainerId) -> Vec<core_rows::layout::LayoutChange>,
    ) -> Result<(EntityId, core_rows::layout::DocumentCut, Batch), Refusal> {
        let (source, written_from) = (new.source, new.written_from.clone());
        let (entity, put) = self.put_entity(handed, kind, cx, new)?;
        let made = core_memory::layout_ops::laid_out_at_birth(
            self.0,
            self.own_kind(kind)?,
            &self.proved(cx),
            entity,
            put,
            laid(core_rows::layout::ContainerId::root(entity)),
            source,
            &written_from,
        );
        self.kept_keyed(
            made.map(|(at, batch)| (entity, at, batch)),
            |(_, _, batch)| batch,
        )
    }
    /// Need G37: Memory's `import_document`, judged as [`Self::edit`] is, for two lines of ONE entity: a line of
    /// another entity answers the one word, whoever holds its handle.
    fn import(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        into: DocumentId,
        from: DocumentId,
        at: &Version,
    ) -> Result<(Version, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        if from.entity != into.entity {
            return Err(Refusal::new(
                words::NOT_SHOWN,
                "an import brings a line of the same entity only",
            ));
        }
        self.document_writable(into.entity, &[])?;
        self.line_writable(&kind.name, into)?;
        self.kept_for(
            &kind.name,
            core_memory::import_document(self.0, kind, &self.proved(cx), into, from, at),
            |(_, batch)| batch,
        )
    }
    fn import_batch(
        &self,
        _handed: &dyn View,
        cx: &WriteContext,
        steps: Vec<core_rows::memory::ImportStep>,
    ) -> Result<(core_rows::memory::Imported, Batch), Refusal> {
        use core_rows::memory::{ImportAction, Imported};
        let cx = self.proved(cx);
        let mut view = crate::overlay::Overlay::new(self.0);
        let mut batch = Batch::new();
        let mut cuts = Vec::with_capacity(steps.len());
        let mut destinations = std::collections::BTreeSet::new();
        let mut admitted = false;
        for mut step in steps {
            let kind = self.writable_kind(&step.kind)?;
            let sources = match &step.action {
                ImportAction::Edit { written_from, .. } => written_from.as_slice(),
                _ => &[],
            };
            self.document_writable(step.into.entity, sources)?;
            self.line_writable(&kind.name, step.into)?;
            admitted |= !self.own_kind_named(&kind.name);
            step.kind = kind.clone();
            destinations.insert(step.into);
            let (cut, wrote) = core_memory::text_ops::import_step(&view, &cx, step)?;
            cuts.push(cut);
            batch = batch.and(view.take_in_at(wrote, cx.at));
        }
        let text = core_memory::text_ops::imported_text(&view, destinations)?;
        // Shared index keys can be written more than once. Only the whole ordered move
        // may be taken, never one of its intermediate versions alone.
        if admitted {
            self.0.keep_admitted(&batch);
        }
        self.0.keep_made(&batch);
        Ok((Imported { cuts, text }, batch))
    }
    /// The version the layout stands at, under the layout the REGISTERED kind declares, given as [`Self::read_layout`]
    /// gives the layout; a kind that declares none is answered from its declaration, and no row is read.
    fn layout_now(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        document: DocumentId,
    ) -> Result<Option<Version>, Refusal> {
        let registered = self.0.tables().kinds.get(&kind.name);
        if registered.is_some_and(|kind| kind.document_layout.is_none()) {
            return Ok(None);
        }
        let registered = registered.filter(|_| {
            !self.0.own_definition_restricts_document(document.entity)
                && self.document_given(document.entity)
        });
        let registered = registered.ok_or_else(|| {
            Refusal::new(words::NOT_SHOWN, "no document this reader is given whole")
        })?;
        core_memory::layout_ops::layout_now(self.0, registered, document)
    }
    /// Memory's `import_cut` (both bodies of a line in one move), judged as [`Self::import`] is.
    fn import_layout(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        into: DocumentId,
        from: DocumentId,
        at: &DocumentCut,
    ) -> Result<(DocumentCut, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        if from.entity != into.entity {
            return Err(Refusal::new(
                words::NOT_SHOWN,
                "an import brings a line of the same entity only",
            ));
        }
        self.document_writable(into.entity, &[])?;
        self.line_writable(&kind.name, into)?;
        self.kept_for(
            &kind.name,
            core_memory::layout_ops::import_cut(self.0, kind, &self.proved(cx), into, from, at),
            |(_, batch)| batch,
        )
    }
    /// Memory's `fork_cut` (a fork of both bodies, with its first save, in one batch), judged as
    /// [`Self::fork_at_and_edit`] is.
    #[allow(clippy::too_many_arguments)]
    fn fork_at_cut(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        document: DocumentId,
        at: &DocumentCut,
        edits: DocumentEdits,
        source: Source,
        written_from: &[RowKey],
    ) -> Result<(DocumentId, CutWritten, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        self.document_writable(document.entity, written_from)?;
        self.kept_for(
            &kind.name,
            core_memory::layout_ops::fork_cut(
                self.0,
                kind,
                &self.proved(cx),
                document,
                at,
                edits,
                source,
                written_from,
            ),
            |(_, _, batch)| batch,
        )
    }
    /// Memory's `edit_cut` (one save of both bodies), judged as [`Self::edit`] is.
    #[allow(clippy::too_many_arguments)]
    fn edit_cut(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        document: DocumentId,
        at: &DocumentCut,
        edits: DocumentEdits,
        source: Source,
        written_from: &[RowKey],
    ) -> Result<(CutWritten, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        self.document_writable(document.entity, written_from)?;
        self.line_writable(&kind.name, document)?;
        self.kept_for(
            &kind.name,
            core_memory::layout_ops::edit_cut(
                self.0,
                kind,
                &self.proved(cx),
                document,
                at,
                edits,
                source,
                written_from,
            ),
            |(_, batch)| batch,
        )
    }
    /// Memory's `take_back` (a change of both bodies taken back by new operations), judged as [`Self::edit`] is: what it
    /// puts back is written from the document's own rows, which the view gives whole.
    #[allow(clippy::too_many_arguments)]
    fn take_back(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        document: DocumentId,
        before: &DocumentCut,
        after: &DocumentCut,
        source: Source,
    ) -> Result<(DocumentCut, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        self.document_writable(document.entity, &[])?;
        self.line_writable(&kind.name, document)?;
        self.kept_for(
            &kind.name,
            core_memory::layout_ops::take_back(
                self.0,
                kind,
                &self.proved(cx),
                document,
                before,
                after,
                source,
            ),
            |(_, batch)| batch,
        )
    }
    /// A shipped text as this vault holds it, for the act's readers ([`shipped`]).
    fn shipped_text(&self, which: ShippedRef<'_>) -> Result<Option<ShippedText>, Refusal> {
        self.shipped_text_named(which)
    }
    /// The first or a further branch of a shipped text, in one batch kept for the commit ([`shipped`]).
    fn fork_shipped(
        &self,
        cx: &WriteContext,
        which: ShippedRef<'_>,
        changes: &dyn Fn(&DocumentRead) -> Result<Vec<TextChange>, Refusal>,
        source: Source,
        written_from: &[RowKey],
    ) -> Result<(ShippedBranch, Batch), Refusal> {
        self.fork_shipped_named(cx, which, changes, source, written_from)
    }
    /// Which branch of a shipped text is in force ([`shipped`]); the choice is no text of anybody's, so it has no source.
    fn select_shipped(
        &self,
        cx: &WriteContext,
        entity: EntityId,
        branch: Option<DocumentId>,
    ) -> Result<Batch, Refusal> {
        self.select_shipped_line(cx, entity, branch)
    }
    /// Memory's `freeze` (one exact cut marked as kept, where the REGISTERED kind asks for it), judged as
    /// [`Self::edit`] is.
    fn freeze_cut(
        &self,
        _handed: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        document: DocumentId,
        at: &DocumentCut,
    ) -> Result<(DocumentCut, Batch), Refusal> {
        let kind = self.writable_kind(kind)?;
        self.document_writable(document.entity, &[])?;
        self.kept_for(
            &kind.name,
            core_memory::layout_ops::freeze(self.0, kind, &self.proved(cx), document, at),
            |(_, batch)| batch,
        )
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        narrowed::read_row(view, key)
    }
    /// Read through the view the Gate made for the act, whatever view the body hands in, and only where the view it hands
    /// in shows the row too: a vector tells of its row's words. The act's own view is asked for the row once, by the read
    /// of the vector.
    fn stored_vector(&self, view: &dyn View, key: &RowKey) -> Option<(Vec<f32>, Id)> {
        if !std::ptr::addr_eq(view, self.0 as &dyn View) {
            narrowed::read_row(view, key)?;
        }
        narrowed::stored_vector(self.0, key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        if std::ptr::addr_eq(view, self.0 as &dyn View) {
            return self.0.read_rows_after(table, filter, b"", None, limit);
        }
        narrowed::read_rows(view, table, filter, limit)
    }
    fn read_rows_after(
        &self,
        view: &dyn View,
        table: &Name,
        filter: &Filter,
        prefix: &[u8],
        after: Option<&[u8]>,
        limit: usize,
    ) -> Vec<Seen> {
        if std::ptr::addr_eq(view, self.0 as &dyn View) {
            return self.0.read_rows_after(table, filter, prefix, after, limit);
        }
        narrowed::read_rows_after(view, table, filter, prefix, after, limit)
    }
    fn read_entities_about(
        &self,
        view: &dyn View,
        about: Id,
        filter: &Filter,
        limit: usize,
    ) -> Option<Vec<Seen>> {
        if std::ptr::addr_eq(view, self.0 as &dyn View) {
            return self.0.read_entities_about(about, filter, limit);
        }
        None
    }
    fn read_by_clocks(
        &self,
        view: &dyn View,
        table: &Name,
        filter: &Filter,
        by: &ByClocks,
        limit: usize,
    ) -> Vec<Seen> {
        if std::ptr::addr_eq(view, self.0 as &dyn View) {
            return self.0.read_by_clocks(table, filter, by, limit);
        }
        by.pick(table, narrowed::read_rows(view, table, filter, 0), limit)
    }
    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found> {
        self.0.note_searched();
        let steps = self.0.steps();
        let _span = steps.as_ref().and_then(|steps| steps.read_span_of(kind_of_search(query)));
        let mut found = Vec::new();
        if std::ptr::addr_eq(view, self.0 as &dyn View)
            && self
                .find_each(query, &mut |one| {
                    found.push(one);
                    true
                })
                .is_some()
        {
            return found;
        }
        narrowed::plain_search(view, query)
    }
    fn word_corpus_stats(
        &self,
        view: &dyn View,
        tables: &[Name],
        inside: &[Place],
        terms: &[String],
    ) -> Option<WordCorpusStats> {
        self.0.note_searched();
        let steps = self.0.steps();
        let _span = steps.as_ref().and_then(|steps| steps.read_span_of(ReadKind::Words));
        if std::ptr::addr_eq(view, self.0 as &dyn View)
            && let Some(stats) = self.0.word_corpus_stats(tables, inside, terms)
        {
            return Some(stats);
        }
        Some(narrowed::word_corpus_stats(view, tables, inside, terms))
    }
    fn graph_walk(&self, view: &dyn View, seeds: &[Id], steps: u32) -> Vec<(Id, f32)> {
        self.graph_walk_inside(view, &[], seeds, steps)
    }
    fn graph_walk_inside(
        &self,
        view: &dyn View,
        inside: &[Place],
        seeds: &[Id],
        steps: u32,
    ) -> Vec<(Id, f32)> {
        self.0.note_searched();
        let profile = self.0.steps();
        let _span = profile
            .as_ref()
            .and_then(|profile| profile.read_span_of(ReadKind::Walk));
        if std::ptr::addr_eq(view, self.0 as &dyn View) {
            return core_memory::index::graph_walk_narrowed_by(
                view,
                inside,
                seeds,
                steps,
                &|node, each| self.0.walk_edges(node, inside, each),
            );
        }
        narrowed::graph_walk_inside(view, inside, seeds, steps)
    }
    fn search_each(&self, view: &dyn View, query: &Query, each: &mut dyn FnMut(Found) -> bool) {
        self.0.note_searched();
        let steps = self.0.steps();
        let _span = steps.as_ref().and_then(|steps| steps.read_span_of(kind_of_search(query)));
        if std::ptr::addr_eq(view, self.0 as &dyn View) && self.find_each(query, each).is_some() {
            return;
        }
        narrowed::search_each(view, query, each)
    }
    fn newest(
        &self,
        _view: &dyn View,
        at: &core_rows::memory::Newest,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Option<(Vec<Seen>, Option<Vec<u8>>)> {
        let steps = self.0.steps();
        let _span = steps.as_ref().and_then(|steps| steps.read_span_of(ReadKind::Time));
        core_memory::index::order_kept().then(|| {
            narrowed::newest(self.0, at, after, limit, &|_| true, &|key| {
                narrowed::read_row(self.0, key)
            })
        })
    }
    /// [`Self::newest`], each row with its position, an entry the caller's `place_admits` refuses not read: the entry's
    /// place is only a reason to pass over it, never one to give a row, which each read judges as `newest` does.
    fn newest_entries(
        &self,
        _view: &dyn View,
        at: &core_rows::memory::Newest,
        after: Option<&[u8]>,
        limit: usize,
        place_admits: &dyn Fn(&core_rows::scope::Place) -> bool,
    ) -> Option<(Vec<core_rows::memory::NewestEntry>, Option<Vec<u8>>)> {
        let steps = self.0.steps();
        let _span = steps.as_ref().and_then(|steps| steps.read_span_of(ReadKind::Time));
        core_memory::index::order_kept().then(|| {
            let (entries, next) = core_memory::index::newest_entries(
                self.0,
                &at.place,
                &at.facet,
                at.edited,
                None,
                after,
                limit,
                &|of| self.0.gives_heard(&of.row, None) && place_admits(&of.place),
                &|key| narrowed::read_row(self.0, key),
            );
            let entries = entries
                .into_iter()
                .map(|(position, key, row)| core_rows::memory::NewestEntry {
                    position,
                    seen: Seen { key, row },
                })
                .collect();
            (entries, next)
        })
    }
}

impl ActMemory<'_> {
    /// The hits of a search by words over the counts kept beside the rows, each with its row, as the view gives both,
    /// until `each` has enough, the query's limit (0: none) is reached or the act's time is over. `None`: this view
    /// answers it otherwise. The hits are read back in turns, the rows of each turn asked for ahead ([`read_back`]).
    fn find_each(&self, query: &Query, each: &mut dyn FnMut(Found) -> bool) -> Option<()> {
        let mut remaining = if query.limit == 0 {
            usize::MAX
        } else {
            query.limit
        };
        let mut found = None;
        // Objective 52: a hit read back and dropped was weighed, no use; one handed to `each` is returned whole, and
        // what `each` reads is its own read.
        self.0.weighs(true);
        let hits = |take: &mut dyn FnMut(Hit) -> bool| found = self.0.find_words(query, None, take);
        read_back(self.0, HowFar::WhileTheActHasTime, query.limit, hits, row_of_hit, |hit: Hit| {
            let Some(row) = narrowed::read_row(self.0, &hit.row) else {
                return HitRead::Dropped;
            };
            if !row.place.is_inside_one_of(&query.inside) {
                return HitRead::Dropped;
            }
            remaining -= 1;
            self.0.returns(&hit.row);
            self.0.weighs(false);
            let more = each(Found { hit, row });
            self.0.weighs(true);
            if more && remaining > 0 {
                HitRead::Kept
            } else {
                HitRead::Enough
            }
        });
        self.0.weighs(false);
        found
    }
}

/// What the step profile calls a search: by vector when it names one and no words, else by words.
fn kind_of_search(query: &Query) -> ReadKind {
    match (&query.words, &query.vector) {
        (None, Some(_)) => ReadKind::Vector,
        _ => ReadKind::Words,
    }
}

#[cfg(test)]
mod tests;
