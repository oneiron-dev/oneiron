//! What an agent's facet may do in one act: what its person may do now, cut by the facet's ceiling and by what its run
//! was started with ([`evaluate_facet_action`]).
//!
//! A pure judgement over facts the Gate resolved. It reads no row, and it only takes away: an act it lets through is
//! still judged like every act of that person. The live authority is asked for each act and never kept, so what the
//! person loses, every facet of theirs loses at its next act. An approval given once answers the demand for an
//! approval and nothing else: it opens no verb, place or line that the three leave closed.

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_pack_api::carry::RunCut;
use core_pack_api::carry::facet_policy::{
    EffectiveFacetAuthority, FacetGrantCeiling, LiveCoreAuthority, MemoryLane, MemoryLanePolicy,
    MemorySharingMode, MessageWitnessEnvelope, verify_message_witness,
};
use core_rows::scope::Place;
use core_rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// How a facet stands. Only an active one acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FacetGateState {
    Active,
    Disabled,
    Deleted,
    Erased,
}

/// The facet an execution is bound to, as it stands now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FacetGateBinding {
    pub core_person: Id,
    pub facet_id: String,
    pub facet_key: Id,
    pub policy_revision: u32,
    pub state: FacetGateState,
    pub ceiling: FacetGrantCeiling,
    pub memory_sharing: MemorySharingMode,
}

/// What a run was started with. It never changes while the run lives: a facet made wider later does not widen it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FacetLaunchCut {
    pub run: RunCut,
    /// The facet's ceiling when the run was started.
    pub ceiling: FacetGrantCeiling,
}

/// What an act does to a row of memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryMove {
    Read,
    /// A new row.
    Write,
    /// An edit, a supersession, an archive, a restore or an erase of a row that stands.
    Mutate,
}

/// What somebody approved once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnceApproval {
    /// This act, which sends no message.
    Act,
    /// This very message.
    Message(MessageWitnessEnvelope),
}

/// One act of a facet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FacetActionRequest {
    /// Who the act says it is of: the person, and the key of the facet.
    pub person: Id,
    pub facet_key: Id,
    pub verb: Name,
    pub place: Place,
    pub is_write: bool,
    /// The write only puts a proposal.
    pub proposes: bool,
    /// The row a write is aimed at, where it is one.
    pub target: Option<RowKey>,
    /// The highest sensitivity band of what the act is shown.
    pub exposure_band: u8,
    /// The line it draws on, and how much.
    pub budget: Option<(Id, u64)>,
    pub skill: Option<String>,
    pub model: Option<String>,
    /// The message the act sends, as it would be committed. A verb that sends one in any way fills it.
    pub message: Option<MessageWitnessEnvelope>,
    pub memory: Option<(MemoryMove, MemoryLane)>,
    pub approval: Option<OnceApproval>,
}

/// Why an act of a facet does not go through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FacetGateError {
    FacetInactive,
    /// The live authority is another person's than the facet's.
    PersonMismatch,
    VerbDeniedByCore,
    /// The person holds the verb; the facet, or what its run was started with, does not.
    VerbDeniedByFacet,
    PlaceDenied,
    /// A write that lands at once where only a proposal, or an approved act, may.
    ProposeOnlyRequired,
    ExposureExceeded,
    BudgetExceeded,
    SkillDenied,
    ModelDenied,
    CoreWriteForbidden,
    /// The facet writes to the core, and the row would be among its own notes.
    LocalWriteForbidden,
    MemoryReadForbidden,
    MessageWitnessMismatch,
    /// The act, its message or its memory names another person or another facet as its own.
    ImpersonationBlocked,
}

