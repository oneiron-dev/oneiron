//! What a bound resident that holds its powers at one project is given of its own definition at the vault
//! (`crate::view::own_definition`), by the judge's own view, and everything it is not given.

use super::*;
use crate::test_vault::{delete_mark, first_edit, held};
use crate::view::own_definition::{MadeRow, document_id, made_at, made_of, version_id};
use core_grant::{Change as GrantChange, ChangeSet, Limit, LimitKind};
use core_memory::shapes::{TABLE_DOCUMENT, TABLE_LINEAGE};
use core_memory::{Lineage, SealCause, SourceMark, entity_key, lineage_draft};
use core_pack_api::definition::Frontiers;
use core_rows::document::{DocumentId, TextChange};
use core_rows::layout::{ChildPlace, ContainerId, DocumentLayout, LayoutChange};
use core_rows::memory::{EntityBody, EntityId, MemoryCalls, Source, TABLE_ENTITY, TABLE_RECORD};
use core_rows::readers::Readers;
use core_rows::store::DocumentForm;

const WORDS: &str = "Cedar keeps the ledger of the lab.";

fn agentdef() -> Declaration {
    let mut pack = Declaration::new(n("agentdef"), Version::new(1, 0, 0));
    pack.body = core_pack_api::BodyForm::Compiled;
    let entity = |name, document| {
        let mut kind = KindDecl::new(n(name), TABLE_ENTITY, Shape::Entity { document });
        kind.indexed.words = true;
        if name == "agentdef.document" {
            kind = kind.laid_out_as(DocumentLayout::Tree);
        }
        kind
    };
    pack.kinds = vec![
        entity("agentdef.definition", None),
        entity("agentdef.document", Some(DocumentForm::Text)),
        entity("agentdef.model_labels", None),
        KindDecl::new(n("agentdef.made"), n("agentdef.made"), Shape::Table),
    ];
    pack.verbs = vec![VerbDecl::read(
        n("agentdef.get"),
        n("agentdef.named"),
        n("agentdef.shown"),
    )];
    pack
}

/// The home's world with two projects in it, and two residents who are each bound at the world, hold their powers at
/// a project of their own and hold nothing above it.
struct Bed {
    db: TestStore,
    p: People,
    lab: Place,
    speedups: Place,
}

/// The rows of one definition.
struct Saved {
    version: RowKey,
    document: RowKey,
    labels: RowKey,
}

fn saved(name: &str, version: u32) -> Saved {
    let definition = id(name);
    let label = format!("labels of {name} {version}");
    Saved {
        version: entity_key(version_id(&definition, version)),
        document: entity_key(document_id(&definition)),
        labels: entity_key(EntityId(id(&label))),
    }
}

impl Saved {
    fn all(&self) -> [&RowKey; 3] {
        [&self.version, &self.document, &self.labels]
    }
}

impl Bed {
    fn new() -> Bed {
        let vault = world("a");
        let [lab, speedups] =
            ["the lab", "the speedups"].map(|name| project_place(vault, ProjectId(id(name))));
        let mut p = People::new(&["ann", "bob"], &["wonder", "neon"]);
        for (who, place) in [("wonder", lab), ("neon", speedups), ("bob", lab)] {
            let powers = [powers::READ, n("agentdef.get"), n("notes.list")];
            p.give(p.holder(who), &powers, Reach::At(place));
        }
        let mut db = TestStore::new(&p, &delegation_core(), &[agentdef(), notes()]);
        let root = db.root(vault);
        for name in ["the lab", "the speedups"] {
            let project = ProjectId(id(name));
            db.owner_project(&p, project, project_place(vault, project), &[root], 10);
        }
        db.install(&agentdef(), vault, None);
        db.install(&notes(), vault, None);
        let mut bed = Bed {
            db,
            p,
            lab,
            speedups,
        };
        for (name, versions) in [("wonder's", 2), ("neon's", 1), ("a template", 1)] {
            for version in 1..=versions {
                bed.save(name, version, vault);
            }
        }
        bed.bind("wonder", "wonder's", true, vault);
        bed.bind("neon", "neon's", true, vault);
        let (_, note) = bed.db.memo(vault, "the owner's", 10, Vec::new());
        bed.db.apply(note, "the owner's note");
        bed
    }

