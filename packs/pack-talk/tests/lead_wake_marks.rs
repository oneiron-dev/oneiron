//! One scoped carrier polls two leads of the same room, on a fresh and an upgraded vault.
use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_b::checkin::{ModeChange, WRITE_MODE_ROW};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View, Want};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin,
};
use pack_talk::forms::{
    End, PartArgs, PostArgs, Posted, TurnPlacing, WakeArgs, WakeLine, WakeMark,
};
use pack_talk::kept_forms::conversation_row_key;
use pack_talk::{body, declaration, kinds, powers, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("talk.lead_wake_marks");

fn old_key(room: Id) -> RowKey {
    let mut bytes = conversation_row_key(room).key;
    bytes.extend_from_slice(b"/wake");
    RowKey::new(kinds::WAKE_MARK, bytes)
}

fn lead_key(room: Id, lead: Id) -> RowKey {
    let mut key = old_key(room);
    key.key.push(b'/');
    key.key.extend_from_slice(&lead.to_stored());
    key
}

// Seed one take in the old form or a damaged snapshot through the fixture vault.
// Reopen with Talk's actual body before exercising reads, takes and retries.
#[derive(Clone, Copy)]
enum Seed {
    Legacy(Id),
    TornBaseline,
    BadPersonal,
    FullCounter,
}

impl CompiledBody for Seed {
    fn pin(&self) -> Pin {
        body().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut answer = body().call(name, cx, view, input, core)?;
        if name == &verbs::WAKE_TAKE {
            let args: WakeArgs = decode(&decode::<ActInput>(input).args);
            let [Want::Put(draft)] = answer.batch.wants.as_slice() else {
                panic!("one old take")
            };
            let mut mark: WakeMark = decode(&draft.body);
            let key = old_key(args.room);
            let mut batch = Batch::new().expect(key.clone(), Expected::Absent);
            match *self {
                Seed::Legacy(timer) => {
                    mark.wake = Some(timer);
                    mark.took.push(timer);
                }
                Seed::BadPersonal => {
                    // A personal row with trailing junk must not fall back to the valid baseline.
                    let mut bad = draft.clone();
                    bad.body.push(0);
                    batch = batch.expect(bad.key.clone(), Expected::Absent).put(bad);
                }
                Seed::FullCounter => mark.takes = u64::MAX,
                Seed::TornBaseline => {}
            }
            let mut old = Draft::of(key, kinds::WAKE_MARK, cx.place, &mark);
            if matches!(self, Seed::TornBaseline) {
                old.body.pop();
            }
            answer.batch = batch.put(old);
        }
        Ok(answer)
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        body().hook(name, cx, view, point)
    }
}

fn at(place: Place, args: impl serde::Serialize) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&args).unwrap(),
        ..ActInput::default()
    }
}

struct Room {
    vault: Vault,
    room: Id,
    place: Place,
    taker: LetIn,
    head: Option<Id>,
}

impl Room {
    fn open(build: Build) -> Self {
        let mut vault = Vault::open(build);
        vault.install(&declaration());
        let place = Place {
            relationship: Axis::One(Id::of(TEST, &[b"room"])),
            ..Place::whole_world(Id::of(TEST, &[b"home"]))
        };
        let made = vault.owner_frame(MAKE_ROOM, at(place, Nothing), place);
        let room = decode(&done(made, &MAKE_ROOM).0);
        let taker = vault.let_in_agent("carrier", None);
        vault.give(
            Holder::person(taker.person),
            None,
            &[powers::WAKE_READ, powers::WAKE_TAKE],
            Reach::At(place),
        );
        // The Owner's policy for this one carrier, as in tools/m3/carrier.sh.
        let mode: ModeChange = serde_json::from_value(serde_json::json!({"Put": {
            "id": Id::of(TEST, &[b"carrier policy"]),
            "about": {"Class": REVERSIBLE_WORK},
            "at": "Vault",
            "whom": {"Person": taker.person},
            "mode": "NeverAsk",
            "author": {"PolicyHolder": vault.owner_person()}
        }}))
        .unwrap();
        let answer = vault.owner_answer(WRITE_MODE_ROW, &mode, core_vault::log::log_place());
        vault.done_or_confirmed(answer, &WRITE_MODE_ROW);
        let named = (taker.person, vault.this_machine().id, None::<Id>);
        let answer = vault.owner_answer(NAME_AGENT, &named, core_vault::log::log_place());
        vault.done_or_confirmed(answer, &NAME_AGENT);
        let mut fixture = Self {
            vault,
            room,
            place,
            taker,
            head: None,
        };
        fixture.join(taker);
        fixture
    }

