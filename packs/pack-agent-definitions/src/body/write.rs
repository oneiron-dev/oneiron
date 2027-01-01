//! A save adds a version at the definition's own place (ADEF-I4). The Gate
//! checks the power to save. The definition stays off when the author asks
//! to lend more than the caller can enable.

use super::document::{
    BLOCKS, Base, Exact, Sheet, VersionRow, blocks_of, document_key, document_origin, labels_id,
    labels_origin, save_id,
};
use super::projection::{Content, Fit};
use super::read::{Link, Reads, Stands, default_seat};
use super::resolve::{content_of, recorded};
use super::{
    AgentDefinitionsBody, FormRow, References, StateRow, answering, drafted, form_key,
    label_fields, source_of, state_key, version_id, version_key, writer,
};
use crate::definition_forms::{Patch, SaveInput};
use crate::forms::{
    Definition, DefinitionWithEntries, FETCHED_KIND, Fetched, ForkArgs, SaveArgs, Saved,
    ScanGovernance, ScanRisk, ScanVerdict, SwitchArgs, Switched, TAKEN_STATE_OFF, Taken,
    VersionRef, version_origin,
};
use crate::rules::tree::malformed;
use crate::rules::{check_version, compare, models_within};
use crate::{kinds, powers, purposes, receipt_words, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::definition::{
    self as shared, ContextPatch, Cut, DefinitionError, DefinitionSave, DefinitionWriter,
};
use core_pack_api::rows::memory::{NewEntity, Source, TABLE_ENTITY};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// A call that writes: what it reads by, and the core it asks what its caller may do.
#[derive(Clone, Copy)]
struct Call<'a> {
    reads: Reads<'a>,
    core: &'a dyn CoreCalls,
}

impl Call<'_> {
    /// Whether the caller could switch the definition on in the next act: by a power of their own, which no run they
    /// started has unless it is given it.
    fn may_switch_on(&self) -> bool {
        let caller = self.reads.cx.actor.person_id();
        let held = |person| self.core.person_has_own_power(person, &powers::ENABLE);
        self.core.agent_run().is_none() && caller.is_some_and(held)
    }
}

/// What a caller wrote over a version it read.
type Written<'f> = &'f dyn Fn(&Content) -> Result<Content, Refusal>;

/// A new definition, before it is put.
struct New {
    sheet: Sheet,
    content: Content,
    /// The versions it is made from, whose words are in it.
    from: Vec<VersionRef>,
    forked_from: Option<Exact>,
    on: bool,
    /// `None`: what its writer states.
    source: Option<Source>,
}

/// What a further version of a definition is written over.
struct Over {
    stands: Stands,
    /// The version before: the newest one still shown, as it stands. `None`: an erase took every one.
    before: Option<Exact>,
    /// What the document says now, of what (`under`), and the two together (`content`). A definition that has no
    /// document yet says nothing of its own over its last old version.
    sheet: Sheet,
    under: Content,
    content: Content,
    document: Option<shared::Definition>,
    /// The version the caller names, where it is not what stands now.
    read: Option<Content>,
    /// The caller may have read what stands now all the same: the label it names is the newest, and another save is
    /// joined to the one under it.
    or_now: bool,
}

impl Over {
    /// What the caller wrote, on what stands now: what it changed of the version it read, in what the definition has
    /// by now. Where its label does not tell which of two it read, it is taken to be the one it changes less of.
    fn written(&self, written: Written<'_>) -> Result<Content, Refusal> {
        let Some(read) = &self.read else {
            return written(&self.content);
        };
        let wanted = written(read)?;
        if self.or_now {
            let on_now = written(&self.content)?;
            if on_now.apart(&self.content) <= wanted.apart(read) {
                return Ok(on_now);
            }
        }
        Content::joined(read, wanted, &self.content)
    }
}

