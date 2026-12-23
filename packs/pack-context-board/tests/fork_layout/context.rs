//! A start that changes the view its child is given: what the board shows that child, and whoever the child starts.

use super::*;
use crate::set_up::run;
use core_pack_api::definition::{
    Block, BlockId, BlockKind, ContextPatch, Cut, Edit, Field, FieldValue, Origin, Placed, Sparse,
};
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::fork_forms::{ForkArgs, SpawnInput};
use pack_context_board::forms::{
    BuildCall, FrameAnswer, FrameRef, LayoutCall, Select, ViewAsked, ViewEdits,
};
use pack_context_board::words;

const BEDS: &str = "water the beds";
const GATE: &str = "shut the gate";
const HENS: &str = "feed the hens";

/// The change that puts a block of these words first.
fn saying(id: &str, text: &str) -> ContextPatch {
    let placed = Placed {
        block: BlockId::from(id),
        new: true,
        kind: Some(BlockKind::Text),
        zone: BlockId::WHOLE,
        after: Vec::new(),
    };
    let says = Sparse::default().saying(id, FieldValue::Text(text.into()));
    ContextPatch {
        placed: vec![placed],
        said: says.said,
        ..ContextPatch::default()
    }
}

/// The two calls that make `edit` part of the view of whoever makes them: the edit, and a build of `turn`.
fn making(edit: Edit, name: &str, turn: &RowKey) -> (LayoutCall, BuildArgs) {
    let view = ViewEdits {
        select: Select::Turn,
        edits: vec![edit],
    };
    let edits = LayoutCall {
        plain: LayoutEdits { edits: Vec::new() },
        view: Some(view),
    };
    (edits, of_turn(name, turn))
}

impl World {
    /// The start of a child under `key` with `context` in the call, from the one definition by its name or, by a run of
    /// its own agent, from nothing named.
    fn start_in(&self, named: bool, key: &str, context: ContextPatch) -> SpawnInput {
        let start = self.spawn_args(key);
        SpawnInput::InContext {
            anchor: named.then_some((start.definition, start.version)),
            args: ForkArgs {
                kind: "solo".into(),
                template: None,
                one_shot: None,
                need: start.need,
                prompt: start.prompt,
                narrowing: start.narrowing,
                id: start.id,
            },
            context: Box::new(context),
        }
    }

    /// The Owner opens a child with `context`.
    fn child_in(&mut self, key: &str, context: ContextPatch) -> Id {
        let start = self.start_in(true, key, context);
        let spawned: Spawned = self.vault.owner(dispatch::SPAWN, &start, home());
        spawned.child
    }

    /// `child` opens one of its own with `context`.
    fn grandchild_in(&mut self, child: Id, key: &str, context: ContextPatch) -> Id {
        let start = act(dispatch::SPAWN, &self.start_in(false, key, context));
        self.does(child, &[start]);
        let made_from = MadeFromArgs {
            definition: self.saved.made.definition,
        };
        let made: Vec<MadeSeen> = self.vault.owner(agentdef::MADE_FROM, &made_from, home());
        child_id(&made[0].made, &Id::of(TEST, &[key.as_bytes()]))
    }

    /// How often the board that `child` is shown says each of `words`.
    fn says<const N: usize>(&mut self, child: Id, words: [&str; N]) -> [usize; N] {
        let text = World::frame(&self.does(child, &[peek()])).state_text;
        words.map(|words| text.matches(words).count())
    }

    /// The Owner makes `edit` part of his own view.
    fn owner_makes(&mut self, edit: Edit, name: &str, turn: &RowKey) {
        let (edits, build) = making(edit, name, turn);
        let _: LayoutStaged = self.vault.owner(board::LAYOUT_SET, &edits, home());
        let _: Frame = self.vault.owner(board::FRAME_BUILD, &build, home());
    }

    /// The version of the Owner's view that says the words of the block `id`.
    fn version_saying(&mut self, id: &str) -> Cut {
        let view = ViewAsked {
            explain: true,
            ..ViewAsked::default()
        };
        let call = BuildCall {
            plain: step("a look", Part::State, None),
            view: Some(view),
        };
        let seen: FrameAnswer = self.vault.owner(board::FRAME_PEEK, &call, home());
        let why = seen.view.and_then(|view| view.derivation);
        let blocks = why.expect("asked why").blocks;
        let mut blocks = blocks.into_iter();
        let block = blocks.find(|block| block.planned.path == [BlockId::from(id)]);
        let block = block.expect("it is shown").planned;
        match &block.reasons[&Field::Text].from {
            Origin::Said(said) => said.cut.clone().expect("a view that he saved"),
            other => panic!("he says it: {other:?}"),
        }
    }
}

