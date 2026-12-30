//! Row document-fork-keeps-the-tree through the real Gate: a page with a tree is forked, the copy is edited alone, and
//! its changes come back beside what another writer added meanwhile. The page is another pack's (`outlines`, below),
//! whose kind declares the tree, asks for frozen versions and admits this pack's writers.

use core_gate::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::document::{DocumentId, DocumentSelector, Version};
use core_pack_api::layout::{CellValue, ContainerId, DocumentCut};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_document_editing::forms::{
    AcceptArgs, AcceptHow, AnchorArgs, AnchorSeen, AnchoredEdit, Block, DocumentSeen, EditAnswer,
    EditArgs, EditCall, EditLayout, Edited, EditedLayout, ForkAnswer, ForkArgs, ForkCall,
    ForkLayout, ForkRow, ForkState, Forked, ForkedLayout, LayoutEdit, LayoutSeen, Placement,
    ReadArgs, SettleAnswer, Settled, SettledLayout, UndoAcceptArgs, names,
};
use pack_document_editing::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

const TEXT: &str = "the heron stood in the shallows at dawn";
const LONG: &str = "the heron stood in the shallows; ";

fn home() -> Place {
    let test = Purpose::new("documents.layout_line_test");
    Place::whole_world(Id::of(test, &[b"home world"]))
}

/// The pack that owns the pages: two kinds with a tree, one that admits the documents pack and keeps frozen versions
/// and one that admits nobody, and one kind each with a map and with a list; a verb that puts a page, and one that
/// keeps a version of it.
mod outlines {
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::checkin::classes;
    use core_pack_api::document::DocumentId;
    use core_pack_api::layout::{DocumentCut, DocumentLayout};
    use core_pack_api::rows::memory::{
        NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
    };
    use core_pack_api::rows::scope::level;
    use core_pack_api::rows::store::{DocumentForm, KindDecl, Shape, View};
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
    };
    use serde::{Deserialize, Serialize};

    pub const PACK: Name = Name::new("outlines");
    pub const PAGE: Name = Name::new("outlines.page");
    pub const CLOSED: Name = Name::new("outlines.closed");
    pub const SHEET: Name = Name::new("outlines.sheet");
    pub const DECK: Name = Name::new("outlines.deck");
    pub const WRITE: Name = Name::new("outlines.write");
    pub const KEEP: Name = Name::new("outlines.keep");
    const ROWS: Name = Name::new("outlines.rows");
    const FORM: Name = Name::new("outlines.form.any");
    const UNREADABLE: Name = Name::new("outlines.unreadable");

    #[derive(Serialize, Deserialize)]
    pub struct PageArgs {
        pub name: String,
        pub text: String,
        /// The page's kind, one of those above: [`CLOSED`] admits no writer of the documents pack's.
        pub kind: Name,
    }

    #[derive(Serialize, Deserialize)]
    pub struct KeepArgs {
        pub document: DocumentId,
        pub at: DocumentCut,
    }

    /// The origin a page is put under: what a selector names it by.
    pub fn origin(name: &str) -> Vec<u8> {
        format!("page/{name}").into_bytes()
    }

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        let page = |name| {
            let document = Some(DocumentForm::Text);
            let kind = KindDecl::new(name, TABLE_ENTITY, Shape::Entity { document });
            kind.laid_out_as(DocumentLayout::Tree)
                .keeping_frozen_versions()
        };
        let open = |kind| KindDecl {
            writer_admission: vec![Name::new("documents")],
            ..kind
        };
        d.kinds = vec![
            open(page(PAGE)),
            page(CLOSED),
            open(page(SHEET).laid_out_as(DocumentLayout::Map)),
            open(page(DECK).laid_out_as(DocumentLayout::MovableList)),
        ];
        d.effects = vec![EffectDecl {
            name: ROWS,
            guarded: false,
        }];
        let (class, undo) = (classes::REVERSIBLE_WORK, Undo::Unstated);
        let write = |name| VerbDecl::write(name, FORM, FORM, class.clone(), undo.clone(), &[ROWS]);
        d.verbs = vec![write(WRITE), write(KEEP)];
        d.words.error_words = vec![UNREADABLE];
        d
    }

    #[derive(Clone, Debug)]
    pub struct Body(Declaration);

    pub fn body() -> Body {
        Body(declaration())
    }

    fn read<T: serde::de::DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the arguments do not read");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
        postcard::from_bytes(&frame.args).map_err(|_| unreadable())
    }

    impl CompiledBody for Body {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let (memory, kinds) = (core.memory(), &self.0.kinds);
            let writer = Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            };
            let writer = WriteContext { writer, at: cx.at };
            let (output, batch) = if *name == KEEP {
                let KeepArgs { document, at } = read(input)?;
                let kept = memory.freeze_cut(view, &kinds[0], &writer, document, &at)?;
                (postcard::to_allocvec(&kept.0), kept.1)
            } else {
                let page: PageArgs = read(input)?;
                let new = NewEntity {
                    origin: origin(&page.name),
                    place: cx.place,
                    label: page.name,
                    fields: Default::default(),
                    level: level::PRIVATE,
                    document: Some(page.text),
                    source: Source::UserStated,
                    written_from: Vec::new(),
                };
                let kind = kinds.iter().find(|kind| kind.name == page.kind);
                let kind = kind.expect("a kind of the pack's");
                let (entity, batch) = memory.put_entity(view, kind, &writer, new)?;
                (postcard::to_allocvec(&entity), batch)
            };
            Ok(Answer {
                output: output.expect("plain data"),
                batch,
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }
}

