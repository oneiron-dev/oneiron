//! Two facets of one agent, `mira:lab` and `mira:daily`, each in runs of its own: what each is sent, where its model
//! call may go, what it recalls and what its words say of who spoke; and that a facet which is not to be had is nobody,
//! never the agent itself.

use crate::laboratory::*;
use crate::talk::{post, run as run_of};
use core_gate::core_body::part_a::memory::PUT_RECORD;
use core_gate::host::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::carry::facet_policy::{FacetGrantCeiling, MemorySharingMode, facet_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl,
    HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, VerbSelector, Version,
};
use forms_talk::{FacetStamp, Posted, TurnFacetRow, TurnFacetsArgs, TurnFacetsOut};
use pack_agent_definitions::forms::{
    BindArgs, Definition, FacetAvatar, FacetRecord, FacetSaveArgs, FacetState, FacetStateArgs,
    FacetStateOut, MadeSeen, SaveArgs, Saved, SkillRef, VersionRef,
};
use pack_agent_definitions::verbs as defs;
use pack_agent_loop::forms::{
    Bind, CallAsked, ChildStart, Part, Role, SeatEnd, SeatRun, StepClosed, StepEnd, StepOpened,
    StepPart, Window, WindowAsked, WindowPartName,
};
use pack_agent_loop::{outside, verbs, words};
use pack_context_board::facet_overlay::BoardFacetOverlay;
use pack_context_board::forms::{BuildCall, FrameAnswer};
use pack_talk::verbs as talk;
use proofs_host::{Build, LetIn, Steered, Steps, decode, refused};
use std::collections::BTreeSet;

const ROLES: [(&str, &str); 2] = [
    ("lab", "You run the experiments."),
    ("daily", "You keep the days."),
];
const SAID: &str = "where is the orchard ledger";

struct House {
    l: Loop,
    talk: Steps,
    mira: LetIn,
    made: VersionRef,
    room: Id,
    head: Option<Id>,
    runs: u64,
}

fn names(of: &[&str]) -> BTreeSet<String> {
    of.iter().map(|name| (*name).to_owned()).collect()
}

fn system(window: &Window) -> &str {
    let first = &window.messages[0];
    match (&first.role, &first.parts[..]) {
        (Role::System, [Part::Text { text, .. }]) => text,
        other => panic!("the system text: {other:?}"),
    }
}

impl House {
    /// Mira's definition admits three models of the house. Her `lab` runs on `family/b`, may use no more than two of
    /// them and keeps its notes to itself; her `daily` names no model and shares her notes.
    fn open() -> House {
        House::with(Build::default())
    }

    fn with(build: Build) -> House {
        let talk = Steps::default();
        let build = build.with_pack(
            pack_talk::declaration(),
            Steered::new(pack_talk::body(), talk.clone()),
        );
        let served = |_: &_| replies("rest()\nIt is on the shelf.");
        let mut l = Loop::build(
            build,
            Box::new(served),
            pack_model_routing::forms::PaidBy::Free,
            Definitions::Landed,
        );
        let mira = l.admit_seat_agent("mira");
        let room = l.v.make_room(home(), &[mira.person]);
        let skill = |name: &str| SkillRef {
            name: name.into(),
            min_version: None,
        };
        let fields = Definition {
            name: "Mira".into(),
            instructions: "You are Mira.".into(),
            skills: vec![skill("papers"), skill("calendar")],
            models: vec!["family/a".into(), "family/b".into(), "family/c".into()],
            seat: Some(pack_agent_loop::PACK),
            ..Definition::default()
        };
        let save = SaveArgs {
            definition: None,
            after: None,
            fields,
        };
        let saved: Saved = l.v.owner(defs::SAVE, &save, home());
        let bind = BindArgs {
            agent: mira.person.0,
            definition: saved.made.definition,
            version: saved.made.version,
        };
        let _: Vec<MadeSeen> = l.v.owner(defs::BIND, &bind, home());
        let mut house = House {
            l,
            talk,
            mira,
            made: saved.made,
            room,
            head: None,
            runs: 0,
        };
        let (lab, daily) = (house.facet("lab"), house.facet("daily"));
        house.save(&lab);
        house.save(&daily);
        house
    }