/// What a start changes of the view goes on with the work: the child of a child is given it too, under what its own
/// start changes. An edit the child makes of its view has the change in it, and as ever nobody who is started in that
/// same turn is given the edit. Where a turn has only views of the child's own to go on with, nothing is laid again.
#[test]
fn a_change_goes_on_to_the_childs_own_child_and_into_the_first_edit_of_its_view() {
    let mut w = World::open();
    let (first, _) = two_turns(&mut w);
    let one = w.child_in("one", saying("mine", BEDS));
    assert_eq!(w.says(one, [BEDS, GATE]), [1, 0]);
    let two = w.grandchild_in(one, "two", saying("theirs", GATE));
    assert_eq!(w.says(two, [BEDS, GATE]), [1, 1]);

    let out = Edit::Remove {
        block: BlockId::from("mine"),
    };
    let (edits, build) = making(out, "its own", &first);
    let makes = [
        act(board::LAYOUT_SET, &edits),
        act(board::FRAME_BUILD, &build),
    ];
    w.does(one, &makes);
    assert_eq!(w.says(one, [BEDS, GATE]), [0, 0]);
    let three = w.grandchild_in(one, "three", saying("theirs", GATE));
    assert_eq!(w.says(three, [BEDS, GATE]), [1, 1], "of the turn it is of");

    // More edits than the states of the past a row keeps for the turn that is open.
    let folds = (0..10).map(|n| {
        let set = Edit::Set {
            block: BlockId::from("worlds"),
            value: FieldValue::Folded(n % 2 == 0),
        };
        act(board::LAYOUT_SET, &making(set, "a fold", &first).0)
    });
    w.does(one, &folds.collect::<Vec<_>>());
    let four = w.grandchild_in(one, "four", saying("theirs", GATE));
    assert_eq!(w.says(four, [BEDS, GATE]), [0, 1]);
    assert_eq!(w.says(two, [BEDS, GATE]), [1, 1], "as it was opened");
}

/// A change may name the version of a view it is made on. Its child is given that version, whatever the view has become
/// since; the child of a start that names none is given the view as it is.
#[test]
fn a_change_made_on_a_version_of_a_view_is_laid_on_that_version() {
    let mut w = World::open();
    let (first, second) = two_turns(&mut w);
    let put = Edit::Put {
        block: Block::new("mine", BlockKind::Text).with(FieldValue::Text(BEDS.into())),
        after: None,
    };
    w.owner_makes(put, "one", &first);
    let then = w.version_saying("mine");
    let set = Edit::Set {
        block: BlockId::from("mine"),
        value: FieldValue::Text(GATE.into()),
    };
    w.owner_makes(set, "two", &second);

    let pinned = ContextPatch {
        pin: Some(then),
        ..saying("more", HENS)
    };
    let pinned = w.child_in("pinned", pinned);
    assert_eq!(w.says(pinned, [BEDS, GATE, HENS]), [1, 0, 1]);
    let follows = w.child_in("follows", saying("more", HENS));
    assert_eq!(w.says(follows, [BEDS, GATE, HENS]), [0, 1, 1]);
}

/// The words of a change go with what the start was asked, and so does each frame that was kept with them. The child is
/// shown no view from then on, not one without the change.
#[test]
fn a_child_whose_change_was_erased_is_shown_no_view() {
    let mut w = World::open();
    let (first, brief) = two_turns(&mut w);
    w.prompt = brief.clone();
    let child = w.child_in("one", saying("mine", BEDS));
    assert_eq!(w.says(child, [BEDS]), [1]);
    let build = BuildArgs {
        turn: Some(first),
        ..step("kept", Part::State, None)
    };
    let kept = World::frame(&w.does(child, &[act(board::FRAME_BUILD, &build)]));
    let kept = FrameRef {
        run: run(),
        frame: kept.frame.expect("it is kept"),
    };

    let _ = w.vault.erase(&brief, home());
    let looks = [
        (peek(), words::SOURCE_HIDDEN),
        (act(board::FRAME_READ, &kept), words::FRAME_GONE),
    ];
    for (look, word) in looks {
        let verb = look.verb.clone();
        let seen = w.does(child, &[look]);
        let refusal = World::last(&seen, &[verb]).answered;
        assert_eq!(refusal.expect_err("no view").word, word);
    }
}
