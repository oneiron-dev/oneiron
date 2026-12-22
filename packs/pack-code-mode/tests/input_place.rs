//! A Code Mode program calls verbs that read their place from their input (`PlaceFrom::Input`), in a
//! real, rooted vault: the bridge names the run's place in such a call's frame, as the node's door
//! names the call's. HONEST MEASURE: the guest is this test's own (it makes the calls it is handed,
//! in order, and keeps each answer). The bridge, the runner port, the Gate and the packs `codemode`,
//! `talk` and `notes` are the real ones.

use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, READ_DOCUMENT};
use core_gate::core_body::part_a::pack::{LIST_VERBS, Nothing as NoArgs};
use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::types::{Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Source};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use core_pack_api::words::INPUT_FRAME;
use core_pack_api::{ActInput, PlaceFrom};
use pack_code_mode::caller_surface::decode_list_verbs;
use pack_code_mode::forms::{CodeSource, Execute, RunAnswer, RunNamed, RunState};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{keys, verbs};
use pack_notes::forms::{CreateArgs, Created, Overrides};
use pack_notes::verbs::CREATE;
use pack_talk::forms::{End, PartArgs, PostArgs, Posted, ReadRoomArgs, RoomPage, TurnPlacing};
use pack_talk::verbs::{READ_ROOM, TURN_POST};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("codemode.input_place");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn framed(place: Option<Place>, args: Vec<u8>) -> ActInput {
    ActInput {
        place,
        args,
        ..ActInput::default()
    }
}

type Call = (Name, Vec<u8>);

/// The test's interpreter: a guest makes the calls that stand here when it starts, in order.
#[derive(Default)]
struct Script {
    calls: Mutex<Vec<Call>>,
    /// While set, a guest traps after its last call instead of ending.
    traps: AtomicBool,
    /// Every answer the guests were handed, in order.
    handed: Arc<Mutex<Vec<ImportAnswer>>>,
}

struct Guest {
    calls: std::vec::IntoIter<Call>,
    traps: bool,
    handed: Arc<Mutex<Vec<ImportAnswer>>>,
}

impl InProgramFence for Script {
    fn load(&self, _: &[u8], _: &[u8], _: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        Ok(Box::new(Guest {
            calls: self.calls.lock().unwrap().clone().into_iter(),
            traps: self.traps.load(Ordering::SeqCst),
            handed: self.handed.clone(),
        }))
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        self.handed.lock().unwrap().extend(answer);
        match self.calls.next() {
            Some((import, args)) => GuestStep::Import { import, args },
            None if self.traps => GuestStep::Trapped {
                word: Name::new("test.stopped"),
            },
            None => GuestStep::Done { output: Vec::new() },
        }
    }
}

/// A vault with a room, and a lead (an agent of the room's roster) whose note sits at the room's place.
struct World {
    vault: Vault,
    script: Arc<Script>,
    lead: LetIn,
    place: Place,
    room: Id,
    note: Id,
}

/// One act of a program: what the caller was answered, what its guest was handed, and the receipts of
/// the calls it made.
struct Run {
    answer: RunAnswer,
    handed: Vec<ImportAnswer>,
    receipts: Vec<Receipt>,
}

impl Run {
    /// The one receipt this act's calls of `verb` left.
    fn receipt(&self, verb: &Name) -> &Receipt {
        let of_verb: Vec<_> = self.receipts.iter().filter(|r| r.verb == *verb).collect();
        let [receipt] = of_verb.as_slice() else {
            panic!("one receipt of {verb}: {:?}", self.receipts)
        };
        receipt
    }

    /// The word each refused call was handed, in order; a call that was not refused is `None`.
    fn refusals(&self) -> Vec<Option<Name>> {
        let word = |answer: &ImportAnswer| match answer {
            ImportAnswer::Refused { word } => Some(word.clone()),
            _ => None,
        };
        self.handed.iter().map(word).collect()
    }
}

