//! A dispatch seat can read its own replies, but forwarding a child's act is blind.
//! Observe the real board and spawn replies separately, under the run proved by the Gate.

#[path = "fork_layout/context.rs"]
mod context;
#[path = "board/fixtures.rs"]
mod fixtures;
#[path = "../../test_memory.rs"]
pub mod memory;
#[path = "board/set_up.rs"]
pub mod set_up;
#[path = "../../test_agent_pack.rs"]
pub mod support;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::board_layout_key;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, AnswerNotAtHand, CompiledBody, Declaration, InnerCall, Narrowing};
use core_pack_api::{BodyForm, EffectDecl, Undo, VerbDecl, Version};
use pack_agent_definitions::forms::{
    AdmitArgs, Bound, Definition, MadeFromArgs, MadeSeen, SaveArgs, Saved,
};
use pack_agent_definitions::verbs as agentdef;
use pack_agent_dispatch::forms::{
    SeatDescribed, SeatEnd, SeatEnded, SeatNoted, SeatRun, SpawnArgs, Spawned,
};
use pack_agent_dispatch::{forms::names as seat_form, ports as seat_port, verbs as dispatch};
use pack_context_board::forms::{
    BuildArgs, Frame, LayoutEdit, LayoutEdits, LayoutStaged, Part, SectionRequest, SectionView,
};
use pack_context_board::{kinds, layout::Layout, verbs as board};
use proofs_host::{
    Build, Vault, decode,
    openings::{overlaid, plain},
};
use serde::{Serialize, de::DeserializeOwned};
use set_up::{Fills, SHELF, home, section, shelf, step};
use std::sync::{Arc, Mutex};
use support::{answer, probe};

const TEST: Purpose = Purpose::new("board.fork_layout_test");
const SHELF_FILLS: Name = Name::new("shelf.board_section");

const DESK: Name = Name::new("desk");
const DESK_DESCRIBE: Name = Name::new("desk.describe");
const DESK_RUN: Name = Name::new("desk.run");
const DESK_NOTE: Name = Name::new("desk.note");

struct Act {
    verb: Name,
    input: Vec<u8>,
    by_the_seat: bool,
}

#[derive(Default)]
struct Script {
    child: Option<Id>,
    pending: Option<Act>,
    direct: Option<Vec<u8>>,
    section: Option<SectionRequest>,
}

fn desk(queue: Arc<Mutex<Script>>) -> (Declaration, impl CompiledBody) {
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
    let body = probe(&d, move |call| {
        if call.name == &DESK_DESCRIBE {
            return Ok(answer(&SeatDescribed { outside: false }));
        }
        if call.name == &DESK_NOTE {
            return Ok(answer(&SeatNoted { taken: false }));
        }
        assert_eq!(call.name, &DESK_RUN);
        let run: SeatRun = call.args();
        let next = {
            let mut script = queue.lock().unwrap();
            if script.child == Some(run.id) {
                script.pending.take()
            } else {
                None
            }
        };
        if let Some(act) = next {
            if act.by_the_seat {
                let reply = call.core.call_verb(&act.verb, &act.input);
                let InnerCall::Done(bytes) = reply else {
                    panic!("{} did not complete: {reply:?}", act.verb);
                };
                queue.lock().unwrap().direct = Some(bytes);
            } else {
                let scope = Narrowing {
                    verbs: None,
                    place: Some(home()),
                };
                assert_eq!(
                    call.core.forward(&act.verb, &act.input, &scope),
                    InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld)
                );
            }
        }
        let steps: u64 = run.left.map_or(0, |left| decode(&left));
        let left = postcard::to_allocvec(&(steps + 1)).expect("plain data");
        let end = SeatEnd::Parked { after_ms: 0, left };
        Ok(answer(&SeatEnded {
            end,
            undone: Vec::new(),
            streams: Vec::new(),
        }))
    });
    (d, body)
}

struct Target {
    child: Id,
    verb: Name,
    reply: Option<Result<Vec<u8>, Refusal>>,
}

type Watch = Arc<Mutex<Option<Target>>>;

fn watched(
    declaration: Declaration,
    body: impl CompiledBody,
    watch: Watch,
) -> (Declaration, impl CompiledBody) {
    let body = overlaid(
        &declaration,
        body,
        move |body, name, cx, view, input, core| {
            let run = core.agent_run()?;
            let answer = body.call(name, cx, view, input, core);
            if let Some(target) = watch.lock().unwrap().as_mut()
                && target.child == run.id
                && &target.verb == name
            {
                let reply = answer
                    .as_ref()
                    .map(|a| a.output.clone())
                    .map_err(Refusal::clone);
                assert!(
                    target.reply.replace(reply).is_none(),
                    "duplicate {name} in {}",
                    run.id
                );
            }
            Some(answer)
        },
    );
    (declaration, body)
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
    script: Arc<Mutex<Script>>,
    target: Watch,
    saved: Saved,
    prompt: RowKey,
}