/// A version, before it is put.
struct Version<'v> {
    made: VersionRef,
    sheet: Sheet,
    name: String,
    from: Vec<VersionRef>,
    stopped: bool,
    source: Option<Source>,
    /// The document as it stands; `None`: this version is the first in it.
    document: Option<&'v shared::Definition>,
}

impl AgentDefinitionsBody {
    pub(super) fn save(
        &self,
        reads: Reads<'_>,
        core: &dyn CoreCalls,
        input: SaveInput,
    ) -> Result<Answer, Refusal> {
        let call = Call { reads, core };
        match input {
            SaveInput::Fields(SaveArgs {
                definition,
                after,
                fields,
            }) => {
                let written = |before: &Content| before.retold(fields.clone());
                self.save_whole(call, definition, after, &fields, &written)
            }
            SaveInput::Entries {
                definition,
                after,
                fields,
                entries,
            } => {
                let written =
                    |before: &Content| before.with_entries(fields.clone(), entries.clone());
                self.save_whole(call, definition, after, &fields, &written)
            }
            SaveInput::Blocks {
                definition,
                after,
                fields,
                blocks,
            } => {
                let written = |before: &Content| before.with_blocks(fields.clone(), blocks.clone());
                self.save_whole(call, definition, after, &fields, &written)
            }
            SaveInput::Partial {
                definition,
                after,
                name,
                template,
            } => self.save_partial(call, definition, after, name, template),
            SaveInput::Promote { name, from_child } => self.promote(call, name, from_child),
            SaveInput::Context {
                definition,
                after,
                context,
            } => self.save_context(call, definition, after, context),
        }
    }

    /// A save of what a start from the definition changes of the view its child is given, and of nothing else. An empty
    /// change is none.
    fn save_context(
        &self,
        call: Call<'_>,
        definition: Id,
        after: Option<u32>,
        context: ContextPatch,
    ) -> Result<Answer, Refusal> {
        call.reads.pinned(std::iter::once(&context))?;
        let over = self.over(call, &definition, after)?;
        let content = over.content.clone();
        let sheet = Sheet {
            context: Vec::from_iter((!context.is_empty()).then_some(context)),
            ..over.sheet.saying(&content, &over.under)
        };
        self.put_next(call, over, sheet, content, &[], true)
    }

    /// A save of every field.
    fn save_whole(
        &self,
        call: Call<'_>,
        definition: Option<Id>,
        after: Option<u32>,
        fields: &DefinitionWithEntries,
        written: Written<'_>,
    ) -> Result<Answer, Refusal> {
        check_version(fields)?;
        if let Some(definition) = definition {
            let over = self.over(call, &definition, after)?;
            let content = over.written(written)?;
            let sheet = over.sheet.saying(&content, &over.under);
            return self.put_next(call, over, sheet, content, &[], true);
        }
        let content = written(&Content::default())?;
        check_version(&content.answered())?;
        let lends = lends_more(call.reads.cx, &content.fields, &Definition::default());
        let on = !lends || call.may_switch_on();
        let new = New {
            sheet: Sheet::whole(&content),
            content,
            from: Vec::new(),
            forked_from: None,
            on,
            source: None,
        };
        let (saved, batch) = self.create(call, new)?;
        Ok(answering(&saved, batch).ending_in(saved_word(on)))
    }

    /// A save that says only what it changes of another version, and takes the rest from there: at each launch from the
    /// newest one, or for good from the one named.
    fn save_partial(
        &self,
        call: Call<'_>,
        definition: Option<Id>,
        after: Option<u32>,
        name: String,
        change: Patch,
    ) -> Result<Answer, Refusal> {
        let reads = call.reads;
        let (base, chain) = reads.template(&change)?;
        let itself = |link: &Link| Some(link.exact.version.definition) == definition;
        if chain.iter().any(|link| link.followed && itself(link)) {
            return Err(malformed("the definition would follow itself".into()));
        }
        let under = content_of(&chain, Fit::Whole)?;
        let mut content = under.clone().changed(&change)?;
        content.fields.name = name.clone();
        check_version(&content.answered())?;
        let given = Sheet::partial(name, base, change);
        let base_on = reads.all_on(&chain)?;
        if let Some(definition) = definition {
            let over = self.over(call, &definition, after)?;
            let content = over.written(&|_| Ok(content.clone()))?;
            let sheet = Sheet {
                context: over.sheet.context.clone(),
                ..given.saying(&content, &under)
            };
            return self.put_next(call, over, sheet, content, &chain, base_on);
        }
        let sheet = given.saying(&content, &under);
        self.create_from(call, sheet, content, &under, &chain, base_on)
    }

