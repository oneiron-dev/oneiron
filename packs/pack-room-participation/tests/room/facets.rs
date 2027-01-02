//! One turn that names two facets of one agent, from the post to the seats: talk keeps whom it names, the hearing asks
//! a wake of each, and each advances a run of its own on the seat its facet names.

use crate::talk::{addressed, in_thread, said, stored_wakes, with_talk};
use crate::{agent, home, installed, own_acts};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::{Answer, BodyForm, Declaration, VerbDecl, Version};
use forms_dispatch::{SeatDescribed, SeatEnd, SeatEnded, SeatNoted, SeatRun};
use pack_agent_definitions::forms::{
    BindArgs, Definition, FacetAvatar, FacetRecord, FacetSaveArgs, FacetState, FacetStateArgs,
    FacetStateOut, SaveArgs, Saved,
};
use pack_agent_definitions::verbs as agentdef;
use pack_agent_dispatch::forms::{AdvanceRequest, AdvanceWake, Advanced, Woken, names};
use pack_agent_dispatch::verbs::{ADVANCE, WAKE};
use pack_agent_dispatch::{facet_room_run_id, facet_wake_id, ports, room_run_id, wake_id, words};
use pack_room_participation::forms::{Cause, TurnPlacing, WakeArgs};
use pack_room_participation::verbs;
use pack_talk::forms::{Addressed, Posted};
use pack_talk::kept_forms::turn_row_key;
use pack_talk::verbs::{READ_ROOM, READ_TURN, TURN_POST};
use proofs_host::models::encode;
use proofs_host::openings::overlaid;
use proofs_host::{Build, LetIn, Vault, decode, refused};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

const LAB_RUNNER: Name = Name::new("lab-runner");
const LOOP: Name = Name::new("loop");

/// What each seat was handed, in the order of the runs.
type Runs = Arc<Mutex<Vec<(Name, SeatRun)>>>;

