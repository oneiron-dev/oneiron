//! A dispatch child's layout, in a real, rooted vault: children are opened by the real `dispatch.spawn` and every act
//! made in one carries the run the Gate proved. Each child starts on the layout that was in force, when it was opened,
//! for whoever opened it, and keeps a layout of its own from then on. The seat is a stand-in that makes the acts it is
//! handed, one a step; what the board and a section's filler were asked and answered is read beside their bodies.

#[allow(
    dead_code,
    reason = "the set-up of the board's whole suite; this target needs a part of it"
)]
#[path = "board/set_up.rs"]
mod set_up;

use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::kinds::TABLE_RUN_LAYOUT;
use core_machine::MachineId;
use core_machine::acts::AgentNamed;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::board_layout_key;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Narrowing, Pin, Undo, VerbDecl, Version,
};
use pack_agent_definitions::forms::{
    AdmitArgs, Bound, Definition, MadeFromArgs, MadeSeen, SaveArgs, Saved,
};
use pack_agent_definitions::verbs as agentdef;
use pack_agent_dispatch::forms::{
    SeatDescribed, SeatEnd, SeatEnded, SeatNoted, SeatRun, SpawnArgs, Spawned, names as seat_form,
};
use pack_agent_dispatch::{ports as seat_port, verbs as dispatch};
use pack_context_board::forms::{
    ActorClass, BuildArgs, FoldArgs, Folded, Frame, FrameRef, LayoutEdit, LayoutEdits,
    LayoutStaged, Part, SectionRequest, SectionView, WhoFilter,
};
use pack_context_board::layout::{FoldBaseline, Layout, SectionFilter, SectionFold, SectionLayout};
use pack_context_board::{keys, kinds, verbs as board};
use proofs_host::{Build, LetIn, Vault, decode};
use proptest::prelude::*;
use serde::Serialize;
use set_up::{Fills, SHELF, home, note, owner_confirming, owner_sets, rows_in, shelf, step};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("board.fork_layout_test");
const SHELF_FILLS: Name = Name::new("shelf.board_section");

const DESK: Name = Name::new("desk");
const DESK_DESCRIBE: Name = Name::new("desk.describe");
const DESK_RUN: Name = Name::new("desk.run");
const DESK_NOTE: Name = Name::new("desk.note");

/// One act of a child: made as the child's agent, or by the seat itself, as the loop's seat reads the board for the
/// model's window.
#[derive(Clone)]
struct Act {
    verb: Name,
    input: Vec<u8>,
    at: Place,
    by_the_seat: bool,
}

type Script = Arc<Mutex<BTreeMap<Id, VecDeque<Act>>>>;

/// The stand-in seat: at each step of a child it makes the next act it was handed for that child, and parks.
struct Desk(Declaration, Script);

fn desk() -> Declaration {
    let mut d = Declaration::new(DESK, Version::new(0, 1, 0));
    let effect = Name::new("desk.nothing");
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    d.ports_filled = vec![seat_port::SEAT];
    d.verbs = vec![
        VerbDecl::read(
            DESK_DESCRIBE,
            seat_form::SEAT_NOTHING,
            seat_form::SEAT_DESCRIBED,
        )
        .filling(seat_port::SEAT, seat_port::SEAT_DESCRIBE),
        VerbDecl::write(
            DESK_RUN,
            seat_form::SEAT_RUN,
            seat_form::SEAT_ENDED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effect],
        )
        .filling(seat_port::SEAT, seat_port::SEAT_RUN),
        VerbDecl::read(DESK_NOTE, seat_form::SEAT_NOTE, seat_form::SEAT_NOTED)
            .filling(seat_port::SEAT, seat_port::SEAT_NOTE),
    ];
    let asked = [
        DESK_DESCRIBE,
        DESK_RUN,
        DESK_NOTE,
        board::FRAME_PEEK,
        SHELF_FILLS,
        powers::READ,
    ];
    d.grant_asked.powers = asked.into_iter().collect();
    d.words.error_words = vec![Name::new("desk.unreadable")];
    d
}

fn answer<T: Serialize>(output: &T) -> Answer {
    Answer {
        output: postcard::to_allocvec(output).expect("plain data"),
        ..Answer::default()
    }
}

