// PORTED FROM crates/oneiron/src/workspace_roster/rooms/participation/admission.rs @ fc850abbb26
// (with the rules of `participation.rs` and `participation/claimant.rs` beside it, same commit)
//! Who takes part in a room or a thread, worked out at each read from plain facts and stored nowhere, and on what
//! ground an agent may speak there (ROOM-I2): it is named, it holds a task there, its offer was accepted, it answers
//! as the project's leader on the claim it holds, or it may chime and is the host or already takes part. The facts
//! (who stands on the roster, who holds a task, who leads the project) are read by the caller; nothing here grants
//! anything: a ground lets the hook pass a post, and the Gate has judged the act before.

use std::collections::{BTreeMap, BTreeSet};

use crate::posture::Posture;

/// The most turns and names together that [`participants`] folds in one call; more is refused, naming this ceiling.
pub const PARTICIPANT_FOLD_CEILING: usize = 1 << 16;

/// How the vault reads an actor now. An erased speaker or name, or one the vault does not read as a person or an
/// agent, is `Neither`: no person here, never an error (REVIEW-9956 P1-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorClass {
    Person,
    Agent,
    Neither,
}

/// The turn an agent's post answers, as plain facts read from its stamped fields, never from its text (ROOM-I1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnsweredTurn<A> {
    /// Whether the turn is in the room the post goes to; a turn of another room grounds nothing.
    pub in_this_room: bool,
    pub speaker: ActorClass,
    /// Every name stamped on the turn, with how the vault reads it now.
    pub named: Vec<(A, ActorClass)>,
    /// The holders of an open task of the turn's thread now, each task's assignee read again at this call.
    pub task_holders: BTreeSet<A>,
    /// The actor whose claim holds the turn's line now, if any.
    pub claim_holder: Option<A>,
}

/// Why an agent may speak.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechGround {
    /// Its offer to join the thread was accepted (the offer card).
    OfferAccepted,
    /// The turn it answers names it.
    Named,
    /// It holds an open task of the turn's thread.
    HoldsTask,
    /// It leads the room's project and holds the claim of a person's turn that names no agent.
    LeaderOnItsClaim,
    /// Its posture there is chime and it hosts the room or already takes part.
    Chimes,
}

/// What the caller read for one agent's post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechFacts<'a, A> {
    pub offer_accepted: bool,
    pub answers: Option<&'a AnsweredTurn<A>>,
    /// The current leader of the project whose home room this is; `None` in any other room.
    pub home_project_leader: Option<&'a A>,
    pub posture: Posture,
    pub hosts_room: bool,
    pub takes_part: bool,
}

/// Whether `agent` may answer `turn` as its project's leader: the room is a project's home room and `agent` leads
/// that project now (a replaced leader stands on nothing at once), and `turn` is a person's turn there that names no
/// agent. A turn that names only people names no agent (REVIEW-9956 P1-3); an agent's turn never counts, so no two
/// agents answer each other here. It adds no seat, task or scope.
pub fn leader_answers<A: Eq>(
    turn: &AnsweredTurn<A>,
    agent: &A,
    home_project_leader: Option<&A>,
) -> bool {
    turn.in_this_room
        && turn.speaker == ActorClass::Person
        && turn
            .named
            .iter()
            .all(|(_, class)| *class == ActorClass::Person)
        && home_project_leader == Some(agent)
}

/// The first ground on which `agent` may speak, in the old order: an accepted offer, then the answered turn's name,
/// its thread's task, the leader's own claim; last, under S3-Q1 B, a chime of the host or of one that takes part.
/// `None`: it may not speak there, and the hook skips its post. Standing alone never lets an agent speak.
pub fn ground_to_speak<A: Ord>(agent: &A, facts: &SpeechFacts<'_, A>) -> Option<SpeechGround> {
    if facts.offer_accepted {
        return Some(SpeechGround::OfferAccepted);
    }
    if let Some(turn) = facts.answers.filter(|turn| turn.in_this_room) {
        if turn.named.iter().any(|(name, _)| name == agent) {
            return Some(SpeechGround::Named);
        }
        if turn.task_holders.contains(agent) {
            return Some(SpeechGround::HoldsTask);
        }
        if leader_answers(turn, agent, facts.home_project_leader)
            && turn.claim_holder.as_ref() == Some(agent)
        {
            return Some(SpeechGround::LeaderOnItsClaim);
        }
    }
    // CHOICE[S3-Q1]: B; ROOM-I2's last clause.
    (facts.posture.may_chime() && (facts.hosts_room || facts.takes_part))
        .then_some(SpeechGround::Chimes)
}