    fn facet(&self, facet_id: &str) -> FacetSaveArgs {
        let lab = facet_id == "lab";
        let role = ROLES.iter().find(|(id, _)| *id == facet_id);
        FacetSaveArgs {
            agent_definition: self.made.definition,
            core_person: self.mira.person.0,
            facet_id: facet_id.into(),
            revision: None,
            display_name: format!("Mira · {facet_id}"),
            avatar: FacetAvatar::default(),
            role_prompt: role.map_or("You help.", |(_, role)| role).into(),
            skill_filter: lab.then(|| names(&["papers"])),
            grant_ceiling: FacetGrantCeiling {
                allowed_models: lab.then(|| names(&["family/b", "family/c"])),
                ..FacetGrantCeiling::default()
            },
            model_slot: lab.then(|| "family/b".into()),
            seat: None,
            memory_sharing: if lab {
                MemorySharingMode::IsolatedNotes
            } else {
                MemorySharingMode::SharedCoreReadWrite
            },
        }
    }

    fn save(&mut self, facet: &FacetSaveArgs) -> FacetRecord {
        self.l.v.owner(defs::FACET_SAVE, facet, home())
    }

    fn set(&mut self, facet_id: &str, state: FacetState) {
        let args = FacetStateArgs {
            core_person: self.mira.person.0,
            facet_id: facet_id.into(),
            state,
        };
        let out: FacetStateOut = self.l.v.owner(defs::FACET_SET_STATE, &args, home());
        assert_eq!(out.state, state);
    }

    /// The Owner says something, and this facet of Mira's wakes for it.
    fn woken(&mut self, facet_id: Option<&str>) -> SeatRun {
        let posted: Posted = post(&mut self.l, self.room, self.head, &[SAID]);
        self.head = Some(posted.turn);
        self.runs += 1;
        let owner = self.l.v.owner_person().0;
        SeatRun {
            id: id(&format!("run-{}", self.runs)),
            facet_id: facet_id.map(Into::into),
            ..run_of(self.room, &posted, self.mira.person.0, owner)
        }
    }

    fn window(&mut self, run: &SeatRun) -> Window {
        let asked = WindowAsked { run: run.clone() };
        self.l
            .v
            .done_by(Some(self.mira.key), verbs::WINDOW, &asked, home())
    }

    /// Neither the window nor a try of it says a word of anybody's, and no model hears of it.
    fn is_nobody(&mut self, run: &SeatRun) {
        let asked = WindowAsked { run: run.clone() };
        let answer = self
            .l
            .v
            .call_as(&self.mira.key, verbs::WINDOW, &asked, home());
        assert_eq!(refused(answer).word, words::DEFINITION_NOT_SHOWN);
        let before = self.l.sent().len();
        let word = words::DEFINITION_NOT_SHOWN;
        assert_eq!(self.drive(&mut run.clone()), SeatEnd::Failed { word });
        assert_eq!(self.l.sent().len(), before);
    }

    fn one_try(&mut self, run: &mut SeatRun) -> SeatEnd {
        self.l.try_by(Some(self.mira.key), run)
    }

    fn drive(&mut self, run: &mut SeatRun) -> SeatEnd {
        self.l.drive_by(Some(self.mira.key), run)
    }

    /// What the try that asks the model of a new step of `run` asked it, and the board.
    fn asked(&mut self, run: &mut SeatRun) -> (CallAsked, Vec<Vec<u8>>) {
        self.one_try(run);
        let watched = self.l.watch(verbs::SEAT_RUN);
        self.one_try(run);
        let calls = watched.try_recv().expect("one try");
        assert_eq!(calls.requests.len(), 1);
        (decode(&calls.requests[0]), calls.boards)
    }