    /// One save of a definition at `place`: its version, the document it lies in and its models' labels.
    fn save(&mut self, name: &str, version: u32, place: Place) {
        let rows = saved(name, version);
        let put = |db: &mut TestStore, key: &RowKey, kind: &'static str, from: &[RowKey]| {
            let kind = db.tables.kinds.get(&n(kind)).unwrap().clone();
            let entity = EntityId(Id::from_stored(&key.key).unwrap());
            let mut body = EntityBody::new(kind.name.clone(), name);
            body.level = level::PRIVATE;
            let cx = human_write(db.owner.0, 10);
            let view = db.store.snapshot();
            let batch = core_memory::put_entity(&view, &kind, &cx, entity, place, &body, from);
            db.apply(batch.unwrap(), "a save");
            (kind, cx, entity)
        };
        put(&mut self.db, &rows.version, "agentdef.definition", &[]);
        if version == 1 {
            let (kind, cx, entity) = put(&mut self.db, &rows.document, "agentdef.document", &[]);
            let words = first_edit(&self.db.store.snapshot(), &kind, &cx, entity, WORDS);
            self.db.apply(words, "its words");
        }
        let from = [rows.version.clone()];
        put(&mut self.db, &rows.labels, "agentdef.model_labels", &from);
    }

    fn bind(&mut self, who: &str, definition: &str, resident: bool, place: Place) {
        let made = made_of(id(definition), 1, self.p.person(who).0, resident);
        self.db.apply(made_row(&made, who, place), "a binding");
    }

    fn judged(&self, read: &ReadState, who: &str, verb: &'static str, place: Place) -> Judged {
        let mut req = request(&self.p, who, verb, ActInput::default());
        req.place = place;
        judged(read, &req).expect("the call is admitted")
    }

    /// Which of `keys` the body of `agentdef` is given for a call of `who` at `place`.
    fn given<'a>(&self, who: &str, place: Place, keys: [&'a RowKey; 3]) -> Vec<&'a RowKey> {
        let read = self.db.read(&self.p);
        let view = self.judged(&read, who, "agentdef.get", place).view(&read);
        keys.into_iter()
            .filter(|key| view.get(key).is_some())
            .collect()
    }

    /// Whether wonder, at its project, is given its version, its document and the document's words.
    fn own(&self) -> [bool; 3] {
        let read = self.db.read(&self.p);
        let view = self
            .judged(&read, "wonder", "agentdef.get", self.lab)
            .view(&read);
        let rows = saved("wonder's", 1);
        let words = !view.scan(&TABLE_DOCUMENT, &rows.document.key).is_empty();
        [&rows.version, &rows.document]
            .map(|key| view.get(key).is_some())
            .into_iter()
            .chain([words])
            .collect::<Vec<_>>()
            .try_into()
            .unwrap()
    }

    fn put(&mut self, draft: Draft) {
        self.db.apply_at(Batch::new().put(draft), "a change", 30);
    }

    /// The row as it stands, written again as `change` makes it.
    fn rewrite(&mut self, key: &RowKey, change: impl Fn(&mut Draft)) {
        let row = self.db.store.snapshot().get(key).unwrap();
        let mut draft = Draft::new(key.clone(), row.kind.clone(), row.place, row.body.clone());
        draft.readers.clone_from(&row.readers);
        change(&mut draft);
        self.put(draft);
    }

    fn edit_of(&self, document: &RowKey) -> RowKey {
        let edits = self
            .db
            .store
            .snapshot()
            .scan(&TABLE_DOCUMENT, &document.key);
        RowKey::new(TABLE_DOCUMENT, edits[0].0.clone())
    }

    fn limit(&mut self, reach: Reach) {
        let limit = ChangeSet {
            change_set_id: id("no reading"),
            authored_under: core_grant::fold::grants_of_holder(
                &self.p.grants,
                &self.p.holder("ann"),
            )
            .first()
            .copied(),
            change: GrantChange::Block(Limit {
                subject: self.p.holder("wonder"),
                reach,
                kind: LimitKind::Restrict {
                    removes: [powers::READ].into(),
                },
                expires: None,
            }),
        };
        self.p.fold("ann", limit.kind(), payload(&limit)).unwrap();
    }
}

