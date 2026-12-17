//! Regression tests for removing the duplicate `with_way` helper.
//!
//! A fill is judged under the filler pack's own Grant and, before
//! it, the Grants of the holders on the way. The merged yes must
//! cite every Grant on the way first, then the filler's own, cite
//! a shared Grant once, and keep the strictest maximum on a line.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{GoBasis, classes};
use core_decls::grant::Holder;
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_gate_read::folded::Folded;
use core_gate_read::judge::{
    Audience, Judged, Money, Power, ProvedActor, Waits, judge_again, judge_fill_power, pack_holder,
};
use core_gate_read::types::{CallId, OnTheWay, ReadState, Times};
use core_gate_read::verbs::VerbTable;
use core_grant::fold::{FirstGrants, Give, TakeBack, act_kinds, payload};
use core_grant::{
    Basis, GrantId, GrantKind, GrantPart, KEY_ROLE_TABLE, Reach, Under, default_role_table,
    fold_act,
};
use core_machine::MachinePart;
use core_pack::{Tables, put_together};
use core_pack_api::{BodyForm, Declaration, EffectDecl, InputRead, Undo, VerbDecl, Version};
use core_people::{KeyClass, PeoplePart, PersonId, PersonKind, ProofKind, Proved, Strength};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Change, KindDecl, Shape, Stamp, View};
use core_scope::{ParentChain, Roster};
use core_secret::{KeyHandle, Keystore};
use core_store::Store;
use core_vault::{ActBody, ActId, SignedAct};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const P: Purpose = Purpose::new("test.gate.simplify_grant_merged_with");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

fn n(s: &'static str) -> Name {
    Name::new(s)
}

fn place() -> Place {
    Place::whole_world(id("a"))
}

fn at() -> Times {
    Times {
        recording: Moment(100),
        authority: Moment(100),
    }
}

fn fill_verb() -> VerbDecl {
    VerbDecl::write(
        n("notes.fill"),
        n("notes.text"),
        n("notes.done"),
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: n("notes.fill"),
        },
        &[n("notes.keep")],
    )
}

fn notes() -> Declaration {
    let mut d = Declaration::new(n("notes"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: n("notes.keep"),
        guarded: false,
    }];
    d.kinds = vec![KindDecl::new(
        n("notes.note"),
        n("notes.note"),
        Shape::Table,
    )];
    let call = VerbDecl::read(n("notes.call"), n("notes.text"), n("notes.done"));
    d.verbs = vec![fill_verb(), call];
    d
}