fn vault() -> Vault {
    let build = Build::default()
        .with_pack(outlines::declaration(), outlines::body())
        .with_pack(declaration(), body());
    let mut vault = Vault::open(build);
    vault.install(&outlines::declaration());
    vault.install(&declaration());
    vault
}

fn page(vault: &mut Vault, name: &str, closed: bool) -> DocumentId {
    let kinds = [outlines::PAGE, outlines::CLOSED];
    page_of(vault, name, kinds[usize::from(closed)].clone())
}

fn page_of(vault: &mut Vault, name: &str, kind: Name) -> DocumentId {
    let (name, text) = (name.to_string(), TEXT.to_string());
    let args = outlines::PageArgs { name, text, kind };
    let entity: EntityId = vault.owner(outlines::WRITE, &args, home());
    DocumentId::head(entity)
}

/// A verb called by `who` (`None`: the Owner); its answer read as `O`.
fn by<T: Serialize, O: DeserializeOwned>(
    vault: &mut Vault,
    who: Option<&LetIn>,
    verb: Name,
    args: &T,
) -> O {
    let answer = match who {
        None => vault.owner_answer(verb.clone(), args, home()),
        Some(person) => vault.call_as(&person.key, verb.clone(), args, home()),
    };
    decode(&done(answer, &verb).0)
}

/// The layout of a line as `who` reads it, at `at` (`None`: as it stands).
fn read(
    vault: &mut Vault,
    who: Option<&LetIn>,
    document: impl Into<DocumentSelector>,
    at: Option<&DocumentCut>,
) -> LayoutSeen {
    let args = ReadArgs::Layout {
        document: document.into(),
        at: at.and_then(|at| at.layout.clone()),
        text_at: at.map(|at| at.text.clone()),
    };
    match by(vault, who, verbs::READ, &args) {
        DocumentSeen::Layout(seen) => seen,
        other => panic!("a layout read answers a layout: {other:?}"),
    }
}

/// The text of each block under the root, in order.
fn words(seen: &LayoutSeen) -> Vec<&str> {
    let of = |block: &ContainerId| {
        let held = seen.blocks.iter().find(|held| held.block == *block);
        held.expect("a child is a block").text.as_str()
    };
    seen.blocks[0].children.iter().map(of).collect()
}

fn changes(document: DocumentId, changes: Vec<LayoutEdit>) -> EditCall {
    let (at, text_at) = (None, None);
    EditCall {
        plain: EditArgs {
            document,
            edits: Vec::new(),
            sources: Vec::new(),
        },
        layout: Some(EditLayout::Changes {
            at,
            text_at,
            changes,
        }),
    }
}

fn save(
    vault: &mut Vault,
    who: Option<&LetIn>,
    document: DocumentId,
    edits: Vec<LayoutEdit>,
) -> EditAnswer {
    by(vault, who, verbs::EDIT, &changes(document, edits))
}

/// A new block under the root after `after`, with its first text: the changes `n` and `n + 1` of their call.
fn add(n: u32, after: Option<Block>, text: &str) -> [LayoutEdit; 2] {
    let (under, block, text) = (Block::Root, Block::New(n), text.to_string());
    [
        LayoutEdit::Insert { under, after },
        LayoutEdit::Write { block, text },
    ]
}

fn write(block: ContainerId, text: &str) -> LayoutEdit {
    let (block, text) = (Block::Of(block), text.to_string());
    LayoutEdit::Write { block, text }
}

/// The text of the block that the change `n` of the same call makes.
fn write_new(n: u32, text: &str) -> LayoutEdit {
    let (block, text) = (Block::New(n), text.to_string());
    LayoutEdit::Write { block, text }
}