fn made_row(made: &MadeRow, who: &str, place: Place) -> Batch {
    let key = RowKey::new(n("agentdef.made"), who.as_bytes().to_vec());
    Batch::new().put(Draft::in_form(key, n("agentdef.made"), place, made).unwrap())
}

#[test]
fn a_bound_resident_is_given_its_own_bound_version_its_document_and_its_labels_and_no_other_row() {
    let bed = Bed::new();
    let own = saved("wonder's", 1);
    assert_eq!(bed.given("wonder", bed.lab, own.all()), own.all());
    assert_eq!(bed.own(), [true; 3]);
    // A version that is not bound, another resident's definition and one nobody is bound to.
    let unbound = saved("wonder's", 2);
    let unbound = [&unbound.version, &unbound.labels, &unbound.labels];
    assert!(bed.given("wonder", bed.lab, unbound).is_empty());
    for other in ["neon's", "a template"] {
        let other = saved(other, 1);
        assert!(bed.given("wonder", bed.lab, other.all()).is_empty());
    }
    // Each is given its own.
    let theirs = saved("neon's", 1);
    assert_eq!(bed.given("neon", bed.speedups, theirs.all()), theirs.all());
    assert!(bed.given("neon", bed.speedups, own.all()).is_empty());

    // Whole tables: the three rows, the words of the one document, no note of the Owner's; and a search finds none.
    let read = bed.db.read(&bed.p);
    let view = bed
        .judged(&read, "wonder", "agentdef.get", bed.lab)
        .view(&read);
    let keys: BTreeSet<Vec<u8>> = view
        .scan(&TABLE_ENTITY, b"")
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    assert_eq!(keys, own.all().map(|key| key.key.clone()).into());
    assert_eq!(view.scan(&TABLE_DOCUMENT, b"").len(), 1);
    assert_eq!(
        view.scan(&TABLE_LINEAGE, b"").len(),
        1,
        "of its labels alone"
    );
    assert!(view.scan(&TABLE_RECORD, b"").is_empty());
}

#[test]
fn the_rows_are_given_to_the_body_of_agentdef_and_to_the_caller_alone() {
    let bed = Bed::new();
    let read = bed.db.read(&bed.p);
    let own = saved("wonder's", 1);
    let call = bed.judged(&read, "wonder", "agentdef.get", bed.lab);
    let given = |view: NarrowedView| {
        own.all()
            .into_iter()
            .filter(|key| view.get(key).is_some())
            .count()
    };
    let agentdef = || BodyOf::Pack(n("agentdef"));
    assert_eq!(given(call.view_of(&read, agentdef(), &[])), 3);
    // A body of the core's own narrows for itself by the caller's value, and is handed nothing for this.
    for body in [
        BodyOf::Core,
        BodyOf::Pack(n("notes")),
        BodyOf::Pack(n("mail")),
    ] {
        assert!(call.own_definition(&read, &body).is_none());
    }
    assert!(call.own_definition(&read, &agentdef()).is_some());
    assert_eq!(given(call.view_of(&read, BodyOf::Pack(n("notes")), &[])), 0);
    assert_eq!(
        given(
            bed.judged(&read, "wonder", "notes.list", bed.lab)
                .view(&read)
        ),
        0
    );
    // Anybody else the answer is shown to, or who stands on the way, has to hold the sight itself.
    let neon = bed.judged(&read, "neon", "agentdef.get", bed.speedups);
    assert_eq!(given(call.view_of(&read, agentdef(), &neon.readers)), 0);
    let mut for_another = bed.judged(&read, "wonder", "agentdef.get", bed.lab);
    for_another.power.holders.insert(0, bed.p.holder("neon"));
    for_another.readers.insert(0, neon.readers[0].clone());
    assert_eq!(given(for_another.view(&read)), 0);
}