    /// Keeps the change a run was started with, under a name, on the very version it ran on. The record is the Gate's,
    /// read for this caller, and what it gives is held to the digest it was started with.
    fn promote(&self, call: Call<'_>, name: String, from_child: Id) -> Result<Answer, Refusal> {
        let reads = call.reads;
        let nothing_to_keep = || {
            let why = "no change of its own was recorded when the run was started";
            Refusal::new(words::NO_RECORDED_CHANGE, why)
        };
        let launch = recorded(call.core, from_child)?.ok_or_else(nothing_to_keep)?;
        let context = launch.context.as_ref();
        let context = context.and_then(|context| context.call.clone());
        let change = match (&launch.one_shot, &context) {
            (Some(change), _) => change.clone(),
            (None, Some(_)) => Patch::default(),
            (None, None) => return Err(nothing_to_keep()),
        };
        let (chain, mut content) = reads.launched(&launch)?;
        let leaf = chain.last().ok_or_else(nothing_to_keep)?;
        let base = Base {
            exact: leaf.exact.clone(),
            pin: true,
        };
        let under = content_of(&chain, Fit::Whole)?;
        content.fields.name = name.clone();
        check_version(&content.answered())?;
        let given = Sheet {
            from_child: Some(from_child),
            context: Vec::from_iter(context),
            ..Sheet::partial(name, base, change)
        };
        let sheet = given.saying(&content, &under);
        let base_on = reads.all_on(&chain)?;
        self.create_from(call, sheet, content, &under, &chain, base_on)
    }

    /// A new definition made of the last of `chain`. It is on where all it stands on is, and it lends no more than that
    /// does or its author may switch it on.
    fn create_from(
        &self,
        call: Call<'_>,
        sheet: Sheet,
        content: Content,
        under: &Content,
        chain: &[Link],
        base_on: bool,
    ) -> Result<Answer, Refusal> {
        let lends = lends_more(call.reads.cx, &content.fields, &under.fields);
        let may_be_on = !lends || call.may_switch_on();
        let new = New {
            sheet,
            content,
            from: versions(chain),
            forked_from: chain.last().map(|link| link.exact.clone()),
            on: base_on && may_be_on,
            source: None,
        };
        let (saved, batch) = self.create(call, new)?;
        let batch = expect_as_read(call.reads, batch, chain)?;
        Ok(answering(&saved, batch).ending_in(saved_word(may_be_on)))
    }

    pub(super) fn fork(
        &self,
        reads: Reads<'_>,
        core: &dyn CoreCalls,
        args: ForkArgs,
    ) -> Result<Answer, Refusal> {
        let call = Call { reads, core };
        let stands = reads.to_write(&args.from)?;
        let origin = match args.version {
            Some(version) => reads.version(&stands.exact(version))?,
            None => reads.latest(&stands)?,
        };
        let forked_from = Some(origin.exact.clone());
        let chain = reads.chain(origin, Fit::Rest)?;
        let mut content = content_of(&chain, Fit::Rest)?;
        content.fields.name = args.name;
        check_version(&content.answered())?;
        // What each version of the chain changes of the view, in the order a start from it lays them.
        let context = chain.iter().flat_map(|link| link.sheet.context.clone());
        // A fork starts off when its origin is off: a copy does not switch anything on.
        let new = New {
            sheet: Sheet {
                context: context.collect(),
                ..Sheet::whole(&content)
            },
            content,
            from: versions(&chain),
            forked_from,
            on: reads.all_on(&chain)?,
            source: None,
        };
        let (saved, batch) = self.create(call, new)?;
        // The fork copies the origin's state as read here: its batch expects that row unchanged, so a fork racing a
        // set_off of its origin is refused rather than landing on.
        let batch = expect_as_read(reads, batch, &chain)?;
        Ok(answering(&saved, batch).ending_in(receipt_words::FORKED))
    }