fn core_declaration() -> Declaration {
    let mut d = core_pack::declaration_part();
    d.kinds.extend(core_memory::kinds());
    d.kinds.extend(core_setting::kinds());
    d.keys.push(
        KeyDecl::new(
            KEY_ROLE_TABLE,
            default_role_table(),
            Value::Map(BTreeMap::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
    );
    d.keys.extend(core_checkin::setting_keys());
    d.keys.push(core_line::cap_key());
    d.keys.push(core_setting::undo_send_window_key());
    d
}

struct People {
    ks: Keystore,
    keys: BTreeMap<&'static str, (PersonId, KeyHandle)>,
    people: PeoplePart,
    grants: GrantPart,
    history: BTreeSet<ActId>,
    seq: u64,
}

impl People {
    fn new(names: &[&'static str]) -> People {
        let mut v = People {
            ks: Keystore::in_memory(),
            keys: BTreeMap::new(),
            people: PeoplePart::default(),
            grants: GrantPart::default(),
            history: BTreeSet::new(),
            seq: 0,
        };
        for name in names {
            let p = PersonId::of(&[name.as_bytes()]);
            let h = v.ks.generate();
            v.people.admit(p, PersonKind::Human);
            v.people.bind_key(p, v.ks.public(&h).expect("a test key"));
            v.keys.insert(name, (p, h));
        }
        let first = v.person(names[0]);
        let grants = FirstGrants {
            first_person: first,
            defaults: vec![],
            build_table: [7; 32],
        };
        v.fold(names[0], act_kinds::FIRST_GRANTS, payload(&grants))
            .expect("the first Grants fold");
        v
    }

    fn person(&self, name: &str) -> PersonId {
        self.keys[name].0
    }

    fn holder(&self, name: &str) -> Holder {
        Holder::person(self.person(name))
    }

    fn proved(&self, name: &str) -> ProvedActor {
        let (person, handle) = self.keys[name];
        let key = self.ks.public(&handle).expect("a test key");
        ProvedActor::Person(Proved {
            person,
            kind: ProofKind::Key {
                key,
                class: KeyClass::Device,
            },
            strength: Strength::Key,
            owner_grade: false,
        })
    }

    fn fold(&mut self, by: &str, kind: Name, payload: Vec<u8>) -> Result<ActId, Refusal> {
        self.seq += 1;
        let h = self.keys[by].1;
        let body = ActBody {
            vault: None,
            kind,
            payload,
            signer: self.ks.public(&h).expect("a test key"),
            seq: self.seq,
            parents: vec![],
            at: Moment(50),
            actor: None,
        };
        let act = SignedAct::sign(body, &self.ks, &h).expect("a test key signs");
        let known = self.history.clone();
        fold_act(
            &mut self.grants,
            &act,
            &self.people,
            &default_role_table(),
            &ParentChain::default(),
            &known,
        )?;
        self.history.insert(act.id());
        Ok(act.id())
    }

    fn give(&mut self, to: Holder, powers: &[Name], maxima: BTreeMap<Id, u64>) -> GrantId {
        let give = Give {
            holder: to,
            role: None,
            powers: powers.iter().cloned().collect(),
            reach: Reach::At(place()),
            kind: GrantKind::Ordinary,
            line_maxima: maxima,
            widens: None,
        };
        let act = self
            .fold("ann", act_kinds::GIVE, payload(&give))
            .expect("the Owner gives");
        GrantId::of(&[&act.0.to_stored()])
    }

    fn take_back(&mut self, grant: GrantId) {
        let back = TakeBack { grant };
        self.fold("ann", act_kinds::TAKE_BACK, payload(&back))
            .expect("the giver takes back");
    }
}

struct Vault {
    store: Store,
    tables: Arc<Tables>,
}

fn vault() -> Vault {
    let tables =
        put_together(&core_declaration(), &[notes()]).expect("the test build puts together");
    let (store, mut write) = Store::open_in_memory();
    write.set_kinds(&tables.kinds).expect("the kinds are set");
    let stamp = Stamp {
        who: id("ann"),
        when: Moment(10),
        basis: id("receipt"),
        machine: id("this machine"),
    };
    let first = core_setting::first_commit(&tables.keys);
    write
        .apply(Change::from_batch(first, &stamp))
        .expect("the test batch applies");
    let (_, batch) =
        core_pack::install(&store.snapshot(), &notes(), place()).expect("the pack is installed");
    write
        .apply(Change::from_batch(batch, &stamp))
        .expect("the test batch applies");
    Vault {
        store,
        tables: Arc::new(tables),
    }
}

struct Setup {
    vault: Vault,
    people: People,
    filler: Holder,
    filler_grant: GrantId,
    bob: Holder,
    bob_grant: GrantId,
    cy: Holder,
    cy_grant: GrantId,
    own_lower: Id,
    way_lower: Id,
    own_only: Id,
    way_only: Id,
}

impl Setup {
    fn read(&self) -> ReadState {
        let mut folded = Folded::empty();
        folded.people = self.people.people.clone();
        folded.grant = self.people.grants.clone();
        folded.machine = MachinePart::default();
        folded.store_seq = self.vault.store.snapshot().seq();
        ReadState {
            snapshot: self.vault.store.snapshot(),
            folded,
            tables: self.vault.tables.clone(),
            verbs: Arc::new(VerbTable::default()),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("this machine"),
            times: at(),
        }
    }

    fn under(&self, holder: Holder, grant: GrantId) -> Under {
        Under {
            holder,
            basis: Basis::Grant(grant),
        }
    }

    fn expected_maxima(&self) -> BTreeMap<Id, u64> {
        BTreeMap::from([
            (self.own_lower, 5),
            (self.way_lower, 4),
            (self.own_only, 7),
            (self.way_only, 6),
        ])
    }

    fn actor(&self) -> ProvedActor {
        self.people.proved("bob")
    }

    fn way(&self, asked: Vec<Holder>) -> OnTheWay {
        OnTheWay {
            asked,
            power: n("notes.call"),
            reach: Reach::At(place()),
        }
    }

    fn fill(&self, asked: Vec<Holder>) -> Power {
        let read = self.read();
        judge_fill_power(
            &read,
            &fill_verb(),
            self.filler,
            &self.way(asked),
            &self.actor(),
            None,
            &place(),
        )
        .expect("the fill is admitted")
    }

    fn judged(&self, power: Power) -> Judged {
        Judged {
            call: CallId::of(&[b"simplify fill"]),
            verb: fill_verb(),
            owner: n("notes"),
            actor: self.actor(),
            for_whom: self.bob,
            input: InputRead {
                place: place(),
                audience: vec![],
                money: None,
                args: vec![],
                recipients: vec![],
            },
            power,
            settings: BTreeMap::new(),
            readers: vec![],
            audience: Audience {
                destination: Roster {
                    of: id("destination"),
                    members: vec![],
                },
                contacts: vec![],
                readers: vec![],
                route: None,
            },
            wait: Waits::Go(GoBasis::NeverAsk {
                bypassed_by: vec![],
            }),
            money: Money::None,
            times: at(),
            seq: self.vault.store.snapshot().seq(),
        }
    }
}

fn setup() -> Setup {
    let own_lower = id("line own lower");
    let way_lower = id("line way lower");
    let own_only = id("line own only");
    let way_only = id("line way only");
    let mut people = People::new(&["ann", "bob", "cy"]);
    let filler = pack_holder(&n("notes"));
    let bob = people.holder("bob");
    let cy = people.holder("cy");
    let filler_grant = people.give(
        filler,
        &[n("notes.fill"), n("notes.call")],
        BTreeMap::from([(own_lower, 5), (way_lower, 9), (own_only, 7)]),
    );
    let bob_grant = people.give(
        bob,
        &[n("notes.call")],
        BTreeMap::from([(own_lower, 9), (way_lower, 4)]),
    );
    let cy_grant = people.give(cy, &[n("notes.call")], BTreeMap::from([(way_only, 6)]));
    Setup {
        vault: vault(),
        people,
        filler,
        filler_grant,
        bob,
        bob_grant,
        cy,
        cy_grant,
        own_lower,
        way_lower,
        own_only,
        way_only,
    }
}

fn assert_no_duplicates(under: &[Under]) {
    for (i, one) in under.iter().enumerate() {
        assert!(
            !under[i + 1..].contains(one),
            "duplicate entry in {under:?}"
        );
    }
}

#[test]
fn fill_admission_cites_way_first_and_keeps_strictest_maxima() {
    let s = setup();
    let power = s.fill(vec![s.bob, s.cy]);
    assert_eq!(
        power.allowed.under,
        vec![
            s.under(s.bob, s.bob_grant),
            s.under(s.cy, s.cy_grant),
            s.under(s.filler, s.filler_grant),
        ],
        "way Grants before the filler's own Grant",
    );
    assert_no_duplicates(&power.allowed.under);
    assert_eq!(power.allowed.line_maxima, s.expected_maxima());
    let own = BTreeMap::from([(s.own_lower, 5), (s.way_lower, 9), (s.own_only, 7)]);
    let way = BTreeMap::from([(s.own_lower, 9), (s.way_lower, 4), (s.way_only, 6)]);
    for (line, most) in own.iter().chain(&way) {
        let kept = power.allowed.line_maxima[line];
        assert!(kept <= *most, "no maximum rises on {line:?}");
    }

    // The shared case: the filler is also a holder on the way.
    // Its one Grant is cited once, at its place on the way.
    let shared = s.fill(vec![s.bob, s.filler, s.cy]);
    assert_eq!(
        shared.allowed.under,
        vec![
            s.under(s.bob, s.bob_grant),
            s.under(s.filler, s.filler_grant),
            s.under(s.cy, s.cy_grant),
        ],
        "a shared Grant is cited once at its way position",
    );
    assert_no_duplicates(&shared.allowed.under);
    assert_eq!(shared.allowed.line_maxima, s.expected_maxima());
}

#[test]
fn write_time_recheck_keeps_way_first_and_strictest_maxima() {
    let s = setup();
    let power = s.fill(vec![s.bob, s.cy]);
    let expected = power.allowed.clone();
    let judged = s.judged(power);
    let allowed = judge_again(&s.read(), &judged).expect("the power is still live at the write");
    assert_eq!(allowed, expected);
    assert_eq!(
        allowed.under,
        vec![
            s.under(s.bob, s.bob_grant),
            s.under(s.cy, s.cy_grant),
            s.under(s.filler, s.filler_grant),
        ],
    );
    assert_no_duplicates(&allowed.under);
    assert_eq!(allowed.line_maxima, s.expected_maxima());
}

#[test]
fn loss_of_standing_on_the_way_refuses_at_the_write() {
    let mut s = setup();
    let power = s.fill(vec![s.bob, s.cy]);
    let judged = s.judged(power);
    s.people.take_back(s.bob_grant);
    let refused = judge_again(&s.read(), &judged).expect_err("a holder on the way lost its Grant");
    assert_eq!(refused.word, core_gate_read::words::POWER_ENDED);
}