#[test]
fn a_binding_counts_for_an_agent_as_a_resident_and_at_or_around_the_place_of_the_call() {
    let template = saved("a template", 1);
    let bound = |who: &str, resident: bool, at: fn(&Bed) -> Place| {
        let mut bed = Bed::new();
        let place = at(&bed);
        bed.bind(who, "a template", resident, place);
        bed.given(who, bed.lab, template.all()).len()
    };
    assert_eq!(bound("wonder", true, |_| world("a")), 3);
    assert_eq!(bound("wonder", true, |bed| bed.lab), 3);
    assert_eq!(
        bound("wonder", true, |bed| bed.speedups),
        0,
        "a binding at another project"
    );
    assert_eq!(
        bound("wonder", true, |_| world("b")),
        0,
        "a binding in another world"
    );
    assert_eq!(
        bound("wonder", false, |_| world("a")),
        0,
        "what was made is a run"
    );
    assert_eq!(bound("bob", true, |_| world("a")), 0, "no agent");

    // The definition's rows stand at the place of the call or around it too.
    for (place, count) in [
        (world("b"), 0),
        (Bed::new().speedups, 0),
        (Bed::new().lab, 3),
    ] {
        let mut bed = Bed::new();
        bed.save("elsewhere", 1, place);
        bed.bind("wonder", "elsewhere", true, world("a"));
        let rows = saved("elsewhere", 1);
        let read = bed.db.read(&bed.p);
        let view = bed
            .judged(&read, "wonder", "agentdef.get", bed.lab)
            .view(&read);
        let given = rows
            .all()
            .into_iter()
            .filter(|key| view.get(key).is_some())
            .count();
        assert_eq!(given, count, "{place:?}");
    }
}

#[test]
fn a_limit_that_takes_reading_away_takes_the_own_definition_with_it() {
    for (reach, given) in [
        (Reach::Vault, false),
        (Reach::At(world("a")), false),
        (Reach::At(Bed::new().lab), false),
        (Reach::At(Bed::new().speedups), true),
    ] {
        let mut bed = Bed::new();
        bed.limit(reach);
        assert_eq!(bed.own(), [given; 3], "{reach:?}");
    }
    // A Grant narrowed below the project takes nothing of what stands above it.
    let mut bed = Bed::new();
    let holder = bed.p.holder("wonder");
    let grant = core_grant::fold::grants_of_holder(&bed.p.grants, &holder)[0];
    let desk = Place {
        facet: Axis::One(id("a desk")),
        ..bed.lab
    };
    bed.p.narrow(grant, desk, powers::READ);
    assert_eq!(bed.own(), [true; 3]);
}

#[test]
fn what_memory_withholds_of_a_row_stays_withheld_from_its_resident() {
    let own = saved("wonder's", 1);
    let vault = world("a");
    let sealed = Lineage {
        sealed: Some(SealCause::SourceDropped),
        ..Lineage::default()
    };
    let from = |place: Place, level: u8| {
        let source = RowKey::new(TABLE_RECORD, b"a source".to_vec());
        let seen = SourceMark::Seen {
            place,
            written: Moment(5),
            level,
        };
        Lineage {
            written_from: [source.clone()].into(),
            sources: [(source, seen)].into(),
            ..Lineage::default()
        }
    };
    let unknown = {
        let source = RowKey::new(TABLE_RECORD, b"a source".to_vec());
        Lineage {
            written_from: [source.clone()].into(),
            sources: [(source, SourceMark::Unknown)].into(),
            ..Lineage::default()
        }
    };
    let changed = |change: &dyn Fn(&mut Bed)| {
        let mut bed = Bed::new();
        change(&mut bed);
        bed.own()
    };
    let speedups = Bed::new().speedups;
    // What the version's row, or the document's, is written from.
    for (lineage, kept) in [
        (from(vault, level::PRIVATE), true),
        (sealed.clone(), false),
        (from(vault, level::SENSITIVE), false),
        (from(vault, level::RESTRICTED), false),
        (from(speedups, level::PUBLIC), false),
        (from(world("b"), level::PUBLIC), false),
        (unknown, false),
    ] {
        let version = changed(&|bed| bed.put(lineage_draft(&own.version, vault, &lineage)));
        assert_eq!(version, [kept, true, true], "{lineage:?}");
        let document = changed(&|bed| bed.put(lineage_draft(&own.document, vault, &lineage)));
        assert_eq!(document, [true, kept, kept], "{lineage:?}");
        // One edit that is withheld takes the document with it: it is given whole or not at all.
        let edit = changed(&|bed| {
            let edit = bed.edit_of(&own.document);
            bed.put(lineage_draft(&edit, vault, &lineage));
        });
        assert!(edit[0] && edit[2] == kept, "{lineage:?}: {edit:?}");
    }
    // A mark that the row was deleted, named holders, named readers, a higher band.
    let kind = n("agentdef.definition");
    let deleted = changed(&|bed| bed.put(delete_mark(&own.version, kind.clone(), vault, 20)));
    assert_eq!(deleted, [false, true, true]);
    let held_by = changed(&|bed| bed.put(held(&own.document, vault, &["somebody else"])));
    assert_eq!(held_by, [true, false, false]);
    for (named, kept) in [("ann", false), ("wonder", true)] {
        let readers = changed(&|bed| {
            let reader = bed.p.person(named).0;
            bed.rewrite(&own.version, |draft| {
                draft.readers = Some(Readers::named([reader]))
            });
        });
        assert_eq!(readers, [kept, true, true], "{named}");
    }
    for (band, kept) in [
        (level::PUBLIC, true),
        (level::SENSITIVE, false),
        (level::RESTRICTED, false),
        (level::SEALED, false),
    ] {
        let raised = changed(&|bed| {
            let row = bed.db.store.snapshot().get(&own.version).unwrap();
            let mut body: EntityBody = row.read().unwrap();
            body.level = band;
            bed.put(Draft::of(
                own.version.clone(),
                row.kind.clone(),
                row.place,
                &body,
            ));
        });
        assert_eq!(raised, [kept, true, true], "{band}");
    }
    // A row under the version's own key that is of another kind is no version.
    let other = changed(&|bed| {
        let row = bed.db.store.snapshot().get(&own.version).unwrap();
        let mut body: EntityBody = row.read().unwrap();
        body.kind = n("agentdef.document");
        bed.put(Draft::of(
            own.version.clone(),
            body.kind.clone(),
            row.place,
            &body,
        ));
    });
    assert_eq!(other, [false, true, true]);
}