fn set(block: ContainerId, name: &str, value: Option<CellValue>) -> LayoutEdit {
    let (block, name) = (Block::Of(block), name.to_string());
    LayoutEdit::Set { block, name, value }
}

fn set_map(block: ContainerId, name: &str) -> LayoutEdit {
    set(block, name, Some(CellValue::Map))
}

/// A page of `kind`, and a block of it that holds cells: the root of a map, a first child of a list and of a tree.
fn page_with_a_block(vault: &mut Vault, kind: Name) -> (DocumentId, ContainerId) {
    let head = page_of(vault, "heron", kind.clone());
    if kind == outlines::SHEET {
        return (head, ContainerId::root(head.entity));
    }
    let saved = save(vault, None, head, add(0, None, "a block").to_vec());
    let made = saved.layout.expect("its layout part").made;
    (head, made[0].expect("a block"))
}

/// The text of `block` on the line `document`, as it stands.
fn text_of(vault: &mut Vault, document: DocumentId, block: ContainerId) -> String {
    let seen = read(vault, None, document, None);
    let held = seen.blocks.into_iter().find(|held| held.block == block);
    held.expect("the block stands").text
}

/// A fork of the head as it stands, its layout named: the answer says where both bodies started.
fn fork(vault: &mut Vault, who: Option<&LetIn>, head: DocumentId) -> (DocumentId, DocumentCut) {
    let plain = ForkArgs {
        entity: head.entity,
        at: None,
        proposal: None,
        reason: Some("a calmer ending".into()),
    };
    let layout = Some(ForkLayout { at: None });
    let opened: ForkAnswer = by(vault, who, verbs::FORK, &ForkCall { plain, layout });
    let base = DocumentCut {
        text: opened.plain.base,
        layout: opened.layout.map(|layout| layout.base),
    };
    (opened.plain.fork, base)
}

fn accept(vault: &mut Vault, fork: DocumentId, how: AcceptHow) -> Settled {
    by(vault, None, verbs::ACCEPT, &AcceptArgs::Fork { fork, how })
}

/// The row's first promise. A page whose tree nobody wrote yet is forked; the first blocks are put in on the fork
/// alone, and an accept brings them in. A second fork then changes one block while the head's other block changes: an
/// agent proposes exactly what it read, Check-in asks, and one yes merges that, not what was written on the fork since.
/// The head shows both edits, and every pin named on the way still reads.
#[test]
fn a_fork_with_its_tree_is_edited_alone_and_brings_its_changes_back_beside_the_heads() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", false);
    let member = vault.let_in("a member", Some(home()));
    let preset = DocumentSelector::Preset {
        kind: outlines::PAGE,
        origin: outlines::origin("heron"),
    };
    let empty = read(&mut vault, None, preset, None);
    assert_eq!((empty.document, words(&empty).len()), (head, 0));

    let (first, base) = fork(&mut vault, Some(&member), head);
    assert_eq!(base, empty.at, "the empty tree is a base like any other");
    let two = [add(0, None, "one"), add(2, Some(Block::New(0)), "two")].concat();
    let saved = save(&mut vault, Some(&member), first, two);
    let on_fork = read(&mut vault, Some(&member), first, None);
    assert_eq!(words(&on_fork), ["one", "two"]);
    assert_eq!(on_fork.base, Some(base));
    let made = saved.layout.expect("its layout part").made;
    assert_eq!(made[0], Some(on_fork.blocks[0].children[0]));
    assert_eq!(
        read(&mut vault, None, head, None),
        empty,
        "nothing of it is on the head"
    );
    let moved = accept(&mut vault, first, AcceptHow::Merge);
    assert_eq!(moved.forks[0].state, ForkState::Merged);
    let pin = read(&mut vault, None, head, None);
    assert_eq!(words(&pin), ["one", "two"]);
    let [one, two] = pin.blocks[0].children[..] else {
        panic!("two blocks: {pin:?}")
    };

    let (second, _) = fork(&mut vault, Some(&member), head);
    save(
        &mut vault,
        Some(&member),
        second,
        vec![write(one, "one, on the fork")],
    );
    save(&mut vault, None, head, vec![write(two, "two, on the head")]);
    let ours = read(&mut vault, None, head, None);
    let theirs = read(&mut vault, None, second, None);
    assert_eq!(words(&ours), ["one", "two, on the head"]);
    assert_eq!(words(&theirs), ["one, on the fork", "two"]);

    // The vault's agents act only where a machine is named for them, and this one is named nowhere: its accept asks.
    vault.agents_act_only_where_named();
    let agent = vault.let_in_agent("an agent of the studio", Some(home()));
    let power = [verbs::ACCEPT];
    vault.give(
        Holder::person(agent.person),
        None,
        &power,
        Reach::At(home()),
    );
    let exact = AcceptArgs::ForkAt {
        fork: second,
        how: AcceptHow::Merge,
        at: theirs.at.clone(),
    };
    let held = vault.call_as(&agent.key, verbs::ACCEPT, &exact, home());
    assert!(
        matches!(held, CallAnswer::Held { .. }),
        "Check-in asks: {held:?}"
    );
    save(
        &mut vault,
        Some(&member),
        second,
        vec![write(one, "written since")],
    );
    let ran = vault.confirm_the_one_open_ask();
    let ran = ran.iter().filter(|receipt| receipt.verb == verbs::ACCEPT);
    assert_eq!(ran.filter(|r| r.end == ReceiptEnd::Applied).count(), 1);
    let both = read(&mut vault, None, head, None);
    assert_eq!(words(&both), ["one, on the fork", "two, on the head"]);
    for (line, seen) in [
        (head, &empty),
        (head, &pin),
        (head, &ours),
        (second, &theirs),
    ] {
        assert_eq!(&read(&mut vault, None, line, Some(&seen.at)), seen, "a pin");
    }
}