    pub(super) fn switch(
        &self,
        verb: &Name,
        reads: Reads<'_>,
        args: SwitchArgs,
    ) -> Result<Answer, Refusal> {
        let definition = args.definition;
        let stands = reads.to_write(&definition)?;
        let mut next = StateRow {
            newest: stands.newest(),
            ..stands.state.clone()
        };
        let mut batch = Batch::new();
        let word = if verb == &verbs::SET_ON {
            if stands.state.retired {
                return Err(Refusal::new(
                    words::RETIRED,
                    "the definition is retired: switch nothing on",
                ));
            }
            next.on = true;
            next.seen_stops = stands.stops().collect();
            receipt_words::ON
        } else if verb == &verbs::SET_OFF {
            next.on = false;
            receipt_words::OFF
        } else {
            next.retired = true;
            next.on = false;
            // Memory's archive of every version, of the document and of what the saves call their models: nothing new
            // is made from it, and a search no longer finds it. All of it stands at the definition's place, where this
            // call stands; one not shown is one erased, or one that is not there.
            let versions = (1..=next.newest).map(|version| VersionRef {
                definition,
                version,
            });
            let versions = versions.map(|made| version_key(&made));
            let labels = stands.saves();
            let labels = labels.map(|save| RowKey::by_id(TABLE_ENTITY, labels_id(&save).0));
            for key in versions.chain([document_key(&definition)]).chain(labels) {
                if reads.view.get(&key).is_some() {
                    let who = writer(reads.cx, reads.memory);
                    batch = batch.and(reads.memory.archive(reads.view, &who, &key)?);
                }
            }
            receipt_words::RETIRED
        };
        let made: Vec<Id> = reads.made(&definition).map(|made| made.made).collect();
        // NOT PASSED: the narrowing of the living (a standing Grant's narrow, need ADEF-NEW-1; a run's, G31).
        let still_to_narrow = if verb == &verbs::SET_ON {
            Vec::new()
        } else {
            made.clone()
        };
        let key = state_key(&definition);
        let row = drafted(key.clone(), kinds::STATE, reads.cx.place, &next)?;
        let batch = batch
            .expect(key, Expected::Version(stands.revision))
            .put(row);
        let out = Switched {
            definition,
            on: next.on,
            retired: next.retired,
            made,
            narrowed: Vec::new(),
            still_to_narrow,
        };
        Ok(answering(&out, batch).ending_in(word))
    }