impl Bed {
    /// A save of wonder's definition made on `on`, whatever was saved since: words of its own in the text, and a block
    /// of its own in the layout. It answers the cut as the machine that made it had it: without what stood beside.
    fn save_on(&mut self, on: &Frontiers, words: &str, when: u64) -> Frontiers {
        let line = DocumentId::head(document_id(&id("wonder's")));
        let kind = self
            .db
            .tables
            .kinds
            .get(&n("agentdef.document"))
            .unwrap()
            .clone();
        let cx = human_write(self.db.owner.0, when);
        let view = self.db.store.snapshot();
        let read = core_memory::text_ops::read_at(&view, line, Some(&on.text)).unwrap();
        let stood = core_memory::text_ops::read_at(&view, line, None)
            .unwrap()
            .version;
        let laid = core_memory::layout_ops::layout_now(&view, &kind, line).unwrap();
        let stood = [stood.heads, laid.unwrap_or_default().heads].concat();
        let alone = |version: core_rows::document::Version| {
            let new = version
                .heads
                .into_iter()
                .filter(|head| !stood.contains(head));
            core_rows::document::Version::of(new)
        };
        let change = TextChange {
            from: read.cursor(0),
            to: read.cursor(0),
            insert: words.into(),
        };
        let edit = core_memory::edit_text(
            &view,
            &kind,
            &cx,
            line,
            &on.text,
            vec![change],
            Source::UserStated,
            &[],
        );
        let (text, batch) = edit.unwrap();
        self.db.apply_at(batch, "its words", when);
        let view = self.db.store.snapshot();
        let at = ChildPlace {
            parent: ContainerId::root(line.entity),
            after: None,
        };
        let edit = core_memory::layout_ops::edit_layout(
            &view,
            &kind,
            &cx,
            line,
            &on.layout,
            vec![LayoutChange::Insert { at }],
            Source::UserStated,
            &[],
        );
        let (layout, batch) = edit.unwrap();
        self.db.apply_at(batch, "its block", when);
        Frontiers::of(&alone(layout), &alone(text))
    }
}