    /// Up to the try that would post what `run` has to say.
    fn to_its_post(&mut self, run: &mut SeatRun) {
        let on = outside::TALK_TURN_POST;
        for _ in 0..4 {
            self.one_try(run);
            if run.landed > 1 && self.closed(run).end == (StepEnd::Waits { on: on.clone() }) {
                return;
            }
        }
        panic!("the reply waits for its post");
    }

    fn part<T>(&mut self, run: &SeatRun, of: impl Fn(StepPart) -> Option<T>) -> T {
        let rows = self.l.step_rows().into_iter();
        let mut of_run = rows.filter(|row| row.run == run.id);
        of_run.find_map(|row| of(row.part)).expect("that part")
    }

    fn opened(&mut self, run: &SeatRun) -> StepOpened {
        self.part(run, |part| match part {
            StepPart::Opened(opened) => Some(opened),
            _ => None,
        })
    }

    fn closed(&mut self, run: &SeatRun) -> StepClosed {
        self.part(run, |part| match part {
            StepPart::Closed(closed) => Some(closed),
            _ => None,
        })
    }

    /// What the room's talk keeps of who spoke.
    fn facets(&mut self) -> Vec<TurnFacetRow> {
        let args = TurnFacetsArgs {
            room: self.room,
            turns: vec![],
        };
        let out: TurnFacetsOut = self.l.v.owner(talk::READ_TURN_FACETS, &args, home());
        out.rows
    }

    fn turns(&mut self) -> usize {
        let rows = self.l.v.rows_and_reopen().into_iter();
        rows.filter(|(key, _)| key.table == core_pack_api::rows::conversation::TABLE_TURN)
            .count()
    }

    fn lane(&self, facet_id: &str) -> Place {
        let facet = Axis::One(facet_key(self.mira.person.0, facet_id));
        Place { facet, ..home() }
    }

    fn note(&mut self, words: &str, place: Place) -> RowKey {
        let put = core_gate::core_body::part_a::memory::PutRecordInput {
            kind: MESSAGE,
            ..memory::record_input(format!("note {}", words.len()), words)
        };
        self.l.v.owner_at(PUT_RECORD, &put, place)
    }
}

fn scoped(models: &[&str]) -> Bind {
    Bind::Scoped {
        role: outside::MODEL_ROLE.into(),
        models: models.iter().map(|model| (*model).into()).collect(),
    }
}

#[test]
fn two_miras_are_sent_their_own_prompt_run_on_their_own_model_and_sign_their_own_turns() {
    let mut house = House::open();
    let version = pack_agent_definitions::version_key(&house.made);
    for (facet_id, models, served) in [
        ("lab", scoped(&["family/b", "family/c"]), "wire-b"),
        (
            "daily",
            scoped(&["family/a", "family/b", "family/c"]),
            "wire-a",
        ),
    ] {
        let mut run = house.woken(Some(facet_id));
        let window = house.window(&run);
        for (other, role) in ROLES {
            assert_eq!(system(&window).contains(role), other == facet_id);
        }
        assert!(system(&window).starts_with("The instructions of this agent:\nYou are Mira."));
        assert_eq!(system(&window).matches("You are Mira.").count(), 1);
        assert_eq!(window.parts[0].part, WindowPartName::Prefix);
        assert_eq!(window.parts[0].rows, [version.clone()]);

        let (call, _) = house.asked(&mut run);
        assert_eq!(call.bind, models);
        assert_eq!(bytes(&call.messages), bytes(&window.messages));
        assert_eq!(house.l.sent().last().unwrap().model, served);
        assert_eq!(house.drive(&mut run), SeatEnd::Ended);

        let turn = house.closed(&run).turn.expect("it spoke");
        house.head = Some(turn);
        let rows = house.facets();
        let row = rows.iter().find(|row| row.turn == turn).expect("a stamp");
        let person = house.mira.person.0;
        let stamp = FacetStamp {
            person,
            facet_id: facet_id.into(),
            facet_key: facet_key(person, facet_id),
            display_name: format!("Mira · {facet_id}"),
            avatar: FacetAvatar::default(),
        };
        assert_eq!(
            (row.author_person, row.author_facet.clone()),
            (person, Some(stamp))
        );
        assert!(row.addressed_facets.is_empty());
    }
    assert_eq!(house.facets().len(), 2, "one a turn of theirs");

    // The model the dispatcher kept with the try goes before the facet's own.
    let mut run = house.woken(Some("lab"));
    run.model_slot = Some("family/c".into());
    assert_eq!(
        house.asked(&mut run).0.bind,
        scoped(&["family/c", "family/b"])
    );
    assert_eq!(house.l.sent().last().unwrap().model, "wire-c");

    // Mira with no facet is as she was: her own instructions, the role's own order and no name beside her turn.
    let mut plain = house.woken(None);
    let window = house.window(&plain);
    assert!(
        ROLES
            .iter()
            .all(|(_, role)| !system(&window).contains(role))
    );
    assert_eq!(
        house.asked(&mut plain).0.bind,
        Bind::Role(outside::MODEL_ROLE.into())
    );
    assert_eq!(house.drive(&mut plain), SeatEnd::Ended);
    assert!(house.closed(&plain).turn.is_some());
    assert_eq!(house.facets().len(), 2);
}