impl CompiledBody for Desk {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &DESK_DESCRIBE {
            return Ok(answer(&SeatDescribed { outside: false }));
        }
        if name == &DESK_NOTE {
            return Ok(answer(&SeatNoted { taken: false }));
        }
        let run: SeatRun = decode(&decode::<ActInput>(input).args);
        let next = self
            .1
            .lock()
            .unwrap()
            .get_mut(&run.id)
            .and_then(VecDeque::pop_front);
        if let Some(act) = next {
            let place = Some(act.at);
            let _ = match act.by_the_seat {
                true => core.call_verb(&act.verb, &act.input),
                false => core.forward(&act.verb, &act.input, &Narrowing { verbs: None, place }),
            };
        }
        // Every step leaves another mark, so that each is a step of its own.
        let steps: u64 = run.left.map_or(0, |left| decode(&left));
        let left = postcard::to_allocvec(&(steps + 1)).expect("plain data");
        let end = SeatEnd::Parked { after_ms: 0, left };
        Ok(answer(&SeatEnded {
            end,
            undone: Vec::new(),
            streams: Vec::new(),
        }))
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// What one body was asked and answered, and the run the Gate proved for the act.
#[derive(Clone)]
struct Seen {
    verb: Name,
    run: Option<Id>,
    args: Vec<u8>,
    answered: Result<Vec<u8>, Refusal>,
}

type Log = Arc<Mutex<Vec<Seen>>>;

/// A real body with a log beside it.
struct Watched<B>(B, Log);

impl<B: CompiledBody> CompiledBody for Watched<B> {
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
        let answer = self.0.call(name, cx, view, input, core);
        let answered = answer
            .as_ref()
            .map(|a| a.output.clone())
            .map_err(Refusal::clone);
        let args = decode::<ActInput>(input).args;
        let run = core.agent_run().map(|run| run.id);
        self.1.lock().unwrap().push(Seen {
            verb: name.clone(),
            run,
            args,
            answered,
        });
        answer
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

/// The layout one frame was made under, as it is seen from outside: how the two sections stand, the share of the cap
/// the filler was given for its own, and what it was told of that section's fold and filter.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Laid {
    worlds: Option<SectionView>,
    shelf: Option<SectionView>,
    share: u32,
    kept_open: Vec<RowKey>,
    who: Option<WhoFilter>,
}

fn view_of(frame: &Frame, section: &str) -> Option<SectionView> {
    frame
        .sections
        .iter()
        .find(|shown| shown.key == section)
        .map(|shown| shown.view)
}

/// A vault with the board, one filler, the packs that open a child, and one agent that is a definition's resident.
struct World {
    vault: Vault,
    script: Script,
    log: Log,
    agent: Id,
    saved: Saved,
    prompt: RowKey,
}

fn share(section: &str, percent: u8) -> LayoutEdit {
    LayoutEdit::Share {
        section: section.into(),
        percent: Some(percent),
    }
}

fn fold(section: &str, keep: &[RowKey]) -> LayoutEdit {
    LayoutEdit::Fold {
        section: section.into(),
        note: None,
        keep: keep.to_vec(),
    }
}

fn unfold(section: &str) -> LayoutEdit {
    LayoutEdit::Unfold {
        section: section.into(),
    }
}

fn filter(section: &str, who: WhoFilter) -> LayoutEdit {
    LayoutEdit::Filter {
        section: section.into(),
        who: Some(who),
        status: vec!["open".into()],
    }
}

fn act<T: Serialize>(verb: Name, args: &T) -> Act {
    let args = postcard::to_allocvec(args).expect("plain data");
    let input = ActInput {
        args,
        ..ActInput::default()
    }
    .encode();
    Act {
        verb,
        input,
        at: home(),
        by_the_seat: false,
    }
}

fn set(edits: &[LayoutEdit]) -> Act {
    act(
        board::LAYOUT_SET,
        &LayoutEdits {
            edits: edits.to_vec(),
        },
    )
}

fn of_turn(name: &str, turn: &RowKey) -> BuildArgs {
    BuildArgs {
        turn: Some(turn.clone()),
        ..step(name, Part::State, Some(SHELF))
    }
}

fn peek() -> Act {
    act(board::FRAME_PEEK, &step("a look", Part::State, Some(SHELF)))
}

impl World {
    fn open() -> World {
        World::with_the_board(true)
    }

    fn with_the_board(installed: bool) -> World {
        let (script, log) = (Script::default(), Log::default());
        let (shelf, shelf_body) = shelf(SHELF, Fills::Notes);
        let build = Build::default()
            .with_pack(
                pack_context_board::declaration(),
                Watched(pack_context_board::body(), log.clone()),
            )
            .with_pack(
                proofs_test_client::declaration(),
                proofs_test_client::body(),
            )
            .with_pack(shelf.clone(), Watched(shelf_body, log.clone()))
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
            .with_pack(desk(), Desk(desk(), script.clone()));
        let mut vault = Vault::open(build);
        for pack in [
            proofs_test_client::declaration(),
            pack_agent_definitions::declaration(),
            pack_agent_dispatch::declaration(),
        ] {
            vault.install(&pack);
        }
        if installed {
            vault.install(&pack_context_board::declaration());
            vault.install(&shelf);
        }
        vault.install(&desk());
        vault.never_ask_for_reversible_work();
        let prompt = note(&mut vault, "the child's brief", home());
        let bound = [
            board::FRAME_BUILD,
            board::FRAME_PEEK,
            board::FRAME_READ,
            board::FRAME_DROP,
            board::LAYOUT_SET,
            SHELF_FILLS,
            dispatch::SPAWN,
            agentdef::GET,
            agentdef::SEAT_OF,
            proofs_test_client::verbs::PUT,
            powers::READ,
        ];
        let fields = Definition {
            name: "aria".into(),
            description: "a stand-in agent".into(),
            instructions: "do the steps".into(),
            seat: Some(DESK),
            bound: Bound {
                verbs: bound.to_vec(),
                places: Vec::new(),
                propose_only: false,
            },
            ..Definition::default()
        };
        let save = SaveArgs {
            definition: None,
            after: None,
            fields,
        };
        let saved: Saved = vault.owner(agentdef::SAVE, &save, home());
        let (definition, version) = (saved.made.definition, saved.made.version);
        let admit = AdmitArgs {
            definition,
            version,
        };
        let answer = vault.owner_answer(agentdef::ADMIT, &admit, home());
        vault.done_or_confirmed(answer, &agentdef::ADMIT);
        let made_from = MadeFromArgs { definition };
        let made: Vec<MadeSeen> = vault.owner(agentdef::MADE_FROM, &made_from, home());
        let agent = made[0].made;
        let machine = MachineId(vault.this_machine().id);
        let named = AgentNamed {
            agent: PersonId(agent),
            machine,
            moved_from: None,
        };
        let answer = vault.owner_answer(NAME_AGENT, &named, core_vault::log::log_place());
        vault.done_or_confirmed(answer, &NAME_AGENT);
        World {
            vault,
            script,
            log,
            agent,
            saved,
            prompt,
        }
    }

