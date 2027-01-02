//! Which facets a turn wakes, of the agents [`crate::wake_rule`] says it wakes. `@mira:lab` wakes her `lab` and not
//! her `daily`; `@mira` alone wakes the agent with no facet named. A facet only ever says more of an agent that is
//! woken anyway: it wakes nobody the rule leaves asleep.

use crate::wake_rule::WakeCause;
use core_pack_api::base::fingerprint::Id;
use forms_talk::FacetMention;
use std::collections::{BTreeMap, BTreeSet};

/// One wake: an agent, the facet it is woken as, and why. Two facets of one agent are two wakes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FacetWake<A> {
    pub agent: A,
    /// `None`: the turn names no facet of it.
    pub facet_id: Option<String>,
    pub cause: WakeCause,
}

/// The facets a turn is addressed to, under the person each is a facet of.
pub fn facets_by_agent(addressed_facets: &[FacetMention]) -> BTreeMap<Id, BTreeSet<String>> {
    let mut facets: BTreeMap<Id, BTreeSet<String>> = BTreeMap::new();
    for facet in addressed_facets {
        facets
            .entry(facet.person)
            .or_default()
            .insert(facet.facet_id.clone());
    }
    facets
}

/// The wakes of a turn, each once, in the order of the agents and then of their facets. An agent woken for another
/// cause than its name (it holds the task) is woken as the facets named all the same: they are what was asked for.
pub fn facet_wakes<A: Ord + Clone>(
    woken: &BTreeMap<A, WakeCause>,
    facets: &BTreeMap<A, BTreeSet<String>>,
) -> BTreeSet<FacetWake<A>> {
    let mut wakes = BTreeSet::new();
    for (agent, cause) in woken {
        let wake = |facet_id: Option<&String>| FacetWake {
            agent: agent.clone(),
            facet_id: facet_id.cloned(),
            cause: *cause,
        };
        match facets.get(agent) {
            Some(named) => wakes.extend(named.iter().map(|facet_id| wake(Some(facet_id)))),
            None => {
                wakes.insert(wake(None));
            }
        }
    }
    wakes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wake_rule::{NewTurn, UnnamedWake, WakeableRoom, whom_a_turn_wakes};
    use core_pack_api::base::fingerprint::Purpose;

    fn id(n: u8) -> Id {
        Id::of(Purpose::new("test.facet_wake"), &[&[n]])
    }
    fn mention(n: u8, facet_id: &str) -> FacetMention {
        FacetMention {
            person: id(n),
            facet_id: facet_id.into(),
            handle: format!("agent{n}:{facet_id}"),
        }
    }
    /// The wakes of a human's turn that names these agents, in a room where agents 1 and 2 may be woken.
    fn woken(named: &[Id], facets: &[FacetMention]) -> Vec<(Id, Option<String>)> {
        let nobody = BTreeSet::new();
        let turn = NewTurn {
            speaker: &id(9),
            speaker_is_human: true,
            named_agents: named,
            explicitly_addressed: true,
            thread_participants: &nobody,
            answers_turn_of: None,
            task_holders: &nobody,
        };
        let room = WakeableRoom {
            wakeable: &BTreeSet::from([id(1), id(2)]),
            watchers: &nobody,
            unnamed_wake: UnnamedWake::Nobody,
            host: None,
            writers_companion: None,
        };
        let rule = whom_a_turn_wakes(&turn, &room).unwrap();
        facet_wakes(&rule, &facets_by_agent(facets))
            .into_iter()
            .map(|wake| (wake.agent, wake.facet_id))
            .collect()
    }

    #[test]
    fn each_mira_is_woken_by_her_own_name_and_both_by_both() {
        let as_facet = |facet: &str| (id(1), Some(facet.to_string()));
        assert_eq!(woken(&[id(1)], &[mention(1, "lab")]), [as_facet("lab")]);
        assert_eq!(woken(&[id(1)], &[mention(1, "daily")]), [as_facet("daily")]);
        let both = [mention(1, "lab"), mention(1, "daily"), mention(1, "lab")];
        assert_eq!(woken(&[id(1)], &both), [as_facet("daily"), as_facet("lab")]);
        assert_eq!(woken(&[id(1)], &[]), [(id(1), None)]);
    }

    #[test]
    fn a_facet_wakes_nobody_the_rule_leaves_asleep() {
        assert!(woken(&[], &[mention(1, "lab")]).is_empty());
        assert!(woken(&[id(3)], &[mention(3, "lab")]).is_empty());
        let mut other = woken(&[id(1), id(2)], &[mention(1, "lab")]);
        other.sort();
        let mut expected = vec![(id(1), Some("lab".to_string())), (id(2), None)];
        expected.sort();
        assert_eq!(other, expected);
    }
}