/// Judges one act of a facet, and gives what the facet may do now.
///
/// `launch_cut` is `None` only for an act that is not of a run.
pub fn evaluate_facet_action(
    live_core: &LiveCoreAuthority,
    binding: &FacetGateBinding,
    launch_cut: Option<&FacetLaunchCut>,
    req: &FacetActionRequest,
) -> Result<EffectiveFacetAuthority, FacetGateError> {
    use FacetGateError as No;
    let check = |ok: bool, no: No| if ok { Ok(()) } else { Err(no) };

    check(binding.state == FacetGateState::Active, No::FacetInactive)?;
    check(live_core.person == binding.core_person, No::PersonMismatch)?;
    let own = (binding.core_person, binding.facet_key);
    check((req.person, req.facet_key) == own, No::ImpersonationBlocked)?;

    let frozen = launch_cut.map(|cut| cut.ceiling.meet(&FacetGrantCeiling::of_run_cut(&cut.run)));
    let ceiling = frozen.map_or_else(
        || binding.ceiling.canonical(),
        |cut| cut.meet(&binding.ceiling),
    );
    let may = ceiling.narrow_live(live_core);

    check(live_core.verbs.contains(&req.verb), No::VerbDeniedByCore)?;
    check(may.verbs.contains(&req.verb), No::VerbDeniedByFacet)?;
    check(may.allows_place(&req.place), No::PlaceDenied)?;
    check(req.exposure_band <= may.exposure_band, No::ExposureExceeded)?;
    if let Some((line, amount)) = &req.budget {
        check(*amount <= may.line_maximum(line), No::BudgetExceeded)?;
    }
    check(
        req.skill
            .as_ref()
            .is_none_or(|skill| may.skills.contains(skill)),
        No::SkillDenied,
    )?;
    check(
        req.model
            .as_ref()
            .is_none_or(|model| may.models.contains(model)),
        No::ModelDenied,
    )?;
    if let Some((what, lane)) = &req.memory {
        judge_memory(binding, *what, lane)?;
    }

    let proposals = launch_cut.map(|cut| &cut.run.proposals);
    if let Some(aim) = proposals.and_then(|rules| rules.target_for(&req.verb)) {
        check(
            req.target.as_ref().is_some_and(|row| aim.allows_row(row)),
            No::VerbDeniedByFacet,
        )?;
    }
    judge_message(binding, req)?;
    let must_propose =
        may.propose_only || proposals.is_some_and(|rules| rules.forces_proposal(&req.verb));
    let lands = (req.is_write || req.message.is_some()) && !req.proposes;
    check(
        !(must_propose && lands) || req.approval.is_some(),
        No::ProposeOnlyRequired,
    )?;
    Ok(may)
}

fn judge_memory(
    binding: &FacetGateBinding,
    what: MemoryMove,
    lane: &MemoryLane,
) -> Result<(), FacetGateError> {
    use FacetGateError as No;
    let own = MemoryLanePolicy {
        person: binding.core_person,
        facet_key: binding.facet_key,
        mode: binding.memory_sharing,
    };
    let allowed = match what {
        MemoryMove::Read => own.can_read(lane),
        MemoryMove::Write => own.write_target() == *lane,
        MemoryMove::Mutate => own.allows_mutation(lane),
    };
    if allowed {
        return Ok(());
    }
    Err(match (what, lane) {
        (MemoryMove::Read, _) => No::MemoryReadForbidden,
        (_, lane) if lane.person() != binding.core_person => No::ImpersonationBlocked,
        (_, MemoryLane::Core { .. }) => No::CoreWriteForbidden,
        (_, MemoryLane::FacetLocal { facet_key, .. }) if *facet_key == binding.facet_key => {
            No::LocalWriteForbidden
        }
        (_, MemoryLane::FacetLocal { .. }) => No::ImpersonationBlocked,
    })
}

/// A message is the facet's own, under the policy that stands now, and the approval shown for it is for this message. An
/// approval of an act covers no message, and one of a message covers no act without it.
fn judge_message(
    binding: &FacetGateBinding,
    req: &FacetActionRequest,
) -> Result<(), FacetGateError> {
    use FacetGateError as No;
    if let Some(sent) = &req.message {
        if (sent.actor, sent.active_facet) != (binding.core_person, Some(binding.facet_key)) {
            return Err(No::ImpersonationBlocked);
        }
        if sent.policy_revision != binding.policy_revision {
            return Err(No::MessageWitnessMismatch);
        }
    }
    let covers = match (&req.approval, &req.message) {
        (None, _) | (Some(OnceApproval::Act), None) => true,
        (Some(OnceApproval::Message(approved)), Some(sent)) => {
            verify_message_witness(approved, sent).is_ok()
        }
        (Some(OnceApproval::Act), Some(_)) | (Some(OnceApproval::Message(_)), None) => false,
    };
    if covers {
        Ok(())
    } else {
        Err(No::MessageWitnessMismatch)
    }
}