    fn join(&mut self, who: LetIn) {
        let add = RoomAdd {
            room: self.room,
            who: who.person.0,
            history: History::Full,
            role: None,
        };
        let answer = self
            .vault
            .owner_frame(ADD_TO_ROOM, at(self.place, add), self.place);
        self.vault.done_or_confirmed(answer, &ADD_TO_ROOM);
    }

    fn post(&mut self, who: Option<LetIn>, verb: Name, text: &str) -> Id {
        self.post_with_end(who, verb, text, End::Complete)
    }

    fn post_with_end(&mut self, who: Option<LetIn>, verb: Name, text: &str, end: End) -> Id {
        let placing = TurnPlacing {
            room: self.room,
            thread: None,
            head: self.head,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        };
        let post = PostArgs {
            placing,
            parts: vec![PartArgs {
                text: text.into(),
                quote: None,
            }],
            end,
            level: None,
        };
        let answer = self.vault.call(
            who.map(|w| w.key),
            verb.clone(),
            at(self.place, post),
            self.place,
        );
        let posted: Posted = decode(&done(answer, &verb).0);
        self.head = posted.head;
        posted.turn
    }

    fn wake(&mut self, verb: Name, lead: Id) -> WakeLine {
        let answer = self.call_wake(verb.clone(), lead, Some(1));
        decode(&done(answer, &verb).0)
    }

    fn call_wake(&mut self, verb: Name, lead: Id, page: Option<u32>) -> CallAnswer {
        let args = WakeArgs {
            room: self.room,
            lead,
            page,
            expect_entry: None,
        };
        self.vault
            .call_signed(&self.taker.key, verb, &args, self.place)
    }

    fn restart(&mut self) -> BTreeMap<RowKey, Row> {
        let marks = self
            .vault
            .stored_rows()
            .into_iter()
            .filter(|(key, _)| key.table == kinds::WAKE_MARK)
            .collect();
        self.vault.reopen();
        marks
    }

    fn mark(&self, marks: &BTreeMap<RowKey, Row>, lead: Id) -> WakeMark {
        let row = &marks[&lead_key(self.room, lead)];
        let mark: WakeMark = decode(&row.body);
        assert_eq!(mark.by, self.taker.person.0);
        let original_form = (
            mark.read_on,
            mark.wake,
            &mark.took,
            mark.by,
            mark.at,
            mark.takes,
        );
        assert_eq!(row.body, postcard::to_allocvec(&original_form).unwrap());
        mark
    }
}

fn line(text: &str, taken: bool, rows: u64, takes: u64) -> WakeLine {
    WakeLine {
        line: text.into(),
        taken,
        rows,
        takes,
        clock: None,
        watch_ids: Vec::new(),
        entry: None,
    }
}

fn invalid_marks(build: &Build) {
    for seed in [Seed::TornBaseline, Seed::BadPersonal, Seed::FullCounter] {
        let mut room = Room::open(Build::default().with_pack(declaration(), seed));
        let who = room.vault.let_in("lead", None);
        room.join(who);
        let lead = who.person.0;
        room.post(None, verbs::TURN_POST, "before restart");
        assert!(room.wake(verbs::WAKE_TAKE, lead).taken);
        room.vault.build = build.clone();
        let snapshot = room.restart();
        room.post(None, verbs::TURN_POST, "new answer");
        if matches!(seed, Seed::FullCounter) {
            assert_eq!(room.wake(verbs::WAKE_READ, lead).takes, u64::MAX);
        } else {
            let read = room.call_wake(verbs::WAKE_READ, lead, None);
            assert_eq!(refused(read).word, words::INPUT_UNREADABLE);
        }
        let take = room.call_wake(verbs::WAKE_TAKE, lead, None);
        assert_eq!(refused(take).word, words::INPUT_UNREADABLE);
        assert_eq!(room.restart(), snapshot);
    }
}

// The last eligible id, the bounded summary's last id and the scan cursor are all different.
fn beyond_summary(build: &Build) {
    let mut room = Room::open(build.clone());
    let who = room.vault.let_in("lead", None);
    room.join(who);
    let lead = who.person.0;
    let mut ids = Vec::new();
    for i in 0..64 {
        ids.push(room.post(None, verbs::TURN_POST, &format!("answer {i}")));
    }
    room.post(None, verbs::TURN_JOB_END, "last eligible");
    let tail = room.post_with_end(None, verbs::TURN_POST, "not finished", End::Incomplete);
    let read = room.call_wake(verbs::WAKE_READ, lead, Some(0));
    assert_eq!(
        decode::<WakeLine>(&done(read, &verbs::WAKE_READ).0),
        line("due now: the Owner's words in the room", false, 66, 0)
    );
    assert!(room.restart().is_empty());
    let take = room.call_wake(verbs::WAKE_TAKE, lead, None);
    assert_eq!(
        decode::<WakeLine>(&done(take, &verbs::WAKE_TAKE).0),
        line("taken: the Owner's words in the room", true, 66, 1)
    );
    let marks = room.restart();
    let mark = room.mark(&marks, lead);
    assert_eq!(mark.took, ids);
    assert_eq!(mark.read_on.unwrap().turn, tail);
    assert_eq!(
        room.wake(verbs::WAKE_TAKE, lead),
        line("nothing due", false, 0, 1)
    );
}

