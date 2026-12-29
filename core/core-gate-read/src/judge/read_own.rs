//! Direct-self and own-program standing and write-time GA-2 recheck for core `people.read_own`.
//!
//! Only the exact core `people.read_own` entry (`Access::Read`, `power == powers::READ`) is
//! admitted under `Basis::Itself` with no Grant asked:
//! - A live direct [`ProvedActor::Person`] (human or agent) acting directly for themself at
//!   [`Origin::Host`] (any place, including the vault's place when no place is named).
//! - A live person (human or agent) calling `people.read_own` from their own caller program
//!   (`Origin::Nested { fills: None, in_fill: 0, carried: None, .. }` with sole holder
//!   `[Holder::person(p)]` and `for_whom` none or `Holder::person(p)`).
//!
//! Never admitted here:
//! - A carried session forward (`Origin::Nested { carried: Some(_), .. }`): stays on its ordinary
//!   Grant path unchanged.
//! - A machine key, a pack, a key speaking for nobody, an invitee, a put-out person, a call
//!   through a pack (`call_verb`), a port fill, or mismatched `for_whom`.

use super::{Judged, Power, ProvedActor, holders_of, proposal};
use crate::types::{Origin, ReadState};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, powers};
use core_grant::{Allowed, HolderPerson, Reach};
use core_pack::CORE;
use core_pack_api::{Access, VerbDecl};
use core_people::PersonKind;
use core_rows::scope::Place;

/// Core verb name for reading the caller's own proved person id.
pub(super) const READ_OWN: Name = Name::new("people.read_own");

/// Validated witness that one `people.read_own` call qualifies for `Basis::Itself` standing.
/// Constructible only through [`ReadOwnStanding::check`], making it impossible to admit any other
/// verb, carried session, pack, machine, invitee, or mismatched `for_whom`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ReadOwnStanding {
    holder: Holder,
    program: bool,
}

impl ReadOwnStanding {
    fn check(
        read: &ReadState,
        verb: &VerbDecl,
        actor: &ProvedActor,
        origin: Option<&Origin>,
        for_whom: Option<Holder>,
    ) -> Option<Self> {
        if !is_core_read_own(read, verb) {
            return None;
        }
        if let Some(holder) = proposal::direct_self_person(read, actor, for_whom) {
            return matches!(origin, None | Some(Origin::Host)).then_some(Self {
                holder,
                program: false,
            });
        }
        let Some(Origin::Nested {
            fills: None,
            in_fill: 0,
            carried: None,
            ..
        }) = origin
        else {
            return None;
        };
        let holder = program_self_person(read, actor, for_whom)?;
        Some(Self {
            holder,
            program: true,
        })
    }
}

/// Judges `Basis::Itself` power for a qualifying core `people.read_own` call. Returns `None` for
/// every other verb and for every caller that must stay on the ordinary Grant path (machines,
/// packs, carried sessions, mismatched `for_whom`).
pub(super) fn judge_call(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    origin: Option<&Origin>,
    for_whom: Option<Holder>,
    place: &Place,
) -> Option<Result<Power, Refusal>> {
    let standing = ReadOwnStanding::check(read, verb, actor, origin, for_whom)?;
    Some(
        super::own_grant_given_up(read, verb, standing.holder, place).map(|mut power| {
            power.read_own = Some(standing);
            power
        }),
    )
}

/// Write-time GA-2 recheck for a `people.read_own` call whose power stood on `Basis::Itself`.
pub(super) fn recheck_at_write(read: &ReadState, judged: &Judged) -> Option<Allowed> {
    let standing = judged.power.read_own?;
    if !is_core_read_own(read, &judged.verb) {
        return None;
    }
    let live_holder = if standing.program {
        program_self_person(read, &judged.actor, Some(judged.for_whom))?
    } else {
        proposal::direct_self_person(read, &judged.actor, Some(judged.for_whom))?
    };
    if live_holder != standing.holder {
        return None;
    }
    let expected_allowed = super::holder_itself_allowed(standing.holder);
    let power = &judged.power;
    let power_matches = judged.owner == CORE
        && power.on_the_way.is_none()
        && power.power == powers::READ
        && power.holders == [standing.holder]
        && power.asked == [standing.holder]
        && power.place == judged.input.place
        && power.reach == Reach::At(power.place)
        && power.allowed == expected_allowed;
    power_matches.then_some(expected_allowed)
}