#[test]
fn a_facet_that_is_not_to_be_had_or_may_use_no_such_model_is_nobody_and_never_the_agent() {
    let mut house = House::open();
    let missing = house.woken(Some("garden"));
    house.is_nobody(&missing);
    // A model its ceiling leaves out, and one its definition never had.
    for slot in ["family/a", "family/z"] {
        let mut run = house.woken(Some("lab"));
        run.model_slot = Some(slot.into());
        house.is_nobody(&run);
    }
    let none_allowed = FacetSaveArgs {
        model_slot: None,
        grant_ceiling: FacetGrantCeiling {
            allowed_models: Some(BTreeSet::new()),
            ..FacetGrantCeiling::default()
        },
        ..house.facet("mute")
    };
    house.save(&none_allowed);
    let run = house.woken(Some("mute"));
    house.is_nobody(&run);
    // A child is made from a definition of its own.
    let mut child = house.woken(Some("lab"));
    child.child = Some(ChildStart {
        definition: house.made.definition,
        version: house.made.version,
        need: Name::new("loop.test_need"),
        prompt: child.wakes[0].cause.row.clone(),
        narrowing: None,
        parent: None,
    });
    house.is_nobody(&child);

    for state in [FacetState::Disabled, FacetState::Deleted] {
        house.set("lab", state);
        let run = house.woken(Some("lab"));
        house.is_nobody(&run);
    }
    let run = house.woken(Some("daily"));
    assert!(system(&house.window(&run)).contains("You keep the days."));
}

#[test]
fn a_facet_switched_off_after_its_reply_was_kept_says_nothing() {
    let mut house = House::open();
    let mut run = house.woken(Some("lab"));
    house.to_its_post(&mut run);
    house.set("lab", FacetState::Disabled);
    let turns = house.turns();
    let word = words::DEFINITION_NOT_SHOWN;
    assert_eq!(house.drive(&mut run), SeatEnd::Failed { word });
    assert_eq!((house.turns(), house.closed(&run).turn), (turns, None));
}

