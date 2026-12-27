//! Specific signing hand for `setting.seat_slot`: replaces or restores one role's offer list in
//! `model.roles` at an observed revision, signed strictly by the carrier person's own key.
//!
//! Keeping this signing path specific to `setting.seat_slot` ensures general nested `setting.set`
//! and `setting.clear` calls from pack bodies still receive no acting key (`gate.no_key_here`).

use super::{BodyOut, Flight, HandRoute, Hands, Step, plain, route};
use crate::Gate;
use crate::core_body::part_a::{self, setting};
use crate::judge::{Judged, ProvedActor};
use crate::types::{CoreFacts, Origin, ReadState, Times};
use crate::view::NarrowedView;
use core_base::register::Refusal;
use core_decls::grant::{Holder, Reach, powers};
use core_decls::setting::{KEY_MODEL_ROLES, SeatSlotDone, SetBy, SettingPlace};
use core_gate_read::setting_authority::{SetGrantVerdict, SettingAuthority};
use core_grant::HolderPerson;
use core_pack_api::ActContext;
use core_people::{KeyClass, PersonId, ProofKind, Proved};
use core_secret::{KeyHandle, PublicKey};
use core_setting::{ACT_SET, SettingActPayload};

pub(super) static ROUTE: HandRoute = route(
    "setting.seat_slot",
    Hands::CarrierKey,
    Step::SeatSlot,
    true,
    "setting::prepare_seat_slot; seat::run",
    "nothing: the carrier's signed model.roles act and its change-list entry land in one commit",
);

enum SignerMode<'a> {
    Carried { person: PersonId, owner_grade: bool },
    Direct(&'a Proved),
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    cx: &ActContext,
    view: &NarrowedView,
    facts: &CoreFacts<'_>,
    times: Times,
) -> Result<BodyOut, Refusal> {
    if matches!(
        f.origin,
        Origin::Nested {
            carried: Some(_),
            ..
        }
    ) {
        return Err(Refusal::new(
            crate::words::NOT_AVAILABLE_HERE,
            "setting.seat_slot cannot sign inside a forwarded carry session",
        ));
    }
    if cx.for_whom != cx.actor {
        return Err(Refusal::new(
            part_a::words::OUTSIDE_THE_PLACE,
            "setting.seat_slot must act for the signer themself",
        ));
    }
    let mode = authenticate_signer(f, judged, cx, facts)?;
    let (person, owner_grade) = match mode {
        SignerMode::Carried {
            person,
            owner_grade,
        } => (person, owner_grade),
        SignerMode::Direct(proved) => (proved.person, proved.owner_grade),
    };
    let place = setting::seat_slot_place(cx, &f.input)?;
    let (mark, need_owner_grade) =
        verify_folding_authority(read, cx, person, owner_grade, place, times)?;
    if let SignerMode::Direct(proved) = mode {
        verify_direct_credential(gate, read, proved, times)?;
    }

    let mut prepared = setting::prepare_seat_slot(cx, view, &f.input, facts)?;
    let valid_draft = prepared.draft.kind == ACT_SET
        && SettingActPayload::decode(&prepared.draft.payload).is_some_and(|payload| {
            payload.writes.len() == 1
                && payload.writes[0].key == KEY_MODEL_ROLES
                && payload.writes[0].place == prepared.place
                && payload.writes[0].seen == prepared.seen
        });
    if !valid_draft {
        return Err(Refusal::new(
            core_setting::words::ACT_UNREADABLE,
            "the seat step signs only one model.roles write at the bound place",
        ));
    }

    let mut drafts = vec![prepared.draft];
    if matches!(mode, SignerMode::Direct(_))
        && mark == SetBy::Risky
        && let Some((sudo_person, row, idle)) =
            crate::judge::sudo_in_place_of_a_key(read, &judged.actor)
    {
        prepared.batch = prepared.batch.and(core_checkin::use_sudo(
            &read.snapshot,
            sudo_person,
            times.authority,
            idle,
            core_vault::log::log_place(),
        )?);
        let sudo_mark = core_people::acts::SudoMark {
            person: sudo_person,
            opened_by_key: row.opened_by == core_checkin::ProofKind::HolderKey,
            opened_at: row.opened_at,
            last_use: row.last_use,
        };
        drafts.insert(
            0,
            crate::types::ActDraft {
                kind: core_people::acts::KIND_SUDO_MARK,
                payload: postcard::to_allocvec(&sudo_mark).expect("plain data encodes"),
            },
        );
    }
    let acts = match mode {
        SignerMode::Carried {
            person,
            owner_grade,
        } => {
            let key = carrier_signing_key(
                gate,
                &read.folded,
                person,
                owner_grade,
                need_owner_grade,
            )
            .ok_or_else(|| {
                Refusal::new(
                    crate::words::NO_KEY_HERE,
                    "the carrier's signing key for setting.seat_slot is not kept on this machine",
                )
            })?;
            super::super::sign::sign_drafts_with(gate, read, &judged.actor, key, &drafts, times)?
        }
        SignerMode::Direct(proved) => match proved.kind {
            ProofKind::Key { key, .. } => {
                super::super::sign::sign_drafts_exact(gate, read, key, &drafts, times)?
            }
            _ => super::super::sign::sign_drafts(gate, read, &judged.actor, &drafts, times)?,
        },
    };
    let Some(act) = acts
        .last()
        .filter(|act| acts.len() == drafts.len() && act.body.kind == ACT_SET)
    else {
        return Err(Refusal::new(
            core_setting::words::ACT_UNREADABLE,
            "the seat step must produce the signed setting.set act",
        ));
    };
    let done = SeatSlotDone {
        place: prepared.place,
        role: prepared.role,
        previous: prepared.previous,
        heads: vec![act.id().0],
        signed: true,
    };
    let output = postcard::to_allocvec(&done).expect("seat slot done encodes");
    let mut out = plain(output, prepared.batch, view);
    out.acts = acts;
    Ok(out)
}

