//! A start that changes the view its child is given: what the board shows that child, and whoever the child starts.

use super::*;
use crate::set_up::{derivation, elsewhere, explained, kept, turn_edits};
use core_pack_api::base::hex;
use core_pack_api::definition::{
    Block, BlockId, BlockKind, ContextPatch, Cut, Edit, Field, FieldValue, Origin, Placed, Sparse,
};
use core_pack_api::rows::memory::TABLE_ENTITY;
use pack_agent_definitions::definition_forms::SaveInput;
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::fork_forms::{ForkArgs, SpawnInput};
use pack_context_board::forms::{BuildCall, FrameAnswer, FrameRef, ViewAsked};
use pack_context_board::words;
use proofs_host::holds;

const BEDS: &str = "water the beds";
const GATE: &str = "shut the gate";
const HENS: &str = "feed the hens";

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

fn change(edit: Edit) -> Act {
    act(board::LAYOUT_SET, &turn_edits(vec![edit]))
}

fn fold_worlds(folded: bool) -> Act {
    change(Edit::Set {
        block: BlockId::from("worlds"),
        value: FieldValue::Folded(folded),
    })
}

impl World {
    fn fork_args(&self, key: &str) -> ForkArgs {
        let start = self.spawn_args(key);
        ForkArgs {
            kind: "solo".into(),
            template: None,
            one_shot: None,
            need: start.need,
            prompt: start.prompt,
            narrowing: start.narrowing,
            id: start.id,
        }
    }

    fn child_in(&mut self, key: &str, context: ContextPatch) -> Id {
        self.spawn(SpawnInput::InContext {
            anchor: Some(self.anchor()),
            args: self.fork_args(key),
            context: Box::new(context),
        })
    }

    fn grandchild_in(&mut self, child: Id, key: &str, context: ContextPatch) -> Id {
        let input = SpawnInput::InContext {
            anchor: None,
            args: self.fork_args(key),
            context: Box::new(context),
        };
        let start = act(dispatch::SPAWN, &input);
        let spawned: Spawned = self.read(child, [start]);
        let args = MadeFromArgs {
            definition: self.agent.definition,
        };
        let made: Vec<MadeSeen> = self.vault.owner(agentdef::MADE_FROM, &args, home());
        let expected = child_id(&made[0].made, &Id::of(TEST, &[key.as_bytes()]));
        assert_eq!(spawned.child, expected);
        expected
    }

    fn says<const N: usize>(&mut self, child: Id, words: [&str; N]) -> [usize; N] {
        let text = self.read::<Frame>(child, [peek()]).state_text;
        words.map(|words| text.matches(words).count())
    }

    fn owner_makes(&mut self, edit: Edit, name: &str, turn: &RowKey) {
        let edits = turn_edits(vec![edit]);
        let build = turn_step(name, turn, Some(SHELF));
        let _: LayoutStaged = self.vault.owner(board::LAYOUT_SET, &edits, home());
        let _: Frame = self.vault.owner(board::FRAME_BUILD, &build, home());
    }

    fn version_saying(&mut self, id: &str) -> Cut {
        let call = explained(step("a look", Part::State, None));
        let seen: FrameAnswer = self.vault.owner(board::FRAME_PEEK, &call, home());
        let block = derivation(&seen)
            .blocks
            .iter()
            .find(|block| block.planned.path == [BlockId::from(id)])
            .expect("it is shown");
        match &block.planned.reasons[&Field::Text].from {
            Origin::Said(said) => said.cut.clone().expect("a view that he saved"),
            other => panic!("he says it: {other:?}"),
        }
    }

    fn child_folds(&mut self, child: Id, turn: &RowKey) -> (FrameRef, Vec<RowKey>) {
        // The filler would include the prompt in its own sources and mask a missing view dependency.
        let build = BuildCall {
            plain: turn_step("its own", turn, None),
            view: Some(ViewAsked::default()),
        };
        let made: FrameAnswer =
            self.read(child, [fold_worlds(true), act(board::FRAME_BUILD, &build)]);
        assert_eq!(section(&made.plain, "worlds").view, SectionView::Folded);
        (
            kept(&made.plain),
            made.view.expect("asked of the view").sources,
        )
    }

    fn refused(&mut self, child: Id, look: Act) -> Name {
        self.run(child, [look]).expect_err("nothing is shown").word
    }

    fn stores_the_words(&mut self) -> [bool; 2] {
        let in_a_cell = hex::encode(BEDS.as_bytes());
        let rows = self.vault.rows_and_reopen();
        [BEDS, in_a_cell.as_str()].map(|words| {
            rows.iter()
                .any(|(_, row)| holds(&row.body, words.as_bytes()))
        })
    }