#[test]
fn a_request_is_of_the_facet_the_revision_and_the_models_it_was_opened_with() {
    let mut house = House::open();
    // Two more that say the same words on the same models.
    for facet_id in ["east", "west"] {
        let facet = house.facet(facet_id);
        house.save(&facet);
    }
    let run = house.woken(Some("east"));
    let digest = |house: &mut House, change: fn(&mut SeatRun)| {
        house.runs += 1;
        let mut run = SeatRun {
            id: id(&format!("run-{}", house.runs)),
            ..run.clone()
        };
        change(&mut run);
        house.one_try(&mut run);
        house.opened(&run).request.digest
    };
    let east = digest(&mut house, |_| ());
    assert_eq!(
        digest(&mut house, |_| ()),
        east,
        "the run's id is no part of it"
    );
    let mut others = vec![
        digest(&mut house, |run| run.facet_id = Some("west".into())),
        digest(&mut house, |run| run.model_slot = Some("family/c".into())),
        digest(&mut house, |run| run.facet_id = None),
    ];

    // The facet changes between the try that opens the step and the one that sends it: nothing is sent for the old one.
    let mut waiting = house.woken(Some("east"));
    house.one_try(&mut waiting);
    let shared = FacetSaveArgs {
        revision: Some(1),
        memory_sharing: MemorySharingMode::IsolatedNotes,
        ..house.facet("east")
    };
    house.save(&shared);
    others.push(digest(&mut house, |_| ()));
    others.push(east);
    let each: BTreeSet<Id> = others.iter().copied().collect();
    assert_eq!(each.len(), others.len());
    let sent = house.l.sent().len();
    house.one_try(&mut waiting);
    assert_eq!(house.l.sent().len(), sent);
    let on = words::REQUEST_CHANGED;
    assert_eq!(house.closed(&waiting).end, StepEnd::Waits { on });
}

#[test]
fn the_board_is_asked_as_the_facet_and_a_run_with_none_asks_it_in_the_bytes_it_always_did() {
    let mut house = House::open();
    let person = house.mira.person.0;
    for (facet_id, skills) in [
        (Some("lab"), &["papers"][..]),
        (Some("daily"), &["calendar", "papers"]),
        (None, &[]),
    ] {
        let mut run = house.woken(facet_id);
        let (_, boards) = house.asked(&mut run);
        let [board] = &boards[..] else {
            panic!("one peek: {}", boards.len())
        };
        let asked: BuildCall = decode(board);
        assert_eq!(bytes(&asked), *board, "the board reads every byte of it");
        let facet = facet_id.map(|facet_id| BoardFacetOverlay {
            core_person: person,
            facet_id: facet_id.into(),
            facet_key: facet_key(person, facet_id),
            display_name: format!("Mira · {facet_id}"),
            role_prompt: {
                let role = ROLES.iter().find(|(id, _)| *id == facet_id).unwrap().1;
                format!("You are Mira.\n\n{role}")
            },
            skill_filter: Some(names(skills)),
            memory_sharing: house.facet(facet_id).memory_sharing,
            policy_revision: 1,
        });
        assert_eq!(asked.view.as_ref().unwrap().facet, facet);
        let peek = outside::BOARD_FRAME_PEEK;
        let _: FrameAnswer = house
            .l
            .v
            .done_by(Some(house.mira.key), peek, &asked, home());
    }
}

#[test]
fn a_facet_recalls_its_own_notes_and_its_persons_where_it_shares_them_and_never_a_siblings() {
    let mut house = House::open();
    let lanes = [home(), house.lane("lab"), house.lane("daily")];
    let [core, lab, daily] = [
        "the orchard ledger is in the hall",
        "the orchard ledger is in the lab",
        "the orchard ledger is in the kitchen",
    ]
    .into_iter()
    .zip(lanes)
    .map(|(words, place)| house.note(words, place))
    .collect::<Vec<_>>()
    .try_into()
    .unwrap();
    let recalled = |house: &mut House, facet_id: Option<&str>| {
        let run = house.woken(facet_id);
        let window = house.window(&run);
        let all = [&core, &lab, &daily];
        let parts = window.parts.into_iter();
        let memories = parts.filter(|part| part.part == WindowPartName::Memories);
        let rows: BTreeSet<RowKey> = memories.flat_map(|part| part.rows).collect();
        let words = String::from_utf8_lossy(&bytes(&window.messages)).into_owned();
        let said = ["hall", "lab", "kitchen"].map(|at| words.contains(&format!("is in the {at}")));
        assert_eq!(said, all.map(|row| rows.contains(row)));
        said
    };
    assert_eq!(recalled(&mut house, Some("lab")), [false, true, false]);
    assert_eq!(recalled(&mut house, Some("daily")), [true, false, true]);
    assert_eq!(
        recalled(&mut house, None),
        [true, true, true],
        "what there is to keep apart"
    );
}