/// The two Miras: one person, a narrow `lab` and an open `daily`. Each test names the invariants it holds (F: authority
/// and approval, M: memory). What a pure judgement cannot show (one commit consumes an approval, F21; concurrent
/// reservations, F15; credentials and read interfaces, M05 to M07) is not claimed here.
#[cfg(test)]
mod tests {
    use super::*;
    use FacetGateError as No;
    use core_base::fingerprint::Purpose;
    use core_pack_api::carry::facet_policy::facet_key;
    use core_rows::scope::Axis;

    const READ: Name = Name::new("notes.note.list");
    const PUT: Name = Name::new("notes.note.put");
    const SAY: Name = Name::new("talk.turn.post");
    const SEND: Name = Name::new("mail.send");

    fn id(n: u8) -> Id {
        Id::of(Purpose::new("test.facet_gate"), &[&[n]])
    }
    fn mira() -> Id {
        id(1)
    }
    fn world() -> Place {
        Place::whole_world(id(10))
    }
    fn project(n: u8) -> Place {
        Place {
            project: Axis::One(id(n)),
            ..world()
        }
    }
    fn line() -> Id {
        id(40)
    }
    fn texts(all: &[&str]) -> std::collections::BTreeSet<String> {
        all.iter().map(|text| text.to_string()).collect()
    }

    fn live() -> LiveCoreAuthority {
        LiveCoreAuthority {
            person: mira(),
            verbs: [READ, PUT, SAY, SEND].into(),
            places: vec![world()],
            propose_only: false,
            exposure_band: 2,
            line_maxima: [(line(), 100)].into(),
            skills: texts(&["papers", "calendar"]),
            models: texts(&["big", "small"]),
        }
    }

    fn lab() -> FacetGateBinding {
        FacetGateBinding {
            core_person: mira(),
            facet_id: "lab".into(),
            facet_key: facet_key(mira(), "lab"),
            policy_revision: 3,
            state: FacetGateState::Active,
            ceiling: FacetGrantCeiling {
                allowed_verbs: Some([READ, PUT, SAY].into()),
                allowed_places: Some(vec![project(11)]),
                propose_only: true,
                max_exposure_band: Some(1),
                line_maxima: [(line(), 20)].into(),
                allowed_skills: Some(texts(&["papers", "lasers"])),
                allowed_models: Some(texts(&["big"])),
            },
            memory_sharing: MemorySharingMode::SharedCoreReadOnlyLocalWrite,
        }
    }

    fn daily() -> FacetGateBinding {
        FacetGateBinding {
            facet_id: "daily".into(),
            facet_key: facet_key(mira(), "daily"),
            ceiling: FacetGrantCeiling::default(),
            memory_sharing: MemorySharingMode::SharedCoreReadWrite,
            ..lab()
        }
    }

    fn act(of: &FacetGateBinding, verb: Name) -> FacetActionRequest {
        FacetActionRequest {
            person: of.core_person,
            facet_key: of.facet_key,
            is_write: verb != READ,
            verb,
            place: project(11),
            proposes: false,
            target: None,
            exposure_band: 0,
            budget: None,
            skill: None,
            model: None,
            message: None,
            memory: None,
            approval: None,
        }
    }

    fn message(of: &FacetGateBinding) -> MessageWitnessEnvelope {
        MessageWitnessEnvelope {
            actor: of.core_person,
            active_facet: Some(of.facet_key),
            destination_room: id(50),
            envelope_digest: id(51),
            is_visible: true,
            policy_revision: of.policy_revision,
        }
    }

