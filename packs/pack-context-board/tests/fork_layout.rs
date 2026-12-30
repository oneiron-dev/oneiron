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
#[path = "fork_layout/context.rs"]
mod context;

use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_machine::MachineId;
use core_machine::acts::AgentNamed;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::memory::{
    KIND_ARCHIVE_MARK, KIND_LINEAGE, NewRecord, RecordId, Source, TABLE_RECORD, WriteContext,
    Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Indexed, KindDecl, RowKey, Shape, View};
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
    BuildArgs, Frame, LayoutEdit, LayoutEdits, LayoutStaged, Part, SectionRequest, SectionView,
    WhoFilter,
};
use pack_context_board::verbs as board;
use proofs_host::{Build, LetIn, Vault, decode};
use core_pack_api::body::board_layout_key;
use pack_context_board::{kinds, layout::Layout};
use serde::{Deserialize, Serialize};
use set_up::{Fills, SHELF, home, shelf_of, step};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("board.fork_layout_test");
const SHELF_FILLS: Name = Name::new("shelf.board_section");

const DESK: Name = Name::new("desk");
const DESK_DESCRIBE: Name = Name::new("desk.describe");
const DESK_RUN: Name = Name::new("desk.run");
const DESK_NOTE: Name = Name::new("desk.note");

const MEMO: Name = Name::new("memo");
const MEMO_NOTE: Name = Name::new("memo.note");
const MEMO_PUT: Name = Name::new("memo.note.put");
const MEMO_NOTE_ROWS: Name = Name::new("memo.note_rows");
const MEMO_PUT_ARGS: Name = Name::new("memo.form.put_args");
const MEMO_PUT_OUTPUT: Name = Name::new("memo.form.put_output");
const MEMO_UNREADABLE: Name = Name::new("memo.unreadable");

#[derive(Serialize, Deserialize)]
struct MemoPutArgs {
    text: String,
}

#[derive(Serialize, Deserialize)]
struct MemoPutOutput {
    note: Id,
}

/// A tiny local stand-in pack for record rows that does not collide with `pack-notes`.
struct Memo(Declaration);

fn memo() -> Declaration {
    let mut note = KindDecl::new(MEMO_NOTE, TABLE_RECORD, Shape::Record);
    note.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    note.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];

    let mut d = Declaration::new(MEMO, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![note];
    d.effects = vec![EffectDecl {
        name: MEMO_NOTE_ROWS,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        MEMO_PUT,
        MEMO_PUT_ARGS,
        MEMO_PUT_OUTPUT,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[MEMO_NOTE_ROWS],
    )];
    d.words.error_words = vec![MEMO_UNREADABLE];
    d
}

impl CompiledBody for Memo {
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
        let bad = || Refusal::new(MEMO_UNREADABLE, "unreadable memo call");
        if name != &MEMO_PUT {
            return Err(bad());
        }
        let args: MemoPutArgs =
            postcard::from_bytes(&decode::<ActInput>(input).args).map_err(|_| bad())?;
        let new = NewRecord {
            place: cx.place,
            text: args.text,
            fields: BTreeMap::new(),
            source: Source::Generated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: cx.act.to_stored().to_vec(),
            occurred: None,
        };
        let write_cx = WriteContext {
            writer: Writer {
                id: cx.actor.id,
                class: WriterClass::Agent,
            },
            at: cx.at,
        };
        let (id, batch) = core
            .memory()
            .put_record(view, &self.0.kinds[0], &write_cx, new)?;
        Ok(Answer {
            output: postcard::to_allocvec(&MemoPutOutput { note: id.0 }).expect("plain data"),
            batch,
            ..Answer::default()
        })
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

fn note(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    let put: MemoPutOutput = vault.owner(
        MEMO_PUT,
        &MemoPutArgs {
            text: text.to_owned(),
        },
        place,
    );
    record_key(RecordId(put.note))
}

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
        let (script, log) = (Script::default(), Log::default());
        let (shelf, shelf_body) = shelf_of(SHELF, MEMO_NOTE, Fills::Notes);
        let memo_decl = memo();
        let build = Build::default()
            .with_pack(
                pack_context_board::declaration(),
                Watched(pack_context_board::body(), log.clone()),
            )
            .with_pack(memo_decl.clone(), Memo(memo_decl.clone()))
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
            memo_decl,
            pack_agent_definitions::declaration(),
            pack_agent_dispatch::declaration(),
        ] {
            vault.install(&pack);
        }
        vault.install(&pack_context_board::declaration());
        vault.install(&shelf);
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
            MEMO_PUT,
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
        self.session_sets(who, edits);
        let key = who.map(|who| who.key);
        self.vault
            .done_by(key, board::FRAME_BUILD, &of_turn(name, turn), home())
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

/// A child's layout stands at a key that no other reader, place or child has, and no session outside a child.
#[test]
fn a_childs_layout_has_a_key_of_that_reader_place_and_child_alone() {
    let id = |name: &str| Id::of(Purpose::new("board.test.fork_key"), &[name.as_bytes()]);
    let at = |name: &str| Place::whole_world(id(name));
    let key = |reader, place, child| Layout::default().fork_seed(id(reader), at(place), id(child)).0;
    let mine = key("reader", "place", "child");
    assert_eq!((&mine.table, &mine), (&kinds::LAYOUT, &key("reader", "place", "child")));
    for other in [key("another", "place", "child"), key("reader", "another", "child"), key("reader", "place", "another"), board_layout_key(id("reader"), &at("place"), None)] {
        assert_ne!(other, mine);
    }
}
