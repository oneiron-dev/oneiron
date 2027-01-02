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
use core_pack_api::definition::{BlockId, Edit, FieldValue, Placement};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, AnswerNotAtHand, CompiledBody, Declaration, InnerCall, Narrowing};
use core_pack_api::{BodyForm, EffectDecl, Undo, VerbDecl, Version};
use pack_agent_definitions::forms::{
    AdmitArgs, Bound, Definition, MadeFromArgs, MadeSeen, SaveArgs, Saved, VersionRef,
};
use pack_agent_definitions::verbs as agentdef;
use pack_agent_dispatch::forms::{
    CareEffort, ForkSpec, ForksListArgs, ForksListed, HarnessWant, LaneClaimArgs, LaneClaimed, LaneId,
    LaneKey, SeatDescribed, SeatEnd, SeatEnded, SeatNoted, SeatRun, SpawnArgs, Spawned, this_vault,
};
use pack_agent_dispatch::{forms::names as seat_form, ports as seat_port, verbs as dispatch};
use pack_context_board::forms::{
    BuildArgs, BuildCall, Frame, FrameAnswer, LayoutEdit, LayoutEdits, LayoutStaged, Part, SectionRequest,
    SectionView, ViewAsked,
};
use pack_context_board::{kinds, layout::Layout, verbs as board};
use proofs_host::{
    Build, Vault, decode,
    openings::{overlaid, plain},
};
use serde::{Serialize, de::DeserializeOwned};
use set_up::{Fills, SHELF, handle, home, pin, section, shelf, step, turn_edits, turn_step};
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

struct World {
    vault: Vault,
    script: Arc<Mutex<Script>>,
    target: Watch,
    agent: VersionRef,
    prompt: RowKey,
}

fn act<T: Serialize>(verb: Name, args: &T) -> Act {
    Act {
        verb,
        input: plain(args).encode(),
        by_the_seat: false,
    }
}

fn peek() -> Act {
    act(board::FRAME_PEEK, &step("a look", Part::State, Some(SHELF)))
}

impl World {
    fn open() -> (World, RowKey) {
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
        let definition = saved.made.definition;
        let admit = AdmitArgs {
            definition,
            version: saved.made.version,
        };
        let answer = vault.owner_answer(agentdef::ADMIT, &admit, home());
        vault.done_or_confirmed(answer, &agentdef::ADMIT);
        let made_from = MadeFromArgs { definition };
        let made: Vec<MadeSeen> = vault.owner(agentdef::MADE_FROM, &made_from, home());
        assert_eq!(made.len(), 1);
        vault.name_agent(PersonId(made[0].made));
        let first = vault.keep_record("the first turn", home());
        let world = World {
            vault,
            script,
            target,
            agent: saved.made,
            prompt,
        };
        (world, first)
    }

    fn anchor(&self) -> (Id, Option<u32>) {
        (self.agent.definition, Some(self.agent.version))
    }

    fn spawn_args(&self, key: &str) -> SpawnArgs {
        let (definition, version) = self.anchor();
        SpawnArgs {
            definition,
            version,
            need: Name::new("board.fork_layout_test"),
            prompt: self.prompt.clone(),
            narrowing: None,
            id: Some(Id::of(TEST, &[key.as_bytes()])),
        }
    }