/// Two machines each saved the version wonder is bound to, and a later version was saved on both of them: the door to
/// Memory gives the cut of the binding and no other, and who holds the reading of the vault is given every one.
#[test]
fn a_document_held_by_the_binding_alone_is_read_at_the_bound_cut_and_at_no_other() {
    let mut bed = Bed::new();
    let line = DocumentId::head(document_id(&id("wonder's")));
    let first = core_memory::text_ops::read_at(&bed.db.store.snapshot(), line, None).unwrap();
    let first = Frontiers::of(&Default::default(), &first.version);
    let bound = bed.save_on(&first, "bound. ", 21);
    let beside = bed.save_on(&first, "beside. ", 22);
    let both = Frontiers::of(
        &core_rows::document::Version::of([&bound, &beside].map(|cut| cut.layout.heads[0])),
        &core_rows::document::Version::of([&bound, &beside].map(|cut| cut.text.heads[0])),
    );
    let later = bed.save_on(&both, "later. ", 23);
    let made = made_of(id("wonder's"), 1, bed.p.person("wonder").0, true);
    let made = made_row(&made_at(made, bound.clone()), "wonder", world("a"));
    bed.db.apply(made, "the binding at its cut");

    let kind = bed
        .db
        .tables
        .kinds
        .get(&n("agentdef.document"))
        .unwrap()
        .clone();
    let texts = |bed: &Bed| {
        let read = bed.db.read(&bed.p);
        let view = bed
            .judged(&read, "wonder", "agentdef.get", bed.lab)
            .view(&read);
        let memory = view.memory();
        let of = |cut: Option<&Frontiers>, line| {
            let text = memory.read_at(&view, line, cut.map(|cut| &cut.text));
            let layout = memory.read_layout(&view, &kind, line, cut.map(|cut| &cut.layout), None);
            let refusal = layout.as_ref().err().map(|no| no.word.to_string());
            assert!(refusal.is_none_or(|word| word == core_memory::words::NOT_SHOWN.as_str()));
            (text.map(|text| text.text), layout.is_ok())
        };
        let cuts = [&bound, &beside, &both, &later].map(|cut| of(Some(cut), line));
        let fork = DocumentId {
            fork: bound.text.heads.first().copied(),
            ..line
        };
        let fork = of(Some(&bound), fork);
        let live = [
            memory.read_document(&view, line.entity).is_some(),
            of(None, line).0.is_some(),
            of(None, line).1,
            memory.document_edited(&view, line.entity).is_some(),
            memory.document_authorship(&view, line.entity).is_some(),
            memory.head_edited(&view, line.entity).0.is_some(),
            memory.head_edited(&view, line.entity).1.is_some(),
            memory.layout_now(&view, &kind, line).is_ok(),
            memory
                .version_written(&view, &Batch::new(), line.entity)
                .is_some(),
            memory.read_many_at(&view, &[(line, None)])[0].is_some(),
        ];
        (cuts, live, fork)
    };
    let (cuts, live, fork) = texts(&bed);
    assert_eq!(cuts[0], (Some(format!("bound. {WORDS}")), true));
    assert_eq!(cuts[1..], [(None, false), (None, false), (None, false)]);
    assert_eq!(live, [false; 10]);
    assert_eq!(fork, (None, false), "another line of the document");

    // The reading of the vault, which the binding takes nothing from.
    bed.p.give(
        bed.p.holder("wonder"),
        &[powers::READ],
        Reach::At(world("a")),
    );
    let (cuts, live, _) = texts(&bed);
    assert_eq!(cuts[0], (Some(format!("bound. {WORDS}")), true));
    assert_eq!(cuts[1], (Some(format!("beside. {WORDS}")), true));
    let later = cuts[3].0.as_deref().unwrap();
    assert!(
        ["bound. ", "beside. ", "later. "]
            .iter()
            .all(|words| later.contains(words))
    );
    assert!(cuts.iter().all(|(_, layout)| *layout));
    assert_eq!(live, [true; 10]);

    // A binding from before its definition had a document names no cut of it, and is given none.
    let mut bed = Bed::new();
    let first = bed.save_on(&first, "after it. ", 21);
    let read = bed.db.read(&bed.p);
    let view = bed
        .judged(&read, "wonder", "agentdef.get", bed.lab)
        .view(&read);
    let memory = view.memory();
    for at in [None, Some(&first.text)] {
        assert!(memory.read_at(&view, line, at).is_none());
    }
}