    fn word(of: &FacetGateBinding, req: &FacetActionRequest) -> Option<No> {
        evaluate_facet_action(&live(), of, None, req).err()
    }

    #[test]
    fn f01_both_facets_act_as_the_one_person_and_as_nobody_else() {
        for of in [lab(), daily()] {
            let may = evaluate_facet_action(&live(), &of, None, &act(&of, READ)).unwrap();
            assert_eq!(may.person, mira());
            assert!(may.is_within(&live()));
            let other = LiveCoreAuthority {
                person: id(2),
                ..live()
            };
            assert_eq!(
                evaluate_facet_action(&other, &of, None, &act(&of, READ)),
                Err(No::PersonMismatch)
            );
        }
    }

    #[test]
    fn f02_f07_a_verb_needs_the_person_and_the_facet() {
        assert_eq!(word(&daily(), &act(&daily(), SEND)), None);
        assert_eq!(
            word(&lab(), &act(&lab(), SEND)),
            Some(No::VerbDeniedByFacet)
        );
        // A ceiling that names a verb its person has not gives nothing.
        let mut wide = lab();
        wide.ceiling.allowed_verbs = Some([Name::new("vault.erase")].into());
        assert_eq!(
            word(&wide, &act(&wide, Name::new("vault.erase"))),
            Some(No::VerbDeniedByCore)
        );
    }

    #[test]
    fn f03_f06_f08_a_place_is_inside_both_and_what_is_wider_is_denied() {
        let at = |of: &FacetGateBinding, place| {
            word(
                of,
                &FacetActionRequest {
                    place,
                    ..act(of, READ)
                },
            )
        };
        let inside = Place {
            relationship: Axis::One(id(12)),
            ..project(11)
        };
        assert_eq!((at(&lab(), project(11)), at(&lab(), inside)), (None, None));
        for outside in [world(), project(13), Place::whole_world(id(14))] {
            assert_eq!(at(&lab(), outside), Some(No::PlaceDenied));
        }
        let mut elsewhere = daily();
        elsewhere.ceiling.allowed_places = Some(vec![Place::whole_world(id(14))]);
        assert_eq!(
            at(&elsewhere, Place::whole_world(id(14))),
            Some(No::PlaceDenied)
        );
    }

    #[test]
    fn f04_an_empty_set_denies_all_of_its_axis() {
        type Axis = (fn(&mut FacetGateBinding), No);
        let axes: [Axis; 4] = [
            (
                |of| of.ceiling.allowed_verbs = Some([].into()),
                No::VerbDeniedByFacet,
            ),
            (
                |of| of.ceiling.allowed_places = Some(vec![]),
                No::PlaceDenied,
            ),
            (
                |of| of.ceiling.allowed_skills = Some([].into()),
                No::SkillDenied,
            ),
            (
                |of| of.ceiling.allowed_models = Some([].into()),
                No::ModelDenied,
            ),
        ];
        for (empty, no) in axes {
            let mut of = daily();
            let req = FacetActionRequest {
                skill: Some("papers".into()),
                model: Some("big".into()),
                ..act(&of, READ)
            };
            assert_eq!(word(&of, &req), None);
            empty(&mut of);
            assert_eq!(word(&of, &req), Some(no));
        }
    }