    /// The filler's entry of `hubs.taker`: fetched bytes land as a new definition that is off, written as imported.
    /// The bytes give nobody anything: they are data (ADEF-I7).
    pub(super) fn take_fetched(
        &self,
        reads: Reads<'_>,
        core: &dyn CoreCalls,
        args: Fetched,
    ) -> Result<Answer, Refusal> {
        if args.kind != FETCHED_KIND {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!(
                    "the taker of agent definitions takes {FETCHED_KIND}, not {}",
                    args.kind
                ),
            ));
        }
        if let Some(scan) = args.scan
            && (matches!(
                scan.verdict,
                ScanVerdict::Malicious | ScanVerdict::Suspicious
            ) || scan.risk >= ScanRisk::High
                || scan.governance == ScanGovernance::Prohibited)
        {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!(
                    "fetched definition refused by scan ({:?} verdict, {:?} risk, {:?} governance)",
                    scan.verdict, scan.risk, scan.governance
                ),
            ));
        }
        let check_secret = |bytes: &[u8]| -> Result<(), Refusal> {
            match core.first_secret_pattern(bytes) {
                Ok(None) => Ok(()),
                Ok(Some(pattern)) => Err(Refusal::new(
                    words::INPUT_UNREADABLE,
                    format!("fetched definition contains a secret pattern ({pattern})"),
                )),
                Err(_) => Err(Refusal::new(
                    words::INPUT_UNREADABLE,
                    "secret scan unavailable; refusing fetched definition fail-closed",
                )),
            }
        };
        check_secret(&args.bytes)?;
        for file in &args.files {
            check_secret(&file.content)?;
        }
        let fields = crate::portable::read_portable(&args.bytes)?;
        check_version(&fields)?;
        for text in [
            fields.name.as_bytes(),
            fields.description.as_bytes(),
            fields.instructions.as_bytes(),
        ] {
            check_secret(text)?;
        }
        if let Some(expected) = &args.expected
            && (expected.name != fields.name
                || expected.description != fields.description
                || expected
                    .version
                    .as_deref()
                    .is_some_and(|v| v.trim().is_empty()))
        {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "package identity or index metadata drift",
            ));
        }
        let content = Content::of_text(fields.into_parts());
        let new = New {
            sheet: Sheet::whole(&content),
            content,
            from: Vec::new(),
            forked_from: None,
            on: false,
            source: Some(Source::Imported),
        };
        let (saved, batch) = self.create(Call { reads, core }, new)?;
        let taken = Taken {
            version: saved.version_id,
            state: TAKEN_STATE_OFF,
        };
        Ok(answering(&taken, batch).ending_in(receipt_words::OFF))
    }

    /// The first version of a new definition, and its state.
    fn create(&self, call: Call<'_>, new: New) -> Result<(Saved, Batch), Refusal> {
        let cx = call.reads.cx;
        let definition = Id::of(purposes::DEFINITION, &[&cx.act.to_stored()]);
        let made = VersionRef {
            definition,
            version: 1,
        };
        let batch = self.put_version(
            call,
            Version {
                made,
                sheet: new.sheet,
                name: new.content.fields.name,
                from: new.from,
                stopped: !new.on,
                source: new.source,
                document: None,
            },
        )?;
        let (forked_from, forked_at) = match new.forked_from {
            Some(Exact { version, cut }) => (Some(version), cut),
            None => (None, None),
        };
        let state = StateRow {
            definition,
            newest: 1,
            on: new.on,
            retired: false,
            forked_from,
            forked_at,
            seen_stops: Vec::new(),
        };
        let key = state_key(&definition);
        let row = drafted(key.clone(), kinds::STATE, cx.place, &state)?;
        let saved = Saved {
            made,
            version_id: version_id(&made).0,
            widened: false,
            tightened: false,
            narrowed: Vec::new(),
            still_to_narrow: Vec::new(),
            on: new.on,
        };
        Ok((saved, batch.expect(key, Expected::Absent).put(row)))
    }

    /// What the next version of `definition` is written over, for a caller who wrote it on the version `after`.
    fn over(&self, call: Call<'_>, definition: &Id, after: Option<u32>) -> Result<Over, Refusal> {
        let reads = call.reads;
        let stands = reads.to_write(definition)?;
        if stands.state.retired {
            return Err(Refusal::new(
                words::RETIRED,
                "the definition is retired: it is not saved again",
            ));
        }
        // A settled act may predate a concurrent save. Join it instead of asking twice.
        let newest = stands.newest();
        let asked_on = |after: &u32| call.core.settled() && (1..newest).contains(after);
        let named = after.filter(|after| *after == newest || asked_on(after));
        let Some(named) = named.map(|after| stands.exact(after)) else {
            let why = format!("the newest version is {newest}; read it and save after it");
            return Err(Refusal::new(words::NOT_THE_NEWEST, why));
        };
        let document = reads.row(&document_key(definition)).is_some();
        let document = document
            .then(|| reads.document(definition, None))
            .transpose()?;
        let mut over = Over {
            stands,
            before: None,
            sheet: Sheet::default(),
            under: Content::default(),
            content: Content::default(),
            document,
            read: None,
            or_now: named.version.version == newest,
        };
        if let Some(leaf) = reads.latest_shown(&over.stands)? {
            let exact = leaf.exact.clone();
            over.before = Some(exact.clone());
            let mut chain = reads.chain(leaf, Fit::Rest)?;
            over.content = content_of(&chain, Fit::Rest)?;
            let of_the_document = chain.pop().filter(|leaf| leaf.exact.cut.is_some());
            (over.sheet, over.under) = match of_the_document {
                Some(leaf) => (leaf.sheet, content_of(&chain, Fit::Rest)?),
                None => (Sheet::over_old(exact), over.content.clone()),
            };
        }
        // One that an erase took since is not read any more: what is written is then taken as written on what stands.
        if over.before.as_ref() != Some(&named)
            && let Ok(link) = reads.version(&named)
        {
            let chain = reads.chain(link, Fit::Rest)?;
            over.read = Some(content_of(&chain, Fit::Rest)?);
        }
        Ok(over)
    }

    /// The next version of a definition, which says `sheet` and reads `content`. `chain`: the versions its words are
    /// from beside the one before it; `base_on`: whether the definitions of those are on.
    fn put_next(
        &self,
        call: Call<'_>,
        over: Over,
        sheet: Sheet,
        content: Content,
        chain: &[Link],
        base_on: bool,
    ) -> Result<Answer, Refusal> {
        let reads = call.reads;
        check_version(&content.answered())?;
        let before = over.before.as_ref().map(|exact| exact.version);
        let (definition, newest) = (over.stands.state.definition, over.stands.newest());
        // The version before is the newest one still shown. When an erase took the newest, the models it held are
        // not known, so the save counts as one that leaves them.
        let prior = before.map(|_| &over.content.fields);
        let mut change = compare(prior, &content.fields);
        change.models_widened |= before.map(|before| before.version) != Some(newest);
        // Widening skills, connectors, verbs, seat, places past the act's, or clearing
        // `propose_only` needs the enabling power (`agentdef.set_on`), matching `save_whole`.
        // Only keeping a widened model list on uses the save opening; an ordinary save or one
        // already stopped by what it lends must not spend the opening.
        let known_prior = prior.filter(|_| before.map(|b| b.version) == Some(newest));
        let lends = lends_other(
            reads.cx,
            &content.fields,
            known_prior.unwrap_or(&Definition::default()),
        );
        let may_lend = !lends || call.may_switch_on();
        let was_on = over.stands.on();
        let opened = || was_on && call.core.grant_basis().is_granted();
        let kept_on = base_on && may_lend && (!change.models_widened || opened());
        let made = VersionRef {
            definition,
            version: newest + 1,
        };
        let batch = self.put_version(
            call,
            Version {
                made,
                sheet,
                name: content.fields.name,
                from: before.into_iter().chain(versions(chain)).collect(),
                stopped: !kept_on,
                source: None,
                document: over.document.as_ref(),
            },
        )?;
        let still_to_narrow = if change.tightened {
            reads.made(&definition).map(|made| made.made).collect()
        } else {
            Vec::new()
        };
        let saved = Saved {
            made,
            version_id: version_id(&made).0,
            widened: change.widened(),
            tightened: change.tightened,
            narrowed: Vec::new(),
            still_to_narrow,
            on: was_on && kept_on,
        };
        // An intervening set_off or retirement must win over this save.
        let batch = batch.expect(
            state_key(&definition),
            Expected::Version(over.stands.revision),
        );
        let batch = expect_as_read(reads, batch, chain)?;
        Ok(answering(&saved, batch).ending_in(saved_word(may_lend)))
    }

    /// The rows of one version: the entity that stands for it under its label (its name, and the versions it is made
    /// from as its sources, so an erase of the earlier words reaches the later ones); what it says anew of its models
    /// beside their ids, and what it changes in the definition's document, both written from that entity, so that an
    /// erase of it takes exactly those words; its row beside that entity; and the row of the save.
    fn put_version(&self, call: Call<'_>, new: Version<'_>) -> Result<Batch, Refusal> {
        let Reads { cx, view, memory } = call.reads;
        let (who, made) = (writer(cx, memory), new.made);
        let source = new.source.unwrap_or_else(|| source_of(&who));
        let entity = |origin: Vec<u8>, label: String, written_from| NewEntity {
            origin,
            place: cx.place,
            label,
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            document: None,
            source,
            written_from,
        };
        let sources = new.from.iter().map(version_key).collect();
        let origin = version_origin(&made.definition, made.version);
        let anchor = entity(origin, new.name, sources);
        let (_, anchor) = memory.put_entity(view, self.kind(&kinds::DEFINITION), &who, anchor)?;
        // Two saves on one machine read one newest version: the second finds the label taken.
        let key = version_key(&made);
        let anchor = anchor.expect(key.clone(), Expected::Absent);
        let written_from = [key];
        let save = save_id(&made, &cx.act)?;
        let mut sheet = new.sheet;
        let mut labelled = Batch::new();
        if let Some(models) = &mut sheet.said.models
            && models.labelled_by.is_none()
            && !models.labels.is_empty()
        {
            let labels = NewEntity {
                fields: label_fields(&models.labels),
                ..entity(labels_origin(&save), String::new(), written_from.to_vec())
            };
            let kind = self.kind(&kinds::MODEL_LABELS);
            (_, labelled) = memory.put_entity_in_batch(view, kind, &who, labels, &anchor)?;
            models.labelled_by = Some(save);
        }
        let writes = DefinitionSave {
            writer: DefinitionWriter {
                memory,
                view,
                kind: self.kind(&kinds::DOCUMENT),
                blocks: &BLOCKS,
                cx: &who,
                source,
                written_from: &written_from,
            },
            batch: &anchor,
        };
        let (blocks, kept) = blocks_of(&sheet, new.document)?;
        let laid_out: Result<(Cut, Batch), DefinitionError> = match new.document {
            Some(document) => writes.save(document, &blocks, &kept),
            None => {
                let origin = document_origin(&made.definition);
                writes.first(entity(origin, String::new(), Vec::new()), &blocks, &kept)
            }
        };
        let (cut, laid_out) = laid_out.map_err(|why| match why {
            DefinitionError::Memory(refusal) => refusal,
            why => malformed(why.to_string()),
        })?;
        let form = FormRow {
            made,
            saved_by: cx.actor.id,
            saved_at: cx.at,
            references: References::default(),
            cut: Some(cut.clone()),
        };
        let form = drafted(form_key(&made), kinds::FORM, cx.place, &form)?;
        let kind = self.kind(&kinds::FORM);
        let beside =
            memory.put_table_row_in_batch(view, kind, &who, form, &written_from, &anchor)?;
        let save = VersionRow {
            made,
            cut,
            act: cx.act,
            saved_by: cx.actor.id,
            saved_at: cx.at,
            stopped: new.stopped,
        };
        let save = drafted(save.key()?, kinds::VERSION, cx.place, &save)?;
        Ok(anchor.and(labelled).and(laid_out).and(beside).put(save))
    }
}