/// A seat that ends each run at once and keeps what it was handed.
fn with_seat(build: Build, pack: Name, runs: &Runs) -> Build {
    let [describe, run, note] =
        ["desc", "run", "note"].map(|of| Name::parse(&format!("{pack}.{of}")).unwrap());
    let mut d = Declaration::new(pack.clone(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled = vec![ports::SEAT];
    d.verbs = vec![
        VerbDecl::read(describe.clone(), names::SEAT_NOTHING, names::SEAT_DESCRIBED)
            .filling(ports::SEAT, ports::SEAT_DESCRIBE),
        VerbDecl::read(run.clone(), names::SEAT_RUN, names::SEAT_ENDED)
            .filling(ports::SEAT, ports::SEAT_RUN),
        VerbDecl::read(note.clone(), names::SEAT_NOTE, names::SEAT_NOTED)
            .filling(ports::SEAT, ports::SEAT_NOTE),
    ];
    d.grant_asked.powers = [describe.clone(), run.clone(), note].into();
    let runs = runs.clone();
    let seat = overlaid(&d, pack_talk::body(), move |_, name, _, _, input, _| {
        let output = if name == &describe {
            encode(&SeatDescribed { outside: false })
        } else if name == &run {
            let frame: core_pack_api::ActInput = decode(input);
            runs.lock()
                .unwrap()
                .push((pack.clone(), decode(&frame.args)));
            encode(&SeatEnded {
                end: SeatEnd::Ended,
                undone: Vec::new(),
                streams: Vec::new(),
            })
        } else {
            encode(&SeatNoted { taken: false })
        };
        Some(Ok(Answer {
            output,
            ..Answer::default()
        }))
    });
    build.with_pack(d, seat)
}

struct House {
    vault: Vault,
    mira: LetIn,
    room: Id,
    runs: Runs,
}

impl House {
    /// A room with Mira, whose definition runs on `loop`; her `lab` names a seat and a model, and her `daily` neither.
    fn open() -> House {
        let runs = Runs::default();
        let build = with_talk(pack_talk::body()).with_pack(
            pack_agent_definitions::declaration(),
            pack_agent_definitions::body(),
        );
        let mut vault = installed(with_seat(with_seat(build, LAB_RUNNER, &runs), LOOP, &runs));
        vault.never_ask_for_reversible_work();
        let mira = agent(&mut vault, "mira");
        let hers = [
            WAKE,
            ADVANCE,
            Name::new("dispatch.cursor.move"),
            READ_ROOM,
            READ_TURN,
            pack_talk::verbs::READ_SPAN,
            agentdef::GET,
            agentdef::SEAT_OF,
            powers::READ,
        ];
        vault.give(Holder::person(mira.person), None, &hers, Reach::At(home()));
        let fields = Definition {
            name: "Mira".into(),
            models: vec!["big".into()],
            seat: Some(LOOP),
            ..Definition::default()
        };
        let saved: Saved = vault.owner(
            agentdef::SAVE,
            &SaveArgs {
                definition: None,
                after: None,
                fields,
            },
            home(),
        );
        let bind = BindArgs {
            agent: mira.person.0,
            definition: saved.made.definition,
            version: saved.made.version,
        };
        let bound = vault.owner_answer(agentdef::BIND, &bind, home());
        vault.done_or_confirmed(bound, &agentdef::BIND);
        for (facet_id, seat, model) in [
            ("lab", Some(LAB_RUNNER), Some("big")),
            ("daily", None, None),
        ] {
            let facet = FacetSaveArgs {
                agent_definition: saved.made.definition,
                core_person: mira.person.0,
                facet_id: facet_id.into(),
                revision: None,
                display_name: format!("Mira · {facet_id}"),
                avatar: FacetAvatar::default(),
                role_prompt: "Answer as this one.".into(),
                skill_filter: None,
                grant_ceiling: Default::default(),
                model_slot: model.map(Into::into),
                seat,
                memory_sharing: Default::default(),
            };
            let _: FacetRecord = vault.owner(agentdef::FACET_SAVE, &facet, home());
        }
        let room = vault.make_room(home(), &[mira.person]);
        House {
            vault,
            mira,
            room,
            runs,
        }
    }

    fn post(&mut self, head: Option<Id>, handles: &[&str]) -> Id {
        let named = handles
            .iter()
            .map(|handle| Addressed::Handle(handle.to_string()))
            .collect();
        let placing = TurnPlacing {
            addressed: named,
            ..in_thread(self.room, None, head)
        };
        let posted: Posted = self.vault.owner_at(TURN_POST, &said(placing), home());
        assert!(own_acts(&self.vault.ticks(8), &verbs::HEARD) > 0);
        posted.turn
    }

    fn cause(&self, turn: Id) -> Cause {
        Cause {
            kind: TABLE_TURN,
            row: turn_row_key(self.room, turn),
        }
    }

    fn request(&self, turn: Id, facet_id: Option<&str>) -> AdvanceRequest {
        let wake = AdvanceWake::Room {
            room: self.room,
            turn,
        };
        AdvanceRequest {
            wake,
            expected: 0,
            facet_id: facet_id.map(Into::into),
        }
    }

    fn advance(&mut self, turn: Id, facet_id: Option<&str>) -> Advanced {
        let request = self.request(turn, facet_id);
        self.vault
            .done_by(Some(self.mira.key), ADVANCE, &request, home())
    }

    fn refused(&mut self, turn: Id, facet_id: &str) -> Name {
        let request = self.request(turn, Some(facet_id));
        refused(
            self.vault
                .call_as(&self.mira.key, ADVANCE, &request, home()),
        )
        .word
    }

    /// The ids of every wake that stands.
    fn wakes(&mut self) -> BTreeSet<Id> {
        let wakes = stored_wakes(&mut self.vault).into_keys();
        wakes
            .map(|key| Id::from_stored(key.key.strip_suffix(b"/wake").unwrap()).unwrap())
            .collect()
    }

    /// The ids of every run that stands.
    fn cursors(&mut self) -> BTreeSet<Id> {
        let rows = self.vault.rows_and_reopen().into_iter().map(|(key, _)| key);
        let cursors = rows.filter(|key| key.table == pack_agent_dispatch::kinds::CURSOR);
        cursors
            .filter_map(|key| Id::from_stored(key.key.strip_suffix(b"/run")?))
            .collect()
    }
}

#[test]
fn a_turn_to_two_facets_gives_two_wakes_and_two_runs_each_on_its_own_seat() {
    let mut house = House::open();
    let her = house.mira.person.0;
    let turn = house.post(None, &["@mira:lab", "@mira:daily"]);
    let cause = house.cause(turn);
    let [lab, daily] = ["lab", "daily"].map(|facet| facet_wake_id(&her, &cause, Some(facet)));
    assert_eq!(
        house.wakes(),
        [lab, daily].into(),
        "a wake of each, and none of her with no facet"
    );

    let ran = ["lab", "daily"].map(|facet| house.advance(turn, Some(facet)).run);
    let run_of = |facet: &str| facet_room_run_id(&her, &home(), &house.room, &turn, Some(facet));
    assert_eq!(ran, ["lab", "daily"].map(run_of));
    assert_ne!(ran[0], ran[1]);
    let runs = house.runs.lock().unwrap().clone();
    let handed: Vec<_> = runs
        .iter()
        .map(|(seat, run)| {
            (
                seat.clone(),
                run.id,
                run.agent,
                run.wakes[0].wake,
                run.facet_id.as_deref(),
                run.model_slot.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        handed,
        [
            (LAB_RUNNER, ran[0], her, lab, Some("lab"), Some("big")),
            (LOOP, ran[1], her, daily, Some("daily"), None)
        ]
    );
    assert!(runs.iter().all(|(_, run)| run.wakes.len() == 1));
    assert_eq!(house.cursors(), ran.into());

    // Heard again, woken again and advanced again: nothing more stands, and no seat is handed anything.
    assert_eq!(own_acts(&house.vault.ticks(8), &verbs::HEARD), 0);
    for (facet, wake) in [("lab", lab), ("daily", daily)] {
        let again = WakeArgs {
            agent: her,
            cause: cause.clone(),
            line: None,
            class: None,
            job: None,
            from: None,
            facet_id: Some(facet.into()),
        };
        let woken: Woken = house
            .vault
            .done_by(Some(house.mira.key), WAKE, &again, home());
        assert_eq!(woken.wake, wake);
        assert_eq!(house.refused(turn, facet), words::RUN_ENDED);
    }
    assert_eq!(
        (house.wakes(), house.cursors()),
        ([lab, daily].into(), ran.into())
    );
    assert_eq!(house.runs.lock().unwrap().len(), 2);

    // Her own name alone is the wake and the run it always was.
    let plain = house.post(Some(turn), &["@mira"]);
    let wake = wake_id(&her, &house.cause(plain));
    assert_eq!(house.wakes(), [lab, daily, wake].into());
    assert_eq!(
        house.refused(plain, "lab"),
        words::NOT_WOKEN,
        "the turn names no facet"
    );
    let run = house.advance(plain, None).run;
    assert_eq!(run, room_run_id(&her, &home(), &house.room, &plain));
    let (seat, handed) = house.runs.lock().unwrap().last().cloned().unwrap();
    assert_eq!((seat, handed.id, handed.wakes[0].wake), (LOOP, run, wake));
    assert_eq!((handed.facet_id, handed.model_slot), (None, None));
    assert_eq!(house.cursors(), [ran[0], ran[1], run].into());
}

#[test]
fn a_facet_that_is_off_runs_nothing_and_the_agent_itself_still_does() {
    let mut house = House::open();
    let her = house.mira.person.0;
    let off = FacetStateArgs {
        core_person: her,
        facet_id: "lab".into(),
        state: FacetState::Disabled,
    };
    let _: FacetStateOut = house.vault.owner(agentdef::FACET_SET_STATE, &off, home());
    let turn = house.post(None, &["@mira:lab"]);
    assert_eq!(
        house.refused(turn, "lab"),
        pack_agent_definitions::words::FACET_INACTIVE
    );
    assert!(house.cursors().is_empty() && house.runs.lock().unwrap().is_empty());

    let placing = addressed(house.room, None, Some(turn), &[house.mira]);
    let posted: Posted = house.vault.owner_at(TURN_POST, &said(placing), home());
    house.vault.ticks(8);
    house.advance(posted.turn, None);
    assert_eq!(house.runs.lock().unwrap().len(), 1);
}