    #[test]
    fn f05_f14_f15_f16_bands_lines_skills_and_models_take_the_lesser() {
        let of = lab();
        let read = act(&of, READ);
        for (req, no) in [
            (
                FacetActionRequest {
                    exposure_band: 1,
                    ..read.clone()
                },
                None,
            ),
            (
                FacetActionRequest {
                    exposure_band: 2,
                    ..read.clone()
                },
                Some(No::ExposureExceeded),
            ),
            (
                FacetActionRequest {
                    budget: Some((line(), 20)),
                    ..read.clone()
                },
                None,
            ),
            (
                FacetActionRequest {
                    budget: Some((line(), 21)),
                    ..read.clone()
                },
                Some(No::BudgetExceeded),
            ),
            (
                FacetActionRequest {
                    budget: Some((id(41), 1)),
                    ..read.clone()
                },
                Some(No::BudgetExceeded),
            ),
            (
                FacetActionRequest {
                    skill: Some("papers".into()),
                    ..read.clone()
                },
                None,
            ),
            (
                FacetActionRequest {
                    skill: Some("calendar".into()),
                    ..read.clone()
                },
                Some(No::SkillDenied),
            ),
            (
                FacetActionRequest {
                    skill: Some("lasers".into()),
                    ..read.clone()
                },
                Some(No::SkillDenied),
            ),
            (
                FacetActionRequest {
                    model: Some("small".into()),
                    ..read.clone()
                },
                Some(No::ModelDenied),
            ),
        ] {
            assert_eq!(word(&of, &req), no, "{req:?}");
        }
        // A ceiling above the person's is the person's.
        let mut high = daily();
        high.ceiling.line_maxima = [(line(), 1_000)].into();
        high.ceiling.max_exposure_band = Some(9);
        let over = FacetActionRequest {
            budget: Some((line(), 101)),
            ..act(&high, READ)
        };
        assert_eq!(word(&high, &over), Some(No::BudgetExceeded));
        let over = FacetActionRequest {
            exposure_band: 3,
            ..act(&high, READ)
        };
        assert_eq!(word(&high, &over), Some(No::ExposureExceeded));
    }

    #[test]
    fn f09_f10_what_the_person_loses_both_facets_lose_at_the_next_act() {
        for of in [lab(), daily()] {
            let cut = FacetLaunchCut {
                ceiling: of.ceiling.clone(),
                ..FacetLaunchCut::default()
            };
            let judged = |live: &LiveCoreAuthority| {
                evaluate_facet_action(live, &of, Some(&cut), &act(&of, READ)).err()
            };
            let mut now = live();
            assert_eq!(judged(&now), None);
            now.verbs.remove(&READ);
            assert_eq!(judged(&now), Some(No::VerbDeniedByCore));
            let now = LiveCoreAuthority {
                places: vec![],
                ..live()
            };
            assert_eq!(judged(&now), Some(No::PlaceDenied));
        }
        let strict = LiveCoreAuthority {
            propose_only: true,
            ..live()
        };
        let put = evaluate_facet_action(&strict, &daily(), None, &act(&daily(), PUT));
        assert_eq!(put, Err(No::ProposeOnlyRequired));
    }

    #[test]
    fn f11_f12_f13_a_run_keeps_the_lesser_of_its_start_and_now() {
        let started = FacetLaunchCut {
            run: RunCut {
                verbs: Some([READ, PUT].into()),
                ..RunCut::default()
            },
            ceiling: lab().ceiling,
        };
        // The facet was made wider since: the run is not.
        let wider = FacetGateBinding {
            ceiling: FacetGrantCeiling::default(),
            ..lab()
        };
        let run = |of: &FacetGateBinding, req: &FacetActionRequest| {
            evaluate_facet_action(&live(), of, Some(&started), req).err()
        };
        assert_eq!(run(&wider, &act(&wider, SAY)), Some(No::VerbDeniedByFacet));
        assert_eq!(
            run(&wider, &act(&wider, PUT)),
            Some(No::ProposeOnlyRequired)
        );
        let spend = FacetActionRequest {
            budget: Some((line(), 21)),
            ..act(&wider, READ)
        };
        assert_eq!(run(&wider, &spend), Some(No::BudgetExceeded));
        // It was made narrower since: so is the run.
        let mut narrower = lab();
        narrower.ceiling.allowed_verbs = Some([PUT].into());
        assert_eq!(
            run(&narrower, &act(&narrower, READ)),
            Some(No::VerbDeniedByFacet)
        );
    }

