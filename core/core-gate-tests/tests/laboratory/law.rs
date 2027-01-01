//! The law of one verb the Owner opens by its own key, for the verbs a base host cannot bring to a valid call (the
//! rest stand in proofs-host's `openings_of_the_core`).

use super::{Device, Inner, Lab, OWNER, PROBE, RELAY, done, grant_of, held, opening_of, refused};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_checkin::classes::{MEMBER_ADD, MEMBER_REMOVE};
use core_checkin::{Author, Mode, ModeRow, Reply, Subject, Whom, mode_row_id, read_mode_rows};
use core_decls::grant::{Holder, Reach, pack_holder, powers, roles};
use core_gate::core_body::part_b::checkin::{ModeChange, WRITE_MODE_ROW};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::{CallAnswer, ReceiptEnd};
use core_pack_api::Access;
use core_people::PersonId;
use core_rows::scope::Place;
use serde::Serialize;

/// What a call comes to while the Owner's branch is closed to its caller.
#[derive(Clone)]
pub enum Closed {
    /// Held for the missing power directly, refused with this word through a pack.
    Refused(Name),
    /// Done, and answers this.
    Says(Vec<u8>),
}

pub fn mode_row(about: Subject, at: Reach, whom: Whom, mode: Mode, author: Author) -> ModeRow {
    ModeRow {
        id: mode_row_id(&about, &at, &whom, &author),
        about,
        at,
        whom,
        mode,
        author,
    }
}

pub fn work_policy(owner: PersonId, person: PersonId, mode: Mode) -> ModeChange {
    let work = Subject::Class(core_checkin::classes::REVERSIBLE_WORK);
    let row = mode_row(
        work,
        Reach::Vault,
        Whom::Person(person),
        mode,
        Author::PolicyHolder(owner),
    );
    ModeChange::Put(row)
}