fn authenticate_signer<'a>(
    f: &Flight,
    judged: &'a Judged,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
) -> Result<SignerMode<'a>, Refusal> {
    match (&f.origin, &judged.actor) {
        (
            Origin::Nested { carried: None, .. },
            ProvedActor::Carried {
                first,
                chain,
                owner_grade,
                sign_in_alone,
                ..
            },
        ) => {
            if *sign_in_alone {
                return Err(Refusal::new(
                    crate::words::NO_KEY_HERE,
                    "setting.seat_slot requires a key-proved carrier, not a sign-in alone",
                ));
            }
            let Some(pack) = facts.called_by else {
                return Err(Refusal::new(
                    part_a::words::ACTOR_NOT_A_PERSON,
                    "nested setting.seat_slot requires a calling pack body",
                ));
            };
            let Some(person) = first.as_person() else {
                return Err(Refusal::new(
                    part_a::words::ACTOR_NOT_A_PERSON,
                    "setting.seat_slot requires a person carrier, not a pack or machine",
                ));
            };
            if cx.is_own_act_of(pack) || chain.first() != Some(first) || cx.actor != *first {
                return Err(Refusal::new(
                    part_a::words::ACTOR_NOT_A_PERSON,
                    "setting.seat_slot runs inside a person's act, not a pack's own act",
                ));
            }
            Ok(SignerMode::Carried {
                person,
                owner_grade: *owner_grade,
            })
        }
        (Origin::Host, ProvedActor::Person(proved)) => Ok(SignerMode::Direct(proved)),
        _ => Err(Refusal::new(
            part_a::words::ACTOR_NOT_A_PERSON,
            "setting.seat_slot requires a person caller or person carrier",
        )),
    }
}