    fn spawn(&mut self, args: impl Serialize) -> Id {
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
    let (mut w, first) = World::open();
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
    let parent_step = turn_step("parent one", &first, Some(SHELF));
    let parent: Frame = w.vault.owner(board::FRAME_BUILD, &parent_step, home());
    let shelf = section(&parent, "shelf");
    assert!(
        shelf
            .lines
            .iter()
            .any(|line| line.row.as_ref() == Some(&first))
    );
    let child = w.spawn(w.spawn_args("one"));
    let check = |w: &mut World, expected| {
        let mut look = peek();
        look.by_the_seat = true;
        let frame: Frame = w.read(child, [look]);
        assert_eq!(section(&frame, "worlds").view, expected);
        assert_eq!(section(&frame, "shelf").view, SectionView::Full);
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
    let build = turn_step("child one", &first, Some(SHELF));
    let _: Frame = w.read(
        child,
        [
            act(board::LAYOUT_SET, &edit),
            act(board::FRAME_BUILD, &build),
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

/// What the `you:` line of a frame says after its name.
fn you(frame: &Frame) -> Option<&str> {
    let lines: Vec<_> = frame.state_text.lines().filter_map(|line| line.strip_prefix("you: ")).collect();
    assert!(lines.len() <= 1, "{lines:?}");
    lines.first().copied()
}

/// The board reads the dispatcher's brief answer by its fields: the two stay one form.
#[test]
fn the_board_asks_for_the_brief_list_in_the_dispatchers_own_form() {
    let principal = Id::of(TEST, &[b"principal"]);
    let args = ForksListArgs {
        principal,
        include_ended: false,
        archetype: None,
        anchor: None,
        size: None,
        brief: true,
        driven_by: None,
    };
    let none = (None::<()>, None::<()>, None::<u32>);
    let bytes = |value: &dyn Fn() -> Vec<u8>| value();
    assert_eq!(
        bytes(&|| postcard::to_allocvec(&args).unwrap()),
        bytes(&|| postcard::to_allocvec(&(principal, false, none, true, None::<(Id, u64)>)).unwrap())
    );
    let listed = ForksListed { forks: Vec::new(), total: 3, line: Some("wood:1[active]".into()) };
    let read: (Vec<()>, u32, Option<String>) = decode(&postcard::to_allocvec(&listed).unwrap());
    assert_eq!(read, (Vec::new(), listed.total, listed.line));
}

#[test]
fn a_frame_says_who_its_reader_is_and_which_forks_it_runs() {
    let (mut world, _) = World::open();
    let look = step("a look", Part::State, Some(SHELF));
    let peeked = |world: &mut World| -> Frame { world.vault.owner(board::FRAME_PEEK, &look, home()) };
    assert_eq!(you(&peeked(&mut world)), None, "a person in no run and with no fork");

    // The child may not list the forks of its agent: its line names its run.
    let args = world.spawn_args("you");
    let child = world.spawn(args);
    let frame: Frame = decode(&world.run(child, [peek()]).unwrap());
    let said = you(&frame).expect("a run's frame");
    assert!(said.ends_with(&format!("(run={})", child.short())), "{said}");

    let me = world.vault.owner_person().0;
    let want = HarnessWant {
        model: Some("muse-ember-1.1".into()),
        harness: None,
        effort: Some(CareEffort::Max),
    };
    let id = |n: u8| Id::of(TEST, &[b"fork", &[n]]);
    let claim = |world: &mut World, lane, spec: ForkSpec| {
        let args = LaneClaimArgs {
            lane: LaneKey { vault: this_vault(), principal: me, lane },
            run_id: id(0),
            home_term: 0,
            fork_incarnation: 0,
            ttl_ms: 60_000,
            spec: Some(spec),
        };
        let claimed: LaneClaimed = world.vault.owner(dispatch::LANE_CLAIM, &args, home());
        assert!(matches!(claimed, LaneClaimed::Claimed(_)));
    };
    let wood = ForkSpec::wood_clone(home(), id(1), None, HarnessWant::default());
    let lane = LaneId::Fork(wood.key(this_vault(), me).0);
    claim(&mut world, lane, wood);
    let short = me.short();
    let room = id(1).short();
    let frame = peeked(&mut world);
    assert_eq!(you(&frame), Some(&*format!("{short} · forks: wood:{room}[active]")));
    for n in 2..8 {
        claim(&mut world, LaneId::Child(id(n)), ForkSpec::shadow_clone(id(n), None, want.clone()));
    }
    let frame = peeked(&mut world);
    let said = you(&frame).expect("its forks");
    assert!(said.contains(&format!("shadow:{}[active:muse-ember-1.1/max]", id(7).short())), "{said}");
    assert!(said.ends_with(" (+3 more)") && said.len() <= 480, "{said}");
    assert!(frame.rendered_tokens <= frame.budget_tokens);
}

/// Astra's finding on Track 1 (P2). A pin of the prefix took the room the frame had, and the `you:` line, which stands
/// after the prefix, was paid for out of that pin: the prefix was cut again by the length of the line, so each fork
/// that came or went changed it and a model's cache of the prefix was lost (and a frame with no word left to cut went
/// over its budget). The prefix is settled before the line is drawn, and the line gives way first.
#[test]
fn a_fork_that_comes_changes_no_byte_of_a_prefix_that_one_long_pin_fills() {
    let (mut world, first) = World::open();
    let words = "the orchard wall ".repeat(400);
    let row = world.vault.keep_record(&words, home());
    pin(&mut world.vault, &row, "keep", home());
    // The pins are the prefix and nothing else is shown: after the prefix stand the frame's fixed lines alone.
    let edits = vec![
        Edit::Set { block: BlockId::from("pins"), value: FieldValue::Placement(Placement::Prefix) },
        Edit::Remove { block: BlockId::from("worlds") },
    ];
    let _: LayoutStaged = world.vault.owner(board::LAYOUT_SET, &turn_edits(edits), home());
    let _: Frame = world.vault.owner(board::FRAME_BUILD, &turn_step("one", &first, None), home());
    let look = |world: &mut World, budget: u32| -> (Frame, String) {
        let plain = BuildArgs { budget_tokens: Some(budget), ..step("a look", Part::State, None) };
        let call = BuildCall { plain, view: Some(ViewAsked::default()) };
        let seen: FrameAnswer = world.vault.owner(board::FRAME_PEEK, &call, home());
        (seen.plain, seen.view.expect("asked of the view").prefix_text)
    };
    let spare = |frame: &Frame| frame.budget_tokens.checked_sub(frame.rendered_tokens);

    // The least budget the frame fits with no fork, a few tokens more, and budgets with room.
    let least = (64..256).find(|&budget| spare(&look(&mut world, budget).0).is_some()).expect("it fits");
    let tight = [least, least + 3, least + 6];
    let roomy = [least + 30, 240, 370, 600, 1_200];
    let budgets = || tight.into_iter().chain(roomy);
    let before: Vec<_> = budgets().map(|budget| look(&mut world, budget)).collect();
    for ((frame, prefix), budget) in before.iter().zip(budgets()) {
        assert!(spare(frame).is_some(), "{budget}: {frame:?}");
        assert!(prefix.contains(&handle(&row)) && !frame.state_text.contains(&handle(&row)), "{budget}: {prefix}");
        assert_eq!(you(frame), None, "{budget}: a person in no run and with no fork");
        // Astra's case: the frame has at most six tokens left.
        assert!(!tight.contains(&budget) || spare(frame) <= Some(6), "{budget}: {:?}", spare(frame));
    }
    let (_, full) = &before[budgets().position(|budget| budget == 600).unwrap()];
    assert!(full.contains("the orchard wall") && full.len() < words.len(), "the pin fills the prefix: {full}");

    let me = world.vault.owner_person().0;
    let id = |n: u8| Id::of(TEST, &[b"fork", &[n]]);
    let claim = |world: &mut World, lane, spec: ForkSpec| {
        let args = LaneClaimArgs {
            lane: LaneKey { vault: this_vault(), principal: me, lane },
            run_id: id(0),
            home_term: 0,
            fork_incarnation: 0,
            ttl_ms: 60_000,
            spec: Some(spec),
        };
        let claimed: LaneClaimed = world.vault.owner(dispatch::LANE_CLAIM, &args, home());
        assert!(matches!(claimed, LaneClaimed::Claimed(_)));
    };
    // What a frame says of its forks: within its budget, with the prefix it had before any fork.
    let shown = |world: &mut World, forks: &str| -> Vec<Option<String>> {
        let said = |(budget, (was, prefix)): (u32, &(Frame, String))| {
            let (frame, now) = look(world, budget);
            assert_eq!(&now, prefix, "{forks}, {budget}: the prefix changed");
            assert!(spare(&frame).is_some(), "{forks}, {budget}: {frame:?}");
            let said = you(&frame).map(str::to_owned);
            // A line that gave way took the room there was: no token is left.
            let whole = said.as_deref().is_some_and(|said| said.ends_with(']') || said.ends_with(')'));
            assert!(whole || said.is_none() || spare(&frame) == Some(0), "{forks}, {budget}: {frame:?}");
            assert!(said.is_some() || spare(&frame) == spare(was), "{forks}, {budget}: {frame:?}");
            said
        };
        budgets().zip(&before).map(said).collect()
    };

    // The first Wood fork: its line is seven tokens or more.
    let wood = ForkSpec::wood_clone(home(), id(1), None, HarnessWant::default());
    let lane = LaneId::Fork(wood.key(this_vault(), me).0);
    claim(&mut world, lane, wood);
    let line = format!("{} · forks: wood:{}[active]", me.short(), id(1).short());
    assert!(("you: ".len() + line.len() + 1).div_ceil(4) >= 7, "{line}");
    let said = shown(&mut world, "one fork");
    for (said, budget) in said.iter().zip(budgets()) {
        let said = said.as_deref();
        if roomy.contains(&budget) {
            assert_eq!(said, Some(&*line), "{budget}");
        } else {
            // No room for the line: what of it fits names the reader, or it is left out.
            let cut = |said: &str| line.starts_with(said) && said.starts_with(&me.short()) && said != line;
            assert!(said.is_none_or(cut), "{budget}: {said:?}");
        }
    }
    assert_eq!(said[0], None, "with no token for it the line is left out");

    // More forks, and the longest line a frame draws.
    let want = HarnessWant {
        model: Some("muse-ember-1.1".into()),
        harness: None,
        effort: Some(CareEffort::Max),
    };
    for n in 2..8 {
        claim(&mut world, LaneId::Child(id(n)), ForkSpec::shadow_clone(id(n), None, want.clone()));
    }
    let said = shown(&mut world, "seven forks");
    let line = said.last().unwrap().as_deref().expect("a frame with room");
    assert!(line.ends_with(" (+3 more)"), "{line}");
    let cut = said[budgets().position(|budget| budget == least + 30).unwrap()].as_deref().expect("some of it fits");
    assert!(line.starts_with(cut) && cut.starts_with(&format!("{} · forks: ", me.short())) && cut != line, "{cut}");
}
