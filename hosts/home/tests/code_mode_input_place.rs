//! A TypeScript program, run by the host's own interpreter in a real vault, posts a turn in its caller's room and
//! edits the caller's note. Both verbs read their place from their input (`PlaceFrom::Input`) and the program names
//! none: each call's receipt names the place that the caller's direct call of the same verb names.

use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, READ_DOCUMENT};
use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_a::setting;
use core_gate::types::{LocalRunner, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Source};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use core_pack_api::{ActInput, ContentHash, RunnerInstance, RunnerStart, RunnerStep};
use host_home as _;
use host_node::forms::Forms;
use host_node::program::fenced_runner_with_forms;
use pack_code_mode::forms::{CodeSource, Execute, RunAnswer, RunState};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{keys, verbs};
use pack_notes::forms::{CreateArgs, Created, Overrides};
use pack_talk::forms::{End, PartArgs, PostArgs, Posted, ReadRoomArgs, RoomPage, TurnPlacing};
use pack_talk::verbs::{READ_ROOM, TURN_POST};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde_json::json;
use std::sync::Arc;

const PROGRAM: &str = "const asked = JSON.parse(input);
const posted = await talk.turn.post(asked.post);
await memory.edit_document(asked.edit);
finish(JSON.stringify(posted));";

/// The host's registered interpreter, as the harness takes one, with the forms of the verbs the program calls.
struct Fence;

struct Guest {
    runner: Box<dyn LocalRunner>,
    step: RunnerStep,
}

impl InProgramFence for Fence {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        _: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        let core = core_gate::tables::core_decl().unwrap();
        let packs = [pack_talk::declaration(), pack_notes::declaration()];
        let forms = Forms::of(&core, &packs, &[pack_talk::forms, pack_notes::forms]);
        let mut runner = fenced_runner_with_forms(Arc::new(forms)).unwrap();
        let start = RunnerStart::new(
            ContentHash::of(code),
            input.to_vec(),
            runner::FENCE_JS_IN_PROGRAM,
            vec![TURN_POST, EDIT_DOCUMENT],
        );
        let step = runner.start([1; 32], RunnerInstance::new([2; 32]), &start, code);
        Ok(Box::new(Guest { runner, step }))
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        if let Some(answer) = answer {
            let resume = self.step.resume_with(answer).unwrap();
            self.step = self.runner.resume([1; 32], &resume);
        }
        match self.step.clone() {
            RunnerStep::Done { output } => GuestStep::Done { output },
            RunnerStep::Import { import, args, .. } => GuestStep::Import { import, args },
            RunnerStep::Trapped { word } => GuestStep::Trapped { word },
            RunnerStep::OutOfBudget { .. } => GuestStep::OutOfFuel,
        }
    }
}