fn is_core_read_own(read: &ReadState, verb: &VerbDecl) -> bool {
    if verb.name != READ_OWN || verb.power != powers::READ || !matches!(verb.access, Access::Read) {
        return false;
    }
    let in_verbs = read
        .verbs
        .get(&verb.name)
        .is_some_and(|row| row.owner == CORE && row.entry.decl == *verb);
    let in_tables = read
        .tables
        .verbs
        .declared(&verb.name)
        .is_some_and(|d| d.owner == CORE && d.what.decl == *verb);
    in_verbs && in_tables
}

fn program_self_person(
    read: &ReadState,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
) -> Option<Holder> {
    let ProvedActor::Carried { first, chain, .. } = actor else {
        return None;
    };
    if chain.as_slice() != [*first] {
        return None;
    }
    let person = first.as_person()?;
    let people = &read.folded.people;
    if !people.is_in(&person) {
        return None;
    }
    if !matches!(
        people.kind(&person),
        Some(PersonKind::Human | PersonKind::Agent)
    ) {
        return None;
    }
    let holder = Holder::person(person);
    if for_whom.is_some_and(|target| target != holder) {
        return None;
    }
    (holders_of(actor, for_whom) == [holder]).then_some(holder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folded::Folded;
    use crate::judge::{judge_again, judge_call as judge_full_call, judge_power_of_call_at};
    use crate::types::{CallId, CallReq, CarriedBy, Times};
    use crate::verbs::{VerbBody, VerbRow, VerbTable};
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
    use core_grant::fold::{FirstGrants, Give, act_kinds, payload};
    use core_grant::{Basis, GrantKind, GrantPart, KEY_ROLE_TABLE, default_role_table, fold_act};
    use core_machine::MachinePart;
    use core_pack::put_together;
    use core_pack_api::{ActInput, CarrySessionId, ContentHash, InputRead, Pin, Version};
    use core_people::{Challenge, PeoplePart, PersonId, Presented, proof::PURPOSE_CALLER_PROOF};
    use core_rows::replica::CopyState;
    use core_rows::scope::Moment;
    use core_rows::store::{Change, Stamp, View};
    use core_scope::ParentChain;
    use core_secret::{KeyHandle, Keystore};
    use core_store::Store;
    use core_vault::{ActBody, SignedAct};
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    const P: Purpose = Purpose::new("test.gate.judge.read_own");

    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    fn read_own_decl() -> VerbDecl {
        VerbDecl {
            power: powers::READ,
            ..VerbDecl::read(
                READ_OWN,
                Name::new("people.nothing"),
                Name::new("people.person"),
            )
        }
    }

    struct Bench {
        store: Store,
        tables: Arc<core_pack::Tables>,
        verbs: Arc<VerbTable>,
        ks: Keystore,
        ann: (PersonId, KeyHandle),
        bob: (PersonId, KeyHandle),
        people: PeoplePart,
        grants: GrantPart,
        history: BTreeSet<core_vault::ActId>,
        seq: u64,
    }

    impl Bench {
        fn new() -> Self {
            let mut d = core_pack::declaration_part();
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
            d.verbs.push(read_own_decl());

            let tables = put_together(&d, &[]).expect("core declaration puts together");
            let (store, mut write) = Store::open_in_memory();
            write.set_kinds(&tables.kinds).expect("kinds set");
            let stamp = Stamp {
                who: id("ann"),
                when: Moment(10),
                basis: id("receipt"),
                machine: id("machine"),
            };
            write
                .apply(Change::from_batch(
                    core_setting::first_commit(&tables.keys),
                    &stamp,
                ))
                .expect("first commit applies");
            let mut rows = BTreeMap::new();
            for decl in tables.verbs.iter() {
                rows.insert(
                    decl.name.clone(),
                    VerbRow {
                        entry: decl.what.clone(),
                        owner: decl.owner.clone(),
                        body: VerbBody::NotHere,
                    },
                );
            }

            let mut ks = Keystore::in_memory();
            let mut people = PeoplePart::default();
            let mut admit = |name: &str| {
                let person = PersonId::of(&[name.as_bytes()]);
                let handle = ks.generate();
                people.admit(person, PersonKind::Human);
                people.bind_key(person, ks.public(&handle).expect("key"));
                (person, handle)
            };
            let ann = admit("ann");
            let bob = admit("bob");

            let mut bench = Self {
                store,
                tables: Arc::new(tables),
                verbs: Arc::new(VerbTable::from_rows(rows)),
                ks,
                ann,
                bob,
                people,
                grants: GrantPart::default(),
                history: BTreeSet::new(),
                seq: 0,
            };
            bench.fold_ann(
                act_kinds::FIRST_GRANTS,
                payload(&FirstGrants {
                    first_person: ann.0,
                    defaults: vec![],
                    build_table: [7; 32],
                }),
            );
            bench
        }

        fn fold_ann(&mut self, kind: Name, payload: Vec<u8>) {
            self.seq += 1;
            let body = ActBody {
                vault: None,
                kind,
                payload,
                signer: self.ks.public(&self.ann.1).expect("ann key"),
                seq: self.seq,
                parents: vec![],
                at: Moment(50),
                actor: None,
            };
            let act = SignedAct::sign(body, &self.ks, &self.ann.1).expect("ann signs");
            let known = self.history.clone();
            fold_act(
                &mut self.grants,
                &act,
                &self.people,
                &default_role_table(),
                &ParentChain::default(),
                &known,
            )
            .expect("grant folds");
            self.history.insert(act.id());
        }

        fn give_bob_read(&mut self, place: Place) {
            let give = Give {
                holder: Holder::person(self.bob.0),
                role: None,
                powers: [powers::READ].into_iter().collect(),
                reach: Reach::At(place),
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            self.fold_ann(act_kinds::GIVE, payload(&give));
        }

        fn read_state(&self) -> ReadState {
            let snapshot = self.store.snapshot();
            let mut folded = Folded::empty();
            folded.people = self.people.clone().into();
            folded.grant = self.grants.clone().into();
            folded.machine = MachinePart::default().into();
            folded.setting = core_setting::SettingPart::from_rows(&snapshot).into();
            folded.refresh_role_table(&snapshot, &self.tables.keys);
            folded.store_seq = snapshot.seq();
            ReadState {
                snapshot,
                folded: std::sync::Arc::new(folded),
                tables: self.tables.clone(),
                verbs: self.verbs.clone(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("machine"),
                times: Times {
                    recording: Moment(100),
                    authority: Moment(100),
                },
            }
        }

        fn challenge() -> Challenge {
            Challenge {
                vault: None,
                machine: id("machine"),
                nonce: [5; 32],
                at: Moment(100),
            }
        }

        fn present_bob(&self) -> Presented {
            let key = self.ks.public(&self.bob.1).expect("bob key");
            let sig = self
                .ks
                .sign(
                    &self.bob.1,
                    PURPOSE_CALLER_PROOF,
                    &Self::challenge().message(),
                )
                .expect("bob signs");
            Presented::Key {
                key,
                signature: sig,
            }
        }
    }

    #[test]
    fn carried_session_forward_stays_on_grant_path() {
        let mut bench = Bench::new();
        let place = Place::whole_world(id("world"));
        let bob = Holder::person(bench.bob.0);
        let outer = CallId::of(&[b"outer-step"]);
        let origin = Origin::Nested {
            outer,
            chain: vec![bob],
            fills: None,
            in_fill: 0,
            audience: vec![],
            bound: vec![],
            read: vec![],
            carried: Some(CarriedBy {
                session: CarrySessionId(id("session")),
                bridge: Name::new("bridge"),
                pin: Pin {
                    name: Name::new("bridge"),
                    version: Version::new(1, 0, 0),
                    hash: ContentHash([1; 32]),
                },
                step: outer,
                work: id("work"),
            }),
            ordinal: 0,
        };
        let actor = ProvedActor::Carried {
            outer,
            first: bob,
            chain: vec![bob],
            owner_grade: false,
            sign_in_alone: false,
        };
        let input = InputRead {
            place,
            audience: vec![],
            money: None,
            args: vec![],
            recipients: vec![],
        };
        let verb = read_own_decl();

        let err = judge_power_of_call_at(&bench.read_state(), &verb, &actor, &origin, None, &input)
            .expect_err("carried forward without memory.read must stay refused");
        assert_eq!(err.word, core_grant::words::MISSING_POWER);

        bench.give_bob_read(place);
        let power =
            judge_power_of_call_at(&bench.read_state(), &verb, &actor, &origin, None, &input)
                .expect("carried forward with memory.read succeeds via Grant");
        assert!(power.read_own.is_none());
        assert!(
            matches!(
                power.allowed.under.as_slice(),
                [core_grant::Under {
                    basis: Basis::Grant(_),
                    ..
                }]
            ),
            "carried forward cites the standing Grant, not Basis::Itself"
        );
    }

    #[test]
    fn recheck_at_write_requires_live_standing_and_witness() {
        let mut bench = Bench::new();
        let place = Place::whole_world(id("world"));
        let bob = Holder::person(bench.bob.0);
        let direct_req = CallReq {
            call: CallId::of(&[b"direct-read-own"]),
            verb: READ_OWN,
            input: ActInput::default().encode(),
            presented: bench.present_bob(),
            for_whom: None,
            place,
        };
        let direct = judge_full_call(
            &bench.read_state(),
            &direct_req,
            &Origin::Host,
            &Bench::challenge(),
            None,
            None,
            &[],
        )
        .expect("direct people.read_own stands on the person");
        assert!(judge_again(&bench.read_state(), &direct).is_ok());

        let outer = CallId::of(&[b"program-outer"]);
        let program_origin = Origin::Nested {
            outer,
            chain: vec![bob],
            fills: None,
            in_fill: 0,
            audience: vec![],
            bound: vec![],
            read: vec![],
            carried: None,
            ordinal: 0,
        };
        let program_req = CallReq {
            call: CallId::of(&[b"program-read-own"]),
            verb: READ_OWN,
            input: ActInput::default().encode(),
            presented: Presented::OneMachine,
            for_whom: None,
            place,
        };
        let program = judge_full_call(
            &bench.read_state(),
            &program_req,
            &program_origin,
            &Bench::challenge(),
            None,
            None,
            &[],
        )
        .expect("own-program people.read_own stands on the person");
        assert!(judge_again(&bench.read_state(), &program).is_ok());

        // A forged Basis::Itself Power without the ReadOwnStanding witness is refused at write.
        let mut forged = program.clone();
        forged.power.read_own = None;
        let forged_err = judge_again(&bench.read_state(), &forged)
            .expect_err("missing ReadOwnStanding witness must fail at write");
        assert_eq!(forged_err.word, crate::words::POWER_ENDED);

        // Once the person is put out, both direct and program standing end at write.
        bench.people.put_out(&bench.bob.0);
        let after = bench.read_state();
        assert_eq!(
            judge_again(&after, &direct)
                .expect_err("put-out direct caller must fail")
                .word,
            crate::words::POWER_ENDED
        );
        assert_eq!(
            judge_again(&after, &program)
                .expect_err("put-out program caller must fail")
                .word,
            crate::words::POWER_ENDED
        );
    }
}