impl World {
    fn new() -> World {
        let packs = [
            pack_code_mode::declaration(),
            pack_talk::declaration(),
            pack_notes::declaration(),
        ];
        let script = Arc::new(Script::default());
        let build = Build::default()
            .with_pack(packs[0].clone(), pack_code_mode::body())
            .with_pack(packs[1].clone(), pack_talk::body())
            .with_pack(packs[2].clone(), pack_notes::body())
            .with_in_program_runner(runner::FENCE_IN_PROGRAM, script.clone())
            .with_in_program_runner(runner::FENCE_JS_IN_PROGRAM, script.clone());
        let mut vault = Vault::open(build);
        for pack in &packs {
            vault.install(pack);
        }
        vault.never_ask_for_reversible_work();
        let review = vault.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false));
        done(review, &setting::SET);

        let place = Place {
            relationship: Axis::One(Id::of(TEST, &[b"the room"])),
            ..home()
        };
        let made = vault.owner_frame(MAKE_ROOM, framed(Some(place), encode(&Nothing)), place);
        let room: Id = decode(&done(made, &MAKE_ROOM).0);
        let lead = vault.let_in_agent("input-place-lead", Some(home()));
        // An agent only proposes on a machine the Owner has not named for it: each write would wait.
        let machine = vault.host().gate().machine();
        let naming = (lead.person, machine, None::<Id>);
        let named = vault.owner_answer(NAME_AGENT, &naming, core_vault::log::log_place());
        vault.done_or_confirmed(named, &NAME_AGENT);
        let mut world = World {
            vault,
            script,
            lead,
            place,
            room,
            note: room,
        };
        world.add_to_the_room(&lead);
        let created = world.vault.call_as(&lead.key, CREATE, &note("Plan"), place);
        world.note = decode::<Created>(&done(created, &CREATE).0).note;
        world
    }

    fn add_to_the_room(&mut self, who: &LetIn) {
        let add = encode(&RoomAdd {
            room: self.room,
            who: who.person.0,
            history: History::Full,
            role: None,
        });
        let added = self
            .vault
            .owner_frame(ADD_TO_ROOM, framed(Some(self.place), add), self.place);
        self.vault.done_or_confirmed(added, &ADD_TO_ROOM);
    }

    /// The arguments of `talk.turn.post`: `text` on the room's trunk, after `head`.
    fn post(&self, head: Option<Id>, text: &str) -> Vec<u8> {
        encode(&PostArgs {
            placing: TurnPlacing {
                room: self.room,
                thread: None,
                head,
                answers: None,
                addressed: Vec::new(),
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: text.into(),
                quote: None,
            }],
            end: End::Complete,
            level: None,
        })
    }

    /// The arguments of `memory.edit_document`: `text` put before the lead's note.
    fn edit(&self, text: &str) -> Vec<u8> {
        encode(&EditDocumentInput {
            entity: EntityId(self.note),
            offset: 0,
            remove: 0,
            insert: text.into(),
            source: Source::Generated,
            written_from: Vec::new(),
        })
    }

    /// The lead's direct call at the room's place, whose frame names that place: its answer and receipt.
    fn direct(&mut self, verb: &Name, args: Vec<u8>) -> (Vec<u8>, Receipt) {
        let frame = framed(Some(self.place), args);
        let answer = self
            .vault
            .call(Some(self.lead.key), verb.clone(), frame, self.place);
        done(answer, verb)
    }

    /// `codemode.execute` at the room's place, by `who`, of a program that makes `calls` in order.
    fn execute(
        &mut self,
        who: LetIn,
        language: ProgramLanguage,
        calls: &[Call],
        framed: &[Name],
    ) -> Run {
        let line = |(verb, _): &Call| match language {
            ProgramLanguage::Python => format!("{verb}('')\n"),
            _ => format!("await {verb}(input);\n"),
        };
        let program = Execute {
            code: calls.iter().map(line).collect(),
            input: Vec::new(),
            imports: calls.iter().map(|(verb, _)| verb.clone()).collect(),
            source: CodeSource::Vault,
            framed: framed.to_vec(),
            language,
        };
        self.act(who, verbs::EXECUTE, &program, calls)
    }

    fn act<T: Serialize>(&mut self, who: LetIn, verb: Name, args: &T, calls: &[Call]) -> Run {
        *self.script.calls.lock().unwrap() = calls.to_vec();
        self.script.handed.lock().unwrap().clear();
        let answer = self.vault.call_as(&who.key, verb.clone(), args, self.place);
        let (answer, outer) = done(answer, &verb);
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        let receipts = rows
            .into_iter()
            .filter(|(_, row)| row.kind == core_gate::kinds::KIND_RECEIPT)
            .map(|(_, row)| row.read_in_form::<Receipt>().expect("a receipt reads"))
            .filter(|receipt| receipt.outer == Some(outer.call))
            .collect();
        Run {
            answer: decode(&answer),
            handed: std::mem::take(&mut *self.script.handed.lock().unwrap()),
            receipts,
        }
    }

    /// The words of the room's turns in time order, as the lead reads them.
    fn turns(&mut self) -> Vec<String> {
        let args = ReadRoomArgs {
            room: self.room,
            after: None,
            rows: None,
            order: None,
            limit: None,
        };
        let page: RoomPage = self
            .vault
            .done_by(Some(self.lead.key), READ_ROOM, &args, self.place);
        let messages = page.turns.into_iter().flat_map(|turn| turn.messages);
        messages.filter_map(|message| message.text).collect()
    }

    /// The text of the lead's note, as the lead reads it.
    fn text(&mut self) -> String {
        let note = EntityId(self.note);
        let text: Option<String> =
            self.vault
                .done_by(Some(self.lead.key), READ_DOCUMENT, &note, self.place);
        text.expect("the lead reads its own note")
    }
}