/// The second promise: two people, each on a machine of their own, put different words into one long block before the
/// machines meet; both machines then read both.
#[test]
fn two_machines_splice_one_long_block_and_both_read_both_words() {
    let mut first = vault();
    let head = page(&mut first, "heron", false);
    let member = first.let_in("a member", Some(home()));
    let long = LONG.repeat(200);
    save(&mut first, None, head, add(0, None, &long).to_vec());
    let block = read(&mut first, None, head, None).blocks[0].children[0];
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let near = long.replacen("heron", "grey heron", 1);
    let far = format!("{long}and flew");
    save(&mut first, None, head, vec![write(block, &near)]);
    save(&mut second, Some(&member), head, vec![write(block, &far)]);
    first.exchange_with(&mut second);
    let both = format!("{near}and flew");
    let here = read(&mut first, None, head, None);
    let there = read(&mut second, Some(&member), head, None);
    assert_eq!(words(&here), [both.as_str()]);
    assert_eq!(here, there, "one document on both machines");
}

/// The third promise: a switch is made only while the WHOLE base stands, its layout too, and makes the head read as the
/// fork; a version the page's pack keeps frozen says so, at that version alone, and reads the same after the next edit.
#[test]
fn a_switch_asks_for_the_whole_base_and_a_frozen_version_reads_the_same_after_the_next_edit() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", false);
    save(&mut vault, None, head, add(0, None, "one").to_vec());
    let block = read(&mut vault, None, head, None).blocks[0].children[0];
    let (stale, _) = fork(&mut vault, None, head);
    save(&mut vault, None, head, vec![write(block, "one more")]);
    let how = AcceptHow::Switch;
    let switch = AcceptArgs::Fork { fork: stale, how };
    let refusal = refused(vault.owner_answer(verbs::ACCEPT, &switch, home()));
    assert_eq!(
        refusal.word.as_str(),
        "documents.base_moved",
        "only the layout moved"
    );

    let (fork, _) = fork(&mut vault, None, head);
    save(&mut vault, None, fork, vec![write(block, "switched")]);
    let settled = accept(&mut vault, fork, how);
    assert_eq!(settled.forks[0].state, ForkState::Switched);
    let live = read(&mut vault, None, head, None);
    assert_eq!((words(&live), live.frozen), (vec!["switched"], false));

    let (document, at) = (head, live.at.clone());
    let keep = outlines::KeepArgs { document, at };
    let kept: DocumentCut = by(&mut vault, None, outlines::KEEP, &keep);
    let frozen = read(&mut vault, None, head, Some(&kept));
    assert!(frozen.frozen);
    save(&mut vault, None, head, vec![write(block, "edited after")]);
    let live = read(&mut vault, None, head, None);
    assert_eq!((words(&live), live.frozen), (vec!["edited after"], false));
    assert_eq!(read(&mut vault, None, head, Some(&kept)), frozen);
}

fn anchored(vault: &mut Vault, document: DocumentId, quote: &str, text: &str) -> AnchoredEdit {
    let start = TEXT.find(quote).expect("the quote stands") as u32;
    let make = AnchorArgs::Make {
        document,
        at: None,
        start,
        end: start + quote.len() as u32,
    };
    let AnchorSeen::Made(anchor) = by(vault, None, verbs::ANCHOR, &make) else {
        panic!("an anchor is made")
    };
    AnchoredEdit {
        placement: Placement::ReplaceQuotedSpan,
        anchor,
        text: text.into(),
    }
}