fn id(label: &str) -> Id {
    Id::of(Purpose::new("codemode.input_place"), &[label.as_bytes()])
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn at<T: Serialize>(place: Place, args: &T) -> ActInput {
    ActInput {
        place: Some(place),
        args: encode(args),
        ..ActInput::default()
    }
}

fn post(room: Id, head: Option<Id>, text: &str) -> PostArgs {
    PostArgs {
        placing: TurnPlacing {
            room,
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
    }
}

/// `text` put before the note's own.
fn edit(note: Id, text: &str) -> EditDocumentInput {
    EditDocumentInput {
        entity: EntityId(note),
        offset: 0,
        remove: 0,
        insert: text.into(),
        source: Source::UserStated,
        written_from: Vec::new(),
    }
}

#[test]
fn a_typescript_program_posts_a_turn_and_edits_a_note_at_the_place_the_direct_calls_name() {
    let packs = [
        pack_code_mode::declaration(),
        pack_talk::declaration(),
        pack_notes::declaration(),
    ];
    let build = Build::default()
        .with_pack(packs[0].clone(), pack_code_mode::body())
        .with_pack(packs[1].clone(), pack_talk::body())
        .with_pack(packs[2].clone(), pack_notes::body())
        .with_in_program_runner(runner::FENCE_JS_IN_PROGRAM, Arc::new(Fence));
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    let review = vault.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false));
    done(review, &setting::SET);

    // A member of the vault, in a room of their own place, with a note there.
    let home = Place::whole_world(id("home"));
    let place = Place {
        relationship: Axis::One(id("the room")),
        ..home
    };
    let author = vault.let_in("input-place-author", Some(home));
    let made = vault.owner_frame(MAKE_ROOM, at(place, &Nothing), place);
    let room: Id = decode(&done(made, &MAKE_ROOM).0);
    let add = RoomAdd {
        room,
        who: author.person.0,
        history: History::Full,
        role: None,
    };
    let added = vault.owner_frame(ADD_TO_ROOM, at(place, &add), place);
    vault.done_or_confirmed(added, &ADD_TO_ROOM);
    let create = CreateArgs {
        kind: "observation".into(),
        title: "Plan".into(),
        text: "the quince by the gate fruits late".into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides::default(),
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    };
    let key = Some(author.key);
    let created: Created = vault.done_by(key, pack_notes::verbs::CREATE, &create, place);
    let note = created.note;

    let first = at(place, &post(room, None, "posted directly"));
    let (posted, direct_post) = done(vault.call(key, TURN_POST, first, place), &TURN_POST);
    let head = Some(decode::<Posted>(&posted).turn);
    let change = at(place, &edit(note, "edited directly: "));
    let edited = vault.call(key, EDIT_DOCUMENT, change, place);
    let (_, direct_edit) = done(edited, &EDIT_DOCUMENT);

    let input = json!({
        "post": post(room, head, "posted by the program"),
        "edit": edit(note, "edited by the program, "),
    });
    let program = Execute {
        code: PROGRAM.into(),
        input: input.to_string().into_bytes(),
        imports: vec![TURN_POST, EDIT_DOCUMENT],
        source: CodeSource::Vault,
        framed: Vec::new(),
        language: ProgramLanguage::TypeScript,
    };
    let ran = vault.call_as(&author.key, verbs::EXECUTE, &program, place);
    let (answer, outer) = done(ran, &verbs::EXECUTE);
    let answer: RunAnswer = decode(&answer);
    let output = String::from_utf8_lossy(&answer.output);
    assert_eq!(answer.state, RunState::Finished, "{output}");
    assert_eq!(answer.calls, 2);

    let rows = vault.stored_rows();
    vault.reopen();
    let nested: Vec<Receipt> = rows
        .into_iter()
        .filter(|(_, row)| row.kind == core_gate::kinds::KIND_RECEIPT)
        .map(|(_, row)| row.read_in_form::<Receipt>().expect("a receipt reads"))
        .filter(|receipt| receipt.outer == Some(outer.call))
        .collect();
    for direct in [&direct_post, &direct_edit] {
        let of_verb: Vec<_> = nested.iter().filter(|r| r.verb == direct.verb).collect();
        let [receipt] = of_verb.as_slice() else {
            panic!("one call of {}: {nested:?}", direct.verb)
        };
        assert_eq!(
            (receipt.place, receipt.actor, receipt.end),
            (direct.place, direct.actor, ReceiptEnd::Applied)
        );
        assert_eq!(receipt.place, place);
    }

    let whole = ReadRoomArgs {
        room,
        after: None,
        rows: None,
        order: None,
        limit: None,
    };
    let page: RoomPage = vault.done_by(key, READ_ROOM, &whole, place);
    let messages = page.turns.into_iter().flat_map(|turn| turn.messages);
    let words: Vec<String> = messages.filter_map(|message| message.text).collect();
    assert_eq!(words, ["posted directly", "posted by the program"]);
    let text: Option<String> = vault.done_by(key, READ_DOCUMENT, &EntityId(note), place);
    assert_eq!(
        text.as_deref(),
        Some("edited by the program, edited directly: the quince by the gate fruits late")
    );
}
