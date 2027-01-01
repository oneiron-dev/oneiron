use super::*;
use crate::judge::setting_proposal::setting_context;
use crate::setting_authority::SettingAuthority;
use core_decls::grant::EndChoice;
use core_decls::setting::{
    CompareRule, KeyDecl, PlaceKind, SetBy, SlotRevision,
    SlotStanding::{Pending, Settled},
    Value,
};
use core_grant::{Change as Edit, ChangeSet, Limit, LimitKind};
use core_rows::scope::Axis;
use core_setting::{
    ACT_BATCH, ACT_MOVE_MARK, ACT_SET, CircleRecord, MarkMove, RowValue, SettingActPayload,
    SettingPlace, SlotId, SlotWrite, ValueRow,
};

#[derive(Clone, Copy)]
pub(crate) struct Participant {
    pub(crate) person: PersonId,
    key: KeyHandle,
}

pub(crate) struct Settings {
    pub(crate) m: TestMachine,
    a: StartA,
    changes: u64,
}

pub(crate) fn project(id: Id) -> Place {
    Place {
        project: Axis::One(id),
        ..vault_place()
    }
}

pub(crate) fn removing(power: Name) -> LimitKind {
    LimitKind::Restrict {
        removes: [power].into(),
    }
}

pub(crate) fn text_key(key: Name, places: &[PlaceKind]) -> KeyDecl {
    let default = Value::Text("default".into());
    KeyDecl::new(key, default.clone(), default, CompareRule::NotComparable).at(places)
}

pub(super) fn probed(keys: impl IntoIterator<Item = KeyDecl>) -> (TestMachine, StartA) {
    let core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    let mut probe = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
    probe.keys.extend(keys);
    rooted(&Arc::new(put_together(&core, &[probe]).unwrap()))
}

impl Settings {
    pub(crate) fn new(keys: impl IntoIterator<Item = KeyDecl>) -> Self {
        let (m, a) = probed(keys);
        Self { m, a, changes: 0 }
    }

    pub(crate) fn member(&mut self, name: &str) -> Participant {
        let (person, key) = self
            .a
            .member(&mut self.m, name.as_bytes(), PersonKind::Human);
        Participant { person, key }
    }

    pub(crate) fn second_owner(&mut self) -> Participant {
        let person = PersonId::of(&[b"second owner"]);
        self.a.admit(&mut self.m, person, PersonKind::Human);
        let (key, _, _) = made_an_owner_with_an_owner_key(&mut self.a, &mut self.m, person);
        Participant { person, key }
    }

    pub(crate) fn grant(
        &mut self,
        who: Participant,
        reach: Reach,
        powers: impl IntoIterator<Item = Name>,
    ) {
        let give = Give::new(
            Holder::person(who.person),
            None,
            powers.into_iter().collect(),
            reach,
            GrantKind::Ordinary,
        );
        self.a.give(&mut self.m, &give);
    }

    fn change(&mut self, change: Edit) -> Id {
        self.changes += 1;
        let edit = ChangeSet {
            authored_under: Some(first_owner_grant(&self.a)),
            change_set_id: id(&format!("limit-{}", self.changes)),
            change,
        };
        self.a.submit(&mut self.m, edit.kind(), bytes(&edit)).id().0
    }

    pub(crate) fn block(&mut self, who: Participant, reach: Reach, kind: LimitKind) -> Id {
        self.change(Edit::Block(Limit {
            subject: Holder::person(who.person),
            reach,
            kind,
            expires: None,
        }))
    }

    pub(crate) fn release(&mut self, limit: Id) {
        self.change(Edit::ReleaseLimit(limit));
    }

    pub(crate) fn circle(&mut self, place: Place, when: u64) -> SettingPlace {
        let made = make_room(first_person(), place, when, None);
        let (kind, payload) = made.as_act();
        self.a.submit(&mut self.m, kind, payload);
        CircleRecord::of(self.a.vault.0, &made.roster, None).place()
    }

    pub(crate) fn sign(&mut self, who: Participant, kind: Name, payload: Vec<u8>) -> SignedAct {
        self.a
            .s
            .next(&self.m, &who.key, self.a.vault, kind, payload)
    }

    fn revision(&self, key: &Name, place: SettingPlace) -> SlotRevision {
        let slot = SlotId {
            key: key.clone(),
            place,
        };
        self.m
            .folded
            .setting
            .slot_revision(&slot, &self.m.tables.keys)
            .unwrap()
    }

