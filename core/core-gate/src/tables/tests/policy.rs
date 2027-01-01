//! Store-backed policy, membership and stream changes at an explicit pair of clocks.
use super::*;
use core_decls::grant::{GrantKind, Holder, Reach, powers};
use core_decls::setting::{SetBy, ValueBound};
use core_gate_read::{
    folded::Folded,
    types::{ReadState, Times},
};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_rows::{
    replica::CopyState,
    scope::{Axis, ScopeValue, Sight, Window},
};
use core_scope::{
    audience::{ProjectedAudience, Shown},
    disclosure::{Clamp, PresentReader, ReaderClass, Tier},
    log::History,
    roles::RoomRoles,
    room::RoomRoster,
};
use core_setting::{Caller, MayChange, OwnerGrant, SettingPlace};

pub(super) fn id(label: &str) -> Id {
    Id::of(P, &[label.as_bytes()])
}

pub(super) fn text(s: &str) -> Value {
    Value::Text(s.into())
}

pub(super) struct Policy {
    pub store: Store,
    pub tables: Tables,
    writer: WriteHandle,
    people: PeoplePart,
}

impl Policy {
    pub fn new() -> Self {
        let core = core_decl().unwrap();
        core_pack::validate(&core).unwrap();
        let (store, mut writer) = Store::open_in_memory();
        let tables = build_tables(&core, &[], &store.snapshot()).unwrap();
        writer.set_kinds(kinds_for_store(&tables)).unwrap();
        apply(&mut writer, core_setting::first_commit(&tables.keys));
        Self {
            store,
            writer,
            tables,
            people: PeoplePart::default(),
        }
    }

    pub fn put(&mut self, row: Draft) {
        apply(&mut self.writer, Batch::new().put(row));
    }

    pub fn set(&mut self, key: Name, slot: SettingPlace, value: Value) -> Result<(), Refusal> {
        let change =
            core_setting::set(&self.store.snapshot(), &self.tables.keys, &key, slot, value)?;
        apply(&mut self.writer, change);
        Ok(())
    }

    pub fn profile(&self) -> core_scope::disclosure::DisclosureProfile {
        disclosure_profile_in_force(&self.store.snapshot(), &self.tables.keys)
    }

    pub fn readers(&mut self, owner: Id, humans: &[Id], agents: &[Id]) {
        for who in [owner].iter().chain(humans) {
            self.people.admit(PersonId(*who), PersonKind::Human);
        }
        for who in agents {
            self.people.admit(PersonId(*who), PersonKind::Agent);
        }
        let (_, initial) = core_grant::rows::first_commit(
            PersonId(owner),
            Vec::new(),
            [0; 32],
            &place(),
            id("first"),
            &self.people,
        )
        .unwrap();
        apply(&mut self.writer, initial);
    }

    pub fn give_read(&mut self, owner: Id, who: Id, at: Place) -> core_grant::GrantId {
        let grant_id = core_grant::GrantId(Id::of(P, &[b"grant", who.as_bytes()]));
        let grant = core_grant::Grant::new(
            grant_id,
            Holder::person(PersonId(who)),
            None,
            [powers::READ].into(),
            Reach::At(at),
            core_grant::Giver::Person(PersonId(owner)),
            None,
            GrantKind::Ordinary,
        );
        let row = core_grant::rows::GrantRow::Vault {
            grant,
            state: core_grant::GrantState::Standing,
        };
        self.put(Draft::of(
            RowKey::by_id(core_grant::rows::TABLE_GRANT, grant_id.0),
            core_grant::rows::KIND_GRANT,
            place(),
            &row,
        ));
        grant_id
    }

    pub fn room(&mut self, room: Id, at: Place, founder: Id, others: &[Id]) {
        let actor = core_scope::Actor {
            who: founder,
            kind: core_scope::ActorKind::Human,
        };
        let mut roster = RoomRoster::make(room, at, RoomRoles::shipped(), &actor, Moment(1))
            .unwrap()
            .roster;
        for (i, &who) in others.iter().enumerate() {
            roster = roster
                .add(&actor, who, History::Full, None, Moment(2 + i as u64))
                .unwrap()
                .roster;
        }
        self.put(Draft::new(
            RowKey::by_id(core_scope::TABLE_ROOM, room),
            core_scope::KIND_ROOM_ROSTER,
            at,
            roster.to_bytes(),
        ));
    }

    pub fn read(&self, recording: u64, authority: u64) -> ReadState {
        let snapshot = self.store.snapshot();
        let (grant, _) = core_grant::rows::part_from_rows(&snapshot);
        let mut folded = Folded::empty();
        folded.people = self.people.clone().into();
        folded.grant = grant.into();
        folded.refresh_role_table(&snapshot, &self.tables.keys);
        folded.store_seq = snapshot.seq();
        ReadState {
            snapshot,
            folded: folded.into(),
            tables: self.tables.clone().into(),
            verbs: Default::default(),
            copy: CopyState {
                storage: id("copy"),
                joined: true,
            },
            machine: id("machine"),
            times: Times {
                recording: Moment(recording),
                authority: Moment(authority),
            },
        }
    }

