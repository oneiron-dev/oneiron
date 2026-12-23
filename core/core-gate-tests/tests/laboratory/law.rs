//! The law of one verb the Owner opens by its own key, for the verbs a base host cannot bring to a valid call (the
//! rest stand in proofs-host's `openings_of_the_core`).

use super::{Device, Inner, Lab, OWNER, PROBE, RELAY, done, grant_of, held, opening_of, refused};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_checkin::classes::{MEMBER_ADD, MEMBER_REMOVE};
use core_checkin::{Mode, Subject, Whom};
use core_decls::grant::{Holder, owner_open_setting_basis, pack_holder, powers, roles};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::words::OPENING_REQUIRED;
use core_pack_api::Access;
use core_rows::scope::Place;
use serde::Serialize;

/// What a call comes to while the Owner's branch is closed to its caller.
#[derive(Clone)]
pub enum Closed {
    /// Refused with `gate.opening_required`, and with this word through a pack.
    Refused(Name),
    /// Done, and answers this.
    Says(Vec<u8>),
}

impl Lab {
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
        let _ = self.call(&nori, GIVE, &grant_of(mina.holder(), &[opening.clone()]));
        self.stays_closed(&mina, verb, &closed, &input);

        let grant = self.open_to(&mina, verb);
        match (self.through_a_pack(&mina, verb.clone(), &input), &closed) {
            (Inner::Refused(_), Closed::Refused(_)) => {}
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
            Closed::Refused(_) => {
                let (h, _) = held(answer);
                let (row, _) = core_gate::call::read_held(&self.rows(), &h).unwrap();
                let (ask, _) = core_checkin::read_ask(&self.rows(), row.ask).unwrap();
                assert_eq!(ask.missing_power(), Some(&opening_of(verb).1), "{verb}");
                self.deny_ask(row.ask);
                self.clock += 86_400_001;
            }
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
        let access = self
            .gate
            .tables
            .verbs
            .get(verb)
            .unwrap()
            .decl
            .access
            .clone();
        let Access::Write { class, .. } = access else {
            panic!("{verb} is a read")
        };
        let about = Subject::Class(class);
        self.mode(Whom::Person(pia.person), about, Mode::AlwaysAsk);
        let power_name = opening_of(verb).1;
        for args in calls {
            let (h, _) = held(self.call_at(&pia, verb.clone(), args, place));
            let (row, _) = core_gate::call::read_held(&self.rows(), &h).unwrap();
            let (ask, _) = core_checkin::read_ask(&self.rows(), row.ask).unwrap();
            assert_eq!(ask.missing_power(), Some(&power_name), "{verb}");
            self.deny_ask(row.ask);
            self.clock += 86_400_001;
        }
        self.open_to(&pia, verb);
        let (h, _) = held(self.call_at(&pia, verb.clone(), &calls[0], place));
        let (row, _) = core_gate::call::read_held(&self.rows(), &h).unwrap();
        let (ask, _) = core_checkin::read_ask(&self.rows(), row.ask).unwrap();
        assert_eq!(ask.missing_power(), None, "{verb}: ordinary Check-in ask");
    }

    /// The Owner's rows by which nobody's adding or removing of people asks first.
    pub fn people_move_without_an_ask(&mut self) {
        for class in [MEMBER_ADD, MEMBER_REMOVE] {
            self.mode(Whom::Everyone, Subject::Class(class), Mode::NeverAsk);
        }
    }
}