/// One save changes the text and the blocks together; its answer alone takes both back, and so does the undo of the
/// accept that brought such a save in: a block that was removed is there again, with its words, under a new id.
#[test]
fn a_save_of_text_and_blocks_and_its_accept_are_each_taken_back_whole() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", false);
    let two = [add(0, None, "one"), add(2, Some(Block::New(0)), "two")].concat();
    save(&mut vault, None, head, two);
    let before = read(&mut vault, None, head, None);
    let [one, two] = before.blocks[0].children[..] else {
        panic!("two blocks: {before:?}")
    };
    let (fork, _) = fork(&mut vault, None, head);
    let name = "state".to_string();
    let edits = vec![
        LayoutEdit::Move {
            block: Block::Of(two),
            under: Block::Root,
            after: None,
        },
        LayoutEdit::Remove {
            block: Block::Of(one),
        },
        LayoutEdit::Set {
            block: Block::Of(two),
            name,
            value: Some(CellValue::Value("read".into())),
        },
    ];
    let mut call = changes(fork, edits);
    call.plain.edits = vec![anchored(&mut vault, fork, "dawn", "dusk")];
    let saved: EditAnswer = by(&mut vault, None, verbs::EDIT, &call);
    assert_eq!(
        (saved.plain.said_new, words_of_text(&mut vault, fork)),
        (vec![true], TEXT.replace("dawn", "dusk"))
    );
    let settled = accept(&mut vault, fork, AcceptHow::Merge);
    let accepted = read(&mut vault, None, head, None);
    assert_eq!(words(&accepted), ["two"]);

    let as_before = |vault: &mut Vault, line: DocumentId| {
        let now = read(vault, None, line, None);
        assert_eq!(words(&now), ["one", "two"]);
        let blocks = &now.blocks[0].children;
        assert!(
            blocks[0] != one && blocks[1] == two,
            "a new id for the one that was gone"
        );
        assert!(now.blocks.iter().all(|block| block.cells.is_empty()));
        assert_eq!(words_of_text(vault, line), TEXT);
    };
    let layout = saved.layout.expect("its layout part");
    let cut = |text: Version, layout: Version| DocumentCut {
        text,
        layout: Some(layout),
    };
    let mut back = changes(fork, Vec::new());
    let entity = head.entity;
    let head_move = settled.forks[0].head_move.expect("a merge names its move");
    let undo = UndoAcceptArgs { entity, head_move };
    let undone: Settled = by(&mut vault, None, verbs::UNDO_ACCEPT, &undo);
    as_before(&mut vault, head);
    assert_eq!(
        undone.head,
        Some(read(&mut vault, None, head, None).at.text)
    );
    assert_eq!(
        read(&mut vault, None, head, Some(&accepted.at)),
        accepted,
        "the accepted version is there"
    );

    // The save's own answer takes it back on a line where it stands alone: a fork of the accepted version.
    let plain = ForkArgs {
        entity,
        at: Some(accepted.at.text.clone()),
        proposal: None,
        reason: None,
    };
    let at = accepted.at.layout.clone();
    let layout_part = Some(ForkLayout { at });
    let call = ForkCall {
        plain,
        layout: layout_part,
    };
    let opened: ForkAnswer = by(&mut vault, None, verbs::FORK, &call);
    let line = opened.plain.fork;
    back.plain.document = line;
    back.layout = Some(EditLayout::TakeBack {
        before: cut(saved.plain.before, layout.before),
        after: cut(saved.plain.after, layout.after),
    });
    let _: EditAnswer = by(&mut vault, None, verbs::EDIT, &back);
    as_before(&mut vault, line);
}

fn words_of_text(vault: &mut Vault, document: DocumentId) -> String {
    let at = None;
    match by(vault, None, verbs::READ, &ReadArgs::Text { document, at }) {
        DocumentSeen::Text(seen) => seen.text,
        other => panic!("a text read answers a text: {other:?}"),
    }
}

/// A cell's map that one call clears and makes again has the id it had and holds nothing, so what the call writes there
/// is compared with nothing: the words it held, those and one more, and others all read back whole.
#[test]
fn a_cells_map_cleared_and_made_again_in_one_call_reads_the_whole_text_the_call_writes() {
    let mut vault = vault();
    let (head, block) = page_with_a_block(&mut vault, outlines::PAGE);
    for (name, old, new) in [
        ("the same", "two", "two"),
        ("one more", "two", "one two"),
        ("others", "old", "new"),
    ] {
        let note = ContainerId::named(block, name);
        let first = vec![set_map(block, name), write(note, old)];
        save(&mut vault, None, head, first);
        let again = vec![
            set(block, name, None),
            set_map(block, name),
            write_new(1, new),
        ];
        save(&mut vault, None, head, again);
        assert_eq!(text_of(&mut vault, head, note), new, "{name}");
    }
}