/// Ensures a direct caller's credential can sign an `ACT_SET` that folds as `proved.person`,
/// rather than silently landing as an unrecognized `Pending` proposal.
fn verify_direct_credential(
    gate: &Gate,
    read: &ReadState,
    proved: &Proved,
    times: Times,
) -> Result<(), Refusal> {
    match proved.kind {
        ProofKind::Key { key, .. } => {
            let speaks = core_grant::person_signing(
                &read.folded.grant,
                &read.folded.people,
                &read.folded.rooting(),
                &key,
            )
            .ok()
                == Some(proved.person);
            let is_recovery = read
                .folded
                .people
                .key_record(&key)
                .is_some_and(|rec| rec.class == KeyClass::RecoveryRoot);
            if speaks && !is_recovery {
                Ok(())
            } else {
                Err(Refusal::new(
                    crate::words::NO_KEY_HERE,
                    "the caller's proof key cannot sign a setting.seat_slot act for that person",
                ))
            }
        }
        ProofKind::SignIn => {
            let host_signing_key = gate
                .signing_key
                .and_then(|k| gate.keystore.public(&k))
                .is_some_and(|pub_k| {
                    matches!(
                        read.folded.rooting(),
                        core_people::Rooting::Hosted { host } if host == pub_k
                    ) && core_grant::person_signing(
                        &read.folded.grant,
                        &read.folded.people,
                        &read.folded.rooting(),
                        &pub_k,
                    )
                    .ok()
                        == Some(proved.person)
                });
            if host_signing_key {
                return Ok(());
            }
            let has_account = read
                .folded
                .people
                .account_of(&proved.person)
                .is_some_and(|a| a.machine == read.machine && a.by.is_some());
            let holder = Holder::machine(read.machine);
            let chain = core_scope::ParentChain::default();
            let signs_in = core_grant::judge_with(
                &holder,
                &powers::SIGN_PEOPLE_IN,
                &Reach::Vault,
                &read.folded.grant,
                read.folded.role_table(),
                &read.folded.people,
                &chain,
                times.authority,
            )
            .is_yes();
            if has_account && signs_in {
                Ok(())
            } else {
                Err(Refusal::new(
                    crate::words::NO_KEY_HERE,
                    "this machine cannot sign a sign-in setting.seat_slot act for that person",
                ))
            }
        }
        ProofKind::OneMachine => Err(Refusal::new(
            crate::words::NO_KEY_HERE,
            "setting.seat_slot in a rooted vault requires a key or sign-in proof",
        )),
    }
}

/// Ensures the signer's `ACT_SET` act will fold with full authority (`CountsFor::Full`) under the
/// signer's own standing, rather than silently landing as a `Pending` proposal. Returns `true`
/// when folding requires an owner-grade key.
fn verify_folding_authority(
    read: &ReadState,
    cx: &ActContext,
    person: PersonId,
    owner_grade: bool,
    place: SettingPlace,
    times: Times,
) -> Result<(SetBy, bool), Refusal> {
    if !read.folded.people.is_in(&person) {
        return Err(Refusal::new(
            part_a::words::ACTOR_NOT_IN,
            "the seat slot signer is not in the vault",
        ));
    }
    let mark = read
        .folded
        .setting
        .mark(&KEY_MODEL_ROLES)
        .unwrap_or_else(|| {
            read.tables
                .keys
                .get(&KEY_MODEL_ROLES)
                .map_or(SetBy::Normal, |d| d.set_by)
        });
    let holder = Holder::person(person);
    let auth = SettingAuthority::live(&read.folded, &read.snapshot, times.authority);
    let is_owner = auth.holder_is_owner_for_slot(
        holder,
        &ACT_SET,
        &KEY_MODEL_ROLES,
        &place,
        Some(cx.place),
        true,
    );
    if mark == SetBy::Risky {
        if !auth
            .owner_grants_for_slot(
                holder,
                &ACT_SET,
                &KEY_MODEL_ROLES,
                &place,
                Some(cx.place),
                true,
                &Reach::Vault,
            )
            .is_empty()
        {
            return Ok((mark, false));
        }
        if is_owner && owner_grade {
            return Ok((mark, true));
        }
        return Err(Refusal::new(
            core_setting::words::RISKY_NEEDS_OWNER,
            "model.roles is risky and requires an Owner or an Owner vault Grant naming it",
        ));
    }
    if is_owner {
        return Ok((mark, false));
    }
    if !auth.slot_write_suppressed(
        holder,
        &ACT_SET,
        &KEY_MODEL_ROLES,
        &place,
        Some(cx.place),
        true,
    ) && matches!(
        auth.set_grant_at(holder, &Reach::Vault),
        SetGrantVerdict::Allowed(_)
    ) {
        return Ok((mark, false));
    }
    Err(Refusal::new(
        core_grant::words::MISSING_POWER,
        "a signed model.roles change folds under the signer's vault-level setting.set Grant",
    ))
}

