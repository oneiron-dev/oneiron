//! Definition kinds and block fields in an in-memory vault.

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

fn tree(name: Name) -> KindDecl {
    let shape = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    KindDecl::new(name, TABLE_ENTITY, shape).laid_out_as(DocumentLayout::Tree)
}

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
        let who = ann();
        let stamp = Stamp {
            who,
            when: Moment(self.now),
            basis: who,
            machine: who,
        };
        self.hand.apply(Commit::from_batch(batch, &stamp)).unwrap();
        self.now += 1;
    }

    fn preset(&mut self, name: &str, blocks: &[Block]) -> Definition {
        let line = self.line(name, level::PRIVATE, "");
        self.save(line, blocks)
    }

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
        DefinitionReader {
            memory: &memory(level::SEALED),
            view: &self.store.snapshot(),
        }
        .read(&START, line, at)
        .unwrap()
    }

    fn write<T>(
        &mut self,
        plan: impl FnOnce(&DefinitionWriter<'_>) -> Result<(T, Batch), DefinitionError>,
    ) -> Result<(T, usize), DefinitionError> {
        let (made, batch) = plan(&DefinitionWriter {
            memory: &memory(level::SEALED),
            view: &self.store.snapshot(),
            kind: &tree(START),
            blocks: &EVERY_KIND,
            cx: &self.cx(),
            source: Source::UserStated,
            written_from: &[],
        })?;
        let operations = batch
            .wants
            .iter()
            .filter(|want| matches!(want, Want::Put(d) if d.kind == KIND_LAYOUT_OP))
            .count();
        if !batch.is_empty() {
            self.apply(batch);
        }
        Ok((made, operations))
    }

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

    fn plan(&self, layers: &Layers<'_>, room: &Room, floor: u8) -> ViewPlan {
        let reader = DefinitionReader {
            memory: &memory(floor),
            view: &self.store.snapshot(),
        };
        resolve(layers, room, &|to| reader.follow(to)).unwrap()
    }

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
    let id = BlockId::from(id);
    plan.blocks
        .iter()
        .find(|b| b.path.last() == Some(&id))
        .unwrap()
}

fn set(block: &str, value: FieldValue) -> Edit {
    Edit::Set {
        block: block.into(),
        value,
    }
}

fn put(block: Block, after: Option<&str>) -> Edit {
    Edit::Put {
        block,
        after: after.map(BlockId::from),
    }
}

fn move_to(block: &str, zone: &str) -> Edit {
    Edit::Move {
        block: block.into(),
        zone: zone.into(),
        after: None,
    }
}

