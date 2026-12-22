//! `agentdef.bind`: associate an existing live invited agent with one saved version of a
//! definition at the definition's own place, without admitting another identity or changing any
//! Grant, key, room, or model pin.

use super::admit::made_key;
use super::{AgentDefinitionsBody, encoded, no_such_definition, state_key, state_to_write, stored};
use crate::forms::{BindArgs, MadeAs, MadeSeen, VersionRef};
use crate::{kinds, receipt_words, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// Pure decision over the existing `agentdef.made` rows for one agent in places overlapping the
/// call's place: enforces at most one unambiguous resident link here, idempotent repeat without
/// overwrite, and refusal on any competing link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LinkDecision {
    WriteNew,
    ReturnExisting(MadeSeen),
    Conflict(VersionRef),
}

pub(crate) fn decide_link(
    existing: &[(Place, MadeSeen)],
    place: Place,
    from: VersionRef,
    agent: Id,
) -> LinkDecision {
    match existing {
        [] => LinkDecision::WriteNew,
        [(row_place, row_made)]
            if *row_place == place
                && row_made.from == from
                && row_made.made == agent
                && row_made.made_as == MadeAs::Resident =>
        {
            LinkDecision::ReturnExisting(row_made.clone())
        }
        [(_, row_made)] => LinkDecision::Conflict(row_made.from),
        many => {
            let conflict = many
                .iter()
                .find(|(p, m)| {
                    !(*p == place
                        && m.from == from
                        && m.made == agent
                        && m.made_as == MadeAs::Resident)
                })
                .unwrap_or(&many[0]);
            LinkDecision::Conflict(conflict.1.from)
        }
    }
}

impl AgentDefinitionsBody {
    /// Validates the definition and version in scope at the definition's own place, checks the
    /// Gate's narrow in-roster live-agent fact, enforces one unambiguous link for that person
    /// here (idempotent repeat returns it; any competing link is refused without overwrite or
    /// duplicate), and writes the ordinary `agentdef.made` row with `MadeAs::Resident`.
    pub(super) fn bind(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: BindArgs,
    ) -> Result<Answer, Refusal> {
        let (state, state_expected) = state_to_write(view, cx, &args.definition)?;
        if state.retired {
            return Err(Refusal::new(
                words::RETIRED,
                "the definition is retired: nothing new is bound to it",
            ));
        }
        if args.version == 0 || args.version > state.newest {
            return Err(no_such_definition(&args.definition));
        }
        let from = VersionRef {
            definition: args.definition,
            version: args.version,
        };
        let _ = self.version_of(view, cx, core.memory(), &from)?;
        if !core.person_is_live_agent(args.agent) {
            return Err(Refusal::new(
                words::NO_SUCH_AGENT,
                format!(
                    "the target {} is not a live agent in the vault's roster",
                    args.agent.short()
                ),
            ));
        }

        let key = made_key(&args.definition, &args.agent);
        if let Some(row) = view.get(&key) {
            let existing: MadeSeen = stored(&row)?;
            if row.place != cx.place
                || existing.from != from
                || existing.made != args.agent
                || existing.made_as != MadeAs::Resident
            {
                return Err(already_bound(&args.agent, existing.from));
            }
        }

        let agent_bytes = args.agent.to_stored();
        let mut overlapping = Vec::new();
        for (raw_key, row) in view.scan(&kinds::MADE, b"") {
            if !(row.place.is_inside(&cx.place) || cx.place.is_inside(&row.place)) {
                continue;
            }
            match stored::<MadeSeen>(&row) {
                Ok(made) if made.made == args.agent => overlapping.push((row.place, made)),
                Ok(_) => {}
                Err(err) if raw_key.ends_with(&agent_bytes) => return Err(err),
                Err(_) => {}
            }
        }

        match decide_link(&overlapping, cx.place, from, args.agent) {
            LinkDecision::ReturnExisting(existing) => Ok(Answer {
                output: encoded(&vec![existing]),
                batch: Batch::new(),
                ..Answer::default()
            }
            .ending_in(receipt_words::BOUND)),
            LinkDecision::Conflict(other) => Err(already_bound(&args.agent, other)),
            LinkDecision::WriteNew => {
                if !state.on {
                    return Err(Refusal::new(
                        words::OFF,
                        "the definition is off: nothing is bound to it until it is switched on (agentdef.set_on)",
                    ));
                }
                let made = MadeSeen {
                    from,
                    made: args.agent,
                    made_as: MadeAs::Resident,
                    by: cx.actor.id,
                    at: cx.at,
                };
                let row =
                    Draft::in_form(key.clone(), kinds::MADE, cx.place, &made).map_err(|_| {
                        Refusal::new(
                            words::STORED_UNREADABLE,
                            "a row of the pack does not encode in its stored form",
                        )
                    })?;
                let batch = Batch::new()
                    .expect(state_key(&args.definition), state_expected)
                    .expect(key, Expected::Absent)
                    .put(row);
                Ok(Answer {
                    output: encoded(&vec![made]),
                    batch,
                    ..Answer::default()
                }
                .ending_in(receipt_words::BOUND))
            }
        }
    }
}

fn already_bound(agent: &Id, other: VersionRef) -> Refusal {
    Refusal::new(
        words::ALREADY_BOUND,
        format!(
            "the agent {} is already linked to definition {} version {} here",
            agent.short(),
            other.definition.short(),
            other.version
        ),
    )
}