    fn authority(
        &self,
        who: Participant,
        act: &SignedAct,
        writes: &[SlotWrite],
        area: Option<Place>,
    ) -> (bool, bool) {
        let folded = &self.m.folded;
        let ancestors = ancestors_of_act(&folded.values.ancestry, act);
        let at = act_at(folded, act.id(), act);
        let snap = self.m.view();
        let auth = SettingAuthority::for_act(folded, &snap, act, &at);
        let holder = Holder::person(who.person);
        let suppressed = writes.iter().any(|write| {
            auth.slot_write_suppressed(
                holder,
                &act.body.kind,
                &write.key,
                &write.place,
                area,
                false,
            )
        });
        let live = auth.writes_grant_live(
            holder,
            &act.body.kind,
            writes.iter().map(|w| (&w.key, &w.place)),
            |key| {
                folded
                    .setting
                    .mark_among(key, &ancestors)
                    .or_else(|| self.m.tables.keys.get(key).map(|d| d.set_by))
            },
            area,
            false,
        );
        (suppressed, live)
    }

    fn replay(&self) {
        let replayed = refold(&self.m.read(), 0).unwrap();
        assert_eq!(*replayed.next.setting, *self.m.folded.setting);
    }
}

#[test]
fn setting_project_grant_reach_and_multi_write_rules() {
    let normal = Name::new("probe.choice");
    let guard = Name::new("probe.guard");
    let mut s = Settings::new([
        text_key(
            normal.clone(),
            &[
                PlaceKind::Vault,
                PlaceKind::Project,
                PlaceKind::Person,
                PlaceKind::Machine,
            ],
        ),
        KeyDecl::new(
            guard.clone(),
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
    ]);
    let a = id("project-a");
    let b = id("project-b");
    let reach = Reach::At(project(a));
    let bob = s.member("bob");
    let (person, key) = s.a.member(&mut s.m, b"carol", PersonKind::Agent);
    let carol = Participant { person, key };
    let dave = s.member("dave");
    s.grant(bob, reach, [ACT_SET]);
    let proposal = Give::new(
        Holder::person(person),
        None,
        [ACT_SET].into(),
        reach,
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );
    s.a.give(&mut s.m, &proposal);
    s.grant(
        dave,
        Reach::At(Place {
            facet: Axis::One(id("facet")),
            ..project(a)
        }),
        [ACT_SET],
    );

    let check = |s: &Settings, who: Participant, kind, writes| {
        let payload = SettingActPayload { writes };
        let body = ActBody {
            vault: Some(s.a.vault),
            kind,
            payload: payload.encode(),
            signer: s.a.s.ks.public(&who.key).unwrap(),
            seq: 1,
            parents: log::heads(&s.m.view()),
            at: Moment(20),
            actor: None,
        };
        let act = SignedAct::sign(body, &s.a.s.ks, &who.key).unwrap();
        s.authority(who, &act, &payload.writes, None).1
    };
    use SettingPlace::*;
    let write =
        |place| SlotWrite::set(normal.clone(), place, &Value::Text("choice".into()), vec![]);
    let allowed = write(Project(a));
    let clear = SlotWrite::clear(normal.clone(), Project(a), vec![]);
    assert!(check(&s, bob, ACT_SET, vec![allowed.clone()]));
    assert!(check(&s, bob, ACT_SET, vec![clear]));
    for who in [carol, dave] {
        assert!(!check(&s, who, ACT_SET, vec![allowed.clone()]));
    }
    assert!(!check(&s, bob, ACT_SET, vec![]));
    let risky = SlotWrite::set(guard, Project(a), &Value::Bool(false), vec![]);
    for denied in [
        write(Project(b)),
        write(Vault),
        write(Person(bob.person.0)),
        write(Machine(id("m"))),
        write(Item(id("item"))),
        write(Row(id("row"))),
        write(PersonAtRow {
            person: bob.person.0,
            row: id("row"),
        }),
        risky,
    ] {
        assert!(
            !check(&s, bob, ACT_SET, vec![denied.clone()]),
            "{:?}",
            denied.place
        );
        assert!(!check(&s, bob, ACT_SET, vec![allowed.clone(), denied]));
    }
    let writes = vec![allowed.clone(), write(Project(b))];
    assert!(!check(&s, bob, ACT_BATCH, writes.clone()));
    let batch = s.sign(bob, ACT_BATCH, SettingActPayload { writes }.encode());
    assert_eq!(s.m.take(&batch), FoldOutcome::Counted);
    for slot in [Project(a), Project(b)] {
        let rev = s.revision(&normal, slot);
        assert_eq!((rev.standing, rev.value), (Pending, None));
    }
    let moved = MarkMove {
        key: normal,
        to: SetBy::Risky,
    };
    s.a.submit(&mut s.m, ACT_MOVE_MARK, moved.encode());
    assert!(!check(&s, bob, ACT_SET, vec![allowed]));
}

fn ceiling(key: Name, places: &[PlaceKind]) -> KeyDecl {
    KeyDecl::new(
        key,
        Value::Int(100),
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )
    .at(places)
}

#[test]
fn p07_circle_edit_with_project_scoped_setting_grant_counts_in_fold() {
    let places = [PlaceKind::Vault, PlaceKind::Circle];
    let normal = Name::new("probe.circle");
    let risky = Name::new("probe.risky");
    let mut s = Settings::new([
        ceiling(normal.clone(), &places),
        ceiling(risky.clone(), &places).risky(),
    ]);
    let x = project(id("x"));
    let y = project(id("y"));
    let first = s.circle(x, 50);
    let second = s.circle(x, 51);
    let owner = Participant {
        person: first_person(),
        key: s.a.owner,
    };
    let bob = s.member("bob");
    let carol = s.member("carol");
    s.grant(bob, Reach::At(x), [ACT_SET]);
    s.grant(carol, Reach::At(y), [ACT_SET]);

    let edit = |s: &mut Settings, who: Participant, area, key: &Name, slot, value, parents| {
        let cx = setting_context(&s.m.folded, area, Some(who.person.0));
        let write = SlotWrite::set(key.clone(), slot, &Value::Int(value), parents);
        let payload = SettingActPayload {
            writes: vec![write],
        }
        .encode_at(&cx);
        s.sign(who, ACT_SET, payload)
    };
    let row = |s: &Settings,
               key: &Name,
               place,
               expected: Option<(i64, core_decls::setting::SlotStanding)>| {
        let actual =
            s.m.view()
                .get(&core_setting::value_row_key(key, &place))
                .map(|r| r.read::<ValueRow>().unwrap());
        assert_eq!(
            actual,
            expected.map(|(value, standing)| ValueRow {
                key: key.clone(),
                place,
                value: RowValue::Set(Value::Int(value)),
                standing
            })
        );
    };

    let initial = edit(&mut s, bob, x, &normal, first, 42, vec![]);
    assert_eq!(s.m.take(&initial), FoldOutcome::Counted);
    row(&s, &normal, first, Some((42, Settled)));
    let pending = edit(&mut s, carol, x, &normal, first, 7, vec![initial.id().0]);
    assert_eq!(s.m.take(&pending), FoldOutcome::Counted);
    row(&s, &normal, first, Some((42, Pending)));
    let empty = edit(&mut s, carol, x, &normal, second, 7, vec![]);
    assert_eq!(s.m.take(&empty), FoldOutcome::Counted);
    row(&s, &normal, second, None);
    let forged = edit(&mut s, carol, y, &normal, second, 7, vec![]);
    assert_eq!(s.m.take(&forged), FoldOutcome::Refused);
    assert_eq!(
        log::verdict(&s.m.view(), &forged.id()),
        Some(Verdict::CountsForNothing(
            core_setting::words::PLACE_NOT_ADMITTED
        ))
    );

    let empty = edit(&mut s, bob, x, &risky, first, 3, vec![]);
    assert_eq!(s.m.take(&empty), FoldOutcome::Counted);
    row(&s, &risky, first, None);
    let guarded = edit(&mut s, owner, x, &risky, second, 20, vec![]);
    assert_eq!(s.m.take(&guarded), FoldOutcome::Counted);
    row(&s, &risky, second, Some((20, Settled)));
    let pending = edit(&mut s, bob, x, &risky, second, 3, vec![guarded.id().0]);
    assert_eq!(s.m.take(&pending), FoldOutcome::Counted);
    row(&s, &risky, second, Some((20, Pending)));
    s.replay();
}

#[test]
fn p08_act_batch_honors_project_per_key_and_batch_restrict_limits() {
    let a = Name::new("probe.batch_a");
    let b = Name::new("probe.batch_b");
    let places = [PlaceKind::Vault, PlaceKind::Project];
    let mut s = Settings::new([text_key(a.clone(), &places), text_key(b.clone(), &places)]);
    let owner = s.second_owner();
    let bob = s.member("bob");
    let carol = s.member("carol");
    let carols = id("carol-project");
    s.grant(bob, Reach::Vault, [ACT_SET]);
    s.grant(carol, Reach::At(project(carols)), [ACT_SET]);

    let batch = |s: &mut Settings, who, project, changes: &[(&Name, &str, Option<&str>)], live| {
        let slot = SettingPlace::Project(project);
        let writes = changes
            .iter()
            .map(|&(key, text, _)| {
                SlotWrite::set(
                    key.clone(),
                    slot,
                    &Value::Text(text.into()),
                    s.revision(key, slot).heads,
                )
            })
            .collect();
        let payload = SettingActPayload { writes };
        let act = s.sign(who, ACT_BATCH, payload.encode());
        assert_eq!(
            s.authority(who, &act, &payload.writes, None).1,
            live,
            "{changes:?}"
        );
        assert_eq!(s.m.take(&act), FoldOutcome::Counted);
        for &(key, _, expected) in changes {
            let rev = s.revision(key, slot);
            assert_eq!(
                rev.value,
                expected.map(|v| Value::Text(v.into())),
                "{changes:?}"
            );
            assert_eq!(rev.standing, if live { Settled } else { Pending });
        }
    };
    let success = |key, text| [(key, text, Some(text))];
    batch(&mut s, carol, carols, &[(&a, "project-only", None)], false);
    for (label, who) in [("owner", owner), ("grant", bob)] {
        let x = id(&format!("{label}-x"));
        let y = id(&format!("{label}-y"));
        let limit = s.block(who, Reach::At(project(x)), LimitKind::Deny);
        batch(&mut s, who, x, &[(&a, "blocked-project", None)], false);
        batch(&mut s, who, y, &success(&a, "outside"), true);
        s.release(limit);
        batch(&mut s, who, x, &success(&a, "released"), true);

        let limit = s.block(
            who,
            Reach::Vault,
            removing(core_grant::judge::setting_key_power(&a).unwrap()),
        );
        batch(
            &mut s,
            who,
            x,
            &[
                (&a, "blocked-key", Some("released")),
                (&b, "collateral", None),
            ],
            false,
        );
        batch(&mut s, who, y, &success(&b, "unaffected"), true);
        s.release(limit);
        batch(&mut s, who, x, &success(&a, "released-key"), true);

        let limit = s.block(who, Reach::Vault, removing(ACT_BATCH));
        batch(&mut s, who, x, &[(&b, "blocked-batch", None)], false);
        s.release(limit);
        batch(&mut s, who, x, &success(&b, "released-batch"), true);
    }
    s.replay();
}

#[test]
fn p08_project_and_circle_limits_block_risky_setting_writes_in_fold() {
    let key = Name::new("probe.risky_scoped");
    let mut s = Settings::new([ceiling(
        key.clone(),
        &[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle],
    )
    .risky()]);
    let owner = s.second_owner();
    s.grant(
        owner,
        Reach::Vault,
        [ACT_SET, core_grant::judge::setting_key_power(&key).unwrap()],
    );
    let a = id("project-a");
    let c = Place {
        facet: Axis::One(id("facet")),
        ..project(id("project-c"))
    };
    let circle = s.circle(c, 50);
    let check = |s: &mut Settings, place, area, value, live: bool| {
        let value = Value::Int(value);
        let write = SlotWrite::set(key.clone(), place, &value, s.revision(&key, place).heads);
        let payload = SettingActPayload {
            writes: vec![write],
        };
        let bytes = match area {
            None => payload.encode(),
            Some(area) => {
                payload.encode_at(&setting_context(&s.m.folded, area, Some(owner.person.0)))
            }
        };
        let act = s.sign(owner, ACT_SET, bytes);
        assert_eq!(
            s.authority(owner, &act, &payload.writes, area),
            (!live, live)
        );
        assert_eq!(s.m.take(&act), FoldOutcome::Counted);
        let rev = s.revision(&key, place);
        assert_eq!(rev.value, live.then_some(value));
        assert_eq!(rev.standing, if live { Settled } else { Pending });
    };
    s.block(owner, Reach::At(project(a)), LimitKind::Deny);
    check(&mut s, SettingPlace::Project(a), None, 15, false);
    check(&mut s, SettingPlace::Vault, None, 25, true);
    check(
        &mut s,
        SettingPlace::Project(id("project-b")),
        None,
        35,
        true,
    );
    let limit = s.block(owner, Reach::At(c), LimitKind::Deny);
    check(&mut s, circle, Some(c), 12, false);
    s.release(limit);
    check(&mut s, circle, Some(c), 18, true);
    s.replay();
}