/// The same of a cell that held a plain value in between, and of a write that names the map by its id.
#[test]
fn a_cells_map_replaced_by_a_value_and_made_again_reads_the_whole_text_written_by_its_id() {
    let mut vault = vault();
    let (head, block) = page_with_a_block(&mut vault, outlines::PAGE);
    let note = ContainerId::named(block, "note");
    let first = vec![set_map(block, "note"), write(note, "two")];
    save(&mut vault, None, head, first);
    let plain = Some(CellValue::Value("plain".into()));
    let again = vec![
        set(block, "note", plain),
        set_map(block, "note"),
        write(note, "one two"),
    ];
    save(&mut vault, None, head, again);
    assert_eq!(text_of(&mut vault, head, note), "one two");
}

/// A map goes with every map in it, in each layout that has cells: once the call has cleared or replaced the outer one
/// and made both again, the inner one reads the whole text the call writes.
#[test]
fn a_map_in_a_map_cleared_or_replaced_in_the_call_reads_the_whole_text_the_call_writes() {
    let mut vault = vault();
    for kind in [outlines::SHEET, outlines::DECK, outlines::PAGE] {
        let (head, block) = page_with_a_block(&mut vault, kind.clone());
        let plain = Some(CellValue::Value("plain".into()));
        for (name, gone) in [("cleared", None), ("replaced", plain)] {
            let outer = ContainerId::named(block, name);
            let note = ContainerId::named(outer, "note");
            let both = || vec![set_map(block, name), set_map(outer, "note")];
            let first = [both(), vec![write(note, "two")]].concat();
            save(&mut vault, None, head, first);
            let again = [
                vec![set(block, name, gone)],
                both(),
                vec![write_new(2, "one two")],
            ];
            save(&mut vault, None, head, again.concat());
            assert_eq!(text_of(&mut vault, head, note), "one two", "{kind}: {name}");
        }
    }
}

/// Of one block's writes in a call the last holds, whichever of its names each one uses, and whether or not the block
/// was dropped between them. A cell set to the map it holds keeps it: a write after that is still made on its words.
#[test]
fn the_last_write_of_a_cells_map_holds_by_whichever_of_its_names_each_write_calls_it() {
    let mut vault = vault();
    let (head, block) = page_with_a_block(&mut vault, outlines::PAGE);
    let note = ContainerId::named(block, "note");
    let (clear, map) = (|| set(block, "note", None), || set_map(block, "note"));
    save(&mut vault, None, head, vec![map(), write(note, "two")]);
    for (edits, left) in [
        (vec![map(), write_new(0, "one two")], "one two"),
        (
            vec![map(), write_new(0, "first"), write(note, "two")],
            "two",
        ),
        (
            vec![write(note, "first"), clear(), map(), write_new(2, "old")],
            "old",
        ),
        (
            vec![
                map(),
                write_new(0, "first"),
                clear(),
                map(),
                write(note, "new"),
            ],
            "new",
        ),
    ] {
        let asked = format!("{edits:?}");
        save(&mut vault, None, head, edits);
        assert_eq!(text_of(&mut vault, head, note), left, "{asked}");
    }
}

/// A block the call took out is gone with the blocks in it, so a write of one is refused, the words it held too. What
/// the call moved out of it first stands with its words, and so does a cell's map, which is no child to take out.
#[test]
fn a_write_of_a_block_the_call_took_out_is_refused_even_with_the_words_the_block_held() {
    let mut vault = vault();
    let (head, block) = page_with_a_block(&mut vault, outlines::PAGE);
    let note = ContainerId::named(block, "note");
    let (under, after) = (Block::Of(block), None);
    let first = vec![
        LayoutEdit::Insert { under, after },
        write_new(0, "two"),
        set_map(block, "note"),
        write(note, "old"),
    ];
    let saved = save(&mut vault, None, head, first);
    let inside = saved.layout.expect("its layout part").made[0].expect("a block");
    let before = read(&mut vault, None, head, None);
    let remove = |block| LayoutEdit::Remove {
        block: Block::Of(block),
    };
    for (gone, held) in [(block, "a block"), (inside, "two")] {
        let edit = changes(head, vec![remove(block), write(gone, held)]);
        let refusal = refused(vault.owner_answer(verbs::EDIT, &edit, home()));
        assert_eq!(refusal.word.as_str(), "memory.not_shown", "{held}");
    }
    assert_eq!(read(&mut vault, None, head, None), before);

    save(
        &mut vault,
        None,
        head,
        vec![remove(note), write(note, "an old note")],
    );
    assert_eq!(text_of(&mut vault, head, note), "an old note");
    let (moved, under) = (Block::Of(inside), Block::Root);
    let out = LayoutEdit::Move {
        block: moved,
        under,
        after,
    };
    save(
        &mut vault,
        None,
        head,
        vec![out, remove(block), write(inside, "one two")],
    );
    assert_eq!(text_of(&mut vault, head, inside), "one two");
}