    #[test]
    fn f14_f17_a_write_that_must_wait_waits_and_a_runs_rule_for_one_verb_holds_its_row() {
        let (of, row, other) = (
            daily(),
            RowKey::by_id(PUT, id(60)),
            RowKey::by_id(PUT, id(61)),
        );
        assert_eq!(word(&lab(), &act(&lab(), READ)), None);
        assert_eq!(
            word(&lab(), &act(&lab(), PUT)),
            Some(No::ProposeOnlyRequired)
        );
        assert_eq!(
            word(
                &lab(),
                &FacetActionRequest {
                    proposes: true,
                    ..act(&lab(), PUT)
                }
            ),
            None
        );
        let cut = FacetLaunchCut {
            run: RunCut::default().propose_only(PUT, row.clone()),
            ..Default::default()
        };
        let put = |target, proposes| {
            let req = FacetActionRequest {
                target,
                proposes,
                ..act(&of, PUT)
            };
            evaluate_facet_action(&live(), &of, Some(&cut), &req).err()
        };
        assert_eq!(put(Some(row.clone()), true), None);
        assert_eq!(put(Some(row), false), Some(No::ProposeOnlyRequired));
        assert_eq!(put(Some(other), true), Some(No::VerbDeniedByFacet));
        assert_eq!(put(None, true), Some(No::VerbDeniedByFacet));
    }

    #[test]
    fn f18_f22_no_act_wears_another_person_or_another_facet() {
        let of = lab();
        for req in [
            FacetActionRequest {
                person: id(2),
                ..act(&of, READ)
            },
            FacetActionRequest {
                facet_key: daily().facet_key,
                ..act(&of, READ)
            },
        ] {
            assert_eq!(word(&of, &req), Some(No::ImpersonationBlocked));
        }
        let of = daily();
        for sent in [
            MessageWitnessEnvelope {
                actor: id(2),
                ..message(&of)
            },
            MessageWitnessEnvelope {
                active_facet: Some(lab().facet_key),
                ..message(&of)
            },
            MessageWitnessEnvelope {
                active_facet: None,
                ..message(&of)
            },
        ] {
            let req = FacetActionRequest {
                message: Some(sent),
                ..act(&of, SAY)
            };
            assert_eq!(word(&of, &req), Some(No::ImpersonationBlocked));
        }
        let req = FacetActionRequest {
            message: Some(message(&of)),
            ..act(&of, SAY)
        };
        assert_eq!(word(&of, &req), None);
    }

    #[test]
    fn f19_f20_an_approval_covers_the_one_message_it_was_given_for() {
        let of = lab();
        let sent = message(&of);
        let say = |approval| {
            word(
                &of,
                &FacetActionRequest {
                    message: Some(sent),
                    approval,
                    ..act(&of, SAY)
                },
            )
        };
        assert_eq!(say(None), Some(No::ProposeOnlyRequired));
        assert_eq!(say(Some(OnceApproval::Message(sent))), None);
        assert_eq!(
            say(Some(OnceApproval::Act)),
            Some(No::MessageWitnessMismatch)
        );
        for approved in [
            MessageWitnessEnvelope {
                destination_room: id(59),
                ..sent
            },
            MessageWitnessEnvelope {
                envelope_digest: id(59),
                ..sent
            },
            MessageWitnessEnvelope {
                is_visible: false,
                ..sent
            },
            MessageWitnessEnvelope {
                policy_revision: 2,
                ..sent
            },
            MessageWitnessEnvelope {
                active_facet: Some(daily().facet_key),
                ..sent
            },
            MessageWitnessEnvelope {
                actor: id(2),
                ..sent
            },
        ] {
            assert_eq!(
                say(Some(OnceApproval::Message(approved))),
                Some(No::MessageWitnessMismatch)
            );
        }
        // A verb that says it only reads and sends a message all the same is judged as one that sends.
        let quiet = FacetActionRequest {
            message: Some(sent),
            is_write: false,
            ..act(&of, SAY)
        };
        assert_eq!(word(&of, &quiet), Some(No::ProposeOnlyRequired));
        // The policy moved on: a message approved and sent under the old one does not go.
        let moved = FacetGateBinding {
            policy_revision: 4,
            ..lab()
        };
        let approval = Some(OnceApproval::Message(sent));
        let old = FacetActionRequest {
            message: Some(sent),
            approval,
            ..act(&moved, SAY)
        };
        assert_eq!(word(&moved, &old), Some(No::MessageWitnessMismatch));
    }

