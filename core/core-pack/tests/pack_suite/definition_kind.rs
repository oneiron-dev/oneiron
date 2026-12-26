//! Definitions: the kinds of them a pack declares, and what a call, an agent and a preset make of
//! one together (row `definition-kinds-and-block-fields`).
//!
//! Every vault here is one test's own, in memory: written through the real Store, and read and
//! changed by Memory's own moves, handed to the shared operations as the core hands them to a body.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::schedule::ArgSource;
use core_memory::layout_ops::KIND_LAYOUT_OP;
use core_memory::narrowed::{ScopeSeal, ScopedMemory};
use core_memory::{SideRows, entity_key};
use core_pack::{declaration_part, first_commit, install, read_row, validate, words};
use core_pack_api::definition::*;
use core_pack_api::{Declaration, FileDecl, FormNames, FormWalker, VerbDecl, named_by};
use core_rows::document::{DocumentId, TextChange};
use core_rows::layout::DocumentLayout;
use core_rows::memory::{
    MemoryCalls, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_rows::scope::{Location, Moment, Place, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::{Batch, Change as Commit, DocumentForm, KindDecl, Shape, Stamp, View, Want};
use core_store::{Store, WriteHandle};
use proptest::prelude::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::num::NonZeroU64;

const START: Name = Name::new("desk.start");
const BOARD: Name = Name::new("desk.board");
const EVERY_KIND: [BlockKind; 4] = [
    BlockKind::Text,
    BlockKind::Query,
    BlockKind::Program,
    BlockKind::Reference,
];

// ---------------------------------------------------------------------------------------------
// The pack, the vault and the definitions of the tests
// ---------------------------------------------------------------------------------------------

fn tree(name: Name) -> KindDecl {
    let shape = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    KindDecl::new(name, TABLE_ENTITY, shape).laid_out_as(DocumentLayout::Tree)
}

/// A pack that understands two kinds of definition, one of them with every kind of block.
fn desk() -> Declaration {
    let mut desk = Declaration::new(Name::new("desk"), declaration_part().version);
    desk.kinds = vec![tree(START), tree(BOARD)];
    desk.definitions = vec![
        DefinitionDecl::new(START, &EVERY_KIND),
        DefinitionDecl::new(BOARD, &[BlockKind::Text, BlockKind::Query]),
    ];
    desk
}

fn ann() -> Id {
    Id::of(Purpose::new("test.definition_kind"), &[b"ann"])
}

fn room() -> Place {
    Place::whole_world(ann())
}

/// Ann, as a reader who sees up to `floor`.
fn reader(floor: u8) -> ReaderScope {
    let sights = vec![Sight {
        place: room(),
        window: Window::ALWAYS,
        floor,
    }];
    ReaderScope::sealed(ScopeValue {
        reader: ann(),
        at: Moment(9_000),
        sights,
    })
}

/// Memory as a body of a reader who sees up to `floor` is handed it.
fn memory(floor: u8) -> ScopedMemory<'static> {
    ScopedMemory::for_reader(reader(floor))
}

struct Vault {
    store: Store,
    hand: WriteHandle,
    /// The recording clock: every write is one later than the one before.
    now: u64,
}

impl Vault {
    fn new() -> Vault {
        let (store, hand) = Store::open_in_memory();
        Vault {
            store,
            hand,
            now: 1_000,
        }
    }

    fn cx(&self) -> WriteContext {
        let writer = Writer {
            id: ann(),
            class: WriterClass::Human,
        };
        WriteContext {
            writer,
            at: Moment(self.now),
        }
    }

    fn apply(&mut self, batch: Batch) {
        let (who, when) = (ann(), Moment(self.now));
        let stamp = Stamp {
            who,
            when,
            basis: who,
            machine: who,
        };
        self.hand
            .apply(Commit::from_batch(batch, &stamp))
            .expect("the batch lands");
        self.now += 1;
    }

    /// The line of a new, empty definition of the band `level`, with `text` as its text document.
    fn line(&mut self, name: &str, level: u8, text: &str) -> DocumentId {
        let new = NewEntity {
            origin: format!("act-1/{name}").into_bytes(),
            place: room(),
            label: name.to_string(),
            fields: BTreeMap::new(),
            level,
            document: Some(text.to_string()),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let put =
            memory(level::SEALED).put_entity(&self.store.snapshot(), &tree(START), &self.cx(), new);
        let (entity, batch) = put.expect("the entity is put");
        self.apply(batch);
        DocumentId::head(entity)
    }

    fn read(&self, line: DocumentId, at: Option<&Frontiers>) -> Definition {
        let (memory, view) = (memory(level::SEALED), self.store.snapshot());
        let reader = DefinitionReader {
            memory: &memory,
            view: &view,
        };
        reader.read(&START, line, at).expect("the definition reads")
    }

    /// Writes what `plan` answers of a writer on the vault as it stands, and counts the operations
    /// on a layout in it.
    fn write<T>(
        &mut self,
        plan: impl FnOnce(&DefinitionWriter<'_>) -> Result<(T, Batch), DefinitionError>,
    ) -> Result<(T, usize), DefinitionError> {
        let (made, batch) = {
            let (memory, view) = (memory(level::SEALED), self.store.snapshot());
            let (kind, cx) = (tree(START), self.cx());
            let writer = DefinitionWriter {
                memory: &memory,
                view: &view,
                kind: &kind,
                blocks: &EVERY_KIND,
                cx: &cx,
                source: Source::UserStated,
                written_from: &[],
            };
            plan(&writer)?
        };
        let puts = batch.wants.iter().filter(|want| match want {
            Want::Put(draft) => draft.kind == KIND_LAYOUT_OP,
            _ => false,
        });
        let operations = puts.count();
        if !batch.is_empty() {
            self.apply(batch);
        }
        Ok((made, operations))
    }

    /// The definition on `line` made into `blocks`, read back as it stands.
    fn save(&mut self, line: DocumentId, blocks: &[Block]) -> Definition {
        let on = self.read(line, None);
        let (cut, _) = self
            .write(|writer| writer.save(&on, blocks))
            .expect("it is saved");
        let saved = self.read(line, None);
        assert_eq!(
            saved.cut, cut,
            "a write answers the cut the line then stands at"
        );
        saved
    }

    /// `edits` made on `on`, read at the cut they answer, and how many operations they took.
    fn edit(&mut self, on: &Definition, edits: &[Edit]) -> (Definition, usize) {
        let edited = self.write(|writer| writer.edit(on, edits));
        let (cut, operations) = edited.expect("the edits hold");
        (self.read(cut.line, Some(&cut.at)), operations)
    }

    /// The plan of `layers` for a reader who sees up to `floor`.
    fn plan(&self, layers: &Layers<'_>, room: &Room, floor: u8) -> ViewPlan {
        let (memory, view) = (memory(floor), self.store.snapshot());
        let reader = DefinitionReader {
            memory: &memory,
            view: &view,
        };
        resolve(layers, room, &|to| reader.follow(to)).expect("the plan is made")
    }

    /// The plan of `child`, an agent's, over the preset it was made from.
    fn child_over(&self, parent: &Definition, child: &Definition) -> ViewPlan {
        let parent = Made::alone(parent);
        let agent = Some(Made {
            definition: child,
            parent: Some(&parent),
        });
        let layers = Layers {
            preset: Some(parent),
            agent,
            ..Layers::default()
        };
        self.plan(&layers, &Room::default(), level::SEALED)
    }
}

fn text(id: &str, words: &str) -> Block {
    Block::new(id, BlockKind::Text).with(FieldValue::Text(words.to_string()))
}

/// What a pack ships: a zone with a query, a text and a zone of its own in it, and a text after it.
fn morning() -> Vec<Block> {
    vec![
        Block::whole().with(FieldValue::Total(Size::Tokens(60_000))),
        Block::new_zone("day").with(FieldValue::Placement(Placement::Tail)),
        Block::new("notes", BlockKind::Query)
            .within("day")
            .with(FieldValue::Read(Name::new("desk.notes.read")))
            .with(FieldValue::Args(vec![ArgSource::Place]))
            .with(FieldValue::Rows(20))
            .with(FieldValue::Folded(true))
            .with(FieldValue::Size(Size::Tokens(900))),
        text("welcome", "Good morning.").within("day"),
        Block::new_zone("later").within("day"),
        text("rules", "Be brief.").with(FieldValue::Size(Size::Tokens(300))),
    ]
}

fn block<'p>(plan: &'p ViewPlan, id: &str) -> &'p PlannedBlock {
    let ids = |block: &&PlannedBlock| block.path.last() == Some(&BlockId::from(id));
    plan.blocks
        .iter()
        .find(ids)
        .expect("the plan holds the block")
}

fn path(ids: &[&str]) -> Vec<BlockId> {
    ids.iter().map(|id| BlockId::from(*id)).collect()
}

fn said(layer: Layer, by: Option<&Definition>, at: &[&str]) -> Origin {
    let cut = by.map(|definition| definition.cut.clone());
    Origin::Said(SaidAt {
        layer,
        cut,
        path: path(at),
    })
}

fn rows_of(block: &PlannedBlock) -> Option<u64> {
    match &block.source {
        BlockSource::Query(query) => query.rows,
        other => panic!("a query was planned as {other:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// What a pack declares
// ---------------------------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// One declaration has one pin, in whatever order its kinds, its definitions and their block
    /// kinds were written, and the pinned bytes and the JSON of it read back as the same.
    #[test]
    fn a_pin_does_not_hang_on_the_order_a_definition_was_declared_in(
        kinds in Just(desk().kinds).prop_shuffle(),
        definitions in Just(desk().definitions).prop_shuffle(),
        blocks in Just(EVERY_KIND.to_vec()).prop_shuffle(),
    ) {
        let mut written = Declaration { kinds, definitions, ..desk() };
        let start = written.definitions.iter_mut().find(|definition| definition.kind == START);
        start.expect("the pack declares it").blocks = blocks;
        let hash = written.content_hash();
        prop_assert_eq!(&hash, &desk().content_hash());
        let read = Declaration::decode_pinned(&written.encode(), &hash).expect("the pin holds");
        let as_json = serde_json::to_value(&read).expect("a declaration has a JSON");
        prop_assert_eq!(&as_json["definitions"], &json!([
            { "kind": "desk.board", "blocks": ["query", "text"] },
            { "kind": "desk.start", "blocks": ["program", "query", "reference", "text"] },
        ]));
        let again: Declaration = serde_json::from_value(as_json).expect("its JSON reads");
        prop_assert_eq!(again.content_hash(), hash);
    }
}

#[test]
fn an_installed_pack_says_which_definitions_it_understands() {
    let mut vault = Vault::new();
    vault.apply(first_commit(&declaration_part(), room()).expect("the first commit"));
    let (_, batch) = install(&vault.store.snapshot(), &desk(), room()).expect("the pack installs");
    vault.apply(batch);
    let row = read_row(&vault.store.snapshot(), &Name::new("desk")).expect("the row reads");
    let (_, row) = row.expect("the pack has a row");
    let pin = row.pin_in_force().expect("one declaration is in force");
    let in_force = row.declaration(&pin.hash).expect("its bytes are held");
    let start = in_force.definition(&START).expect("it understands a start");
    let by_name = [
        BlockKind::Program,
        BlockKind::Query,
        BlockKind::Reference,
        BlockKind::Text,
    ];
    assert_eq!(start.blocks, by_name);
    assert_eq!(in_force.definition(&Name::new("desk.note")), None);
}

/// A declaration that names no definition has the bytes it had before the field existed, in the
/// stored form and in the positional one, and names the same forms with it as without.
#[test]
fn a_declaration_without_definitions_keeps_its_bytes_and_its_forms() {
    let (input, output) = (Name::new("desk.form.sparse"), Name::new("desk.form.plan"));
    let read = VerbDecl::read(Name::new("desk.view.read"), input.clone(), output.clone());
    let with = Declaration {
        verbs: vec![read],
        ..desk()
    };
    let without = Declaration {
        definitions: Vec::new(),
        ..with.clone()
    };
    let key = b"definitions";
    assert!(
        !without
            .encode()
            .windows(key.len())
            .any(|bytes| bytes == key)
    );
    assert!(with.encode().windows(key.len()).any(|bytes| bytes == key));

    let positional = postcard::to_allocvec(&with).expect("a declaration has positional bytes");
    let before = postcard::to_allocvec(&without).expect("and so has one without");
    let added = postcard::to_allocvec(&with.definitions).expect("and a list of definitions");
    assert_eq!(
        positional,
        [before, added].concat(),
        "the field comes last, and adds only itself"
    );

    let mut walked = FormNames::default();
    walked.form::<Sparse>(input);
    walked.form::<ViewPlan>(output);
    assert_eq!(walked.against(&with), Ok(2));
    assert_eq!(named_by(&with), named_by(&without));
}

#[test]
fn a_definition_is_kept_as_a_tree_of_its_packs_own_and_names_declared_files() {
    let mut whole = desk();
    whole.files = vec![
        FileDecl::of("presets/day.json", b"{}"),
        FileDecl::of("policy/words.txt", b"casino"),
    ];
    whole.definitions[0].presets = vec!["presets/day.json".to_string()];
    whole.definitions[0].policy = vec![PolicyDecl {
        name: Name::new("desk.screened_words"),
        file: "policy/words.txt".to_string(),
        owner_only: true,
    }];
    validate(&whole).expect("a preset and an Owner-only list hold together");

    type Fault = (&'static str, fn(&mut Declaration), Name);
    let faults: [Fault; 13] = [
        (
            "a kind of another pack",
            |d| d.definitions[0].kind = Name::new("mail.start"),
            words::NOT_UNDER_OWN_NAME,
        ),
        (
            "a kind nobody declares",
            |d| d.definitions[0].kind = Name::new("desk.note"),
            words::UNKNOWN_REFERENCE,
        ),
        (
            "no layout",
            |d| d.kinds[0].document_layout = None,
            words::DOCUMENT_LAYOUT_UNFIT,
        ),
        (
            "another layout",
            |d| d.kinds[0].document_layout = Some(DocumentLayout::Map),
            words::DOCUMENT_LAYOUT_UNFIT,
        ),
        (
            "a plain table",
            |d| d.kinds[0] = KindDecl::new(START, START, Shape::Table),
            words::DOCUMENT_LAYOUT_UNFIT,
        ),
        (
            "one kind in two records",
            |d| d.definitions[1].kind = START,
            words::DECLARED_TWICE,
        ),
        (
            "a block kind twice",
            |d| d.definitions[0].blocks.push(BlockKind::Text),
            words::DECLARED_TWICE,
        ),
        (
            "a preset twice",
            |d| {
                d.definitions[0]
                    .presets
                    .push("presets/day.json".to_string())
            },
            words::DECLARED_TWICE,
        ),
        (
            "a preset that is no declared file",
            |d| d.definitions[0].presets = vec!["presets/night.json".to_string()],
            words::FILE_NOT_DECLARED,
        ),
        (
            "a policy twice",
            |d| d.definitions[1].policy = d.definitions[0].policy.clone(),
            words::DECLARED_TWICE,
        ),
        (
            "a policy of another pack",
            |d| d.definitions[0].policy[0].name = Name::new("mail.words"),
            words::NOT_UNDER_OWN_NAME,
        ),
        (
            "a policy that is no declared file",
            |d| d.definitions[0].policy[0].file = "policy/none.txt".to_string(),
            words::FILE_NOT_DECLARED,
        ),
        (
            "a file taken away",
            |d| d.files.clear(),
            words::FILE_NOT_DECLARED,
        ),
    ];
    for (what, break_it, word) in faults {
        let mut broken = whole.clone();
        break_it(&mut broken);
        let refused = validate(&broken).expect_err(what);
        assert_eq!(refused.word, word, "{what}: {}", refused.why);
    }
    let unknown = json!({ "kind": "desk.start", "blocks": ["video"] });
    let unknown = serde_json::from_value::<DefinitionDecl>(unknown);
    assert!(
        unknown.is_err(),
        "a block kind this build does not know does not read"
    );
}

// ---------------------------------------------------------------------------------------------
// A child, its parent and the exact versions of both
// ---------------------------------------------------------------------------------------------

/// The row's first proof: one field changed by its block's id is one operation; the two exact cuts
/// compare as that change alone; and the child over its pinned parent says where each field comes
/// from, with a digest that the same moves in another vault make again.
#[test]
fn a_child_changes_one_field_and_every_field_says_where_it_comes_from() {
    let made = || {
        let mut vault = Vault::new();
        let line = vault.line("morning", level::PRIVATE, "");
        let parent = vault.save(line, &morning());
        let fewer = Edit::Set {
            block: "notes".into(),
            value: FieldValue::Rows(3),
        };
        let (child, operations) = vault.edit(&parent, &[fewer]);
        assert_eq!(
            operations, 1,
            "one field is one operation, and no default is copied"
        );
        (vault, parent, child)
    };
    let (vault, parent, child) = made();
    let (before, after) = (Some(FieldValue::Rows(20)), Some(FieldValue::Rows(3)));
    let what = Changed::Field {
        field: Field::Rows,
        before,
        after,
    };
    let told = compare(&parent, &child);
    assert_eq!((&told.from, &told.to), (&parent.cut, &child.cut));
    assert_eq!(
        told.changes,
        [Change {
            block: "notes".into(),
            what
        }]
    );
    let pinned = vault.read(parent.cut.line, Some(&parent.cut.at));
    assert_eq!(pinned, parent, "the pinned parent reads as it did");
    assert_eq!(pinned.blocks, morning());

    let plan = vault.child_over(&parent, &child);
    let notes = block(&plan, "notes");
    assert_eq!(notes.path, path(&["day", "notes"]));
    assert_eq!(rows_of(notes), Some(3));
    let at = ["day", "notes"];
    let from = |field| &notes.reasons[&field].from;
    assert_eq!(*from(Field::Rows), said(Layer::Agent, Some(&child), &at));
    assert_eq!(*from(Field::Read), said(Layer::Preset, Some(&parent), &at));
    assert_eq!(
        *from(Field::Placement),
        said(Layer::Preset, Some(&parent), &["day"])
    );
    assert_eq!(*from(Field::When), Origin::Default);
    let order: Vec<_> = plan.blocks.iter().map(|block| block.path.clone()).collect();
    let prefix_then_tail = [path(&["rules"]), path(&at), path(&["day", "welcome"])];
    assert_eq!(order, prefix_then_tail);

    let (elsewhere, its_parent, its_child) = made();
    assert_eq!(
        elsewhere.child_over(&its_parent, &its_child).digest,
        plan.digest
    );
    let unchanged = vault.child_over(&parent, &parent);
    assert_ne!(unchanged.digest, plan.digest, "another cut, another digest");
    let walked = postcard::to_allocvec(&plan).expect("a plan has a positional form");
    assert_eq!(postcard::from_bytes::<ViewPlan>(&walked), Ok(plan));
}

/// Two changes made on one version stand side by side: the cut names both heads, and two layers
/// made from that version each say only their own change, so neither hides the other's.
#[test]
fn two_children_of_one_version_hide_nothing_of_each_other() {
    let mut vault = Vault::new();
    let line = vault.line("morning", level::PRIVATE, "");
    let parent = vault.save(line, &morning());
    let fewer = Edit::Set {
        block: "notes".into(),
        value: FieldValue::Rows(3),
    };
    let open = Edit::Set {
        block: "notes".into(),
        value: FieldValue::Folded(false),
    };
    let shorter = FieldValue::Size(Size::Tokens(50));
    let shorter = Edit::Set {
        block: "rules".into(),
        value: shorter,
    };
    let (agents, _) = vault.edit(&parent, &[fewer, shorter]);
    let (templates, _) = vault.edit(&parent, &[open]);

    let both = vault.read(line, None);
    let layout = &both.cut.at.layout;
    assert_eq!(
        (layout.heads.len(), layout.pin()),
        (2, None),
        "one pin does not name the cut"
    );
    assert_eq!(vault.read(line, Some(&both.cut.at)), both, "both heads do");

    let (without_rules, _) = vault.edit(
        &both,
        &[Edit::Remove {
            block: "rules".into(),
        }],
    );
    let made_from = Made::alone(&parent);
    let made = |definition| {
        Some(Made {
            definition,
            parent: Some(&made_from),
        })
    };
    let layers = Layers {
        preset: Some(Made::alone(&without_rules)),
        agent: made(&agents),
        template: made(&templates),
        call: Sparse::default(),
    };
    let plan = vault.plan(&layers, &Room::default(), level::SEALED);
    let notes = block(&plan, "notes");
    let at = ["day", "notes"];
    assert_eq!((rows_of(notes), notes.folded), (Some(3), false));
    assert_eq!(
        notes.reasons[&Field::Rows].from,
        said(Layer::Agent, Some(&agents), &at)
    );
    assert_eq!(
        notes.reasons[&Field::Folded].from,
        said(Layer::Template, Some(&templates), &at)
    );
    let gone = LeftOut {
        path: path(&["rules"]),
        field: Some(Field::Size),
        from: said(Layer::Agent, Some(&agents), &["rules"]),
        why: WhyLeftOut::NoSuchBlock,
    };
    assert_eq!(
        plan.left_out,
        [gone],
        "a change of a block the preset took out is named"
    );
}

/// What a comparison tells, in the order of the ids and then of the fields' names.
#[test]
fn a_comparison_names_each_block_by_its_id_and_then_each_field_by_its_name() {
    let mut vault = Vault::new();
    let line = vault.line("morning", level::PRIVATE, "");
    let before = vault.save(line, &morning());
    let edits = [
        Edit::Move {
            block: "welcome".into(),
            zone: "later".into(),
            after: None,
        },
        Edit::Set {
            block: "notes".into(),
            value: FieldValue::Size(Size::Tokens(1)),
        },
        Edit::Set {
            block: "notes".into(),
            value: FieldValue::Args(Vec::new()),
        },
        Edit::Clear {
            block: "notes".into(),
            field: Field::Folded,
        },
        Edit::Remove {
            block: "rules".into(),
        },
        Edit::Put {
            block: text("all", "Hello."),
            after: Some("day".into()),
        },
    ];
    let (after, _) = vault.edit(&before, &edits);
    assert_eq!(
        after.node(&"welcome".into()),
        before.node(&"welcome".into()),
        "a move keeps it"
    );
    let field = |field, before, after| Changed::Field {
        field,
        before,
        after,
    };
    let size = |tokens| Some(FieldValue::Size(Size::Tokens(tokens)));
    let (args, none) = (vec![ArgSource::Place], Vec::new());
    let (args, none) = (Some(FieldValue::Args(args)), Some(FieldValue::Args(none)));
    let from = Spot {
        zone: "day".into(),
        after: Some("notes".into()),
    };
    let to = Spot {
        zone: "later".into(),
        after: None,
    };
    let told: Vec<(&str, Changed)> = vec![
        ("all", Changed::Added(text("all", "Hello."))),
        ("notes", field(Field::Args, args, none)),
        (
            "notes",
            field(Field::Folded, Some(FieldValue::Folded(true)), None),
        ),
        ("notes", field(Field::Size, size(900), size(1))),
        (
            "rules",
            Changed::Removed(before.block(&"rules".into()).expect("it stood").clone()),
        ),
        ("welcome", Changed::Moved { from, to }),
    ];
    let told = told.into_iter().map(|(block, what)| Change {
        block: block.into(),
        what,
    });
    assert_eq!(
        compare(&before, &after).changes,
        told.collect::<Vec<Change>>()
    );
    assert!(
        Field::ALL.map(Field::name).is_sorted(),
        "fields stand in the order of their names"
    );
}

/// The words of a block that follows a run of the definition's text change with that text, and a
/// line opened at a cut starts with the words of the cut.
#[test]
fn a_block_follows_its_run_of_the_text_and_a_fork_starts_at_the_cut() {
    let mut vault = Vault::new();
    let line = vault.line("morning", level::PRIVATE, "Be kind. Be brief.");
    let empty = vault.read(line, None);
    let head = memory(level::SEALED).read_at(&vault.store.snapshot(), line, None);
    let head = head.expect("the text reads");
    let run = TextRun {
        from: head.cursor(0),
        to: head.cursor(8),
    };
    let tone = Block::new("tone", BlockKind::Text);
    let put = Edit::Put {
        block: tone,
        after: None,
    };
    let (before, _) = vault.edit(
        &empty,
        &[
            put,
            Edit::Hold {
                block: "tone".into(),
                run,
            },
        ],
    );

    let (from, to) = (head.cursor(3), head.cursor(7));
    let gentle = vec![TextChange {
        from,
        to,
        insert: "gentle".to_string(),
    }];
    let (_, batch) = memory(level::SEALED)
        .edit(
            &vault.store.snapshot(),
            &tree(START),
            &vault.cx(),
            line,
            &head.version,
            gentle,
            Source::UserStated,
            &[],
        )
        .expect("the text is edited");
    vault.apply(batch);
    let after = vault.read(line, None);
    let words = |words: &str| Some(FieldValue::Text(words.to_string()));
    let (kind, gentle) = (words("Be kind."), words("Be gentle."));
    let what = Changed::Field {
        field: Field::Text,
        before: kind,
        after: gentle,
    };
    assert_eq!(
        compare(&before, &after).changes,
        [Change {
            block: "tone".into(),
            what
        }]
    );
    assert_eq!(
        after.cut.at.layout, before.cut.at.layout,
        "the tree itself did not change"
    );
    assert_eq!(
        vault.read(line, Some(&before.cut.at)),
        before,
        "the cut keeps its words"
    );

    let (fork, _) = vault
        .write(|writer| writer.fork_at(&before.cut))
        .expect("the fork opens");
    assert!(
        fork.entity == line.entity && fork.fork.is_some(),
        "a line of the same definition"
    );
    let forked = memory(level::SEALED).read_at(&vault.store.snapshot(), fork, None);
    assert_eq!(forked.expect("the fork reads").text, "Be kind. Be brief.");
}

#[test]
fn an_edit_that_does_not_hold_is_refused_before_anything_is_written() {
    let mut vault = Vault::new();
    let line = vault.line("morning", level::PRIVATE, "");
    let on = vault.save(line, &morning());
    let new = || Block::new("new", BlockKind::Text);
    let (block, field) = (BlockId::from("rules"), Field::Rows);
    let faults = [
        (
            Edit::Set {
                block: "gone".into(),
                value: FieldValue::Rows(1),
            },
            DefinitionError::NoSuchBlock("gone".into()),
        ),
        (
            Edit::Put {
                block: Block::new("rules", BlockKind::Text),
                after: None,
            },
            DefinitionError::IdTwice("rules".into()),
        ),
        (
            Edit::Put {
                block: new().within("rules"),
                after: None,
            },
            DefinitionError::NoPlace("new".into()),
        ),
        (
            Edit::Put {
                block: new(),
                after: Some("notes".into()),
            },
            DefinitionError::NoPlace("new".into()),
        ),
        (
            Edit::Move {
                block: "day".into(),
                zone: "later".into(),
                after: None,
            },
            DefinitionError::NoPlace("day".into()),
        ),
        (
            Edit::Set {
                block: "rules".into(),
                value: FieldValue::Rows(1),
            },
            DefinitionError::NoSuchField { block, field },
        ),
    ];
    for (edit, why) in faults {
        let refused = vault.write(|writer| writer.edit(&on, std::slice::from_ref(&edit)));
        assert_eq!(
            refused.expect_err("the edit does not hold"),
            why,
            "{edit:?}"
        );
    }
    let query = Edit::Put {
        block: Block::new("new", BlockKind::Query),
        after: None,
    };
    let refused = vault.write(|writer| {
        let of_text = DefinitionWriter {
            blocks: &[BlockKind::Text],
            ..*writer
        };
        of_text.edit(&on, &[query])
    });
    let (block, kind) = (BlockId::from("new"), BlockKind::Query);
    assert_eq!(
        refused.expect_err("not read"),
        DefinitionError::KindNotRead { block, kind }
    );
    assert_eq!(vault.read(line, None), on);
}

// ---------------------------------------------------------------------------------------------
// A save from a row of its own act, and two made at one moment
// ---------------------------------------------------------------------------------------------

impl Vault {
    /// `blocks`, and what the pack keeps of them, saved from a row that the same act puts: made on `on`, or (`None`) as
    /// the first of a new definition. Answers the cut it made and all that the act wrote.
    fn save_from_a_row(
        &mut self,
        on: Option<&Definition>,
        blocks: &[Block],
        kept: &Kept,
    ) -> (Cut, Batch) {
        let new = |origin: String| NewEntity {
            origin: origin.into_bytes(),
            place: room(),
            label: "note".to_string(),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            document: None,
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let (cut, all) = {
            let (view, kind, cx) = (self.store.snapshot(), tree(START), self.cx());
            let (side, pack) = (SideRows(&view), Name::new("desk"));
            let memory = ScopedMemory::for_reader_with_side_rows(reader(level::SEALED), side, pack);
            let row = new(format!("act-{}/row", self.now));
            let row = memory.put_entity(&view, &kind, &cx, row);
            let (row, batch) = row.expect("the row of the act");
            let writer = DefinitionWriter {
                memory: &memory,
                view: &view,
                kind: &kind,
                blocks: &EVERY_KIND,
                cx: &cx,
                source: Source::UserStated,
                written_from: &[entity_key(row)],
            };
            let save = DefinitionSave {
                writer,
                batch: &batch,
            };
            let made = match on {
                Some(on) => save.save(on, blocks, kept),
                None => save.first(new("desk/line".to_string()), blocks, kept),
            };
            let (cut, saved) = made.expect("it is saved");
            (cut, batch.clone().and(saved))
        };
        self.apply(all.clone());
        (cut, all)
    }
}

/// Every row of `batch` that `to` has none of, carried to it as an exchange carries one machine's to another.
fn carry(batch: Batch, to: &mut Vault) {
    let wants = {
        let view = to.store.snapshot();
        let new = |want: &Want| matches!(want, Want::Put(draft) if view.get(&draft.key).is_none());
        batch.wants.into_iter().filter(new).collect()
    };
    to.apply(Batch {
        wants,
        ..Batch::new()
    });
}

/// Two machines each make a definition of one identity at one moment. Of a block both made, one is read, the same on
/// both, and the other is given beside it with all it says; the next save makes them one, on the node that is read.
/// From then on two saves of its words made at one moment both stand.
#[test]
fn a_block_two_machines_made_at_one_moment_is_made_one_again() {
    let (mut here, mut there) = (Vault::new(), Vault::new());
    there.now += 500;
    let note = BlockId::from("note");
    let kept = |word: &str| {
        let said = BTreeMap::from([("desk.said".to_string(), word.to_string())]);
        Kept::from([(note.clone(), said)])
    };
    let mine = [text("note", "the heron stands"), text("here", "a pond")];
    let yours = [text("note", "the heron waits"), text("there", "a lake")];
    let (cut, by_me) = here.save_from_a_row(None, &mine, &kept("mine"));
    let (_, by_you) = there.save_from_a_row(None, &yours, &kept("yours"));
    carry(by_me, &mut there);
    carry(by_you, &mut here);
    let met = here.read(cut.line, None);
    assert_eq!(there.read(cut.line, None), met);
    let mut said = vec![(met.block(&note), met.kept.get(&note))];
    let twins = met.twins.iter();
    said.extend(twins.map(|twin| (Some(&twin.block), Some(&twin.kept))));
    assert_eq!((met.blocks.len(), said.len()), (3, 2), "{:?}", met.twins);
    for (blocks, word) in [(&mine, "mine"), (&yours, "yours")] {
        let all = kept(word);
        let all = (Some(&blocks[0]), all.get(&note));
        assert!(said.contains(&all), "{word} is not there: {said:?}");
    }

    let joined = |words: &str| [text("note", words), mine[1].clone(), yours[1].clone()];
    let blocks = joined("the heron stands and waits");
    let (_, one) = here.save_from_a_row(Some(&met), &blocks, &kept("both"));
    carry(one, &mut there);
    let one = there.read(cut.line, None);
    assert_eq!((&one.blocks[..], &one.kept), (&blocks[..], &kept("both")));
    assert_eq!((one.twins.len(), one.unread.len()), (0, 0));
    assert_eq!(one.node(&note), met.node(&note));

    let blocks = joined("a heron stands and waits");
    let (_, by_me) = here.save_from_a_row(Some(&one), &blocks, &one.kept);
    let blocks = joined("the heron stands and sleeps");
    let (_, by_you) = there.save_from_a_row(Some(&one), &blocks, &one.kept);
    carry(by_me, &mut there);
    carry(by_you, &mut here);
    let both = here.read(cut.line, None);
    assert_eq!(both.blocks, joined("a heron stands and sleeps"));
    assert_eq!(there.read(cut.line, None), both);
    let (same, _) = here.save_from_a_row(Some(&both), &both.blocks, &both.kept);
    assert_eq!(same, both.cut, "nothing changed, nothing is written");
}

// ---------------------------------------------------------------------------------------------
// The one plan
// ---------------------------------------------------------------------------------------------

/// The row's second proof: a share of the window, a zero, a false, an empty text and a deletion
/// each stand over a fuller default; a smaller ceiling, set at a place, cuts what is over it alone,
/// and says what it cut from and to.
#[test]
fn a_share_a_zero_and_a_false_stand_and_a_placed_ceiling_shows_what_it_cut() {
    let mut vault = Vault::new();
    let line = vault.line("morning", level::PRIVATE, "");
    let preset = vault.save(line, &morning());
    let eighth = Size::Window {
        num: 1,
        den: NonZeroU64::new(8).expect("eight"),
    };
    let layers = Layers {
        preset: Some(Made::alone(&preset)),
        call: Sparse::default()
            .saying("notes", FieldValue::Size(eighth))
            .saying("notes", FieldValue::Rows(0))
            .saying("notes", FieldValue::Folded(false))
            .saying("welcome", FieldValue::Text(String::new()))
            .deleting("rules", Field::Size),
        ..Layers::default()
    };
    let at = ["day", "notes"];
    let called = said(Layer::Call, None, &at);

    let unmeasured = vault.plan(&layers, &Room::default(), level::SEALED);
    let share = Allotment {
        asked: Some(eighth),
        tokens: None,
    };
    assert_eq!(
        block(&unmeasured, "notes").size,
        share,
        "a share of no known window stays a share"
    );

    let mut has = Room {
        window: Some(200_001),
        ..Room::default()
    };
    let free = vault.plan(&layers, &has, level::SEALED);
    let notes = block(&free, "notes");
    let floored = Allotment {
        asked: Some(eighth),
        tokens: Some(25_000),
    };
    assert_eq!(notes.size, floored, "an eighth of the window, floored once");
    assert_eq!((rows_of(notes), notes.folded), (Some(0), false));
    for field in [Field::Size, Field::Rows, Field::Folded] {
        assert_eq!(
            notes.reasons[&field],
            Reason {
                from: called.clone(),
                bound: None
            }
        );
    }
    assert_eq!(
        block(&free, "welcome").source,
        BlockSource::Text(String::new())
    );
    let rules = block(&free, "rules");
    let deleted = SaidAt {
        layer: Layer::Call,
        cut: None,
        path: path(&["rules"]),
    };
    assert_eq!(
        rules.size,
        Allotment::default(),
        "the preset's own size does not come back"
    );
    assert_eq!(rules.reasons[&Field::Size].from, Origin::Deleted(deleted));

    let key = Name::new("desk.most");
    let ceiling = |place, on, most| Bound {
        key: key.clone(),
        place,
        on,
        most,
    };
    has.bounds = vec![
        ceiling(Location::Vault, Bounded::Size, 9_000),
        ceiling(Location::At(room()), Bounded::Size, 4_000),
        ceiling(Location::Vault, Bounded::Rows, 5),
        ceiling(Location::Vault, Bounded::Total, 50_000),
    ];
    let bounded = vault.plan(&layers, &has, level::SEALED);
    let notes = block(&bounded, "notes");
    assert_eq!(
        notes.size,
        Allotment {
            asked: Some(eighth),
            tokens: Some(4_000)
        }
    );
    let place = Location::At(room());
    let cut = BoundCut {
        key: key.clone(),
        place,
        before: Some(25_000),
        after: 4_000,
    };
    assert_eq!(
        notes.reasons[&Field::Size],
        Reason {
            from: called.clone(),
            bound: Some(cut)
        }
    );
    assert_eq!(rows_of(notes), Some(0));
    assert_eq!(
        notes.reasons[&Field::Rows].bound,
        None,
        "a zero is under every ceiling"
    );
    let place = Location::Vault;
    let cut = BoundCut {
        key,
        place,
        before: Some(60_000),
        after: 50_000,
    };
    let whole = PlannedZone {
        path: Vec::new(),
        total: Allotment {
            asked: Some(Size::Tokens(60_000)),
            tokens: Some(50_000),
        },
        reason: Reason {
            from: said(Layer::Preset, Some(&preset), &[]),
            bound: Some(cut),
        },
    };
    assert_eq!(bounded.zones, [whole]);
    assert_ne!(bounded.digest, free.digest);
}

/// A reference stands for the definition it names, at the version it says, as far as the reader is
/// shown it. One that leads back into a definition around it is left out and named.
#[test]
fn a_reference_is_expanded_in_place_and_one_that_leads_back_is_named() {
    let mut vault = Vault::new();
    let outer = vault.line("morning", level::PRIVATE, "");
    let guide = vault.line("guide", level::PRIVATE, "");
    let sealed = vault.line("sealed", level::RESTRICTED, "");
    let refer = |id: &str, line, basis| {
        let to = Reference {
            kind: START,
            line,
            basis,
        };
        Block::new(id, BlockKind::Reference).with(FieldValue::Reference(to))
    };
    let old = vault.save(guide, &[text("tone", "Be kind.")]);
    let back = refer("back", outer, Basis::Following);
    vault.save(guide, &[text("tone", "Be brief."), back]);
    vault.save(sealed, &[text("word", "heron")]);
    let pinned = Basis::Pinned(old.cut.at.clone());
    let own = vault.save(
        outer,
        &[
            text("first", "One."),
            refer("then", guide, pinned).with(FieldValue::Folded(true)),
            refer("now", guide, Basis::Following),
            refer("shut", sealed, Basis::Following),
            text("last", "Two."),
        ],
    );
    let layers = Layers {
        preset: Some(Made::alone(&own)),
        ..Layers::default()
    };
    let shown = |plan: &ViewPlan| -> Vec<(Vec<BlockId>, BlockSource)> {
        plan.blocks
            .iter()
            .map(|block| (block.path.clone(), block.source.clone()))
            .collect()
    };
    let says = |at: &[&str], words: &str| (path(at), BlockSource::Text(words.to_string()));
    let mut told = vec![
        says(&["first"], "One."),
        says(&["then", "tone"], "Be kind."),
        says(&["now", "tone"], "Be brief."),
        says(&["last"], "Two."),
    ];
    let plan = vault.plan(&layers, &Room::default(), level::SENSITIVE);
    assert_eq!(shown(&plan), told);
    let folded = (plan.blocks[1].folded, plan.blocks[2].folded);
    assert_eq!(
        folded,
        (true, false),
        "a reference is a zone of what it shows"
    );
    assert_eq!(plan.references[0].cut, old.cut);
    let why: Vec<_> = plan
        .left_out
        .iter()
        .map(|out| (out.path.clone(), out.why))
        .collect();
    let back = (path(&["now", "back"]), WhyLeftOut::Cycle);
    assert_eq!(why, [back, (path(&["shut"]), WhyLeftOut::NotShown)]);

    let plan = vault.plan(&layers, &Room::default(), level::RESTRICTED);
    told.insert(3, says(&["shut", "word"], "heron"));
    assert_eq!(shown(&plan), told, "a reader who is shown it reads it");
}

#[test]
fn references_are_followed_however_deep_they_lead() {
    let mut vault = Vault::new();
    let mut inner = vault.line("0", level::PRIVATE, "");
    vault.save(inner, &[text("end", "Here.")]);
    for depth in 1..=40 {
        let line = vault.line(&depth.to_string(), level::PRIVATE, "");
        let to = Reference {
            kind: START,
            line: inner,
            basis: Basis::Following,
        };
        let next = Block::new("next", BlockKind::Reference).with(FieldValue::Reference(to));
        vault.save(line, &[next]);
        inner = line;
    }
    let own = vault.read(inner, None);
    let layers = Layers {
        preset: Some(Made::alone(&own)),
        ..Layers::default()
    };
    let plan = vault.plan(&layers, &Room::default(), level::SEALED);
    assert_eq!(plan.blocks.len(), 1);
    assert_eq!(plan.blocks[0].path.len(), 41);
    assert!(plan.left_out.is_empty());
}

#[test]
fn a_block_is_shown_in_the_turns_and_the_part_it_names() {
    let some = When::Turn {
        from: 2,
        until: Some(4),
        part: Some(Part::State),
    };
    let in_state: Vec<_> = (1..=4)
        .map(|turn| some.by_turn(turn, Part::State))
        .collect();
    assert_eq!(in_state, [Some(false), Some(true), Some(true), Some(false)]);
    assert_eq!(some.by_turn(2, Part::Query), Some(false));
    assert_eq!(When::Always.by_turn(1, Part::Query), Some(true));
    let asked = When::Program(Program::Inline("true".to_string()));
    assert_eq!(
        asked.by_turn(1, Part::State),
        None,
        "a program is the reader's to run"
    );
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// A share is the whole of `window * num / den`, multiplied wide and floored once.
    #[test]
    fn a_share_of_a_window_is_floored_once(
        window in prop_oneof![0..2_000_000u64, any::<u64>()],
        num in prop_oneof![0..1_000u64, any::<u64>()],
        den in prop_oneof![1..1_000u64, 1..=u64::MAX],
    ) {
        let share = Size::Window { num, den: NonZeroU64::new(den).expect("not zero") };
        let tokens = share.tokens(Some(window), None).expect("the window is known");
        let (exact, den) = (u128::from(window) * u128::from(num), u128::from(den));
        prop_assert!(u128::from(tokens) * den <= exact);
        prop_assert!(tokens == u64::MAX || exact < (u128::from(tokens) + 1) * den);
    }

    /// The share a board's layout gave a section before definitions stays a share of the board.
    #[test]
    fn a_percentage_of_the_board_is_no_share_of_the_window(
        board in 0..10_000u64,
        percent in 0..=100u8,
        window in any::<Option<u64>>(),
    ) {
        let tokens = Size::BoardPercent(percent).tokens(window, Some(board));
        prop_assert_eq!(tokens, Some(board * u64::from(percent) / 100));
        prop_assert_eq!(Size::BoardPercent(percent).tokens(window, None), None);
    }
}

/// The blocks inside `zone`, each zone before what it holds: the order a tree is read in.
fn in_order(blocks: &[Block], zone: &BlockId) -> Vec<Block> {
    let here = blocks.iter().filter(|block| block.zone == *zone);
    here.flat_map(|block| [vec![block.clone()], in_order(blocks, &block.id)].concat())
        .collect()
}

/// A definition of up to eight blocks and zones of a few ids, so that two of them share some.
fn any_definition() -> impl Strategy<Value = Vec<Block>> {
    let ids = vec!["a", "b", "c", "d", "e", "f", "g", "h"];
    let ids = prop::sample::subsequence(ids, 0..=8).prop_shuffle();
    let size = prop::option::of((0..3u64).prop_map(Size::Tokens));
    let tail = prop::option::of(any::<bool>());
    let one = (
        0..3u8,
        any::<prop::sample::Index>(),
        size,
        any::<Option<bool>>(),
        tail,
    );
    (ids, prop::collection::vec(one, 8)).prop_map(|(ids, made)| {
        let mut zones = vec![BlockId::WHOLE];
        let mut blocks: Vec<Block> = Vec::new();
        for (id, (kind, zone, size, folded, tail)) in ids.into_iter().zip(made) {
            let mut block = match kind {
                0 => Block::new_zone(id),
                1 => text(id, id),
                _ => Block::new(id, BlockKind::Query).with(FieldValue::Read(START)),
            };
            block.zone = zone.get(&zones).clone();
            let placement = tail.map(|tail| {
                if tail {
                    Placement::Tail
                } else {
                    Placement::Prefix
                }
            });
            let said = [
                size.map(FieldValue::Size),
                folded.map(FieldValue::Folded),
                placement.map(FieldValue::Placement),
            ];
            said.into_iter()
                .flatten()
                .for_each(|value| block.fields.set(value));
            if block.kind.is_none() {
                zones.push(block.id.clone());
            }
            blocks.push(block);
        }
        in_order(&blocks, &BlockId::WHOLE)
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Whatever is saved over whatever stood reads back as it was saved, in its order; a block that
    /// stays keeps its node; and what the child changed of its parent, laid over that parent, plans
    /// as the child does alone.
    #[test]
    fn what_is_saved_is_read_and_a_child_over_its_parent_is_the_child(
        first in any_definition(),
        second in any_definition(),
    ) {
        let mut vault = Vault::new();
        let line = vault.line("any", level::PRIVATE, "");
        let parent = vault.save(line, &first);
        prop_assert_eq!(&parent.blocks, &first);
        let child = vault.save(line, &second);
        prop_assert_eq!(&child.blocks, &second);
        for block in &second {
            if parent.block(&block.id).is_some_and(|stood| stood.kind == block.kind) {
                prop_assert_eq!(child.node(&block.id), parent.node(&block.id));
            }
        }
        let again = vault.write(|writer| writer.save(&child, &second));
        prop_assert_eq!(again, Ok((child.cut.clone(), 0)), "nothing changed, nothing is written");

        let shown = |plan: &ViewPlan| -> Vec<_> {
            let blocks = plan.blocks.iter().map(|block| {
                let said = (block.folded, block.placement, block.size);
                (block.path.clone(), block.source.clone(), said)
            });
            blocks.collect()
        };
        let alone = Layers { preset: Some(Made::alone(&child)), ..Layers::default() };
        let alone = vault.plan(&alone, &Room::default(), level::SEALED);
        let over = vault.child_over(&parent, &child);
        prop_assert_eq!(shown(&over), shown(&alone));
        prop_assert!(over.left_out.is_empty(), "{:?}", over.left_out);
        let made_from = Made::alone(&parent);
        let agent = Some(Made { definition: &child, parent: Some(&made_from) });
        let by_itself = Layers { agent, ..Layers::default() };
        let by_itself = vault.plan(&by_itself, &Room::default(), level::SEALED);
        prop_assert_eq!(shown(&by_itself), shown(&alone), "with no preset its parent is under it");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Changes that are laid over a view, one after the other, make of it the view they were made for, in a plan as in
    /// the blocks a reader goes on from; and a definition of another kind that keeps such changes gives them back as
    /// they were.
    #[test]
    fn changes_laid_over_a_view_make_the_view_they_were_made_for(
        first in any_definition(),
        second in any_definition(),
        third in any_definition(),
    ) {
        let cut = || Cut::of_parts(&BOARD, &[b"a view"]);
        let view = |blocks| Definition::of_blocks(BOARD, cut(), blocks);
        let [first, second, third] = [first, second, third].map(view);
        let change = |from: &Definition, to: &Definition, pin| {
            let Sparse { placed, removed, deleted, said } = Sparse::of(to, Some(from));
            ContextPatch { pin, placed, removed, deleted, said }
        };
        let changes = [change(&first, &second, Some(cut())), change(&second, &third, None)];

        let (blocks, kept) = patches_as_blocks(&START, &changes).unwrap();
        let mut keeps = Definition::of_blocks(START, cut(), blocks);
        keeps.kept = kept;
        let some = changes.iter().filter(|says| !says.is_empty());
        let some: Vec<ContextPatch> = some.cloned().collect();
        prop_assert_eq!(patches_in(&keeps), Ok(some));

        let overlay = |(layer, change): (Layer, &ContextPatch)| {
            Overlay { layer, cut: None, says: change.says() }
        };
        let layers = [Layer::Template, Layer::Call].into_iter();
        let laid: Vec<Overlay> = layers.zip(&changes).map(overlay).collect();
        prop_assert_eq!(&overlaid(&first, &laid), &third.blocks);
        let shown = |of: &Definition, laid: &[Overlay]| -> Vec<PlannedBlock> {
            let layers = Layers { preset: Some(Made::alone(of)), ..Layers::default() };
            let plan = resolve_over(&layers, laid, &Room::default(), &|_| Ok(None)).unwrap();
            let blocks = plan.blocks.into_iter();
            blocks.map(|block| PlannedBlock { reasons: BTreeMap::new(), ..block }).collect()
        };
        prop_assert_eq!(shown(&first, &laid), shown(&third, &[]));
    }
}