/// A page whose kind admits no writer of this pack's is read, and no verb of the pack writes its layout: the owning
/// pack's own checks are passed by nobody.
#[test]
fn the_layout_of_a_page_that_admits_no_documents_writer_is_read_and_never_written() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", true);
    let before = read(&mut vault, None, head, None);
    let edit = changes(head, add(0, None, "one").to_vec());
    let plain = ForkArgs {
        entity: head.entity,
        at: None,
        proposal: None,
        reason: None,
    };
    let fork = ForkCall {
        plain,
        layout: Some(ForkLayout { at: None }),
    };
    let refusals = [
        vault.owner_answer(verbs::EDIT, &edit, home()),
        vault.owner_answer(verbs::FORK, &fork, home()),
    ];
    for refusal in refusals {
        assert_eq!(refused(refusal).word.as_str(), "memory.wrong_shape");
    }
    assert_eq!(read(&mut vault, None, head, None), before);
}

/// An erase of the page takes every line of it: the blocks of the head and of a fork, the words of old versions and of
/// what was taken back, the kept version and the forks' rows.
#[test]
fn an_erase_of_the_page_takes_the_words_of_every_block_on_every_line() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", false);
    let first = save(&mut vault, None, head, add(0, None, "OLD-MARKER").to_vec());
    let block = first.layout.expect("its layout part").made[0].expect("a block");
    let (document, at) = (head, read(&mut vault, None, head, None).at);
    let _: DocumentCut = by(
        &mut vault,
        None,
        outlines::KEEP,
        &outlines::KeepArgs { document, at },
    );
    let (fork, _) = fork(&mut vault, None, head);
    let and = |more: &str| vec![write(block, &format!("OLD-MARKER and {more}"))];
    save(&mut vault, None, fork, and("FORK-MARKER"));
    save(&mut vault, None, head, and("HEAD-MARKER"));
    let markers: [&[u8]; 3] = [b"OLD-MARKER", b"FORK-MARKER", b"HEAD-MARKER"];
    for marker in markers {
        assert!(
            !vault.tables_holding(marker).is_empty(),
            "it is stored first"
        );
    }
    vault.reopen();
    let entity = RowKey::by_id(TABLE_ENTITY, head.entity.id());
    vault.erase(&entity, home());
    let id = head.entity.id().to_stored();
    let rows = vault.stored_rows();
    let words = |key: &RowKey| key.table.as_str() == "memory.document" && key.key.starts_with(&id);
    let left = rows
        .iter()
        .filter(|(key, row)| words(key) && !row.body.is_empty());
    assert_eq!(left.count(), 0, "no operation of any line is left");
    for marker in markers {
        let tables = vault.tables_holding(marker);
        assert!(tables.is_empty(), "no table holds a word: {tables:?}");
    }
}

/// The bytes of the forms of this test, by the name each is declared under.
struct AsWalked(BTreeMap<Name, Vec<Vec<u8>>>);

impl FormWalker for AsWalked {
    /// Every one of the name's reads as the type the pack walks under it, and is written again to the byte.
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        for bytes in self.0.remove(&name).into_iter().flatten() {
            let form: T = postcard::from_bytes(&bytes).expect("it reads as walked");
            assert_eq!(postcard::to_allocvec(&form).as_ref(), Ok(&bytes), "{name}");
        }
    }

    fn bytes(&mut self, _name: Name) {}
}

fn bytes(form: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(form).expect("plain data")
}