fn refer(id: &str, line: DocumentId, basis: Basis) -> Block {
    Block::new(id, BlockKind::Reference).with(FieldValue::Reference(Reference {
        kind: START,
        line,
        basis,
    }))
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

fn one_change(before: &Definition, after: &Definition, id: &str, what: Changed) {
    let diff = compare(before, after);
    assert_eq!((&diff.from, &diff.to), (&before.cut, &after.cut));
    let change = Change { block: id.into(), what };
    assert_eq!(diff.changes, [change]);
}

fn rows_of(block: &PlannedBlock) -> Option<u64> {
    match &block.source {
        BlockSource::Query(query) => query.rows,
        other => panic!("a query was planned as {other:?}"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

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
    vault.apply(first_commit(&declaration_part(), room()).unwrap());
    vault.apply(install(&vault.store.snapshot(), &desk(), room()).unwrap().1);
    let (_, row) = read_row(&vault.store.snapshot(), &Name::new("desk"))
        .unwrap()
        .unwrap();
    let pin = row.pin_in_force().unwrap();
    let in_force = row.declaration(&pin.hash).unwrap();
    let start = in_force.definition(&START).unwrap();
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

    use words::{
        DECLARED_TWICE, DOCUMENT_LAYOUT_UNFIT, FILE_NOT_DECLARED, NOT_UNDER_OWN_NAME,
        UNKNOWN_REFERENCE,
    };
    let rejects = |pack: Declaration, word| {
        let error = validate(&pack).unwrap_err();
        assert_eq!(error.word, word, "{}", error.why);
    };
    let change = |word, edit: fn(&mut DefinitionDecl)| {
        let mut pack = whole.clone();
        edit(&mut pack.definitions[0]);
        rejects(pack, word);
    };
    change(NOT_UNDER_OWN_NAME, |d| d.kind = Name::new("mail.start"));
    change(UNKNOWN_REFERENCE, |d| d.kind = Name::new("desk.note"));
    change(DECLARED_TWICE, |d| d.blocks.push(BlockKind::Text));
    change(DECLARED_TWICE, |d| d.presets.push("presets/day.json".into()));
    change(FILE_NOT_DECLARED, |d| d.presets[0] = "presets/night.json".into());
    change(NOT_UNDER_OWN_NAME, |d| d.policy[0].name = Name::new("mail.words"));
    change(FILE_NOT_DECLARED, |d| d.policy[0].file = "policy/none.txt".into());

    let mut broken = whole.clone();
    broken.kinds[0].document_layout = None;
    rejects(broken.clone(), DOCUMENT_LAYOUT_UNFIT);
    broken.kinds[0].document_layout = Some(DocumentLayout::Map);
    rejects(broken.clone(), DOCUMENT_LAYOUT_UNFIT);
    broken.kinds[0] = KindDecl::new(START, START, Shape::Table);
    rejects(broken, DOCUMENT_LAYOUT_UNFIT);

    let mut repeated = whole.clone();
    repeated.definitions[1].kind = START;
    rejects(repeated, DECLARED_TWICE);
    let mut repeated = whole.clone();
    repeated.definitions[1].policy = whole.definitions[0].policy.clone();
    rejects(repeated, DECLARED_TWICE);
    whole.files.clear();
    rejects(whole, FILE_NOT_DECLARED);

    let unknown = json!({ "kind": "desk.start", "blocks": ["video"] });
    let unknown = serde_json::from_value::<DefinitionDecl>(unknown);
    assert!(
        unknown.is_err(),
        "a block kind this build does not know does not read"
    );
}

#[test]
fn one_edit_sets_whole_document_fields_and_inserts_a_block_at_the_same_cut() {
    let mut vault = Vault::new();
    let line = vault.line("empty", level::PRIVATE, "");
    let empty = vault.read(line, None);
    let note = text("note", "a note");
    let folded = FieldValue::Folded(true);
    let edits = [
        Edit::Set { block: BlockId::WHOLE, value: folded.clone() },
        put(note.clone(), None),
    ];
    let (written, _) = vault.edit(&empty, &edits);
    assert_eq!(written.blocks, [Block::whole().with(folded), note]);
    assert_eq!(vault.read(line, None), written);
    assert_eq!(vault.read(line, Some(&empty.cut.at)), empty);
}

#[test]
fn a_child_changes_one_field_and_every_field_says_where_it_comes_from() {
    let made = || {
        let mut vault = Vault::new();
        let parent = vault.preset("morning", &morning());
        let (child, operations) = vault.edit(&parent, &[set("notes", FieldValue::Rows(3))]);
        assert_eq!(operations, 1, "only the changed field is written");
        (vault, parent, child)
    };
    let (vault, parent, child) = made();
    let what = Changed::Field {
        field: Field::Rows,
        before: Some(FieldValue::Rows(20)),
        after: Some(FieldValue::Rows(3)),
    };
    one_change(&parent, &child, "notes", what);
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

#[test]
fn two_children_of_one_version_hide_nothing_of_each_other() {
    let mut vault = Vault::new();
    let parent = vault.preset("morning", &morning());
    let line = parent.cut.line;
    let fewer = set("notes", FieldValue::Rows(3));
    let shorter = set("rules", FieldValue::Size(Size::Tokens(50)));
    let (agents, _) = vault.edit(&parent, &[fewer, shorter]);
    let (templates, _) = vault.edit(&parent, &[set("notes", FieldValue::Folded(false))]);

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

#[test]
fn a_comparison_names_each_block_by_its_id_and_then_each_field_by_its_name() {
    let mut vault = Vault::new();
    let before = vault.preset("morning", &morning());
    let edits = [
        move_to("welcome", "later"),
        set("notes", FieldValue::Size(Size::Tokens(1))),
        set("notes", FieldValue::Args(Vec::new())),
        Edit::Clear {
            block: "notes".into(),
            field: Field::Folded,
        },
        Edit::Remove {
            block: "rules".into(),
        },
        put(text("all", "Hello."), Some("day")),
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
    let args = Some(FieldValue::Args(vec![ArgSource::Place]));
    let none = Some(FieldValue::Args(vec![]));
    let from = Spot {
        zone: "day".into(),
        after: Some("notes".into()),
    };
    let to = Spot {
        zone: "later".into(),
        after: None,
    };
    let changes = compare(&before, &after).changes;
    let expected = [
        ("all", Changed::Added(text("all", "Hello."))),
        ("notes", field(Field::Args, args, none)),
        (
            "notes",
            field(Field::Folded, Some(FieldValue::Folded(true)), None),
        ),
        ("notes", field(Field::Size, size(900), size(1))),
        (
            "rules",
            Changed::Removed(before.block(&"rules".into()).unwrap().clone()),
        ),
        ("welcome", Changed::Moved { from, to }),
    ]
    .map(|(id, what)| Change {
        block: id.into(),
        what,
    });
    assert_eq!(changes, expected);
    assert!(
        Field::ALL.map(Field::name).is_sorted(),
        "fields stand in the order of their names"
    );
}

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
    let held = Edit::Hold {
        block: "tone".into(),
        run,
    };
    let (before, _) = vault.edit(
        &empty,
        &[put(Block::new("tone", BlockKind::Text), None), held],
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
    one_change(&before, &after, "tone", what);
    assert_eq!(after.cut.at.layout, before.cut.at.layout);
    assert_eq!(vault.read(line, Some(&before.cut.at)), before);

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
    use DefinitionError::*;
    let on = vault.preset("morning", &morning());
    let new = || Block::new("new", BlockKind::Text);
    let missing = NoSuchField {
        block: "rules".into(),
        field: Field::Rows,
    };
    let faults = [
        (set("gone", FieldValue::Rows(1)), NoSuchBlock("gone".into())),
        (
            put(Block::new("rules", BlockKind::Text), None),
            IdTwice("rules".into()),
        ),
        (put(new().within("rules"), None), NoPlace("new".into())),
        (put(new(), Some("notes")), NoPlace("new".into())),
        (move_to("day", "later"), NoPlace("day".into())),
        (set("rules", FieldValue::Rows(1)), missing),
    ];
    for (edit, why) in faults {
        let refused = vault.write(|writer| writer.edit(&on, std::slice::from_ref(&edit)));
        assert_eq!(
            refused.expect_err("the edit does not hold"),
            why,
            "{edit:?}"
        );
    }
    let query = put(Block::new("new", BlockKind::Query), None);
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
    assert_eq!(vault.read(on.cut.line, None), on);
}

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
            (cut, batch.and(saved))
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

#[test]
fn a_share_a_zero_and_a_false_stand_and_a_placed_ceiling_shows_what_it_cut() {
    let mut vault = Vault::new();
    let preset = vault.preset("morning", &morning());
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
    let called = said(Layer::Call, None, &["day", "notes"]);
    let share = |tokens| Allotment { asked: Some(eighth), tokens };
    let mut has = Room::default();
    let unmeasured = vault.plan(&layers, &has, level::SEALED);
    assert_eq!(block(&unmeasured, "notes").size, share(None));

    has.window = Some(200_001);
    let free = vault.plan(&layers, &has, level::SEALED);
    let ceiling = |place, on, most| Bound { key: Name::new("desk.most"), place, on, most };
    let local = ceiling(Location::At(room()), Bounded::Size, 4_000);
    let total = ceiling(Location::Vault, Bounded::Total, 50_000);
    has.bounds = vec![
        ceiling(Location::Vault, Bounded::Size, 9_000),
        local.clone(),
        ceiling(Location::Vault, Bounded::Rows, 5),
        total.clone(),
    ];
    let bounded = vault.plan(&layers, &has, level::SEALED);
    let cut = |limit: &Bound, before| BoundCut {
        key: limit.key.clone(),
        place: limit.place,
        before: Some(before),
        after: limit.most,
    };
    for (plan, tokens, bound, limit) in [
        (&free, 25_000, None, None),
        (&bounded, local.most, Some(cut(&local, 25_000)), Some(local.most)),
    ] {
        let notes = block(plan, "notes");
        assert_eq!(notes.size, share(Some(tokens)));
        assert_eq!((rows_of(notes), notes.folded), (Some(0), false));
        for field in [Field::Size, Field::Rows, Field::Folded] {
            let reason = &notes.reasons[&field];
            assert_eq!(reason.from, called);
            let expected = if field == Field::Size { bound.as_ref() } else { None };
            assert_eq!(reason.bound.as_ref(), expected);
        }
        let welcome = block(plan, "welcome");
        assert_eq!(welcome.source, BlockSource::Text(String::new()));
        let rules = block(plan, "rules");
        let deleted = SaidAt { layer: Layer::Call, cut: None, path: path(&["rules"]) };
        assert_eq!(rules.size, Allotment { asked: None, tokens: limit });
        assert_eq!(rules.reasons[&Field::Size].from, Origin::Deleted(deleted));
    }
    let whole = PlannedZone {
        path: Vec::new(),
        total: Allotment {
            asked: Some(Size::Tokens(60_000)),
            tokens: Some(total.most),
        },
        reason: Reason {
            from: said(Layer::Preset, Some(&preset), &[]),
            bound: Some(cut(&total, 60_000)),
        },
    };
    assert_eq!(bounded.zones, [whole]);
    assert_ne!(bounded.digest, free.digest);
}

#[test]
fn a_reference_is_expanded_in_place_and_one_that_leads_back_is_named() {
    let mut vault = Vault::new();
    let outer = vault.line("morning", level::PRIVATE, "");
    let guide = vault.line("guide", level::PRIVATE, "");
    let sealed = vault.line("sealed", level::RESTRICTED, "");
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
    let mut own = vault.preset("0", &[text("end", "Here.")]);
    for depth in 1..=40 {
        let next = refer("next", own.cut.line, Basis::Following);
        own = vault.preset(&depth.to_string(), &[next]);
    }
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

    #[test]
    fn what_is_saved_is_read_and_a_child_over_its_parent_is_the_child(
        first in any_definition(),
        second in any_definition(),
    ) {
        let mut vault = Vault::new();
        let parent = vault.preset("any", &first);
        prop_assert_eq!(&parent.blocks, &first);
        let child = vault.save(parent.cut.line, &second);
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