    fn spawn_args(&self, key: &str) -> SpawnArgs {
        SpawnArgs {
            definition: self.saved.made.definition,
            version: Some(self.saved.made.version),
            need: Name::new("board.fork_layout_test"),
            prompt: self.prompt.clone(),
            narrowing: None,
            id: Some(Id::of(TEST, &[key.as_bytes()])),
        }
    }

    /// The Owner opens a child of the one agent at `home`; the same `key` again names the same child.
    fn child(&mut self, key: &str) -> Id {
        let args = self.spawn_args(key);
        let spawned: Spawned = self.vault.owner(dispatch::SPAWN, &args, home());
        spawned.child
    }

    /// `child` makes these acts, one a step; what the bodies were asked and answered in it.
    fn does(&mut self, child: Id, acts: &[Act]) -> Vec<Seen> {
        let before = self.log.lock().unwrap().len();
        self.script
            .lock()
            .unwrap()
            .entry(child)
            .or_default()
            .extend(acts.iter().cloned());
        let left = |script: &Script| script.lock().unwrap().get(&child).map_or(0, VecDeque::len);
        for _ in 0..12 * acts.len() {
            if left(&self.script) == 0 {
                break;
            }
            self.vault.tick_reports(1);
        }
        assert_eq!(
            left(&self.script),
            0,
            "the child took every step it was handed"
        );
        let log = self.log.lock().unwrap();
        log[before..]
            .iter()
            .filter(|seen| seen.run == Some(child))
            .cloned()
            .collect()
    }

    /// The last act of `seen` that called one of `verbs`.
    fn last(seen: &[Seen], verbs: &[Name]) -> Seen {
        let found = seen.iter().rev().find(|seen| verbs.contains(&seen.verb));
        found
            .unwrap_or_else(|| panic!("no act of {verbs:?} was seen"))
            .clone()
    }

    fn frame(seen: &[Seen]) -> Frame {
        let made = World::last(seen, &[board::FRAME_PEEK, board::FRAME_BUILD]);
        decode(&made.answered.expect("a frame"))
    }

    /// The last frame of `seen` and the layout it was made under.
    fn laid(seen: &[Seen]) -> (Frame, Laid) {
        let frame = World::frame(seen);
        let asked: SectionRequest = decode(&World::last(seen, &[SHELF_FILLS]).args);
        let laid = Laid {
            worlds: view_of(&frame, "worlds"),
            shelf: view_of(&frame, "shelf"),
            share: asked.budget_tokens * 100 / frame.budget_tokens,
            kept_open: asked.layout.keep,
            who: asked.layout.who,
        };
        (frame, laid)
    }

    /// What a peek in `child` shows.
    fn child_sees(&mut self, child: Id) -> Laid {
        let seen = self.does(child, &[peek()]);
        World::laid(&seen).1
    }

    /// `child` stages `edits` and makes them its layout in force by a keeping build of `turn`; that build's frame.
    fn child_applies(
        &mut self,
        child: Id,
        name: &str,
        turn: &RowKey,
        edits: &[LayoutEdit],
    ) -> Frame {
        let build = act(board::FRAME_BUILD, &of_turn(name, turn));
        let seen = self.does(child, &[set(edits), build]);
        World::laid(&seen).0
    }

    /// What a peek of the Owner (`None`), or of the agent in a session of its own, shows outside every child.
    fn session_sees(&mut self, who: Option<LetIn>) -> Laid {
        let before = self.log.lock().unwrap().len();
        let key = who.map(|who| who.key);
        let args = step("a look", Part::State, Some(SHELF));
        let _: Frame = self.vault.done_by(key, board::FRAME_PEEK, &args, home());
        let log = self.log.lock().unwrap();
        World::laid(&log[before..]).1
    }

    fn session_sets(&mut self, who: Option<LetIn>, edits: &[LayoutEdit]) {
        let key = who.map(|who| who.key);
        let edits = LayoutEdits {
            edits: edits.to_vec(),
        };
        let _: LayoutStaged = self.vault.done_by(key, board::LAYOUT_SET, &edits, home());
    }

    /// The same, applied by a keeping build of `turn`.
    fn session_applies(
        &mut self,
        who: Option<LetIn>,
        name: &str,
        turn: &RowKey,
        edits: &[LayoutEdit],
    ) -> Frame {
        self.session_sets(who.clone(), edits);
        let key = who.map(|who| who.key);
        self.vault
            .done_by(key, board::FRAME_BUILD, &of_turn(name, turn), home())
    }