/// A form beside a layout part: alone it is the plain form to the byte and to the JSON field, each alternative reads
/// back as it was written, and a byte past the plain form that names no layout part is refused. The bytes of both.
fn beside<P, F>(plain: P, with_layout: F) -> Vec<Vec<u8>>
where
    P: Serialize + Clone,
    F: From<P> + Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = |form: &F| serde_json::to_value(form).expect("plain data");
    let alone = F::from(plain.clone());
    assert_eq!(bytes(&alone), bytes(&plain));
    let both = vec![bytes(&alone), bytes(&with_layout)];
    assert_eq!(
        json(&alone),
        serde_json::to_value(&plain).expect("plain data")
    );
    for form in [alone, with_layout] {
        let written = bytes(&form);
        let (read, past) = postcard::take_from_bytes::<F>(&written).expect("it reads");
        assert_eq!((&read, past.len()), (&form, 0));
        let named: F = serde_json::from_value(json(&form)).expect("it reads by name");
        assert_eq!(named, form);
    }
    let past = [bytes(&plain), vec![7]].concat();
    assert!(postcard::from_bytes::<F>(&past).is_err());
    both
}

/// The forms before the row keep their bytes, those that took a layout beside them and those that gained an alternative
/// at their end, and each reads as the type the pack walks under its declared name; a stored fork's row without the new
/// field reads.
#[test]
fn every_plain_form_keeps_its_bytes_beside_the_layout_alternatives() {
    let id = Id::of(Purpose::new("documents.layout_line_test"), &[b"a page"]);
    let (entity, document) = (EntityId(id), DocumentId::head(EntityId(id)));
    let version = Version::default();
    let (before, after) = (version.clone(), version.clone());
    let mut walked = AsWalked(BTreeMap::new());
    let edit = changes(document, add(0, None, "one").to_vec());
    let both = beside(edit.plain.clone(), edit);
    walked.0.insert(names::EDIT_ARGS, both);
    let edited = Edited {
        document,
        before: before.clone(),
        after: after.clone(),
        taken_out: vec!["dawn".into()],
        said_new: vec![true],
        landed: vec![None],
    };
    let made = vec![Some(ContainerId::root(entity)), None];
    let layout = Some(EditedLayout {
        before,
        after,
        made,
    });
    let plain = edited.clone();
    let both = beside(edited, EditAnswer { plain, layout });
    walked.0.insert(names::EDITED, both);
    let ask = ForkArgs {
        entity,
        at: None,
        proposal: Some(id),
        reason: None,
    };
    let layout = Some(ForkLayout {
        at: Some(version.clone()),
    });
    let both = beside(ask.clone(), ForkCall { plain: ask, layout });
    walked.0.insert(names::FORK_ARGS, both);
    let forked = Forked {
        fork: document,
        base: version.clone(),
        proposal: id,
    };
    let layout = Some(ForkedLayout {
        base: version.clone(),
    });
    let plain = forked.clone();
    let both = beside(forked, ForkAnswer { plain, layout });
    walked.0.insert(names::FORKED, both);
    let settled = Settled {
        forks: Vec::new(),
        head: Some(version.clone()),
    };
    let layout = Some(SettledLayout {
        head: Some(version.clone()),
    });
    let plain = settled.clone();
    let both = beside(settled, SettleAnswer { plain, layout });
    walked.0.insert(names::SETTLED, both);

    let how = AcceptHow::Merge;
    let (fork, at, text_at, each) = (document, None, None, Vec::new());
    let accepts = [
        AcceptArgs::Fork { fork, how },
        AcceptArgs::Proposal {
            entity,
            proposal: id,
            how,
            each,
        },
        AcceptArgs::ForkAt {
            fork,
            how,
            at: DocumentCut::default(),
        },
    ];
    let accepts = accepts.map(|form| bytes(&form));
    assert_eq!(accepts.each_ref().map(|form| form[0]), [0, 1, 2]);
    walked.0.insert(names::ACCEPT_ARGS, accepts.into());
    let reads = [
        ReadArgs::Text { document, at: None },
        ReadArgs::ForkAgainstHead { fork },
        ReadArgs::Tree {
            entity,
            archived: false,
        },
        ReadArgs::Layout {
            document: document.into(),
            at,
            text_at,
        },
    ];
    let reads = reads.map(|form| bytes(&form));
    assert_eq!(reads.each_ref().map(|form| form[0]), [0, 1, 2, 3]);
    walked.0.insert(names::READ_ARGS, reads.into());
    pack_document_editing::forms(&mut walked);
    assert!(walked.0.is_empty(), "each is walked: {:?}", walked.0.keys());

    let row = ForkRow {
        fork,
        base: version,
        proposal: id,
        opener: Holder::person(id),
        rewrite: false,
        state: ForkState::Open,
        opened_at: Moment(0),
        reopened: None,
        layout_base: None,
    };
    let stored = serde_json::to_value(&row).expect("plain data");
    assert!(
        stored.get("layout_base").is_none(),
        "a row without one is as it was"
    );
    assert_eq!(
        serde_json::from_value::<ForkRow>(stored).expect("it reads"),
        row
    );
}