fn note(title: &str) -> CreateArgs {
    CreateArgs {
        kind: "observation".into(),
        title: title.into(),
        text: "the quince by the gate fruits late".into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides::default(),
        source: Source::Generated,
        written_from: Vec::new(),
        origin: None,
    }
}

/// THE ROW'S PROOF. One program posts a turn in the lead's room and edits the lead's note: both calls
/// are answered, each lands once, and each receipt names the place (and the actor, the basis and the
/// end) that the lead's direct call of the same verb names. The same in the Python and the TypeScript
/// lane.
#[test]
fn one_program_posts_a_turn_and_edits_a_note_at_the_place_the_direct_calls_name() {
    for language in [ProgramLanguage::Python, ProgramLanguage::TypeScript] {
        let mut world = World::new();
        let lead = world.lead;
        let post = world.post(None, "posted directly");
        let (posted, direct_post) = world.direct(&TURN_POST, post);
        let head = decode::<Posted>(&posted).turn;
        let edit = world.edit("edited directly: ");
        let (_, direct_edit) = world.direct(&EDIT_DOCUMENT, edit);

        let calls = [
            (TURN_POST, world.post(Some(head), "posted by the program")),
            (EDIT_DOCUMENT, world.edit("edited by the program, ")),
        ];
        let run = world.execute(lead, language, &calls, &[]);
        assert_eq!(run.refusals(), [None, None], "{language:?}: both are done");
        assert_eq!(
            (&run.answer.state, run.answer.calls),
            (&RunState::Finished, 2)
        );
        let [
            ImportAnswer::Answered { output },
            ImportAnswer::Answered { .. },
        ] = &run.handed[..]
        else {
            panic!("both calls answer the program: {:?}", run.handed)
        };
        assert!(decode::<Posted>(output).head_moved);

        for direct in [&direct_post, &direct_edit] {
            let nested = run.receipt(&direct.verb);
            assert_eq!(nested.place, direct.place, "{language:?}: {}", direct.verb);
            assert_eq!(nested.place, world.place);
            assert_eq!(
                (nested.actor, nested.for_whom, &nested.under, nested.end),
                (direct.actor, direct.for_whom, &direct.under, direct.end)
            );
            assert_eq!(nested.end, ReceiptEnd::Applied);
        }
        assert_eq!(world.turns(), ["posted directly", "posted by the program"]);
        assert_eq!(
            world.text(),
            "edited by the program, edited directly: the quince by the gate fruits late"
        );
    }
}