    fn erase_source(&mut self, child: Id, source: &RowKey, frame: &FrameRef) {
        self.vault.erase(source, home());
        assert_eq!(self.refused(child, peek()), words::SOURCE_HIDDEN);
        let read = act(board::FRAME_READ, frame);
        assert_eq!(self.refused(child, read), words::FRAME_GONE);
    }

    fn goes_with(&mut self, child: Id, turn: &RowKey, source: &RowKey) {
        let (kept, made_from) = self.child_folds(child, turn);
        assert_eq!(self.says(child, [BEDS]), [1]);
        assert!(made_from.contains(source), "{made_from:?}");
        assert_eq!(self.stores_the_words(), [true, true]);

        self.erase_source(child, source, &kept);
        assert_eq!(self.stores_the_words(), [false, false]);
    }
}

/// Children started in the same turn inherit the view from the start of that turn.
#[test]
fn a_change_goes_on_to_the_childs_own_child_and_into_the_first_edit_of_its_view() {
    let (mut w, first) = World::open();
    let one = w.child_in("one", saying("mine", BEDS));
    assert_eq!(w.says(one, [BEDS, GATE]), [1, 0]);
    let two = w.grandchild_in(one, "two", saying("theirs", GATE));
    assert_eq!(w.says(two, [BEDS, GATE]), [1, 1]);

    let out = Edit::Remove {
        block: BlockId::from("mine"),
    };
    let build = turn_step("its own", &first, Some(SHELF));
    let _: Frame = w.read(one, [change(out), act(board::FRAME_BUILD, &build)]);
    assert_eq!(w.says(one, [BEDS, GATE]), [0, 0]);
    let three = w.grandchild_in(one, "three", saying("theirs", GATE));
    assert_eq!(w.says(three, [BEDS, GATE]), [1, 1], "of the turn it is of");

    // More edits than the states of the past a row keeps for the turn that is open.
    let folds = (0..10).map(|n| fold_worlds(n % 2 == 0));
    let _: LayoutStaged = w.read(one, folds);
    let four = w.grandchild_in(one, "four", saying("theirs", GATE));
    assert_eq!(w.says(four, [BEDS, GATE]), [0, 1]);
    assert_eq!(w.says(two, [BEDS, GATE]), [1, 1], "as it was opened");
}

#[test]
fn a_change_made_on_a_version_of_a_view_is_laid_on_that_version() {
    let (mut w, first) = World::open();
    let second = w.vault.keep_record("the second turn", home());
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

#[test]
fn a_child_whose_change_was_erased_is_shown_no_view() {
    let (mut w, first) = World::open();
    let brief = w.prompt.clone();
    let child = w.child_in("one", saying("mine", BEDS));
    assert_eq!(w.says(child, [BEDS]), [1]);
    let build = turn_step("kept", &first, None);
    let frame: Frame = w.read(child, [act(board::FRAME_BUILD, &build)]);
    w.erase_source(child, &brief, &kept(&frame));
}

#[test]
fn a_view_a_child_has_made_goes_with_what_its_start_was_asked() {
    let (mut w, first) = World::open();
    let brief = w.prompt.clone();
    let child = w.child_in("one", saying("mine", BEDS));
    w.goes_with(child, &first, &brief);
}

#[test]
fn a_view_a_child_has_made_goes_with_the_version_that_keeps_its_words() {
    let (mut w, first) = World::open();
    let save = SaveInput::Context {
        definition: w.agent.definition,
        after: Some(w.agent.version),
        context: saying("mine", BEDS),
    };
    let keeps: Saved = w.vault.owner(agentdef::SAVE, &save, home());
    let mut args = w.fork_args("one");
    args.template = Some("aria".into());
    let child = w.spawn(SpawnInput::Fork {
        anchor: Some(w.anchor()),
        args,
    });
    let version = RowKey::by_id(TABLE_ENTITY, keeps.version_id);
    w.goes_with(child, &first, &version);
}

/// The brief is outside the child's visible world, so the child cannot name the erased row.
#[test]
fn a_view_a_child_has_made_is_not_shown_once_its_words_were_erased_elsewhere() {
    let (mut w, first) = World::open();
    let brief = w.vault.keep_record("a brief of another world", elsewhere());
    w.prompt = brief.clone();
    let child = w.child_in("one", saying("mine", BEDS));
    w.child_folds(child, &first);
    assert_eq!(w.says(child, [BEDS]), [1]);
    w.vault.erase(&brief, elsewhere());
    assert_eq!(w.refused(child, peek()), words::SOURCE_HIDDEN);
}