/// The holder of a claim, as the caller read it now, against the gates a claimant passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HolderNow {
    pub class: ActorClass,
    /// `Some(false)`: the turn is in a private thread whose audience no longer holds it. `None`: no private thread.
    pub in_private_audience: Option<bool>,
    /// It still stands in the room or the thread (roster or audience).
    pub stands_there: bool,
    /// It still speaks as a persona there (an enabled, active agent; not upkeep).
    pub speaks_as_persona: bool,
}

/// Whether the claim `holder` holds on `turn` holds it for no one now, so another agent may take the line over
/// (ROOM-CLAIM-TAKEOVER = A): the holder takes part as an agent and would be refused now: off the private thread's
/// audience, no longer standing there, no longer speaking as a persona, or the turn no longer speaks to it (not
/// named, no task of its thread, not the leader's answer). A name or a task keeps no claim for a holder the other
/// gates refuse (REVIEW-9956 round 2). A person, and a holder that is neither, keep their claim.
pub fn claim_holder_released<A: Ord>(
    holder: &A,
    now: HolderNow,
    turn: &AnsweredTurn<A>,
    home_project_leader: Option<&A>,
) -> bool {
    if now.class != ActorClass::Agent {
        return false;
    }
    if now.in_private_audience == Some(false) || !now.stands_there || !now.speaks_as_persona {
        return true;
    }
    !turn.named.iter().any(|(name, _)| name == holder)
        && !turn.task_holders.contains(holder)
        && !leader_answers(turn, holder, home_project_leader)
}

/// One turn of a place, oldest first, for [`participants`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceTurn<A, T> {
    pub turn: T,
    /// Who takes part for the speaker: the person behind a pen, or the agent itself.
    pub speaker: A,
    pub speaker_class: ActorClass,
    /// The agents stamped as named on the turn.
    pub named_agents: Vec<A>,
}

/// Why a participant takes part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinCause<T> {
    /// A person wrote there; the turn is its first.
    Wrote(T),
    /// An agent standing there was named on the turn, its first naming.
    Named(T),
    /// An agent standing there holds an open task of the thread.
    HoldsTask,
    /// The participant's offer to join was accepted.
    OfferAccepted,
}

/// Refusals of a fold over a caller's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldRefusal {
    /// More turns and names than [`PARTICIPANT_FOLD_CEILING`].
    FoldCeiling,
}