#[test]
fn lead_wake_marks() {
    let talk = declaration();
    core_pack::validate(&talk).unwrap();
    let kind = talk
        .kinds
        .iter()
        .find(|k| k.name == kinds::WAKE_MARK)
        .unwrap();
    assert_eq!(kind.goes_with, [kinds::CONVERSATION]);
    let build = Build::default().with_pack(talk, body());
    for timer in [None, Some(Id::of(TEST, &[b"spent timer"]))] {
        let mut room = Room::open(match timer {
            None => build.clone(),
            Some(timer) => Build::default().with_pack(declaration(), Seed::Legacy(timer)),
        });
        let first = room.vault.let_in("first lead", Some(room.place));
        let second = room.vault.let_in("second lead", None);
        room.join(first);
        room.join(second);
        let (a, b) = (first.person.0, second.person.0);
        let old = old_key(room.room);
        let base = u64::from(timer.is_some());
        if timer.is_some() {
            room.post(None, verbs::TURN_POST, "already taken before upgrade");
            assert!(room.wake(verbs::WAKE_TAKE, a).taken);
            room.vault.build = build.clone();
        }
        let baseline = room.restart();
        assert_eq!(baseline.len(), base as usize);
        assert_eq!(baseline.contains_key(&old), timer.is_some());

        // Empty for A but not B. Even a read all the way through must not mark B.
        let x = room.post(Some(first), verbs::TURN_POST, "first");
        let y = room.post(Some(first), verbs::TURN_POST, "second");
        assert_eq!(
            room.wake(verbs::WAKE_TAKE, a),
            line("nothing due", false, 2, base)
        );
        assert_eq!(
            room.wake(verbs::WAKE_READ, b),
            line("due now: an answer in the room", false, 2, base)
        );
        let empty = room.restart();
        assert_eq!(empty.len(), baseline.len() + 1);
        let moved = room.mark(&empty, a);
        assert_eq!(moved.read_on.unwrap().turn, y);
        assert_eq!((moved.takes, moved.wake), (base, timer));

        // The job wakes both. The last turn moves A's cursor past its last eligible id.
        let job = room.post(None, verbs::TURN_JOB_END, "job ended");
        let tail = room.post(Some(first), verbs::TURN_POST, "after the job");
        assert_eq!(
            room.wake(verbs::WAKE_TAKE, a),
            line("taken: a job's end in the room", true, 2, base + 1)
        );
        room.vault.reopen();
        assert_eq!(
            room.wake(verbs::WAKE_TAKE, b),
            line("taken: an answer in the room", true, 4, base + 1)
        );
        let marks = room.restart();
        assert_eq!(marks.len(), baseline.len() + 2);
        assert_eq!(marks.get(&old), baseline.get(&old));
        assert_eq!(room.mark(&marks, a).took, [job]);
        assert_eq!(room.mark(&marks, b).took, [x, y, job, tail]);
        for lead in [a, b] {
            let mark = room.mark(&marks, lead);
            assert_eq!(mark.read_on.unwrap().turn, tail);
            assert_eq!((mark.takes, mark.wake), (base + 1, timer));
            assert_eq!(
                room.wake(verbs::WAKE_TAKE, lead),
                line("nothing due", false, 0, base + 1)
            );
        }
        assert_eq!(room.restart(), marks);

        // Advancing an existing personal mark keeps the previous take intact. B has not moved.
        room.post(Some(first), verbs::TURN_POST, "not for A");
        let last = room.post(Some(first), verbs::TURN_POST, "also not for A");
        assert_eq!(
            room.wake(verbs::WAKE_TAKE, a),
            line("nothing due", false, 2, base + 1)
        );
        let advanced = room.restart();
        let mut previous = room.mark(&marks, a);
        let moved = room.mark(&advanced, a);
        assert_eq!(moved.read_on.unwrap().turn, last);
        previous.read_on = moved.read_on;
        assert_eq!(moved, previous);
        let b_key = lead_key(room.room, b);
        assert_eq!(advanced[&b_key], marks[&b_key]);
        assert_eq!(advanced.get(&old), baseline.get(&old));
        assert_eq!(
            room.wake(verbs::WAKE_READ, b),
            line("due now: an answer in the room", false, 2, base + 1)
        );
        assert_eq!(room.restart(), advanced);
        room.vault
            .erase(&conversation_row_key(room.room), room.place);
        assert!(room.restart().is_empty());
    }
    beyond_summary(&build);
    invalid_marks(&build);
}