/// Finds a live non-recovery signing key kept on this machine that speaks strictly for `person`.
/// Never substitutes another person's key or escalates to an owner-grade key.
fn carrier_signing_key(
    gate: &Gate,
    folded: &crate::folded::Folded,
    person: PersonId,
    allow_owner_grade: bool,
    need_owner_grade: bool,
) -> Option<(KeyHandle, PublicKey)> {
    let is_owner = core_grant::is_owner(person, &folded.grant, &folded.people);
    let admissible = |public: &PublicKey| {
        if core_grant::person_signing(&folded.grant, &folded.people, &folded.rooting(), public).ok()
            != Some(person)
        {
            return false;
        }
        if folded.people.recovery_root_holder(public).is_some() {
            return false;
        }
        match folded.people.key_record(public) {
            Some(rec) => {
                rec.class != KeyClass::RecoveryRoot
                    && (!need_owner_grade || rec.owner_grade)
                    && (!is_owner || allow_owner_grade || !rec.owner_grade)
            }
            None => {
                is_owner
                    && allow_owner_grade
                    && (!need_owner_grade
                        || matches!(folded.rooting(), core_people::Rooting::Hosted { host } if host == *public))
            }
        }
    };
    if let Some((handle, public)) = super::super::sign::key_of_person(gate, folded, person)
        && admissible(&public)
    {
        return Some((handle, public));
    }
    for public in folded.people.keys_of(&person) {
        if !admissible(&public) {
            continue;
        }
        let handle = KeyHandle(public.id());
        if gate.keystore.public(&handle) == Some(public) {
            return Some((handle, public));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::verify_folding_authority;
    use crate::call::read_held;
    use crate::core_body::part_a::project as project_verbs;
    use crate::core_body::part_a::setting::{self as setting_verbs, MarkMove};
    use crate::core_body::part_b::{
        checkin as checkin_verbs, grant as grant_verbs, people as people_verbs,
    };
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::tick::TickBudget;
    use crate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_checkin::{ProofKind as CheckinProofKind, Reply};
    use core_decls::grant::{Give, GrantKind, Holder, Reach};
    use core_decls::setting::{
        CompareRule, KEY_MODEL_ROLES, KeyDecl, PlaceKind, SetBy, SettingPlace, Value,
    };
    use core_grant::{Change as Edit, ChangeSet, GrantId, Limit, LimitKind};
    use core_pack_api::{ActContext, ActInput, BodyForm, Declaration, Version};
    use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
    use core_people::{PersonId, PersonKind};
    use core_project::moves::NewCard;
    use core_project::{CardId, ProjectId, SignedRevision, Slice};
    use core_rows::scope::{Moment, Place, ScopeValue};
    use core_secret::{KeyHandle, Keystore};
    use core_setting::ACT_SET;
    use serde::Serialize;
    use serde::de::DeserializeOwned;
    use std::collections::BTreeMap;

    const TEST_PURPOSE: Purpose = Purpose::new("test.seat_verify_folding_authority");

    struct SeatUnitHarness {
        gate: Gate,
        owner: PersonId,
        owner_key: KeyHandle,
        clock: u64,
        seq: u64,
        limit_seq: u64,
        release_seq: u64,
    }

    impl SeatUnitHarness {
        fn open() -> Self {
            // Declare a data-only `model` pack carrying `KEY_MODEL_ROLES` in the build.
            let mut model_decl = Declaration::new(Name::new("model"), Version::new(1, 0, 0));
            model_decl.body = BodyForm::None;
            let empty = Value::Map(BTreeMap::new());
            model_decl.keys.push(
                KeyDecl::new(
                    KEY_MODEL_ROLES,
                    empty.clone(),
                    empty,
                    CompareRule::NotComparable,
                )
                .at(&[
                    PlaceKind::Vault,
                    PlaceKind::Project,
                    PlaceKind::Person,
                    PlaceKind::Machine,
                ]),
            );

            let t0 = Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            };
            let gate = Gate::open(OpenArgs {
                store: StoreAt::InMemory,
                keystore: Keystore::in_memory(),
                compiled: vec![model_decl.clone()],
                bodies: Vec::new(),
                ports: Ports::default(),
                start: Start::OwnersKey,
                first_person: "Owner".into(),
                times: t0,
            })
            .expect("rooted gate opens");
            let owner = gate.folded.people.first_person().expect("first person");
            let owner_key = gate.signing_key.expect("owner signing key");
            let mut h = Self {
                gate,
                owner,
                owner_key,
                clock: 1_100,
                seq: 0,
                limit_seq: 0,
                release_seq: 0,
            };
            let rep = h.tick();
            assert!(
                rep.refused.is_empty(),
                "initial tick refused: {:?}",
                rep.refused
            );
            let input = ActInput {
                args: model_decl.encode(),
                ..ActInput::default()
            }
            .encode();
            let ans = h.owner_call_raw(core_pack::verbs::INSTALL, input, vault_place());
            assert!(
                matches!(ans, CallAnswer::Done { .. }),
                "model pack install failed: {ans:?}"
            );
            let rep = h.tick();
            assert!(
                rep.refused.is_empty(),
                "model pack install tick refused: {:?}",
                rep.refused
            );
            assert!(
                h.gate.tables.keys.get(&KEY_MODEL_ROLES).is_some(),
                "model.roles key must be installed in gate tables"
            );
            h
        }

        fn next_times(&mut self) -> Times {
            self.clock += 10;
            Times {
                recording: Moment(self.clock),
                authority: Moment(self.clock),
            }
        }

        fn next_call(&mut self, tag: &str) -> (CallId, Times) {
            self.seq += 1;
            let times = self.next_times();
            let call = CallId::of(&[tag.as_bytes(), &self.seq.to_le_bytes()]);
            (call, times)
        }

        fn tick(&mut self) -> crate::tick::TickReport {
            let t = self.next_times();
            self.gate.tick(t, TickBudget::default())
        }

        fn frame(args: &impl Serialize) -> Vec<u8> {
            ActInput {
                args: postcard::to_allocvec(args).expect("args encode"),
                ..ActInput::default()
            }
            .encode()
        }

        fn owner_call_raw(&mut self, verb: Name, input: Vec<u8>, place: Place) -> CallAnswer {
            let (call, times) = self.next_call(verb.as_str());
            let presented = self
                .gate
                .present_signing_key(call, times)
                .expect("owner key present");
            self.gate.call(
                CallReq {
                    call,
                    verb,
                    input,
                    presented,
                    for_whom: None,
                    place,
                },
                times,
            )
        }

        fn owner_done<A: Serialize, R: DeserializeOwned>(
            &mut self,
            verb: Name,
            args: &A,
            place: Place,
        ) -> R {
            match self.owner_call_raw(verb.clone(), Self::frame(args), place) {
                CallAnswer::Done { output, .. } => {
                    postcard::from_bytes(&output).expect("output decodes")
                }
                other => panic!("expected Done for {verb}, got {other:?}"),
            }
        }

        fn owner_apply_or_approve<A: Serialize>(&mut self, verb: Name, args: &A, place: Place) {
            match self.owner_call_raw(verb.clone(), Self::frame(args), place) {
                CallAnswer::Done { .. } => {}
                CallAnswer::Held { held, .. } => {
                    let (row, _) = read_held(&self.gate.store.snapshot(), &held).expect("held row");
                    let yes = checkin_verbs::AnswerArgs {
                        ask: row.ask,
                        effect: row.effect,
                        reply: Reply::ApproveOnce,
                        proof: CheckinProofKind::HolderKey,
                    };
                    let ans = self.owner_call_raw(
                        checkin_verbs::ANSWER,
                        Self::frame(&yes),
                        vault_place(),
                    );
                    assert!(
                        matches!(ans, CallAnswer::Done { .. }),
                        "approve {verb} failed: {ans:?}"
                    );
                    let rep = self.tick();
                    assert!(
                        rep.refused.is_empty(),
                        "approved held tick for {verb} refused: {:?}",
                        rep.refused
                    );
                }
                other => panic!("expected Done or Held for {verb}, got {other:?}"),
            }
        }

        fn admit_person(&mut self, label: &str) -> PersonId {
            let invited: people_verbs::Invited = self.owner_done(
                people_verbs::INVITE,
                &people_verbs::InviteArgs {
                    kind: PersonKind::Human,
                    label: label.into(),
                    lasts: 86_400_000,
                    by_link: false,
                    asks_account: false,
                },
                vault_place(),
            );
            self.owner_apply_or_approve(
                people_verbs::ACCEPT,
                &people_verbs::InvitationArgs {
                    invitation: invited.invitation,
                },
                vault_place(),
            );
            let key = self.gate.keystore.generate();
            let public = self.gate.keystore.public(&key).expect("person pubkey");
            let msg = possession_message(
                self.gate.folded.vault.vault(),
                invited.person,
                public,
                KeyClass::Device,
            );
            let possession = self
                .gate
                .keystore
                .sign(&key, PURPOSE_KEY_POSSESSION, &msg)
                .expect("possession sig");
            self.owner_apply_or_approve(
                people_verbs::ENROL_KEY,
                &people_verbs::EnrolKeyArgs {
                    person: invited.person,
                    key: public,
                    class: KeyClass::Device,
                    possession: Some(possession),
                },
                vault_place(),
            );
            assert!(
                self.gate.folded.people.is_in(&invited.person),
                "{label} must be in the vault"
            );
            invited.person
        }

        fn give_vault(&mut self, holder: Holder, powers: &[Name]) {
            let g = Give {
                holder,
                role: None,
                powers: powers.iter().cloned().collect(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            self.owner_apply_or_approve(grant_verbs::GIVE, &g, vault_place());
        }

        fn start_project(&mut self, name: &str) -> (ProjectId, Place) {
            let root = core_project::read::root_project(&self.gate.store.snapshot())
                .expect("root project");
            let card = NewCard {
                name: name.into(),
                goal: None,
                lead: Some(self.owner),
                board: vec![self.owner],
                members: vec![self.owner],
                parents: vec![root],
                world: vault_place().world,
                slice: Slice::default(),
            };
            let card_id: CardId = self.owner_done(
                project_verbs::PROPOSE,
                &project_verbs::CardProposal {
                    card,
                    shown_to: self.owner,
                },
                vault_place(),
            );
            let row =
                core_project::moves::card(&self.gate.store.snapshot(), card_id).expect("card");
            let birth = core_project::moves::birth_of(&row);
            let signed =
                SignedRevision::sign(birth, self.owner, &self.gate.keystore, &self.owner_key)
                    .expect("signed birth");
            let started: project_verbs::Started = self.owner_done(
                project_verbs::START,
                &project_verbs::StartInput {
                    card: card_id,
                    signed: Some(signed),
                },
                vault_place(),
            );
            let place = core_project::read::history(&self.gate.store.snapshot(), started.project)
                .into_iter()
                .next()
                .expect("started project revision")
                .body
                .place;
            (started.project, place)
        }

        fn owner_grant_id(&self) -> GrantId {
            self.gate
                .folded
                .grant
                .standing_of(&Holder::person(self.owner))
                .into_iter()
                .find(|g| core_grant::judge::is_owner_grant(g))
                .expect("owner grant")
                .id
        }

        fn issue_limit(&mut self, subject: Holder, reach: Reach, kind: LimitKind) -> Id {
            self.limit_seq += 1;
            let change_set_id = Id::of(TEST_PURPOSE, &[b"limit", &self.limit_seq.to_le_bytes()]);
            let set = ChangeSet {
                change_set_id,
                authored_under: Some(self.owner_grant_id()),
                change: Edit::Block(Limit {
                    subject,
                    reach,
                    kind,
                    expires: None,
                }),
            };
            self.owner_apply_or_approve(grant_verbs::BLOCK, &set, vault_place());
            self.gate
                .folded
                .grant
                .limits(subject)
                .find(|l| l.change_set_id == change_set_id)
                .expect("issued limit folded")
                .id
        }

        fn release_limit(&mut self, limit: Id) {
            self.release_seq += 1;
            let change_set_id =
                Id::of(TEST_PURPOSE, &[b"release", &self.release_seq.to_le_bytes()]);
            let set = ChangeSet {
                change_set_id,
                authored_under: Some(self.owner_grant_id()),
                change: Edit::ReleaseLimit(limit),
            };
            self.owner_apply_or_approve(grant_verbs::RELEASE, &set, vault_place());
        }

        fn cx_for(&mut self, person: PersonId, place: Place, times: Times) -> ActContext {
            self.seq += 1;
            let holder = Holder::person(person);
            ActContext {
                actor: holder,
                for_whom: holder,
                place,
                settings: BTreeMap::new(),
                at: times.recording,
                act: Id::of(TEST_PURPOSE, &[b"act", &self.seq.to_le_bytes()]),
                scope: ScopeValue::nothing(holder.id, times.recording),
            }
        }
    }

    #[test]
    fn verify_folding_authority_enforces_limits_directly() {
        let mut h = SeatUnitHarness::open();
        let (proj_a, place_a) = h.start_project("seat-unit-a");
        let (proj_b, place_b) = h.start_project("seat-unit-b");
        let slot_a = SettingPlace::Project(proj_a.0);
        let slot_b = SettingPlace::Project(proj_b.0);
        let key_power = core_grant::judge::setting_key_power(&KEY_MODEL_ROLES)
            .expect("setting.key.model.roles parses");

        // Carol: non-Owner holding a vault `setting.set` Grant and an Owner vault Grant naming
        // `setting.key.model.roles` (`owner_grade = false`).
        let carol = h.admit_person("CarolUnit");
        h.give_vault(Holder::person(carol), &[ACT_SET]);
        h.give_vault(Holder::person(carol), std::slice::from_ref(&key_power));
        assert!(!core_grant::is_owner(
            carol,
            &h.gate.folded.grant,
            &h.gate.folded.people
        ));

        // Owner2: live Owner (`owner_grade = true`).
        let owner2 = h.admit_person("Owner2Unit");
        h.owner_apply_or_approve(
            grant_verbs::MAKE_OWNER,
            &Holder::person(owner2),
            vault_place(),
        );
        assert!(core_grant::is_owner(
            owner2,
            &h.gate.folded.grant,
            &h.gate.folded.people
        ));

        let limit_kinds: [(&str, LimitKind); 3] = [
            ("deny", LimitKind::Deny),
            (
                "restrict_set",
                LimitKind::Restrict {
                    removes: [ACT_SET].into(),
                },
            ),
            (
                "restrict_key",
                LimitKind::Restrict {
                    removes: [key_power.clone()].into(),
                },
            ),
        ];

        // 1. Normal `model.roles` (`SetBy::Normal`).
        for (who_label, person, owner_grade) in [("carol", carol, false), ("owner2", owner2, true)]
        {
            let t = h.next_times();
            let read = h.gate.read_state(t);
            let cx_a = h.cx_for(person, place_a, t);
            assert_eq!(
                verify_folding_authority(&read, &cx_a, person, owner_grade, slot_a, t),
                Ok((SetBy::Normal, false)),
                "normal baseline for {who_label}"
            );

            for (reach_label, reach, check_b_open) in [
                ("project_a", Reach::At(place_a), true),
                ("vault", Reach::Vault, false),
            ] {
                for (kind_label, kind) in &limit_kinds {
                    let lim = h.issue_limit(Holder::person(person), reach, kind.clone());
                    let t = h.next_times();
                    let read = h.gate.read_state(t);
                    let cx_a = h.cx_for(person, place_a, t);
                    let refusal =
                        verify_folding_authority(&read, &cx_a, person, owner_grade, slot_a, t)
                            .expect_err("suppressed normal write must be refused");
                    assert_eq!(
                        refusal.word,
                        core_grant::words::MISSING_POWER,
                        "normal {who_label} {reach_label}/{kind_label} must refuse MISSING_POWER"
                    );

                    if check_b_open {
                        let cx_b = h.cx_for(person, place_b, t);
                        assert_eq!(
                            verify_folding_authority(&read, &cx_b, person, owner_grade, slot_b, t),
                            Ok((SetBy::Normal, false)),
                            "normal {who_label} {reach_label}/{kind_label} must leave slot_b open"
                        );
                    }

                    h.release_limit(lim);
                    let t = h.next_times();
                    let read = h.gate.read_state(t);
                    let cx_a = h.cx_for(person, place_a, t);
                    assert_eq!(
                        verify_folding_authority(&read, &cx_a, person, owner_grade, slot_a, t),
                        Ok((SetBy::Normal, false)),
                        "normal {who_label} {reach_label}/{kind_label} must restore slot_a after release"
                    );
                }
            }
        }

        // 2. Risky `model.roles` (`SetBy::Risky`).
        h.owner_apply_or_approve(
            setting_verbs::MOVE_MARK,
            &MarkMove {
                key: KEY_MODEL_ROLES,
                to: SetBy::Risky,
            },
            vault_place(),
        );
        assert_eq!(
            h.gate.folded.setting.mark(&KEY_MODEL_ROLES),
            Some(SetBy::Risky)
        );

        for (who_label, person, owner_grade, expected_need_owner_grade) in [
            ("carol", carol, false, false),
            ("owner2", owner2, true, true),
        ] {
            let t = h.next_times();
            let read = h.gate.read_state(t);
            let cx_a = h.cx_for(person, place_a, t);
            assert_eq!(
                verify_folding_authority(&read, &cx_a, person, owner_grade, slot_a, t),
                Ok((SetBy::Risky, expected_need_owner_grade)),
                "risky baseline for {who_label}"
            );

            for (reach_label, reach, check_b_open) in [
                ("project_a", Reach::At(place_a), true),
                ("vault", Reach::Vault, false),
            ] {
                for (kind_label, kind) in &limit_kinds {
                    let lim = h.issue_limit(Holder::person(person), reach, kind.clone());
                    let t = h.next_times();
                    let read = h.gate.read_state(t);
                    let cx_a = h.cx_for(person, place_a, t);
                    let refusal =
                        verify_folding_authority(&read, &cx_a, person, owner_grade, slot_a, t)
                            .expect_err("suppressed risky write must be refused");
                    assert_eq!(
                        refusal.word,
                        core_setting::words::RISKY_NEEDS_OWNER,
                        "risky {who_label} {reach_label}/{kind_label} must refuse RISKY_NEEDS_OWNER"
                    );

                    if check_b_open {
                        let cx_b = h.cx_for(person, place_b, t);
                        assert_eq!(
                            verify_folding_authority(&read, &cx_b, person, owner_grade, slot_b, t),
                            Ok((SetBy::Risky, expected_need_owner_grade)),
                            "risky {who_label} {reach_label}/{kind_label} must leave slot_b open"
                        );
                    }

                    h.release_limit(lim);
                    let t = h.next_times();
                    let read = h.gate.read_state(t);
                    let cx_a = h.cx_for(person, place_a, t);
                    assert_eq!(
                        verify_folding_authority(&read, &cx_a, person, owner_grade, slot_a, t),
                        Ok((SetBy::Risky, expected_need_owner_grade)),
                        "risky {who_label} {reach_label}/{kind_label} must restore slot_a after release"
                    );
                }
            }
        }
    }
}