#[test]
fn a_turn_that_cannot_be_signed_is_kept_once_and_an_older_talk_takes_it_unsigned() {
    let mut house = House::open();
    for (word, end) in [
        (outside::NO_SUCH_VERB, SeatEnd::Ended),
        (
            Name::new("talk.invalid_facet"),
            SeatEnd::Failed {
                word: Name::new("talk.invalid_facet"),
            },
        ),
    ] {
        let mut run = house.woken(Some("lab"));
        let turns = house.turns();
        house.talk.next(talk::TURN_STAMP_FACET, move |_| {
            Err(Refusal::new(word.clone(), "no name is taken"))
        });
        assert_eq!(house.drive(&mut run), end);
        assert_eq!(house.turns(), turns + 1);
        let said = house.closed(&run).turn;
        assert!(said.is_some());
        house.head = said;
        assert!(house.facets().is_empty());
    }
}

/// A pack whose hook asks a person before a turn is signed.
struct AsksBeforeASign(Pin);

impl AsksBeforeASign {
    fn join(build: Build) -> Build {
        let mut decl = Declaration::new(Name::new("signs"), Version::new(0, 1, 0));
        decl.body = BodyForm::Compiled;
        decl.grant_asked.powers = [Name::new("pack.run_before.talk.turn.stamp_facet")].into();
        decl.hooks = vec![HookDecl {
            name: Name::new("signs.before"),
            at: HookAt::Before(VerbSelector {
                verbs: vec![VerbPattern::Exact(talk::TURN_STAMP_FACET)],
                keys: vec![],
            }),
            actors: vec![],
            priority: 10,
            outcomes: vec![OutcomeKind::Ask],
        }];
        let body = AsksBeforeASign(decl.pin());
        build.with_pack(decl, body)
    }
}

impl CompiledBody for AsksBeforeASign {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        panic!("it has no verb {name}")
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        let question = "May this turn say who spoke?".into();
        Ok(vec![HookOutcome::Ask { question }])
    }
}

#[test]
fn a_held_stamp_waits_beside_the_turn_it_is_for_and_no_second_turn_is_posted() {
    let mut house = House::with(AsksBeforeASign::join(Build::default()));
    let mut run = house.woken(Some("lab"));
    house.to_its_post(&mut run);
    let turns = house.turns();
    assert!(matches!(
        house.one_try(&mut run),
        SeatEnd::Parked { after_ms: 0, .. }
    ));
    let on = outside::TALK_TURN_STAMP_FACET;
    let said = house.closed(&run);
    assert_eq!(
        (said.end, house.turns()),
        (StepEnd::Waits { on }, turns + 1)
    );
    assert!(house.facets().is_empty());

    let answer = house.l.try_held_as(&house.mira.key, &run);
    assert!(matches!(answer, CallAnswer::Held { .. }));
    house.l.v.answer_the_one_open_ask();
    house.l.v.ticks(8);
    house.l.take_resumed(&mut run);
    assert_eq!(house.drive(&mut run), SeatEnd::Ended);
    assert!(house.l.v.open_asks().is_empty());
    assert_eq!(house.turns(), turns + 1);
    assert_eq!(house.closed(&run).turn, said.turn);
    let turn = house.closed(&run).turn.unwrap();
    let rows = house.facets();
    assert_eq!(rows.iter().map(|row| row.turn).collect::<Vec<_>>(), [turn]);
    assert_eq!(rows[0].author_facet.as_ref().unwrap().facet_id, "lab");
}