fn act<T: Serialize>(verb: Name, args: &T) -> Act {
    Act {
        verb,
        input: plain(args).encode(),
        by_the_seat: false,
    }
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
        let script = Arc::new(Mutex::new(Script::default()));
        let watch = script.clone();
        // The test Notes pack owns the notes prefix but lacks Dispatch's notes.create and notes.list.
        let (shelf, body) = shelf(SHELF, Fills::Notes, Name::new("memory.record"));
        let body = overlaid(&shelf, body, move |_, name, _, _, input, core| {
            if *name == SHELF_FILLS
                && let Some(run) = core.agent_run()
            {
                let mut script = watch.lock().unwrap();
                if script.child == Some(run.id) {
                    script.section = Some(decode(&decode::<ActInput>(input).args));
                }
            }
            None
        });
        let (desk, seat) = desk(script.clone());
        let target = Watch::default();
        let (board, board_body) = watched(
            pack_context_board::declaration(),
            pack_context_board::body(),
            target.clone(),
        );
        let (dispatch, dispatch_body) = watched(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
            target.clone(),
        );
        let build = Build::default()
            .with_pack(board, board_body)
            .with_pack(shelf, body)
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(dispatch, dispatch_body)
            .with_pack(desk, seat);
        let mut vault = support::installed(build);
        vault.never_ask_for_reversible_work();
        let prompt = vault.keep_record("the child's brief", home());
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
        assert_eq!(made.len(), 1);
        vault.name_agent(PersonId(made[0].made));
        World {
            vault,
            script,
            target,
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

    /// Each tick advances the scripted child by at most one forwarded action.
    fn run(&mut self, child: Id, acts: impl IntoIterator<Item = Act>) -> Result<Vec<u8>, Refusal> {
        *self.script.lock().unwrap() = Script {
            child: Some(child),
            ..Script::default()
        };
        let mut acts = acts.into_iter().peekable();
        while let Some(act) = acts.next() {
            let verb = act.verb.clone();
            let direct = act.by_the_seat;
            *self.target.lock().unwrap() = Some(Target {
                child,
                verb: verb.clone(),
                reply: None,
            });
            self.script.lock().unwrap().pending = Some(act);
            for _ in 0..12 {
                self.vault.tick_reports(1);
                if self.script.lock().unwrap().pending.is_none() {
                    break;
                }
            }
            let mut script = self.script.lock().unwrap();
            assert!(
                script.pending.is_none(),
                "child {child} did not submit {verb}"
            );
            let target = self.target.lock().unwrap().take().unwrap();
            let reply = target
                .reply
                .unwrap_or_else(|| panic!("child {child} never reached {verb}"));
            if direct {
                assert_eq!(script.direct.take().unwrap(), *reply.as_ref().unwrap());
            }
            if acts.peek().is_none() {
                script.child = None;
                return reply;
            }
            reply.unwrap_or_else(|why| panic!("{verb} refused: {why:?}"));
        }
        panic!("expected at least one child act")
    }

    fn read<T: DeserializeOwned>(&mut self, child: Id, acts: impl IntoIterator<Item = Act>) -> T {
        decode(&self.run(child, acts).unwrap())
    }
}

/// The seat that reads the board for the child acts as a pack, not as the agent: it is shown the child's layout.
#[test]
fn the_seats_own_look_at_the_board_in_a_child_is_laid_out_as_the_child_is() {
    let mut w = World::open();
    let first = w.vault.keep_record("the first turn", home());
    let layout = LayoutEdits {
        edits: vec![
            LayoutEdit::Fold {
                section: "worlds".into(),
                note: None,
                keep: vec![],
            },
            LayoutEdit::Share {
                section: "shelf".into(),
                percent: Some(40),
            },
        ],
    };
    let _: LayoutStaged = w.vault.owner(board::LAYOUT_SET, &layout, home());
    let parent: Frame = w
        .vault
        .owner(board::FRAME_BUILD, &of_turn("parent one", &first), home());
    let shelf = section(&parent, "shelf");
    assert!(
        shelf
            .lines
            .iter()
            .any(|line| line.row.as_ref() == Some(&first))
    );
    let child = w.child("one");
    let check = |w: &mut World, expected| {
        let frame: Frame = w.read(
            child,
            [Act {
                by_the_seat: true,
                ..peek()
            }],
        );
        assert_eq!(view_of(&frame, "worlds"), Some(expected));
        assert_eq!(view_of(&frame, "shelf"), Some(SectionView::Full));
        let asked = w
            .script
            .lock()
            .unwrap()
            .section
            .take()
            .expect("child's filler request");
        assert_eq!(asked.budget_tokens * 100 / frame.budget_tokens, 40);
        assert!(asked.layout.keep.is_empty());
        assert_eq!(asked.layout.who, None);
    };
    check(&mut w, SectionView::Folded);
    let edit = LayoutEdits {
        edits: vec![LayoutEdit::Unfold {
            section: "worlds".into(),
        }],
    };
    let _: Frame = w.read(
        child,
        [
            act(board::LAYOUT_SET, &edit),
            act(board::FRAME_BUILD, &of_turn("child one", &first)),
        ],
    );
    assert!(w.script.lock().unwrap().section.is_some());
    check(&mut w, SectionView::Full);
}

/// A child's layout stands at a key that no other reader, place or child has, and no session outside a child.
#[test]
fn a_childs_layout_has_a_key_of_that_reader_place_and_child_alone() {
    let id = |name: &str| Id::of(Purpose::new("board.test.fork_key"), &[name.as_bytes()]);
    let at = |name: &str| Place::whole_world(id(name));
    let key = |reader, place, child| {
        Layout::default()
            .fork_seed(id(reader), at(place), id(child))
            .0
    };
    let mine = key("reader", "place", "child");
    assert_eq!(
        (&mine.table, &mine),
        (&kinds::LAYOUT, &key("reader", "place", "child"))
    );
    for other in [
        key("another", "place", "child"),
        key("reader", "another", "child"),
        key("reader", "place", "another"),
        board_layout_key(id("reader"), &at("place"), None),
    ] {
        assert_ne!(other, mine);
    }
}