    /// Check the same evidence for the two risky policy families. Only scope grants carry bounds.
    pub fn check(
        &self,
        key: &Name,
        seed: Value,
        request: &Value,
        bounds: Option<(ValueBound, ValueBound)>,
        bad: Value,
    ) -> Name {
        use PolicySettingOverrideVerdict::{Allowed, InvalidValue, Unauthorized};
        let keys = &self.tables.keys;
        let decl = keys.get(key).unwrap();
        assert!(key.is_under(&n(if bounds.is_some() { "scope" } else { "gate" })));
        assert_eq!(decl.set_by, SetBy::Risky, "{key}");
        assert_eq!(decl.default, seed, "{key}");
        let live = core_setting::value_in_force(
            &self.store.snapshot(),
            keys,
            key,
            &core_setting::ReadAt::vault(),
        )
        .unwrap();
        assert_eq!(live.value, seed, "{key}");
        let judge = |value: &Value, caller: &Caller<'_>, bound: Option<&ValueBound>, revision| {
            if bounds.is_some() {
                judge_p10_policy_override(keys, key, value, SetBy::Risky, caller, bound, revision)
            } else {
                judge_group_policy_override(keys, key, value, SetBy::Risky, caller, revision)
            }
        };
        let owner = Caller {
            is_owner: true,
            owner_grants: &[],
        };
        let wrong = [OwnerGrant {
            grant: id("unrelated"),
            keys: vec![keys::KEEP_WHAT_WAS_SENT],
        }];
        let grant = id(key.as_str());
        let matching = [OwnerGrant {
            grant,
            keys: vec![key.clone()],
        }];
        let grantee = Caller {
            is_owner: false,
            owner_grants: &matching,
        };
        let denied = |caller: &Caller<'_>, bound: Option<&ValueBound>, word| {
            let verdict = judge(request, caller, bound, 1);
            assert!(!verdict.is_authorized(), "{key}");
            assert_eq!(verdict.effective_value(), &seed, "{key}");
            assert!(
                matches!(verdict,Unauthorized{ref refusal,..} if refusal.word==word),
                "{key} {verdict:?}"
            );
        };
        for owner_grants in [&[][..], &wrong[..]] {
            denied(
                &Caller {
                    is_owner: false,
                    owner_grants,
                },
                None,
                core_setting::words::RISKY_NEEDS_OWNER,
            );
        }
        let allowed = |caller: &Caller<'_>, bound: Option<&ValueBound>, origin, policy_revision| {
            let verdict = judge(request, caller, bound, policy_revision);
            assert!(verdict.is_authorized(), "{key}");
            assert_eq!(
                verdict,
                Allowed {
                    key: key.clone(),
                    value: request.clone(),
                    origin: PolicyOverrideOrigin::SettingOverride(origin),
                    policy_revision
                }
            );
        };
        allowed(&owner, None, MayChange::Owner, 2);
        let under = MayChange::UnderOwnerGrant(grant);
        if let Some((tight, wide)) = &bounds {
            assert_eq!(decl.strictest, seed, "{key}");
            denied(&grantee, Some(tight), core_setting::words::BOUND_REFUSED);
            for revision in [2, 3] {
                allowed(&grantee, Some(wide), under.clone(), revision);
            }
            allowed(
                &grantee,
                Some(&ValueBound::Any),
                MayChange::UnderOwnerGrant(grant),
                4,
            );
        } else {
            allowed(&grantee, None, under, 2);
        }

        assert!(
            matches!(judge(&bad, &owner, None, 3), InvalidValue { .. }),
            "{key} {bad:?}"
        );
        core_setting::set(&self.store.snapshot(), keys, key, SettingPlace::Vault, bad)
            .expect_err("invalid policy")
            .word
    }
}

pub(super) fn room_at(label: &str) -> Place {
    Place {
        relationship: Axis::One(id(label)),
        ..place()
    }
}

pub(super) fn scope(reader: Id, floor: u8, places: &[Place]) -> ScopeValue {
    ScopeValue {
        reader,
        at: Moment(50),
        sights: places
            .iter()
            .map(|&place| Sight {
                place,
                window: Window::ALWAYS,
                floor,
            })
            .collect(),
    }
}

pub(super) fn present(scope: ScopeValue, is_owner: bool) -> PresentReader {
    PresentReader {
        scope,
        is_owner,
        class: ReaderClass::Present,
    }
}

pub(super) fn shown(label: &str, place: Place, level: u8) -> Shown {
    Shown {
        row: id(label),
        place,
        written: Moment(10),
        level,
    }
}

/// Return the bound destination and whether an admitted stream required a presence notice.
pub(super) fn deliver(
    read: &ReadState,
    projected: &ProjectedAudience,
    at: Place,
    rows: &[Shown],
    caller: Option<&Clamp>,
    tier: Tier,
) -> Result<(Id, bool), Name> {
    core_gate_read::judge::revalidate_projected_audience_with_clamp(
        read,
        projected,
        &at,
        &[],
        &core_grant::default_role_table(),
        &[],
        rows,
        caller,
        tier,
    )
    .map(|(bound, verdict)| {
        assert!(verdict.admitted);
        (bound.destination, verdict.presence_notice)
    })
    .map_err(|r| r.word)
}