/// A verb that acts at the call's place is handed no place. The Gate refuses a frame that names one
/// for it (shown directly first), so its answer in the same program says that the bridge named none.
#[test]
fn a_verb_that_acts_at_the_calls_place_is_handed_no_place() {
    let mut world = World::new();
    let lead = world.lead;
    let named = framed(Some(world.place), encode(&note("Named")));
    let answer = world.vault.call(Some(lead.key), CREATE, named, world.place);
    assert_eq!(refused(answer).word, INPUT_FRAME);

    let calls = [
        (CREATE, encode(&note("Made by the program"))),
        (TURN_POST, world.post(None, "posted beside it")),
    ];
    let run = world.execute(lead, ProgramLanguage::Python, &calls, &[]);
    assert_eq!(run.refusals(), [None, None]);
    for (verb, _) in &calls {
        let receipt = run.receipt(verb);
        assert_eq!(
            (receipt.place, receipt.end),
            (world.place, ReceiptEnd::Applied)
        );
    }
}

/// An import the program calls with a whole frame of its own is handed on as the program wrote it:
/// a frame with no place gets none from the bridge and the Gate refuses it, and one that names the
/// place is judged there.
#[test]
fn a_whole_frame_of_the_programs_own_is_handed_on_unchanged() {
    let mut world = World::new();
    let lead = world.lead;
    let args = world.post(None, "in a frame of its own");
    for (place, word) in [(None, Some(INPUT_FRAME)), (Some(world.place), None)] {
        let calls = [(TURN_POST, framed(place, args.clone()).encode())];
        let run = world.execute(lead, ProgramLanguage::Python, &calls, &[TURN_POST]);
        assert_eq!(run.refusals(), [word]);
        assert_eq!(run.receipt(&TURN_POST).place, world.place);
    }
    assert_eq!(world.turns(), ["in a frame of its own"]);
}

/// A resume makes the calls past the journal live, and they are given the place as an opening's are.
#[test]
fn a_call_past_the_journal_of_a_resumed_run_is_given_the_place() {
    let mut world = World::new();
    let lead = world.lead;
    let post = (TURN_POST, world.post(None, "posted before the stop"));
    let edit = (EDIT_DOCUMENT, world.edit("edited after it: "));
    let calls = [post, edit];

    // The guest stops after its first call; the program it runs names both.
    world.script.traps.store(true, Ordering::SeqCst);
    let program = Execute {
        code: "talk.turn.post('')\nmemory.edit_document('')\n".into(),
        input: Vec::new(),
        imports: vec![TURN_POST, EDIT_DOCUMENT],
        source: CodeSource::Vault,
        framed: Vec::new(),
        language: ProgramLanguage::Python,
    };
    let stopped = world.act(lead, verbs::EXECUTE, &program, &calls[..1]);
    assert!(matches!(stopped.answer.state, RunState::Failed { .. }));
    assert_eq!(stopped.refusals(), [None]);

    world.script.traps.store(false, Ordering::SeqCst);
    let named = RunNamed {
        run: stopped.answer.run,
    };
    let resumed = world.act(lead, verbs::RESUME, &named, &calls);
    assert_eq!(resumed.answer.state, RunState::Finished);
    assert_eq!(resumed.receipt(&EDIT_DOCUMENT).place, world.place);
    let made_again = resumed.receipts.iter().any(|r| r.verb == TURN_POST);
    assert!(!made_again, "the journalled post is not made again");
    assert_eq!(world.turns(), ["posted before the stop"]);
    assert!(world.text().starts_with("edited after it: "));
}