impl Lab {
    #[track_caller]
    pub fn write_policy<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        place: Place,
        change: ModeChange,
    ) -> Result<(), Name> {
        let before = read_mode_rows(&self.rows()).rows;
        let result = match self.call_at(who, WRITE_MODE_ROW, &change, place) {
            CallAnswer::Refused { refusal, .. } => Err(refusal.word),
            CallAnswer::Done { receipt, .. } => {
                assert_eq!(receipt.end, ReceiptEnd::Applied);
                Ok(())
            }
            CallAnswer::Held { held, receipt } => {
                done(self.answer(OWNER, held, Reply::ApproveOnce));
                let report = self.tick();
                let resumed = report.receipts.iter().find(|r| r.call == receipt.call);
                match (resumed, report.refused.as_slice()) {
                    (Some(r), []) if r.end == ReceiptEnd::Applied => Ok(()),
                    (Some(r), refusals) if r.end == ReceiptEnd::Refused => {
                        let word = r.word.clone().expect("refused mode change");
                        assert!(
                            refusals.is_empty() || matches!(refusals, [e] if e.word == word),
                            "{refusals:?}"
                        );
                        Err(word)
                    }
                    // A refusal before the resumed act may have no receipt.
                    (None, [error]) => Err(error.word.clone()),
                    other => panic!("unexpected resumed mode change {other:?}"),
                }
            }
        };
        let after = read_mode_rows(&self.rows());
        assert_eq!(after.unreadable, 0);
        match change {
            _ if result.is_err() => assert_eq!(after.rows, before),
            ModeChange::Put(row) => {
                assert_eq!(after.rows.iter().find(|r| r.id == row.id), Some(&row))
            }
            ModeChange::Clear(id) => assert!(!after.rows.iter().any(|r| r.id == id)),
        }
        result
    }

    /// `verb`, under its ordinary `power`, is closed to a person until the Owner's Grant that names its key, or that
    /// key set to true: not by a Grant from anyone else, not by the key of `sibling`, not through a pack or for
    /// another; and closed again after either. `args` makes one more valid call each time.
    pub fn opens_by_its_key<T: Serialize>(
        &mut self,
        (verb, power, sibling): (&Name, &Name, &Name),
        closed: Closed,
        mut args: impl FnMut(&mut Lab) -> T,
    ) {
        let (_legacy_key, opening) = opening_of(verb);
        let label = |who: &str| format!("{who} of {verb}");
        let mina = self.let_in(&label("Mina"), &[]);
        let mut ordinary = grant_of(mina.holder(), &[power.clone(), RELAY]);
        ordinary.role = Some(roles::MEMBER);
        let ordinary = super::granted(&self.owner(GIVE, &ordinary));
        self.give(pack_holder(&PROBE), std::slice::from_ref(power));
        self.open_to(&mina, sibling);

        let input = args(self);
        self.stays_closed(&mina, verb, &closed, &input);
        let nori = self.let_in(&label("Nori"), &[powers::GIVE]);
        let grant = grant_of(mina.holder(), std::slice::from_ref(&opening));
        assert!(!matches!(
            self.call(&nori, GIVE, &grant),
            core_gate::CallAnswer::Done { .. }
        ));
        self.stays_closed(&mina, verb, &closed, &input);

        let grant = self.open_to(&mina, verb);
        match (self.through_a_pack(&mina, verb.clone(), &input), &closed) {
            (Inner::Refused(word), Closed::Refused(expected)) => assert_eq!(&word, expected),
            (Inner::Done(said), Closed::Says(nothing)) => assert_eq!(&said, nothing),
            (inner, _) => panic!("{verb} through a pack: {inner:?}"),
        }
        let owner = Holder::person(self.owner);
        match (self.call_for(&mina, owner, verb.clone(), &input), &closed) {
            (core_gate::CallAnswer::Done { output, .. }, Closed::Says(nothing)) => {
                assert_eq!(&output, nothing)
            }
            (answer, _) => drop(refused(answer)),
        }
        self.is_open(&mina, verb, &closed, &input, &[grant.0]);
        self.take_back(grant);
        let input = args(self);
        self.stays_closed(&mina, verb, &closed, &input);

        self.open_to_all(verb, true);
        self.is_open(&mina, verb, &closed, &input, &[ordinary.0]);
        let input = args(self);
        self.is_open(OWNER, verb, &closed, &input, &[self.owner_grant().0]);
        self.open_to_all(verb, false);
        let input = args(self);
        self.stays_closed(&mina, verb, &closed, &input);
    }

    fn stays_closed<T: Serialize>(&mut self, who: &Device, verb: &Name, closed: &Closed, args: &T) {
        let answer = self.call(who, verb.clone(), args);
        match closed {
            Closed::Refused(_) => self.assert_held_for_power(answer, verb),
            Closed::Says(nothing) => assert_eq!(&done(answer).0, nothing),
        }
    }

    fn is_open<'a, T: Serialize>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        verb: &Name,
        closed: &Closed,
        args: &T,
        under: &[Id],
    ) {
        let (said, receipt) = done(self.call(who, verb.clone(), args));
        assert_eq!(receipt.under, under, "{verb}");
        if let Closed::Says(nothing) = closed {
            assert_ne!(&said, nothing, "{verb}");
        }
    }

    /// Without its act power, calls enter missing-power Check-in (never ordinary Check-in);
    /// once granted, the call proceeds to ordinary Check-in.
    pub fn is_refused_before_it_waits<T: Serialize>(
        &mut self,
        verb: &Name,
        power: &Name,
        place: Place,
        calls: &[T],
    ) {
        let pia = self.let_in(&format!("Pia of {verb}"), std::slice::from_ref(power));
        let decl = &self.gate.tables.verbs.get(verb).unwrap().decl;
        let Access::Write { class, .. } = &decl.access else {
            panic!("{verb} is a read")
        };
        let about = Subject::Class(class.clone());
        self.mode(Whom::Person(pia.person), about, Mode::AlwaysAsk);
        for args in calls {
            let answer = self.call_at(&pia, verb.clone(), args, place);
            self.assert_held_for_power(answer, verb);
        }
        self.open_to(&pia, verb);
        let (h, _) = held(self.call_at(&pia, verb.clone(), &calls[0], place));
        let ask = self.ask_of(h);
        assert_eq!(ask.missing_power(), None, "{verb}: ordinary Check-in ask");
    }

    /// The Owner's rows by which nobody's adding or removing of people asks first.
    pub fn people_move_without_an_ask(&mut self) {
        for class in [MEMBER_ADD, MEMBER_REMOVE] {
            self.mode(Whom::Everyone, Subject::Class(class), Mode::NeverAsk);
        }
    }
}