impl Reads<'_> {
    // Both power selection and the eventual save must validate the named base
    // even when the patch follows the newest version at launch.
    fn template(&self, change: &Patch) -> Result<(Base, Vec<Link>), Refusal> {
        let exact = match change.base {
            Some(base) => self.stands(&base.definition)?.exact(base.version),
            None => self.own_version()?,
        };
        let named = self.version(&exact)?;
        let pin = change.pin;
        let leaf = if pin {
            named
        } else {
            self.latest(&self.stands(&exact.version.definition)?)?
        };
        Ok((Base { exact, pin }, self.chain(leaf, Fit::Whole)?))
    }

    pub(super) fn widens_models(
        &self,
        stands: &Stands,
        after: Option<u32>,
        save: &SaveInput,
    ) -> Result<bool, Refusal> {
        let newest = stands.newest();
        if !stands.on()
            || stands.state.retired
            || !after.is_some_and(|v| v == newest || (1..newest).contains(&v))
        {
            return Ok(false);
        }
        // An erased latest version cannot establish that the new choices are narrower.
        let Some(leaf) = self.latest_shown(stands)? else {
            return Ok(true);
        };
        let prior = leaf.exact.version.version;
        let content = content_of(&self.chain(leaf, Fit::Rest)?, Fit::Rest)?;
        if prior != newest {
            return Ok(true);
        }
        match save {
            SaveInput::Fields(SaveArgs { fields, .. })
            | SaveInput::Entries { fields, .. }
            | SaveInput::Blocks { fields, .. } => Ok(!models_within(&content.fields, fields)),
            SaveInput::Partial { template, .. } => {
                let (_, chain) = self.template(template)?;
                if !self.all_on(&chain)? {
                    return Ok(false);
                }
                let next = content_of(&chain, Fit::Whole)?.changed(template)?;
                Ok(!models_within(&content.fields, &next.fields))
            }
            SaveInput::Context { .. } | SaveInput::Promote { .. } => Ok(false),
        }
    }

    /// Whether every definition that `chain` is made of is on and not retired.
    pub(super) fn all_on(&self, chain: &[Link]) -> Result<bool, Refusal> {
        for link in chain {
            let stands = self.stands(&link.exact.version.definition)?;
            if !stands.on() || stands.state.retired {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn versions(chain: &[Link]) -> Vec<VersionRef> {
    chain.iter().map(|link| link.exact.version).collect()
}

/// `batch`, refused where the state of a definition in `chain` is not as this call read it.
fn expect_as_read(reads: Reads<'_>, batch: Batch, chain: &[Link]) -> Result<Batch, Refusal> {
    chain.iter().try_fold(batch, |batch, link| {
        let definition = link.exact.version.definition;
        let stands = reads.stands(&definition)?;
        Ok(batch.expect(state_key(&definition), Expected::Version(stands.revision)))
    })
}

fn saved_word(on: bool) -> Name {
    if on {
        receipt_words::SAVED
    } else {
        receipt_words::PROPOSED
    }
}

/// What of a definition beside its model list the power to save it does not lend, beside what `base` has already: a
/// seat, a place past the act's, clearing `propose_only`, and the skills, connectors and verbs a body cannot yet judge
/// against its author's Grant (ADEF-NEW-5): until it can, they count as more, the side the old code takes when no grant
/// is found.
fn lends_other(cx: &ActContext, fields: &Definition, base: &Definition) -> bool {
    fn more<T: PartialEq>(named: &[T], base: &[T]) -> bool {
        named.iter().any(|one| !base.contains(one))
    }
    let (bound, under) = (&fields.bound, &base.bound);
    let mut places = bound.places.iter();
    let seat = |seat: &Name| fields.seat != base.seat && *seat != default_seat(cx);
    more(&fields.skills, &base.skills)
        || more(&fields.connectors, &base.connectors)
        || more(&bound.verbs, &under.verbs)
        || places.any(|place| *place != cx.place && !under.places.contains(place))
        || (under.propose_only && !bound.propose_only)
        || fields.seat.as_ref().is_some_and(seat)
}

/// What of a new definition the power to save it does not lend, beside what `base` has already: a model choice (FIX
/// 4472), or anything [`lends_other`] names.
fn lends_more(cx: &ActContext, fields: &Definition, base: &Definition) -> bool {
    !models_within(base, fields) || lends_other(cx, fields, base)
}
