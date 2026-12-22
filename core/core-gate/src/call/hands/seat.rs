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
use core_decls::setting::{KEY_MODEL_ROLES, SeatSlotDone, SetBy};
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
    let (mark, need_owner_grade) = verify_folding_authority(read, person, owner_grade, times)?;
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
    person: PersonId,
    owner_grade: bool,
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
    let is_owner = core_grant::is_owner(person, &read.folded.grant, &read.folded.people);
    let holder = Holder::person(person);
    let chain = core_scope::ParentChain::default();
    if mark == SetBy::Risky {
        let names_key = core_grant::owner_grants_naming_keys(
            &holder,
            &Reach::Vault,
            &read.folded.grant,
            &read.folded.people,
            &chain,
            times.authority,
        )
        .into_iter()
        .any(|(_, keys)| keys.contains(&KEY_MODEL_ROLES));
        let bare_key = core_grant::judge_with(
            &holder,
            &KEY_MODEL_ROLES,
            &Reach::Vault,
            &read.folded.grant,
            read.folded.role_table(),
            &read.folded.people,
            &chain,
            times.authority,
        )
        .into_result()
        .is_ok_and(|allowed| {
            allowed
                .under
                .iter()
                .filter_map(|u| u.basis.grant())
                .filter_map(|g| read.folded.grant.grant(&g))
                .any(|(g, _)| {
                    !g.kind.is_proposal()
                        && g.powers.contains(&KEY_MODEL_ROLES)
                        && match g.giver {
                            core_grant::Giver::Person(giver) => {
                                core_grant::is_owner(giver, &read.folded.grant, &read.folded.people)
                            }
                            _ => false,
                        }
                })
        });
        if names_key || bare_key {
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
    let verdict = core_grant::judge_with(
        &holder,
        &setting::SET,
        &Reach::Vault,
        &read.folded.grant,
        read.folded.role_table(),
        &read.folded.people,
        &chain,
        times.authority,
    );
    match verdict {
        core_grant::Verdict::Yes(allowed)
            if !allowed.under.is_empty()
                && allowed.under.iter().all(|u| {
                    u.basis.grant().is_none_or(|id| {
                        read.folded
                            .grant
                            .grant(&id)
                            .is_some_and(|(g, _)| !g.kind.is_proposal())
                    })
                }) =>
        {
            Ok((mark, false))
        }
        _ => Err(Refusal::new(
            core_grant::words::MISSING_POWER,
            "a signed model.roles change folds under the signer's vault-level setting.set Grant",
        )),
    }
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