    /// The bodies of the stored rows of one table.
    fn bodies(&mut self, table: &Name) -> Vec<Vec<u8>> {
        let rows = self.vault.stored_rows().into_iter();
        let bodies = rows
            .filter(|(key, _)| &key.table == table)
            .map(|(_, row)| row.body.to_vec());
        let bodies = bodies.collect();
        self.vault.reopen();
        bodies
    }
}

/// The layout of a reader who has set none.
fn plain() -> Laid {
    let full = Some(SectionView::Full);
    Laid {
        worlds: full,
        shelf: full,
        share: 100,
        kept_open: Vec::new(),
        who: None,
    }
}

fn two_turns(w: &mut World) -> (RowKey, RowKey) {
    (
        note(&mut w.vault, "the first turn", home()),
        note(&mut w.vault, "the second turn", home()),
    )
}

/// The row's own sentence.
#[test]
fn two_children_of_one_agent_at_one_place_start_on_the_parents_applied_layout_and_an_edit_in_one_leaves_the_other_and_the_parent_as_they_were()
 {
    let mut w = World::open();
    let (first, second) = two_turns(&mut w);
    let of_the_parent = [
        share("shelf", 40),
        fold("shelf", &[]),
        filter("shelf", WhoFilter::Mine),
    ];
    let built = w.session_applies(None, "parent one", &first, &of_the_parent);
    let who = Some(WhoFilter::Mine);
    let at_the_split = Laid {
        shelf: Some(SectionView::Folded),
        share: 40,
        who,
        ..plain()
    };
    assert_eq!(
        w.session_sees(None),
        at_the_split,
        "the parent's own layout is in force: {built:?}"
    );
    // Edits of every kind wait in the parent when the children are opened.
    let waiting = [
        share("shelf", 10),
        unfold("shelf"),
        filter("shelf", WhoFilter::Class(ActorClass::Agent)),
        filter("shelf", WhoFilter::Group(Id::of(TEST, &[b"a group"]))),
        filter("shelf", WhoFilter::Actor(w.agent)),
        filter("worlds", WhoFilter::Mine),
        LayoutEdit::Reset {
            section: "worlds".into(),
        },
        fold("worlds", &[]),
    ];
    w.session_sets(None, &waiting);
    let (a, b) = (w.child("a"), w.child("b"));
    assert_ne!(a, b);
    // The parent goes on: its waiting edits come into force.
    let _: Frame = w
        .vault
        .owner(board::FRAME_BUILD, &of_turn("parent two", &second), home());
    let who = Some(WhoFilter::Actor(w.agent));
    let later = Laid {
        worlds: Some(SectionView::Folded),
        share: 10,
        who,
        ..plain()
    };
    assert_eq!(w.session_sees(None), later, "the parent's layout moved on");
    assert_eq!(
        rows_in(&mut w.vault, &kinds::LAYOUT),
        1,
        "only the parent has stored a layout"
    );
    assert_eq!(
        w.child_sees(a),
        at_the_split,
        "a child starts on the split's fold and share"
    );
    assert_eq!(w.child_sees(b), at_the_split, "and so does the other");
    assert_eq!(
        rows_in(&mut w.vault, &kinds::LAYOUT),
        1,
        "a peek stores nothing"
    );
    // One child stages an edit and applies it.
    w.child_applies(
        a,
        "child one",
        &first,
        &[unfold("shelf"), share("shelf", 25)],
    );
    let of_a = Laid {
        share: 25,
        who: Some(WhoFilter::Mine),
        ..plain()
    };
    let everyone = |w: &mut World| (w.child_sees(a), w.child_sees(b), w.session_sees(None));
    let expected = (of_a, at_the_split, later);
    assert_eq!(everyone(&mut w), expected, "the edit is the one child's");
    w.vault.reopen();
    assert_eq!(
        everyone(&mut w),
        expected,
        "and it stands after a close and a reopen"
    );
    assert_eq!(
        rows_in(&mut w.vault, &kinds::LAYOUT),
        2,
        "the parent's row and the one child's"
    );
}

/// What only waits in the parent is not the child's to apply, what is staged in the parent before a child looks for
/// the first time is not seen by it, and a second call of one spawn binds nothing again.
#[test]
fn a_repeated_spawn_keeps_the_childs_first_start_whatever_the_parent_staged_or_applied_before_the_child_first_looked()
 {
    let mut w = World::open();
    let (first, second) = two_turns(&mut w);
    w.session_applies(None, "parent one", &first, &[share("shelf", 40)]);
    let at_the_split = Laid {
        share: 40,
        ..plain()
    };
    let child = w.child("one");
    let bound = w.bodies(&TABLE_RUN_LAYOUT);
    assert_eq!(
        bound.len(),
        1,
        "the child's start is bound in the commit that opens it"
    );
    w.session_sets(None, &[share("shelf", 10)]);
    assert_eq!(w.child("one"), child, "the repeat answers the same child");
    assert_eq!(
        w.child_sees(child),
        at_the_split,
        "an edit staged after the split is the parent's"
    );
    w.session_applies(None, "parent two", &second, &[fold("shelf", &[])]);
    assert_eq!(w.child("one"), child);
    assert_eq!(
        w.bodies(&TABLE_RUN_LAYOUT),
        bound,
        "the start is written once"
    );
    assert_eq!(
        w.child_sees(child),
        at_the_split,
        "a child that kept no frame yet has its start"
    );
    // The child's own first build applies nothing that waits elsewhere, and stores no layout.
    let build = act(board::FRAME_BUILD, &of_turn("child one", &first));
    let seen = w.does(child, &[build]);
    assert_eq!(World::laid(&seen).1, at_the_split);
    assert_eq!(
        rows_in(&mut w.vault, &kinds::LAYOUT),
        1,
        "the one stored layout is the parent's"
    );
}

/// The run a caller names is its own word: the child is the one the Gate proved. Two children that name one run and
/// one step keep a frame each, and the turn after which an edit applies is counted in the child's own frames.
#[test]
fn a_run_named_in_the_arguments_selects_no_layout_and_two_children_that_name_one_run_and_step_keep_a_frame_each()
 {
    let mut w = World::open();
    let (first, second) = two_turns(&mut w);
    w.session_applies(None, "parent one", &first, &[share("shelf", 40)]);
    let (a, b) = (w.child("a"), w.child("b"));
    let of_a = w.child_applies(a, "child one", &first, &[share("shelf", 25)]);
    // The other child names the first one's run, and so does the parent's session.
    let named = BuildArgs {
        run: a,
        ..of_turn("a look", &first)
    };
    let seen = w.does(b, &[act(board::FRAME_PEEK, &named)]);
    assert_eq!(
        World::laid(&seen).1.share,
        40,
        "naming another child's run gives none of its layout"
    );
    let before = w.log.lock().unwrap().len();
    let _: Frame = w.vault.owner(board::FRAME_PEEK, &named, home());
    let parents = World::laid(&w.log.lock().unwrap()[before..]).1;
    assert_eq!(
        parents.share, 40,
        "a session that names a child's run has its own layout"
    );
    // The same run and step as the first child's kept frame: the edit applies in the turn the first child built in,
    // since this child has kept no frame of it, and the frame is this child's own.
    let of_b = w.child_applies(b, "child one", &first, &[share("shelf", 30)]);
    assert_ne!(of_a.frame, of_b.frame, "one frame each");
    assert_eq!((w.child_sees(a).share, w.child_sees(b).share), (25, 30));
    // In its own next turn, and not before, a later edit of the second child applies.
    let build = |name: &str, turn| act(board::FRAME_BUILD, &of_turn(name, turn));
    let seen = w.does(b, &[set(&[share("shelf", 35)]), build("child two", &first)]);
    assert_eq!(
        World::laid(&seen).1.share,
        30,
        "still the turn the edit was staged in"
    );
    let seen = w.does(b, &[build("child three", &second)]);
    assert_eq!(World::laid(&seen).1.share, 35);
    // A frame of another child is not here for this one.
    let read = FrameRef {
        run: set_up::run(),
        frame: of_a.frame.expect("a kept frame"),
    };
    let seen = w.does(b, &[act(board::FRAME_READ, &read)]);
    let refused = seen
        .last()
        .expect("the read")
        .answered
        .as_ref()
        .expect_err("no frame of a's");
    assert_eq!(refused.word.as_str(), "board.frame_gone");
    let seen = w.does(a, &[act(board::FRAME_READ, &read)]);
    assert!(
        seen.last().expect("the read").answered.is_ok(),
        "its own child reads it"
    );
}

/// The child of a child: it starts on what the child chose, else on what the child started with.
#[test]
fn a_child_of_a_child_starts_on_the_applied_choice_of_the_child_that_opened_it_or_on_that_childs_own_start()
 {
    let mut w = World::open();
    let (first, second) = two_turns(&mut w);
    w.session_applies(
        None,
        "parent one",
        &first,
        &[share("shelf", 40), fold("shelf", &[])],
    );
    let at_the_split = Laid {
        shelf: Some(SectionView::Folded),
        share: 40,
        ..plain()
    };
    let child = w.child("child");
    let grandchild = |w: &mut World, key: &str| {
        let spawn = act(dispatch::SPAWN, &w.spawn_args(key));
        w.does(child, &[spawn]);
        pack_agent_dispatch::child_id(&w.agent, &Id::of(TEST, &[key.as_bytes()]))
    };
    let early = grandchild(&mut w, "early");
    w.child_applies(
        child,
        "child one",
        &first,
        &[share("shelf", 25), fold("worlds", &[])],
    );
    w.does(child, &[set(&[share("shelf", 5)])]);
    let late = grandchild(&mut w, "late");
    let chosen = Laid {
        worlds: Some(SectionView::Folded),
        share: 25,
        ..at_the_split.clone()
    };
    assert_eq!(
        w.child_sees(early),
        at_the_split,
        "opened before the child chose: the child's start"
    );
    assert_eq!(
        w.child_sees(late),
        chosen,
        "opened after: the child's applied choice, not what waits"
    );
    // What the child does next is its own.
    w.child_applies(
        child,
        "child two",
        &second,
        &[unfold("worlds"), unfold("shelf")],
    );
    assert_eq!(
        w.child_sees(child),
        Laid {
            share: 5,
            ..plain()
        }
    );
    assert_eq!(
        (w.child_sees(early), w.child_sees(late)),
        (at_the_split, chosen)
    );
}

/// The undo of a child's build is undone in that child; a folded frame stays the step's record.
#[test]
fn a_drop_of_a_childs_frame_puts_that_childs_layout_back_to_its_start_with_the_edit_waiting_and_a_fold_of_its_turn_leaves_the_layout()
 {
    let mut w = World::open();
    let (first, second) = two_turns(&mut w);
    w.session_applies(None, "parent one", &first, &[share("shelf", 40)]);
    let (a, b) = (w.child("a"), w.child("b"));
    let of_a = w.child_applies(a, "child one", &first, &[share("shelf", 25)]);
    w.child_applies(b, "child one", &first, &[share("shelf", 30)]);
    let everyone = |w: &mut World| {
        (
            w.child_sees(a).share,
            w.child_sees(b).share,
            w.session_sees(None).share,
        )
    };
    assert_eq!(everyone(&mut w), (25, 30, 40));
    let of_run = |frame: &Frame| FrameRef {
        run: set_up::run(),
        frame: frame.frame.expect("a kept frame"),
    };
    w.does(a, &[act(board::FRAME_DROP, &of_run(&of_a))]);
    if !w.vault.open_asks().is_empty() {
        w.vault.confirm_the_one_open_ask();
    }
    assert_eq!(
        everyone(&mut w),
        (40, 30, 40),
        "the child is back at its start, and nobody else moved"
    );
    let seen = w.does(
        a,
        &[act(board::FRAME_BUILD, &of_turn("child two", &second))],
    );
    let (again, laid) = World::laid(&seen);
    assert_eq!(
        laid.share, 25,
        "the edit waited again, and the next turn's build applied it"
    );
    // The pack that folds the log names the reader, the run and the turn.
    let fold = FoldArgs {
        reader: Some(w.agent),
        run: set_up::run(),
        turns: vec![second.clone()],
    };
    let _: Option<Folded> = owner_confirming(&mut w.vault, board::FRAME_FOLD, &fold, home());
    let seen = w.does(a, &[act(board::FRAME_READ, &of_run(&again))]);
    let beyond = seen
        .last()
        .expect("the read")
        .answered
        .as_ref()
        .expect_err("a folded frame");
    assert_eq!(
        beyond.word.as_str(),
        "board.beyond_fold",
        "the fold found the child's frame by its turn"
    );
    assert_eq!(
        everyone(&mut w),
        (25, 30, 40),
        "and left every layout as it was"
    );
}

/// A start is of one place: elsewhere the child has a layout of its own and the default in force.
#[test]
fn at_another_place_a_child_has_the_owners_default_and_a_layout_of_its_own_and_neither_place_sees_the_others_edit()
 {
    let mut w = World::open();
    let (first, _) = two_turns(&mut w);
    let project = w.vault.start_project("Alpha", home().world);
    note(&mut w.vault, "a row of the project", project);
    let folded = |section: &str| {
        (
            section.to_string(),
            Value::Map([("folded".to_string(), Value::Bool(true))].into()),
        )
    };
    owner_sets(
        &mut w.vault,
        keys::LAYOUT_DEFAULT,
        Value::Map([folded("worlds")].into()),
    );
    w.session_applies(None, "parent one", &first, &[share("shelf", 40)]);
    let child = w.child("one");
    let there = |mut act: Act| {
        act.at = project;
        act
    };
    let by_default = Laid {
        worlds: Some(SectionView::Folded),
        ..plain()
    };
    let seen = w.does(child, &[there(peek())]);
    assert_eq!(
        World::laid(&seen).1,
        by_default,
        "nothing is bound there: the Owner's default"
    );
    let build = BuildArgs {
        turn: None,
        ..of_turn("child one", &first)
    };
    let build = there(act(board::FRAME_BUILD, &build));
    let seen = w.does(child, &[there(set(&[share("shelf", 15)])), build]);
    let laid_over = Laid {
        share: 15,
        ..by_default
    };
    assert_eq!(
        World::laid(&seen).1,
        laid_over,
        "the child's first edit there is laid over it"
    );
    assert_eq!(
        w.child_sees(child),
        Laid {
            share: 40,
            ..plain()
        },
        "the start at the first place stands"
    );
    let seen = w.does(child, &[there(peek())]);
    assert_eq!(World::laid(&seen).1, laid_over);
}

/// With no layout of the parent's own, the start is the Owner's default as it stood at the opening; the Owner's
/// override is laid over whatever a child has, for as long as it is set, and is stored in no child.
#[test]
fn a_child_of_a_parent_with_no_layout_starts_on_the_default_of_that_moment_and_the_owners_override_comes_and_goes_over_it()
 {
    let mut w = World::open();
    let (first, _) = two_turns(&mut w);
    let of = |section: &str, name: &str, value| {
        let section = (
            section.to_string(),
            Value::Map([(name.to_string(), value)].into()),
        );
        Value::Map([section].into())
    };
    owner_sets(
        &mut w.vault,
        keys::LAYOUT_DEFAULT,
        of("shelf", "share", Value::Int(40)),
    );
    let child = w.child("one");
    owner_sets(
        &mut w.vault,
        keys::LAYOUT_DEFAULT,
        of("shelf", "share", Value::Int(10)),
    );
    assert_eq!(
        w.session_sees(None).share,
        10,
        "a session has the default in force"
    );
    assert_eq!(
        w.child_sees(child),
        Laid {
            share: 40,
            ..plain()
        },
        "the child has the one it was opened under"
    );
    owner_sets(
        &mut w.vault,
        keys::LAYOUT_OVERRIDE,
        of("worlds", "folded", Value::Bool(true)),
    );
    let folded = Some(SectionView::Folded);
    assert_eq!(
        w.child_sees(child),
        Laid {
            worlds: folded,
            share: 40,
            ..plain()
        }
    );
    w.child_applies(child, "child one", &first, &[share("shelf", 25)]);
    assert_eq!(
        w.child_sees(child),
        Laid {
            worlds: folded,
            share: 25,
            ..plain()
        }
    );
    owner_sets(
        &mut w.vault,
        keys::LAYOUT_OVERRIDE,
        Value::Map(BTreeMap::new()),
    );
    assert_eq!(
        w.child_sees(child),
        Laid {
            share: 25,
            ..plain()
        },
        "the override went, and left nothing behind"
    );
}

/// A fold's own choice of rows to keep open goes along by key, and a child's view decides which of them it is told.
/// No count and no waiting edit of the parent's is in what the Gate keeps.
#[test]
fn a_row_the_parent_keeps_open_and_the_child_is_not_shown_is_named_to_no_filler_and_no_count_of_the_parents_is_kept_for_the_child()
 {
    let mut w = World::open();
    let (first, second) = two_turns(&mut w);
    let hidden = note(&mut w.vault, "a note of another world", set_up::elsewhere());
    let keep = [first.clone(), hidden.clone()];
    w.session_applies(None, "parent one", &first, &[fold("shelf", &keep)]);
    assert_eq!(
        w.session_sees(None).kept_open,
        keep,
        "the parent is shown both"
    );
    let holds = |bodies: &[Vec<u8>], word: &str| {
        bodies
            .iter()
            .any(|body| body.windows(word.len()).any(|at| at == word.as_bytes()))
    };
    w.session_sets(None, &[share("shelf", 12)]);
    let parents = w.bodies(&kinds::LAYOUT);
    assert!(
        holds(&parents, "baseline") && holds(&parents, "staged"),
        "the parent's row holds both"
    );
    let child = w.child("one");
    let bound = w.bodies(&TABLE_RUN_LAYOUT);
    assert!(bound.len() == 1 && !holds(&bound, "baseline") && !holds(&bound, "staged"));
    assert_eq!(w.child_sees(child).kept_open, [first.clone()]);
    // An edit laid over the start stores what the child was shown, and no more.
    w.child_applies(child, "child one", &second, &[share("shelf", 25)]);
    let seen = w.child_sees(child);
    assert_eq!(
        (seen.kept_open, seen.share, seen.shelf),
        (vec![first], 25, Some(SectionView::Folded))
    );
}

/// The seat that reads the board for the child acts as a pack, not as the agent: it is shown the child's layout.
#[test]
fn the_seats_own_look_at_the_board_in_a_child_is_laid_out_as_the_child_is() {
    let mut w = World::open();
    let (first, _) = two_turns(&mut w);
    w.session_applies(
        None,
        "parent one",
        &first,
        &[fold("worlds", &[]), share("shelf", 40)],
    );
    let child = w.child("one");
    let by_the_seat = Act {
        by_the_seat: true,
        ..peek()
    };
    let start = Laid {
        worlds: Some(SectionView::Folded),
        share: 40,
        ..plain()
    };
    let look = |w: &mut World| World::laid(&w.does(child, std::slice::from_ref(&by_the_seat))).1;
    assert_eq!(look(&mut w), start);
    w.child_applies(child, "child one", &first, &[unfold("worlds")]);
    assert_eq!(
        look(&mut w),
        Laid {
            share: 40,
            ..plain()
        }
    );
}

/// With no board, or with the board switched off, a child is opened and works as before, and nothing is bound to it;
/// once the board is there again the child has a layout of its own, from the Owner's default.
#[test]
fn a_child_opened_while_no_board_is_in_force_does_its_work_and_has_the_default_once_the_board_is_on()
 {
    let put = proofs_test_client::forms::PutArgs {
        text: "a note of the child".into(),
    };
    let works = |w: &mut World, child: Id| {
        assert_eq!(w.bodies(&TABLE_RUN_LAYOUT).len(), 0, "nothing is bound");
        w.does(child, &[act(proofs_test_client::verbs::PUT, &put)]);
        assert!(
            !set_up::holding(&mut w.vault, put.text.as_bytes()).is_empty(),
            "the act landed"
        );
    };
    let mut without = World::with_the_board(false);
    let child = without.child("one");
    works(&mut without, child);

    let mut w = World::open();
    let (first, second) = two_turns(&mut w);
    w.session_applies(None, "parent one", &first, &[share("shelf", 40)]);
    set_up::switch_the_board_off(&mut w.vault);
    let child = w.child("one");
    works(&mut w, child);
    let on = core_pack::verbs::SWITCH_ON;
    let answer = w.vault.owner_answer(
        on.clone(),
        &pack_context_board::PACK,
        core_vault::log::log_place(),
    );
    w.vault.done_or_confirmed(answer, &on);
    assert_eq!(
        (w.child_sees(child), w.session_sees(None).share),
        (plain(), 40)
    );
    w.child_applies(child, "child one", &second, &[share("shelf", 25)]);
    assert_eq!(
        (w.child_sees(child).share, w.session_sees(None).share),
        (25, 40),
        "its layout is its own"
    );
}

/// A start is kept for the child's agent and made from its parent's layout: it goes with the erase of either.
#[test]
fn a_childs_start_goes_with_the_erase_of_whoever_it_was_made_from_or_kept_for_and_another_childs_stays()
 {
    let mut w = World::open();
    let (first, _) = two_turns(&mut w);
    let bea = w.vault.let_in("Bea", Some(home()));
    let may = [
        dispatch::SPAWN,
        agentdef::GET,
        agentdef::SEAT_OF,
        board::FRAME_BUILD,
        board::LAYOUT_SET,
        powers::READ,
    ];
    let holder = core_pack_api::decls::grant::Holder::person(bea.person);
    w.vault.give(holder, None, &may, core_grant::Reach::Vault);
    w.session_applies(Some(bea.clone()), "bea one", &first, &[share("shelf", 20)]);
    let args = w.spawn_args("of bea");
    let _: Spawned = w
        .vault
        .done_by(Some(bea.key), dispatch::SPAWN, &args, home());
    let child = w.child("of the owner");
    assert_eq!(w.bodies(&TABLE_RUN_LAYOUT).len(), 2);
    let erase = |w: &mut World, person: Id| {
        let entity = RowKey::by_id(TABLE_ENTITY, person);
        let mut rows = w.vault.stored_rows().into_iter();
        let place = rows
            .find(|(key, _)| *key == entity)
            .expect("the person's row")
            .1
            .place;
        w.vault.reopen();
        w.vault.erase(&entity, place);
    };
    erase(&mut w, bea.person.0);
    assert_eq!(
        w.bodies(&TABLE_RUN_LAYOUT).len(),
        1,
        "the start made from the erased member's layout went"
    );
    assert_eq!(w.child_sees(child), plain(), "the other child's stands");
    let agent = w.agent;
    erase(&mut w, agent);
    assert_eq!(
        w.bodies(&TABLE_RUN_LAYOUT).len(),
        0,
        "and that one goes with the agent it is kept for"
    );
}

fn some_id() -> impl Strategy<Value = Id> {
    any::<[u8; 4]>().prop_map(|bytes| Id::of(TEST, &[&bytes]))
}

fn some_place() -> impl Strategy<Value = Place> {
    (some_id(), proptest::option::of(some_id())).prop_map(|(world, project)| Place {
        project: project.map_or(Axis::Whole, Axis::One),
        ..Place::whole_world(world)
    })
}

fn some_baseline() -> impl Strategy<Value = FoldBaseline> {
    let counts = proptest::collection::btree_map("[a-z]{1,4}", any::<u64>(), 0..3);
    (any::<u64>(), counts).prop_map(|(total, counts)| FoldBaseline { total, counts })
}

fn some_fold() -> impl Strategy<Value = SectionFold> {
    let key = proptest::collection::vec(any::<u8>(), 1..5);
    let keep = proptest::collection::vec(key.prop_map(|key| RowKey::new(kinds::PIN, key)), 0..3);
    let by_section = proptest::collection::btree_map("[A-Z]{1,4}", some_baseline(), 0..3);
    let note = proptest::option::of("[a-z ]{1,9}");
    let baseline = proptest::option::of(some_baseline());
    (note, keep, baseline, by_section).prop_map(|(note, keep, baseline, section_baselines)| {
        SectionFold {
            note,
            keep,
            baseline,
            section_baselines,
        }
    })
}

fn some_layout() -> impl Strategy<Value = Layout> {
    let who = proptest::option::of(some_id().prop_map(WhoFilter::Actor));
    let status = proptest::collection::vec("[a-z]{1,4}", 0..3);
    let filter = (who, status).prop_map(|(who, status)| SectionFilter { who, status });
    let share = proptest::option::of(0..=100u8);
    let (fold, filter) = (
        proptest::option::of(some_fold()),
        proptest::option::of(filter),
    );
    let section = (share, fold, filter);
    let section = section.prop_map(|(share_pct, fold, filter)| SectionLayout {
        share_pct,
        fold,
        filter,
    });
    proptest::collection::btree_map("[a-z]{1,6}", section, 0..4)
        .prop_map(|sections| Layout { sections })
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// The law of a start, for every layout: it is the layout with the counts of its folds gone and nothing else
    /// changed, at a key that no other reader, place or child has, and that no session outside a child has.
    #[test]
    fn a_start_is_the_layout_without_its_folds_counts_at_a_key_of_that_reader_place_and_child_alone(
        layout in some_layout(),
        mine in (some_id(), some_place(), some_id()),
        other in (some_id(), some_place(), some_id()),
        moved in proptest::sample::subsequence(vec![0, 1, 2], 0..=3),
    ) {
        let (reader, place, child) = mine;
        let (key, start) = layout.fork_seed(reader, place, child);
        let mut expected = layout.clone();
        for fold in expected.sections.values_mut().filter_map(|section| section.fold.as_mut()) {
            fold.baseline = None;
            fold.section_baselines = BTreeMap::new();
        }
        prop_assert_eq!(&start, &expected);
        // A start of a start is that start: a child's child loses nothing by the way.
        prop_assert_eq!(start.fork_seed(reader, place, child), (key.clone(), start.clone()));
        // Any of the three moved is another row; the layout has no part in the key.
        let pick = |at: usize| moved.contains(&at);
        let theirs = (
            if pick(0) { other.0 } else { reader },
            if pick(1) { other.1 } else { place },
            if pick(2) { other.2 } else { child },
        );
        let (their_key, _) = Layout::default().fork_seed(theirs.0, theirs.1, theirs.2);
        prop_assert_eq!(their_key == key, theirs == mine);
        prop_assert_ne!(&key, &board_layout_key(reader, &place, None));
        prop_assert_eq!(&key.table, &kinds::LAYOUT);
    }
}