/// The bridge reads which verbs these are from the Gate's own listing, as the caller. It guesses
/// nothing: a caller whose Grant does not give the read power is shown no listing, so the frame names
/// no place and the Gate refuses it, as it did before the bridge knew the place. The same caller's
/// direct call is done.
#[test]
fn todays_limit_a_caller_shown_no_listing_is_refused_the_call_and_nothing_is_written() {
    let mut world = World::new();
    let caller = world.vault.let_in("input-place-no-read", None);
    let holder = Holder::person(caller.person);
    let held = [verbs::EXECUTE, pack_talk::powers::POST];
    world
        .vault
        .give(holder, None, &held, Reach::At(world.place));
    world.add_to_the_room(&caller);
    let listing = world
        .vault
        .call_as(&caller.key, LIST_VERBS, &NoArgs, world.place);
    assert_eq!(refused(listing).word.as_str(), "grant.missing_power");

    let calls = [(TURN_POST, world.post(None, "posted by the program"))];
    let run = world.execute(caller, ProgramLanguage::Python, &calls, &[]);
    assert_eq!(run.refusals(), [Some(INPUT_FRAME)]);
    assert_eq!(world.turns(), [""; 0]);

    let frame = framed(Some(world.place), calls[0].1.clone());
    let place = world.place;
    let direct = world.vault.call(Some(caller.key), TURN_POST, frame, place);
    done(direct, &TURN_POST);
}

/// The place the bridge names adds no power: a caller who may run a program and read, and holds no Grant to
/// post, is refused by the word their direct call is refused by, and nothing is written.
#[test]
fn a_caller_who_may_not_post_is_refused_by_the_word_of_their_direct_call() {
    let mut world = World::new();
    let caller = world.vault.let_in("input-place-no-post", None);
    let holder = Holder::person(caller.person);
    let held = [verbs::EXECUTE, powers::READ];
    world
        .vault
        .give(holder, None, &held, Reach::At(world.place));
    world.add_to_the_room(&caller);
    let post = world.post(None, "not theirs to post");
    let frame = framed(Some(world.place), post.clone());
    let place = world.place;
    let direct = world.vault.call(Some(caller.key), TURN_POST, frame, place);
    let word = refused(direct).word;
    assert_eq!(word.as_str(), "grant.missing_power");

    let run = world.execute(caller, ProgramLanguage::Python, &[(TURN_POST, post)], &[]);
    assert_eq!(run.refusals(), [Some(word)]);
    assert_eq!(world.turns(), [""; 0]);
}

/// The pack's mirror of the listing says of EVERY verb in force where its place is read from, as the
/// declarations say it: the set the bridge fills is the set the node's door fills, which the door
/// makes from the core's declaration and the linked packs' (`place_from_input`).
#[test]
fn the_listing_says_of_every_verb_where_its_place_is_read_from() {
    let mut world = World::new();
    let answer = world
        .vault
        .call_as(&world.lead.key, LIST_VERBS, &NoArgs, world.place);
    let listed: BTreeMap<Name, PlaceFrom> = decode_list_verbs(&done(answer, &LIST_VERBS).0)
        .expect("the listing reads")
        .into_iter()
        .map(|verb| (verb.name, verb.place))
        .collect();
    let core = core_gate::tables::core_decl().expect("the core's declaration");
    let packs = [
        pack_code_mode::declaration(),
        pack_talk::declaration(),
        pack_notes::declaration(),
    ];
    let declared: BTreeMap<Name, PlaceFrom> = std::iter::once(&core)
        .chain(&packs)
        .flat_map(|d| &d.verbs)
        .map(|verb| (verb.name.clone(), verb.place))
        .collect();
    for (name, place) in &listed {
        assert_eq!(declared.get(name), Some(place), "{name}");
    }
    for (verb, place) in [
        (TURN_POST, PlaceFrom::Input),
        (EDIT_DOCUMENT, PlaceFrom::Input),
        (CREATE, PlaceFrom::Call),
    ] {
        assert_eq!(listed.get(&verb), Some(&place), "{verb}");
    }
}