    #[test]
    fn f21_an_approval_given_once_opens_nothing_the_ceilings_close() {
        let of = lab();
        let yes = |req| {
            word(
                &of,
                &FacetActionRequest {
                    approval: Some(OnceApproval::Act),
                    ..req
                },
            )
        };
        assert_eq!(yes(act(&of, PUT)), None);
        assert_eq!(yes(act(&of, SEND)), Some(No::VerbDeniedByFacet));
        assert_eq!(
            yes(act(&of, Name::new("vault.erase"))),
            Some(No::VerbDeniedByCore)
        );
        assert_eq!(
            yes(FacetActionRequest {
                place: project(13),
                ..act(&of, PUT)
            }),
            Some(No::PlaceDenied)
        );
        assert_eq!(
            yes(FacetActionRequest {
                budget: Some((line(), 21)),
                ..act(&of, PUT)
            }),
            Some(No::BudgetExceeded)
        );
    }

    #[test]
    fn m01_to_m04_each_mode_reads_writes_and_changes_only_its_lanes() {
        let core = MemoryLane::Core { person: mira() };
        let own = MemoryLane::FacetLocal {
            person: mira(),
            facet_key: lab().facet_key,
        };
        let sibling = MemoryLane::FacetLocal {
            person: mira(),
            facet_key: daily().facet_key,
        };
        let theirs = MemoryLane::Core { person: id(2) };
        let (read, core_no, local_no, not_own) = (
            Some(No::MemoryReadForbidden),
            Some(No::CoreWriteForbidden),
            Some(No::LocalWriteForbidden),
            Some(No::ImpersonationBlocked),
        );
        // The lanes in turn: the core, its own, its sibling's, another person's core.
        for (mode, reads, writes) in [
            (
                MemorySharingMode::SharedCoreReadWrite,
                [None, None, read, read],
                [None, local_no, not_own, not_own],
            ),
            (
                MemorySharingMode::SharedCoreReadOnlyLocalWrite,
                [None, None, read, read],
                [core_no, None, not_own, not_own],
            ),
            (
                MemorySharingMode::IsolatedNotes,
                [read, None, read, read],
                [core_no, None, not_own, not_own],
            ),
        ] {
            let of = FacetGateBinding {
                memory_sharing: mode,
                ceiling: FacetGrantCeiling::default(),
                ..lab()
            };
            for (what, expected) in [
                (MemoryMove::Read, reads),
                (MemoryMove::Write, writes),
                (MemoryMove::Mutate, writes),
            ] {
                let verb = if what == MemoryMove::Read { READ } else { PUT };
                let judged = [core, own, sibling, theirs].map(|lane| {
                    word(
                        &of,
                        &FacetActionRequest {
                            memory: Some((what, lane)),
                            ..act(&of, verb.clone())
                        },
                    )
                });
                assert_eq!(judged, expected, "{mode:?} {what:?}");
            }
        }
    }

    #[test]
    fn m08_an_approval_moves_no_lane() {
        let of = FacetGateBinding {
            ceiling: FacetGrantCeiling::default(),
            ..lab()
        };
        let core = MemoryLane::Core { person: mira() };
        let req = FacetActionRequest {
            memory: Some((MemoryMove::Write, core)),
            approval: Some(OnceApproval::Act),
            ..act(&of, PUT)
        };
        assert_eq!(word(&of, &req), Some(No::CoreWriteForbidden));
    }

    #[test]
    fn a_facet_that_is_not_active_does_nothing_and_its_sibling_goes_on() {
        for state in [
            FacetGateState::Disabled,
            FacetGateState::Deleted,
            FacetGateState::Erased,
        ] {
            let of = FacetGateBinding { state, ..lab() };
            assert_eq!(word(&of, &act(&of, READ)), Some(No::FacetInactive));
            assert_eq!(word(&daily(), &act(&daily(), READ)), None);
        }
    }
}