/// Who takes part in one place now, each with its first cause: a person by writing there (an agent never joins by
/// writing); an agent standing there (`stands`, Scope's roster or audience) by being named, by holding an open task,
/// or by an accepted offer. Naming enrolls no one who does not stand there, a task is never minted to let an agent
/// in, and nothing counts or caps participants. The first cause stays: a later turn or naming changes nothing.
pub fn participants<A: Ord + Clone, T: Clone>(
    turns: &[PlaceTurn<A, T>],
    stands: &BTreeSet<A>,
    task_holders: &BTreeSet<A>,
    offers_accepted: &BTreeSet<A>,
) -> Result<BTreeMap<A, JoinCause<T>>, FoldRefusal> {
    let folded = turns.iter().fold(0usize, |count, turn| {
        count.saturating_add(1 + turn.named_agents.len())
    });
    if folded > PARTICIPANT_FOLD_CEILING {
        return Err(FoldRefusal::FoldCeiling);
    }
    let mut taking_part = BTreeMap::new();
    for turn in turns {
        if turn.speaker_class == ActorClass::Person {
            taking_part
                .entry(turn.speaker.clone())
                .or_insert_with(|| JoinCause::Wrote(turn.turn.clone()));
        }
        for agent in turn
            .named_agents
            .iter()
            .filter(|agent| stands.contains(*agent))
        {
            taking_part
                .entry(agent.clone())
                .or_insert_with(|| JoinCause::Named(turn.turn.clone()));
        }
    }
    for agent in task_holders.intersection(stands) {
        taking_part
            .entry(agent.clone())
            .or_insert(JoinCause::HoldsTask);
    }
    for agent in offers_accepted {
        taking_part
            .entry(agent.clone())
            .or_insert(JoinCause::OfferAccepted);
    }
    Ok(taking_part)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::posture::PostureMode;

    const PERSON: u8 = 1;
    const AGENT: u8 = 10;
    const LEADER: u8 = 11;

    fn turn(speaker: ActorClass, named: &[(u8, ActorClass)]) -> AnsweredTurn<u8> {
        AnsweredTurn {
            in_this_room: true,
            speaker,
            named: named.to_vec(),
            task_holders: BTreeSet::new(),
            claim_holder: None,
        }
    }

    fn facts<'a>(
        answers: Option<&'a AnsweredTurn<u8>>,
        leader: Option<&'a u8>,
    ) -> SpeechFacts<'a, u8> {
        SpeechFacts {
            offer_accepted: false,
            answers,
            home_project_leader: leader,
            posture: Posture {
                mode: PostureMode::AskedOnly,
                ..Posture::default()
            },
            hosts_room: false,
            takes_part: false,
        }
    }

    #[test]
    fn a_named_agent_or_a_task_holder_may_speak_and_standing_alone_never() {
        let mut named = turn(ActorClass::Person, &[(AGENT, ActorClass::Agent)]);
        assert_eq!(
            ground_to_speak(&AGENT, &facts(Some(&named), None)),
            Some(SpeechGround::Named)
        );
        assert_eq!(ground_to_speak(&LEADER, &facts(Some(&named), None)), None);
        named.task_holders.insert(LEADER);
        assert_eq!(
            ground_to_speak(&LEADER, &facts(Some(&named), None)),
            Some(SpeechGround::HoldsTask)
        );
        named.in_this_room = false;
        assert_eq!(
            ground_to_speak(&AGENT, &facts(Some(&named), None)),
            None,
            "a turn of another room grounds nothing"
        );
        let mut offered = facts(None, None);
        offered.offer_accepted = true;
        assert_eq!(
            ground_to_speak(&AGENT, &offered),
            Some(SpeechGround::OfferAccepted)
        );
    }

    #[test]
    fn the_leader_answers_only_a_persons_turn_that_names_no_agent_and_only_on_its_own_claim() {
        // REVIEW-9956 P1-3: a turn that names only people names no agent.
        let mut only_people = turn(ActorClass::Person, &[(PERSON, ActorClass::Person)]);
        assert!(leader_answers(&only_people, &LEADER, Some(&LEADER)));
        assert_eq!(
            ground_to_speak(&LEADER, &facts(Some(&only_people), Some(&LEADER))),
            None,
            "no claim held"
        );
        only_people.claim_holder = Some(LEADER);
        assert_eq!(
            ground_to_speak(&LEADER, &facts(Some(&only_people), Some(&LEADER))),
            Some(SpeechGround::LeaderOnItsClaim)
        );
        assert!(
            !leader_answers(&only_people, &LEADER, Some(&AGENT)),
            "a replaced leader stands on nothing"
        );
        assert!(
            !leader_answers(&only_people, &LEADER, None),
            "only in a project's home room"
        );
        let names_an_agent = turn(ActorClass::Person, &[(AGENT, ActorClass::Agent)]);
        assert!(!leader_answers(&names_an_agent, &LEADER, Some(&LEADER)));
        let agents_turn = turn(ActorClass::Agent, &[]);
        assert!(
            !leader_answers(&agents_turn, &LEADER, Some(&LEADER)),
            "no two agents answer each other"
        );
    }

    #[test]
    fn an_erased_or_unknown_speaker_or_name_is_no_person_and_no_error() {
        // REVIEW-9956 P1-2.
        assert!(!leader_answers(
            &turn(ActorClass::Neither, &[]),
            &LEADER,
            Some(&LEADER)
        ));
        assert!(!leader_answers(
            &turn(ActorClass::Person, &[(PERSON, ActorClass::Neither)]),
            &LEADER,
            Some(&LEADER)
        ));
    }

    #[test]
    fn under_chime_the_host_or_one_that_takes_part_may_speak_unasked() {
        let mut chime = facts(None, None);
        chime.posture = Posture::default();
        assert_eq!(ground_to_speak(&AGENT, &chime), None);
        chime.hosts_room = true;
        assert_eq!(ground_to_speak(&AGENT, &chime), Some(SpeechGround::Chimes));
        chime.hosts_room = false;
        chime.takes_part = true;
        assert_eq!(ground_to_speak(&AGENT, &chime), Some(SpeechGround::Chimes));
        chime.posture.mode = PostureMode::Silent;
        assert_eq!(ground_to_speak(&AGENT, &chime), None);
    }

    #[test]
    fn a_claim_is_released_only_for_an_agent_the_gates_now_refuse() {
        let named = turn(ActorClass::Person, &[(AGENT, ActorClass::Agent)]);
        let fine = HolderNow {
            class: ActorClass::Agent,
            in_private_audience: None,
            stands_there: true,
            speaks_as_persona: true,
        };
        assert!(!claim_holder_released(&AGENT, fine, &named, None));
        // REVIEW-9956 round 2: a name keeps no claim for a holder the other gates refuse.
        assert!(claim_holder_released(
            &AGENT,
            HolderNow {
                in_private_audience: Some(false),
                ..fine
            },
            &named,
            None
        ));
        assert!(claim_holder_released(
            &AGENT,
            HolderNow {
                stands_there: false,
                ..fine
            },
            &named,
            None
        ));
        assert!(claim_holder_released(
            &AGENT,
            HolderNow {
                speaks_as_persona: false,
                ..fine
            },
            &named,
            None
        ));
        assert!(
            claim_holder_released(&LEADER, fine, &named, None),
            "the turn does not speak to it"
        );
        let person = HolderNow {
            class: ActorClass::Person,
            stands_there: false,
            ..fine
        };
        assert!(
            !claim_holder_released(&PERSON, person, &named, None),
            "a person keeps its claim"
        );
        let neither = HolderNow {
            class: ActorClass::Neither,
            ..person
        };
        assert!(!claim_holder_released(&PERSON, neither, &named, None));
    }

    #[test]
    fn who_takes_part_is_worked_out_from_turns_tasks_and_offers_and_the_first_cause_stays() {
        let turns = [
            PlaceTurn {
                turn: 'a',
                speaker: PERSON,
                speaker_class: ActorClass::Person,
                named_agents: vec![AGENT, 12],
            },
            PlaceTurn {
                turn: 'b',
                speaker: AGENT,
                speaker_class: ActorClass::Agent,
                named_agents: vec![],
            },
            PlaceTurn {
                turn: 'c',
                speaker: PERSON,
                speaker_class: ActorClass::Person,
                named_agents: vec![AGENT],
            },
        ];
        let stands = BTreeSet::from([AGENT, LEADER]);
        let tasks = BTreeSet::from([LEADER, 13]);
        let offers = BTreeSet::from([14]);
        let taking_part =
            participants(&turns, &stands, &tasks, &offers).expect("under the ceiling");
        assert_eq!(
            taking_part,
            BTreeMap::from([
                (PERSON, JoinCause::Wrote('a')),
                (AGENT, JoinCause::Named('a')),
                (LEADER, JoinCause::HoldsTask),
                (14, JoinCause::OfferAccepted),
            ]),
            "12 is named but stands nowhere, 13 holds a task but stands nowhere, an agent never joins by writing"
        );
    }
}
